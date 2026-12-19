//! Chuyển các mục loại `passkey` cũ (trước định dạng kho v4) thành tài khoản `Login`.
//!
//! Passkey là một phương thức đăng nhập của tài khoản, ngang hàng với mật khẩu, nên
//! nằm trong mục `Login`. Một passkey cũ được **gộp** vào tài khoản có sẵn chỉ khi chắc
//! chắn là cùng tài khoản; còn lại nó được **chuyển nguyên chỗ** thành một Login riêng
//! chỉ có passkey. Xem `docs/13. Passkey in Login - Implementation Plan.md`, mục D5.

use svm_domain::{generated_passkey_note, Category, JsonValue, VaultItem};

/// Kết quả chuyển đổi, để báo cho người dùng một lần.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MigrationReport {
    /// Passkey đã gộp vào một tài khoản có sẵn.
    pub merged: usize,
    /// Mục passkey đã thành một tài khoản riêng.
    pub converted: usize,
}

impl MigrationReport {
    /// Có mục nào được chuyển đổi không.
    pub fn is_empty(&self) -> bool {
        self.merged == 0 && self.converted == 0
    }

    /// JSON `{"merged":n,"converted":m}`.
    pub fn to_json(&self) -> JsonValue {
        let mut obj = JsonValue::new_object();
        obj.insert("merged", JsonValue::Number(self.merged as f64));
        obj.insert("converted", JsonValue::Number(self.converted as f64));
        obj
    }
}

/// Chuyển một mục passkey cũ thành `Login` tại chỗ: giữ `id` và mọi dữ liệu của
/// người dùng. Tiêu đề tự sinh `"<x> Passkey"` thành `"<x>"`; ghi chú tự sinh bị bỏ
/// (tên hiển thị trong đó chuyển vào passkey). Không làm gì với mục khác.
pub fn convert_legacy_passkey_item(item: &mut VaultItem) -> bool {
    if item.category != Category::Passkey {
        return false;
    }
    item.category = Category::Login;
    if let Some(name) = generated_passkey_note(&item.notes) {
        if let Some(passkey) = item.passkeys.first_mut() {
            if passkey.user_display_name.is_empty() && name != passkey.user_name {
                passkey.user_display_name = name;
            }
        }
        item.notes.clear();
    }
    if let Some(stripped) = item.title.strip_suffix(" Passkey") {
        if !stripped.trim().is_empty() {
            item.title = stripped.trim().to_string();
        }
    }
    if item.website_url.trim().is_empty() {
        if let Some(rp_id) = item.passkeys.first().map(|p| p.rp_id.trim()) {
            if !rp_id.is_empty() {
                item.website_url = format!("https://{rp_id}");
            }
        }
    }
    true
}

/// Mục passkey cũ không mang dữ liệu nào của người dùng ngoài chính passkey,
/// nên gộp đi thì không mất gì.
fn holds_only_the_passkey(item: &VaultItem, has_attachments: bool) -> bool {
    let notes = item.notes.trim();
    (notes.is_empty() || generated_passkey_note(notes).is_some())
        && item.custom_fields.is_empty()
        && item.totp_secret.trim().is_empty()
        && !has_attachments
        && item.passkeys.len() == 1
}

/// Chuyển mọi mục passkey cũ trong `items`. Trả về báo cáo cùng `id` các mục đã gộp
/// vào tài khoản khác (đã bị bỏ khỏi `items`; người gọi dọn lịch sử của chúng).
/// `has_attachments(id)` cho biết mục có tệp đính kèm không. Chạy lại không đổi gì.
pub fn migrate_legacy_passkeys(
    items: &mut Vec<VaultItem>,
    has_attachments: impl Fn(&str) -> bool,
) -> (MigrationReport, Vec<String>) {
    let mut report = MigrationReport::default();
    let mut removed = Vec::new();
    let legacy: Vec<usize> = (0..items.len())
        .filter(|&i| items[i].category == Category::Passkey)
        .collect();
    for i in legacy {
        let item = &items[i];
        let target = if !item.trashed && holds_only_the_passkey(item, has_attachments(&item.id)) {
            merge_target(items, i)
        } else {
            None
        };
        match target {
            Some(t) => {
                let passkey = items[i].passkeys[0].clone();
                svm_webauthn::attach_passkey(&mut items[t], passkey);
                removed.push(items[i].id.clone());
                report.merged += 1;
            }
            None => {
                convert_legacy_passkey_item(&mut items[i]);
                report.converted += 1;
            }
        }
    }
    items.retain(|it| !removed.contains(&it.id));
    (report, removed)
}

/// Tài khoản duy nhất chắc chắn là của passkey cũ `items[i]`: `Login` chưa xóa, cùng
/// kho, cùng tên người dùng, trang web cùng tên miền đăng ký với RP ID.
fn merge_target(items: &[VaultItem], i: usize) -> Option<usize> {
    let legacy = &items[i];
    let user = legacy.username.trim();
    let rp_id = legacy.passkeys.first()?.rp_id.trim();
    if user.is_empty() || rp_id.is_empty() {
        return None;
    }
    let mut found = items.iter().enumerate().filter(|(j, it)| {
        *j != i
            && it.category == Category::Login
            && !it.trashed
            && it.vault_id == legacy.vault_id
            && it.username.trim().eq_ignore_ascii_case(user)
            && svm_webauthn::same_site(it, rp_id)
    });
    match (found.next(), found.next()) {
        (Some((j, _)), None) => Some(j),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use svm_domain::{CustomField, PasskeyCredential};

    use super::*;

    fn legacy(id: &str, user: &str, rp_id: &str) -> VaultItem {
        VaultItem {
            id: id.into(),
            title: format!("{rp_id} Passkey"),
            category: Category::Passkey,
            username: user.into(),
            website_url: format!("https://{rp_id}"),
            notes: format!("Passkey for {user} Display on https://{rp_id}"),
            passkeys: vec![PasskeyCredential {
                credential_id: format!("cred-{id}"),
                rp_id: rp_id.into(),
                user_name: user.into(),
                private_key: format!("key-{id}"),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn login(id: &str, user: &str, url: &str) -> VaultItem {
        VaultItem {
            id: id.into(),
            title: "GitHub".into(),
            username: user.into(),
            password: "hunter2".into(),
            website_url: url.into(),
            ..Default::default()
        }
    }

    #[test]
    fn merges_only_when_it_is_surely_the_same_account() {
        let mut items = vec![
            login("gh", "OctoCat", "https://github.com/login"),
            legacy("pk", "octocat", "github.com"),
        ];
        let (report, removed) = migrate_legacy_passkeys(&mut items, |_| false);
        assert_eq!(
            report,
            MigrationReport {
                merged: 1,
                converted: 0
            }
        );
        assert_eq!(removed, ["pk"]);
        assert_eq!(items.len(), 1);
        let gh = &items[0];
        assert_eq!(gh.password, "hunter2");
        assert_eq!(gh.username, "OctoCat");
        assert_eq!(gh.passkeys[0].private_key, "key-pk");

        // Running again changes nothing.
        let before = items.clone();
        let (again, _) = migrate_legacy_passkeys(&mut items, |_| false);
        assert!(again.is_empty());
        assert_eq!(items, before);
    }

    #[test]
    fn converts_in_place_when_unsure_or_when_the_item_holds_more() {
        let cases: Vec<(&str, Vec<VaultItem>)> = vec![
            ("no login", vec![]),
            (
                "other user",
                vec![login("gh", "hubot", "https://github.com")],
            ),
            (
                "other site",
                vec![login("gl", "octocat", "https://gitlab.com")],
            ),
            (
                "two logins",
                vec![
                    login("a", "octocat", "https://github.com"),
                    login("b", "octocat", "https://gist.github.com"),
                ],
            ),
        ];
        for (name, mut items) in cases {
            items.push(legacy("pk", "octocat", "github.com"));
            let count = items.len();
            let (report, removed) = migrate_legacy_passkeys(&mut items, |_| false);
            assert_eq!(report.converted, 1, "{name}");
            assert!(removed.is_empty(), "{name}");
            assert_eq!(items.len(), count, "{name}");
            let pk = items.iter().find(|it| it.id == "pk").unwrap();
            assert_eq!(pk.category, Category::Login, "{name}");
            assert_eq!(pk.title, "github.com", "{name}");
            assert!(pk.notes.is_empty(), "{name}");
            assert!(pk.password.is_empty(), "{name}");
            assert_eq!(
                pk.passkeys[0].user_display_name, "octocat Display",
                "{name}"
            );
        }

        // User data on the passkey item keeps it apart.
        let with_note = VaultItem {
            notes: "Work account".into(),
            ..legacy("n", "octocat", "github.com")
        };
        let with_field = VaultItem {
            custom_fields: vec![CustomField {
                id: "f1".into(),
                label: "PIN".into(),
                value: "1234".into(),
                kind: svm_domain::FieldKind::Concealed,
                is_list: false,
                group: String::new(),
            }],
            ..legacy("f", "octocat", "github.com")
        };
        let trashed = VaultItem {
            trashed: true,
            ..legacy("t", "octocat", "github.com")
        };
        for (pk, attachments) in [
            (with_note, false),
            (with_field, false),
            (trashed, false),
            (legacy("a", "octocat", "github.com"), true),
        ] {
            let id = pk.id.clone();
            let mut items = vec![login("gh", "octocat", "https://github.com"), pk];
            let (report, _) = migrate_legacy_passkeys(&mut items, |_| attachments);
            assert_eq!(report.converted, 1, "{id}");
            assert!(items[0].passkeys.is_empty(), "{id}");
            assert_eq!(items[1].category, Category::Login, "{id}");
        }
    }

    #[test]
    fn keeps_a_user_title_and_fills_a_missing_website() {
        let mut item = VaultItem {
            title: "Work SSO".into(),
            website_url: String::new(),
            ..legacy("x", "ada", "sso.example.com")
        };
        assert!(convert_legacy_passkey_item(&mut item));
        assert_eq!(item.title, "Work SSO");
        assert_eq!(item.website_url, "https://sso.example.com");
        assert!(!convert_legacy_passkey_item(&mut item));
    }
}
