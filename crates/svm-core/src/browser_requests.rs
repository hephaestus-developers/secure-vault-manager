//! Xử lý yêu cầu từ tiện ích trình duyệt (qua browser bridge): tra cứu và điền thông tin đăng nhập,
//! TOTP, passkey, lưu mục mới và sao chép vào clipboard.

use std::sync::atomic::Ordering;

use svm_crypto::{evaluate_password_strength, generate_password};
use svm_domain::{Category, DomainError, JsonValue, VaultItem};
use svm_totp::generate_totp;

use crate::context::{
    sync_ssh_agent, SvmContext, EVENT_BRIDGE_CLIENTS_CHANGED, EVENT_CLIPBOARD_COPY,
    EVENT_ITEMS_CHANGED, EVENT_VAULT_LOCKED, EVENT_VAULT_UNLOCKED,
};

/// Khởi chạy kênh giao tiếp Bridge (Native Messaging IPC listener).
/// Whether a bridge request may read `item_url`'s secrets.
///
/// The popup (`fromPopup`) may read any item. A page's content script may only
/// read items for its own site, and the extension must say which site that is:
/// a request without `callerDomain` is refused (fail closed) rather than
/// skipping the check. Items without a website stay fillable anywhere; others
/// follow the autofill rule of each website ([`svm_webauthn::site_may_fill`]).
fn caller_may_read(
    payload: &JsonValue,
    item: &VaultItem,
) -> Result<(), (&'static str, &'static str)> {
    if payload.get_bool_or("fromPopup", false) {
        return Ok(());
    }
    let caller_domain = payload.get_str_or("callerDomain", "").trim();
    if caller_domain.is_empty() {
        return Err((
            "MISSING_CALLER",
            "Yêu cầu từ trang web thiếu tên miền nguồn nên bị từ chối",
        ));
    }
    let page = svm_webauthn::request_page(payload, caller_domain);
    if !svm_webauthn::site_may_fill(item, page) {
        return Err((
            "DOMAIN_MISMATCH",
            "Mục đăng nhập không khớp với tên miền trang web hiện tại",
        ));
    }
    Ok(())
}

/// The website whose scheme decides whether filling the caller's page is
/// insecure: the one that lets the caller's site fill, else the primary one.
fn fill_url(payload: &JsonValue, item: &VaultItem) -> String {
    let page = svm_webauthn::request_page(payload, payload.get_str_or("callerDomain", ""));
    svm_webauthn::fill_website(item, page)
        .map_or_else(|| item.website_url.clone(), |website| website.url)
}

fn make_ok_envelope(request_id: &str, msg_type: &str, payload: JsonValue) -> String {
    let mut obj = JsonValue::new_object();
    obj.insert("requestId", JsonValue::String(request_id.to_string()));
    obj.insert("type", JsonValue::String(msg_type.to_string()));
    obj.insert("ok", JsonValue::Bool(true));
    obj.insert("payload", payload);
    obj.to_json_string()
}

fn make_err_envelope(request_id: &str, code: &str, message: &str) -> String {
    let mut obj = JsonValue::new_object();
    obj.insert("requestId", JsonValue::String(request_id.to_string()));
    obj.insert("type", JsonValue::String("error".to_string()));
    obj.insert("ok", JsonValue::Bool(false));
    let mut err = JsonValue::new_object();
    err.insert("code", JsonValue::String(code.to_string()));
    err.insert("message", JsonValue::String(message.to_string()));
    obj.insert("error", err);
    obj.to_json_string()
}

/// Xác thực người dùng qua hệ điều hành khi trang web yêu cầu (`userVerification: "required"`).
/// Trả về `Some(uv)` là giá trị trung thực của cờ UV, hoặc `None` nếu bắt buộc mà thất bại.
fn verify_user_for_passkey(payload: &JsonValue) -> Option<bool> {
    if payload.get_str_or("userVerification", "preferred") != "required" {
        return Some(false);
    }
    svm_system::authenticate_os_user("Confirm passkey").then_some(true)
}

pub(crate) fn dispatch_bridge_request(ctx_raw: usize, req_json: &str) -> String {
    let ctx = ctx_raw as *mut SvmContext;
    if ctx.is_null() {
        return r#"{"type":"error","ok":false,"error":{"code":"INTERNAL","message":"Context is null"}}"#.to_string();
    }
    let req = match JsonValue::parse(req_json) {
        Ok(v) => v,
        Err(e) => {
            return format!(
                r#"{{"requestId":"unknown","type":"error","ok":false,"error":{{"code":"PARSE_ERROR","message":"{}"}}}}"#,
                e
            );
        }
    };
    let request_id = req.get_str_or("requestId", req.get_str_or("id", "req-0"));
    let action = req.get_str_or("action", req.get_str_or("type", ""));
    let payload = req.get("payload").cloned().unwrap_or_else(|| req.clone());

    let is_unlocked = unsafe { (*ctx).unlocked.load(Ordering::SeqCst) };

    let browser_name = payload.get_str_or("browser", req.get_str_or("browser", "Google Chrome"));
    let version_str = payload.get_str_or("version", req.get_str_or("version", "v1.0.0"));

    if let Ok(mut rt) = unsafe { (*ctx).runtime.lock() } {
        let (_client, is_new) = rt.bridge.record_active_session(browser_name, version_str);
        if is_new {
            unsafe {
                (*ctx).emit_event(EVENT_BRIDGE_CLIENTS_CHANGED, "{}");
            }
        }
    }

    match action {
        "ping" | "get_vault_status" => {
            let (is_configured, bio_available, (language, theme)) =
                if let Ok(rt) = unsafe { (*ctx).runtime.lock() } {
                    let configured = rt.vault_service.is_configured();
                    let bio = configured
                        && svm_system::is_biometric_available()
                        && rt.vault_service.is_biometric_enabled();
                    (configured, bio, rt.vault_service.storage().ui_preferences())
                } else {
                    (false, false, ("vi".to_string(), "dark".to_string()))
                };
            let mut data = JsonValue::new_object();
            data.insert("unlocked", JsonValue::Bool(is_unlocked && is_configured));
            data.insert("desktopRunning", JsonValue::Bool(true));
            data.insert("configured", JsonValue::Bool(is_configured));
            data.insert(
                "version",
                JsonValue::String(env!("CARGO_PKG_VERSION").to_string()),
            );
            data.insert("bridgeListening", JsonValue::Bool(true));
            data.insert("biometricAvailable", JsonValue::Bool(bio_available));
            // The extension follows the app's language and theme.
            data.insert("language", JsonValue::String(language));
            data.insert("theme", JsonValue::String(theme));

            let mut vaults_val = JsonValue::new_array();
            if is_unlocked {
                if let Ok(rt) = unsafe { (*ctx).runtime.lock() } {
                    let raw_json = rt.vault_service.list_vaults_json();
                    if let Ok(parsed) = JsonValue::parse(&raw_json) {
                        if let Some(arr) = parsed.get("vaults").and_then(|v| v.as_array()) {
                            vaults_val = JsonValue::Array(arr.to_vec());
                        }
                    }
                }
            }
            data.insert("vaults", vaults_val);
            make_ok_envelope(request_id, "vault_status", data)
        }
        "unlock_vault" => {
            let password = payload.get_str_or("password", "");
            let browser = payload.get_str_or("browser", "WebExtension");
            let version = payload.get_str_or("version", "v1.0.0");
            let res = if let Ok(mut rt) = unsafe { (*ctx).runtime.lock() } {
                rt.vault_service.unlock_with_credentials("", password)
            } else {
                Err(DomainError::Internal("Runtime lock failed".to_string()))
            };
            match res {
                Ok(()) => {
                    unsafe {
                        (*ctx).unlocked.store(true, Ordering::SeqCst);
                        sync_ssh_agent(ctx);
                        (*ctx).emit_event(EVENT_VAULT_UNLOCKED, "{\"unlocked\":true}");
                    }
                    if let Ok(mut rt) = unsafe { (*ctx).runtime.lock() } {
                        let (client, _is_new) = rt.bridge.record_active_session(browser, version);
                        unsafe {
                            (*ctx).emit_event(EVENT_BRIDGE_CLIENTS_CHANGED, "{}");
                        }
                        let mut data = JsonValue::new_object();
                        data.insert("unlocked", JsonValue::Bool(true));
                        data.insert("clientId", JsonValue::String(client.id));
                        make_ok_envelope(request_id, "vault_unlocked", data)
                    } else {
                        let mut data = JsonValue::new_object();
                        data.insert("unlocked", JsonValue::Bool(true));
                        make_ok_envelope(request_id, "vault_unlocked", data)
                    }
                }
                Err(err) => make_err_envelope(request_id, "AUTH_FAILED", err.message()),
            }
        }
        "unlock_vault_biometric" => {
            let browser = payload.get_str_or("browser", "WebExtension");
            let version = payload.get_str_or("version", "v1.0.0");
            // Không giữ khóa runtime trong lúc chờ hộp thoại của hệ điều hành: giao diện
            // cần khóa đó để vẽ, và sẽ treo tới khi người dùng trả lời.
            let enabled = unsafe { (*ctx).runtime.lock() }
                .is_ok_and(|rt| rt.vault_service.is_biometric_enabled());
            let res = if !enabled {
                Err(DomainError::NotFound(
                    "Biometric unlock is not enabled".to_string(),
                ))
            } else if !svm_system::authenticate_os_user("Unlock Secure Vault Manager") {
                Err(DomainError::Crypto(
                    "Biometric or OS authentication failed or cancelled".to_string(),
                ))
            } else if let Ok(mut rt) = unsafe { (*ctx).runtime.lock() } {
                rt.vault_service.unlock_biometric_verified()
            } else {
                Err(DomainError::Internal("Runtime lock failed".to_string()))
            };
            match res {
                Ok(()) => {
                    unsafe {
                        (*ctx).unlocked.store(true, Ordering::SeqCst);
                        sync_ssh_agent(ctx);
                        (*ctx).emit_event(EVENT_VAULT_UNLOCKED, "{\"unlocked\":true}");
                    }
                    if let Ok(mut rt) = unsafe { (*ctx).runtime.lock() } {
                        let (client, _is_new) = rt.bridge.record_active_session(browser, version);
                        unsafe {
                            (*ctx).emit_event(EVENT_BRIDGE_CLIENTS_CHANGED, "{}");
                        }
                        let mut data = JsonValue::new_object();
                        data.insert("unlocked", JsonValue::Bool(true));
                        data.insert("clientId", JsonValue::String(client.id));
                        make_ok_envelope(request_id, "vault_unlocked", data)
                    } else {
                        let mut data = JsonValue::new_object();
                        data.insert("unlocked", JsonValue::Bool(true));
                        make_ok_envelope(request_id, "vault_unlocked", data)
                    }
                }
                Err(err) => make_err_envelope(request_id, "BIOMETRIC_FAILED", err.message()),
            }
        }
        "lock_vault" => {
            if let Ok(mut rt) = unsafe { (*ctx).runtime.lock() } {
                rt.vault_service.lock();
                rt.after_lock();
            }
            unsafe {
                (*ctx).unlocked.store(false, Ordering::SeqCst);
                sync_ssh_agent(ctx);
                (*ctx).emit_event(EVENT_VAULT_LOCKED, "{\"unlocked\":false}");
            }
            let mut data = JsonValue::new_object();
            data.insert("unlocked", JsonValue::Bool(false));
            make_ok_envelope(request_id, "vault_locked", data)
        }
        "get_credentials" => {
            if !is_unlocked {
                return make_err_envelope(
                    request_id,
                    "VAULT_LOCKED",
                    "Kho dữ liệu đang bị khóa. Vui lòng mở khóa trên Desktop.",
                );
            }
            let domain = payload
                .get_str_or(
                    "domain",
                    payload.get_str_or("origin", payload.get_str_or("url", "")),
                )
                .to_lowercase();
            let from_popup = payload.get_bool_or("fromPopup", false);
            let query = payload.get_str_or("query", "").trim().to_lowercase();
            let page_origin = payload.get_str_or("callerOrigin", "");
            let page = svm_webauthn::request_page(&payload, &domain);
            let mut matches = JsonValue::new_array();
            if let Ok(rt) = unsafe { (*ctx).runtime.lock() } {
                for item in rt.vault_service.items() {
                    let is_web_fillable_category = matches!(
                        item.category,
                        Category::Login | Category::Database | Category::Server
                    );
                    if item.trashed || !is_web_fillable_category {
                        continue;
                    }
                    // The website that matched the page, if any; its scheme
                    // decides whether filling an http page is insecure.
                    let mut matched_url = None;
                    let matches_entry = if from_popup && !query.is_empty() {
                        item.title.to_lowercase().contains(&query)
                            || item.username.to_lowercase().contains(&query)
                            || svm_webauthn::websites_contain(item, &query)
                    } else if domain.is_empty() {
                        false
                    } else if let Some(website) = svm_webauthn::fill_website(item, page) {
                        matched_url = Some(website.url);
                        true
                    } else if item.category == Category::Login && item.websites().is_empty() {
                        let title_low = item.title.to_lowercase();
                        domain.len() >= 4
                            && (title_low == domain || title_low.ends_with(&format!(".{domain}")))
                    } else {
                        false
                    };
                    let checked_url = matched_url.as_deref().unwrap_or(&item.website_url);
                    if matches_entry
                        && (from_popup || !svm_webauthn::is_insecure_fill(checked_url, page_origin))
                    {
                        let mut cred = JsonValue::new_object();
                        cred.insert("id", JsonValue::String(item.id.clone()));
                        cred.insert("title", JsonValue::String(item.title.clone()));
                        cred.insert(
                            "category",
                            JsonValue::String(item.category.as_str().to_string()),
                        );
                        cred.insert("username", JsonValue::String(item.username.clone()));
                        cred.insert("websiteUrl", JsonValue::String(item.website_url.clone()));
                        // Which website let this page fill the item: the
                        // extension checks frames and http pages against it.
                        if let Some(url) = matched_url {
                            cred.insert("fillUrl", JsonValue::String(url));
                        }
                        cred.insert("hasTotp", JsonValue::Bool(!item.totp_secret.is_empty()));
                        if !item.totp_secret.is_empty() {
                            let (code, remaining) = generate_totp(&item.totp_secret, 0);
                            if !code.is_empty() {
                                cred.insert("totpCode", JsonValue::String(code));
                                cred.insert("totpRemaining", JsonValue::Number(remaining as f64));
                            }
                        }
                        cred.insert("vaultId", JsonValue::String(item.vault_id.clone()));
                        if let Some(v) = rt
                            .vault_service
                            .vaults()
                            .iter()
                            .find(|v| v.id == item.vault_id)
                        {
                            cred.insert("vaultName", JsonValue::String(v.name.clone()));
                        }
                        matches.push(cred);
                    }
                }
            }
            let mut data = JsonValue::new_object();
            data.insert("credentials", matches);
            make_ok_envelope(request_id, "credentials_list", data)
        }
        "fill_credential" => {
            if !is_unlocked {
                return make_err_envelope(
                    request_id,
                    "VAULT_LOCKED",
                    "Kho dữ liệu đang bị khóa. Vui lòng mở khóa trên Desktop.",
                );
            }
            let item_id = payload.get_str_or(
                "itemId",
                payload.get_str_or("item_id", payload.get_str_or("id", "")),
            );
            if let Ok(rt) = unsafe { (*ctx).runtime.lock() } {
                if let Some(item) = rt
                    .vault_service
                    .items()
                    .iter()
                    .find(|it| !it.trashed && it.id == item_id)
                {
                    if let Err((code, message)) = caller_may_read(&payload, item) {
                        return make_err_envelope(request_id, code, message);
                    }
                    if svm_webauthn::is_insecure_fill(
                        &fill_url(&payload, item),
                        payload.get_str_or("callerOrigin", ""),
                    ) {
                        return make_err_envelope(
                            request_id,
                            "INSECURE_ORIGIN",
                            "Không điền mật khẩu HTTPS vào trang HTTP không mã hóa",
                        );
                    }
                    let mut data = JsonValue::new_object();
                    data.insert("id", JsonValue::String(item.id.clone()));
                    data.insert("title", JsonValue::String(item.title.clone()));
                    data.insert("username", JsonValue::String(item.username.clone()));
                    data.insert("password", JsonValue::String(item.password.clone()));
                    if !item.totp_secret.is_empty() {
                        let (code, remaining) = generate_totp(&item.totp_secret, 0);
                        data.insert("totpCode", JsonValue::String(code));
                        data.insert("totpRemaining", JsonValue::Number(remaining as f64));
                    }
                    return make_ok_envelope(request_id, "credential_secret", data);
                }
            }
            make_err_envelope(request_id, "NOT_FOUND", "Không tìm thấy bản ghi đăng nhập")
        }
        "save_credential" => {
            if !is_unlocked {
                return make_err_envelope(
                    request_id,
                    "VAULT_LOCKED",
                    "Kho dữ liệu đang bị khóa. Vui lòng mở khóa trên Desktop.",
                );
            }
            let item_id = payload.get_str_or("itemId", payload.get_str_or("id", ""));
            let is_update = payload.get_bool_or("isUpdate", false);
            let chosen_vault_id = payload.get_str_or("vaultId", "");
            let title = payload.get_str_or("title", payload.get_str_or("domain", "Saved Login"));
            let username = payload.get_str_or("username", "");
            let password = payload.get_str_or("password", "");
            let url = payload.get_str_or("websiteUrl", payload.get_str_or("url", ""));
            let totp_secret = payload.get_str_or("totpSecret", "");

            if let Ok(mut rt) = unsafe { (*ctx).runtime.lock() } {
                let existing = if !item_id.is_empty() {
                    rt.vault_service
                        .items()
                        .iter()
                        .find(|it| !it.trashed && it.id == item_id)
                        .cloned()
                } else if is_update || (!username.trim().is_empty() && !url.trim().is_empty()) {
                    rt.vault_service
                        .items()
                        .iter()
                        .find(|it| {
                            !it.trashed
                                && it.category == Category::Login
                                && it.username.eq_ignore_ascii_case(username)
                                && (!url.trim().is_empty() && svm_webauthn::same_site(it, url))
                        })
                        .cloned()
                } else {
                    None
                };

                let item = if let Some(mut old) = existing {
                    old.password = password.to_string();
                    if !chosen_vault_id.is_empty() {
                        old.vault_id = chosen_vault_id.to_string();
                    }
                    if !totp_secret.is_empty() {
                        old.totp_secret = totp_secret.to_string();
                        old.has_totp = true;
                    }
                    if !url.is_empty() && old.website_url.is_empty() {
                        old.website_url = url.to_string();
                    }
                    old
                } else {
                    let target_vid = if !chosen_vault_id.is_empty() {
                        chosen_vault_id.to_string()
                    } else {
                        rt.vault_service.default_vault_id()
                    };
                    VaultItem {
                        vault_id: target_vid,
                        title: title.to_string(),
                        category: Category::Login,
                        username: username.to_string(),
                        password: password.to_string(),
                        website_url: url.to_string(),
                        has_totp: !totp_secret.is_empty(),
                        totp_secret: totp_secret.to_string(),
                        ..Default::default()
                    }
                };
                match rt.vault_service.upsert_item(item) {
                    Ok(saved_id) => {
                        let mut data = JsonValue::new_object();
                        data.insert("id", JsonValue::String(saved_id));
                        data.insert("saved", JsonValue::Bool(true));
                        unsafe {
                            (*ctx).emit_event(EVENT_ITEMS_CHANGED, "{}");
                        }
                        make_ok_envelope(request_id, "credential_saved", data)
                    }
                    Err(e) => make_err_envelope(request_id, "SAVE_FAILED", e.message()),
                }
            } else {
                make_err_envelope(request_id, "INTERNAL", "Lock failed")
            }
        }
        "generate_password" => {
            let pwd = generate_password(&payload.to_json_string());
            let eval = evaluate_password_strength(&pwd);
            let mut data = JsonValue::new_object();
            data.insert("password", JsonValue::String(pwd));
            data.insert("score", JsonValue::Number(eval.score as f64));
            data.insert("percent", JsonValue::Number(eval.percent as f64));
            data.insert("feedback", JsonValue::String(eval.feedback));
            make_ok_envelope(request_id, "generated_password", data)
        }
        "get_totp" => {
            if !is_unlocked {
                return make_err_envelope(
                    request_id,
                    "VAULT_LOCKED",
                    "Kho dữ liệu đang bị khóa. Vui lòng mở khóa trên Desktop.",
                );
            }
            let item_id = payload.get_str_or("itemId", payload.get_str_or("item_id", ""));
            let secret = if !item_id.is_empty() {
                let mut found_secret = String::new();
                let mut refused = None;
                if let Ok(rt) = unsafe { (*ctx).runtime.lock() } {
                    if let Some(it) = rt
                        .vault_service
                        .items()
                        .iter()
                        .find(|it| !it.trashed && it.id == item_id)
                    {
                        if svm_webauthn::is_insecure_fill(
                            &fill_url(&payload, it),
                            payload.get_str_or("callerOrigin", ""),
                        ) {
                            return make_err_envelope(
                                request_id,
                                "INSECURE_ORIGIN",
                                "Không điền mã 2FA vào trang HTTP không mã hóa",
                            );
                        }
                        match caller_may_read(&payload, it) {
                            Ok(()) => found_secret = it.totp_secret.clone(),
                            Err(err) => refused = Some(err),
                        }
                    }
                }
                if let Some((code, message)) = refused {
                    return make_err_envelope(request_id, code, message);
                }
                found_secret
            } else {
                payload.get_str_or("secret", "").to_string()
            };
            if secret.is_empty() {
                return make_err_envelope(
                    request_id,
                    "NO_TOTP_SECRET",
                    "Mục này không có cấu hình mã bí mật TOTP",
                );
            }
            let (code, remaining) = generate_totp(&secret, 0);
            let mut data = JsonValue::new_object();
            data.insert("code", JsonValue::String(code));
            data.insert("remaining", JsonValue::Number(remaining as f64));
            make_ok_envelope(request_id, "totp_code", data)
        }
        "copy_to_clipboard" => {
            // The popup closes as soon as it copies, so it cannot clear the
            // clipboard; the desktop app copies instead and wipes secrets
            // after the user's "Clear clipboard" timeout. Item secrets are
            // looked up here, so they never pass through the extension.
            if !payload.get_bool_or("fromPopup", false) {
                return make_err_envelope(
                    request_id,
                    "FORBIDDEN",
                    "Chỉ cửa sổ tiện ích mới được sao chép vào bộ nhớ tạm",
                );
            }
            let item_id = payload.get_str_or("itemId", "");
            let (value, sensitive) = if item_id.is_empty() {
                (
                    payload.get_str_or("text", "").to_string(),
                    payload.get_bool_or("sensitive", true),
                )
            } else {
                if !is_unlocked {
                    return make_err_envelope(
                        request_id,
                        "VAULT_LOCKED",
                        "Kho dữ liệu đang bị khóa. Vui lòng mở khóa trên Desktop.",
                    );
                }
                let field = payload.get_str_or("field", "password");
                let Ok(rt) = (unsafe { (*ctx).runtime.lock() }) else {
                    return make_err_envelope(request_id, "INTERNAL", "Runtime mutex poisoned");
                };
                let Some(item) = rt
                    .vault_service
                    .items()
                    .iter()
                    .find(|it| !it.trashed && it.id == item_id)
                else {
                    return make_err_envelope(request_id, "NOT_FOUND", "Không tìm thấy bản ghi");
                };
                match field {
                    "password" => (item.password.clone(), true),
                    "username" => (item.username.clone(), false),
                    "totp" if !item.totp_secret.is_empty() => {
                        (generate_totp(&item.totp_secret, 0).0, true)
                    }
                    _ => {
                        return make_err_envelope(
                            request_id,
                            "INVALID_FIELD",
                            "Trường này không thể sao chép",
                        )
                    }
                }
            };
            if value.is_empty() {
                return make_err_envelope(request_id, "EMPTY", "Không có gì để sao chép");
            }
            let mut event = JsonValue::new_object();
            event.insert("value", JsonValue::String(value));
            event.insert("sensitive", JsonValue::Bool(sensitive));
            unsafe { (*ctx).emit_event(EVENT_CLIPBOARD_COPY, &event.to_json_string()) };
            let mut data = JsonValue::new_object();
            data.insert("copied", JsonValue::Bool(true));
            make_ok_envelope(request_id, "clipboard_copied", data)
        }
        "decode_qr" => match svm_bridge::handle_decode_qr_action(is_unlocked, &payload) {
            Ok(data) => make_ok_envelope(request_id, "qr_decoded", data),
            Err((code, msg)) => make_err_envelope(request_id, code, &msg),
        },
        "update_totp" => {
            let res = if let Ok(mut rt) = unsafe { (*ctx).runtime.lock() } {
                svm_bridge::handle_update_totp_action(&mut rt.vault_service, &payload)
            } else {
                Err(("INTERNAL", "Runtime lock failed".to_string()))
            };
            match res {
                Ok(data) => {
                    unsafe {
                        (*ctx).emit_event(EVENT_ITEMS_CHANGED, "{}");
                    }
                    make_ok_envelope(request_id, "totp_updated", data)
                }
                Err((code, msg)) => make_err_envelope(request_id, code, &msg),
            }
        }
        "passkey_query" => {
            let data = if let Ok(rt) = unsafe { (*ctx).runtime.lock() } {
                svm_webauthn::query_passkeys_payload(
                    is_unlocked,
                    rt.vault_service.items(),
                    &payload,
                )
            } else {
                svm_webauthn::query_passkeys_payload(false, &[], &payload)
            };
            make_ok_envelope(request_id, "passkey_query_result", data)
        }
        "passkey_create" => {
            if !is_unlocked {
                return make_err_envelope(
                    request_id,
                    "VAULT_LOCKED",
                    "Kho dữ liệu đang bị khóa. Vui lòng mở khóa trên Desktop.",
                );
            }
            let rp_id = payload.get_str_or("rpId", "example.com");
            let rp_name = payload.get_str_or("rpName", rp_id);
            let user_name = payload.get_str_or("userName", "User");
            let user_display = payload.get_str_or("userDisplayName", user_name);
            let challenge = payload.get_str_or("challenge", "");
            let default_origin = format!("https://{rp_id}");
            let origin = payload.get_str_or("origin", &default_origin);
            let user_handle_b64 = payload.get_str_or("userHandle", "");
            // The account to add the passkey to; empty creates a new login.
            let target_item_id = payload.get_str_or("targetItemId", "");
            let exclude_creds = payload
                .get("excludeCredentials")
                .and_then(|v| v.as_array())
                .map(|a| a.to_vec())
                .unwrap_or_default();

            if let Ok(rt) = unsafe { (*ctx).runtime.lock() } {
                if svm_webauthn::passkey_already_registered(
                    rt.vault_service.items(),
                    rp_id,
                    &exclude_creds,
                ) {
                    return make_err_envelope(
                        request_id,
                        "CREDENTIAL_EXISTS",
                        "Passkey đã được đăng ký cho tài khoản này",
                    );
                }
            }

            let Some(user_verified) = verify_user_for_passkey(&payload) else {
                return make_err_envelope(
                    request_id,
                    "USER_VERIFICATION_FAILED",
                    "Xác thực người dùng thất bại hoặc bị hủy",
                );
            };
            let reg = match svm_webauthn::create_passkey_credential(
                rp_id,
                challenge,
                origin,
                user_verified,
            ) {
                Ok(reg) => reg,
                Err(e) => return make_err_envelope(request_id, "PASSKEY_CREATE_FAILED", &e),
            };
            let saved = match unsafe { (*ctx).runtime.lock() } {
                Ok(mut rt) => {
                    let chosen_vault_id = payload.get_str_or("vaultId", "");
                    let vault_id = if chosen_vault_id.is_empty() {
                        rt.vault_service.default_vault_id()
                    } else {
                        chosen_vault_id.to_string()
                    };
                    let params = svm_webauthn::PasskeyItemParams {
                        vault_id: &vault_id,
                        rp_id,
                        rp_name,
                        user_name,
                        user_display,
                        origin,
                        user_handle_b64,
                    };
                    let passkey =
                        svm_webauthn::new_passkey_credential(&params, &reg, svm_webauthn::now_ms());
                    svm_webauthn::item_for_new_passkey(
                        rt.vault_service.items(),
                        target_item_id,
                        &params,
                        passkey,
                    )
                    .map_err(DomainError::InvalidArg)
                    // Chỉ báo thành công khi khóa đã nằm trên đĩa, nếu không người dùng mất tài khoản.
                    .and_then(|item| rt.vault_service.upsert_item(item))
                }
                Err(_) => Err(DomainError::Internal("Runtime lock failed".to_string())),
            };
            let saved_id = match saved {
                Ok(id) => id,
                Err(e) => return make_err_envelope(request_id, "PASSKEY_SAVE_FAILED", e.message()),
            };
            unsafe {
                (*ctx).emit_event(EVENT_ITEMS_CHANGED, "{}");
            }
            make_ok_envelope(
                request_id,
                "passkey_created",
                svm_webauthn::registration_payload(&saved_id, &reg),
            )
        }
        "passkey_get" => {
            if !is_unlocked {
                return make_err_envelope(
                    request_id,
                    "VAULT_LOCKED",
                    "Kho dữ liệu đang bị khóa. Vui lòng mở khóa trên Desktop.",
                );
            }
            let rp_id = payload.get_str_or("rpId", "");
            let challenge = payload.get_str_or("challenge", "");
            let default_origin = format!("https://{rp_id}");
            let origin = payload.get_str_or("origin", &default_origin);
            let selected_item_id =
                payload.get_str_or("selectedItemId", payload.get_str_or("itemId", ""));
            let allow_creds = payload
                .get("allowCredentials")
                .and_then(|v| v.as_array())
                .map(|a| a.to_vec())
                .unwrap_or_default();

            let target = unsafe { (*ctx).runtime.lock() }.ok().and_then(|rt| {
                svm_webauthn::find_passkey(
                    rt.vault_service.items(),
                    rp_id,
                    selected_item_id,
                    &allow_creds,
                )
                .map(|m| (m.item.id.clone(), m.passkey.clone()))
            });
            let Some((item_id, mut passkey)) = target else {
                return make_err_envelope(
                    request_id,
                    "NOT_FOUND",
                    "Không tìm thấy Passkey cho trang web này",
                );
            };

            let Some(user_verified) = verify_user_for_passkey(&payload) else {
                return make_err_envelope(
                    request_id,
                    "USER_VERIFICATION_FAILED",
                    "Xác thực người dùng thất bại hoặc bị hủy",
                );
            };
            // Hộp thoại xác thực có thể mở khá lâu: kho có thể đã khóa trong lúc chờ.
            if !unsafe { (*ctx).unlocked.load(Ordering::SeqCst) } {
                return make_err_envelope(request_id, "VAULT_LOCKED", "Kho dữ liệu đang bị khóa.");
            }
            match svm_webauthn::execute_passkey_assertion(
                &mut passkey,
                rp_id,
                challenge,
                origin,
                user_verified,
            ) {
                Ok(assertion) => {
                    // A sign-in, not an edit: no revision, `updated_at` unchanged.
                    let recorded = match unsafe { (*ctx).runtime.lock() } {
                        Ok(mut rt) => rt
                            .vault_service
                            .record_passkey_use(
                                &item_id,
                                &passkey.credential_id,
                                passkey.sign_count,
                            )
                            .is_ok(),
                        Err(_) => false,
                    };
                    if recorded {
                        unsafe {
                            (*ctx).emit_event(EVENT_ITEMS_CHANGED, "{}");
                        }
                    }
                    make_ok_envelope(
                        request_id,
                        "passkey_assertion",
                        svm_webauthn::assertion_payload(&passkey.credential_id, &assertion),
                    )
                }
                Err(e) => make_err_envelope(request_id, "PASSKEY_ASSERTION_FAILED", &e),
            }
        }
        "get_vaults" => {
            if !is_unlocked {
                return make_err_envelope(
                    request_id,
                    "VAULT_LOCKED",
                    "Kho dữ liệu đang bị khóa. Vui lòng mở khóa trên Desktop.",
                );
            }
            let vaults_val = if let Ok(rt) = unsafe { (*ctx).runtime.lock() } {
                let raw_json = rt.vault_service.list_vaults_json();
                JsonValue::parse(&raw_json)
                    .ok()
                    .and_then(|p| p.get("vaults").cloned())
                    .unwrap_or_else(JsonValue::new_array)
            } else {
                JsonValue::new_array()
            };
            let mut data = JsonValue::new_object();
            data.insert("vaults", vaults_val);
            make_ok_envelope(request_id, "vaults_list", data)
        }
        _ => make_err_envelope(
            request_id,
            "UNSUPPORTED_ACTION",
            "Hành động không được hỗ trợ",
        ),
    }
}

pub(crate) fn normalize_favicon_domain(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(&trimmed);
    let authority = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .split('@')
        .next_back()
        .unwrap_or("");
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.');
    if host.is_empty() || host.len() > 253 || !host.contains('.') {
        return None;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.iter().any(|l| {
        l.is_empty()
            || l.len() > 63
            || l.starts_with('-')
            || l.ends_with('-')
            || !l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        return None;
    }
    if labels.iter().all(|l| l.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let tld = *labels.last()?;
    if matches!(tld, "local" | "internal" | "localhost" | "lan" | "home") {
        return None;
    }
    Some(host.to_string())
}

pub(crate) fn is_supported_image_bytes(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\x00\x00\x01\x00")
        || bytes.starts_with(b"\x00\x00\x02\x00")
        || bytes.starts_with(b"\xff\xd8\xff")
        || bytes.starts_with(b"GIF8")
        || (bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_caller_check_fails_closed_without_caller_domain() {
        let parse = |s: &str| JsonValue::parse(s).unwrap();
        let item = |url: &str| VaultItem {
            website_url: url.into(),
            ..VaultItem::default()
        };
        let url = &item("https://github.com/login");
        // A content-script request that names no site is refused, not waved through.
        assert_eq!(
            caller_may_read(&parse(r#"{"fromPopup":false}"#), url)
                .unwrap_err()
                .0,
            "MISSING_CALLER"
        );
        assert_eq!(
            caller_may_read(&parse(r#"{"callerDomain":"  "}"#), url)
                .unwrap_err()
                .0,
            "MISSING_CALLER"
        );
        assert_eq!(
            caller_may_read(&parse(r#"{"callerDomain":"evil.example"}"#), url)
                .unwrap_err()
                .0,
            "DOMAIN_MISMATCH"
        );
        assert!(caller_may_read(&parse(r#"{"callerDomain":"github.com"}"#), url).is_ok());
        // The popup may read any item; items without a website are not site-bound.
        assert!(caller_may_read(&parse(r#"{"fromPopup":true}"#), url).is_ok());
        assert!(caller_may_read(&parse(r#"{"callerDomain":"any.site"}"#), &item("")).is_ok());

        // Each website follows its own rule.
        let google = VaultItem {
            website_url: "https://accounts.google.com".into(),
            website_autofill: svm_domain::AutofillMode::ExactHost,
            additional_websites: vec![svm_domain::Website::new(
                "https://youtube.com",
                svm_domain::AutofillMode::Anywhere,
            )],
            ..VaultItem::default()
        };
        for (caller, ok) in [
            ("accounts.google.com", true),
            ("mail.google.com", false),
            ("m.youtube.com", true),
        ] {
            let payload = parse(&format!(r#"{{"callerDomain":"{caller}"}}"#));
            assert_eq!(caller_may_read(&payload, &google).is_ok(), ok, "{caller}");
        }
        // An http page is judged by the website that matched it.
        let mixed = VaultItem {
            website_url: "https://example.com".into(),
            website_autofill: svm_domain::AutofillMode::ExactHost,
            additional_websites: vec![svm_domain::Website::new(
                "http://legacy.example.com",
                svm_domain::AutofillMode::ExactHost,
            )],
            ..VaultItem::default()
        };
        let legacy = parse(r#"{"callerDomain":"legacy.example.com"}"#);
        assert_eq!(fill_url(&legacy, &mixed), "http://legacy.example.com");
    }

    #[test]
    fn test_bridge_copy_to_clipboard_is_popup_only() {
        let dir = std::env::temp_dir().join(format!(
            "svm-bridge-copy-{}",
            svm_crypto::generate_uuid_v4()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = crate::create_context(&dir.to_string_lossy());
        let raw = &ctx.inner as *const SvmContext as usize;
        let call = |payload: &str| {
            let req =
                format!(r#"{{"requestId":"r1","action":"copy_to_clipboard","payload":{payload}}}"#);
            JsonValue::parse(&dispatch_bridge_request(raw, &req)).unwrap()
        };
        let code = |resp: &JsonValue| {
            resp.get("error")
                .map(|e| e.get_str_or("code", "").to_string())
                .unwrap_or_default()
        };

        // A web page (content script) can never put secrets on the clipboard.
        let resp = call(r#"{"text":"x","fromPopup":false}"#);
        assert_eq!(code(&resp), "FORBIDDEN");
        // Item secrets need an unlocked vault.
        let resp = call(r#"{"itemId":"abc","field":"password","fromPopup":true}"#);
        assert_eq!(code(&resp), "VAULT_LOCKED");
        // Nothing to copy is an error, not a silent success.
        let resp = call(r#"{"text":"","fromPopup":true}"#);
        assert_eq!(code(&resp), "EMPTY");
        // Popup text (a generated password) is accepted.
        let resp = call(r#"{"text":"Gen3rated!","fromPopup":true}"#);
        assert!(resp.get_bool_or("ok", false));

        drop(ctx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_qr_decode_rgba_validates_dimensions() {
        let invalid =
            |r: &crate::ffi::FfiStringResult| !r.success && r.error_message.contains("dimensions");
        // Zero or oversized dimensions are refused before decoding.
        assert!(invalid(&crate::decode_qr_rgba(0, 1, &[0u8; 4])));
        let blank = vec![255u8; 64 * 64 * 4];
        assert!(invalid(&crate::decode_qr_rgba(9000, 1, &blank)));
        // A blank image is valid input with no QR code in it.
        let none = crate::decode_qr_rgba(64, 64, &blank);
        assert!(!none.success && !invalid(&none));
    }

    #[test]
    fn test_favicon_fetch_opt_in_and_cache() {
        let dir = std::env::temp_dir().join(format!(
            "svm-favicon-test-{}",
            svm_crypto::generate_uuid_v4()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let mut ctx = crate::create_context(&dir.to_string_lossy());

        // Off by default (privacy opt-in).
        let denied = ctx.fetch_favicon("https://example.com/login");
        assert!(!denied.success);
        assert_eq!(denied.error_message, "Favicon fetching disabled");

        // Once enabled, local hosts and IP addresses are still refused (SSRF).
        assert!(
            ctx.save_settings(r#"{"favicon_fetch_enabled":true}"#)
                .success
        );
        let local = ctx.fetch_favicon("127.0.0.1");
        assert!(!local.success);
        assert_eq!(local.error_message, "Invalid domain");

        // A cached icon is served from disk.
        let cache_dir = dir.join("favicons");
        std::fs::create_dir_all(&cache_dir).unwrap();
        let fake_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
        std::fs::write(cache_dir.join("example.com.bin"), fake_png).unwrap();
        let ok = ctx.fetch_favicon("https://example.com/login");
        assert!(ok.success);
        assert_eq!(ok.data, fake_png);

        drop(ctx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_bridge_decode_qr_and_update_totp() {
        let dir = std::env::temp_dir().join(format!(
            "svm-bridge-qr-totp-{}",
            svm_crypto::generate_uuid_v4()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = crate::create_context(&dir.to_string_lossy());
        let raw = &ctx.inner as *const SvmContext as usize;

        // Khi đang khóa -> VAULT_LOCKED
        let locked_resp = dispatch_bridge_request(
            raw,
            r#"{"requestId":"r1","action":"update_totp","payload":{"createNew":true,"uri":"otpauth://totp/GitLab:alice?secret=JBSWY3DPEHPK3PXP"}}"#,
        );
        assert!(locked_resp.contains("VAULT_LOCKED"));

        // Khởi tạo vault trong runtime
        {
            let mut rt = ctx.inner.runtime.lock().unwrap();
            rt.vault_service
                .create_vault("Personal Vault", "MasterPass!123")
                .unwrap();
        }
        ctx.inner.unlocked.store(true, Ordering::SeqCst);

        // Tạo item mới với TOTP qua bridge
        let create_resp = dispatch_bridge_request(
            raw,
            r#"{"requestId":"r2","action":"update_totp","payload":{"createNew":true,"websiteUrl":"https://gitlab.com","uri":"otpauth://totp/GitLab:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitLab"}}"#,
        );
        let parsed = JsonValue::parse(&create_resp).unwrap();
        assert!(parsed.get_bool_or("ok", false));
        let payload = parsed.get("payload").unwrap();
        let item_id = payload.get_string("itemId").unwrap();
        assert_eq!(payload.get_string("code").unwrap().len(), 6);

        // decode_qr trên ảnh trống trả QR_NOT_FOUND
        let blank_b64 = svm_crypto::base64_encode(&vec![255u8; 32 * 32 * 4]);
        let dec_resp = dispatch_bridge_request(
            raw,
            &format!(
                r#"{{"requestId":"r3","action":"decode_qr","payload":{{"rgbaBase64":"{blank_b64}","width":32,"height":32}}}}"#
            ),
        );
        assert!(dec_resp.contains("QR_NOT_FOUND"));

        // Kiểm tra item đã lưu trong VaultService
        let items_json = {
            let rt = ctx.inner.runtime.lock().unwrap();
            rt.vault_service.list_items_json(None).unwrap()
        };
        assert!(items_json.contains(&item_id));

        // passkey_query khi đã mở khóa và không có passkey cho www.passkeys.io -> trả passkeys rỗng
        let pq_resp = dispatch_bridge_request(
            raw,
            r#"{"requestId":"r4","action":"passkey_query","payload":{"rpId":"www.passkeys.io","allowCredentials":[]}}"#,
        );
        let pq_parsed = JsonValue::parse(&pq_resp).unwrap();
        assert!(pq_parsed.get_bool_or("ok", false));
        let pq_payload = pq_parsed.get("payload").unwrap();
        assert!(pq_payload.get_bool_or("unlocked", false));
        assert_eq!(
            pq_payload
                .get("passkeys")
                .and_then(|v| v.as_array())
                .map(|a| a.len()),
            Some(0)
        );

        drop(ctx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_get_credentials_matches_database_and_server_with_website_url() {
        let dir = std::env::temp_dir().join(format!(
            "svm-bridge-db-creds-{}",
            svm_crypto::generate_uuid_v4()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = crate::create_context(&dir.to_string_lossy());
        let raw = &ctx.inner as *const SvmContext as usize;

        {
            let mut rt = ctx.inner.runtime.lock().unwrap();
            rt.vault_service
                .create_vault("Personal Vault", "MasterPass!123")
                .unwrap();

            let minio = svm_domain::VaultItem {
                id: "db-minio".to_string(),
                title: "MinIO Prod".to_string(),
                category: svm_domain::Category::Database,
                db_type: "minio".to_string(),
                username: "minioadmin".to_string(),
                password: "secret123".to_string(),
                website_url: "https://minio.internal:9001".to_string(),
                ..Default::default()
            };
            rt.vault_service.upsert_item(minio).unwrap();

            let mysql_no_url = svm_domain::VaultItem {
                id: "db-mysql".to_string(),
                title: "mysql.internal".to_string(),
                category: svm_domain::Category::Database,
                db_type: "mysql".to_string(),
                username: "root".to_string(),
                password: "dbpass".to_string(),
                ..Default::default()
            };
            rt.vault_service.upsert_item(mysql_no_url).unwrap();

            let srv = svm_domain::VaultItem {
                id: "srv-proxmox".to_string(),
                title: "Proxmox VE".to_string(),
                category: svm_domain::Category::Server,
                username: "root".to_string(),
                password: "pvepass".to_string(),
                website_url: "https://pve.internal:8006".to_string(),
                ..Default::default()
            };
            rt.vault_service.upsert_item(srv).unwrap();
        }
        ctx.inner.unlocked.store(true, Ordering::SeqCst);

        let minio_resp = dispatch_bridge_request(
            raw,
            r#"{"requestId":"r1","action":"get_credentials","payload":{"domain":"minio.internal"}}"#,
        );
        let minio_parsed = JsonValue::parse(&minio_resp).unwrap();
        let minio_creds = minio_parsed
            .get("payload")
            .and_then(|p| p.get("credentials"))
            .and_then(|c| c.as_array())
            .unwrap();
        assert_eq!(minio_creds.len(), 1);
        assert_eq!(minio_creds[0].get_string("id").as_deref(), Some("db-minio"));
        assert_eq!(
            minio_creds[0].get_string("category").as_deref(),
            Some("database")
        );

        // Kibana and MinIO share a machine: each is offered, and read, on its own port.
        {
            let mut rt = ctx.inner.runtime.lock().unwrap();
            for (id, url) in [
                ("db-es", "https://ops.internal:5601"),
                ("db-s3", "https://ops.internal:9001"),
            ] {
                let item = svm_domain::VaultItem {
                    id: id.to_string(),
                    title: id.to_string(),
                    category: svm_domain::Category::Database,
                    password: "secret".to_string(),
                    website_url: url.to_string(),
                    website_autofill: svm_domain::AutofillMode::HostPort,
                    ..Default::default()
                };
                rt.vault_service.upsert_item(item).unwrap();
            }
        }
        for source in [
            r#""callerOrigin":"https://ops.internal:5601""#,
            r#""fromPopup":true,"pageOrigin":"https://ops.internal:5601""#,
        ] {
            let request = format!(
                r#"{{"requestId":"r4","action":"get_credentials","payload":{{"domain":"ops.internal",{source}}}}}"#
            );
            let response = dispatch_bridge_request(raw, &request);
            assert!(
                response.contains("db-es") && !response.contains("db-s3"),
                "{response}"
            );
        }
        for (port, allowed) in [(":5601", true), (":9001", false), ("", false)] {
            let request = format!(
                r#"{{"requestId":"r5","action":"fill_credential","payload":{{"itemId":"db-es","callerDomain":"ops.internal","callerOrigin":"https://ops.internal{port}"}}}}"#
            );
            let response = dispatch_bridge_request(raw, &request);
            assert_eq!(
                response.contains("credential_secret"),
                allowed,
                "{response}"
            );
        }

        let no_url_resp = dispatch_bridge_request(
            raw,
            r#"{"requestId":"r2","action":"get_credentials","payload":{"domain":"mysql.internal"}}"#,
        );
        let no_url_parsed = JsonValue::parse(&no_url_resp).unwrap();
        let no_url_creds = no_url_parsed
            .get("payload")
            .and_then(|p| p.get("credentials"))
            .and_then(|c| c.as_array())
            .unwrap();
        assert_eq!(no_url_creds.len(), 0);

        let pve_resp = dispatch_bridge_request(
            raw,
            r#"{"requestId":"r3","action":"get_credentials","payload":{"domain":"pve.internal"}}"#,
        );
        let pve_parsed = JsonValue::parse(&pve_resp).unwrap();
        let pve_creds = pve_parsed
            .get("payload")
            .and_then(|p| p.get("credentials"))
            .and_then(|c| c.as_array())
            .unwrap();
        assert_eq!(pve_creds.len(), 1);
        assert_eq!(
            pve_creds[0].get_string("category").as_deref(),
            Some("server")
        );

        drop(ctx);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
