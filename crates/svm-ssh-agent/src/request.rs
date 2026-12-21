//! Đọc mục đích của một yêu cầu ký: kết nối SSH tới máy nào, hay ký Git commit.

use std::path::PathBuf;

use svm_crypto::base64_encode;
use svm_ipc::PeerInfo;

use crate::key::{fingerprint, read_ssh_string, verify};

/// Chữ ký được dùng vào việc gì, theo nội dung được ký.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignPurpose {
    /// Đăng nhập SSH; `user` là tài khoản trên máy chủ.
    Login { user: String },
    /// Ký Git commit hoặc tag.
    Git,
    /// Ký dữ liệu khác bằng `ssh-keygen -Y sign`, với namespace đã chọn.
    Data { namespace: String },
    /// Không nhận ra nội dung.
    Unknown,
}

/// Máy chủ SSH đã chứng minh khóa của nó cho kết nối này (`session-bind@openssh.com`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundHost {
    /// Tên trong `known_hosts`; rỗng khi không có hoặc tên đã bị băm.
    pub name: String,
    pub fingerprint: String,
}

/// Một yêu cầu ký đang chờ người dùng.
#[derive(Debug, Clone)]
pub struct SignRequest {
    /// Tên mục chứa khóa.
    pub key_title: String,
    pub fingerprint: String,
    pub purpose: SignPurpose,
    pub host: Option<BoundHost>,
    /// Yêu cầu đến qua agent forwarding: từ một máy khác, không phải từ máy này.
    pub forwarded: bool,
    pub peer: PeerInfo,
    /// Khóa được đặt luôn hỏi: không được nhớ phê duyệt.
    pub always_ask: bool,
}

/// Phiên SSH mà client đã gắn vào kết nối agent.
struct Binding {
    session_id: Vec<u8>,
    host: BoundHost,
}

/// Một kết nối tới agent: tiến trình gọi và các phiên SSH nó đã khai báo.
pub struct AgentClient {
    pub peer: PeerInfo,
    bindings: Vec<Binding>,
    /// Kết nối đã được khai là đường chuyển tiếp. Không bao giờ trở lại `false`: `ssh`
    /// trên máy này khai trước, còn các phiên sau do máy ở xa khai và có thể nói khác.
    forwarded: bool,
}

impl AgentClient {
    pub fn new(peer: PeerInfo) -> Self {
        Self {
            peer,
            bindings: Vec::new(),
            forwarded: false,
        }
    }

    pub(crate) fn is_forwarded(&self) -> bool {
        self.forwarded
    }

    /// Xử lý phần thân của `session-bind@openssh.com`. Chỉ nhận khi máy chủ đã ký đúng
    /// mã phiên, nên client không thể tự khai một máy chủ khác.
    pub(crate) fn bind_session(&mut self, body: &[u8]) -> Option<()> {
        const MAX_BINDINGS: usize = 16;
        let mut cursor = 0;
        let host_key = read_ssh_string(body, &mut cursor)?;
        let session_id = read_ssh_string(body, &mut cursor)?;
        let signature = read_ssh_string(body, &mut cursor)?;
        // Ghi nhận cả khi phiên không gắn được: khai báo này chỉ làm quy tắc chặt hơn.
        self.forwarded |= *body.get(cursor)? != 0;
        if session_id.is_empty() || self.bindings.len() >= MAX_BINDINGS {
            return None;
        }
        verify(host_key, session_id, signature)?;
        self.bindings.push(Binding {
            session_id: session_id.to_vec(),
            host: BoundHost {
                name: known_host_name(host_key).unwrap_or_default(),
                fingerprint: fingerprint(host_key),
            },
        });
        Some(())
    }

    /// Mục đích và máy chủ của dữ liệu sắp ký.
    pub(crate) fn describe(&self, data: &[u8]) -> (SignPurpose, Option<BoundHost>) {
        if let Some(rest) = data.strip_prefix(b"SSHSIG") {
            let namespace = read_ssh_string(rest, &mut 0).unwrap_or_default();
            let purpose = match namespace {
                b"git" => SignPurpose::Git,
                other => SignPurpose::Data {
                    namespace: String::from_utf8_lossy(other).into_owned(),
                },
            };
            return (purpose, None);
        }
        let Some((session_id, user)) = login_request(data) else {
            return (SignPurpose::Unknown, None);
        };
        let host = self
            .bindings
            .iter()
            .rev()
            .find(|b| b.session_id == session_id)
            .map(|b| b.host.clone());
        (SignPurpose::Login { user }, host)
    }
}

/// `(mã phiên, tài khoản)` của gói `SSH_MSG_USERAUTH_REQUEST` (RFC 4252, mục 7).
fn login_request(data: &[u8]) -> Option<(&[u8], String)> {
    const SSH_MSG_USERAUTH_REQUEST: u8 = 50;
    let mut cursor = 0;
    let session_id = read_ssh_string(data, &mut cursor)?;
    if *data.get(cursor)? != SSH_MSG_USERAUTH_REQUEST {
        return None;
    }
    cursor += 1;
    let user = read_ssh_string(data, &mut cursor)?;
    let _service = read_ssh_string(data, &mut cursor)?;
    let method = read_ssh_string(data, &mut cursor)?;
    method
        .starts_with(b"publickey")
        .then(|| (session_id, String::from_utf8_lossy(user).into_owned()))
}

/// Tên máy chủ có khóa `host_key` trong `known_hosts`.
fn known_host_name(host_key: &[u8]) -> Option<String> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let files = home
        .map(|home| PathBuf::from(home).join(".ssh").join("known_hosts"))
        .into_iter()
        .chain([PathBuf::from("/etc/ssh/ssh_known_hosts")]);
    files
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .find_map(|text| find_known_host(&text, host_key))
}

fn find_known_host(text: &str, host_key: &[u8]) -> Option<String> {
    let encoded = base64_encode(host_key);
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        // `@revoked` và `@cert-authority` không phải là khóa của một máy chủ.
        let hosts = words.next().filter(|w| !w.starts_with(['#', '@', '|']))?;
        (words.nth(1)? == encoded).then(|| hosts.split(',').next().unwrap_or(hosts).to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key::push_ssh_string;

    #[test]
    fn purposes_are_read_from_the_signed_data() {
        let client = AgentClient::new(PeerInfo {
            pid: 1,
            name: "ssh".into(),
            exe: String::new(),
            parent: String::new(),
            process_key: "1:1".into(),
            scope: "tty:1:1".into(),
        });
        let sshsig = |namespace: &[u8]| {
            let mut data = b"SSHSIG".to_vec();
            push_ssh_string(&mut data, namespace);
            client.describe(&data).0
        };
        assert_eq!(sshsig(b"git"), SignPurpose::Git);
        assert_eq!(
            sshsig(b"file"),
            SignPurpose::Data {
                namespace: "file".into()
            }
        );
        let mut login = Vec::new();
        push_ssh_string(&mut login, b"session");
        login.push(50);
        for part in [&b"deploy"[..], b"ssh-connection", b"publickey"] {
            push_ssh_string(&mut login, part);
        }
        let user = "deploy".to_string();
        assert_eq!(client.describe(&login), (SignPurpose::Login { user }, None));
        for junk in [&b""[..], b"SSH", &login[..14]] {
            assert_eq!(client.describe(junk).0, SignPurpose::Unknown);
        }
    }

    #[test]
    fn known_hosts_give_a_plain_name_only() {
        let key = b"host key";
        let encoded = base64_encode(key);
        let text = format!(
            "# note\n|1|aa=|bb= ssh-ed25519 {encoded}\n@revoked bad ssh-ed25519 {encoded}\nother ssh-ed25519 AAAA\ngit.example.com,10.0.0.1 ssh-ed25519 {encoded} comment\n"
        );
        assert_eq!(
            find_known_host(&text, key).as_deref(),
            Some("git.example.com")
        );
        assert_eq!(find_known_host("", key), None);
    }

    #[test]
    fn a_forwarded_connection_stays_forwarded() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let host = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let mut host_key = Vec::new();
        push_ssh_string(&mut host_key, b"ssh-ed25519");
        push_ssh_string(&mut host_key, host.public_key().as_ref());
        let bind = |session: &[u8], forwarded: u8, valid: bool| {
            let mut signature = Vec::new();
            push_ssh_string(&mut signature, b"ssh-ed25519");
            let signed = if valid { session } else { b"other" };
            push_ssh_string(&mut signature, host.sign(signed).as_ref());
            let mut body = Vec::new();
            for part in [&host_key[..], session, &signature] {
                push_ssh_string(&mut body, part);
            }
            body.push(forwarded);
            body
        };
        let client = || {
            AgentClient::new(PeerInfo {
                pid: 1,
                name: "ssh".into(),
                exe: String::new(),
                parent: String::new(),
                process_key: "1:1".into(),
                scope: "tty:1:1".into(),
            })
        };

        let mut local = client();
        assert!(local.bind_session(&bind(b"one", 0, true)).is_some());
        assert!(!local.is_forwarded());

        // The remote machine binds its own, last hop as not forwarded.
        let mut remote = client();
        assert!(remote.bind_session(&bind(b"one", 1, true)).is_some());
        assert!(remote.bind_session(&bind(b"two", 0, true)).is_some());
        assert!(remote.is_forwarded());

        // A binding that cannot be checked still says where requests come from.
        let mut unknown = client();
        assert!(unknown.bind_session(&bind(b"one", 1, false)).is_none());
        assert!(unknown.is_forwarded());
    }
}
