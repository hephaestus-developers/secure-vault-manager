//! Bộ hỗ trợ xác thực WebAuthn / FIDO2 cho Passkey.

use svm_domain::{Category, JsonValue, PasskeyCredential, VaultItem};

use crate::fido2::{authenticate_passkey_assertion, PasskeyAssertion, PasskeyRegistration};

/// Mã hóa lát cắt byte sang chuỗi Base64URL không padding (`-`, `_`).
pub fn encode_base64url(bytes: &[u8]) -> String {
    svm_crypto::base64_encode(bytes)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_string()
}

/// Giải mã chuỗi Base64URL (có hoặc không có padding) sang `Vec<u8>`.
pub fn decode_base64url(input: &str) -> Vec<u8> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut standard = trimmed.replace('-', "+").replace('_', "/");
    while !standard.len().is_multiple_of(4) {
        standard.push('=');
    }
    svm_crypto::base64_decode(&standard).unwrap_or_default()
}

/// Thông tin trang gửi khi tạo passkey (`navigator.credentials.create`).
pub struct PasskeyItemParams<'a> {
    pub vault_id: &'a str,
    pub rp_id: &'a str,
    pub rp_name: &'a str,
    pub user_name: &'a str,
    pub user_display: &'a str,
    pub origin: &'a str,
    pub user_handle_b64: &'a str,
}

/// Credential mới từ kết quả đăng ký `reg`, tạo lúc `now` (Unix ms).
pub fn new_passkey_credential(
    params: &PasskeyItemParams<'_>,
    reg: &PasskeyRegistration,
    now: i64,
) -> PasskeyCredential {
    PasskeyCredential {
        credential_id: encode_base64url(&reg.credential_id),
        rp_id: params.rp_id.trim().to_ascii_lowercase(),
        user_handle: params.user_handle_b64.trim().to_string(),
        user_name: params.user_name.trim().to_string(),
        user_display_name: display_name(params),
        algorithm: reg.algorithm,
        private_key: svm_crypto::base64_encode(&reg.private_key_pkcs8),
        sign_count: 0,
        backup_eligible: reg.backup_eligible,
        created_at: now,
        last_used_at: 0,
    }
}

/// Mục `Login` mới chỉ có passkey `passkey`, cho trang chưa có tài khoản nào trong kho.
pub fn new_login_for_passkey(
    params: &PasskeyItemParams<'_>,
    passkey: PasskeyCredential,
) -> VaultItem {
    let title = match params.rp_name.trim() {
        "" => params.rp_id.trim(),
        name => name,
    };
    VaultItem {
        vault_id: params.vault_id.to_string(),
        title: title.to_string(),
        category: Category::Login,
        username: passkey.user_name.clone(),
        website_url: format!("https://{}", passkey.rp_id),
        passkeys: vec![passkey],
        ..Default::default()
    }
}

/// Gắn `passkey` vào tài khoản `item` có sẵn. Tài khoản chưa có tên người dùng thì
/// lấy tên trang đã đăng ký.
pub fn attach_passkey(item: &mut VaultItem, passkey: PasskeyCredential) {
    if item.username.trim().is_empty() {
        item.username = passkey.user_name.clone();
    }
    item.passkeys
        .retain(|p| p.credential_id != passkey.credential_id);
    item.passkeys.push(passkey);
}

/// `user.displayName`, unless the page only repeated `user.name` in it.
fn display_name(params: &PasskeyItemParams<'_>) -> String {
    let display = params.user_display.trim();
    if display == params.user_name.trim() {
        String::new()
    } else {
        display.to_string()
    }
}

/// Ký xác thực WebAuthn bằng `passkey`, cập nhật bộ đếm của nó (xem
/// [`bump_passkey_sign_count`]). Lưu lại bằng `VaultService::record_passkey_use`,
/// không phải `upsert_item`: một lần đăng nhập không phải là một lần sửa mục.
pub fn execute_passkey_assertion(
    passkey: &mut PasskeyCredential,
    rp_id: &str,
    challenge: &str,
    origin: &str,
    user_verified: bool,
) -> Result<PasskeyAssertion, String> {
    let priv_bytes = svm_crypto::base64_decode(&passkey.private_key).unwrap_or_default();
    if priv_bytes.is_empty() {
        return Err("Khóa riêng tư của Passkey không hợp lệ".to_string());
    }
    let cred_id_bytes = decode_base64url(&passkey.credential_id);
    let user_handle_bytes = if passkey.user_handle.trim().is_empty() {
        None
    } else {
        Some(decode_base64url(&passkey.user_handle))
    };
    let next_sign_count = bump_passkey_sign_count(passkey);

    authenticate_passkey_assertion(
        rp_id,
        challenge,
        origin,
        &cred_id_bytes,
        &priv_bytes,
        next_sign_count,
        user_handle_bytes,
        user_verified,
        passkey.backup_eligible,
    )
}

/// Trích xuất hostname từ URL và chuẩn hóa chữ thường. Địa chỉ IPv6 trả về dạng rút gọn
/// trong ngoặc vuông (`[::1]`), như trình duyệt; địa chỉ IPv6 sai cú pháp trả về `None`.
pub fn extract_normalized_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    let after_scheme = trimmed.split("://").nth(1).unwrap_or(&trimmed);
    let host_port = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('.');
    // Địa chỉ IPv6 tự chứa dấu hai chấm, nên không cắt cổng như host thường được.
    let ipv6 = match host_port.strip_prefix('[') {
        Some(rest) => {
            let (address, port) = rest.split_once(']')?;
            if !port.is_empty() && !port.starts_with(':') {
                return None;
            }
            Some(address.parse::<std::net::Ipv6Addr>().ok()?)
        }
        None => host_port.parse().ok(),
    };
    if let Some(address) = ipv6 {
        return Some(format!("[{address}]"));
    }
    let host = host_port.split(':').next().unwrap_or("");
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// `passkey` có dùng được cho Relying Party `rp_id` hay không. Chỉ so với RP ID của
/// chính passkey, không bao giờ với trang web của mục: một tài khoản có trang web
/// trùng nhưng không có passkey thì không "khớp". Từ chối `rp_id` rỗng, TLD đơn lẻ,
/// và chỉ khớp theo ranh giới tên miền đầy đủ.
pub fn matches_passkey_rp_id(passkey: &PasskeyCredential, rp_id: &str) -> bool {
    let valid = |host: &str| -> bool {
        !host.is_empty() && (host == "localhost" || host.contains('.')) && !host.starts_with('.')
    };
    let rp = rp_id.trim().to_ascii_lowercase();
    let rp = rp.trim_end_matches('.');
    let own = passkey.rp_id.trim().to_ascii_lowercase();
    let own = own.trim_end_matches('.');
    if !valid(rp) || !valid(own) {
        return false;
    }
    if rp == "localhost" || own == "localhost" {
        return own == rp;
    }
    own == rp
        || rp.ends_with(&format!(".{own}"))
        || own.ends_with(&format!(".{rp}"))
        || own.trim_start_matches("www.") == rp.trim_start_matches("www.")
}

/// Kiểm tra xem một URL hoặc Host đã lưu có khớp an toàn với tên miền yêu cầu của trang web hay không.
/// Chống tấn công giả mạo tên miền (ví dụ: `evil-google.com` chứa `google.com` hoặc `com`).
pub fn is_matching_login_domain(saved_url_or_host: &str, target_domain: &str) -> bool {
    let target = target_domain.trim();
    let saved = saved_url_or_host.trim();
    if target.is_empty() || saved.is_empty() {
        return false;
    }

    let target_host =
        extract_normalized_host(target).unwrap_or_else(|| target.to_ascii_lowercase());
    let saved_host = extract_normalized_host(saved).unwrap_or_else(|| saved.to_ascii_lowercase());

    let target_host = target_host.trim_end_matches('.');
    let saved_host = saved_host.trim_end_matches('.');

    if target_host.is_empty() || saved_host.is_empty() {
        return false;
    }

    let th = target_host.strip_prefix("www.").unwrap_or(target_host);
    let sh = saved_host.strip_prefix("www.").unwrap_or(saved_host);

    if th == sh {
        return true;
    }

    // Kiểm tra subdomain hợp lệ: ví dụ accounts.google.com khớp với google.com
    // Yêu cầu: host làm gốc (base) phải có ít nhất 1 dấu chấm (không được là TLD đơn lẻ như "com" hay "local")
    if sh.contains('.') && !sh.starts_with('.') && th.ends_with(&format!(".{sh}")) {
        return true;
    }

    if th.contains('.') && !th.starts_with('.') && sh.ends_with(&format!(".{th}")) {
        return true;
    }

    false
}

fn is_ip_or_localhost(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<std::net::Ipv4Addr>().is_ok()
        || host.starts_with('[')
}

/// Điền mục này vào trang `page_origin` có làm lộ mật khẩu HTTPS qua kết nối HTTP hay không.
///
/// Chỉ cho phép điền vào trang HTTP khi người dùng đã lưu rõ `http://`, hoặc lưu không kèm
/// scheme cho địa chỉ IP / localhost (thiết bị nội bộ). `page_origin` rỗng nghĩa là không có
/// trang đích (ví dụ chỉ sao chép từ popup).
pub fn is_insecure_fill(saved_url: &str, page_origin: &str) -> bool {
    let page = page_origin.trim().to_ascii_lowercase();
    if !page.starts_with("http://") {
        return false;
    }
    // Trên chính máy này lưu lượng không đi qua mạng.
    let page_host = extract_normalized_host(&page).unwrap_or_default();
    if page_host == "localhost"
        || page_host.ends_with(".localhost")
        || page_host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback())
        || page_host == "[::1]"
    {
        return false;
    }
    let saved = saved_url.trim().to_ascii_lowercase();
    if saved.starts_with("http://") {
        return false;
    }
    if saved.contains("://") {
        return true;
    }
    !extract_normalized_host(&saved).is_some_and(|h| is_ip_or_localhost(&h))
}

/// `passkey` có Credential ID nằm trong danh sách `allowCredentials` /
/// `excludeCredentials` (chuỗi hoặc `{ "id": … }`) hay không.
pub fn passkey_matches_credential_list(passkey: &PasskeyCredential, creds: &[JsonValue]) -> bool {
    let cid = passkey.credential_id.as_str();
    !cid.is_empty()
        && creds.iter().any(|entry| {
            entry
                .as_str()
                .map(str::to_string)
                .or_else(|| entry.get_string("id"))
                .is_some_and(|s| s == cid)
        })
}

/// Bộ đếm cho lần ký tiếp theo của `passkey`.
///
/// Passkey nằm trong kho được đồng bộ và sao lưu, nên bộ đếm có thể lùi khi khôi
/// phục bản sao lưu cũ, và trang web sẽ nghi là bị nhân bản. Vì vậy, như các
/// trình quản lý passkey đồng bộ khác, bộ đếm luôn là `0` (WebAuthn bỏ qua kiểm
/// tra khi cả hai phía là `0`). Passkey cũ đã gửi bộ đếm khác `0` thì phải tiếp
/// tục tăng: gửi `0` sau đó sẽ bị coi là bộ đếm lùi.
pub fn bump_passkey_sign_count(passkey: &mut PasskeyCredential) -> u32 {
    if passkey.sign_count > 0 {
        passkey.sign_count = passkey.sign_count.saturating_add(1);
    }
    passkey.sign_count
}

/// Một passkey dùng được trên trang: mục chứa nó và bản sao credential.
#[derive(Debug, Clone)]
pub struct PasskeyMatch<'a> {
    pub item: &'a VaultItem,
    pub passkey: &'a PasskeyCredential,
}

/// Mọi passkey của các tài khoản chưa xóa dùng được cho `rp_id`, lọc theo
/// `allow` (`allowCredentials`, rỗng = không lọc).
pub fn passkeys_for_rp<'a>(
    items: &'a [VaultItem],
    rp_id: &str,
    allow: &[JsonValue],
) -> Vec<PasskeyMatch<'a>> {
    items
        .iter()
        .filter(|it| !it.trashed && it.category == Category::Login)
        .flat_map(|item| {
            item.passkeys
                .iter()
                .map(move |passkey| PasskeyMatch { item, passkey })
        })
        .filter(|m| matches_passkey_rp_id(m.passkey, rp_id))
        .filter(|m| allow.is_empty() || passkey_matches_credential_list(m.passkey, allow))
        .collect()
}

/// Passkey để ký: trong mục `item_id` nếu có (rỗng = mọi mục), theo `allow`.
pub fn find_passkey<'a>(
    items: &'a [VaultItem],
    rp_id: &str,
    item_id: &str,
    allow: &[JsonValue],
) -> Option<PasskeyMatch<'a>> {
    passkeys_for_rp(items, rp_id, allow)
        .into_iter()
        .find(|m| item_id.is_empty() || m.item.id == item_id)
}

/// Tài khoản có thể nhận một passkey mới của `rp_id` cho người dùng `user_name`:
/// các `Login` chưa xóa cùng trang (bỏ qua quy tắc tự điền), cùng tài khoản được
/// chọn sẵn. Chỉ chọn sẵn khi chắc là cùng người: tên người dùng trùng, hoặc đó
/// là tài khoản duy nhất của trang và chưa có tên người dùng.
pub fn passkey_targets<'a>(
    items: &'a [VaultItem],
    rp_id: &str,
    user_name: &str,
) -> (Vec<&'a VaultItem>, Option<&'a VaultItem>) {
    let targets: Vec<&VaultItem> = items
        .iter()
        .filter(|it| !it.trashed && it.category == Category::Login)
        .filter(|it| crate::autofill::same_site(it, rp_id))
        .collect();
    let user = user_name.trim();
    let same_user: Vec<&VaultItem> = targets
        .iter()
        .copied()
        .filter(|it| !user.is_empty() && it.username.trim().eq_ignore_ascii_case(user))
        .collect();
    let default = match (same_user.as_slice(), targets.as_slice()) {
        ([only], _) => Some(*only),
        ([], [only]) if only.username.trim().is_empty() => Some(*only),
        _ => None,
    };
    (targets, default)
}

/// Đã có passkey nào trong `exclude` (`excludeCredentials`) cho `rp_id` chưa.
pub fn passkey_already_registered(items: &[VaultItem], rp_id: &str, exclude: &[JsonValue]) -> bool {
    !exclude.is_empty() && !passkeys_for_rp(items, rp_id, exclude).is_empty()
}

/// Mục cần lưu cho passkey mới `passkey`: tài khoản `target_item_id` đã gắn thêm
/// passkey, hoặc một `Login` mới khi `target_item_id` rỗng. Từ chối tài khoản không
/// tồn tại, đã xóa, hay thuộc trang khác (trang web không chọn được tài khoản lạ).
pub fn item_for_new_passkey(
    items: &[VaultItem],
    target_item_id: &str,
    params: &PasskeyItemParams<'_>,
    passkey: PasskeyCredential,
) -> Result<VaultItem, String> {
    if target_item_id.trim().is_empty() {
        return Ok(new_login_for_passkey(params, passkey));
    }
    let target = items
        .iter()
        .find(|it| it.id == target_item_id)
        .filter(|it| !it.trashed && it.category == Category::Login)
        .filter(|it| crate::autofill::same_site(it, &passkey.rp_id))
        .ok_or_else(|| "The chosen account is not a login of this website".to_string())?;
    let mut item = target.clone();
    attach_passkey(&mut item, passkey);
    Ok(item)
}

/// Giờ hiện tại (Unix ms) cho `created_at` của passkey mới.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Dữ liệu phản hồi `passkey_assertion` gửi về trang.
pub fn assertion_payload(credential_id: &str, assertion: &PasskeyAssertion) -> JsonValue {
    let credential_id = if credential_id.is_empty() {
        encode_base64url(&assertion.credential_id)
    } else {
        credential_id.to_string()
    };
    let mut data = JsonValue::new_object();
    data.insert("credentialId", JsonValue::String(credential_id));
    data.insert(
        "clientDataJSON",
        JsonValue::String(encode_base64url(assertion.client_data_json.as_bytes())),
    );
    data.insert(
        "authenticatorData",
        JsonValue::String(encode_base64url(&assertion.authenticator_data)),
    );
    data.insert(
        "signature",
        JsonValue::String(encode_base64url(&assertion.signature)),
    );
    if let Some(uh) = &assertion.user_handle {
        data.insert("userHandle", JsonValue::String(encode_base64url(uh)));
    }
    data
}

/// Dữ liệu phản hồi `passkey_created` gửi về trang.
pub fn registration_payload(item_id: &str, reg: &PasskeyRegistration) -> JsonValue {
    let mut data = JsonValue::new_object();
    data.insert("itemId", JsonValue::String(item_id.to_string()));
    data.insert(
        "credentialId",
        JsonValue::String(encode_base64url(&reg.credential_id)),
    );
    data.insert(
        "clientDataJSON",
        JsonValue::String(encode_base64url(reg.client_data_json.as_bytes())),
    );
    data.insert(
        "attestationObject",
        JsonValue::String(encode_base64url(&reg.attestation_object)),
    );
    data.insert(
        "authenticatorData",
        JsonValue::String(encode_base64url(&reg.authenticator_data)),
    );
    data.insert(
        "publicKey",
        JsonValue::String(encode_base64url(&reg.public_key_spki)),
    );
    data
}

/// Phản hồi `passkey_query` cho Bridge/Extension: mỗi passkey dùng được một dòng.
/// Khi `payload.forCreate`, kèm `targets` (tài khoản có thể nhận passkey mới) và
/// `defaultTargetId` (rỗng = tạo tài khoản mới).
pub fn query_passkeys_payload(
    unlocked: bool,
    items: &[VaultItem],
    payload: &JsonValue,
) -> JsonValue {
    let mut data = JsonValue::new_object();
    if !unlocked {
        data.insert("unlocked", JsonValue::Bool(false));
        data.insert("passkeys", JsonValue::Array(Vec::new()));
        return data;
    }

    let rp_id = payload.get_str_or("rpId", "");
    let allow_creds = payload
        .get("allowCredentials")
        .and_then(|v| v.as_array())
        .map(|a| a.to_vec())
        .unwrap_or_default();

    let matched: Vec<JsonValue> = passkeys_for_rp(items, rp_id, &allow_creds)
        .into_iter()
        .map(|m| {
            let mut obj = JsonValue::new_object();
            obj.insert("id", JsonValue::String(m.item.id.clone()));
            obj.insert("itemId", JsonValue::String(m.item.id.clone()));
            obj.insert("title", JsonValue::String(m.item.title.clone()));
            let username = match m.passkey.user_name.trim() {
                "" => m.item.username.clone(),
                name => name.to_string(),
            };
            obj.insert("username", JsonValue::String(username));
            obj.insert(
                "credentialId",
                JsonValue::String(m.passkey.credential_id.clone()),
            );
            obj
        })
        .collect();

    data.insert("unlocked", JsonValue::Bool(true));
    data.insert("passkeys", JsonValue::Array(matched));

    if payload.get_bool_or("forCreate", false) {
        let (targets, default) = passkey_targets(items, rp_id, payload.get_str_or("userName", ""));
        let targets = targets
            .into_iter()
            .map(|it| {
                let mut obj = JsonValue::new_object();
                obj.insert("id", JsonValue::String(it.id.clone()));
                obj.insert("title", JsonValue::String(it.title.clone()));
                obj.insert("username", JsonValue::String(it.username.clone()));
                obj.insert("vaultId", JsonValue::String(it.vault_id.clone()));
                obj.insert("hasPasskey", JsonValue::Bool(it.has_passkey()));
                obj
            })
            .collect();
        data.insert("targets", JsonValue::Array(targets));
        data.insert(
            "defaultTargetId",
            JsonValue::String(default.map(|it| it.id.clone()).unwrap_or_default()),
        );
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passkey(rp_id: &str, credential_id: &str) -> PasskeyCredential {
        PasskeyCredential {
            credential_id: credential_id.into(),
            rp_id: rp_id.into(),
            private_key: "key".into(),
            ..Default::default()
        }
    }

    #[test]
    fn test_matches_passkey_rp_id_boundaries() {
        let mut pk = passkey("login.example.com", "c1");
        assert!(!matches_passkey_rp_id(&pk, ""));
        assert!(!matches_passkey_rp_id(&pk, "   "));
        assert!(matches_passkey_rp_id(&pk, "login.example.com"));
        assert!(matches_passkey_rp_id(&pk, "example.com"));
        assert!(!matches_passkey_rp_id(&pk, "evil-example.com"));
        assert!(!matches_passkey_rp_id(&pk, "ple.com"));

        pk.rp_id = "auth.corp.internal".to_string();
        assert!(matches_passkey_rp_id(&pk, "auth.corp.internal"));
        assert!(!matches_passkey_rp_id(&pk, "example.com"));

        // Kiểm tra khớp tương đương giữa apex domain và www / subdomain
        pk.rp_id = "passkeys.io".to_string();
        assert!(matches_passkey_rp_id(&pk, "passkeys.io"));
        assert!(matches_passkey_rp_id(&pk, "www.passkeys.io"));
        pk.rp_id = "www.passkeys.io".to_string();
        assert!(matches_passkey_rp_id(&pk, "passkeys.io"));

        // A credential without an RP ID never matches.
        pk.rp_id.clear();
        assert!(!matches_passkey_rp_id(&pk, "passkeys.io"));
    }

    #[test]
    fn logins_without_passkeys_never_match_by_website() {
        let items = vec![
            VaultItem {
                id: "pw-only".into(),
                website_url: "https://github.com".into(),
                ..Default::default()
            },
            VaultItem {
                id: "both".into(),
                website_url: "https://github.com".into(),
                passkeys: vec![passkey("github.com", "c1"), passkey("github.com", "c2")],
                ..Default::default()
            },
            VaultItem {
                id: "trashed".into(),
                trashed: true,
                passkeys: vec![passkey("github.com", "c3")],
                ..Default::default()
            },
        ];
        let found: Vec<_> = passkeys_for_rp(&items, "github.com", &[])
            .iter()
            .map(|m| (m.item.id.clone(), m.passkey.credential_id.clone()))
            .collect();
        assert_eq!(
            found,
            [("both".into(), "c1".into()), ("both".into(), "c2".into())]
        );
        let allow = [JsonValue::String("c2".into())];
        let picked = find_passkey(&items, "github.com", "both", &allow).unwrap();
        assert_eq!(picked.passkey.credential_id, "c2");
        assert!(find_passkey(&items, "github.com", "pw-only", &[]).is_none());
        assert!(find_passkey(&items, "gitlab.com", "", &[]).is_none());
    }

    #[test]
    fn new_passkeys_go_to_the_same_account_only_when_sure() {
        let login = |id: &str, user: &str| VaultItem {
            id: id.into(),
            username: user.into(),
            website_url: "https://github.com/login".into(),
            ..Default::default()
        };
        let items = vec![login("a", "octocat"), login("b", "hubot")];
        let (targets, default) = passkey_targets(&items, "github.com", "OctoCat");
        assert_eq!(targets.len(), 2);
        assert_eq!(default.map(|it| it.id.as_str()), Some("a"));
        // Another user on the same site: offer the accounts, pick none.
        assert!(passkey_targets(&items, "github.com", "monalisa")
            .1
            .is_none());
        // The only account of the site with no username is taken as the same.
        let items = vec![login("c", "")];
        assert_eq!(
            passkey_targets(&items, "github.com", "octocat")
                .1
                .map(|it| it.id.as_str()),
            Some("c")
        );
        // A lone account of someone else is not.
        let items = vec![login("d", "hubot")];
        assert!(passkey_targets(&items, "github.com", "octocat").1.is_none());
        assert!(passkey_targets(&items, "gitlab.com", "hubot").0.is_empty());
    }

    #[test]
    fn new_passkeys_only_join_a_login_of_the_same_site() {
        let params = PasskeyItemParams {
            vault_id: "personal",
            rp_id: "github.com",
            rp_name: "GitHub",
            user_name: "octocat",
            user_display: "octocat",
            origin: "https://github.com",
            user_handle_b64: "uh",
        };
        let items = vec![
            VaultItem {
                id: "gh".into(),
                username: "octocat".into(),
                password: "hunter2".into(),
                website_url: "https://github.com/login".into(),
                ..Default::default()
            },
            VaultItem {
                id: "gl".into(),
                website_url: "https://gitlab.com".into(),
                ..Default::default()
            },
        ];
        let joined =
            item_for_new_passkey(&items, "gh", &params, passkey("github.com", "n1")).unwrap();
        assert_eq!(joined.id, "gh");
        assert_eq!(joined.password, "hunter2");
        assert_eq!(joined.passkeys.len(), 1);
        assert!(item_for_new_passkey(&items, "gl", &params, passkey("github.com", "n1")).is_err());
        assert!(
            item_for_new_passkey(&items, "nope", &params, passkey("github.com", "n1")).is_err()
        );
        let fresh = item_for_new_passkey(&items, "", &params, passkey("github.com", "n1")).unwrap();
        assert!(fresh.id.is_empty());
        assert_eq!(fresh.title, "GitHub");

        let existing = vec![VaultItem {
            passkeys: vec![passkey("github.com", "old")],
            ..Default::default()
        }];
        let exclude = [JsonValue::String("old".into())];
        assert!(passkey_already_registered(
            &existing,
            "github.com",
            &exclude
        ));
        assert!(!passkey_already_registered(&existing, "github.com", &[]));
    }

    #[test]
    fn test_build_passkey_item_and_sign_count() {
        let reg = crate::fido2::create_passkey_credential(
            "webauthn.io",
            "dGVzdGNoYWxsZW5nZQ",
            "https://webauthn.io",
            false,
        )
        .expect("create passkey");
        let params = PasskeyItemParams {
            vault_id: "personal",
            rp_id: "webauthn.io",
            rp_name: "WebAuthn.io",
            user_name: "alice@example.com",
            user_display: "Alice",
            origin: "https://webauthn.io",
            user_handle_b64: "YWxpY2U",
        };
        let mut pk = new_passkey_credential(&params, &reg, 42);
        assert_eq!(pk.rp_id, "webauthn.io");
        assert_eq!(pk.algorithm, -7);
        assert_eq!(pk.user_handle, "YWxpY2U");
        assert_eq!(pk.user_name, "alice@example.com");
        assert_eq!(pk.user_display_name, "Alice");
        assert_eq!(pk.created_at, 42);
        assert!(pk.backup_eligible);
        assert!(!pk.credential_id.is_empty());
        assert!(!pk.private_key.is_empty());

        let item = new_login_for_passkey(&params, pk.clone());
        assert_eq!(item.category, Category::Login);
        assert_eq!(item.title, "WebAuthn.io");
        assert_eq!(item.username, "alice@example.com");
        assert_eq!(item.website_url, "https://webauthn.io");
        assert!(item.password.is_empty());
        assert_eq!(item.passkeys, [pk.clone()]);

        let mut existing = VaultItem::default();
        attach_passkey(&mut existing, pk.clone());
        assert_eq!(existing.username, "alice@example.com");
        assert_eq!(existing.passkeys.len(), 1);

        // Signing works with the stored key and the counter stays at zero.
        let assertion =
            execute_passkey_assertion(&mut pk, "webauthn.io", "Yw", "https://webauthn.io", true)
                .expect("assertion");
        assert_eq!(assertion.authenticator_data[32] & 0x18, 0x18);
        assert_eq!(pk.sign_count, 0);
        // Legacy passkeys that already counted keep counting.
        pk.sign_count = 5;
        assert_eq!(bump_passkey_sign_count(&mut pk), 6);
    }

    #[test]
    fn ipv6_hosts_are_told_apart() {
        for (raw, host) in [
            ("http://[::1]:5601/app", Some("[::1]")),
            ("[::1]", Some("[::1]")),
            ("::1", Some("[::1]")),
            ("https://[FE80:0:0:0:0:0:0:1]", Some("[fe80::1]")),
            ("http://[::1", None),
            ("http://[::1].evil.com", None),
            ("http://[not-an-address]", None),
            ("db.lan:5601", Some("db.lan")),
        ] {
            assert_eq!(extract_normalized_host(raw).as_deref(), host, "{raw}");
        }
        assert!(is_matching_login_domain("http://[::1]:80", "[::1]"));
        assert!(!is_matching_login_domain("http://[::1]", "[2001:db8::1]"));
        assert!(!is_insecure_fill("https://[::1]", "http://[::1]:3000"));
        assert!(is_insecure_fill(
            "https://[2001:db8::1]",
            "http://[2001:db8::1]"
        ));
    }

    #[test]
    fn test_is_matching_login_domain() {
        // Khớp chính xác
        assert!(is_matching_login_domain("https://google.com", "google.com"));
        assert!(is_matching_login_domain(
            "https://www.google.com",
            "google.com"
        ));
        assert!(is_matching_login_domain(
            "google.com",
            "https://www.google.com/login"
        ));

        // Khớp subdomain hợp lệ
        assert!(is_matching_login_domain(
            "https://google.com",
            "accounts.google.com"
        ));
        assert!(is_matching_login_domain(
            "https://accounts.google.com",
            "google.com"
        ));
        assert!(is_matching_login_domain(
            "https://sub.domain.example.com",
            "example.com"
        ));

        // Chặn tấn công giả mạo / chứa chuỗi substring
        assert!(!is_matching_login_domain(
            "https://google.com",
            "evil-google.com"
        ));
        assert!(!is_matching_login_domain(
            "https://facebook.com",
            "evil-facebook.com"
        ));
        assert!(!is_matching_login_domain(
            "https://facebook.com",
            "facebook.com.evil.com"
        ));
        assert!(!is_matching_login_domain(
            "https://google.com",
            "notgoogle.com"
        ));

        // Chặn TLD đơn lẻ / chuỗi rỗng
        assert!(!is_matching_login_domain("https://google.com", "com"));
        assert!(!is_matching_login_domain("", "google.com"));
        assert!(!is_matching_login_domain("https://google.com", ""));
    }

    #[test]
    fn test_is_insecure_fill() {
        assert!(is_insecure_fill("https://bank.com", "http://bank.com"));
        assert!(is_insecure_fill("bank.com", "http://bank.com"));
        assert!(is_insecure_fill("", "http://bank.com"));
        assert!(is_insecure_fill("https://bank.com", "HTTP://bank.com:80"));
        assert!(is_insecure_fill(
            "https://localhost.evil.com",
            "http://localhost.evil.com"
        ));

        assert!(!is_insecure_fill("https://bank.com", "https://bank.com"));
        assert!(!is_insecure_fill("http://old.site", "http://old.site"));
        assert!(!is_insecure_fill("192.168.1.1", "http://192.168.1.1"));
        assert!(!is_insecure_fill(
            "https://localhost",
            "http://localhost:3000"
        ));
        assert!(!is_insecure_fill("https://bank.com", ""));
    }
}
