//! Quy tắc tự điền theo từng trang web đã lưu của một mục.
//!
//! - [`AutofillMode::Anywhere`]: cùng tên miền đăng ký (eTLD+1, theo Public
//!   Suffix List), nên `accounts.google.com` điền được trên `google.com` và
//!   `mail.google.com`, nhưng `foo.github.io` không điền trên `bar.github.io`.
//! - [`AutofillMode::ExactHost`]: đúng host đã lưu, không tên miền con hay cha.
//! - [`AutofillMode::HostPort`]: như `ExactHost` và đúng cả cổng.
//! - [`AutofillMode::Never`]: trang chỉ là liên kết, không dùng để tự điền.

use svm_domain::{AutofillMode, JsonValue, VaultItem, Website};

use crate::authenticator::extract_normalized_host;

/// Host đã chuẩn hóa: chữ thường, bỏ scheme, cổng, đường dẫn và dấu chấm cuối.
fn host_of(url_or_host: &str) -> Option<String> {
    extract_normalized_host(url_or_host).filter(|h| !h.starts_with('.'))
}

fn is_ip(host: &str) -> bool {
    host.parse::<std::net::Ipv4Addr>().is_ok() || host.starts_with('[') || host.contains(':')
}

/// Host và cổng của `url`; cổng suy ra từ scheme khi không ghi rõ, `None` khi
/// không biết cả hai.
fn host_port_of(url: &str) -> Option<(String, Option<u16>)> {
    let url = url.trim().to_ascii_lowercase();
    let (scheme, rest) = url.split_once("://").unwrap_or(("", &url));
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    // Địa chỉ IPv6 nằm trong ngoặc vuông và tự chứa dấu hai chấm.
    let host_end = authority.find(']').map_or(0, |end| end + 1);
    let (host, port) = match authority[host_end..].find(':') {
        Some(colon) => {
            let (host, port) = authority.split_at(host_end + colon);
            (host, &port[1..])
        }
        None => (authority, ""),
    };
    let port = match (port, scheme) {
        ("", "http") => Some(80),
        ("", "https") => Some(443),
        ("", _) => None,
        (port, _) => Some(port.parse().ok()?),
    };
    Some((extract_normalized_host(host)?, port))
}

/// `target` có đúng host và cổng của `saved` không. Trang không rõ cổng thì không
/// khớp; địa chỉ lưu không ghi scheme lẫn cổng được hiểu là cổng web mặc định.
fn same_host_port(saved: &str, target: &str) -> bool {
    let (Some((saved_host, saved_port)), Some((host, Some(port)))) =
        (host_port_of(saved), host_port_of(target))
    else {
        return false;
    };
    saved_host == host && saved_port.map_or(port == 80 || port == 443, |saved| saved == port)
}

/// Trang mà yêu cầu `payload` của extension nói tới: origin đầy đủ (có cổng) khi
/// nó thuộc `domain`, ngược lại là `domain`. `callerOrigin` do extension tự xác định
/// cho content script; `pageOrigin` chỉ có nghĩa khi yêu cầu đến từ popup.
pub fn request_page<'a>(payload: &'a JsonValue, domain: &'a str) -> &'a str {
    let key = if payload.get_bool_or("fromPopup", false) {
        "pageOrigin"
    } else {
        "callerOrigin"
    };
    let origin = payload.get_str_or(key, "");
    // Popup gửi tên miền đã bỏ `www.`.
    let bare = |url| host_of(url).map(|h| h.trim_start_matches("www.").to_string());
    match bare(origin) {
        Some(host) if bare(domain).as_ref() == Some(&host) => origin,
        _ => domain,
    }
}

/// Tên miền đăng ký (eTLD+1) của `host`, ví dụ `accounts.google.co.uk` →
/// `google.co.uk`. `None` cho địa chỉ IP, host một nhãn (`localhost`, `nas`)
/// và chính các hậu tố công khai (`github.io`, `co.uk`).
pub fn registrable_domain(host: &str) -> Option<String> {
    let host = host_of(host)?;
    if is_ip(&host) || !host.contains('.') {
        return None;
    }
    let domain = psl::domain_str(&host)?;
    Some(domain.to_string())
}

/// Trang web `website` có cho phép tự điền trên trang `target` (URL, origin hoặc host) không.
pub fn website_matches(website: &Website, target: &str) -> bool {
    let page = target;
    let (Some(saved), Some(target)) = (host_of(&website.url), host_of(page)) else {
        return false;
    };
    match website.autofill {
        AutofillMode::Never => false,
        AutofillMode::ExactHost => saved == target,
        AutofillMode::HostPort => same_host_port(&website.url, page),
        AutofillMode::Anywhere => {
            saved == target
                || registrable_domain(&saved)
                    .is_some_and(|domain| registrable_domain(&target).as_ref() == Some(&domain))
        }
    }
}

/// Trang web đầu tiên của `item` cho phép tự điền trên `target`.
pub fn fill_website(item: &VaultItem, target: &str) -> Option<Website> {
    item.websites()
        .into_iter()
        .find(|website| website_matches(website, target))
}

/// Trang `target` có được đọc bí mật của `item` không. Mục không lưu trang web
/// nào vẫn điền được ở mọi nơi; mục có trang web thì phải khớp ít nhất một.
pub fn site_may_fill(item: &VaultItem, target: &str) -> bool {
    item.websites().is_empty() || fill_website(item, target).is_some()
}

/// `target` có thuộc một trang web của `item` không, bất kể quy tắc tự điền:
/// dùng để nhận ra tài khoản đã có khi lưu mật khẩu mới, để một trang đặt
/// `Never` không sinh ra mục trùng lặp.
pub fn same_site(item: &VaultItem, target: &str) -> bool {
    item.websites().into_iter().any(|website| {
        let website = Website::new(website.url, AutofillMode::Anywhere);
        website_matches(&website, target)
    })
}

/// Có trang web nào của `item` chứa `query` (chữ thường) không.
pub fn websites_contain(item: &VaultItem, query: &str) -> bool {
    item.websites()
        .iter()
        .any(|w| w.url.to_lowercase().contains(query))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(url: &str, autofill: AutofillMode) -> Website {
        Website::new(url, autofill)
    }

    #[test]
    fn registrable_domains_follow_the_public_suffix_list() {
        assert_eq!(
            registrable_domain("https://accounts.google.com/x").as_deref(),
            Some("google.com")
        );
        assert_eq!(
            registrable_domain("a.b.google.co.uk").as_deref(),
            Some("google.co.uk")
        );
        assert_eq!(
            registrable_domain("foo.github.io").as_deref(),
            Some("foo.github.io")
        );
        assert_eq!(
            registrable_domain("minio.internal").as_deref(),
            Some("minio.internal")
        );
        for none in [
            "github.io",
            "co.uk",
            "localhost",
            "nas",
            "192.168.1.10",
            "[::1]",
            "",
        ] {
            assert_eq!(registrable_domain(none), None, "{none}");
        }
    }

    #[test]
    fn anywhere_covers_the_whole_site() {
        let google = site("https://accounts.google.com/login", AutofillMode::Anywhere);
        for target in [
            "accounts.google.com",
            "google.com",
            "https://mail.google.com/mail",
            "WWW.GOOGLE.COM.",
        ] {
            assert!(website_matches(&google, target), "{target}");
        }
        for target in ["evil-google.com", "google.com.evil.io", "google.co.uk", ""] {
            assert!(!website_matches(&google, target), "{target}");
        }
        // Hosting platforms are many sites: one tenant never fills another's.
        let pages = site("foo.github.io", AutofillMode::Anywhere);
        assert!(website_matches(&pages, "https://foo.github.io/app"));
        assert!(!website_matches(&pages, "bar.github.io"));
        assert!(!website_matches(&pages, "github.io"));
        // Addresses without a domain match only themselves.
        let nas = site("http://192.168.1.10:5000", AutofillMode::Anywhere);
        assert!(website_matches(&nas, "http://192.168.1.10"));
        assert!(!website_matches(&nas, "192.168.1.11"));
        for mode in [AutofillMode::Anywhere, AutofillMode::ExactHost] {
            let v6 = site("http://[::1]:5000", mode);
            assert!(website_matches(&v6, "[::1]"));
            assert!(!website_matches(&v6, "http://[2001:db8::1]:5000"));
        }
    }

    #[test]
    fn exact_host_and_never() {
        let exact = site("https://accounts.google.com", AutofillMode::ExactHost);
        assert!(website_matches(
            &exact,
            "https://accounts.google.com/signin"
        ));
        for target in [
            "google.com",
            "mail.google.com",
            "a.accounts.google.com",
            "www.accounts.google.com",
        ] {
            assert!(!website_matches(&exact, target), "{target}");
        }
        let never = site("https://google.com", AutofillMode::Never);
        assert!(!website_matches(&never, "google.com"));
    }

    #[test]
    fn host_and_port_tell_services_on_one_machine_apart() {
        let cases = [
            ("https://db.lan:5601/app", "https://db.lan:5601", true),
            ("https://db.lan:5601", "https://DB.LAN.:5601/login?x", true),
            ("https://db.lan:5601", "https://db.lan:9001", false),
            ("https://db.lan:5601", "https://db.lan", false),
            ("https://db.lan:5601", "https://a.db.lan:5601", false),
            ("https://db.lan", "https://db.lan:443", true),
            ("https://db.lan", "http://db.lan", false),
            ("db.lan", "http://db.lan", true),
            ("db.lan", "http://db.lan:5601", false),
            ("db.lan:5601", "http://db.lan:5601", true),
            ("http://[::1]:5601", "http://[::1]:5601", true),
            ("http://[::1]:5601", "http://[::1]:9001", false),
            ("http://[0:0:0:0:0:0:0:1]:5601", "http://[::1]:5601", true),
            ("http://[::1]:5601", "http://[fe80::1]:5601", false),
            // A page whose port is unknown is refused.
            ("https://db.lan:5601", "db.lan", false),
            ("https://db.lan:bad", "https://db.lan:443", false),
        ];
        for (saved, target, fills) in cases {
            let website = site(saved, AutofillMode::HostPort);
            assert_eq!(
                website_matches(&website, target),
                fills,
                "{saved} on {target}"
            );
        }
    }

    #[test]
    fn requests_name_the_page_with_its_port_only_for_their_own_site() {
        let page = |payload: &str, domain: &str| {
            request_page(&JsonValue::parse(payload).unwrap(), domain).to_string()
        };
        let caller = r#"{"callerOrigin":"https://db.lan:5601","pageOrigin":"https://db.lan:1"}"#;
        assert_eq!(page(caller, "db.lan"), "https://db.lan:5601");
        assert_eq!(page(caller, "other.lan"), "other.lan");
        assert_eq!(page("{}", "db.lan"), "db.lan");
        // A page cannot use the popup's field.
        assert_eq!(
            page(r#"{"pageOrigin":"https://db.lan:5601"}"#, "db.lan"),
            "db.lan"
        );
        let popup = r#"{"fromPopup":true,"callerOrigin":"","pageOrigin":"https://www.x.com:81"}"#;
        assert_eq!(page(popup, "x.com"), "https://www.x.com:81");
    }

    #[test]
    fn items_fill_through_any_of_their_websites() {
        let item = VaultItem {
            website_url: "https://google.com".into(),
            website_autofill: AutofillMode::Never,
            additional_websites: vec![
                site("https://youtube.com", AutofillMode::Anywhere),
                site("", AutofillMode::Anywhere),
                site("https://accounts.google.com", AutofillMode::ExactHost),
            ],
            ..VaultItem::default()
        };
        assert_eq!(
            fill_website(&item, "m.youtube.com").map(|w| w.url),
            Some("https://youtube.com".into())
        );
        assert_eq!(
            fill_website(&item, "accounts.google.com").map(|w| w.autofill),
            Some(AutofillMode::ExactHost)
        );
        // The primary website is only a link here.
        assert!(!site_may_fill(&item, "google.com"));
        assert!(websites_contain(&item, "youtube"));
        assert!(same_site(&item, "mail.google.com"));
        // Without websites an item still fills anywhere, as before.
        assert!(site_may_fill(&VaultItem::default(), "example.com"));
    }
}
