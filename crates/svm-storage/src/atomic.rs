//! Tiện ích ghi tệp nguyên tử (`.tmp` -> `rename`) với phân quyền bảo mật (`0o700`/`0o600`)
//! và phân giải thư mục dữ liệu hệ điều hành.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use svm_domain::DomainError;

/// Xác định thư mục dữ liệu mặc định của người dùng trên hệ điều hành.
pub fn resolve_default_data_dir() -> String {
    if let Ok(env_dir) = std::env::var("SVM_DATA_DIR") {
        if !env_dir.trim().is_empty() {
            return env_dir;
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                return format!("{appdata}\\Hephaestus\\SecureVaultManager");
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            if !profile.trim().is_empty() {
                return format!("{profile}\\AppData\\Roaming\\Hephaestus\\SecureVaultManager");
            }
        }
        return std::env::temp_dir()
            .join("hephaestus-svm-data")
            .to_string_lossy()
            .to_string();
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return format!("{home}/Library/Application Support/Hephaestus/SecureVaultManager");
            }
        }
        return "/tmp/hephaestus-svm-data".to_string();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return format!("{xdg}/hephaestus/secure-vault-manager");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return format!("{home}/.local/share/hephaestus/secure-vault-manager");
            }
        }
        "/tmp/hephaestus-svm-data".to_string()
    }
}

/// Đảm bảo thư mục tồn tại với quyền `0o700` trên Unix.
pub fn ensure_secure_dir(dir: &Path) -> Result<(), DomainError> {
    fs::create_dir_all(dir).map_err(|e| DomainError::Io(e.to_string()))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Tạo tệp tạm quyền `0o600` cùng thư mục với `path`.
pub(crate) fn create_private_temp(path: &Path) -> Result<(PathBuf, fs::File), DomainError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut rand_buf = [0u8; 8];
    svm_crypto::random_bytes(&mut rand_buf);
    let filename = path.file_name().and_then(|f| f.to_str()).unwrap_or("vault");
    let tmp_path = parent.join(format!(
        ".{filename}.tmp.{}.{}",
        std::process::id(),
        svm_crypto::hex_encode(&rand_buf)
    ));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let file = opts
        .open(&tmp_path)
        .map_err(|e| DomainError::Io(e.to_string()))?;
    Ok((tmp_path, file))
}

/// Ghi nguyên tử vào thư mục dữ liệu riêng của ứng dụng (siết quyền thư mục về `0o700`).
pub fn atomic_write_private_file(path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
    ensure_secure_dir(path.parent().unwrap_or_else(|| Path::new(".")))?;
    atomic_write_file(path, bytes)
}

/// Ghi nguyên tử (Atomic Write) qua tệp tạm quyền `0o600`, xả xuống đĩa (sync_all) rồi đổi tên.
/// Không thay đổi quyền của thư mục chứa tệp vì đó có thể là thư mục do người dùng chọn.
pub fn atomic_write_file(path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
    use std::io::Write;

    let (tmp_path, mut file) = create_private_temp(path)?;
    let res = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = res {
        let _ = fs::remove_file(&tmp_path);
        return Err(DomainError::Io(e.to_string()));
    }

    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(DomainError::Io(format!(
            "Không thể đổi tên tệp tạm {tmp_path:?} sang {path:?}: {e}"
        )));
    }

    Ok(())
}
