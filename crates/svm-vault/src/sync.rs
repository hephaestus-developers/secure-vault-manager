//! Syncing with an encrypted file that other devices read and write too.
//!
//! The work is done on bytes ([`SyncSource`], [`VaultService::sync_with`]), because a phone
//! gets files as streams. [`VaultService::sync_with_file`] adds the paths of a desktop.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::Path;

use svm_crypto::{sha256, HybridSecretKey};
use svm_domain::DomainError;
use svm_transfer::{
    is_sealed_backup, parse_import_bundle_bytes, parse_sealed_backup_bundle, Backup, ImportBundle,
    TransferFormat,
};

use crate::defaults::current_timestamp_ms;
use crate::merge::{MergeCounts, Merged, Resolution, VaultRecords};
use crate::service::{SyncFile, VaultService};

/// The contents of a sync file, opened.
#[derive(Clone)]
pub struct SyncSource {
    records: VaultRecords,
    /// Of the bytes it was read from; `None` when there was no file yet.
    digest: Option<[u8; 32]>,
    sealed: bool,
}

impl From<ImportBundle> for VaultRecords {
    fn from(bundle: ImportBundle) -> Self {
        let mut records = Self::default();
        records.vaults = bundle.vaults;
        records.items = bundle.items;
        records.trash = bundle.trash;
        records.tombstones = bundle.tombstones;
        records
    }
}

impl SyncSource {
    /// Opens the bytes of a sync file, or of a backup made by another device. `None` is a
    /// file to be created. `identity` is for a backup sealed for this vault.
    pub fn open(
        bytes: Option<&[u8]>,
        password: &str,
        identity: Option<&HybridSecretKey>,
    ) -> Result<Self, DomainError> {
        let Some(bytes) = bytes else {
            return Ok(Self {
                records: VaultRecords::default(),
                digest: None,
                sealed: false,
            });
        };
        if bytes.is_empty() {
            // A copy still being transferred: merging nothing and writing over it would
            // be wrong, whoever made it.
            return Err(DomainError::Parse("The sync file is empty".to_string()));
        }
        let sealed = is_sealed_backup(bytes);
        let bundle = match identity {
            Some(key) if sealed => parse_sealed_backup_bundle(bytes, key)?,
            _ => parse_import_bundle_bytes(TransferFormat::Svm, bytes, password)?,
        };
        Ok(Self {
            records: bundle.into(),
            digest: Some(sha256(bytes)),
            sealed,
        })
    }

    /// Whether there was no file yet.
    pub fn is_new(&self) -> bool {
        self.digest.is_none()
    }

    /// Whether the file is a backup sealed for this vault: it can be merged, but not
    /// written back for the device it came from.
    pub fn is_sealed(&self) -> bool {
        self.sealed
    }

    fn is_still(&self, bytes: Option<&[u8]>) -> bool {
        self.digest == bytes.map(sha256)
    }
}

/// Reads the file at `path`; `None` when there is none.
pub fn read_sync_file(path: &Path) -> Result<Option<Vec<u8>>, DomainError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(DomainError::Io(e.to_string())),
    }
}

impl VaultService {
    /// What syncing with `source` would change here.
    pub fn preview_sync(&self, source: &SyncSource) -> Result<Merged, DomainError> {
        self.preview_merge(source.records.clone())
    }

    /// Merges `source` into the vault, then returns the new contents of the sync file
    /// (`None` for a sealed backup).
    pub fn sync_with(
        &mut self,
        source: &SyncSource,
        password: &str,
        choices: &HashMap<String, Resolution>,
    ) -> Result<(MergeCounts, Option<Vec<u8>>), DomainError> {
        if !source.sealed && password.is_empty() {
            return Err(DomainError::InvalidArg(
                "The sync file needs a password".to_string(),
            ));
        }
        let counts = self.merge_source(source, choices)?;
        if source.sealed {
            return Ok((counts, None));
        }
        Ok((counts, Some(self.export_for_sync(password)?)))
    }

    /// Merges `source` into the vault and writes nothing back.
    pub fn merge_source(
        &mut self,
        source: &SyncSource,
        choices: &HashMap<String, Resolution>,
    ) -> Result<MergeCounts, DomainError> {
        self.merge_records(source.records.clone(), choices)
    }

    /// The contents of a sync file with everything another device needs.
    pub fn export_for_sync(&self, password: &str) -> Result<Vec<u8>, DomainError> {
        if !self.is_unlocked() {
            return Err(DomainError::Locked);
        }
        let backup = Backup {
            items: &self.items,
            vaults: &self.vaults,
            trash: &self.trash,
            tombstones: &self.tombstones,
        };
        backup.encrypt(password)
    }

    /// Syncs with the file at `path`, whose contents were read into `source`, and
    /// remembers it for the next time.
    pub fn sync_with_file(
        &mut self,
        path: &str,
        password: &str,
        source: &SyncSource,
        choices: &HashMap<String, Resolution>,
    ) -> Result<MergeCounts, DomainError> {
        let file = Path::new(path);
        // Another device may have written in the meantime; its edits must not be lost.
        if !source.is_still(read_sync_file(file)?.as_deref()) {
            return Err(DomainError::Conflict(
                "The sync file has changed since it was read. Sync again.".to_string(),
            ));
        }
        let (counts, bytes) = self.sync_with(source, password, choices)?;
        let Some(bytes) = bytes else {
            return Ok(counts);
        };
        svm_storage::atomic_write_file(file, &bytes).map_err(|e| {
            DomainError::Io(format!(
                "This vault is up to date, but the sync file could not be written: {}",
                e.message()
            ))
        })?;
        self.set_sync_file(Some(SyncFile {
            path: path.to_string(),
            password: password.to_string(),
            synced_at: current_timestamp_ms(),
        }))?;
        Ok(counts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svm_domain::VaultItem;
    use svm_storage::VaultStorage;

    #[test]
    fn devices_sync_through_one_file() {
        let root =
            std::env::temp_dir().join(format!("svm_sync_{}", svm_crypto::generate_uuid_v4()));
        let device = |name: &str| {
            let dir = root.join(name);
            let mut svc = VaultService::with_storage(VaultStorage::new(dir.to_str().unwrap()));
            svc.create_vault("Personal", name).unwrap();
            svc
        };
        let (mut a, mut b) = (device("a"), device("b"));
        let file = root.join("shared.svm");
        let path = file.to_str().unwrap();
        let open = |pw: &str| {
            let bytes = read_sync_file(&file).unwrap();
            SyncSource::open(bytes.as_deref(), pw, None)
        };
        let none = HashMap::new();
        let add = |svc: &mut VaultService, title: &str| {
            let item = VaultItem {
                title: title.into(),
                ..Default::default()
            };
            svc.upsert_item(item).unwrap();
        };

        add(&mut a, "from a");
        add(&mut b, "from b");
        let new = open("shared").unwrap();
        assert!(new.is_new());
        assert!(a.sync_with_file(path, "", &new, &none).is_err());
        a.sync_with_file(path, "shared", &new, &none).unwrap();
        assert!(open("wrong").is_err());

        let source = open("shared").unwrap();
        let preview = b.preview_sync(&source).unwrap();
        assert_eq!((preview.changes.len(), preview.outgoing), (1, 1));
        assert_eq!(b.items().len(), 1);
        // A writes between the preview and the answer: nothing is overwritten.
        add(&mut a, "late");
        a.sync_with_file(path, "shared", &open("shared").unwrap(), &none)
            .unwrap();
        let written = std::fs::read(&file).unwrap();
        assert!(b.sync_with_file(path, "shared", &source, &none).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), written);
        assert_eq!(b.items().len(), 1);

        b.sync_with_file(path, "shared", &open("shared").unwrap(), &none)
            .unwrap();
        a.sync_with_file(path, "shared", &open("shared").unwrap(), &none)
            .unwrap();
        assert_eq!((a.items().len(), b.items().len()), (3, 3));

        // The file is remembered inside the vault, and forgotten on request.
        b.lock();
        assert!(b.sync_file().is_none());
        b.unlock_with_credentials("", "b").unwrap();
        let saved = b.sync_file().unwrap();
        assert_eq!(
            (saved.path.as_str(), saved.password.as_str()),
            (path, "shared")
        );
        assert!(saved.synced_at > 0);
        b.set_sync_file(None).unwrap();
        assert!(b.sync_file().is_none());

        // A half-copied file is refused; a sealed backup is merged but not written.
        std::fs::write(&file, "").unwrap();
        assert!(open("shared").is_err());
        add(&mut a, "sealed");
        let key = b.pq_identity().unwrap();
        let sealed = Backup {
            items: a.items(),
            vaults: a.vaults(),
            ..Default::default()
        };
        let sealed = sealed.seal(&key.public_key()).unwrap();
        let source = SyncSource::open(Some(&sealed), "", Some(&key)).unwrap();
        assert!(source.is_sealed());
        let (counts, bytes) = b.sync_with(&source, "", &none).unwrap();
        assert_eq!((counts.added, bytes), (1, None));
        let _ = std::fs::remove_dir_all(root);
    }
}
