//! Ngữ cảnh runtime `SvmContext`: vault, SSH agent, browser bridge, sự kiện và hàng đợi xác nhận.

use std::ffi::{c_char, CString};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use svm_bridge::BridgeServer;
use svm_ipc::{LocalServer, StoppingConnections};
use svm_ssh_agent::SshAgentServer;
use svm_transfer::ImportBundle;
use svm_vault::{zeroize_vault_item, VaultService};

use crate::approvals::{Answer, Approvals, PromptWaiter};
use crate::sync::PendingSync;

pub(crate) const EVENT_VAULT_LOCKED: i32 = 1;
pub(crate) const EVENT_VAULT_UNLOCKED: i32 = 2;
pub(crate) const EVENT_ITEMS_CHANGED: i32 = 3;
pub(crate) const EVENT_PROMPT: i32 = 4;
pub(crate) const EVENT_PROMPT_CANCELLED: i32 = 5;
pub(crate) const EVENT_BRIDGE_STATUS: i32 = 7;
pub(crate) const EVENT_SSH_STATUS: i32 = 8;
pub(crate) const EVENT_BRIDGE_CLIENTS_CHANGED: i32 = 10;
pub(crate) const EVENT_SETTINGS_CHANGED: i32 = 11;
/// The browser extension asked the desktop app to copy a value; payload
/// `{"value": "...", "sensitive": bool}`. The app copies it and, when
/// sensitive, wipes it after the user's clipboard timeout.
pub(crate) const EVENT_CLIPBOARD_COPY: i32 = 12;

/// Một công cụ dòng lệnh cần kho, nhưng kho đang khóa: hiện màn hình mở khóa.
pub(crate) const EVENT_UNLOCK_REQUEST: i32 = 13;
/// Danh sách quyền đã cấp, nhật ký truy cập hoặc trạng thái kênh CLI thay đổi.
pub(crate) const EVENT_ACCESS_CHANGED: i32 = 14;

/// Con trỏ hàm callback nhận sự kiện từ Rust Core gửi lên giao diện người dùng.
pub type SvmEventCallback = Option<
    unsafe extern "C" fn(kind: i32, payload_json: *const c_char, user_data: *mut std::ffi::c_void),
>;

pub(crate) struct CoreRuntime {
    pub(crate) vault_service: VaultService,
    pub(crate) ssh_agent: SshAgentServer,
    pub(crate) bridge: BridgeServer,
    pub(crate) import_previews: Vec<(String, ImportBundle)>,
    pub(crate) pending_sync: Option<PendingSync>,
    pub(crate) pending_prompts: Vec<(String, PromptWaiter)>,
    pub(crate) approvals: Approvals,
    pub(crate) cli_server: LocalServer,
    pub(crate) cli_error: String,
    /// Đang dừng kênh CLI: không hỏi thêm câu nào.
    pub(crate) stopping: bool,
}

impl CoreRuntime {
    /// Nạp lại khóa SSH của Agent theo trạng thái kho hiện tại.
    pub(crate) fn sync_ssh_keys(&self) {
        self.ssh_agent.sync_keys(
            self.vault_service.is_unlocked(),
            self.vault_service.items(),
            self.vault_service.ssh_prompt_approval(),
        );
    }

    /// Xóa trắng mật khẩu đã đọc từ tệp import nhưng chưa nhập vào kho.
    pub(crate) fn clear_import_previews(&mut self) {
        for (_, bundle) in &mut self.import_previews {
            for item in bundle.items.iter_mut() {
                zeroize_vault_item(item);
            }
        }
        self.import_previews.clear();
        self.pending_sync = None;
    }

    /// Dọn mọi thứ còn giữ bí mật sau khi kho đã khóa.
    pub(crate) fn after_lock(&mut self) {
        self.clear_import_previews();
        self.approvals.clear();
        self.ssh_agent.sync_keys(false, &[], false);
    }

    /// Từ chối mọi câu hỏi đang chờ.
    fn deny_pending_prompts(&self) {
        for (_, waiter) in &self.pending_prompts {
            let (lock, answered) = &**waiter;
            *lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(Answer {
                approved: false,
                remember: false,
            });
            answered.notify_all();
        }
    }

    /// Dừng kênh CLI và từ chối các yêu cầu phê duyệt đang chờ.
    pub(crate) fn begin_stop_cli(&mut self) -> StoppingConnections {
        self.stopping = true;
        let connections = self.cli_server.begin_stop();
        self.deny_pending_prompts();
        connections
    }

    /// Dừng SSH Agent và từ chối các yêu cầu phê duyệt đang chờ.
    pub(crate) fn begin_stop_ssh(&mut self) -> StoppingConnections {
        let stopping = self.ssh_agent.begin_stop();
        self.deny_pending_prompts();
        stopping
    }
}

pub(crate) unsafe fn sync_ssh_agent(ctx: *mut SvmContext) {
    if ctx.is_null() {
        return;
    }
    if let Ok(mut rt) = (*ctx).runtime.lock() {
        if !rt.vault_service.is_unlocked() {
            rt.clear_import_previews();
            rt.approvals.clear();
        }
        rt.sync_ssh_keys();
    }
}

/// Ngữ cảnh hoàn chỉnh của ứng dụng đại diện cho một phiên làm việc runtime.
pub struct SvmContext {
    /// Đường dẫn thư mục dữ liệu trên đĩa (None nếu dùng đường dẫn mặc định của OS).
    pub data_dir: Option<String>,
    /// Trạng thái khóa/mở khóa hiện tại của kho dữ liệu.
    pub unlocked: AtomicBool,
    /// Con trỏ hàm callback sự kiện đã đăng ký từ tầng UI.
    pub event_callback: SvmEventCallback,
    /// Dữ liệu tùy biến truyền vào callback sự kiện.
    pub event_user_data: *mut std::ffi::c_void,
    pub(crate) runtime: Mutex<CoreRuntime>,
}

unsafe impl Send for SvmContext {}
unsafe impl Sync for SvmContext {}

impl Drop for SvmContext {
    /// Luồng kết nối giữ con trỏ tới ngữ cảnh này: phải kết thúc hết trước khi giải phóng bộ nhớ.
    fn drop(&mut self) {
        let (bridge, ssh, cli) = {
            let mut rt = self.runtime.lock().unwrap_or_else(|e| e.into_inner());
            let stopping = (
                rt.bridge.begin_stop(),
                rt.begin_stop_ssh(),
                rt.begin_stop_cli(),
            );
            rt.clear_import_previews();
            stopping
        };
        bridge.wait();
        ssh.wait();
        cli.wait();
    }
}

impl SvmContext {
    pub(crate) fn emit_event(&self, kind: i32, payload_json: &str) {
        if let Some(cb) = self.event_callback {
            if let Ok(c_str) = CString::new(payload_json) {
                unsafe {
                    cb(kind, c_str.as_ptr(), self.event_user_data);
                }
            }
        }
    }
}
