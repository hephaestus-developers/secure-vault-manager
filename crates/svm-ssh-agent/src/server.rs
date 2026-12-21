//! Trình phục vụ daemon thực tương thích giao thức OpenSSH Agent (`draft-miller-ssh-agent`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use svm_crypto::{sha256, zeroize_slice};
use svm_domain::{Category, JsonValue, SshAgentMode, VaultItem};
use svm_ipc::{LocalServer, LocalStream, StoppingConnections};

use crate::key::{fingerprint, push_ssh_string, read_ssh_string, SshKeyError, SshPrivateKey};
use crate::request::{AgentClient, SignRequest};

const SSH_AGENT_FAILURE: u8 = 5;
const SSH_AGENT_SUCCESS: u8 = 6;
const SSH_AGENTC_REQUEST_IDENTITIES: u8 = 11;
const SSH_AGENT_IDENTITIES_ANSWER: u8 = 12;
const SSH_AGENTC_SIGN_REQUEST: u8 = 13;
const SSH_AGENT_SIGN_RESPONSE: u8 = 14;
const SSH_AGENTC_EXTENSION: u8 = 27;

/// Pipe mà OpenSSH trên Windows dùng khi không đặt `SSH_AUTH_SOCK`.
#[cfg(windows)]
const WINDOWS_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";

/// Một mục khóa SSH của kho: khóa đã giải mã, hoặc lý do không nạp được.
#[derive(Clone)]
pub struct AgentKey {
    item_id: String,
    comment: String,
    always_ask: bool,
    /// Băm của PEM và passphrase: không đổi thì không giải mã lại (bcrypt rất chậm).
    source: [u8; 32],
    key: Result<Arc<SshPrivateKey>, SshKeyError>,
}

/// Callback xác nhận người dùng khi SSH Agent ký yêu cầu từ client.
pub type SshApprovalCallback = Arc<dyn Fn(&SignRequest) -> bool + Send + Sync>;

/// Trạng thái chia sẻ giữa tiến trình chính và luồng lắng nghe socket SSH Agent.
pub struct SshAgentSharedState {
    pub unlocked: AtomicBool,
    pub prompt_approval: AtomicBool,
    pub keys: Mutex<Vec<AgentKey>>,
    pub approval_cb: Mutex<Option<SshApprovalCallback>>,
}

/// Xử lý một bản tin OpenSSH Agent đơn lẻ và trả về gói phản hồi wire format `[type][payload]`.
pub fn handle_agent_message(
    msg: &[u8],
    shared: &SshAgentSharedState,
    client: &mut AgentClient,
) -> Vec<u8> {
    let Some(&msg_type) = msg.first() else {
        return vec![SSH_AGENT_FAILURE];
    };
    let body = &msg[1..];
    let is_unlocked = shared.unlocked.load(Ordering::SeqCst);

    match msg_type {
        SSH_AGENTC_REQUEST_IDENTITIES => {
            if !is_unlocked {
                let mut out = Vec::with_capacity(5);
                out.push(SSH_AGENT_IDENTITIES_ANSWER);
                out.extend_from_slice(&0u32.to_be_bytes());
                return out;
            }
            let guard = shared.keys.lock().unwrap_or_else(|e| e.into_inner());
            let usable: Vec<_> = guard
                .iter()
                .filter_map(|k| Some((k.key.as_ref().ok()?, &k.comment)))
                .collect();
            let mut out = Vec::with_capacity(16 + usable.len() * 96);
            out.push(SSH_AGENT_IDENTITIES_ANSWER);
            out.extend_from_slice(&(usable.len() as u32).to_be_bytes());
            for (key, comment) in usable {
                push_ssh_string(&mut out, key.public_wire());
                push_ssh_string(&mut out, comment.as_bytes());
            }
            out
        }
        SSH_AGENTC_SIGN_REQUEST => {
            if !is_unlocked {
                return vec![SSH_AGENT_FAILURE];
            }
            let mut cur = 0usize;
            let Some(key_blob) = read_ssh_string(body, &mut cur) else {
                return vec![SSH_AGENT_FAILURE];
            };
            let Some(data_to_sign) = read_ssh_string(body, &mut cur) else {
                return vec![SSH_AGENT_FAILURE];
            };
            // Cờ chọn hàm băm cho RSA; client cũ có thể bỏ trống.
            let flags = body
                .get(cur..cur + 4)
                .and_then(|b| b.try_into().ok())
                .map_or(0, u32::from_be_bytes);
            let find = || {
                let guard = shared.keys.lock().unwrap_or_else(|e| e.into_inner());
                guard.iter().find_map(|k| {
                    let key = k.key.as_ref().ok()?;
                    (key.public_wire() == key_blob)
                        .then(|| (Arc::clone(key), k.comment.clone(), k.always_ask))
                })
            };
            let Some((key, comment, always_ask)) = find() else {
                return vec![SSH_AGENT_FAILURE];
            };

            if always_ask || shared.prompt_approval.load(Ordering::SeqCst) {
                let cb_opt = shared
                    .approval_cb
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                // Bắt buộc phê duyệt mà không có nơi để hỏi thì từ chối.
                let (purpose, host) = client.describe(data_to_sign);
                let request = SignRequest {
                    key_title: comment,
                    fingerprint: fingerprint(key_blob),
                    purpose,
                    host,
                    forwarded: client.is_forwarded(),
                    peer: client.peer.clone(),
                    always_ask,
                };
                let approved = cb_opt.is_some_and(|cb| cb(&request));
                if !approved {
                    return vec![SSH_AGENT_FAILURE];
                }
                // Kho có thể đã khóa, hoặc khóa SSH đã bị xóa, trong lúc chờ phê duyệt.
                if !shared.unlocked.load(Ordering::SeqCst) || find().is_none() {
                    return vec![SSH_AGENT_FAILURE];
                }
            }

            match key.sign(data_to_sign, flags) {
                Ok(sig_blob) => {
                    let mut out = Vec::with_capacity(5 + sig_blob.len());
                    out.push(SSH_AGENT_SIGN_RESPONSE);
                    push_ssh_string(&mut out, &sig_blob);
                    out
                }
                Err(_) => vec![SSH_AGENT_FAILURE],
            }
        }
        SSH_AGENTC_EXTENSION => {
            let mut cursor = 0;
            let bound = read_ssh_string(body, &mut cursor)
                .filter(|name| *name == b"session-bind@openssh.com")
                .and_then(|_| client.bind_session(&body[cursor..]));
            vec![bound.map_or(SSH_AGENT_FAILURE, |()| SSH_AGENT_SUCCESS)]
        }
        _ => vec![SSH_AGENT_FAILURE],
    }
}

fn serve_stream(
    stream: &mut dyn LocalStream,
    shared: &SshAgentSharedState,
    mut client: AgentClient,
) {
    loop {
        let mut len_buf = [0u8; 4];
        if stream.read_exact(&mut len_buf).is_err() {
            break;
        }
        let msg_len = u32::from_be_bytes(len_buf) as usize;
        if msg_len == 0 || msg_len > 1024 * 1024 {
            break;
        }
        let mut msg = vec![0u8; msg_len];
        if stream.read_exact(&mut msg).is_err() {
            break;
        }
        let resp = handle_agent_message(&msg, shared, &mut client);
        let resp_len = (resp.len() as u32).to_be_bytes();
        if stream.write_all(&resp_len).is_err()
            || stream.write_all(&resp).is_err()
            || stream.flush().is_err()
        {
            break;
        }
    }
}

/// Trình phục vụ daemon tương thích chuẩn OpenSSH Agent.
pub struct SshAgentServer {
    server: LocalServer,
    socket_path: String,
    shared: Arc<SshAgentSharedState>,
    /// Vì sao lần khởi động gần nhất thất bại.
    start_error: Option<String>,
}

impl SshAgentServer {
    /// Khởi tạo một thực thể SSH Agent Server mới với đường dẫn socket mặc định.
    pub fn new() -> Self {
        #[cfg(windows)]
        let sock = WINDOWS_PIPE.to_string();
        #[cfg(not(windows))]
        let sock = svm_ipc::channel_address("ssh-agent");
        Self::with_socket_path(sock)
    }

    /// Khởi tạo `SshAgentServer` với đường dẫn socket tùy chỉnh (phục vụ kiểm thử hoặc cấu hình riêng).
    pub fn with_socket_path(socket_path: impl Into<String>) -> Self {
        Self {
            server: LocalServer::default(),
            socket_path: socket_path.into(),
            shared: Arc::new(SshAgentSharedState {
                unlocked: AtomicBool::new(false),
                prompt_approval: AtomicBool::new(true),
                keys: Mutex::new(Vec::new()),
                approval_cb: Mutex::new(None),
            }),
            start_error: None,
        }
    }

    /// Đăng ký callback yêu cầu người dùng phê duyệt trước khi ký yêu cầu SSH.
    pub fn set_approval_callback<F>(&self, cb: F)
    where
        F: Fn(&SignRequest) -> bool + Send + Sync + 'static,
    {
        let mut guard = self
            .shared
            .approval_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = Some(Arc::new(cb));
    }

    /// Đồng bộ danh sách khóa SSH hợp lệ từ Vault đang mở khóa vào RAM của Agent.
    pub fn sync_keys(&self, unlocked: bool, items: &[VaultItem], prompt_approval: bool) {
        self.shared.unlocked.store(unlocked, Ordering::SeqCst);
        self.shared
            .prompt_approval
            .store(prompt_approval, Ordering::SeqCst);

        let mut guard = self.shared.keys.lock().unwrap_or_else(|e| e.into_inner());
        if !unlocked {
            guard.clear();
            return;
        }
        let mut keys = Vec::new();
        for it in items {
            if it.trashed
                || it.category != Category::SshKey
                || it.ssh_agent_mode == SshAgentMode::Off
                || it.ssh_private_key.trim().is_empty()
            {
                continue;
            }
            let mut input = format!("{}\0{}", it.ssh_private_key, it.password).into_bytes();
            let source = sha256(&input);
            zeroize_slice(&mut input);
            let known = guard.iter().find(|k| k.source == source);
            keys.push(AgentKey {
                item_id: it.id.clone(),
                comment: if it.title.is_empty() {
                    it.username.clone()
                } else {
                    it.title.clone()
                },
                always_ask: it.ssh_agent_mode == SshAgentMode::AlwaysAsk,
                source,
                key: known.map_or_else(
                    || SshPrivateKey::parse(&it.ssh_private_key, &it.password).map(Arc::new),
                    |k| k.key.clone(),
                ),
            });
        }
        *guard = keys;
    }

    /// Kiểm tra xem SSH Agent daemon có đang lắng nghe kết nối hay không.
    pub fn is_running(&self) -> bool {
        self.server.is_running()
    }

    /// Đường dẫn Unix Domain Socket của SSH Agent.
    pub fn socket_path(&self) -> &str {
        &self.socket_path
    }

    /// Khởi động luồng lắng nghe. Trả về `false` nếu không lắng nghe được; lý do nằm
    /// trong [`Self::status_json`].
    pub fn start(&mut self) -> bool {
        let shared = Arc::clone(&self.shared);
        let started = self.server.start(&self.socket_path, move |stream, peer| {
            serve_stream(stream, &shared, AgentClient::new(peer.clone()));
        });
        self.start_error = started.as_ref().err().map(|e| {
            if cfg!(windows) {
                // Dịch vụ `ssh-agent` có sẵn của Windows giữ cùng tên pipe.
                "Another SSH agent is running. Stop the Windows \"OpenSSH Authentication Agent\" service, then try again.".to_string()
            } else {
                e.to_string()
            }
        });
        started.is_ok()
    }

    /// Dừng luồng lắng nghe socket và thu hồi khóa đang giữ trong Agent.
    pub fn stop(&mut self) {
        self.begin_stop().wait();
    }

    /// Ngừng nhận kết nối, xóa khóa và yêu cầu đóng các kết nối hiện có mà không chờ chúng.
    pub fn begin_stop(&mut self) -> StoppingConnections {
        self.shared.unlocked.store(false, Ordering::SeqCst);
        self.shared
            .keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.server.begin_stop()
    }

    /// Trạng thái SSH Agent dưới dạng JSON: số khóa nạp được, và các mục có khóa
    /// riêng không nạp được kèm lý do.
    pub fn status_json(&self) -> String {
        let keys = self.shared.keys.lock().unwrap_or_else(|e| e.into_inner());
        let mut problems = JsonValue::new_array();
        for (key, error) in keys.iter().filter_map(|k| Some((k, k.key.as_ref().err()?))) {
            let mut problem = JsonValue::new_object();
            problem.insert("id", JsonValue::String(key.item_id.clone()));
            problem.insert("title", JsonValue::String(key.comment.clone()));
            problem.insert("reason", JsonValue::String(error.message().to_string()));
            problem.insert("detail", JsonValue::String(error.detail().to_string()));
            problems.push(problem);
        }
        let loaded_keys = keys.iter().filter(|k| k.key.is_ok()).count();
        let mut obj = JsonValue::new_object();
        obj.insert("running", JsonValue::Bool(self.is_running()));
        obj.insert("loaded_keys", JsonValue::Number(loaded_keys as f64));
        obj.insert("problems", problems);
        obj.insert(
            "error",
            JsonValue::String(self.start_error.clone().unwrap_or_default()),
        );
        obj.insert("socket_path", JsonValue::String(self.socket_path.clone()));
        obj.to_json_string()
    }
}

impl Drop for SshAgentServer {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Default for SshAgentServer {
    fn default() -> Self {
        Self::new()
    }
}
