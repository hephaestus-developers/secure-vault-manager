//! Nghiệp vụ thêm, sửa, xóa mục lưu trữ (`VaultItem`), thùng rác, lịch sử sửa đổi và đính kèm.

use std::path::Path;

use svm_crypto::{evaluate_password_strength, generate_uuid_v4};
use svm_domain::{
    Category, DomainError, ItemRevision, JsonValue, PasskeyCredential, TrashItem, VaultItem,
};

use crate::attachment::AttachmentMeta;
use crate::defaults::current_timestamp_ms;
use crate::migration::convert_legacy_passkey_item;
use crate::service::VaultService;

/// `item` chỉ khác `prev` (đã bỏ logo) ở logo và thời điểm sửa.
fn same_but_logo(prev: &VaultItem, item: &VaultItem) -> bool {
    let mut item = item.clone();
    item.custom_icon.clear();
    item.updated_at = prev.updated_at;
    let same = *prev == item;
    crate::service::zeroize_vault_item(&mut item);
    same
}

impl VaultService {
    /// Lấy danh sách các mục trong kho theo bộ lọc JSON.
    pub fn list_items_json(&self, filter_json: Option<&str>) -> Result<String, DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let filter = filter_json
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| JsonValue::parse(s).ok());

        let vault_filter = filter
            .as_ref()
            .and_then(|f| f.get_string("vaultId").or_else(|| f.get_string("vault_id")))
            .filter(|v| !v.is_empty() && v != "all");
        let category_filter = filter
            .as_ref()
            .and_then(|f| f.get_string("category"))
            .filter(|c| !c.is_empty())
            .map(|c| Category::parse_str(&c));
        // Passkeys are part of logins now; the old category means "has a passkey".
        let passkey_only = category_filter == Some(Category::Passkey)
            || filter
                .as_ref()
                .is_some_and(|f| f.get_bool_or("hasPasskey", false));
        let category_filter = category_filter.filter(|c| *c != Category::Passkey);
        let search_filter = filter
            .as_ref()
            .and_then(|f| f.get_string("search").or_else(|| f.get_string("query")))
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_lowercase());
        let favorite_only = filter
            .as_ref()
            .map(|f| f.get_bool_or("favoriteOnly", f.get_bool_or("favorite_only", false)))
            .unwrap_or(false);
        let include_trashed = filter
            .as_ref()
            .map(|f| f.get_bool_or("includeTrashed", f.get_bool_or("include_trashed", true)))
            .unwrap_or(true);
        // Logos are many times the size of the rest, so only a caller showing them asks.
        let include_icons = filter
            .as_ref()
            .is_some_and(|f| f.get_bool_or("includeIcons", false));

        let mut arr = JsonValue::new_array();
        for item in &self.items {
            if !include_trashed && item.trashed {
                continue;
            }
            if favorite_only && !item.favorite {
                continue;
            }
            if let Some(ref vid) = vault_filter {
                if &item.vault_id != vid {
                    continue;
                }
            }
            if let Some(cat) = category_filter {
                if item.category != cat {
                    continue;
                }
            }
            if passkey_only && !item.has_passkey() {
                continue;
            }
            if let Some(ref q) = search_filter {
                let matched = item.title.to_lowercase().contains(q)
                    || item.username.to_lowercase().contains(q)
                    || item.website_url.to_lowercase().contains(q)
                    || item.notes.to_lowercase().contains(q)
                    || item.card_details.card_type.to_lowercase().contains(q)
                    || item.card_details.issuing_bank.to_lowercase().contains(q)
                    || item.identity_details.first_name.to_lowercase().contains(q)
                    || item.identity_details.last_name.to_lowercase().contains(q)
                    || item.identity_details.company.to_lowercase().contains(q)
                    || item.identity_details.email.to_lowercase().contains(q)
                    || item.server_details.console_url.to_lowercase().contains(q)
                    || item.server_details.provider_name.to_lowercase().contains(q)
                    || item
                        .bank_account_details
                        .bank_name
                        .to_lowercase()
                        .contains(q)
                    || item
                        .crypto_wallet_details
                        .wallet_app
                        .to_lowercase()
                        .contains(q)
                    || item
                        .crypto_wallet_details
                        .network
                        .to_lowercase()
                        .contains(q)
                    || item.wifi_ssid.to_lowercase().contains(q)
                    || item
                        .wifi_details
                        .base_station_name
                        .to_lowercase()
                        .contains(q)
                    || item.passkeys.iter().any(|p| p.rp_id.contains(q.as_str()))
                    || (item.category == Category::Environment
                        && item
                            .custom_fields
                            .iter()
                            .any(|f| f.label.to_lowercase().contains(q)));
                if !matched {
                    continue;
                }
            }
            let mut summary = item.to_summary_json();
            if include_icons && !item.custom_icon.is_empty() {
                summary.insert("customIcon", JsonValue::String(item.custom_icon.clone()));
            }
            arr.push(summary);
        }

        let mut out = JsonValue::new_object();
        out.insert("items", arr);
        Ok(out.to_json_string())
    }

    /// Lấy toàn bộ danh sách `VaultItem` hiện tại.
    pub fn items(&self) -> &[VaultItem] {
        &self.items
    }

    /// Lấy thông tin chi tiết của một mục theo `item_id`.
    pub fn get_item_json(&self, item_id: &str) -> Result<String, DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        if let Some(item) = self.items.iter().find(|it| it.id == item_id) {
            Ok(item.to_client_json().to_json_string())
        } else {
            Err(DomainError::NotFound(format!("Item {item_id} not found")))
        }
    }

    /// Thêm mới hoặc cập nhật một mục từ chuỗi JSON.
    pub fn upsert_item_json(&mut self, item_json: &str) -> Result<String, DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        if item_json.trim() == "{}" || item_json.trim().is_empty() {
            return Err(DomainError::InvalidArg(
                "Item JSON cannot be empty".to_string(),
            ));
        }
        let val = JsonValue::parse(item_json).map_err(DomainError::Parse)?;
        let item = VaultItem::from_json(&val)
            .ok_or_else(|| DomainError::Parse("Invalid VaultItem JSON".to_string()))?;
        self.upsert_item(item)
    }

    /// Thêm mới hoặc cập nhật thực thể `VaultItem` trực tiếp.
    pub fn upsert_item(&mut self, mut item: VaultItem) -> Result<String, DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let now = current_timestamp_ms();
        convert_legacy_passkey_item(&mut item);
        item.normalize_details();
        if item.category == Category::Environment {
            if let Some(error) = item.env_error() {
                return Err(DomainError::InvalidArg(error));
            }
        }
        if item.id.trim().is_empty() {
            item.id = generate_uuid_v4();
        }
        if item.vault_id.trim().is_empty() {
            item.vault_id = self.default_vault_id();
        }
        if item.created_at <= 0 {
            item.created_at = now;
        }
        item.updated_at = now;
        item.has_totp = !item.totp_secret.trim().is_empty();

        // 0 means "no password", so a cleared password drops its old score.
        item.password_strength_score = if item.password.is_empty() {
            0
        } else {
            evaluate_password_strength(&item.password).percent
        };

        let out_id = item.id.clone();
        let existing = self.items.iter().position(|it| it.id == out_id);
        let stored = existing
            .map(|pos| &self.items[pos].passkeys[..])
            .unwrap_or(&[]);
        merge_stored_passkeys(&mut item.passkeys, stored);
        if item.has_passkey() && item.category != Category::Login {
            return Err(DomainError::InvalidArg(
                "Only logins hold passkeys: remove the passkeys before changing the item type"
                    .to_string(),
            ));
        }
        let undo = existing.map(|pos| (pos, self.items[pos].clone(), self.item_revisions(&out_id)));
        if let Some(pos) = existing {
            let mut prev = self.items[pos].clone();
            // The history holds no logos: twenty copies of each would bloat the vault.
            // A change of the logo alone therefore has nothing to record.
            let logo_changed = prev.custom_icon != item.custom_icon;
            prev.custom_icon.clear();
            if !(logo_changed && same_but_logo(&prev, &item)) {
                self.record_revision(&out_id, prev);
            }
            self.items[pos] = item;
        } else {
            self.items.insert(0, item);
        }

        if let Err(e) = self.persist() {
            // Ghi đĩa thất bại: trả RAM về trạng thái trước đó để không lệch với tệp.
            match undo {
                Some((pos, prev, revisions)) => {
                    self.items[pos] = prev;
                    self.revisions.retain(|(id, _)| id != &out_id);
                    if let Some(entry) = revisions {
                        self.revisions.push(entry);
                    }
                }
                None => {
                    self.items.remove(0);
                }
            }
            return Err(e);
        }
        Ok(out_id)
    }

    pub(crate) fn item_revisions(&self, item_id: &str) -> Option<(String, Vec<ItemRevision>)> {
        self.revisions.iter().find(|(id, _)| id == item_id).cloned()
    }

    fn record_revision(&mut self, item_id: &str, snapshot: VaultItem) {
        let now = current_timestamp_ms();
        if let Some((_, list)) = self.revisions.iter_mut().find(|(id, _)| id == item_id) {
            let next_rev = (list.len() as u32) + 1;
            list.push(ItemRevision {
                revision: next_rev,
                timestamp: now,
                snapshot,
            });
            if list.len() > 20 {
                list.remove(0);
            }
        } else {
            self.revisions.push((
                item_id.to_string(),
                vec![ItemRevision {
                    revision: 1,
                    timestamp: now,
                    snapshot,
                }],
            ));
        }
    }

    /// Ghi lại một lần đăng nhập bằng passkey `credential_id` của mục `item_id`: bộ
    /// đếm mới và thời điểm dùng.
    ///
    /// Không phải là chỉnh sửa: không tạo bản lịch sử, không đổi `updated_at`.
    pub fn record_passkey_use(
        &mut self,
        item_id: &str,
        credential_id: &str,
        sign_count: u32,
    ) -> Result<(), DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let found = self.items.iter().enumerate().find_map(|(i, it)| {
            let p = it
                .passkeys
                .iter()
                .position(|p| p.credential_id == credential_id);
            (it.id == item_id).then_some(p.map(|p| (i, p))).flatten()
        });
        let Some((i, p)) = found else {
            return Err(DomainError::NotFound(format!(
                "Passkey {credential_id} of item {item_id} not found"
            )));
        };
        let passkey = &mut self.items[i].passkeys[p];
        let before = (passkey.sign_count, passkey.last_used_at);
        passkey.sign_count = passkey.sign_count.max(sign_count);
        passkey.last_used_at = current_timestamp_ms();
        if let Err(e) = self.persist() {
            let passkey = &mut self.items[i].passkeys[p];
            (passkey.sign_count, passkey.last_used_at) = before;
            return Err(e);
        }
        Ok(())
    }

    /// Xóa passkey `credential_id` khỏi mục `item_id`. Là một lần sửa: có bản lịch sử,
    /// nên khôi phục được.
    pub fn remove_passkey(
        &mut self,
        item_id: &str,
        credential_id: &str,
    ) -> Result<(), DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let mut item = self
            .items
            .iter()
            .find(|it| it.id == item_id)
            .cloned()
            .ok_or_else(|| DomainError::NotFound(format!("Item {item_id} not found")))?;
        let before = item.passkeys.len();
        item.passkeys.retain(|p| p.credential_id != credential_id);
        if item.passkeys.len() == before {
            return Err(DomainError::NotFound(format!(
                "Passkey {credential_id} not found"
            )));
        }
        self.upsert_item(item).map(|_| ())
    }

    /// Đưa một mục vào Thùng rác (xóa mềm).
    pub fn trash_item(&mut self, item_id: &str) -> Result<(), DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        if let Some(item) = self.items.iter_mut().find(|it| it.id == item_id) {
            item.trashed = true;
            item.updated_at = current_timestamp_ms();
            if !self.trash.iter().any(|t| t.item_id == item_id) {
                self.trash.push(TrashItem {
                    item_id: item_id.to_string(),
                    trashed_at: current_timestamp_ms(),
                });
            }
            self.persist()?;
            Ok(())
        } else {
            Err(DomainError::NotFound(format!("Item {item_id} not found")))
        }
    }

    /// Khôi phục một mục từ Thùng rác.
    pub fn restore_item(&mut self, item_id: &str) -> Result<(), DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        if let Some(item) = self.items.iter_mut().find(|it| it.id == item_id) {
            item.trashed = false;
            item.updated_at = current_timestamp_ms();
            if let Some(pos) = self.trash.iter().position(|t| t.item_id == item_id) {
                self.trash.remove(pos);
            }
            self.persist()?;
            Ok(())
        } else {
            Err(DomainError::NotFound(format!("Item {item_id} not found")))
        }
    }

    /// Xóa tệp đính kèm vật lý và metadata phụ trợ (`attachments`, `trash`, `revisions`) của danh sách mục.
    pub(crate) fn cleanup_item_artifacts(&mut self, item_ids: &[String]) {
        if item_ids.is_empty() {
            return;
        }
        let att_ids: Vec<String> = self
            .attachments
            .iter()
            .filter(|a| item_ids.iter().any(|id| id == &a.item_id))
            .map(|a| a.id.clone())
            .collect();
        for att_id in &att_ids {
            let _ = self.storage.delete_attachment_file(att_id);
        }
        self.attachments
            .retain(|a| !item_ids.iter().any(|id| id == &a.item_id));
        self.trash
            .retain(|t| !item_ids.iter().any(|id| id == &t.item_id));
        self.revisions
            .retain(|(id, _)| !item_ids.iter().any(|eid| eid == id));
    }

    /// Xóa vĩnh viễn một mục (hoặc toàn bộ thùng rác nếu truyền `"__all_trash__"`).
    pub fn purge_item(&mut self, item_id: &str) -> Result<(), DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        if item_id == "__all_trash__" {
            let trashed_ids: Vec<String> = self
                .items
                .iter()
                .filter(|it| it.trashed)
                .map(|it| it.id.clone())
                .collect();
            self.items.retain(|it| !it.trashed);
            self.cleanup_item_artifacts(&trashed_ids);
            self.trash.clear();
            self.persist()?;
            return Ok(());
        }
        let prev_len = self.items.len();
        self.items.retain(|it| it.id != item_id);
        if self.items.len() == prev_len {
            return Err(DomainError::NotFound(format!("Item {item_id} not found")));
        }
        self.cleanup_item_artifacts(&[item_id.to_string()]);
        self.persist()?;
        Ok(())
    }

    /// Tự động xóa vĩnh viễn các mục đã nằm trong thùng rác quá `max_age_days` ngày.
    pub fn purge_expired_trash(&mut self, max_age_days: u32) -> Result<usize, DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        if max_age_days == 0 {
            return Ok(0);
        }
        let now = current_timestamp_ms();
        let cutoff_ms = (max_age_days as i64).saturating_mul(86_400_000);
        let expired_ids: Vec<String> = self
            .trash
            .iter()
            .filter(|t| t.trashed_at > 0 && now.saturating_sub(t.trashed_at) >= cutoff_ms)
            .map(|t| t.item_id.clone())
            .collect();

        if expired_ids.is_empty() {
            return Ok(0);
        }
        let before = self.items.len();
        self.items
            .retain(|it| !(it.trashed && expired_ids.iter().any(|id| id == &it.id)));
        let removed = before.saturating_sub(self.items.len());
        self.cleanup_item_artifacts(&expired_ids);
        if removed > 0 {
            self.persist()?;
        }
        Ok(removed)
    }

    /// Trích xuất plaintext của một trường nhạy cảm cụ thể.
    pub fn reveal_field(&self, item_id: &str, field_id: &str) -> Result<String, DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let Some(item) = self.items.iter().find(|it| it.id == item_id) else {
            return Err(DomainError::NotFound(format!("Item {item_id} not found")));
        };
        match field_id {
            "password" | "payload.password" => Ok(item.password.clone()),
            "totp" | "totpSecret" | "payload.totp" => Ok(item.totp_secret.clone()),
            "sshPrivateKey" | "payload.ssh_private_key" => Ok(item.ssh_private_key.clone()),
            "cardNumber" | "payload.card_number" => Ok(item.card_number.clone()),
            "cardCvv" | "payload.cvv" => Ok(item.card_cvv.clone()),
            "consolePassword" | "payload.console_password" => {
                Ok(item.server_details.console_password.clone())
            }
            "baseStationPassword" | "payload.base_station_password" => {
                Ok(item.wifi_details.base_station_password.clone())
            }
            "attachedStoragePassword" | "payload.attached_storage_password" => {
                Ok(item.wifi_details.attached_storage_password.clone())
            }
            "cardPin" | "payload.pin" => Ok(item.card_details.pin.clone()),
            "accountNumber" | "payload.account_number" => {
                Ok(item.bank_account_details.account_number.clone())
            }
            "iban" | "payload.iban" => Ok(item.bank_account_details.iban.clone()),
            "accountPin" | "payload.account_pin" => Ok(item.bank_account_details.pin.clone()),
            "recoveryPhrase" | "payload.recovery_phrase" => {
                Ok(item.crypto_wallet_details.recovery_phrase.clone())
            }
            "walletPassphrase" | "payload.wallet_passphrase" => {
                Ok(item.crypto_wallet_details.passphrase.clone())
            }
            "walletPin" | "payload.wallet_pin" => Ok(item.crypto_wallet_details.pin.clone()),
            "walletPrivateKey" | "payload.wallet_private_key" => {
                Ok(item.crypto_wallet_details.private_key.clone())
            }
            other => {
                let cf_id = other.strip_prefix("custom:").unwrap_or(other);
                for cf in &item.custom_fields {
                    if cf.id == cf_id || cf.label == cf_id {
                        return Ok(cf.value.clone());
                    }
                }
                Err(DomainError::NotFound(format!("Field {field_id} not found")))
            }
        }
    }

    /// Lấy lịch sử các bản sửa đổi của một mục.
    pub fn list_history_json(&self, item_id: &str) -> Result<String, DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let mut arr = JsonValue::new_array();
        if let Some((_, list)) = self.revisions.iter().find(|(id, _)| id == item_id) {
            for r in list {
                let mut obj = r.to_json();
                // History is shown in the app; passkey keys never leave the vault.
                obj.insert("snapshot", r.snapshot.to_client_json());
                arr.push(obj);
            }
        }
        Ok(arr.to_json_string())
    }

    /// Khôi phục một mục về bản sửa đổi lịch sử chỉ định.
    pub fn restore_history(&mut self, item_id: &str, revision: u32) -> Result<(), DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let snapshot = self
            .revisions
            .iter()
            .find(|(id, _)| id == item_id)
            .and_then(|(_, list)| list.iter().find(|r| r.revision == revision))
            .map(|r| r.snapshot.clone());

        if let Some(mut snap) = snapshot {
            // Revisions hold no logo, so the item keeps the one it has.
            if let Some(item) = self.items.iter().find(|it| it.id == item_id) {
                snap.custom_icon = item.custom_icon.clone();
            }
            self.upsert_item(snap)?;
            Ok(())
        } else {
            Err(DomainError::NotFound(format!(
                "Revision {revision} for item {item_id} not found"
            )))
        }
    }

    /// Lấy danh sách tệp đính kèm của một mục dưới dạng JSON `[]`.
    pub fn list_attachments_json(&self, item_id: &str) -> Result<String, DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let mut arr = JsonValue::new_array();
        for att in &self.attachments {
            if att.item_id == item_id {
                arr.push(att.to_json());
            }
        }
        Ok(arr.to_json_string())
    }

    /// Đính kèm và mã hóa streaming (chunk 64KB) một tệp vào mục chỉ định.
    pub fn add_attachment(&mut self, item_id: &str, src_path: &str) -> Result<String, DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let p = Path::new(src_path);
        if !p.exists() {
            return Err(DomainError::NotFound(format!(
                "Source file not found: {src_path}"
            )));
        }
        let att_id = format!("att-{}", generate_uuid_v4());
        let size_bytes = self.storage.store_attachment_file(&self.dek, &att_id, p)?;

        let file_name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("attachment.bin")
            .to_string();
        let meta = AttachmentMeta {
            id: att_id,
            item_id: item_id.to_string(),
            file_name,
            size_bytes,
            created_at: current_timestamp_ms(),
        };
        let json = meta.to_json().to_json_string();
        self.attachments.push(meta);
        self.persist()?;
        Ok(json)
    }

    /// Giải mã streaming và xuất tệp đính kèm ra đường dẫn đích.
    pub fn export_attachment(
        &self,
        attachment_id: &str,
        dst_path: &str,
    ) -> Result<(), DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        self.storage
            .export_attachment_file(&self.dek, attachment_id, Path::new(dst_path))
    }

    /// Xóa một tệp đính kèm.
    pub fn delete_attachment(&mut self, attachment_id: &str) -> Result<(), DomainError> {
        self.ensure_writable()?;
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        let prev_len = self.attachments.len();
        self.attachments.retain(|a| a.id != attachment_id);
        self.storage.delete_attachment_file(attachment_id)?;
        if self.attachments.len() == prev_len {
            return Err(DomainError::NotFound(format!(
                "Attachment {attachment_id} not found"
            )));
        }
        self.persist()?;
        Ok(())
    }
}

/// Ghép passkey của bản sắp lưu với bản đang lưu (`stored`) theo Credential ID.
///
/// Giao diện không bao giờ nhận khóa riêng tư (`VaultItem::to_client_json`), nên
/// passkey thiếu khóa lấy lại khóa đã lưu. Những gì chỉ lõi ghi thì lấy từ bản đã lưu,
/// và bộ đếm, lần dùng không bao giờ lùi (một trình sửa mở từ trước lần đăng nhập, hay
/// một bản lịch sử cũ, không được làm trang web từ chối passkey như bị nhân bản).
/// Passkey không có khóa ở cả hai phía thì không ký được nên bị bỏ.
fn merge_stored_passkeys(incoming: &mut Vec<PasskeyCredential>, stored: &[PasskeyCredential]) {
    for passkey in incoming.iter_mut() {
        let Some(old) = stored
            .iter()
            .find(|p| p.credential_id == passkey.credential_id)
        else {
            continue;
        };
        if passkey.private_key.is_empty() {
            passkey.private_key = old.private_key.clone();
        }
        passkey.backup_eligible = old.backup_eligible;
        passkey.created_at = old.created_at;
        passkey.sign_count = passkey.sign_count.max(old.sign_count);
        passkey.last_used_at = passkey.last_used_at.max(old.last_used_at);
    }
    incoming.retain(|p| !p.private_key.is_empty());
}
