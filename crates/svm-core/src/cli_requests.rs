//! Kênh cục bộ cho `svm-cli` và máy chủ MCP của nó. Xem `docs/15. CLI Channel Protocol.md`.
//!
//! Danh tính của bên gọi lấy từ hệ điều hành. `client: "mcp"` do bên gọi tự khai chỉ làm
//! quy tắc **chặt hơn**, nên khai sai không được thêm quyền.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use svm_domain::{
    item_field_names, Category, DomainError, FieldKind, JsonValue, SecretRef, VaultItem,
};
use svm_ipc::{read_frame, write_frame, LocalStream, PeerInfo};
use svm_ssh_agent::complete_ssh_item;
use svm_vault::{mask_item_secrets, zeroize_vault_item, ResolvedVar, VaultService};

use crate::approvals::{ask, printable, Expiry, Question, Remember};
use crate::context::{SvmContext, EVENT_ITEMS_CHANGED, EVENT_UNLOCK_REQUEST};

/// Phiên bản giao thức; tăng khi một thay đổi làm bên cũ hiểu sai.
pub(crate) const PROTOCOL: i32 = 1;

const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
const UNLOCK_TIMEOUT: Duration = Duration::from_secs(60);

struct Failure {
    code: &'static str,
    message: String,
}

type Reply = Result<JsonValue, Failure>;

fn fail<T>(code: &'static str, message: impl Into<String>) -> Result<T, Failure> {
    Err(Failure {
        code,
        message: message.into(),
    })
}

impl From<DomainError> for Failure {
    fn from(error: DomainError) -> Self {
        let code = match error {
            DomainError::Locked => "VAULT_LOCKED",
            DomainError::NotFound(_) => "NOT_FOUND",
            DomainError::Conflict(_) => "CONFLICT",
            _ => "FAILED",
        };
        Self {
            code,
            message: error.message().to_string(),
        }
    }
}

/// Lỗi tìm mục hay tham chiếu đã là câu hoàn chỉnh.
impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            code: "NOT_FOUND",
            message,
        }
    }
}

struct Session<'a> {
    ctx_raw: usize,
    peer: &'a PeerInfo,
    /// "Cho phép một lần" có hiệu lực cho cả kết nối: một lệnh có thể gửi vài yêu cầu.
    /// Giữ `Approvals::epoch` lúc được phép, để khóa kho hay thu hồi quyền cũng kết thúc nó.
    allowed: Option<u64>,
}

/// Phục vụ một kết nối tới khi bên kia đóng.
pub(crate) fn serve(ctx_raw: usize, stream: &mut dyn LocalStream, peer: &PeerInfo) {
    let mut session = Session {
        ctx_raw,
        peer,
        allowed: None,
    };
    while let Ok(request) = read_frame(stream) {
        let mut reply = JsonValue::new_object();
        match session.handle(&request) {
            Ok(payload) => {
                reply.insert("ok", JsonValue::Bool(true));
                reply.insert("payload", payload);
            }
            Err(failure) => {
                reply.insert("ok", JsonValue::Bool(false));
                reply.insert("code", JsonValue::String(failure.code.to_string()));
                reply.insert("message", JsonValue::String(failure.message));
            }
        }
        let mut text = reply.to_json_string();
        let sent = write_frame(stream, &text);
        svm_crypto::zeroize_string(&mut text);
        if sent.is_err() {
            break;
        }
    }
}

fn vars_json(vars: Vec<ResolvedVar>) -> JsonValue {
    let mut arr = JsonValue::new_array();
    for var in vars {
        let mut obj = JsonValue::new_object();
        obj.insert("name", JsonValue::String(var.name));
        obj.insert("value", JsonValue::String(var.value));
        obj.insert("secret", JsonValue::Bool(var.secret));
        arr.push(obj);
    }
    let mut out = JsonValue::new_object();
    out.insert("vars", arr);
    out
}

fn strings(values: impl IntoIterator<Item = String>) -> JsonValue {
    let mut arr = JsonValue::new_array();
    for value in values {
        arr.push(JsonValue::String(value));
    }
    arr
}

fn id_reply(id: String) -> JsonValue {
    let mut out = JsonValue::new_object();
    out.insert("id", JsonValue::String(id));
    out
}

/// Một mục cho trợ lý AI: có gì, không có giá trị nào của trường bí mật hay ghi chú.
fn item_overview(svc: &VaultService, item: &VaultItem) -> JsonValue {
    let vault = svc.vaults().iter().find(|v| v.id == item.vault_id);
    let mut out = JsonValue::new_object();
    let mut put = |key: &str, value: String| {
        if !value.is_empty() {
            out.insert(key, JsonValue::String(value));
        }
    };
    put("id", item.id.clone());
    put("title", item.title.clone());
    put("vault", vault.map(|v| v.name.clone()).unwrap_or_default());
    put("category", item.category.as_str().to_string());
    if !matches!(item.category, Category::SecureNote) {
        put("username", item.username.clone());
        put("url", item.website_url.clone());
    }
    out
}

impl Session<'_> {
    fn ctx(&self) -> &SvmContext {
        // SAFETY: the context waits for every connection thread before it is dropped.
        unsafe { &*(self.ctx_raw as *const SvmContext) }
    }

    fn vault<T>(
        &self,
        f: impl FnOnce(&mut VaultService) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let Ok(mut rt) = self.ctx().runtime.lock() else {
            return fail("INTERNAL", "Runtime lock failed");
        };
        if !rt.vault_service.is_unlocked() {
            return fail("VAULT_LOCKED", "Vault is currently locked");
        }
        f(&mut rt.vault_service)
    }

    /// Sửa kho rồi báo cho giao diện và SSH Agent.
    fn change<T>(
        &self,
        f: impl FnOnce(&mut VaultService) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let result = self.vault(f)?;
        if let Ok(rt) = self.ctx().runtime.lock() {
            rt.sync_ssh_keys();
        }
        self.ctx()
            .emit_event(EVENT_ITEMS_CHANGED, "{\"action\":\"cli\"}");
        Ok(result)
    }

    fn handle(&mut self, request: &str) -> Reply {
        let Ok(request) = JsonValue::parse(request) else {
            return fail("BAD_REQUEST", "Invalid JSON");
        };
        let action = request.get_str_or("action", "").to_string();
        let empty = JsonValue::new_object();
        let payload = request.get("payload").unwrap_or(&empty);
        if action == "hello" {
            return self.hello();
        }
        let mcp = request.get_str_or("client", "") == "mcp";
        if mcp {
            self.mcp(&action, payload)
        } else {
            self.cli(&action, payload, request.get_str_or("command", ""))
        }
    }

    fn hello(&self) -> Reply {
        let Ok(rt) = self.ctx().runtime.lock() else {
            return fail("INTERNAL", "Runtime lock failed");
        };
        let svc = &rt.vault_service;
        let mut out = JsonValue::new_object();
        out.insert("protocol", JsonValue::Number(f64::from(PROTOCOL)));
        let version = env!("CARGO_PKG_VERSION").to_string();
        out.insert("version", JsonValue::String(version));
        let dir = svc.storage().base_path.clone();
        out.insert("dataDir", JsonValue::String(dir));
        out.insert("configured", JsonValue::Bool(svc.is_configured()));
        out.insert("unlocked", JsonValue::Bool(svc.is_unlocked()));
        Ok(out)
    }

    /// Chờ người dùng mở khóa trên ứng dụng. Mật khẩu không đi qua kênh này.
    fn ensure_unlocked(&self) -> Result<(), Failure> {
        let ctx = self.ctx();
        let unlocked = || ctx.unlocked.load(Ordering::SeqCst);
        if unlocked() {
            return Ok(());
        }
        {
            let Ok(rt) = ctx.runtime.lock() else {
                return fail("INTERNAL", "Runtime lock failed");
            };
            if !rt.vault_service.is_configured() {
                return fail("NOT_CONFIGURED", "The vault has not been set up yet");
            }
        }
        ctx.emit_event(EVENT_UNLOCK_REQUEST, "{}");
        let deadline = Instant::now() + UNLOCK_TIMEOUT;
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(150));
            if unlocked() {
                return Ok(());
            }
            if ctx.runtime.lock().map_or(true, |rt| rt.stopping) {
                break;
            }
        }
        fail(
            "VAULT_LOCKED",
            "The vault is locked. Unlock it in Secure Vault Manager, then try again.",
        )
    }

    fn denied<T>() -> Result<T, Failure> {
        fail("DENIED", "The request was denied in Secure Vault Manager")
    }

    fn cli(&mut self, action: &str, payload: &JsonValue, command: &str) -> Reply {
        let destructive = matches!(action, "purge_item" | "delete_vault");
        self.ensure_unlocked()?;
        // Đọc trước khi hỏi: quyền bị thu lại trong lúc chờ trả lời thì phải hỏi lại.
        let epoch = match self.ctx().runtime.lock() {
            Ok(rt) => rt.approvals.epoch(),
            Err(_) => return fail("INTERNAL", "Runtime lock failed"),
        };
        if destructive || self.allowed != Some(epoch) {
            let target = match action {
                "purge_item" => self.describe_purge(payload)?,
                "delete_vault" => self.vault(|svc| {
                    let id = svc.find_vault_id(payload.get_str_or("id", ""))?;
                    let vault = svc.vaults().iter().find(|v| v.id == id);
                    Ok(vault.map(|v| v.name.clone()).unwrap_or_default())
                })?,
                _ => String::new(),
            };
            let command = printable(command, 300);
            let approved = ask(
                self.ctx_raw,
                Question {
                    kind: if destructive { action } else { "cli_access" },
                    peer: self.peer,
                    scope: &self.peer.scope,
                    remember: (!destructive).then(|| Remember {
                        key: "cli".to_string(),
                        expiry: Expiry::Minutes,
                    }),
                    summary: &command,
                    details: vec![
                        ("command", command.clone()),
                        ("target", printable(&target, 120)),
                    ],
                    timeout: ANSWER_TIMEOUT,
                },
            );
            if !approved {
                return Self::denied();
            }
            if !destructive {
                self.allowed = Some(epoch);
            }
        }
        self.run(action, payload)
    }

    fn describe_purge(&self, payload: &JsonValue) -> Result<String, Failure> {
        let id = payload.get_str_or("id", "").to_string();
        self.vault(|svc| {
            if id == "__all_trash__" {
                let count = svc.items().iter().filter(|it| it.trashed).count();
                return Ok(format!("{count} × 🗑"));
            }
            let item = svc.items().iter().find(|it| it.id == id);
            item.map(|it| it.title.clone())
                .ok_or_else(|| format!("Item {id} not found").into())
        })
    }

    fn run(&self, action: &str, payload: &JsonValue) -> Reply {
        let id = payload.get_str_or("id", "").to_string();
        let parse = |text: String| JsonValue::parse(&text).map_err(Failure::from);
        match action {
            "list_vaults" => self.vault(|svc| parse(svc.list_vaults_json())),
            "list_items" => self.vault(|svc| {
                let filter = payload.get("filter").map(JsonValue::to_json_string);
                parse(svc.list_items_json(filter.as_deref())?)
            }),
            "get_item" | "reveal_item" => self.vault(|svc| {
                let found = svc.items().iter().find(|it| it.id == id).cloned();
                let mut item = found.ok_or_else(|| format!("Item {id} not found"))?;
                if action == "get_item" {
                    mask_item_secrets(&mut item);
                }
                let out = item.to_client_json();
                zeroize_vault_item(&mut item);
                Ok(out)
            }),
            "find_environment" => self.vault(|svc| {
                let key = payload.get_str_or("name", "");
                Ok(id_reply(svc.find_environment(key)?.id.clone()))
            }),
            "list_environments" => self.vault(|svc| Ok(environments(svc, false))),
            "resolve" => self.vault(|svc| {
                let refs = payload.get("refs").and_then(|r| r.as_array());
                let values: Result<Vec<String>, String> = refs
                    .into_iter()
                    .flatten()
                    .map(|r| SecretRef::parse(r.as_str().unwrap_or_default()))
                    .map(|r| svc.resolve_ref(&r?))
                    .collect();
                let mut out = JsonValue::new_object();
                out.insert("values", strings(values?));
                Ok(out)
            }),
            "resolve_environment" => self.vault(|svc| {
                let item = svc.find_environment(payload.get_str_or("name", ""))?;
                Ok(vars_json(svc.resolve_environment(item)?))
            }),
            "upsert_item" => self.change(|svc| {
                let mut item = payload
                    .get("item")
                    .and_then(VaultItem::from_json)
                    .ok_or_else(|| "Invalid item".to_string())?;
                // Bản sắp lưu được đọc trước khi ứng dụng sửa mục này: không ghi đè.
                let stored = svc.items().iter().find(|it| it.id == item.id);
                if stored.is_some_and(|s| !item.id.is_empty() && s.updated_at != item.updated_at) {
                    return fail("CONFLICT", "The item was changed meanwhile; try again");
                }
                complete_ssh_item(&mut item);
                Ok(id_reply(svc.upsert_item(item)?))
            }),
            "trash_item" => self.change(|svc| Ok(svc.trash_item(&id).map(|()| id_reply(id))?)),
            "restore_item" => {
                self.change(|svc| Ok(svc.restore_item(&id).map(|()| id_reply(id))?))
            }
            "purge_item" => self.change(|svc| Ok(svc.purge_item(&id).map(|()| id_reply(id))?)),
            "create_vault" => self.change(|svc| {
                let name = payload.get_str_or("name", "").trim();
                // Một chuỗi JSON ở đây có nghĩa khác: tạo lại kho lần đầu.
                if name.starts_with('{') {
                    return fail("FAILED", "Invalid vault name");
                }
                Ok(id_reply(svc.create_vault(name, "")?))
            }),
            "delete_vault" => {
                self.change(|svc| Ok(svc.delete_vault(&id, "").map(|()| id_reply(id))?))
            }
            "set_default_vault" => {
                self.change(|svc| Ok(svc.set_default_vault(&id).map(|()| id_reply(id))?))
            }
            _ => fail("UNKNOWN_ACTION", format!("Unknown action: {action}")),
        }
    }

    fn mcp(&mut self, action: &str, payload: &JsonValue) -> Reply {
        let enabled = self
            .ctx()
            .runtime
            .lock()
            .is_ok_and(|rt| rt.vault_service.mcp_enabled());
        if !enabled {
            return fail(
                "MCP_DISABLED",
                "Access for AI assistants is off. Turn it on in Secure Vault Manager: Settings → Developer.",
            );
        }
        if !matches!(
            action,
            "search_items" | "item_info" | "list_environments" | "run_environment" | "save_login"
        ) {
            return fail("FORBIDDEN", "AI assistants cannot do this");
        }
        self.ensure_unlocked()?;
        let text = |key: &str, max: usize| printable(payload.get_str_or(key, ""), max);
        match action {
            "run_environment" => {
                // Kiểm tra trước khi hỏi, để không hỏi về lệnh chắc chắn không chạy được.
                let (id, title) = self.vault(|svc| {
                    let item = svc.find_environment(payload.get_str_or("name", ""))?;
                    if !item.ai_access {
                        return fail(
                            "FORBIDDEN",
                            format!(
                                "\"{}\" is not shared with AI assistants. Edit it in Secure Vault Manager and turn on AI access.",
                                item.title
                            ),
                        );
                    }
                    Ok((item.id.clone(), item.title.clone()))
                })?;
                let command = text("command", 4000);
                // Lệnh phải hiện đầy đủ thì mới duyệt được.
                if payload.get_str_or("command", "").chars().count() > 4000 || command.is_empty() {
                    return fail(
                        "FORBIDDEN",
                        "The command is empty or too long to be approved",
                    );
                }
                let details = vec![
                    ("target", printable(&title, 120)),
                    ("command", command),
                    ("cwd", text("cwd", 400)),
                ];
                if !self.ask_mcp("mcp_run", &format!("AI: {title}"), details, None) {
                    return Self::denied();
                }
                self.vault(|svc| {
                    let item = svc.find_environment(&id)?;
                    if !item.ai_access {
                        return Self::denied();
                    }
                    Ok(vars_json(svc.resolve_environment(item)?))
                })
            }
            "save_login" => {
                let details = vec![
                    ("target", text("title", 120)),
                    ("username", text("username", 120)),
                    ("url", text("url", 200)),
                ];
                if !self.ask_mcp("mcp_save", "AI: save_login", details, None) {
                    return Self::denied();
                }
                self.change(|svc| {
                    let vault_id = match payload.get_str_or("vault", "") {
                        "" => svc.default_vault_id(),
                        key => svc.find_vault_id(key)?,
                    };
                    let field = |key: &str| payload.get_str_or(key, "").trim().to_string();
                    if field("title").is_empty() {
                        return fail("FAILED", "A title is required");
                    }
                    let password = svm_crypto::generate_password(r#"{"length":24}"#);
                    let item = VaultItem {
                        title: field("title"),
                        username: field("username"),
                        website_url: field("url"),
                        vault_id,
                        password: JsonValue::parse(&password)
                            .ok()
                            .and_then(|p| p.get_string("password"))
                            .unwrap_or(password),
                        ..Default::default()
                    };
                    Ok(id_reply(svc.upsert_item(item)?))
                })
            }
            _ => {
                let remember = Remember {
                    key: "mcp-read".to_string(),
                    expiry: Expiry::UntilLocked,
                };
                if !self.ask_mcp("mcp_access", "AI: read names", Vec::new(), Some(remember)) {
                    return Self::denied();
                }
                self.mcp_read(action, payload)
            }
        }
    }

    fn ask_mcp(
        &self,
        kind: &str,
        summary: &str,
        details: Vec<(&'static str, String)>,
        remember: Option<Remember>,
    ) -> bool {
        ask(
            self.ctx_raw,
            Question {
                kind,
                peer: self.peer,
                scope: &self.peer.process_key,
                remember,
                summary,
                details,
                timeout: ANSWER_TIMEOUT,
            },
        )
    }

    fn mcp_read(&self, action: &str, payload: &JsonValue) -> Reply {
        match action {
            "list_environments" => self.vault(|svc| Ok(environments(svc, true))),
            "item_info" => self.vault(|svc| {
                let item = svc.find_item(payload.get_str_or("id", ""), None, None)?;
                let mut out = item_overview(svc, item);
                out.insert("fields", strings(item_field_names(item)));
                Ok(out)
            }),
            _ => self.vault(|svc| {
                let query = payload.get_str_or("query", "").trim().to_lowercase();
                let matches = |it: &&VaultItem| {
                    !it.trashed
                        && (query.is_empty()
                            || [&it.title, &it.username, &it.website_url]
                                .iter()
                                .any(|text| text.to_lowercase().contains(&query)))
                };
                let mut arr = JsonValue::new_array();
                for item in svc.items().iter().filter(matches).take(100) {
                    arr.push(item_overview(svc, item));
                }
                let mut out = JsonValue::new_object();
                out.insert("items", arr);
                Ok(out)
            }),
        }
    }
}

/// Các mục `Environment` và tên biến của chúng, không có giá trị.
fn environments(svc: &VaultService, for_ai: bool) -> JsonValue {
    let mut arr = JsonValue::new_array();
    let wanted = |it: &&VaultItem| {
        !it.trashed && it.category == Category::Environment && (it.ai_access || !for_ai)
    };
    for item in svc.items().iter().filter(wanted) {
        let mut obj = item_overview(svc, item);
        let names = item.custom_fields.iter().map(|f| f.label.clone());
        obj.insert("variables", strings(names));
        if !for_ai {
            obj.insert("aiAccess", JsonValue::Bool(item.ai_access));
            let secrets = item
                .custom_fields
                .iter()
                .filter(|f| f.kind == FieldKind::Concealed)
                .count();
            obj.insert("secretCount", JsonValue::Number(secrets as f64));
        }
        arr.push(obj);
    }
    let mut out = JsonValue::new_object();
    out.insert("environments", arr);
    out
}

#[cfg(all(test, unix))]
mod tests {
    use std::ffi::{c_char, c_void, CStr};
    use std::sync::mpsc::{channel, Receiver, Sender};

    use svm_ipc::LocalClient;

    use super::*;
    use crate::bridge::{create_context, FfiContext};
    use crate::context::EVENT_PROMPT;

    unsafe extern "C" fn on_event(kind: i32, payload: *const c_char, sender: *mut c_void) {
        let sender = &*(sender as *const Sender<(i32, JsonValue)>);
        let text = CStr::from_ptr(payload).to_string_lossy();
        let _ = sender.send((kind, JsonValue::parse(&text).unwrap()));
    }

    struct App {
        core: Box<FfiContext>,
        events: Receiver<(i32, JsonValue)>,
        address: String,
        dir: std::path::PathBuf,
        _sender: Box<Sender<(i32, JsonValue)>>,
    }

    impl App {
        fn new() -> Self {
            // Short: a socket path has room for about 100 characters.
            let name = format!("svm{}", &svm_crypto::generate_uuid_v4()[..8]);
            let dir = std::env::temp_dir().join(name);
            let mut core = create_context(dir.to_str().unwrap());
            let (sender, events) = channel();
            let sender = Box::new(sender);
            let pointer: *const Sender<_> = &*sender;
            core.set_event_callback(on_event as *const () as usize, pointer as usize);
            assert!(core.create_vault("Personal", "pw").success);
            let address = dir.join("cli.sock").to_string_lossy().into_owned();
            assert!(core.start_cli_channel_at(&address).success);
            Self {
                core,
                events,
                address,
                dir,
                _sender: sender,
            }
        }

        fn connect(&self) -> LocalClient {
            LocalClient::connect(&self.address).unwrap()
        }

        /// Sends `request` on `client`, answering the questions it raises in turn.
        /// Returns the reply and the questions.
        fn call(
            &mut self,
            client: &mut LocalClient,
            request: &str,
            answers: &[(bool, bool)],
        ) -> (JsonValue, Vec<JsonValue>) {
            while self.events.try_recv().is_ok() {}
            std::thread::scope(|scope| {
                let reply = scope.spawn(|| client.call(request).unwrap());
                let mut questions = Vec::new();
                for (approved, remember) in answers {
                    let question = loop {
                        let wait = Duration::from_secs(10);
                        let (kind, info) = self.events.recv_timeout(wait).expect("question");
                        if kind == EVENT_PROMPT {
                            break info;
                        }
                    };
                    let id = question.get_str_or("request_id", "").to_string();
                    assert!(self.core.prompt_respond(&id, *approved, *remember).success);
                    questions.push(question);
                }
                (JsonValue::parse(&reply.join().unwrap()).unwrap(), questions)
            })
        }
    }

    impl Drop for App {
        fn drop(&mut self) {
            self.core.stop_cli_channel();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn code(reply: &JsonValue) -> String {
        reply.get_str_or("code", "").to_string()
    }

    const LIST: &str = r#"{"action":"list_vaults","command":"svm-cli vault list"}"#;
    const ONCE: &[(bool, bool)] = &[(true, false)];

    #[test]
    fn cli_access_is_asked_for_and_remembered() {
        let mut app = App::new();
        let mut first = app.connect();
        let (hello, _) = app.call(&mut first, r#"{"action":"hello"}"#, &[]);
        assert!(hello.get("payload").unwrap().get_bool_or("unlocked", false));

        let (reply, questions) = app.call(&mut first, LIST, &[(false, false)]);
        assert_eq!(code(&reply), "DENIED");
        assert_eq!(questions[0].get_str_or("command", ""), "svm-cli vault list");
        assert_eq!(questions[0].get_i64_or("remember_minutes", 0), 10);
        // "Once" lasts for the connection, not for the next command.
        let (reply, _) = app.call(&mut first, LIST, ONCE);
        assert!(reply.get_bool_or("ok", false));
        assert!(app.call(&mut first, LIST, &[]).0.get_bool_or("ok", false));
        let mut second = app.connect();
        let (reply, _) = app.call(&mut second, LIST, &[(true, true)]);
        assert!(reply.get_bool_or("ok", false));
        let mut third = app.connect();
        assert!(app.call(&mut third, LIST, &[]).0.get_bool_or("ok", false));

        // Deleting for good is asked for every time.
        let item =
            r#"{"action":"upsert_item","payload":{"item":{"title":"Old","password":"s3cret"}}}"#;
        let (saved, _) = app.call(&mut third, item, &[]);
        let id = saved.get("payload").unwrap().get_string("id").unwrap();
        let purge = format!(r#"{{"action":"purge_item","payload":{{"id":"{id}"}}}}"#);
        let (reply, questions) = app.call(&mut third, &purge, &[(false, true)]);
        assert_eq!(code(&reply), "DENIED");
        assert_eq!(questions[0].get_str_or("target", ""), "Old");
        assert_eq!(questions[0].get_i64_or("remember_minutes", -1), 0);

        let get = |action: &str| format!(r#"{{"action":"{action}","payload":{{"id":"{id}"}}}}"#);
        let masked = app.call(&mut third, &get("get_item"), &[]).0;
        assert!(!masked.to_json_string().contains("s3cret"));
        let shown = app.call(&mut third, &get("reveal_item"), &[]).0;
        assert!(shown.to_json_string().contains("s3cret"));
        // An item read before a later change is not written back.
        let mut stale = shown.get("payload").unwrap().clone();
        stale.insert("updatedAt", JsonValue::Number(1.0));
        let stale = format!(
            r#"{{"action":"upsert_item","payload":{{"item":{}}}}}"#,
            stale.to_json_string()
        );
        assert_eq!(code(&app.call(&mut third, &stale, &[]).0), "CONFLICT");

        // Locking ends what was remembered.
        assert!(app.core.lock_vault().success);
        assert!(app.core.unlock_vault("", "pw").success);
        let mut fourth = app.connect();
        let (reply, questions) = app.call(&mut fourth, LIST, &[(false, false)]);
        assert_eq!((code(&reply).as_str(), questions.len()), ("DENIED", 1));
        // Also for a connection that was open all along, as does revoking.
        assert!(app.call(&mut first, LIST, ONCE).0.get_bool_or("ok", false));
        assert!(app.call(&mut first, LIST, &[]).0.get_bool_or("ok", false));
        app.core.revoke_access("");
        let (reply, _) = app.call(&mut first, LIST, &[(false, false)]);
        assert_eq!(code(&reply), "DENIED");
    }

    #[test]
    fn ai_assistants_see_names_and_run_only_what_is_shared() {
        let mut app = App::new();
        let mut client = app.connect();
        for item in [
            r#"{"title":"Bank","username":"me","password":"s3cret","notes":"n0te"}"#,
            r#"{"title":"Dev","category":"environment","aiAccess":true,"customFields":[{"id":"1","label":"TOKEN","value":"t0ken","kind":"concealed"}]}"#,
            r#"{"title":"Prod","category":"environment","customFields":[{"id":"1","label":"KEY","value":"pr0d","kind":"concealed"}]}"#,
        ] {
            let request = format!(r#"{{"action":"upsert_item","payload":{{"item":{item}}}}}"#);
            let answers: &[(bool, bool)] = if item.contains("Bank") { ONCE } else { &[] };
            let (reply, _) = app.call(&mut client, &request, answers);
            assert!(reply.get_bool_or("ok", false), "{}", reply.to_json_string());
        }
        let mcp = |action: &str, payload: &str| {
            format!(r#"{{"client":"mcp","action":"{action}","payload":{payload}}}"#)
        };
        // Off until the user turns it on, even on a connection that was allowed.
        let (reply, _) = app.call(&mut client, &mcp("search_items", "{}"), &[]);
        assert_eq!(code(&reply), "MCP_DISABLED");
        assert!(app.core.save_settings(r#"{"mcp_enabled":true}"#).success);

        let mut ai = app.connect();
        let (items, questions) = app.call(&mut ai, &mcp("search_items", "{}"), ONCE);
        assert_eq!(questions[0].get_str_or("kind", ""), "mcp_access");
        let (info, _) = app.call(&mut ai, &mcp("item_info", r#"{"id":"Bank"}"#), &[]);
        let (envs, _) = app.call(&mut ai, &mcp("list_environments", "{}"), &[]);
        assert!(info.to_json_string().contains(r#""password""#));
        assert!(envs.to_json_string().contains("TOKEN"));
        assert!(!envs.to_json_string().contains("Prod"));
        for reply in [&items, &info, &envs] {
            let text = reply.to_json_string();
            for secret in ["s3cret", "n0te", "t0ken", "pr0d"] {
                assert!(!text.contains(secret), "{text}");
            }
        }

        for action in [
            "reveal_item",
            "resolve",
            "get_item",
            "purge_item",
            "upsert_item",
        ] {
            let (reply, _) = app.call(&mut ai, &mcp(action, r#"{"id":"Bank"}"#), &[]);
            assert_eq!(code(&reply), "FORBIDDEN", "{action}");
        }
        let run = |name: &str, command: &str| {
            mcp(
                "run_environment",
                &format!(r#"{{"name":"{name}","command":"{command}","cwd":"/tmp"}}"#),
            )
        };
        assert_eq!(
            code(&app.call(&mut ai, &run("Prod", "ls"), &[]).0),
            "FORBIDDEN"
        );
        assert_eq!(
            code(&app.call(&mut ai, &run("Dev", ""), &[]).0),
            "FORBIDDEN"
        );
        // Every command is asked about, and nothing is remembered.
        for _ in 0..2 {
            let (reply, questions) = app.call(&mut ai, &run("Dev", "npm test"), &[(true, true)]);
            assert!(reply.to_json_string().contains("t0ken"));
            assert_eq!(questions[0].get_str_or("command", ""), "npm test");
            assert_eq!(questions[0].get_i64_or("remember_minutes", -1), 0);
        }
        let save = mcp("save_login", r#"{"title":"New","username":"u"}"#);
        let (reply, _) = app.call(&mut ai, &save, ONCE);
        assert!(reply.get("payload").unwrap().get_string("id").is_some());
        assert!(reply.get("payload").unwrap().get("password").is_none());
    }

    #[test]
    fn stopping_denies_what_is_waiting() {
        let mut app = App::new();
        let mut client = app.connect();
        let waiting = std::thread::spawn(move || client.call(LIST));
        loop {
            let (kind, _) = app.events.recv_timeout(Duration::from_secs(10)).unwrap();
            if kind == EVENT_PROMPT {
                break;
            }
        }
        let started = Instant::now();
        assert!(app.core.stop_cli_channel().success);
        assert!(started.elapsed() < Duration::from_secs(5));
        let reply = waiting.join().unwrap();
        assert!(reply.is_err() || reply.unwrap().contains("DENIED"));
    }
}
