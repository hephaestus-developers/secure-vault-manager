//! Khóa tệp `vault.lock`: tại một thời điểm chỉ một tiến trình được ghi `vault.svm`.
//!
//! Mỗi lần lưu ghi lại toàn bộ kho từ bản trong RAM, nên hai tiến trình cùng mở kho để
//! ghi (ứng dụng Desktop và `svm-cli`) sẽ xóa thay đổi của nhau. Khóa do hệ điều hành
//! giữ và tự nhả khi tiến trình kết thúc, kể cả khi bị tắt đột ngột; tệp được để lại.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use svm_domain::DomainError;

use crate::atomic::ensure_secure_dir;

/// Tên tệp khóa trong thư mục dữ liệu.
pub const LOCK_FILE_NAME: &str = "vault.lock";

/// Quyền ghi độc quyền vào một thư mục dữ liệu, nhả khi bị hủy.
#[derive(Debug)]
pub struct VaultLock {
    _file: File,
}

impl VaultLock {
    /// Xin quyền ghi thư mục `base`, chờ tối đa `wait`. `None` nếu tiến trình khác đang giữ.
    pub fn acquire(base: &Path, wait: Duration) -> Result<Option<Self>, DomainError> {
        ensure_secure_dir(base)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(base.join(LOCK_FILE_NAME))
            .map_err(|e| DomainError::Io(format!("Cannot open the vault lock file: {e}")))?;
        let deadline = Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(Self { _file: file })),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(TryLockError::WouldBlock) => return Ok(None),
                // Hệ thống tệp không hỗ trợ khóa (một số ổ mạng): vẫn cho dùng kho như trước.
                Err(TryLockError::Error(e)) if e.kind() == std::io::ErrorKind::Unsupported => {
                    return Ok(Some(Self { _file: file }));
                }
                Err(TryLockError::Error(e)) => {
                    return Err(DomainError::Io(format!("Cannot lock the vault: {e}")));
                }
            }
        }
    }
}
