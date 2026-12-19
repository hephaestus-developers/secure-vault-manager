//! Quy tắc tự điền theo từng trang web đã lưu của một mục.
//!
//! - [`AutofillMode::Anywhere`]: cùng tên miền đăng ký (eTLD+1, theo Public
//!   Suffix List), nên `accounts.google.com` điền được trên `google.com` và
//!   `mail.google.com`, nhưng `foo.github.io` không điền trên `bar.github.io`.
//! - [`AutofillMode::ExactHost`]: đúng host đã lưu, không tên miền con hay cha.
//! - [`AutofillMode::Never`]: trang chỉ là liên kết, không dùng để tự điền.

use svm_domain::{AutofillMode, VaultItem, Website};

use crate::authenticator::extract_normalized_host;

/// Host đã chuẩn hóa: chữ thường, bỏ scheme, cổng, đường dẫn và dấu chấm cuối.
fn host_of(url_or_host: &str) -> Option<String> {
    extract_normalized_host(url_or_host).filter(|h| !h.starts_with('.'))
}

fn is_ip(host: &str) -> bool {
    host.parse::<std::net::Ipv4Addr>().is_ok() || host.starts_with('[') || host.contains(':')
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
    let (Some(saved), Some(target)) = (host_of(&website.url), host_of(target)) else {
        return false;
    };
    match website.autofill {
        AutofillMode::Never => false,
        AutofillMode::ExactHost => saved == target,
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
