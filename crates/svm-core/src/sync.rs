//! Syncing the vault with a file shared between devices, for the app's interface.

use std::collections::HashMap;
use std::path::Path;

use svm_domain::JsonValue;
use svm_transfer::is_sealed_backup;
use svm_vault::{read_sync_file, ChangeKind, MergeCounts, Resolution, SyncSource};

use crate::bridge::{ffi, ffi_str_err, ffi_str_ok, FfiContext};
use crate::context::EVENT_ITEMS_CHANGED;

/// A sync file that was read and shown to the user, waiting for the answer.
pub(crate) struct PendingSync {
    path: String,
    password: String,
    source: SyncSource,
}

impl Drop for PendingSync {
    fn drop(&mut self) {
        svm_crypto::zeroize_string(&mut self.password);
    }
}

fn number(value: impl Into<i64>) -> JsonValue {
    JsonValue::Number(value.into() as f64)
}

fn counts_json(counts: &MergeCounts) -> JsonValue {
    let mut obj = JsonValue::new_object();
    for (key, count) in [
        ("added", counts.added),
        ("updated", counts.updated),
        ("deleted", counts.deleted),
        ("conflicts", counts.conflicts),
        ("outgoing", counts.outgoing),
    ] {
        obj.insert(key, number(count as i64));
    }
    obj
}

impl FfiContext {
    /// The remembered sync file: `{"path","syncedAt"}`, or `{}`.
    pub fn sync_status(&self) -> ffi::FfiStringResult {
        let Ok(rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };
        let mut obj = JsonValue::new_object();
        if let Some(file) = rt.vault_service.sync_file() {
            obj.insert("path", JsonValue::String(file.path.clone()));
            obj.insert("syncedAt", number(file.synced_at));
        }
        ffi_str_ok(obj.to_json_string())
    }

    /// Stops using the remembered sync file. The file itself stays.
    pub fn sync_forget(&mut self) -> ffi::FfiStringResult {
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };
        match rt.vault_service.set_sync_file(None) {
            Ok(()) => ffi_str_ok("{}".to_string()),
            Err(e) => ffi_str_err(e.message()),
        }
    }

    /// Reads the sync file and returns what syncing would change here. An empty
    /// `password` means the remembered one. Changes nothing.
    ///
    /// `{"isNew","isSealed","outgoing","changes":[{"kind","id","title","category",
    /// "mineAt","theirsAt","fields"}]}`; `kind` is `added`, `updated`, `deleted` or
    /// `conflict`.
    pub fn sync_preview(&self, path: &str, password: &str) -> ffi::FfiStringResult {
        let bytes = match read_sync_file(Path::new(path)) {
            Ok(bytes) => bytes,
            Err(e) => return ffi_str_err(e.message()),
        };
        let mut password = password.to_string();
        let mut identity = None;
        {
            let Ok(mut rt) = self.inner.runtime.lock() else {
                return ffi_str_err("Runtime mutex poisoned");
            };
            if !rt.vault_service.is_unlocked() {
                return ffi_str_err("Vault is locked");
            }
            rt.pending_sync = None;
            if password.is_empty() {
                let known = rt.vault_service.sync_file().filter(|f| f.path == path);
                password = known.map(|f| f.password.clone()).unwrap_or_default();
            }
            if bytes.as_deref().is_some_and(is_sealed_backup) {
                match rt.vault_service.pq_identity() {
                    Ok(key) => identity = Some(key),
                    Err(e) => return ffi_str_err(e.message()),
                }
            }
        }
        // Deriving the key takes a while: the app stays usable meanwhile.
        let source = match SyncSource::open(bytes.as_deref(), &password, identity.as_ref()) {
            Ok(source) => source,
            Err(e) => return ffi_str_err(e.message()),
        };
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };
        let merged = match rt.vault_service.preview_sync(&source) {
            Ok(merged) => merged,
            Err(e) => return ffi_str_err(e.message()),
        };
        let changes = merged.changes.iter().map(|change| {
            let mut obj = JsonValue::new_object();
            let kind = match change.kind {
                ChangeKind::Added => "added",
                ChangeKind::Updated => "updated",
                ChangeKind::Deleted => "deleted",
                ChangeKind::Conflict => "conflict",
            };
            obj.insert("kind", JsonValue::String(kind.into()));
            obj.insert("id", JsonValue::String(change.item_id.clone()));
            obj.insert("title", JsonValue::String(change.title.clone()));
            obj.insert(
                "category",
                JsonValue::String(change.category.as_str().into()),
            );
            obj.insert("mineAt", number(change.mine_at));
            obj.insert("theirsAt", number(change.theirs_at));
            let fields = change.fields.iter().cloned().map(JsonValue::String);
            obj.insert("fields", JsonValue::Array(fields.collect()));
            obj
        });
        let mut obj = JsonValue::new_object();
        obj.insert("isNew", JsonValue::Bool(source.is_new()));
        obj.insert("isSealed", JsonValue::Bool(source.is_sealed()));
        obj.insert("outgoing", number(merged.outgoing as i64));
        obj.insert("changes", JsonValue::Array(changes.collect()));
        rt.pending_sync = Some(PendingSync {
            path: path.to_string(),
            password,
            source,
        });
        ffi_str_ok(obj.to_json_string())
    }

    /// The vault as the contents of a sync file, for a device on the local network.
    pub fn sync_export(&self, password: &str) -> Result<Vec<u8>, String> {
        let Ok(rt) = self.inner.runtime.lock() else {
            return Err("Runtime mutex poisoned".into());
        };
        rt.vault_service
            .export_for_sync(password)
            .map_err(|e| e.message().to_string())
    }

    /// Merges what that device made of [`FfiContext::sync_export`]. Items edited here in
    /// the meantime are kept. Returns the counts like [`FfiContext::sync_apply`].
    pub fn sync_receive(&mut self, bytes: &[u8], password: &str) -> ffi::FfiStringResult {
        let source = match SyncSource::open(Some(bytes), password, None) {
            Ok(source) => source,
            Err(e) => return ffi_str_err(e.message()),
        };
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };
        let result = rt.vault_service.merge_source(&source, &HashMap::new());
        rt.sync_ssh_keys();
        drop(rt);
        self.inner
            .emit_event(EVENT_ITEMS_CHANGED, "{\"action\":\"sync\"}");
        match result {
            Ok(counts) => ffi_str_ok(counts_json(&counts).to_json_string()),
            Err(e) => ffi_str_err(e.message()),
        }
    }

    /// Carries out the last [`FfiContext::sync_preview`]. `choices` maps ids of items in
    /// conflict to `mine` or `theirs`; both versions are kept for the others. Returns the
    /// counts `{"added","updated","deleted","conflicts","outgoing"}`.
    pub fn sync_apply(&mut self, choices: &str) -> ffi::FfiStringResult {
        let choices: HashMap<String, Resolution> = JsonValue::parse(choices)
            .ok()
            .as_ref()
            .and_then(|v| v.as_object())
            .unwrap_or_default()
            .iter()
            .filter_map(|(id, choice)| {
                let choice = match choice.as_str()? {
                    "mine" => Resolution::Mine,
                    "theirs" => Resolution::Theirs,
                    _ => Resolution::Both,
                };
                Some((id.clone(), choice))
            })
            .collect();
        let Ok(mut rt) = self.inner.runtime.lock() else {
            return ffi_str_err("Runtime mutex poisoned");
        };
        let Some(pending) = rt.pending_sync.take() else {
            return ffi_str_err("The sync is no longer open. Start it again.");
        };
        let result = rt.vault_service.sync_with_file(
            &pending.path,
            &pending.password,
            &pending.source,
            &choices,
        );
        // Also after an error: the vault may be merged although the file was not written.
        rt.sync_ssh_keys();
        drop(rt);
        self.inner
            .emit_event(EVENT_ITEMS_CHANGED, "{\"action\":\"sync\"}");
        match result {
            Ok(counts) => ffi_str_ok(counts_json(&counts).to_json_string()),
            Err(e) => ffi_str_err(e.message()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::create_context;

    #[test]
    fn a_second_vault_syncs_through_the_app_interface() {
        let root =
            std::env::temp_dir().join(format!("svm_core_sync_{}", svm_crypto::generate_uuid_v4()));
        let open = |name: &str| {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let mut app = create_context(dir.to_str().unwrap());
            assert!(app.create_vault("Personal", "pw").success);
            app
        };
        let file = root.join("sync.svm");
        let path = file.to_str().unwrap();
        let json = |res: ffi::FfiStringResult| {
            assert!(res.success, "{}", res.error_message);
            JsonValue::parse(&res.value).unwrap()
        };
        let (mut a, mut b) = (open("a"), open("b"));
        assert!(
            a.upsert_item(r#"{"id":"x","title":"Mail","password":"1"}"#)
                .success
        );
        let preview = json(a.sync_preview(path, "shared"));
        assert!(preview.get_bool_or("isNew", false));
        assert_eq!(preview.get_i64_or("outgoing", 0), 1);
        json(a.sync_apply("{}"));
        assert!(!a.sync_apply("{}").success);
        assert_eq!(json(a.sync_status()).get_str_or("path", ""), path);

        assert!(!b.sync_preview(path, "wrong").success);
        assert!(!b.sync_apply("{}").success);
        json(b.sync_preview(path, "shared"));
        assert_eq!(json(b.sync_apply("{}")).get_i64_or("added", 0), 1);

        // Both change the item: the answer decides, and no password is asked again.
        assert!(
            a.upsert_item(r#"{"id":"x","title":"Mail","password":"from-a"}"#)
                .success
        );
        assert!(
            b.upsert_item(r#"{"id":"x","title":"Mail","password":"from-b"}"#)
                .success
        );
        json(a.sync_preview(path, ""));
        json(a.sync_apply("{}"));
        let res = b.sync_preview(path, "");
        assert!(!res.value.contains("from-"));
        let preview = json(res);
        let change = &preview.get("changes").unwrap().as_array().unwrap()[0];
        assert_eq!(change.get_str_or("kind", ""), "conflict");
        json(b.sync_apply(r#"{"x":"mine"}"#));
        json(a.sync_preview(path, ""));
        assert_eq!(json(a.sync_apply("{}")).get_i64_or("updated", 0), 1);
        assert_eq!(a.reveal_field("x", "password").value, "from-b");

        // Locking drops what was read.
        json(a.sync_preview(path, ""));
        a.lock_vault();
        assert!(!a.sync_apply("{}").success);
        assert!(!a.sync_preview(path, "").success);
        json(b.sync_forget());
        assert!(!json(b.sync_status()).to_json_string().contains("path"));
        let _ = std::fs::remove_dir_all(root);
    }
}
