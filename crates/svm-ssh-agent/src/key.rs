//! Khóa riêng SSH: đọc các định dạng PEM, ký, và sinh cặp khóa mới.
//!
//! Hỗ trợ Ed25519 (qua `ring`), ECDSA P-256/P-384/P-521 và RSA từ 2048 bit (qua
//! `aws-lc-rs`), ở các định dạng `openssh-key-v1`, SEC1, PKCS#1 và PKCS#8, kể cả khóa có passphrase.

use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair as RsaKeyPair, KeyPairComponents, KeySize, PublicKeyComponents};
use aws_lc_rs::signature::{
    EcdsaKeyPair, EcdsaSigningAlgorithm, EcdsaVerificationAlgorithm, KeyPair as _,
    RsaPublicKeyComponents, UnparsedPublicKey, ECDSA_P256_SHA256_FIXED,
    ECDSA_P256_SHA256_FIXED_SIGNING, ECDSA_P384_SHA384_FIXED, ECDSA_P384_SHA384_FIXED_SIGNING,
    ECDSA_P521_SHA512_FIXED, ECDSA_P521_SHA512_FIXED_SIGNING, RSA_PKCS1_2048_8192_SHA256,
    RSA_PKCS1_2048_8192_SHA512, RSA_PKCS1_SHA256, RSA_PKCS1_SHA512,
};
use num_bigint_dig::BigUint;
use pkcs8::{EncryptedPrivateKeyInfoRef, PrivateKeyInfoRef};
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use ssh_key::private::{KeypairData, RsaKeypair};
use svm_crypto::{
    base64_decode, base64_encode, random_bytes, sha256, zeroize_slice, zeroize_string,
};
use svm_domain::{Category, PrivateKeyPem, VaultItem};

const ED25519: &str = "ssh-ed25519";
const RSA: &str = "ssh-rsa";
const OID_ED25519: &str = "1.3.101.112";
const OID_RSA: &str = "1.2.840.113549.1.1.1";
const OID_EC: &str = "1.2.840.10045.2.1";

/// Đường cong ECDSA mà SSH dùng, mỗi đường cong đi với một hàm băm cố định.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Curve {
    P256,
    P384,
    P521,
}

impl Curve {
    const ALL: [Self; 3] = [Self::P256, Self::P384, Self::P521];

    /// Tên đường cong trong khóa công khai dạng wire.
    fn id(self) -> &'static str {
        match self {
            Self::P256 => "nistp256",
            Self::P384 => "nistp384",
            Self::P521 => "nistp521",
        }
    }

    fn key_type(self) -> &'static str {
        match self {
            Self::P256 => "ecdsa-sha2-nistp256",
            Self::P384 => "ecdsa-sha2-nistp384",
            Self::P521 => "ecdsa-sha2-nistp521",
        }
    }

    fn of_key_type(name: &[u8]) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.key_type().as_bytes() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Self::P256 => "ECDSA P-256",
            Self::P384 => "ECDSA P-384",
            Self::P521 => "ECDSA P-521",
        }
    }

    /// Số byte của một số trong chữ ký và của khóa riêng.
    fn scalar_len(self) -> usize {
        match self {
            Self::P256 => 32,
            Self::P384 => 48,
            Self::P521 => 66,
        }
    }

    fn signing(self) -> &'static EcdsaSigningAlgorithm {
        match self {
            Self::P256 => &ECDSA_P256_SHA256_FIXED_SIGNING,
            Self::P384 => &ECDSA_P384_SHA384_FIXED_SIGNING,
            Self::P521 => &ECDSA_P521_SHA512_FIXED_SIGNING,
        }
    }

    fn verifying(self) -> &'static EcdsaVerificationAlgorithm {
        match self {
            Self::P256 => &ECDSA_P256_SHA256_FIXED,
            Self::P384 => &ECDSA_P384_SHA384_FIXED,
            Self::P521 => &ECDSA_P521_SHA512_FIXED,
        }
    }
}

/// Cờ của `SSH_AGENTC_SIGN_REQUEST` chọn hàm băm cho chữ ký RSA.
const SSH_AGENT_RSA_SHA2_256: u32 = 2;
const SSH_AGENT_RSA_SHA2_512: u32 = 4;

/// Lý do một khóa riêng không dùng được.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshKeyError {
    /// Khóa có passphrase nhưng chưa nhập.
    PassphraseRequired,
    WrongPassphrase,
    /// PEM mã hóa kiểu cũ (`Proc-Type: 4,ENCRYPTED`).
    LegacyEncryption,
    /// Loại khóa khác Ed25519, ECDSA và RSA.
    UnsupportedType(String),
    PuttyFormat,
    RsaTooShort,
    Invalid,
}

impl SshKeyError {
    /// Thông báo tiếng Anh, cũng là khóa dịch của giao diện; `%1` là [`Self::detail`].
    pub fn message(&self) -> &'static str {
        match self {
            Self::PassphraseRequired => {
                "This key has a passphrase. Enter it under Key Passphrase."
            }
            Self::WrongPassphrase => "The key passphrase is wrong.",
            Self::LegacyEncryption => {
                "This key uses an old encryption format. Convert it with \"ssh-keygen -p -f FILE\", then paste it again."
            }
            Self::UnsupportedType(_) => "Only Ed25519, ECDSA, and RSA keys are supported, not %1.",
            Self::PuttyFormat => {
                "PuTTY keys are not supported. Export the key in OpenSSH format with PuTTYgen, then paste it again."
            }
            Self::RsaTooShort => "This RSA key is too short: at least 2048 bits are needed.",
            Self::Invalid => "This is not a readable private key.",
        }
    }

    /// Giá trị thay cho `%1` trong [`Self::message`].
    pub fn detail(&self) -> &str {
        match self {
            Self::UnsupportedType(name) => name,
            _ => "",
        }
    }
}

/// Loại khóa có thể sinh mới.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SshKeyAlgorithm {
    Ed25519,
    Rsa3072,
    Rsa4096,
}

impl SshKeyAlgorithm {
    pub const ALL: [Self; 3] = [Self::Ed25519, Self::Rsa3072, Self::Rsa4096];

    pub fn name(self) -> &'static str {
        match self {
            Self::Ed25519 => "Ed25519",
            Self::Rsa3072 => "RSA 3072",
            Self::Rsa4096 => "RSA 4096",
        }
    }
}

/// Kết quả sinh cặp khóa SSH mới.
#[derive(Clone)]
pub struct GeneratedSshKey {
    /// Khóa công khai dạng `<loại> <base64> <ghi chú>`.
    pub public_key_openssh: String,
    /// Dấu vân tay định dạng `SHA256:<base64>`.
    pub fingerprint_sha256: String,
    /// Khóa riêng dạng PEM: OpenSSH cho Ed25519, PKCS#8 cho RSA.
    pub private_key_pem: String,
}

/// Phần công khai của một khóa riêng, đọc được mà không cần passphrase khi định
/// dạng cho phép.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshKeyInfo {
    /// Khóa công khai dạng wire; `None` khi nó nằm trong phần mã hóa.
    pub public_wire: Option<Vec<u8>>,
    pub comment: String,
    pub encrypted: bool,
}

impl SshKeyInfo {
    /// Tên loại khóa, ví dụ `Ed25519` hoặc `RSA 4096`.
    pub fn name(&self) -> Option<String> {
        let wire = self.public_wire.as_deref()?;
        let mut cursor = 0;
        match read_ssh_string(wire, &mut cursor)? {
            t if t == ED25519.as_bytes() => Some("Ed25519".to_string()),
            t if t == RSA.as_bytes() => {
                let _exponent = read_ssh_string(wire, &mut cursor)?;
                let modulus = strip_zeros(read_ssh_string(wire, &mut cursor)?);
                let bits = modulus.len() * 8 - modulus.first()?.leading_zeros() as usize;
                Some(format!("RSA {bits}"))
            }
            t => Curve::of_key_type(t).map(|curve| curve.name().to_string()),
        }
    }
}

enum Secret {
    /// Hạt giống 32 byte.
    Ed25519([u8; 32]),
    /// PKCS#8 DER.
    Rsa(Vec<u8>),
    /// Số bí mật, và điểm công khai không nén.
    Ecdsa {
        curve: Curve,
        scalar: Vec<u8>,
        point: Vec<u8>,
    },
}

impl Drop for Secret {
    fn drop(&mut self) {
        match self {
            Self::Ed25519(seed) => zeroize_slice(seed),
            Self::Rsa(der) => zeroize_slice(der),
            Self::Ecdsa { scalar, .. } => zeroize_slice(scalar),
        }
    }
}

/// Khóa riêng đã giải mã, sẵn sàng để ký. Phần bí mật bị xóa trắng khi hủy.
pub struct SshPrivateKey {
    secret: Secret,
    public_wire: Vec<u8>,
    comment: String,
}

impl SshPrivateKey {
    /// Đọc khóa riêng PEM; `passphrase` chỉ dùng khi khóa có mã hóa.
    pub fn parse(text: &str, passphrase: &str) -> Result<Self, SshKeyError> {
        with_der(text, |label, der| match label {
            "OPENSSH PRIVATE KEY" => {
                let key = read_openssh(der)?;
                if !key.is_encrypted() {
                    return Self::from_openssh(&key);
                }
                if passphrase.is_empty() {
                    return Err(SshKeyError::PassphraseRequired);
                }
                let key = key
                    .decrypt(passphrase)
                    .map_err(|_| SshKeyError::WrongPassphrase)?;
                Self::from_openssh(&key)
            }
            "RSA PRIVATE KEY" => Self::from_rsa(RsaKeyPair::from_der(der)),
            "EC PRIVATE KEY" => Self::from_ec_der(|curve| {
                EcdsaKeyPair::from_private_key_der(curve.signing(), der).ok()
            }),
            "PRIVATE KEY" => Self::from_pkcs8(der),
            "ENCRYPTED PRIVATE KEY" => {
                let info =
                    EncryptedPrivateKeyInfoRef::try_from(der).map_err(|_| SshKeyError::Invalid)?;
                if passphrase.is_empty() {
                    return Err(SshKeyError::PassphraseRequired);
                }
                let der = info
                    .decrypt(passphrase)
                    .map_err(|_| SshKeyError::WrongPassphrase)?;
                Self::from_pkcs8(der.as_bytes())
            }
            other => Err(unsupported_label(other)),
        })
    }

    fn from_seed(mut seed: [u8; 32], comment: &str) -> Result<Self, SshKeyError> {
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|_| SshKeyError::Invalid);
        let secret = Secret::Ed25519(seed);
        zeroize_slice(&mut seed);
        let pair = pair?;
        Ok(Self {
            secret,
            public_wire: ed25519_wire(pair.public_key().as_ref()),
            comment: comment.to_string(),
        })
    }

    fn from_rsa<E: std::fmt::Display>(pair: Result<RsaKeyPair, E>) -> Result<Self, SshKeyError> {
        let pair = pair.map_err(|e| match e.to_string().as_str() {
            "TooSmall" => SshKeyError::RsaTooShort,
            _ => SshKeyError::Invalid,
        })?;
        let public = pair.public_key();
        let mut public_wire = Vec::with_capacity(600);
        push_ssh_string(&mut public_wire, RSA.as_bytes());
        push_mpint(
            &mut public_wire,
            public.exponent().big_endian_without_leading_zero(),
        );
        push_mpint(
            &mut public_wire,
            public.modulus().big_endian_without_leading_zero(),
        );
        let der = pair.as_der().map_err(|_| SshKeyError::Invalid)?;
        Ok(Self {
            secret: Secret::Rsa(der.as_ref().to_vec()),
            public_wire,
            comment: String::new(),
        })
    }

    fn from_pkcs8(der: &[u8]) -> Result<Self, SshKeyError> {
        let info = PrivateKeyInfoRef::try_from(der).map_err(|_| SshKeyError::Invalid)?;
        match info.algorithm.oid.to_string().as_str() {
            // Khóa Ed25519 là một OCTET STRING 32 byte lồng bên trong.
            OID_ED25519 => match info.private_key.as_bytes() {
                [0x04, 0x20, seed @ ..] => {
                    let seed = seed.try_into().map_err(|_| SshKeyError::Invalid)?;
                    Self::from_seed(seed, "")
                }
                _ => Err(SshKeyError::Invalid),
            },
            OID_RSA => Self::from_rsa(RsaKeyPair::from_pkcs8(der)),
            OID_EC => {
                Self::from_ec_der(|curve| EcdsaKeyPair::from_pkcs8(curve.signing(), der).ok())
            }
            oid => Err(SshKeyError::UnsupportedType(oid.to_string())),
        }
    }

    /// Đường cong nằm trong DER: thử từng đường cong cho tới khi khớp.
    fn from_ec_der(read: impl Fn(Curve) -> Option<EcdsaKeyPair>) -> Result<Self, SshKeyError> {
        Curve::ALL
            .into_iter()
            .find_map(|curve| Some((curve, read(curve)?)))
            .ok_or(SshKeyError::Invalid)
            .and_then(|(curve, pair)| Self::from_ecdsa(curve, &pair))
    }

    fn from_ecdsa(curve: Curve, pair: &EcdsaKeyPair) -> Result<Self, SshKeyError> {
        use aws_lc_rs::encoding::AsBigEndian;
        let scalar: aws_lc_rs::encoding::EcPrivateKeyBin<'_> = pair
            .private_key()
            .as_be_bytes()
            .map_err(|_| SshKeyError::Invalid)?;
        let point = pair.public_key().as_ref().to_vec();
        let mut public_wire = Vec::with_capacity(180);
        push_ssh_string(&mut public_wire, curve.key_type().as_bytes());
        push_ssh_string(&mut public_wire, curve.id().as_bytes());
        push_ssh_string(&mut public_wire, &point);
        Ok(Self {
            secret: Secret::Ecdsa {
                curve,
                scalar: scalar.as_ref().to_vec(),
                point,
            },
            public_wire,
            comment: String::new(),
        })
    }

    fn from_openssh(key: &ssh_key::PrivateKey) -> Result<Self, SshKeyError> {
        let mut parsed = match key.key_data() {
            KeypairData::Ed25519(pair) => Self::from_seed(pair.private.to_bytes(), "")?,
            KeypairData::Rsa(pair) => Self::from_rsa_components(pair)?,
            KeypairData::Ecdsa(pair) => {
                let point = pair.public_key_bytes();
                let mut scalar = pair.private_key_bytes().to_vec();
                let curve = Curve::of_key_type(pair.algorithm().as_str().as_bytes());
                let parsed = curve.ok_or(SshKeyError::Invalid).and_then(|curve| {
                    EcdsaKeyPair::from_private_key_and_public_key(curve.signing(), &scalar, point)
                        .map_err(|_| SshKeyError::Invalid)
                        .and_then(|pair| Self::from_ecdsa(curve, &pair))
                });
                zeroize_slice(&mut scalar);
                parsed?
            }
            _ => return Err(SshKeyError::Invalid),
        };
        parsed.comment = comment_of(key);
        Ok(parsed)
    }

    /// Định dạng OpenSSH không lưu hai số mũ CRT, nên tính lại từ `d`, `p` và `q`.
    fn from_rsa_components(pair: &RsaKeypair) -> Result<Self, SshKeyError> {
        let (public, private) = (pair.public(), pair.private());
        let mut p = strip_zeros(private.p().as_bytes()).to_vec();
        let mut q = strip_zeros(private.q().as_bytes()).to_vec();
        let mut d = strip_zeros(private.d().as_bytes()).to_vec();
        let mut q_inv = strip_zeros(private.iqmp().as_bytes()).to_vec();
        let crt = |prime: &[u8]| -> Option<Vec<u8>> {
            let prime = BigUint::from_bytes_be(prime);
            let one = BigUint::from(1u8);
            (prime > one).then(|| (BigUint::from_bytes_be(&d) % (prime - one)).to_bytes_be())
        };
        let exponents = crt(&p).zip(crt(&q));
        let result = match exponents {
            Some((mut d_p, mut d_q)) => {
                let pair = RsaKeyPair::from_components(&KeyPairComponents {
                    public_key: PublicKeyComponents {
                        n: strip_zeros(public.n().as_bytes()),
                        e: strip_zeros(public.e().as_bytes()),
                    },
                    d: &d[..],
                    p: &p[..],
                    q: &q[..],
                    dP: &d_p[..],
                    dQ: &d_q[..],
                    qInv: &q_inv[..],
                });
                zeroize_slice(&mut d_p);
                zeroize_slice(&mut d_q);
                Self::from_rsa(pair)
            }
            None => Err(SshKeyError::Invalid),
        };
        for secret in [&mut p, &mut q, &mut d, &mut q_inv] {
            zeroize_slice(secret);
        }
        result
    }

    /// Khóa công khai dạng wire.
    pub fn public_wire(&self) -> &[u8] {
        &self.public_wire
    }

    /// Ký `data` cho `SSH_AGENTC_SIGN_REQUEST`; trả về signature blob chuẩn SSH.
    ///
    /// Khóa RSA chỉ ký bằng SHA-2; yêu cầu kiểu cũ `ssh-rsa` (SHA-1) bị từ chối.
    pub fn sign(&self, data: &[u8], flags: u32) -> Result<Vec<u8>, String> {
        let (name, signature) = match &self.secret {
            Secret::Ed25519(seed) => {
                let pair = Ed25519KeyPair::from_seed_unchecked(seed)
                    .map_err(|_| "Invalid Ed25519 key".to_string())?;
                (ED25519, pair.sign(data).as_ref().to_vec())
            }
            Secret::Rsa(der) => {
                let (name, encoding) = if flags & SSH_AGENT_RSA_SHA2_512 != 0 {
                    ("rsa-sha2-512", &RSA_PKCS1_SHA512)
                } else if flags & SSH_AGENT_RSA_SHA2_256 != 0 {
                    ("rsa-sha2-256", &RSA_PKCS1_SHA256)
                } else {
                    return Err("SHA-1 RSA signatures are not supported".to_string());
                };
                let pair =
                    RsaKeyPair::from_pkcs8(der).map_err(|_| "Invalid RSA key".to_string())?;
                let mut signature = vec![0u8; pair.public_modulus_len()];
                pair.sign(encoding, &SystemRandom::new(), data, &mut signature)
                    .map_err(|_| "RSA signing failed".to_string())?;
                (name, signature)
            }
            Secret::Ecdsa {
                curve,
                scalar,
                point,
            } => {
                let pair =
                    EcdsaKeyPair::from_private_key_and_public_key(curve.signing(), scalar, point)
                        .map_err(|_| "Invalid ECDSA key".to_string())?;
                let fixed = pair
                    .sign(&SystemRandom::new(), data)
                    .map_err(|_| "ECDSA signing failed".to_string())?;
                let (r, s) = fixed.as_ref().split_at(curve.scalar_len());
                let mut signature = Vec::with_capacity(fixed.as_ref().len() + 10);
                push_mpint(&mut signature, r);
                push_mpint(&mut signature, s);
                (curve.key_type(), signature)
            }
        };
        let mut blob = Vec::with_capacity(8 + name.len() + signature.len());
        push_ssh_string(&mut blob, name.as_bytes());
        push_ssh_string(&mut blob, &signature);
        Ok(blob)
    }
}

/// Kiểm tra `signature` (blob chuẩn SSH) của `data` bằng khóa công khai dạng wire.
/// Chữ ký SHA-1 và các loại khóa khác không được chấp nhận.
pub(crate) fn verify(public_wire: &[u8], data: &[u8], signature: &[u8]) -> Option<()> {
    let mut key = 0;
    let key_type = read_ssh_string(public_wire, &mut key)?;
    let mut sig = 0;
    let name = read_ssh_string(signature, &mut sig)?;
    let signature = read_ssh_string(signature, &mut sig)?;
    if key_type == ED25519.as_bytes() && name == key_type {
        let public = read_ssh_string(public_wire, &mut key)?;
        return UnparsedPublicKey::new(&aws_lc_rs::signature::ED25519, public)
            .verify(data, signature)
            .ok();
    }
    if key_type == RSA.as_bytes() {
        let algorithm = match name {
            b"rsa-sha2-256" => &RSA_PKCS1_2048_8192_SHA256,
            b"rsa-sha2-512" => &RSA_PKCS1_2048_8192_SHA512,
            _ => return None,
        };
        let e = strip_zeros(read_ssh_string(public_wire, &mut key)?);
        let n = strip_zeros(read_ssh_string(public_wire, &mut key)?);
        return RsaPublicKeyComponents { n, e }
            .verify(algorithm, data, signature)
            .ok();
    }
    let curve = Curve::of_key_type(key_type).filter(|_| name == key_type)?;
    let _curve_id = read_ssh_string(public_wire, &mut key)?;
    let point = read_ssh_string(public_wire, &mut key)?;
    let mut cursor = 0;
    let mut fixed = Vec::with_capacity(curve.scalar_len() * 2);
    for _ in 0..2 {
        let number = strip_zeros(read_ssh_string(signature, &mut cursor)?);
        let pad = curve.scalar_len().checked_sub(number.len())?;
        fixed.resize(fixed.len() + pad, 0);
        fixed.extend_from_slice(number);
    }
    UnparsedPublicKey::new(curve.verifying(), point)
        .verify(data, &fixed)
        .ok()
}

/// Đọc phần công khai của khóa riêng PEM, không giải mã passphrase.
pub fn inspect_private_key(text: &str) -> Result<SshKeyInfo, SshKeyError> {
    let encrypted = with_der(text, |label, der| match label {
        "OPENSSH PRIVATE KEY" => {
            let key = read_openssh(der)?;
            Ok(key.is_encrypted().then(|| SshKeyInfo {
                public_wire: key.public_key().to_bytes().ok(),
                comment: comment_of(&key),
                encrypted: true,
            }))
        }
        "ENCRYPTED PRIVATE KEY" => Ok(Some(SshKeyInfo {
            public_wire: None,
            comment: String::new(),
            encrypted: true,
        })),
        _ => Ok(None),
    })?;
    match encrypted {
        Some(info) => Ok(info),
        None => SshPrivateKey::parse(text, "").map(|key| SshKeyInfo {
            public_wire: Some(key.public_wire.clone()),
            comment: key.comment.clone(),
            encrypted: false,
        }),
    }
}

/// Điền khóa công khai và dấu vân tay của mục `SshKey` từ khóa riêng của nó.
///
/// Khóa công khai đã khớp thì giữ nguyên (kèm ghi chú); khi khóa riêng không đọc
/// được, mọi trường giữ nguyên.
pub fn complete_ssh_item(item: &mut VaultItem) {
    if item.category != Category::SshKey {
        return;
    }
    item.normalize_details();
    let Ok(info) = inspect_private_key(&item.ssh_private_key) else {
        return;
    };
    let known = item.ssh_public_key.split_whitespace().nth(1);
    let matches = |wire: &[u8]| known == Some(base64_encode(wire).as_str());
    if let Some(wire) = info.public_wire.as_deref().filter(|wire| matches(wire)) {
        item.ssh_fingerprint = fingerprint(wire);
        return;
    }
    // Phần mã hóa chứa ghi chú của khóa, và cả khóa công khai với PKCS#8.
    let decrypted = info
        .encrypted
        .then(|| SshPrivateKey::parse(&item.ssh_private_key, &item.password).ok())
        .flatten();
    let (wire, comment) = match (&decrypted, &info.public_wire) {
        (Some(key), _) => (&key.public_wire, &key.comment),
        (None, Some(wire)) => (wire, &info.comment),
        (None, None) => return,
    };
    item.ssh_fingerprint = fingerprint(wire);
    if !matches(wire) {
        let comment = if comment.is_empty() {
            &item.username
        } else {
            comment
        };
        item.ssh_public_key = public_key_line(wire, comment);
    }
}

/// Sinh cặp khóa SSH mới. RSA có thể mất vài giây.
pub fn generate_ssh_keypair(
    algorithm: SshKeyAlgorithm,
    comment: &str,
) -> Result<GeneratedSshKey, String> {
    let comment = match comment.trim() {
        "" => "user@secure-vault",
        comment => comment,
    };
    let size = match algorithm {
        SshKeyAlgorithm::Ed25519 => {
            let mut seed = [0u8; 32];
            random_bytes(&mut seed);
            let pem = ed25519_pem(&seed, comment);
            let key = SshPrivateKey::from_seed(seed, comment);
            zeroize_slice(&mut seed);
            let key = key.map_err(|e| e.message().to_string())?;
            return Ok(generated(&key, pem?, comment));
        }
        SshKeyAlgorithm::Rsa3072 => KeySize::Rsa3072,
        SshKeyAlgorithm::Rsa4096 => KeySize::Rsa4096,
    };
    let key = SshPrivateKey::from_rsa(RsaKeyPair::generate(size))
        .map_err(|_| "RSA key generation failed".to_string())?;
    let Secret::Rsa(der) = &key.secret else {
        return Err("RSA key generation failed".to_string());
    };
    let mut pem = PrivateKeyPem {
        label: "PRIVATE KEY".to_string(),
        headers: Vec::new(),
        body: base64_encode(der),
    };
    let text = pem.to_string();
    zeroize_string(&mut pem.body);
    Ok(generated(&key, text, comment))
}

fn generated(key: &SshPrivateKey, private_key_pem: String, comment: &str) -> GeneratedSshKey {
    GeneratedSshKey {
        public_key_openssh: public_key_line(&key.public_wire, comment),
        fingerprint_sha256: fingerprint(&key.public_wire),
        private_key_pem,
    }
}

fn ed25519_pem(seed: &[u8; 32], comment: &str) -> Result<String, String> {
    let pair = ssh_key::private::Ed25519Keypair {
        public: {
            let pair = Ed25519KeyPair::from_seed_unchecked(seed)
                .map_err(|_| "Invalid Ed25519 seed".to_string())?;
            let public: [u8; 32] = pair
                .public_key()
                .as_ref()
                .try_into()
                .map_err(|_| "Invalid Ed25519 key".to_string())?;
            ssh_key::public::Ed25519PublicKey(public)
        },
        private: ssh_key::private::Ed25519PrivateKey::from_bytes(seed),
    };
    let key = ssh_key::PrivateKey::new(KeypairData::Ed25519(pair), comment)
        .and_then(|key| key.to_bytes())
        .map_err(|e| e.to_string())?;
    let mut pem = PrivateKeyPem {
        label: "OPENSSH PRIVATE KEY".to_string(),
        headers: Vec::new(),
        body: base64_encode(&key),
    };
    let text = pem.to_string();
    zeroize_string(&mut pem.body);
    Ok(text)
}

/// Giải base64 khối PEM trong `text` rồi gọi `f(nhãn, nội dung)`; xóa trắng bản tạm.
fn with_der<T>(
    text: &str,
    f: impl FnOnce(&str, &[u8]) -> Result<T, SshKeyError>,
) -> Result<T, SshKeyError> {
    let Some((mut pem, _)) = PrivateKeyPem::find(text) else {
        return Err(if text.contains("PuTTY-User-Key-File") {
            SshKeyError::PuttyFormat
        } else {
            SshKeyError::Invalid
        });
    };
    let der = base64_decode(&pem.body);
    zeroize_string(&mut pem.body);
    if !pem.headers.is_empty() {
        return Err(SshKeyError::LegacyEncryption);
    }
    let mut der = der.map_err(|_| SshKeyError::Invalid)?;
    let result = f(&pem.label, &der);
    zeroize_slice(&mut der);
    result
}

/// Đọc `openssh-key-v1`, từ chối sớm loại khóa không hỗ trợ (kể cả khi có mã hóa).
fn read_openssh(der: &[u8]) -> Result<ssh_key::PrivateKey, SshKeyError> {
    match openssh_key_type(der) {
        Some(name)
            if matches!(name, ED25519 | RSA) || Curve::of_key_type(name.as_bytes()).is_some() =>
        {
            ssh_key::PrivateKey::from_bytes(der).map_err(|_| SshKeyError::Invalid)
        }
        Some(other) => Err(SshKeyError::UnsupportedType(other.to_string())),
        None => Err(SshKeyError::Invalid),
    }
}

/// Tên loại khóa trong phần công khai (không mã hóa) của `openssh-key-v1`.
fn openssh_key_type(der: &[u8]) -> Option<&str> {
    let data = der.strip_prefix(b"openssh-key-v1\0")?;
    let mut cursor = 0;
    for _cipher_kdf_options in 0..3 {
        read_ssh_string(data, &mut cursor)?;
    }
    cursor += 4; // Số khóa.
    let public = read_ssh_string(data, &mut cursor)?;
    std::str::from_utf8(read_ssh_string(public, &mut 0)?).ok()
}

fn comment_of(key: &ssh_key::PrivateKey) -> String {
    key.comment().to_string()
}

fn unsupported_label(label: &str) -> SshKeyError {
    SshKeyError::UnsupportedType(match label {
        "DSA PRIVATE KEY" => "DSA".to_string(),
        other => other.to_string(),
    })
}

/// Dấu vân tay `SHA256:<base64>` của khóa công khai dạng wire.
pub fn fingerprint(public_wire: &[u8]) -> String {
    let digest = base64_encode(&sha256(public_wire));
    format!("SHA256:{}", digest.trim_end_matches('='))
}

fn public_key_line(public_wire: &[u8], comment: &str) -> String {
    let mut cursor = 0;
    let name = read_ssh_string(public_wire, &mut cursor).unwrap_or_default();
    format!(
        "{} {} {}",
        String::from_utf8_lossy(name),
        base64_encode(public_wire),
        comment.trim()
    )
    .trim_end()
    .to_string()
}

fn ed25519_wire(public: &[u8]) -> Vec<u8> {
    let mut wire = Vec::with_capacity(51);
    push_ssh_string(&mut wire, ED25519.as_bytes());
    push_ssh_string(&mut wire, public);
    wire
}

fn strip_zeros(bytes: &[u8]) -> &[u8] {
    let zeros = bytes.iter().take_while(|b| **b == 0).count();
    &bytes[zeros..]
}

pub(crate) fn push_ssh_string(buf: &mut Vec<u8>, bytes: &[u8]) {
    buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    buf.extend_from_slice(bytes);
}

/// Ghi số nguyên dương: thêm byte 0 khi bit cao nhất là 1.
fn push_mpint(buf: &mut Vec<u8>, bytes: &[u8]) {
    let bytes = strip_zeros(bytes);
    let pad = bytes.first().is_some_and(|b| b & 0x80 != 0);
    buf.extend_from_slice(&((bytes.len() + usize::from(pad)) as u32).to_be_bytes());
    if pad {
        buf.push(0);
    }
    buf.extend_from_slice(bytes);
}

pub(crate) fn read_ssh_string<'a>(data: &'a [u8], cursor: &mut usize) -> Option<&'a [u8]> {
    let header = data.get(*cursor..)?.get(..4)?;
    let len = u32::from_be_bytes(header.try_into().ok()?) as usize;
    let payload = data.get(*cursor + 4..)?.get(..len)?;
    *cursor += 4 + len;
    Some(payload)
}
