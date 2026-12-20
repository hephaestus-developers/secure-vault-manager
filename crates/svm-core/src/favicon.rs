//! Tải favicon của các trang web đã lưu và bộ đệm `favicons/` trên đĩa.
//!
//! - `<host>.bin`: icon đã tải; dùng được mãi, nhưng sau [`ICON_LIFETIME`] thì cần tải lại.
//! - `<host>.miss`: lần tải gần nhất thất bại. Thời điểm sửa tệp và nội dung cho biết khi
//!   nào được thử lại, để mỗi lần mở ứng dụng không hỏi lại các trang không có icon.

use std::io::Read as _;
use std::path::PathBuf;
use std::time::Duration;

use crate::browser_requests::is_supported_image_bytes;

const MAX_FAVICON_BYTES: usize = 256 * 1024;
const PATHS: [&str; 3] = ["favicon.ico", "favicon.png", "apple-touch-icon.png"];

const ICON_LIFETIME: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Chờ trước khi hỏi lại một trang không có icon hoặc không phản hồi.
const RETRY_MISSING: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Chờ trước khi thử lại khi có vẻ máy đang không có mạng.
const RETRY_OFFLINE: Duration = Duration::from_secs(60 * 60);

const MISSING: &str = "missing";
const OFFLINE: &str = "offline";

/// Vì sao một địa chỉ không cho ra icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// Trang có trả lời nhưng không có icon ở địa chỉ này; địa chỉ khác có thể có.
    NotFound,
    /// Không kết nối được tới trang, nên các địa chỉ khác cũng vậy.
    Unreachable,
    /// Không tìm thấy máy chủ hoặc đường mạng: có thể máy đang ngoại tuyến.
    Offline,
}

/// Những gì bộ đệm biết về một trang.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CachedFavicon {
    pub data: Option<Vec<u8>>,
    /// Cần gọi [`FaviconRequest::download`]: chưa có icon, hoặc icon đã cũ.
    pub needs_download: bool,
}

/// Một favicon đã được phép tải. Không giữ `FfiContext`, nên đọc và tải (có thể mất
/// nhiều giây) không cản các lời gọi khác.
pub struct FaviconRequest {
    host: String,
    cache_dir: PathBuf,
}

impl FaviconRequest {
    /// `host` phải đã qua `normalize_favicon_domain`: nó trở thành tên tệp.
    pub(crate) fn new(host: String, cache_dir: PathBuf) -> Self {
        Self { host, cache_dir }
    }

    fn path(&self, extension: &str) -> PathBuf {
        self.cache_dir.join(format!("{}.{extension}", self.host))
    }

    /// Đọc bộ đệm trên đĩa, không truy cập mạng.
    pub fn cached(&self) -> CachedFavicon {
        let icon = self.path("bin");
        let data = std::fs::read(&icon).ok().filter(|data| is_icon(data));
        let fresh = data.is_some() && younger_than(&icon, ICON_LIFETIME);
        CachedFavicon {
            needs_download: !fresh && !self.failed_recently(),
            data,
        }
    }

    fn failed_recently(&self) -> bool {
        let marker = self.path("miss");
        let wait = match std::fs::read_to_string(&marker).as_deref() {
            Ok(MISSING) => RETRY_MISSING,
            Ok(OFFLINE) => RETRY_OFFLINE,
            _ => return false,
        };
        younger_than(&marker, wait)
    }

    /// Tải icon qua mạng và ghi kết quả, kể cả thất bại, vào bộ đệm.
    pub fn download(&self) -> Option<Vec<u8>> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .max_redirects(3)
            .build()
            .into();
        self.download_with(|url| get(&agent, url))
    }

    fn download_with(
        &self,
        mut get: impl FnMut(&str) -> Result<Vec<u8>, Failure>,
    ) -> Option<Vec<u8>> {
        let mut outcome = MISSING;
        for path in PATHS {
            match get(&format!("https://{}/{path}", self.host)) {
                Ok(data) if is_icon(&data) => {
                    self.store("bin", &data);
                    let _ = std::fs::remove_file(self.path("miss"));
                    return Some(data);
                }
                Ok(_) | Err(Failure::NotFound) => {}
                Err(Failure::Unreachable) => break,
                Err(Failure::Offline) => {
                    outcome = OFFLINE;
                    break;
                }
            }
        }
        self.store("miss", outcome.as_bytes());
        None
    }

    /// Ghi qua tệp tạm: tắt ứng dụng giữa chừng không để lại icon dở dang.
    fn store(&self, extension: &str, data: &[u8]) {
        let temporary = self.path("tmp");
        let _ = std::fs::create_dir_all(&self.cache_dir);
        if std::fs::write(&temporary, data).is_ok() {
            let _ = std::fs::rename(&temporary, self.path(extension));
        }
    }

    /// Icon trong bộ đệm, nếu chưa có thì tải qua mạng.
    pub fn fetch(&self) -> Option<Vec<u8>> {
        let cached = self.cached();
        if cached.data.is_none() && cached.needs_download {
            return self.download();
        }
        cached.data
    }
}

fn is_icon(data: &[u8]) -> bool {
    data.len() <= MAX_FAVICON_BYTES && is_supported_image_bytes(data)
}

/// Tệp được ghi cách đây chưa tới `age`. Thời điểm ở tương lai (đồng hồ bị chỉnh) coi
/// như đã hết hạn.
fn younger_than(path: &std::path::Path, age: Duration) -> bool {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|elapsed| elapsed < age)
}

fn get(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, Failure> {
    let mut response = agent.get(url).call().map_err(|error| failure(&error))?;
    let mut data = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(MAX_FAVICON_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| Failure::Unreachable)?;
    Ok(data)
}

fn failure(error: &ureq::Error) -> Failure {
    use std::io::ErrorKind::{HostUnreachable, NetworkDown, NetworkUnreachable};
    match error {
        ureq::Error::StatusCode(_)
        | ureq::Error::RedirectFailed
        | ureq::Error::TooManyRedirects => Failure::NotFound,
        ureq::Error::HostNotFound => Failure::Offline,
        ureq::Error::Io(error)
            if matches!(
                error.kind(),
                HostUnreachable | NetworkDown | NetworkUnreachable
            ) =>
        {
            Failure::Offline
        }
        _ => Failure::Unreachable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nold";
    const NEW_PNG: &[u8] = b"\x89PNG\r\n\x1a\nnew";

    fn request(name: &str) -> FaviconRequest {
        let dir = std::env::temp_dir().join(format!("svm-favicon-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        FaviconRequest::new("example.com".into(), dir)
    }

    fn age(request: &FaviconRequest, extension: &str, age: Duration) {
        let file = std::fs::File::options()
            .write(true)
            .open(request.path(extension))
            .unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
    }

    #[test]
    fn an_old_icon_is_shown_while_a_new_one_is_wanted() {
        let request = request("refresh");
        let first = request.cached();
        assert!(first.data.is_none() && first.needs_download);

        // The first address has no icon, the second one does.
        let mut asked = Vec::new();
        let icon = request.download_with(|url| {
            asked.push(url.to_string());
            match asked.len() {
                1 => Err(Failure::NotFound),
                _ => Ok(PNG.to_vec()),
            }
        });
        assert_eq!(icon.as_deref(), Some(PNG));
        assert_eq!(
            asked,
            [
                "https://example.com/favicon.ico",
                "https://example.com/favicon.png"
            ]
        );
        let cached = request.cached();
        assert!(cached.data.as_deref() == Some(PNG) && !cached.needs_download);

        age(&request, "bin", ICON_LIFETIME);
        let old = request.cached();
        assert!(old.data.as_deref() == Some(PNG) && old.needs_download);
        // A failed refresh keeps the icon and is not repeated at once.
        assert!(request
            .download_with(|_| Err(Failure::Unreachable))
            .is_none());
        let kept = request.cached();
        assert!(kept.data.as_deref() == Some(PNG) && !kept.needs_download);

        age(&request, "miss", RETRY_MISSING);
        assert!(request.cached().needs_download);
        request.download_with(|_| Ok(NEW_PNG.to_vec()));
        let new = request.cached();
        assert!(new.data.as_deref() == Some(NEW_PNG) && !new.needs_download);
        assert!(!request.path("miss").exists() && !request.path("tmp").exists());
        let _ = std::fs::remove_dir_all(&request.cache_dir);
    }

    #[test]
    fn failures_are_remembered_and_unreachable_sites_asked_once() {
        for (failure, requests, wait) in [
            (Failure::NotFound, PATHS.len(), RETRY_MISSING),
            (Failure::Unreachable, 1, RETRY_MISSING),
            (Failure::Offline, 1, RETRY_OFFLINE),
        ] {
            let request = request("failures");
            let mut asked = 0;
            let icon = request.download_with(|_| {
                asked += 1;
                Err(failure)
            });
            assert_eq!((icon, asked), (None, requests), "{failure:?}");
            assert_eq!(request.cached(), CachedFavicon::default(), "{failure:?}");
            age(&request, "miss", wait - Duration::from_secs(60));
            assert!(!request.cached().needs_download, "{failure:?}");
            age(&request, "miss", wait);
            assert!(request.cached().needs_download, "{failure:?}");
            let _ = std::fs::remove_dir_all(&request.cache_dir);
        }
    }

    #[test]
    fn pages_that_are_not_images_count_as_missing() {
        let request = request("not-image");
        assert!(request.download_with(|_| Ok(b"<html>".to_vec())).is_none());
        assert!(!request.path("bin").exists() && request.failed_recently());
        let _ = std::fs::remove_dir_all(&request.cache_dir);
    }
}
