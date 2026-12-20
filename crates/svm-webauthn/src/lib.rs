//! # svm-webauthn
//!
//! Mô-đun bộ xác thực Passkey / FIDO2 Authenticator hoàn chỉnh.
//!
//! Hỗ trợ các thao tác `MakeCredential`, `GetAssertion`, kiểm tra Relying Party
//! và truy vấn danh sách Passkey theo tên miền.

pub mod authenticator;
pub mod autofill;
pub mod cbor;
pub mod fido2;

pub use authenticator::{
    assertion_payload, attach_passkey, bump_passkey_sign_count, decode_base64url, encode_base64url,
    execute_passkey_assertion, extract_normalized_host, find_passkey, is_insecure_fill,
    is_matching_login_domain, item_for_new_passkey, matches_passkey_rp_id, new_login_for_passkey,
    new_passkey_credential, now_ms, passkey_already_registered, passkey_matches_credential_list,
    passkey_targets, passkeys_for_rp, query_passkeys_payload, registration_payload,
    PasskeyItemParams, PasskeyMatch,
};
pub use autofill::{
    fill_website, registrable_domain, request_page, same_site, site_may_fill, website_matches,
    websites_contain,
};
pub use fido2::{
    authenticate_passkey_assertion, create_passkey_credential, PasskeyAssertion,
    PasskeyRegistration, SVM_AAGUID,
};
