//! Quản lý vòng đời kho dữ liệu (`VaultService`), phiên mở khóa trong RAM, khóa DEK và hồ sơ Vault.

use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use svm_crypto::{
    generate_recovery_key, hex_decode, hex_encode, mem_lock, mem_unlock, random_bytes,
    zeroize_slice, zeroize_string, HybridPublicKey, HybridSecretKey,
};
use svm_domain::{
    DomainError, EditVersion, ItemRevision, JsonValue, RecordKind, Tombstone, TrashItem, VaultItem,
    VaultProfile,
};
use svm_storage::header::VAULT_VERSION;
use svm_storage::{VaultHeader, VaultLock, VaultStorage};

use crate::attachment::AttachmentMeta;
use crate::defaults::{build_default_vaults, current_timestamp_ms};
use crate::items::password_score;
use crate::merge::VaultRecords;
use crate::migration::{migrate_legacy_passkeys, MigrationReport};

/// Thời gian chờ tiến trình khác nhả quyền ghi kho (một lệnh `svm-cli` mất khoảng 1 giây).
const LOCK_WAIT: Duration = Duration::from_secs(3);

const BUSY_MESSAGE: &str = "Another Secure Vault Manager process has this vault open. \
     Lock or close it, then try again.";

/// Xóa trắng mọi trường của một mục trong bộ nhớ.
pub fn zeroize_vault_item(item: &mut VaultItem) {
    zeroize_string(&mut item.id);
    zeroize_string(&mut item.vault_id);
    zeroize_string(&mut item.title);
    zeroize_string(&mut item.username);
    zeroize_string(&mut item.password);
    zeroize_string(&mut item.website_url);
    zeroize_string(&mut item.notes);
    zeroize_string(&mut item.totp_secret);
    for passkey in &mut item.passkeys {
        zeroize_string(&mut passkey.private_key);
        zeroize_string(&mut passkey.credential_id);
        zeroize_string(&mut passkey.rp_id);
        zeroize_string(&mut passkey.user_handle);
        zeroize_string(&mut passkey.user_name);
        zeroize_string(&mut passkey.user_display_name);
    }
    item.passkeys.clear();
    zeroize_string(&mut item.ssh_private_key);
    zeroize_string(&mut item.ssh_public_key);
    zeroize_string(&mut item.ssh_fingerprint);
    zeroize_string(&mut item.card_number);
    zeroize_string(&mut item.card_expiry);
    zeroize_string(&mut item.card_cvv);
    for value in item
        .card_details
        .values_mut()
        .into_iter()
        .chain(item.identity_details.values_mut())
        .chain(item.server_details.values_mut())
        .chain(item.wifi_details.values_mut())
        .chain(item.bank_account_details.values_mut())
        .chain(item.crypto_wallet_details.values_mut())
    {
        zeroize_string(value);
    }
    zeroize_string(&mut item.db_type);
    zeroize_string(&mut item.db_host);
    zeroize_string(&mut item.db_name);
    zeroize_string(&mut item.wifi_ssid);
    zeroize_string(&mut item.wifi_security);
    for cf in &mut item.custom_fields {
        zeroize_string(&mut cf.id);
        zeroize_string(&mut cf.label);
        zeroize_string(&mut cf.value);
    }
    item.custom_fields.clear();
    zeroize_string(&mut item.custom_icon);
}

/// Dịch vụ quản lý phiên mở khóa và nghiệp vụ kho dữ liệu.
pub struct VaultService {
    pub(crate) storage: VaultStorage,
    pub(crate) unlocked: bool,
    pub(crate) dek: [u8; 32],
    pub(crate) header: Option<VaultHeader>,
    pub(crate) vaults: Vec<VaultProfile>,
    pub(crate) items: Vec<VaultItem>,
    pub(crate) revisions: Vec<(String, Vec<ItemRevision>)>,
    pub(crate) trash: Vec<TrashItem>,
    /// Mục và vault đã xóa hẳn, để thiết bị khác cũng xóa khi gộp.
    pub(crate) tombstones: Vec<Tombstone>,
    pub(crate) attachments: Vec<AttachmentMeta>,
    /// Tệp dùng để đồng bộ với thiết bị khác, nếu người dùng đã chọn.
    pub(crate) sync_file: Option<SyncFile>,
    pub(crate) recovery_key: String,
    /// Hạt giống (hex) của khóa định danh hậu lượng tử X25519 + ML-KEM-768; rỗng nếu chưa sinh.
    pub(crate) pq_identity_seed: String,
    pub(crate) idle_ms: u64,
    pub(crate) auto_lock_minutes: u32,
    pub(crate) auto_empty_trash: bool,
    pub(crate) ssh_prompt_approval: bool,
    /// Lựa chọn lưu trong phần mã hóa của kho. Nó thắng `settings.json`, vì chương
    /// trình khác sửa được tệp đó để tắt hỏi duyệt.
    ssh_prompt_in_vault: Option<bool>,
    pub(crate) approval_minutes: u32,
    pub(crate) mcp_enabled: bool,
    pub(crate) favicon_fetch_enabled: bool,
    /// Passkey cũ vừa được chuyển vào tài khoản lúc mở khóa; chờ báo cho người dùng.
    pub(crate) migration_report: Option<MigrationReport>,
    /// Quyền ghi kho, giữ từ lúc mở khóa đến lúc khóa.
    write_lock: Option<VaultLock>,
    /// Khi tiến trình khác giữ quyền ghi: mở chỉ đọc thay vì báo lỗi.
    read_only_if_busy: bool,
    /// Phiên này không có quyền ghi: mọi thao tác ghi đều bị từ chối.
    read_only: bool,
    device: OnceLock<String>,
}

/// Bản sao dữ liệu trước một lần sửa; được xóa trắng khi bỏ đi.
struct VaultData {
    vaults: Vec<VaultProfile>,
    items: Vec<VaultItem>,
    revisions: Vec<(String, Vec<ItemRevision>)>,
    trash: Vec<TrashItem>,
    tombstones: Vec<Tombstone>,
    attachments: Vec<AttachmentMeta>,
}

/// Tệp đồng bộ đã chọn. Mật khẩu của nó nằm trong phần mã hóa của kho.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SyncFile {
    pub path: String,
    pub password: String,
    /// Lần đồng bộ thành công gần nhất (Unix ms).
    pub synced_at: i64,
}

impl Drop for SyncFile {
    fn drop(&mut self) {
        zeroize_string(&mut self.password);
    }
}

impl Drop for VaultData {
    fn drop(&mut self) {
        let snapshots = self.revisions.iter_mut().flat_map(|(_, revs)| revs);
        self.items
            .iter_mut()
            .chain(snapshots.map(|rev| &mut rev.snapshot))
            .for_each(zeroize_vault_item);
    }
}

impl VaultService {
    /// Khởi tạo dịch vụ `VaultService` mới với đường dẫn mặc định ở trạng thái bị khóa.
    pub fn new() -> Self {
        Self::with_storage(VaultStorage::new(""))
    }

    /// Khởi tạo dịch vụ `VaultService` gắn với `VaultStorage` chỉ định.
    pub fn with_storage(storage: VaultStorage) -> Self {
        let initial_settings = storage.load_settings();
        let mut svc = Self {
            storage,
            unlocked: false,
            dek: [0u8; 32],
            header: None,
            vaults: Vec::new(),
            items: Vec::new(),
            revisions: Vec::new(),
            trash: Vec::new(),
            tombstones: Vec::new(),
            attachments: Vec::new(),
            sync_file: None,
            recovery_key: String::new(),
            pq_identity_seed: String::new(),
            idle_ms: 0,
            auto_lock_minutes: 15,
            auto_empty_trash: false,
            ssh_prompt_approval: true,
            ssh_prompt_in_vault: None,
            approval_minutes: 10,
            mcp_enabled: false,
            favicon_fetch_enabled: false,
            migration_report: None,
            write_lock: None,
            read_only_if_busy: false,
            read_only: false,
            device: OnceLock::new(),
        };
        svc.apply_settings_json(&initial_settings);
        svc
    }

    /// Cho phép mở kho chỉ đọc khi tiến trình khác đang mở kho để ghi.
    pub fn allow_read_only(mut self) -> Self {
        self.read_only_if_busy = true;
        self
    }

    /// Phiên hiện tại chỉ được đọc vì tiến trình khác đang giữ quyền ghi.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Lỗi trả về khi không được ghi kho.
    pub(crate) fn ensure_writable(&self) -> Result<(), DomainError> {
        if self.read_only {
            return Err(DomainError::Conflict(BUSY_MESSAGE.to_string()));
        }
        Ok(())
    }

    /// Chạy `open` (đọc tệp kho vào RAM) trong khi giữ quyền ghi. Xin quyền **trước**
    /// khi đọc, để bản trong RAM không cũ hơn tệp. Vẫn khóa sau đó thì trả lại quyền.
    fn with_session<T>(
        &mut self,
        open: impl FnOnce(&mut Self) -> Result<T, DomainError>,
    ) -> Result<T, DomainError> {
        if self.write_lock.is_none() && !self.read_only {
            let base = Path::new(&self.storage.base_path);
            let wait = if self.read_only_if_busy {
                Duration::ZERO
            } else {
                LOCK_WAIT
            };
            self.write_lock = VaultLock::acquire(base, wait)?;
            if self.write_lock.is_none() {
                if !self.read_only_if_busy {
                    return Err(DomainError::Conflict(BUSY_MESSAGE.to_string()));
                }
                self.read_only = true;
            }
        }
        let result = open(self);
        if !self.unlocked {
            self.end_session();
        }
        result
    }

    fn end_session(&mut self) {
        self.write_lock = None;
        self.read_only = false;
    }

    /// Tham chiếu tới đối tượng `VaultStorage`.
    pub fn storage(&self) -> &VaultStorage {
        &self.storage
    }

    /// Kiểm tra xem kho hiện tại có đang trong trạng thái mở khóa hay không.
    pub fn is_unlocked(&self) -> bool {
        self.unlocked
    }

    /// Kiểm tra xem tệp kho dữ liệu đã được khởi tạo trên đĩa hay chưa.
    pub fn is_configured(&self) -> bool {
        self.storage.vault_exists()
    }

    /// Khóa kho dữ liệu, ghi đè 0x00 và thu hồi toàn bộ bí mật cùng khóa DEK khỏi RAM.
    pub fn lock(&mut self) {
        for item in &mut self.items {
            zeroize_vault_item(item);
        }
        self.items.clear();
        self.items.shrink_to_fit();

        for (_, revs) in &mut self.revisions {
            for rev in revs.iter_mut() {
                zeroize_vault_item(&mut rev.snapshot);
            }
        }
        self.revisions.clear();
        self.revisions.shrink_to_fit();

        for t in &mut self.trash {
            zeroize_string(&mut t.item_id);
        }
        self.trash.clear();
        self.trash.shrink_to_fit();
        self.tombstones.clear();
        self.sync_file = None;

        for v in &mut self.vaults {
            zeroize_string(&mut v.id);
            zeroize_string(&mut v.name);
            zeroize_string(&mut v.description);
        }
        self.vaults.clear();
        self.vaults.shrink_to_fit();

        for a in &mut self.attachments {
            zeroize_string(&mut a.id);
            zeroize_string(&mut a.item_id);
            zeroize_string(&mut a.file_name);
        }
        self.attachments.clear();
        self.attachments.shrink_to_fit();

        zeroize_string(&mut self.recovery_key);
        zeroize_string(&mut self.pq_identity_seed);
        self.header = None;
        mem_unlock(&self.dek);
        zeroize_slice(&mut self.dek);
        self.idle_ms = 0;
        self.migration_report = None;
        self.ssh_prompt_in_vault = None;
        self.unlocked = false;
        self.end_session();
    }

    /// Xóa toàn bộ dữ liệu trong RAM, sao lưu an toàn kho cũ và đặt lại trạng thái chưa cấu hình.
    pub fn reset_vault(&mut self) -> Result<Option<std::path::PathBuf>, DomainError> {
        self.lock();
        self.with_session(|svc| {
            svc.ensure_writable()?;
            svc.storage.backup_and_reset_vault()
        })
    }

    /// Lấy Emergency Recovery Key (chỉ khi kho đang mở khóa).
    pub fn recovery_key(&self) -> &str {
        if !self.unlocked {
            return "";
        }
        &self.recovery_key
    }

    /// Trả về danh sách hồ sơ Vault đang quản lý.
    pub fn vaults(&self) -> &[VaultProfile] {
        &self.vaults
    }

    /// Lấy định danh của Vault mặc định (hoặc Vault đầu tiên nếu chưa đánh dấu).
    pub fn default_vault_id(&self) -> String {
        self.vaults
            .iter()
            .find(|v| v.is_default)
            .or_else(|| self.vaults.first())
            .map(|v| v.id.clone())
            .unwrap_or_else(|| "personal".to_string())
    }

    /// Đảm bảo vault từ bản sao lưu có trong RAM, trả về `vault_id` đích. Bên gọi ghi kho.
    pub(crate) fn place_imported_vault(&mut self, mut profile: VaultProfile) -> String {
        if let Some(existing) = self.vaults.iter().find(|v| v.id == profile.id) {
            return existing.id.clone();
        }
        let target_name = profile.name.trim().to_lowercase();
        if !target_name.is_empty() {
            if let Some(by_name) = self
                .vaults
                .iter()
                .find(|v| v.name.trim().to_lowercase() == target_name)
            {
                return by_name.id.clone();
            }
        }
        if profile.id.trim().is_empty() {
            profile.id = svm_crypto::generate_uuid_v4();
        }
        profile.is_default = self.vaults.is_empty();
        profile.item_count = 0;
        let out_id = profile.id.clone();
        self.vaults.push(profile);
        self.touch_vault(&out_id);
        out_id
    }

    /// Cập nhật các ngưỡng cấu hình bảo mật từ chuỗi JSON AppSettings.
    pub fn apply_settings_json(&mut self, json_str: &str) {
        if let Ok(obj) = JsonValue::parse(json_str) {
            if let Some(mins) = obj.get("auto_lock_minutes").and_then(|v| v.as_i64()) {
                self.auto_lock_minutes = mins.max(0) as u32;
            }
            if obj.get("auto_empty_trash").is_some() {
                self.auto_empty_trash = obj.get_bool_or("auto_empty_trash", false);
            }
            if obj.get("ssh_prompt_approval").is_some() {
                self.ssh_prompt_approval = obj.get_bool_or("ssh_prompt_approval", true);
            }
            if let Some(minutes) = obj.get("approval_minutes").and_then(|v| v.as_i64()) {
                self.approval_minutes = minutes.clamp(1, 480) as u32;
            }
            if obj.get("mcp_enabled").is_some() {
                self.mcp_enabled = obj.get_bool_or("mcp_enabled", false);
            }
            if obj.get("favicon_fetch_enabled").is_some() {
                self.favicon_fetch_enabled = obj.get_bool_or("favicon_fetch_enabled", false);
            }
        }
    }

    /// Trạng thái chính sách yêu cầu xác nhận trước khi ký yêu cầu SSH.
    pub fn ssh_prompt_approval(&self) -> bool {
        self.ssh_prompt_in_vault.unwrap_or(self.ssh_prompt_approval)
    }

    /// Ghi lựa chọn của người dùng vào kho; cần kho đang mở.
    pub fn set_ssh_prompt_approval(&mut self, ask: bool) -> Result<(), DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let previous = self.ssh_prompt_in_vault.replace(ask);
        self.persist().inspect_err(|_| {
            self.ssh_prompt_in_vault = previous;
        })
    }

    /// Số phút nhớ một lần phê duyệt truy cập.
    pub fn approval_minutes(&self) -> u32 {
        self.approval_minutes
    }

    /// Cho phép trợ lý AI kết nối qua MCP.
    pub fn mcp_enabled(&self) -> bool {
        self.mcp_enabled
    }

    /// Trạng thái cho phép tải Favicon website từ xa (opt-in, mặc định tắt để bảo vệ quyền riêng tư).
    pub fn favicon_fetch_enabled(&self) -> bool {
        self.favicon_fetch_enabled
    }

    /// Ghi nhận thời gian nhàn rỗi của người dùng; tự động khóa nếu vượt ngưỡng cấu hình.
    /// Trả về `true` nếu vừa kích hoạt khóa kho do nhàn rỗi.
    pub fn report_idle(&mut self, idle_ms: u64) -> bool {
        self.idle_ms = idle_ms;
        if self.unlocked && self.auto_lock_minutes > 0 {
            let threshold_ms = (self.auto_lock_minutes as u64).saturating_mul(60_000);
            if idle_ms >= threshold_ms {
                self.lock();
                return true;
            }
        }
        false
    }

    pub(crate) fn serialize_state(&self) -> String {
        let mut root = JsonValue::new_object();
        root.insert("recoveryKey", JsonValue::String(self.recovery_key.clone()));
        if !self.pq_identity_seed.is_empty() {
            root.insert(
                "pqIdentitySeed",
                JsonValue::String(self.pq_identity_seed.clone()),
            );
        }

        root.insert(
            "sshPromptApproval",
            JsonValue::Bool(self.ssh_prompt_approval()),
        );

        let mut v_arr = JsonValue::new_array();
        for v in &self.vaults {
            let mut v_copy = v.clone();
            v_copy.item_count = self
                .items
                .iter()
                .filter(|it| !it.trashed && it.vault_id == v.id)
                .count() as i32;
            v_arr.push(v_copy.to_json());
        }
        root.insert("vaults", v_arr);

        let mut i_arr = JsonValue::new_array();
        for it in &self.items {
            i_arr.push(it.to_json());
        }
        root.insert("items", i_arr);

        let mut t_arr = JsonValue::new_array();
        for t in &self.trash {
            t_arr.push(t.to_json());
        }
        root.insert("trash", t_arr);

        let graves = self.tombstones.iter().map(Tombstone::to_json).collect();
        root.insert("tombstones", JsonValue::Array(graves));
        if let Some(sync) = &self.sync_file {
            let mut obj = JsonValue::new_object();
            obj.insert("path", JsonValue::String(sync.path.clone()));
            obj.insert("password", JsonValue::String(sync.password.clone()));
            obj.insert("syncedAt", JsonValue::Number(sync.synced_at as f64));
            root.insert("syncFile", obj);
        }

        let mut a_arr = JsonValue::new_array();
        for a in &self.attachments {
            a_arr.push(a.to_json());
        }
        root.insert("attachments", a_arr);

        let mut rev_obj = JsonValue::new_object();
        for (item_id, revs) in &self.revisions {
            let mut r_arr = JsonValue::new_array();
            for r in revs {
                r_arr.push(r.to_json());
            }
            rev_obj.insert(item_id.clone(), r_arr);
        }
        root.insert("revisions", rev_obj);

        root.to_json_string()
    }

    pub(crate) fn load_state_from_json(&mut self, json_str: &str) -> Result<(), DomainError> {
        let root = JsonValue::parse(json_str).map_err(DomainError::Parse)?;
        self.recovery_key = root.get_string("recoveryKey").unwrap_or_default();
        self.pq_identity_seed = root.get_string("pqIdentitySeed").unwrap_or_default();
        self.ssh_prompt_in_vault = root.get("sshPromptApproval").and_then(|v| v.as_bool());

        if let Some(arr) = root.get("vaults").and_then(|v| v.as_array()) {
            let mut parsed = Vec::new();
            for v in arr {
                if let Some(vp) = VaultProfile::from_json(v) {
                    parsed.push(vp);
                }
            }
            if !parsed.is_empty() {
                self.vaults = parsed;
            }
        }

        if let Some(arr) = root.get("items").and_then(|v| v.as_array()) {
            let mut parsed = Vec::new();
            for it in arr {
                if let Some(item) = VaultItem::from_json(it) {
                    parsed.push(item);
                }
            }
            self.items = parsed;
        }

        if let Some(arr) = root.get("trash").and_then(|v| v.as_array()) {
            let mut parsed = Vec::new();
            for t in arr {
                if let Some(ti) = TrashItem::from_json(t) {
                    parsed.push(ti);
                }
            }
            self.trash = parsed;
        }
        self.tombstones = root
            .get("tombstones")
            .and_then(|v| v.as_array())
            .unwrap_or_default()
            .iter()
            .filter_map(Tombstone::from_json)
            .collect();
        self.sync_file = root.get("syncFile").map(|obj| SyncFile {
            path: obj.get_string("path").unwrap_or_default(),
            password: obj.get_string("password").unwrap_or_default(),
            synced_at: obj.get_i64_or("syncedAt", 0),
        });

        if let Some(arr) = root.get("attachments").and_then(|v| v.as_array()) {
            let mut parsed = Vec::new();
            for a in arr {
                if let Some(att) = AttachmentMeta::from_json(a) {
                    parsed.push(att);
                }
            }
            self.attachments = parsed;
        }

        if let Some(entries) = root.get("revisions").and_then(|v| v.as_object()) {
            let mut parsed_revs = Vec::new();
            for (item_id, arr_val) in entries {
                if let Some(arr) = arr_val.as_array() {
                    let mut list = Vec::new();
                    for r in arr {
                        if let Some(rev) = ItemRevision::from_json(r) {
                            list.push(rev);
                        }
                    }
                    parsed_revs.push((item_id.clone(), list));
                }
            }
            self.revisions = parsed_revs;
        }

        self.migrate_legacy_passkeys();
        self.repair_loaded_state();
        Ok(())
    }

    /// Sửa dữ liệu do phiên bản cũ để lại: số bản lịch sử bị trùng, bản ghi thùng rác
    /// không khớp với mục, và điểm mật khẩu tính theo cách cũ.
    fn repair_loaded_state(&mut self) {
        for (_, revs) in &mut self.revisions {
            let mut last = 0;
            for rev in revs {
                rev.revision = rev.revision.max(last + 1);
                last = rev.revision;
            }
        }
        for item in &mut self.items {
            item.password_strength_score = password_score(&item.password);
        }
        let trashed: HashSet<&str> = self
            .items
            .iter()
            .filter(|it| it.trashed)
            .map(|it| it.id.as_str())
            .collect();
        self.trash.retain(|t| trashed.contains(t.item_id.as_str()));
        let recorded: HashSet<String> = self.trash.iter().map(|t| t.item_id.clone()).collect();
        let missing: Vec<TrashItem> = trashed
            .into_iter()
            .filter(|id| !recorded.contains(*id))
            .map(|id| TrashItem {
                item_id: id.to_string(),
                trashed_at: current_timestamp_ms(),
            })
            .collect();
        self.trash.extend(missing);
        VaultRecords::assign_versions(&mut self.vaults, &mut self.items);
    }

    /// Chuyển các mục passkey cũ (trước định dạng v4) thành tài khoản `Login`. Lần
    /// ghi kế tiếp nâng tệp lên v4, có bản sao v3 trước đó (`VaultStorage`).
    fn migrate_legacy_passkeys(&mut self) {
        let attachments = &self.attachments;
        let (report, removed) = migrate_legacy_passkeys(&mut self.items, |id| {
            attachments.iter().any(|a| a.item_id == id)
        });
        if report.is_empty() {
            return;
        }
        for id in &removed {
            if let Some(pos) = self.revisions.iter().position(|(rid, _)| rid == id) {
                let (_, mut revs) = self.revisions.remove(pos);
                for rev in &mut revs {
                    zeroize_vault_item(&mut rev.snapshot);
                }
            }
        }
        self.trash.retain(|t| !removed.contains(&t.item_id));
        self.migration_report = Some(report);
    }

    /// Báo cáo chuyển đổi passkey của lần mở khóa vừa rồi, một lần duy nhất.
    pub fn take_migration_report(&mut self) -> Option<MigrationReport> {
        self.migration_report.take()
    }

    /// Ghi ngay sau khi mở khóa nếu tệp còn định dạng cũ hoặc dữ liệu vừa được
    /// chuyển đổi, để tệp trên đĩa không lệch với RAM.
    fn persist_upgrades(&mut self) {
        if self.read_only {
            return;
        }
        let legacy_format =
            matches!(self.storage.vault_format_version(), Some(v) if v < VAULT_VERSION);
        if legacy_format || self.migration_report.is_some() {
            let _ = self.persist();
        }
    }

    pub(crate) fn persist(&self) -> Result<(), DomainError> {
        self.ensure_writable()?;
        if let Some(ref header) = self.header {
            let mut payload = self.serialize_state();
            let res = self.storage.save_vault_payload(header, &self.dek, &payload);
            zeroize_string(&mut payload);
            res?;
        }
        Ok(())
    }

    /// Lấy danh sách các hồ sơ Vault dưới dạng chuỗi JSON `{"vaults":[...]}`.
    pub fn list_vaults_json(&self) -> String {
        let mut arr = JsonValue::new_array();
        for v in &self.vaults {
            let mut v_copy = v.clone();
            v_copy.item_count = self
                .items
                .iter()
                .filter(|it| !it.trashed && it.vault_id == v.id)
                .count() as i32;
            arr.push(v_copy.to_json());
        }
        let mut obj = JsonValue::new_object();
        obj.insert("configured", JsonValue::Bool(self.storage.vault_exists()));
        obj.insert("vaults", arr);
        obj.to_json_string()
    }

    /// Tạo mới một Vault hoặc khởi tạo kho lần đầu từ Onboarding.
    pub fn create_vault(
        &mut self,
        name_or_json: &str,
        password: &str,
    ) -> Result<String, DomainError> {
        self.with_session(|svc| svc.create_vault_inner(name_or_json, password))
    }

    fn create_vault_inner(
        &mut self,
        name_or_json: &str,
        password: &str,
    ) -> Result<String, DomainError> {
        let trimmed = name_or_json.trim();
        if trimmed.is_empty() {
            return Err(DomainError::InvalidArg(
                "Vault name cannot be empty".to_string(),
            ));
        }

        // Thiết lập lần đầu sinh khóa mới, nên làm trên kho đang có là xóa sạch kho đó.
        let can_set_up = !self.unlocked && !self.storage.vault_exists();
        if trimmed.starts_with('{') {
            let meta = JsonValue::parse(trimmed).map_err(DomainError::Parse)?;
            if meta.get_bool_or("initialSetup", false) && !can_set_up {
                return Err(DomainError::Conflict(
                    "A vault already exists here. Unlock it, or reset it in the app first."
                        .to_string(),
                ));
            }

            if can_set_up && !password.is_empty() {
                let rec_key = meta
                    .get_string("recoveryKey")
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(generate_recovery_key);
                self.set_up(meta.get_str_or("name", "Personal Vault"), password, rec_key)?;
                if meta.get_bool_or("enableBiometric", false) {
                    let _ = self.storage.save_biometric_envelope(&self.dek);
                }
                return Ok("personal".to_string());
            }

            let mut profile = VaultProfile::from_json(&meta).unwrap_or_else(|| VaultProfile {
                id: format!("vault_{}", current_timestamp_ms()),
                name: meta.get_str_or("name", "New Vault").to_string(),
                icon_name: "vault_personal".to_string(),
                description: String::new(),
                item_count: 0,
                is_default: false,
                created_at: current_timestamp_ms(),
                version: EditVersion::default(),
            });
            if profile.id.is_empty() {
                profile.id = format!("vault_{}", current_timestamp_ms());
            }
            if !self.unlocked {
                return Err(DomainError::Locked);
            }
            let out_id = profile.id.clone();
            return self.commit(|svc| {
                profile.version = EditVersion::default();
                match svc.vaults.iter_mut().find(|v| v.id == out_id) {
                    Some(existing) => {
                        std::mem::swap(&mut profile.version, &mut existing.version);
                        *existing = profile;
                    }
                    None => svc.vaults.push(profile),
                }
                svc.touch_vault(&out_id);
                Ok(out_id)
            });
        }

        // Nếu truyền tên thuần túy
        if can_set_up && !password.is_empty() {
            self.set_up(trimmed, password, generate_recovery_key())?;
            return Ok("personal".to_string());
        }
        if !self.unlocked {
            return Err(DomainError::Locked);
        }

        let new_id = format!("vault_{}", current_timestamp_ms());
        self.commit(|svc| {
            svc.vaults.push(VaultProfile {
                id: new_id.clone(),
                name: trimmed.to_string(),
                icon_name: "vault_personal".to_string(),
                description: String::new(),
                item_count: 0,
                is_default: false,
                created_at: current_timestamp_ms(),
                version: EditVersion::default(),
            });
            svc.touch_vault(&new_id);
            Ok(new_id)
        })
    }

    /// Tạo tệp kho đầu tiên và để kho mở. Ghi thất bại thì kho lại khóa.
    fn set_up(&mut self, name: &str, password: &str, rec_key: String) -> Result<(), DomainError> {
        random_bytes(&mut self.dek);
        mem_lock(&self.dek);
        self.header = Some(VaultStorage::create_header(&self.dek, password, &rec_key));
        self.recovery_key = rec_key;
        self.vaults = build_default_vaults(name);
        VaultRecords::assign_versions(&mut self.vaults, &mut self.items);
        self.unlocked = true;
        self.persist_or_lock()
    }

    /// Định danh ngẫu nhiên của thiết bị này trong phiên bản sửa của các mục.
    pub(crate) fn device_id(&self) -> String {
        self.device.get_or_init(|| self.storage.device_id()).clone()
    }

    /// Ghi nhận một lần sửa hồ sơ vault trên thiết bị này. Vault từng bị xóa sống lại.
    pub(crate) fn touch_vault(&mut self, vault_id: &str) {
        let device = self.device_id();
        let mut version = self.take_tombstone(RecordKind::Vault, vault_id);
        if let Some(vault) = self.vaults.iter_mut().find(|v| v.id == vault_id) {
            version.join(&vault.version);
            version.bump(&device, current_timestamp_ms());
            vault.version = version;
        }
    }

    /// Bỏ dấu vết xóa của một bản ghi, trả về phiên bản của nó (rỗng nếu không có).
    pub(crate) fn take_tombstone(&mut self, kind: RecordKind, id: &str) -> EditVersion {
        let found = self
            .tombstones
            .iter()
            .position(|t| t.kind == kind && t.id == id);
        found.map_or_else(EditVersion::default, |pos| {
            self.tombstones.remove(pos).version
        })
    }

    /// Ghi dấu vết của một bản ghi sắp bị xóa hẳn.
    pub(crate) fn bury(&mut self, kind: RecordKind, id: &str, mut version: EditVersion) {
        let now = current_timestamp_ms();
        version.join(&self.take_tombstone(kind, id));
        version.bump(&self.device_id(), now);
        self.tombstones.push(Tombstone {
            kind,
            id: id.to_string(),
            version,
            deleted_at: now,
            merged_into: String::new(),
        });
    }

    /// Các mục trong thùng rác cùng thời điểm bỏ vào.
    pub fn trash(&self) -> &[TrashItem] {
        &self.trash
    }

    /// Các mục và vault đã xóa hẳn.
    pub fn tombstones(&self) -> &[Tombstone] {
        &self.tombstones
    }

    /// Tệp đồng bộ đang dùng.
    pub fn sync_file(&self) -> Option<&SyncFile> {
        self.sync_file.as_ref()
    }

    /// Nhớ (hoặc quên) tệp đồng bộ.
    pub fn set_sync_file(&mut self, file: Option<SyncFile>) -> Result<(), DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let previous = std::mem::replace(&mut self.sync_file, file);
        self.persist().inspect_err(|_| self.sync_file = previous)
    }

    /// Ghi kho; thất bại thì khóa, để RAM không giữ khóa hay mật khẩu tệp không có.
    fn persist_or_lock(&mut self) -> Result<(), DomainError> {
        self.persist().inspect_err(|_| self.lock())
    }

    /// Sửa dữ liệu rồi ghi kho một lần. Bước nào thất bại thì RAM trở về như trước, để
    /// không lệch với tệp. Việc không hoàn tác được (xóa tệp đính kèm) phải làm sau đó.
    pub(crate) fn commit<T>(
        &mut self,
        change: impl FnOnce(&mut Self) -> Result<T, DomainError>,
    ) -> Result<T, DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let mut before = VaultData {
            vaults: self.vaults.clone(),
            items: self.items.clone(),
            revisions: self.revisions.clone(),
            trash: self.trash.clone(),
            tombstones: self.tombstones.clone(),
            attachments: self.attachments.clone(),
        };
        let result = change(self).and_then(|out| self.persist().map(|()| out));
        if result.is_err() {
            std::mem::swap(&mut self.vaults, &mut before.vaults);
            std::mem::swap(&mut self.items, &mut before.items);
            std::mem::swap(&mut self.revisions, &mut before.revisions);
            std::mem::swap(&mut self.trash, &mut before.trash);
            std::mem::swap(&mut self.tombstones, &mut before.tombstones);
            std::mem::swap(&mut self.attachments, &mut before.attachments);
        }
        result
    }

    /// Mở khóa kho dữ liệu bằng Master Password hoặc Recovery Key.
    pub fn unlock_with_credentials(
        &mut self,
        vault_id_or_mode: &str,
        password_or_payload: &str,
    ) -> Result<(), DomainError> {
        self.with_session(|svc| {
            svc.unlock_with_credentials_inner(vault_id_or_mode, password_or_payload)
        })
    }

    fn unlock_with_credentials_inner(
        &mut self,
        vault_id_or_mode: &str,
        password_or_payload: &str,
    ) -> Result<(), DomainError> {
        if !self.storage.vault_exists() {
            return Err(DomainError::NotFound(
                "Vault has not been initialized".to_string(),
            ));
        }

        if vault_id_or_mode == "__recovery__" {
            let (mut rec_key, mut new_pw) = if password_or_payload.trim().starts_with('{') {
                let obj = JsonValue::parse(password_or_payload).map_err(DomainError::Parse)?;
                (
                    obj.get_string("recoveryKey").unwrap_or_default(),
                    obj.get_string("newPassword").unwrap_or_default(),
                )
            } else {
                (password_or_payload.to_string(), String::new())
            };

            let res = self.storage.unlock_with_recovery(&rec_key);
            zeroize_string(&mut rec_key);
            let (mut header, mut dek, mut json_str) = res?;
            let load_res = self.load_state_from_json(&json_str);
            zeroize_string(&mut json_str);
            load_res?;
            self.dek = dek;
            zeroize_slice(&mut dek);
            mem_lock(&self.dek);
            let rewrapped = !new_pw.is_empty();
            if rewrapped {
                VaultStorage::rewrap_master_password(&mut header, &self.dek, &new_pw);
            }
            zeroize_string(&mut new_pw);
            self.header = Some(header);
            self.unlocked = true;
            if rewrapped {
                self.persist_or_lock()?;
            }
            self.upgrade_kdf_if_needed(None);
            self.persist_upgrades();
            return Ok(());
        }

        let (header, mut dek, mut json_str) =
            self.storage.unlock_with_password(password_or_payload)?;
        let load_res = self.load_state_from_json(&json_str);
        zeroize_string(&mut json_str);
        load_res?;
        self.header = Some(header);
        self.dek = dek;
        zeroize_slice(&mut dek);
        mem_lock(&self.dek);
        self.unlocked = true;
        self.upgrade_kdf_if_needed(Some(password_or_payload));
        self.persist_upgrades();
        if self.auto_empty_trash && !self.read_only {
            let _ = self.purge_expired_trash(30);
        }
        Ok(())
    }

    /// Nâng kho cũ lên KDF hiện tại (Argon2id) và định dạng tệp v3 (DEK giữ nguyên).
    /// Khe Master chỉ nâng được khi biết mật khẩu; khe Recovery dùng khóa khôi phục lưu trong
    /// payload. Nếu ghi đĩa thất bại, giữ header cũ và thử lại ở lần mở khóa sau.
    fn upgrade_kdf_if_needed(&mut self, master_password: Option<&str>) {
        if self.read_only {
            return;
        }
        let Some(old) = self.header.clone() else {
            return;
        };
        let mut header = old.clone();
        let mut changed = false;
        if let Some(pw) = master_password {
            if header.master_kdf.is_outdated() {
                header.rewrap_master_password(&self.dek, pw);
                changed = true;
            }
        }
        if header.recovery_kdf.is_outdated() && !self.recovery_key.is_empty() {
            header.rewrap_recovery_key(&self.dek, &self.recovery_key);
            changed = true;
        }
        let legacy_format =
            matches!(self.storage.vault_format_version(), Some(v) if v < VAULT_VERSION);
        if !changed && !legacy_format {
            return;
        }
        self.header = Some(header);
        if self.persist().is_err() {
            self.header = Some(old);
        }
    }

    /// Khóa định danh hậu lượng tử (X25519 + ML-KEM-768) của kho, dùng để nhận bản sao lưu
    /// được mã hóa cho mình. Sinh và lưu vào payload (đã mã hóa bằng DEK) ở lần gọi đầu tiên.
    pub fn pq_identity(&mut self) -> Result<HybridSecretKey, DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        if !self.pq_identity_seed.is_empty() {
            let mut bytes = hex_decode(&self.pq_identity_seed)
                .map_err(|_| DomainError::Crypto("Corrupted post-quantum identity".to_string()))?;
            if bytes.len() != 32 {
                zeroize_slice(&mut bytes);
                return Err(DomainError::Crypto(
                    "Corrupted post-quantum identity".to_string(),
                ));
            }
            let mut seed = [0u8; 32];
            seed.copy_from_slice(&bytes);
            zeroize_slice(&mut bytes);
            let sk = HybridSecretKey::from_seed(seed);
            zeroize_slice(&mut seed);
            return Ok(sk);
        }
        let sk = HybridSecretKey::generate();
        self.pq_identity_seed = hex_encode(sk.seed());
        if let Err(e) = self.persist() {
            zeroize_string(&mut self.pq_identity_seed);
            return Err(e);
        }
        Ok(sk)
    }

    /// Khóa công khai hậu lượng tử của kho để người khác mã hóa bản sao lưu gửi cho mình.
    pub fn pq_public_key(&mut self) -> Result<HybridPublicKey, DomainError> {
        Ok(self.pq_identity()?.public_key())
    }

    /// Mở khóa kho bằng xác thực sinh trắc học / hệ điều hành thật.
    pub fn unlock_biometric(&mut self) -> Result<(), DomainError> {
        if !self.storage.vault_exists() {
            return Err(DomainError::NotFound(
                "Vault has not been initialized".to_string(),
            ));
        }
        if !self.storage.biometric_file_path().exists() {
            return Err(DomainError::NotFound(
                "Biometric unlock is not enabled".to_string(),
            ));
        }
        if !svm_system::authenticate_os_user("Unlock Secure Vault Manager") {
            return Err(DomainError::Crypto(
                "Biometric or OS authentication failed or cancelled".to_string(),
            ));
        }
        self.unlock_biometric_verified()
    }

    /// Hoàn tất mở khóa sinh trắc học sau khi người dùng đã xác thực với hệ điều hành.
    pub fn unlock_biometric_verified(&mut self) -> Result<(), DomainError> {
        self.with_session(|svc| svc.unlock_biometric_verified_inner())
    }

    fn unlock_biometric_verified_inner(&mut self) -> Result<(), DomainError> {
        if !self.storage.vault_exists() {
            return Err(DomainError::NotFound(
                "Vault has not been initialized".to_string(),
            ));
        }
        if !self.storage.biometric_file_path().exists() {
            return Err(DomainError::NotFound(
                "Biometric unlock is not enabled".to_string(),
            ));
        }

        let (header, mut dek, mut json_str) = self.storage.unlock_with_biometric()?;
        let load_res = self.load_state_from_json(&json_str);
        zeroize_string(&mut json_str);
        load_res?;
        self.header = Some(header);
        self.dek = dek;
        zeroize_slice(&mut dek);
        mem_lock(&self.dek);
        self.unlocked = true;
        self.persist_upgrades();
        if self.auto_empty_trash && !self.read_only {
            let _ = self.purge_expired_trash(30);
        }
        Ok(())
    }

    /// Kích hoạt sinh trắc học cho kho.
    pub fn enable_biometric(&mut self, password: &str) -> Result<(), DomainError> {
        if self.unlocked && self.dek != [0u8; 32] {
            self.storage.save_biometric_envelope(&self.dek)?;
            return Ok(());
        }
        if self.storage.vault_exists() && !password.is_empty() {
            let (_, mut dek, mut json_str) = self.storage.unlock_with_password(password)?;
            zeroize_string(&mut json_str);
            let res = self.storage.save_biometric_envelope(&dek);
            zeroize_slice(&mut dek);
            res?;
            return Ok(());
        }
        Err(DomainError::Locked)
    }

    /// Hủy kích hoạt sinh trắc học.
    pub fn disable_biometric(&mut self) -> Result<(), DomainError> {
        self.storage.remove_biometric_envelope()
    }

    /// Kiểm tra xem kho mật khẩu đã được cài đặt khóa mở bằng sinh trắc học hay chưa.
    pub fn is_biometric_enabled(&self) -> bool {
        self.storage.biometric_file_path().exists()
    }

    /// Đổi tên hoặc cập nhật thông tin một Vault.
    pub fn rename_vault(&mut self, vault_id: &str, name_or_json: &str) -> Result<(), DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let trimmed = name_or_json.trim();
        if trimmed.starts_with('{') {
            let meta = JsonValue::parse(trimmed).map_err(DomainError::Parse)?;
            return self.edit_vault(vault_id, |v| {
                if let Some(n) = meta.get_string("name") {
                    v.name = n;
                }
                if let Some(ic) = meta.get_string("iconName") {
                    v.icon_name = ic;
                }
                if let Some(desc) = meta.get_string("description") {
                    v.description = desc;
                }
            });
        }
        self.edit_vault(vault_id, |v| v.name = trimmed.to_string())
    }

    fn edit_vault(
        &mut self,
        vault_id: &str,
        edit: impl FnOnce(&mut VaultProfile),
    ) -> Result<(), DomainError> {
        self.commit(|svc| {
            let vault = svc.vaults.iter_mut().find(|v| v.id == vault_id);
            edit(
                vault
                    .ok_or_else(|| DomainError::NotFound(format!("Vault {vault_id} not found")))?,
            );
            svc.touch_vault(vault_id);
            Ok(())
        })
    }

    /// Xóa một Vault (không cho xóa Vault mặc định).
    pub fn delete_vault(&mut self, vault_id: &str, password: &str) -> Result<(), DomainError> {
        self.ensure_writable()?;
        if !password.is_empty() && self.storage.vault_exists() {
            let (_, mut dek, mut json_str) = self.storage.unlock_with_password(password)?;
            zeroize_string(&mut json_str);
            zeroize_slice(&mut dek);
        }
        if !self.unlocked {
            return Err(DomainError::Locked);
        }

        if let Some(pos) = self.vaults.iter().position(|v| v.id == vault_id) {
            if self.vaults[pos].is_default {
                return Err(DomainError::Conflict(
                    "Cannot delete the default vault".to_string(),
                ));
            }
            let removed_item_ids: Vec<String> = self
                .items
                .iter()
                .filter(|it| it.vault_id == vault_id)
                .map(|it| it.id.clone())
                .collect();
            self.remove_items(&removed_item_ids, |svc| {
                let vault = svc.vaults.remove(pos);
                svc.bury(RecordKind::Vault, &vault.id, vault.version);
            })
        } else {
            Err(DomainError::NotFound(format!("Vault {vault_id} not found")))
        }
    }

    /// Đặt một Vault làm kho mặc định.
    pub fn set_default_vault(&mut self, vault_id: &str) -> Result<(), DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let exists = self.vaults.iter().any(|v| v.id == vault_id);
        if !exists {
            return Err(DomainError::NotFound(format!("Vault {vault_id} not found")));
        }
        self.commit(|svc| {
            for v in &mut svc.vaults {
                v.is_default = v.id == vault_id;
            }
            Ok(())
        })
    }

    /// Đổi Master Password (tái mã hóa DEK bằng KEK mới).
    pub fn change_password(&mut self, old_pw: &str, new_pw: &str) -> Result<(), DomainError> {
        self.with_session(|svc| svc.change_password_inner(old_pw, new_pw))
    }

    fn change_password_inner(&mut self, old_pw: &str, new_pw: &str) -> Result<(), DomainError> {
        if new_pw.is_empty() {
            return Err(DomainError::InvalidArg(
                "New password cannot be empty".to_string(),
            ));
        }
        if !self.storage.vault_exists() {
            return Err(DomainError::NotFound(
                "Vault has not been initialized".to_string(),
            ));
        }
        let (mut header, mut dek, mut json_str) = self.storage.unlock_with_password(old_pw)?;
        let load_res = self.load_state_from_json(&json_str);
        zeroize_string(&mut json_str);
        load_res?;
        self.dek = dek;
        zeroize_slice(&mut dek);
        VaultStorage::rewrap_master_password(&mut header, &self.dek, new_pw);
        self.persist_header(header)
    }

    /// Tạo lại và xoay Recovery Key mới (tái mã hóa DEK với KEK của recovery key mới).
    pub fn rotate_recovery_key(&mut self, master_pw: &str) -> Result<String, DomainError> {
        self.with_session(|svc| svc.rotate_recovery_key_inner(master_pw))
    }

    fn rotate_recovery_key_inner(&mut self, master_pw: &str) -> Result<String, DomainError> {
        if !self.storage.vault_exists() {
            return Err(DomainError::NotFound(
                "Vault has not been initialized".to_string(),
            ));
        }
        let new_key = generate_recovery_key();
        let (mut header, mut dek, mut json_str) = self.storage.unlock_with_password(master_pw)?;
        let load_res = self.load_state_from_json(&json_str);
        zeroize_string(&mut json_str);
        load_res?;
        self.dek = dek;
        zeroize_slice(&mut dek);
        VaultStorage::rewrap_recovery_key(&mut header, &self.dek, &new_key);
        let mut previous = std::mem::replace(&mut self.recovery_key, new_key.clone());
        let saved = self.persist_header(header);
        if saved.is_err() && self.unlocked {
            std::mem::swap(&mut self.recovery_key, &mut previous);
        }
        zeroize_string(&mut previous);
        saved.map(|()| new_key)
    }

    /// Ghi kho với `header` mới. Thất bại thì giữ header cũ: nếu không, lần lưu kế tiếp
    /// sẽ đổi mật khẩu dù người dùng đã được báo là không đổi được.
    fn persist_header(&mut self, header: VaultHeader) -> Result<(), DomainError> {
        mem_lock(&self.dek);
        let was_unlocked = std::mem::replace(&mut self.unlocked, true);
        let previous = self.header.replace(header);
        if !was_unlocked {
            return self.persist_or_lock();
        }
        self.persist().inspect_err(|_| self.header = previous)
    }
}

impl Default for VaultService {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for VaultService {
    fn drop(&mut self) {
        self.lock();
    }
}
