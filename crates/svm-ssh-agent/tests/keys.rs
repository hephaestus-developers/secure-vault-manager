//! Reads real keys written by `ssh-keygen` and OpenSSL, and serves them to
//! the real OpenSSH tools.

use aws_lc_rs::signature::{
    RsaPublicKeyComponents, UnparsedPublicKey, VerificationAlgorithm, ECDSA_P256_SHA256_FIXED,
    ECDSA_P384_SHA384_FIXED, ECDSA_P521_SHA512_FIXED, ED25519, RSA_PKCS1_2048_8192_SHA256,
    RSA_PKCS1_2048_8192_SHA512,
};
use svm_crypto::{base64_decode, base64_encode};
use svm_domain::{Category, VaultItem};
use svm_ssh_agent::key::fingerprint;
use svm_ssh_agent::*;

const PASSPHRASE: &str = "secret";

/// The private and public halves of a fixture.
macro_rules! fixture {
    ($name:literal) => {
        (
            include_str!(concat!("fixtures/", $name, ".pem")),
            include_str!(concat!("fixtures/", $name, ".pub")),
        )
    };
}

fn wire(public_line: &str) -> Vec<u8> {
    base64_decode(public_line.split_whitespace().nth(1).expect("base64")).expect("wire")
}

/// Splits a blob into its length-prefixed strings.
fn strings(mut blob: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    while !blob.is_empty() {
        let len = u32::from_be_bytes(blob[..4].try_into().unwrap()) as usize;
        out.push(&blob[4..4 + len]);
        blob = &blob[4 + len..];
    }
    out
}

/// Signs with `key` and checks the signature against the public key `wire`.
fn check_signature(key: &SshPrivateKey, wire: &[u8], flags: u32) {
    let data = b"session data";
    let blob = key.sign(data, flags).expect("sign");
    let [name, signature] = strings(&blob)[..] else {
        panic!("two strings expected");
    };
    match strings(wire)[..] {
        [b"ssh-ed25519", public] => {
            assert_eq!(name, b"ssh-ed25519");
            UnparsedPublicKey::new(&ED25519, public)
                .verify(data, signature)
                .expect("ed25519 signature");
        }
        [b"ssh-rsa", e, n] => {
            let (expected, algorithm) = match flags {
                4 => ("rsa-sha2-512", &RSA_PKCS1_2048_8192_SHA512),
                _ => ("rsa-sha2-256", &RSA_PKCS1_2048_8192_SHA256),
            };
            assert_eq!(name, expected.as_bytes());
            let n = n.strip_prefix(&[0]).unwrap_or(n);
            RsaPublicKeyComponents { n, e }
                .verify(algorithm, data, signature)
                .expect("rsa signature");
        }
        [kind, _, point] if kind.starts_with(b"ecdsa-sha2-") => {
            assert_eq!(name, kind);
            let (algorithm, len): (&dyn VerificationAlgorithm, usize) = match kind {
                b"ecdsa-sha2-nistp256" => (&ECDSA_P256_SHA256_FIXED, 32),
                b"ecdsa-sha2-nistp384" => (&ECDSA_P384_SHA384_FIXED, 48),
                _ => (&ECDSA_P521_SHA512_FIXED, 66),
            };
            let mut fixed = Vec::new();
            for number in strings(signature) {
                let number = number.strip_prefix(&[0]).unwrap_or(number);
                fixed.resize(fixed.len() + len - number.len(), 0);
                fixed.extend_from_slice(number);
            }
            UnparsedPublicKey::new(algorithm, point)
                .verify(data, &fixed)
                .expect("ecdsa signature");
        }
        _ => panic!("unknown key type"),
    }
}

#[test]
fn every_format_is_read_and_signs() {
    for (name, (pem, public), passphrase) in [
        ("ed25519", fixture!("ed25519"), ""),
        (
            "ed25519_passphrase",
            fixture!("ed25519_passphrase"),
            PASSPHRASE,
        ),
        ("ed25519_pkcs8", fixture!("ed25519_pkcs8"), ""),
        ("rsa", fixture!("rsa"), ""),
        ("rsa_passphrase", fixture!("rsa_passphrase"), PASSPHRASE),
        ("rsa_pkcs1", fixture!("rsa_pkcs1"), ""),
        ("rsa_pkcs8", fixture!("rsa_pkcs8"), ""),
        (
            "rsa_pkcs8_passphrase",
            fixture!("rsa_pkcs8_passphrase"),
            PASSPHRASE,
        ),
        ("ecdsa", fixture!("ecdsa"), ""),
        ("ecdsa_p384", fixture!("ecdsa_p384"), ""),
        ("ecdsa_p521", fixture!("ecdsa_p521"), ""),
        ("ecdsa_passphrase", fixture!("ecdsa_passphrase"), PASSPHRASE),
        ("ecdsa_sec1", fixture!("ecdsa_sec1"), ""),
        ("ecdsa_pkcs8", fixture!("ecdsa_pkcs8"), ""),
    ] {
        let wire = wire(public);
        // As a one-line input leaves it.
        let flat = pem.replace('\n', " ");
        let key = SshPrivateKey::parse(&flat, passphrase)
            .unwrap_or_else(|e| panic!("{name}: {}", e.message()));
        assert_eq!(key.public_wire(), wire, "{name}");
        check_signature(&key, &wire, 2);
        check_signature(&key, &wire, 4);
        if name.starts_with("rsa") {
            assert!(key.sign(b"x", 0).is_err(), "{name}: SHA-1");
        }

        let info = inspect_private_key(pem).expect(name);
        assert_eq!(info.encrypted, !passphrase.is_empty(), "{name}");
        if name != "rsa_pkcs8_passphrase" {
            assert_eq!(info.public_wire.as_deref(), Some(&wire[..]), "{name}");
            let expected = match name {
                "ecdsa_p384" | "ecdsa_pkcs8" => "ECDSA P-384",
                "ecdsa_p521" => "ECDSA P-521",
                _ if name.starts_with("ecdsa") => "ECDSA P-256",
                _ if name.starts_with("rsa") => "RSA 2048",
                _ => "Ed25519",
            };
            assert_eq!(info.name().as_deref(), Some(expected), "{name}");
        }
    }
}

#[test]
fn unusable_keys_say_why() {
    let error = |pem: &str, passphrase: &str| SshPrivateKey::parse(pem, passphrase).err();
    for (pem, _) in [
        fixture!("ed25519_passphrase"),
        fixture!("rsa_passphrase"),
        fixture!("rsa_pkcs8_passphrase"),
    ] {
        assert_eq!(error(pem, ""), Some(SshKeyError::PassphraseRequired));
        assert_eq!(error(pem, "wrong"), Some(SshKeyError::WrongPassphrase));
    }
    assert_eq!(
        error(fixture!("rsa_pkcs1_legacy").0, PASSPHRASE),
        Some(SshKeyError::LegacyEncryption)
    );
    assert_eq!(
        error(fixture!("rsa_1024").0, ""),
        Some(SshKeyError::RsaTooShort)
    );
    assert_eq!(
        error(
            "-----BEGIN DSA PRIVATE KEY-----\nAAAA\n-----END DSA PRIVATE KEY-----",
            ""
        ),
        Some(SshKeyError::UnsupportedType("DSA".into()))
    );
    assert_eq!(
        error("PuTTY-User-Key-File-3: ssh-ed25519", ""),
        Some(SshKeyError::PuttyFormat)
    );
    let (pem, _) = fixture!("rsa");
    let body = pem.lines().nth(5).unwrap();
    for broken in [
        "",
        "nonsense",
        &pem.replace(body, ""),
        &pem.replace(body, &"A".repeat(70)),
    ] {
        assert_eq!(error(broken, ""), Some(SshKeyError::Invalid));
    }
}

#[test]
fn generated_keys_are_read_back() {
    for algorithm in SshKeyAlgorithm::ALL {
        let generated = generate_ssh_keypair(algorithm, "ci@example.com").expect("generate");
        let key = SshPrivateKey::parse(&generated.private_key_pem, "").expect("parse");
        let wire = wire(&generated.public_key_openssh);
        assert_eq!(key.public_wire(), wire);
        assert_eq!(generated.fingerprint_sha256, fingerprint(&wire));
        assert!(generated.public_key_openssh.ends_with(" ci@example.com"));
        check_signature(&key, &wire, 4);
        let info = inspect_private_key(&generated.private_key_pem).expect("inspect");
        assert_eq!(info.name().as_deref(), Some(algorithm.name()));
    }
}

fn item(id: &str, pem: &str, passphrase: &str) -> VaultItem {
    VaultItem {
        id: id.into(),
        title: id.into(),
        category: Category::SshKey,
        ssh_private_key: pem.into(),
        password: passphrase.into(),
        ..Default::default()
    }
}

#[test]
fn items_get_their_public_key_from_the_private_one() {
    let (pem, public) = fixture!("rsa_pkcs8_passphrase");
    let mut ssh = item("a", pem, PASSPHRASE);
    complete_ssh_item(&mut ssh);
    assert_eq!(wire(&ssh.ssh_public_key), wire(public));
    assert_eq!(ssh.ssh_fingerprint, fingerprint(&wire(public)));

    // A matching public key keeps its comment; one of another key is replaced.
    let (pem, public) = fixture!("ed25519");
    let mut ssh = item("b", pem, "");
    ssh.ssh_public_key = format!("ssh-ed25519 {} mine", base64_encode(&wire(public)));
    let mine = ssh.ssh_public_key.clone();
    complete_ssh_item(&mut ssh);
    assert_eq!(ssh.ssh_public_key, mine);
    ssh.ssh_public_key = fixture!("rsa").1.into();
    complete_ssh_item(&mut ssh);
    assert_eq!(ssh.ssh_public_key, public.trim());

    // Nothing is touched when the key cannot be read.
    let mut ssh = item("c", "nonsense", "");
    ssh.ssh_public_key = mine.clone();
    complete_ssh_item(&mut ssh);
    assert_eq!(ssh.ssh_public_key, mine);
}

#[test]
fn status_counts_usable_keys_and_lists_the_others() {
    let agent = SshAgentServer::with_socket_path("/nonexistent/agent.sock");
    let mut items = vec![
        item("good", fixture!("rsa").0, ""),
        item("locked", fixture!("ed25519_passphrase").0, ""),
        item("public only", "", ""),
        VaultItem {
            trashed: true,
            ..item("gone", "nonsense", "")
        },
    ];
    let status = |agent: &SshAgentServer| {
        svm_domain::JsonValue::parse(&agent.status_json()).expect("status json")
    };
    agent.sync_keys(true, &items, false);
    let json = status(&agent);
    assert_eq!(json.get_i64_or("loaded_keys", -1), 1);
    let problems = json.get("problems").and_then(|p| p.as_array()).unwrap();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].get_str_or("id", ""), "locked");
    assert_eq!(
        problems[0].get_str_or("reason", ""),
        SshKeyError::PassphraseRequired.message()
    );

    items[1].password = PASSPHRASE.into();
    agent.sync_keys(true, &items, false);
    assert_eq!(status(&agent).get_i64_or("loaded_keys", -1), 2);
    agent.sync_keys(false, &items, false);
    assert_eq!(status(&agent).get_i64_or("loaded_keys", -1), 0);
}

/// `ssh-add` lists the keys and `ssh-keygen -Y` signs with them through the
/// agent. Skipped where OpenSSH is not installed.
#[cfg(unix)]
#[test]
fn openssh_tools_use_the_agent() {
    use std::process::Command;

    if Command::new("ssh-keygen").arg("-?").output().is_err()
        || Command::new("ssh-add").arg("-?").output().is_err()
    {
        eprintln!("OpenSSH not found, skipping");
        return;
    }
    let short_id = &svm_crypto::generate_uuid_v4()[..8];
    // macOS `sun_path` is limited to 104 bytes and `$TMPDIR` under `/var/folders/...` is ~50 bytes,
    // so keep the Unix socket path short under `/tmp`.
    let base_tmp = if std::env::temp_dir().to_string_lossy().len() > 40 {
        std::path::PathBuf::from("/tmp")
    } else {
        std::env::temp_dir()
    };
    let dir = base_tmp.join(format!("svm-{short_id}"));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let socket = dir.join("agent.sock");
    let keys = [
        ("ed", fixture!("ed25519_passphrase")),
        ("rsa", fixture!("rsa_passphrase")),
        ("ecdsa", fixture!("ecdsa_passphrase")),
    ];
    let items = keys.map(|(name, (pem, _))| item(name, pem, PASSPHRASE));
    let mut agent = SshAgentServer::with_socket_path(socket.to_str().unwrap());
    agent.sync_keys(true, &items, false);
    assert!(
        agent.start(),
        "agent failed to start: {}",
        agent.status_json()
    );

    let run = |command: &mut Command| {
        let out = command.env("SSH_AUTH_SOCK", &socket).output().expect("run");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let errors = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{command:?}: {text}{errors}");
        text
    };
    let listed = run(Command::new("ssh-add").arg("-L"));
    let message = dir.join("message");
    for (name, (_, public)) in keys {
        let blob = public.split_whitespace().nth(1).unwrap();
        assert!(listed.contains(blob), "{name} not listed: {listed}");

        let key_file = dir.join(format!("{name}.pub"));
        std::fs::write(&key_file, public).unwrap();
        std::fs::write(&message, "hello").unwrap();
        let signature = dir.join("message.sig");
        let _ = std::fs::remove_file(&signature);
        run(Command::new("ssh-keygen")
            .args(["-Y", "sign", "-n", "file", "-f"])
            .args([&key_file, &message]));
        run(Command::new("ssh-keygen")
            .args(["-Y", "check-novalidate", "-n", "file", "-s"])
            .arg(&signature)
            .stdin(std::fs::File::open(&message).unwrap()));
    }
    agent.stop();
    let _ = std::fs::remove_dir_all(&dir);
}
