//! Merging the vault with a copy from another device.
//!
//! [`merge`] changes nothing by itself and its result does not depend on which side is
//! the local one, so two devices that exchange copies in any order end up with the same
//! records. The rules are described in `docs/16`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use svm_crypto::{hex_encode, sha256, zeroize_string};
use svm_domain::{
    Category, DomainError, EditVersion, JsonValue, RecordKind, Tombstone, TrashItem, VaultItem,
    VaultProfile, VersionOrder,
};

use crate::defaults::current_timestamp_ms;
use crate::migration::convert_legacy_passkey_item;
use crate::service::{zeroize_vault_item, VaultService};

const PERSONAL: &str = "personal";
const COPY_SUFFIX: &str = " (conflict copy)";

/// The records two devices exchange. Wiped when dropped.
#[derive(Debug, Clone, Default)]
pub struct VaultRecords {
    pub vaults: Vec<VaultProfile>,
    pub items: Vec<VaultItem>,
    pub trash: Vec<TrashItem>,
    pub tombstones: Vec<Tombstone>,
}

impl Drop for VaultRecords {
    fn drop(&mut self) {
        self.items.iter_mut().for_each(zeroize_vault_item);
    }
}

impl VaultRecords {
    /// Gives records from older versions of the app a version to compare.
    pub(crate) fn assign_versions(vaults: &mut [VaultProfile], items: &mut [VaultItem]) {
        for vault in vaults.iter_mut().filter(|v| v.version.is_empty()) {
            vault.version = EditVersion::base(&vault_key(vault));
        }
        for item in items.iter_mut().filter(|it| it.version.is_empty()) {
            item.version = EditVersion::base(&content_key(item));
        }
    }

    fn prepare(&mut self) {
        self.items.iter_mut().for_each(|item| {
            convert_legacy_passkey_item(item);
        });
        Self::assign_versions(&mut self.vaults, &mut self.items);
    }
}

/// What to do with an item that was edited on both sides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Resolution {
    /// Keep the later edit, and the other one as a separate item.
    #[default]
    Both,
    /// Keep the item of this vault; the other one goes to its history.
    Mine,
    /// Keep the item of the other device; this one goes to its history.
    Theirs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Updated,
    Deleted,
    Conflict,
}

/// One change a merge makes to the local vault, for the user to look over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub item_id: String,
    pub title: String,
    pub category: Category,
    /// When each side was last edited; `0` when that side has no such item.
    pub mine_at: i64,
    pub theirs_at: i64,
    /// Names of the fields that differ, never their values.
    pub fields: Vec<String>,
}

/// The outcome of a merge.
#[derive(Default)]
pub struct Merged {
    pub records: VaultRecords,
    pub changes: Vec<Change>,
    /// Whether the vault profiles or deletions kept here change.
    pub other_changes: bool,
    /// How many items the other side lacks, or has in an older version.
    pub outgoing: usize,
    /// Replaced contents, to record in the history of their items.
    replaced: Vec<(String, VaultItem)>,
}

impl Merged {
    pub fn count(&self, kind: ChangeKind) -> usize {
        self.changes.iter().filter(|c| c.kind == kind).count()
    }

    fn changes_local(&self) -> bool {
        self.other_changes || !self.changes.is_empty()
    }
}

/// The item without what does not count as an edit of its content: bookkeeping, derived
/// values, sign-in counters, and the flags merged on their own.
fn content_json(item: &VaultItem) -> JsonValue {
    let mut plain = item.clone();
    plain.vault_id.clear();
    plain.version = EditVersion::default();
    (plain.created_at, plain.updated_at) = (0, 0);
    plain.password_strength_score = 0;
    plain.is_ssh_loaded = false;
    plain.has_totp = false;
    (plain.favorite, plain.archived, plain.trashed) = (false, false, false);
    for passkey in &mut plain.passkeys {
        (passkey.sign_count, passkey.last_used_at) = (0, 0);
    }
    if !plain.ssh_private_key.is_empty() {
        plain.ssh_public_key.clear();
        plain.ssh_fingerprint.clear();
    }
    let json = plain.to_json();
    zeroize_vault_item(&mut plain);
    json
}

fn key_of(mut text: String) -> String {
    let key = hex_encode(&sha256(text.as_bytes())[..16]);
    zeroize_string(&mut text);
    key
}

/// Identifies the content of `item`; equal content has equal keys on every device.
fn content_key(item: &VaultItem) -> String {
    key_of(content_json(item).to_json_string())
}

fn vault_key(vault: &VaultProfile) -> String {
    key_of(
        [&vault.name, &vault.icon_name, &vault.description]
            .map(|text| format!("{}:{text}", text.len()))
            .concat(),
    )
}

/// Names of the fields in which two items differ.
fn different_fields(a: &VaultItem, b: &VaultItem) -> Vec<String> {
    let (a, b) = (content_json(a), content_json(b));
    let keys = |json: &JsonValue| -> BTreeSet<String> {
        let pairs = json.as_object().unwrap_or_default();
        pairs.iter().map(|(key, _)| key.clone()).collect()
    };
    keys(&a)
        .union(&keys(&b))
        .filter(|key| a.get(key) != b.get(key) && *key != "hasPasskey")
        .cloned()
        .collect()
}

fn same_flags(a: &VaultItem, b: &VaultItem) -> bool {
    (a.favorite, a.archived, a.trashed, &a.vault_id)
        == (b.favorite, b.archived, b.trashed, &b.vault_id)
}

/// Whether `incoming` holds nothing the stored `own` does not already have.
pub(crate) fn same_item(own: &VaultItem, incoming: &VaultItem) -> bool {
    own.id == incoming.id && same_flags(own, incoming) && content_key(own) == content_key(incoming)
}

/// Sign-in counters never go back, whichever side wins.
fn raise_counters(item: &mut VaultItem, other: &VaultItem) {
    for passkey in &mut item.passkeys {
        if let Some(seen) = other.passkey(&passkey.credential_id) {
            passkey.sign_count = passkey.sign_count.max(seen.sign_count);
            passkey.last_used_at = passkey.last_used_at.max(seen.last_used_at);
        }
    }
}

/// The losing side of a conflict as an item of its own. Both devices build the same one.
fn conflict_copy(loser: &VaultItem, winner: &VaultItem) -> VaultItem {
    let mut copy = loser.clone();
    let id = key_of(format!("{}/{}", loser.id, content_key(loser)));
    copy.id = format!(
        "{}-{}-{}-{}-{}",
        &id[..8],
        &id[8..12],
        &id[12..16],
        &id[16..20],
        &id[20..]
    );
    if !copy.title.ends_with(COPY_SUFFIX) {
        copy.title.push_str(COPY_SUFFIX);
    }
    // Two items offering one passkey would only confuse the sign-in.
    copy.passkeys
        .retain(|p| winner.passkey(&p.credential_id).is_none());
    copy.version = EditVersion::base(&content_key(&copy));
    copy
}

type Graves = BTreeMap<String, Tombstone>;

fn graves(kind: RecordKind, a: &[Tombstone], b: &[Tombstone]) -> Graves {
    let mut out = Graves::new();
    for tombstone in a.iter().chain(b).filter(|t| t.kind == kind) {
        match out.get_mut(&tombstone.id) {
            Some(known) => {
                known.version.join(&tombstone.version);
                known.deleted_at = known.deleted_at.max(tombstone.deleted_at);
                if known.merged_into < tombstone.merged_into {
                    known.merged_into = tombstone.merged_into.clone();
                }
            }
            None => {
                out.insert(tombstone.id.clone(), tombstone.clone());
            }
        }
    }
    out
}

/// Removes the grave of a record that lives on, because it has edits the deletion did
/// not know of. `false` when the deletion covers the record.
fn survives(graves: &mut Graves, id: &str, version: &mut EditVersion) -> bool {
    match graves.get(id) {
        Some(grave) if grave.version.contains(version) => false,
        Some(_) => {
            if let Some(grave) = graves.remove(id) {
                version.join(&grave.version);
            }
            true
        }
        None => true,
    }
}

/// The vault `id` became part of, or `id` itself.
fn follow(graves: &Graves, id: &str) -> String {
    let mut seen = HashSet::from([id]);
    let mut at = id;
    while let Some(next) = graves
        .get(at)
        .map(|g| g.merged_into.as_str())
        .filter(|next| !next.is_empty())
    {
        if !seen.insert(next) {
            break;
        }
        at = next;
    }
    at.to_string()
}

fn merge_profiles(a: &VaultProfile, b: &VaultProfile) -> VaultProfile {
    // Between two that were never edited, the older one: a phone that was just set up must
    // not rename the vault it joins.
    let rank = |v: &VaultProfile| (v.version.latest(), Reverse(v.created_at), vault_key(v));
    let a_wins = match a.version.compare(&b.version) {
        VersionOrder::Newer => true,
        VersionOrder::Older => false,
        VersionOrder::Equal | VersionOrder::Diverged => rank(a) >= rank(b),
    };
    let mut out = if a_wins { a.clone() } else { b.clone() };
    out.id = a.id.clone();
    out.version.join(&a.version);
    out.version.join(&b.version);
    out.created_at = a.created_at.min(b.created_at);
    out
}

/// Vaults of the same name, created separately on both devices, are the same vault.
fn unite_same_names(mine: &[VaultProfile], theirs: &[VaultProfile], graves: &mut Graves, now: i64) {
    let name = |v: &VaultProfile| v.name.trim().to_lowercase();
    let only_in = |own: &[VaultProfile], other: &[VaultProfile], graves: &Graves| {
        let mut own: Vec<VaultProfile> = own
            .iter()
            .filter(|v| other.iter().all(|o| o.id != v.id) && !graves.contains_key(&v.id))
            .cloned()
            .collect();
        own.sort_by(|a, b| a.id.cmp(&b.id));
        own
    };
    let mut others = only_in(theirs, mine, graves);
    for vault in only_in(mine, theirs, graves) {
        let Some(pos) = others.iter().position(|o| name(o) == name(&vault)) else {
            continue;
        };
        let other = others.remove(pos);
        let keep_first = vault.id == PERSONAL || (other.id != PERSONAL && vault.id < other.id);
        let (kept, gone) = if keep_first {
            (vault, other)
        } else {
            (other, vault)
        };
        graves.insert(
            gone.id.clone(),
            Tombstone {
                kind: RecordKind::Vault,
                id: gone.id,
                // The kept vault takes over its edits, see `merge`.
                version: EditVersion::default(),
                deleted_at: now,
                merged_into: kept.id,
            },
        );
    }
}

/// Merges `theirs` into `mine`. `choices` settles conflicts by item id; the rest keep
/// both versions. `device` marks the choices as edits made here.
pub fn merge(
    mut mine: VaultRecords,
    mut theirs: VaultRecords,
    choices: &HashMap<String, Resolution>,
    device: &str,
) -> Merged {
    let now = current_timestamp_ms();
    mine.prepare();
    theirs.prepare();
    let mut out = Merged::default();

    // Vaults first: items need to know where they go.
    let mut vault_graves = graves(RecordKind::Vault, &mine.tombstones, &theirs.tombstones);
    unite_same_names(&mine.vaults, &theirs.vaults, &mut vault_graves, now);
    let mut order: Vec<String> = Vec::new();
    let mut vaults: HashMap<String, VaultProfile> = HashMap::new();
    for profile in mine.vaults.iter().chain(&theirs.vaults) {
        let mut profile = profile.clone();
        let target = follow(&vault_graves, &profile.id);
        if target != profile.id {
            if let Some(grave) = vault_graves.get_mut(&profile.id) {
                if grave.version.contains(&profile.version) {
                    continue;
                }
                grave.version.join(&profile.version);
            }
            profile.id = target.clone();
            profile.is_default = false;
        }
        match vaults.get_mut(&target) {
            Some(known) => {
                let is_default = known.is_default;
                *known = merge_profiles(known, &profile);
                known.is_default = is_default;
            }
            None => {
                profile.is_default &= mine.vaults.iter().any(|v| v.id == profile.id);
                order.push(target.clone());
                vaults.insert(target, profile);
            }
        }
    }
    for item in mine.items.iter_mut().chain(&mut theirs.items) {
        item.vault_id = follow(&vault_graves, &item.vault_id);
    }

    let mut item_graves = graves(RecordKind::Item, &mine.tombstones, &theirs.tombstones);
    let mut incoming: HashMap<&str, &VaultItem> =
        theirs.items.iter().map(|it| (it.id.as_str(), it)).collect();
    let mut copies: Vec<VaultItem> = Vec::new();
    let mut items: Vec<VaultItem> = Vec::with_capacity(mine.items.len() + theirs.items.len());
    let change = |kind, item: &VaultItem, mine_at, theirs_at| Change {
        kind,
        item_id: item.id.clone(),
        title: item.title.clone(),
        category: item.category,
        mine_at,
        theirs_at,
        fields: Vec::new(),
    };

    for own in &mine.items {
        let mut item = match incoming.remove(own.id.as_str()) {
            Some(other) => merge_item(own, other, choices, device, now, &mut copies, &mut out),
            None => own.clone(),
        };
        if survives(&mut item_graves, &own.id, &mut item.version) {
            items.push(item);
        } else {
            zeroize_vault_item(&mut item);
            // A conflict or update of an item that is gone anyway is no news.
            out.changes.retain(|c| c.item_id != own.id);
            out.changes
                .push(change(ChangeKind::Deleted, own, own.updated_at, 0));
        }
    }
    for other in &theirs.items {
        if incoming.remove(other.id.as_str()).is_none() {
            continue;
        }
        let mut item = other.clone();
        if survives(&mut item_graves, &other.id, &mut item.version) {
            out.changes
                .push(change(ChangeKind::Added, other, 0, other.updated_at));
            items.push(item);
        } else {
            zeroize_vault_item(&mut item);
        }
    }
    for mut copy in copies {
        let known = items.iter().any(|it| it.id == copy.id);
        if !known && survives(&mut item_graves, &copy.id, &mut copy.version) {
            items.push(copy);
        }
    }

    // A deleted vault stays while items that were not deleted with it still use it.
    let used: HashSet<String> = items.iter().map(|it| it.vault_id.clone()).collect();
    let mut kept: Vec<VaultProfile> = Vec::new();
    let mut deleted: Vec<VaultProfile> = Vec::new();
    for id in &order {
        let Some(mut vault) = vaults.remove(id) else {
            continue;
        };
        if survives(&mut vault_graves, id, &mut vault.version) {
            kept.push(vault);
        } else if used.contains(id) {
            if let Some(grave) = vault_graves.remove(id) {
                vault.version.join(&grave.version);
            }
            kept.push(vault);
        } else {
            deleted.push(vault);
        }
    }
    if kept.is_empty() {
        for vault in deleted {
            vault_graves.remove(&vault.id);
            kept.push(vault);
        }
    }
    let fallback = kept
        .iter()
        .find(|v| v.id == PERSONAL)
        .or_else(|| kept.iter().min_by(|a, b| a.id.cmp(&b.id)))
        .map(|v| v.id.clone())
        .unwrap_or_else(|| PERSONAL.to_string());
    if !kept.iter().any(|v| v.is_default) {
        kept.iter_mut()
            .for_each(|v| v.is_default = v.id == fallback);
    }
    for item in &mut items {
        if kept.iter().all(|v| v.id != item.vault_id) {
            item.vault_id = fallback.clone();
        }
    }

    let trashed_at = |id: &str| {
        let times = mine.trash.iter().chain(&theirs.trash);
        times
            .filter(|t| t.item_id == id && t.trashed_at > 0)
            .map(|t| t.trashed_at)
            .min()
    };
    let trash = items
        .iter()
        .filter(|it| it.trashed)
        .map(|it| TrashItem {
            item_id: it.id.clone(),
            trashed_at: trashed_at(&it.id).unwrap_or(now),
        })
        .collect();
    let tombstones: Vec<Tombstone> = vault_graves
        .into_values()
        .chain(item_graves.into_values())
        .collect();

    let theirs_by_id: HashMap<&str, &VaultItem> =
        theirs.items.iter().map(|it| (it.id.as_str(), it)).collect();
    out.outgoing = items
        .iter()
        .filter(|it| {
            theirs_by_id
                .get(it.id.as_str())
                .is_none_or(|other| other.version != it.version)
        })
        .count()
        + theirs_by_id
            .keys()
            .filter(|id| items.iter().all(|it| it.id != **id))
            .count();
    out.other_changes = !same_records(&mine, &kept, &tombstones, &items);
    out.records = VaultRecords {
        vaults: kept,
        items,
        trash,
        tombstones,
    };
    out
}

/// Whether the merge leaves the local vault as it was.
fn same_records(
    mine: &VaultRecords,
    vaults: &[VaultProfile],
    tombstones: &[Tombstone],
    items: &[VaultItem],
) -> bool {
    let by_id = |v: &[Tombstone]| -> BTreeMap<(RecordKind, String), Tombstone> {
        v.iter()
            .map(|t| ((t.kind, t.id.clone()), t.clone()))
            .collect()
    };
    let mut before = mine.vaults.clone();
    let mut after = vaults.to_vec();
    for vault in before.iter_mut().chain(&mut after) {
        vault.item_count = 0;
    }
    before == after && by_id(&mine.tombstones) == by_id(tombstones) && mine.items == items
}

/// Merges an item both sides have.
#[allow(clippy::too_many_arguments)]
fn merge_item(
    own: &VaultItem,
    other: &VaultItem,
    choices: &HashMap<String, Resolution>,
    device: &str,
    now: i64,
    copies: &mut Vec<VaultItem>,
    out: &mut Merged,
) -> VaultItem {
    let order = own.version.compare(&other.version);
    let (own_key, other_key) = (content_key(own), content_key(other));
    let rank = |item: &VaultItem, key: &str| (item.updated_at, key.to_string());
    let own_is_later = rank(own, &own_key) >= rank(other, &other_key);
    let mut change = Change {
        kind: ChangeKind::Updated,
        item_id: own.id.clone(),
        title: own.title.clone(),
        category: own.category,
        mine_at: own.updated_at,
        theirs_at: other.updated_at,
        fields: Vec::new(),
    };

    let mut chosen_here = false;
    let own_wins = match order {
        VersionOrder::Newer => true,
        VersionOrder::Older => false,
        _ if own_key == other_key => own_is_later,
        // Put in the trash on one side, edited on the other: the edit is worth more.
        _ if own.trashed != other.trashed => !own.trashed,
        _ if own.trashed => own_is_later,
        _ => {
            change.kind = ChangeKind::Conflict;
            match choices.get(&own.id).copied().unwrap_or_default() {
                Resolution::Both => {
                    let (winner, loser) = if own_is_later {
                        (own, other)
                    } else {
                        (other, own)
                    };
                    copies.push(conflict_copy(loser, winner));
                    own_is_later
                }
                choice => {
                    chosen_here = true;
                    choice == Resolution::Mine
                }
            }
        }
    };

    let (winner, loser) = if own_wins { (own, other) } else { (other, own) };
    let mut item = winner.clone();
    raise_counters(&mut item, loser);
    item.version.join(&loser.version);
    if own_key == other_key {
        item.created_at = own.created_at.min(other.created_at);
        if matches!(order, VersionOrder::Equal | VersionOrder::Diverged) {
            item.updated_at = own.updated_at.max(other.updated_at);
            item.favorite = own.favorite || other.favorite;
            item.archived = own.archived && other.archived;
            item.trashed = own.trashed && other.trashed;
        }
    }
    if chosen_here {
        item.version.bump(device, now);
        item.updated_at = now;
        out.replaced.push((own.id.clone(), loser.clone()));
    } else if !own_wins && own_key != other_key && change.kind != ChangeKind::Conflict {
        out.replaced.push((own.id.clone(), own.clone()));
    }

    let content_changed = !own_wins && own_key != other_key;
    if change.kind == ChangeKind::Conflict || content_changed || !same_flags(&item, own) {
        if own_key != other_key {
            change.fields = different_fields(own, other);
        }
        change.title = item.title.clone();
        out.changes.push(change);
    }
    item
}

/// What a finished merge did, for the message to the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MergeCounts {
    pub added: usize,
    pub updated: usize,
    pub deleted: usize,
    pub conflicts: usize,
    pub outgoing: usize,
}

impl VaultService {
    /// The records to give to another device.
    pub fn sync_records(&self) -> Result<VaultRecords, DomainError> {
        if !self.unlocked {
            return Err(DomainError::Locked);
        }
        Ok(VaultRecords {
            vaults: self.vaults.clone(),
            items: self.items.clone(),
            trash: self.trash.clone(),
            tombstones: self.tombstones.clone(),
        })
    }

    /// What merging `theirs` would do. Changes nothing.
    pub fn preview_merge(&self, theirs: VaultRecords) -> Result<Merged, DomainError> {
        let mine = self.sync_records()?;
        Ok(merge(mine, theirs, &HashMap::new(), &self.device_id()))
    }

    /// Merges `theirs` into the vault and saves it once. A copy of the vault file is kept
    /// first. When anything fails, nothing changes.
    pub fn merge_records(
        &mut self,
        theirs: VaultRecords,
        choices: &HashMap<String, Resolution>,
    ) -> Result<MergeCounts, DomainError> {
        self.ensure_writable()?;
        let mut merged = merge(self.sync_records()?, theirs, choices, &self.device_id());
        let counts = MergeCounts {
            added: merged.count(ChangeKind::Added),
            updated: merged.count(ChangeKind::Updated),
            deleted: merged.count(ChangeKind::Deleted),
            conflicts: merged.count(ChangeKind::Conflict),
            outgoing: merged.outgoing,
        };
        if !merged.changes_local() {
            return Ok(counts);
        }
        self.storage.backup_before_sync()?;
        let left: HashSet<String> = merged.records.items.iter().map(|i| i.id.clone()).collect();
        let files: Vec<String> = self
            .attachments
            .iter()
            .filter(|a| !left.contains(&a.item_id))
            .map(|a| a.id.clone())
            .collect();
        self.commit(|svc| {
            svc.vaults = std::mem::take(&mut merged.records.vaults);
            svc.items = std::mem::take(&mut merged.records.items);
            svc.trash = std::mem::take(&mut merged.records.trash);
            svc.tombstones = std::mem::take(&mut merged.records.tombstones);
            svc.attachments.retain(|a| left.contains(&a.item_id));
            svc.revisions.retain(|(id, _)| left.contains(id));
            for (id, snapshot) in std::mem::take(&mut merged.replaced) {
                if left.contains(&id) {
                    svc.record_revision(&id, snapshot);
                }
            }
            Ok(())
        })?;
        for file in &files {
            let _ = self.storage.delete_attachment_file(file);
        }
        Ok(counts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svm_domain::{CustomField, PasskeyCredential};

    /// A device that edits records the way [`VaultService`] does, without the encryption.
    #[derive(Clone)]
    struct Device {
        name: &'static str,
        records: VaultRecords,
    }

    fn vault(id: &str, name: &str) -> VaultProfile {
        VaultProfile {
            id: id.into(),
            name: name.into(),
            icon_name: "vault_personal".into(),
            description: String::new(),
            item_count: 0,
            is_default: id == PERSONAL,
            created_at: 1,
            version: EditVersion::default(),
        }
    }

    impl Device {
        fn new(name: &'static str) -> Self {
            let mut records = VaultRecords::default();
            records.vaults.push(vault(PERSONAL, "Personal"));
            records.prepare();
            Self { name, records }
        }

        fn put(&mut self, id: &str, password: &str, at: i64) {
            let item = VaultItem {
                id: id.into(),
                title: id.into(),
                password: password.into(),
                ..Default::default()
            };
            let known = self.records.items.iter().any(|it| it.id == id);
            if !known {
                self.records.items.push(item);
            }
            self.edit(id, at, |it| it.password = password.into());
        }

        fn edit(&mut self, id: &str, at: i64, change: impl FnOnce(&mut VaultItem)) {
            let name = self.name;
            if let Some(item) = self.records.items.iter_mut().find(|it| it.id == id) {
                change(item);
                item.updated_at = at;
                item.version.bump(name, at);
            }
        }

        fn delete(&mut self, id: &str, at: i64) {
            let Some(pos) = self.records.items.iter().position(|it| it.id == id) else {
                return;
            };
            let mut version = self.records.items.remove(pos).version.clone();
            version.bump(self.name, at);
            self.bury(RecordKind::Item, id, version);
        }

        fn bury(&mut self, kind: RecordKind, id: &str, version: EditVersion) {
            self.records.tombstones.push(Tombstone {
                kind,
                id: id.into(),
                version,
                deleted_at: 1,
                merged_into: String::new(),
            });
        }

        fn take(&mut self, other: &Device) -> Merged {
            self.take_with(other, &[])
        }

        fn take_with(&mut self, other: &Device, choices: &[(&str, Resolution)]) -> Merged {
            let choices = choices.iter().map(|(id, c)| (id.to_string(), *c)).collect();
            let merged = merge(
                self.records.clone(),
                other.records.clone(),
                &choices,
                self.name,
            );
            self.records = merged.records.clone();
            merged
        }

        fn password(&self, id: &str) -> Option<&str> {
            let item = self.records.items.iter().find(|it| it.id == id)?;
            Some(&item.password)
        }

        /// Everything that must be equal on devices that are in sync.
        fn state(&self) -> String {
            let records = &self.records;
            let mut lines: Vec<String> = records
                .items
                .iter()
                .map(|it| it.to_json().to_json_string())
                .collect();
            lines.extend(records.vaults.iter().map(|v| {
                let mut v = v.clone();
                v.is_default = false;
                v.to_json().to_json_string()
            }));
            lines.extend(records.tombstones.iter().map(|t| {
                let mut t = t.clone();
                t.deleted_at = 0;
                t.to_json().to_json_string()
            }));
            lines.sort();
            lines.join("\n")
        }
    }

    fn two_devices() -> (Device, Device) {
        let mut a = Device::new("A");
        a.put("bank", "one", 100);
        let mut b = Device::new("B");
        b.take(&a);
        assert_eq!(a.state(), b.state());
        (a, b)
    }

    #[test]
    fn one_sided_edits_win_whatever_the_clocks_say() {
        let (mut a, mut b) = two_devices();
        // The clock of B is far behind.
        b.put("bank", "two", 5);
        let merged = a.take(&b);
        assert_eq!(a.password("bank"), Some("two"));
        assert_eq!(merged.count(ChangeKind::Updated), 1);
        assert_eq!(merged.changes[0].fields, ["password"]);
        assert_eq!(merged.replaced[0].1.password, "one");
        // The older copy changes nothing, and is told to catch up.
        let mut old = two_devices().0;
        let merged = a.take(&old);
        assert!(!merged.changes_local());
        assert_eq!((merged.outgoing, a.password("bank")), (1, Some("two")));
        old.take(&a);
        assert_eq!(old.password("bank"), Some("two"));
    }

    #[test]
    fn edits_on_both_sides_keep_both_or_follow_the_choice() {
        let (mut a, mut b) = two_devices();
        a.put("bank", "from A", 200);
        b.put("bank", "from B", 300);
        let base = (a.clone(), b.clone());

        // Each device merges on its own and gets the same result.
        let merged = a.take(&base.1);
        assert_eq!(merged.count(ChangeKind::Conflict), 1);
        b.take(&base.0);
        assert_eq!(a.state(), b.state());
        assert_eq!(a.password("bank"), Some("from B"));
        let copy = a.records.items.iter().find(|it| it.id != "bank").unwrap();
        assert_eq!(copy.password, "from A");
        assert_eq!(copy.title, "bank (conflict copy)");
        assert!(!a.take(&b).changes_local());

        for (choice, expected, other) in [
            (Resolution::Mine, "from A", "from B"),
            (Resolution::Theirs, "from B", "from A"),
        ] {
            let (mut a, mut b) = base.clone();
            let merged = a.take_with(&b, &[("bank", choice)]);
            assert_eq!(a.password("bank"), Some(expected));
            assert_eq!(a.records.items.len(), 1);
            assert_eq!(merged.replaced[0].1.password, other);
            // The other device follows without asking again.
            assert_eq!(b.take(&a).count(ChangeKind::Conflict), 0);
            assert_eq!(a.state(), b.state());
        }
    }

    #[test]
    fn deletions_travel_but_never_take_newer_edits() {
        let (mut a, mut b) = two_devices();
        let old = b.clone();
        a.delete("bank", 200);
        let merged = b.take(&a);
        assert_eq!(merged.count(ChangeKind::Deleted), 1);
        assert_eq!(b.password("bank"), None);
        // A third, older copy does not bring it back.
        assert!(!b.take(&old).changes_local());
        assert_eq!(b.password("bank"), None);

        let (mut a, mut b) = two_devices();
        a.delete("bank", 200);
        b.put("bank", "still used", 150);
        let before = (a.clone(), b.clone());
        a.take(&before.1);
        b.take(&before.0);
        assert_eq!(a.password("bank"), Some("still used"));
        assert_eq!(a.state(), b.state());
        assert!(a.records.tombstones.is_empty());
    }

    #[test]
    fn the_trash_loses_to_an_edit_and_flags_merge_without_a_conflict() {
        let (mut a, mut b) = two_devices();
        a.edit("bank", 300, |it| it.trashed = true);
        b.put("bank", "edited", 200);
        let before = (a.clone(), b.clone());
        assert_eq!(a.take(&before.1).count(ChangeKind::Conflict), 0);
        b.take(&before.0);
        assert_eq!(a.password("bank"), Some("edited"));
        assert!(!a.records.items[0].trashed);
        assert_eq!(a.state(), b.state());

        let (mut a, mut b) = two_devices();
        a.edit("bank", 300, |it| it.favorite = true);
        b.edit("bank", 200, |it| it.archived = true);
        let before = (a.clone(), b.clone());
        assert_eq!(a.take(&before.1).count(ChangeKind::Conflict), 0);
        b.take(&before.0);
        assert!(a.records.items[0].favorite && !a.records.items[0].archived);
        assert_eq!(a.state(), b.state());
    }

    #[test]
    fn records_without_versions_compare_by_content() {
        let bare = |password: &str| {
            let mut device = Device::new("A");
            device.records.items.push(VaultItem {
                id: "x".into(),
                password: password.into(),
                updated_at: password.len() as i64,
                ..Default::default()
            });
            device
        };
        let mut a = bare("same");
        a.records.items[0].updated_at = 99;
        assert_eq!(a.take(&bare("same")).changes, []);
        // What was edited since the versions exist wins over the copy it came from.
        let mut b = bare("same");
        b.records.prepare();
        b.put("x", "new", 5);
        a.take(&b);
        assert_eq!(a.password("x"), Some("new"));
        assert_eq!(a.records.items.len(), 1);
        // Different contents of unknown order are both kept.
        let mut a = bare("one");
        assert_eq!(a.take(&bare("other")).count(ChangeKind::Conflict), 1);
        assert_eq!(a.records.items.len(), 2);
    }

    #[test]
    fn passkeys_keep_the_highest_counter_and_are_not_doubled() {
        let (mut a, mut b) = two_devices();
        let passkey = PasskeyCredential {
            credential_id: "cred".into(),
            private_key: "key".into(),
            sign_count: 3,
            ..Default::default()
        };
        a.edit("bank", 200, |it| it.passkeys.push(passkey));
        b.take(&a);
        a.records.items[0].passkeys[0].sign_count = 9;
        let merged = b.take(&a);
        assert!(merged.changes.is_empty() && merged.changes_local());
        assert_eq!(b.records.items[0].passkeys[0].sign_count, 9);

        a.put("bank", "from A", 300);
        b.put("bank", "from B", 400);
        a.take(&b);
        let holders = a.records.items.iter().filter(|it| it.has_passkey());
        assert_eq!((holders.count(), a.records.items.len()), (1, 2));
    }

    #[test]
    fn vaults_of_one_name_unite_and_deleted_ones_stay_while_used() {
        let with_vault = |name: &'static str, id: &str, at: i64| {
            let mut device = Device::new(name);
            let mut work = vault(id, "Work");
            work.version.bump(name, at);
            device.records.vaults.push(work);
            device.put(id, "pw", at);
            device.edit(id, at, |it| it.vault_id = id.into());
            device
        };
        let mut a = with_vault("A", "vault_2", 10);
        let mut b = with_vault("B", "vault_1", 20);
        let before = (a.clone(), b.clone());
        a.take(&before.1);
        b.take(&before.0);
        assert_eq!(a.state(), b.state());
        assert_eq!(a.records.vaults.len(), 2);
        assert!(a.records.items.iter().all(|it| it.vault_id == "vault_1"));
        // An item added to the vault that is gone follows it.
        let mut late = before.0.clone();
        late.put("late", "pw", 30);
        late.edit("late", 30, |it| it.vault_id = "vault_2".into());
        b.take(&late);
        assert_eq!(b.records.vaults.len(), 2);
        assert!(b.records.items.iter().all(|it| it.vault_id == "vault_1"));

        // A deletes the vault with its items while B adds one.
        let (mut a, mut b) = (b.clone(), {
            let mut other = Device::new("C");
            other.take(&b);
            other
        });
        let ids: Vec<String> = a.records.items.iter().map(|it| it.id.clone()).collect();
        for id in &ids {
            a.delete(id, 50);
        }
        let pos = a.records.vaults.iter().position(|v| v.id == "vault_1");
        let mut version = a.records.vaults.remove(pos.unwrap()).version;
        version.bump("B", 50);
        a.bury(RecordKind::Vault, "vault_1", version);
        let mut unused = b.clone();
        unused.take(&a);
        assert_eq!(unused.records.vaults.len(), 1);
        b.put("fresh", "pw", 40);
        b.edit("fresh", 40, |it| it.vault_id = "vault_1".into());
        let before = (a.clone(), b.clone());
        a.take(&before.1);
        b.take(&before.0);
        assert_eq!(a.state(), b.state());
        assert_eq!((a.records.items.len(), a.records.vaults.len()), (1, 2));
        assert!(a.records.vaults.iter().filter(|v| v.is_default).count() == 1);
    }

    /// Random edits on three devices that exchange copies in random order: they always
    /// end up equal, and no edit is lost that nobody replaced or deleted.
    #[test]
    fn devices_always_converge() {
        for seed in 1..=400u64 {
            let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut random = |n: u64| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state % n
            };
            let mut devices = [Device::new("A"), Device::new("B"), Device::new("C")];
            for step in 0..30u64 {
                let at = (random(50) + 1) as i64;
                let id = format!("item-{}", random(4));
                let who = random(3) as usize;
                match random(8) {
                    0..=2 => devices[who].put(&id, &format!("pw-{step}"), at),
                    3 => devices[who].delete(&id, at),
                    4 => devices[who].edit(&id, at, |it| it.trashed = !it.trashed),
                    5 => devices[who].edit(&id, at, |it| it.favorite = !it.favorite),
                    _ => {
                        let from = devices[random(3) as usize].clone();
                        let live = |d: &Device| -> Vec<VaultItem> {
                            let items = d.records.items.iter();
                            items.filter(|it| !it.trashed).cloned().collect()
                        };
                        let (own, other) = (live(&devices[who]), live(&from));
                        let gone = [
                            devices[who].records.tombstones.clone(),
                            from.records.tombstones.clone(),
                        ]
                        .concat();
                        let before = devices[who].records.items.clone();
                        devices[who].take(&from);
                        let result = &devices[who].records.items;
                        for (item, others) in own
                            .iter()
                            .map(|it| (it, &from.records.items))
                            .chain(other.iter().map(|it| (it, &before)))
                        {
                            let replaced = others
                                .iter()
                                .any(|o| o.id == item.id && o.version.contains(&item.version));
                            let deleted = gone
                                .iter()
                                .any(|t| t.id == item.id && t.version.contains(&item.version));
                            let kept = result.iter().any(|it| it.password == item.password);
                            assert!(
                                kept || replaced || deleted,
                                "seed {seed}: {} {:?}",
                                item.password,
                                item.version
                            );
                        }
                    }
                }
            }
            // Two rounds through every device are enough for everyone to have everything.
            for _ in 0..3 {
                for i in 0..3 {
                    let from = devices[i].clone();
                    devices[(i + 1) % 3].take(&from);
                }
            }
            assert_eq!(devices[0].state(), devices[1].state(), "seed {seed}");
            assert_eq!(devices[1].state(), devices[2].state(), "seed {seed}");
            let again = devices[1].clone();
            assert!(!devices[0].take(&again).changes_local(), "seed {seed}");
        }
    }

    #[test]
    fn differences_name_fields_not_values() {
        let mut a = VaultItem {
            password: "secret-a".into(),
            ..Default::default()
        };
        let b = VaultItem {
            password: "secret-b".into(),
            ..Default::default()
        };
        a.custom_fields.push(
            CustomField::from_json(
                &JsonValue::parse(r#"{"id":"1","label":"PIN","value":"0000"}"#).unwrap(),
            )
            .unwrap(),
        );
        assert_eq!(different_fields(&a, &b), ["customFields", "password"]);
        assert!(different_fields(&a, &a.clone()).is_empty());
    }
}
