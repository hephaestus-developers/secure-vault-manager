//! # sync
//!
//! What a record needs so that copies of a vault on several devices can be merged:
//! which edits it contains ([`EditVersion`]) and which records are gone ([`Tombstone`]).

use std::collections::BTreeMap;

use crate::json::JsonValue;

/// How two versions of one record relate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionOrder {
    Equal,
    /// The first contains every edit of the second, and more.
    Newer,
    /// The second contains every edit of the first, and more.
    Older,
    /// Each has edits the other lacks.
    Diverged,
}

/// A version vector: for each device, its last edit contained in the record.
///
/// Clocks of devices disagree, so times alone cannot tell "edited after" from "edited
/// apart". Counters only grow, and follow the clock so that a vault restored from an old
/// copy does not repeat a counter it already gave to another edit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EditVersion(BTreeMap<String, u64>);

impl EditVersion {
    /// The version of a record from before versions existed. `content` identifies what it
    /// holds, so equal copies on two devices start out equal and different ones diverged.
    pub fn base(content: &str) -> Self {
        Self(BTreeMap::from([(format!("h:{content}"), 1)]))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Records an edit made on `device`.
    pub fn bump(&mut self, device: &str, now_ms: i64) {
        let next = (self.latest() + 1).max(now_ms.max(0) as u64);
        self.0.insert(device.to_string(), next);
    }

    /// The highest counter: roughly the time of the last edit.
    pub fn latest(&self) -> u64 {
        self.0.values().copied().max().unwrap_or(0)
    }

    /// Adds the edits of `other`.
    pub fn join(&mut self, other: &Self) {
        for (device, count) in &other.0 {
            let own = self.0.entry(device.clone()).or_default();
            *own = (*own).max(*count);
        }
    }

    /// Whether every edit of `other` is in `self`.
    pub fn contains(&self, other: &Self) -> bool {
        other
            .0
            .iter()
            .all(|(device, count)| self.0.get(device).is_some_and(|own| own >= count))
    }

    pub fn compare(&self, other: &Self) -> VersionOrder {
        match (self.contains(other), other.contains(self)) {
            (true, true) => VersionOrder::Equal,
            (true, false) => VersionOrder::Newer,
            (false, true) => VersionOrder::Older,
            (false, false) => VersionOrder::Diverged,
        }
    }

    pub fn to_json(&self) -> JsonValue {
        let mut obj = JsonValue::new_object();
        for (device, count) in &self.0 {
            obj.insert(device.clone(), JsonValue::Number(*count as f64));
        }
        obj
    }

    pub fn from_json(val: Option<&JsonValue>) -> Self {
        let entries = val.and_then(|v| v.as_object()).unwrap_or_default();
        Self(
            entries
                .iter()
                .filter_map(|(device, count)| {
                    let count = count.as_i64().filter(|c| *c > 0)?;
                    Some((device.clone(), count as u64))
                })
                .collect(),
        )
    }
}

/// What a [`Tombstone`] stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecordKind {
    Item,
    Vault,
}

/// A record deleted for good. Without it, merging an older copy would bring it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tombstone {
    pub kind: RecordKind,
    pub id: String,
    /// The edits the record had, plus the deletion.
    pub version: EditVersion,
    pub deleted_at: i64,
    /// For a vault that became part of another one: the id of that vault.
    pub merged_into: String,
}

impl Tombstone {
    pub fn to_json(&self) -> JsonValue {
        let mut obj = JsonValue::new_object();
        let kind = match self.kind {
            RecordKind::Item => "item",
            RecordKind::Vault => "vault",
        };
        obj.insert("kind", JsonValue::String(kind.to_string()));
        obj.insert("id", JsonValue::String(self.id.clone()));
        obj.insert("version", self.version.to_json());
        obj.insert("deletedAt", JsonValue::Number(self.deleted_at as f64));
        if !self.merged_into.is_empty() {
            obj.insert("mergedInto", JsonValue::String(self.merged_into.clone()));
        }
        obj
    }

    pub fn from_json(val: &JsonValue) -> Option<Self> {
        Some(Self {
            kind: match val.get_str_or("kind", "") {
                "item" => RecordKind::Item,
                "vault" => RecordKind::Vault,
                _ => return None,
            },
            id: val.get_string("id").filter(|id| !id.is_empty())?,
            version: EditVersion::from_json(val.get("version")),
            deleted_at: val.get_i64_or("deletedAt", 0),
            merged_into: val.get_string("mergedInto").unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_tell_later_edits_from_separate_ones() {
        let mut a = EditVersion::base("x");
        let mut b = a.clone();
        assert_eq!(a.compare(&b), VersionOrder::Equal);
        a.bump("A", 100);
        assert_eq!(a.compare(&b), VersionOrder::Newer);
        assert_eq!(b.compare(&a), VersionOrder::Older);
        b.bump("B", 50);
        assert_eq!(a.compare(&b), VersionOrder::Diverged);
        b.join(&a);
        assert_eq!(b.compare(&a), VersionOrder::Newer);
        // A clock that went back does not make an edit look older.
        let before = b.clone();
        b.bump("B", 1);
        assert_eq!(b.compare(&before), VersionOrder::Newer);
        assert!(b.latest() > 100);
        assert_eq!(EditVersion::from_json(Some(&b.to_json())), b);
    }

    #[test]
    fn tombstones_round_trip() {
        let mut version = EditVersion::base("x");
        version.bump("A", 1_800_000_000_000);
        let tombstone = Tombstone {
            kind: RecordKind::Vault,
            id: "v".into(),
            version,
            deleted_at: 5,
            merged_into: "personal".into(),
        };
        assert_eq!(Tombstone::from_json(&tombstone.to_json()), Some(tombstone));
    }
}
