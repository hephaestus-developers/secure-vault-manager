//! Máy chủ cầu nối trình duyệt (`BridgeServer`): quản lý phiên kết nối trình duyệt,
//! lắng nghe kết nối IPC socket cục bộ và cài đặt Native Messaging Host manifest.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use svm_crypto::generate_uuid_v4;
use svm_domain::{DomainError, JsonValue};
use svm_ipc::{read_frame, write_frame, LocalServer, StoppingConnections};

use crate::client::PairedClient;

/// Tên Named Pipe IPC trên Windows (cô lập theo tên người dùng hiện tại).
pub fn resolve_windows_pipe_name() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "default".to_string());
    let sanitized: String = user
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    format!(r"\\.\pipe\hephaestus-svm-bridge-{sanitized}")
}

/// Các địa chỉ bridge thử lần lượt; native host tìm theo cùng thứ tự.
fn bridge_addresses() -> Vec<String> {
    #[cfg(windows)]
    {
        vec![resolve_windows_pipe_name()]
    }
    #[cfg(not(windows))]
    {
        let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let mut addresses = Vec::new();
        addresses.extend(env("XDG_RUNTIME_DIR").map(|dir| format!("{dir}/svm/bridge.sock")));
        addresses.extend(env("HOME").map(|dir| format!("{dir}/.svm/bridge.sock")));
        // Dùng thư mục theo USER trong tmp để tránh xung đột quyền giữa các user
        let user = env("USER")
            .or_else(|| env("LOGNAME"))
            .unwrap_or_else(|| "user".to_string());
        addresses.push(format!("/tmp/hephaestus-svm-data-{user}/bridge.sock"));
        addresses
    }
}

/// Chỉ native host được nói chuyện với bridge. Đây là lớp chặn thêm: chương trình khác
/// vẫn có thể tự chạy native host, nên so đường dẫn cũng không an toàn hơn so tên.
fn is_native_host(program: &str) -> bool {
    program.trim_end_matches(".exe") == "svm-native-host"
}

/// Dò tìm đường dẫn binary thực thi của `svm-native-host`.
pub fn detect_native_host_binary() -> PathBuf {
    let bin_name = if cfg!(windows) {
        "svm-native-host.exe"
    } else {
        "svm-native-host"
    };

    // 1. Kiểm tra cùng thư mục với tiến trình hiện hành
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join(bin_name);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    // 2. Kiểm tra thư mục build của Cargo (khi chạy từ thư mục gốc mã nguồn)
    for rel_dir in &["target/debug", "target/release"] {
        let p = PathBuf::from(rel_dir).join(bin_name);
        if p.exists() {
            if let Ok(abs) = fs::canonicalize(&p) {
                return abs;
            }
            return p;
        }
    }
    #[cfg(windows)]
    {
        if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
            let p = PathBuf::from(local_app)
                .join("Hephaestus")
                .join("SecureVaultManager")
                .join(bin_name);
            if p.exists() {
                return p;
            }
        }
        return PathBuf::from(bin_name);
    }
    #[cfg(not(windows))]
    {
        // 3. ~/.local/bin
        if let Ok(home) = std::env::var("HOME") {
            let p = PathBuf::from(home).join(".local/bin").join(bin_name);
            if p.exists() {
                return p;
            }
        }
        // 4. macOS app bundle hoặc /usr/local/bin / /usr/bin
        #[cfg(target_os = "macos")]
        {
            let p_app = PathBuf::from(
                "/Applications/Secure Vault Manager.app/Contents/MacOS/svm-native-host",
            );
            if p_app.exists() {
                return p_app;
            }
        }
        let p_usr_local = PathBuf::from("/usr/local/bin").join(bin_name);
        if p_usr_local.exists() {
            return p_usr_local;
        }
        PathBuf::from("/usr/bin").join(bin_name)
    }
}

/// Máy chủ cầu nối tiếp nhận và điều phối các yêu cầu từ Browser Extension.
pub struct BridgeServer {
    server: LocalServer,
    data_dir: String,
    clients: Vec<PairedClient>,
}

impl BridgeServer {
    /// Khởi tạo một `BridgeServer` mới gắn với thư mục dữ liệu.
    pub fn new(data_dir: impl Into<String>) -> Self {
        let dir = data_dir.into();
        let mut s = Self {
            server: LocalServer::default(),
            data_dir: dir,
            clients: Vec::new(),
        };
        s.load_clients();
        s
    }

    /// Khởi tạo `BridgeServer` với thư mục dữ liệu mặc định.
    pub fn with_default_dir() -> Self {
        Self::new("")
    }

    /// Khởi động socket listener và xử lý các yêu cầu qua `handler`.
    pub fn start<F>(&mut self, handler: F)
    where
        F: Fn(&str) -> String + Send + Sync + 'static,
    {
        if self.server.is_running() {
            return;
        }
        let handler = Arc::new(handler);
        for address in bridge_addresses() {
            let handler = Arc::clone(&handler);
            let started = self.server.start(&address, move |stream, peer| {
                if !is_native_host(&peer.name) {
                    return;
                }
                while let Ok(request) = read_frame(stream) {
                    if write_frame(stream, &handler(&request)).is_err() {
                        break;
                    }
                }
            });
            if started.is_ok() {
                break;
            }
        }
    }

    /// Dừng lắng nghe socket và đóng các kết nối.
    pub fn stop(&mut self) {
        self.begin_stop().wait();
    }

    /// Ngừng nhận kết nối mới và yêu cầu đóng các kết nối hiện có mà không chờ chúng.
    pub fn begin_stop(&mut self) -> StoppingConnections {
        self.server.begin_stop()
    }

    /// Ghi nhận hoặc cập nhật phiên trình duyệt đang hoạt động (Active Session).
    /// Trả về `(PairedClient, bool)` trong đó `bool` là true nếu đây là client mới hoặc vừa được kích hoạt lại.
    pub fn record_active_session(&mut self, browser: &str, version: &str) -> (PairedClient, bool) {
        let b = if browser.trim().is_empty() {
            "Google Chrome"
        } else {
            browser.trim()
        };
        let v = if version.trim().is_empty() {
            "v1.0.0"
        } else {
            version.trim()
        };

        if let Some(client) = self.clients.iter_mut().find(|c| c.browser == b) {
            client.version = v.to_string();
            client.last_used = "Vừa mới xong".to_string();
            let updated = client.clone();
            self.save_clients();
            return (updated, false);
        }

        let client = PairedClient {
            id: format!("ext-{}", generate_uuid_v4()),
            browser: b.to_string(),
            version: v.to_string(),
            last_used: "Vừa mới xong".to_string(),
        };
        self.clients.push(client.clone());
        self.save_clients();
        (client, true)
    }

    /// Đường dẫn tệp lưu trữ danh sách client `bridge_clients.json`.
    fn clients_file_path(&self) -> PathBuf {
        let base = if self.data_dir.trim().is_empty() {
            svm_storage::resolve_default_data_dir()
        } else {
            self.data_dir.clone()
        };
        let _ = fs::create_dir_all(&base);
        PathBuf::from(base).join("bridge_clients.json")
    }

    /// Tải danh sách client đã lưu từ đĩa.
    pub fn load_clients(&mut self) {
        let path = self.clients_file_path();
        if !path.exists() {
            self.clients = Vec::new();
            return;
        }
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(json) = JsonValue::parse(&content) {
                if let Some(arr) = json.as_array() {
                    let mut loaded = Vec::new();
                    for val in arr {
                        if let Some(client) = PairedClient::from_json(val) {
                            loaded.push(client);
                        }
                    }
                    self.clients = loaded;
                    return;
                }
            }
        }
        self.clients = Vec::new();
    }

    /// Ghi danh sách client hiện tại vào đĩa.
    pub fn save_clients(&self) {
        let path = self.clients_file_path();
        let mut arr = JsonValue::new_array();
        for c in &self.clients {
            arr.push(c.to_json());
        }
        let _ = svm_storage::atomic_write_private_file(&path, arr.to_json_string().as_bytes());
    }

    /// Trả về danh sách client dưới dạng chuỗi JSON `[]`.
    pub fn list_clients_json(&self) -> String {
        let mut arr = JsonValue::new_array();
        for c in &self.clients {
            arr.push(c.to_json());
        }
        arr.to_json_string()
    }

    /// Trả về tham chiếu danh sách các trình duyệt đã kết nối.
    pub fn clients(&self) -> &[PairedClient] {
        &self.clients
    }

    /// ID được phép kết nối: bản trên cửa hàng, và bản người dùng tự nạp từ thư mục build.
    ///
    /// Tên của extension không chứng minh được gì: ai cũng đăng được một extension trùng
    /// tên lên cửa hàng.
    fn detect_chrome_extension_origins(&self, home: &str) -> Vec<String> {
        let mut ids = vec![crate::external_installer::STORE_CHROME_EXTENSION_ID.to_string()];

        let mut candidate_prefs = vec![
            format!("{home}/.config/google-chrome/Default/Preferences"),
            format!("{home}/.config/google-chrome/Profile 1/Preferences"),
            format!("{home}/.config/google-chrome/Profile 2/Preferences"),
            format!("{home}/.config/chromium/Default/Preferences"),
            format!("{home}/.config/BraveSoftware/Brave-Browser/Default/Preferences"),
            format!("{home}/.config/microsoft-edge/Default/Preferences"),
            format!("{home}/.var/app/com.google.Chrome/config/google-chrome/Default/Preferences"),
            format!("{home}/.var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser/Default/Preferences"),
            format!("{home}/snap/chromium/current/.config/chromium/Default/Preferences"),
            format!("{home}/Library/Application Support/Google/Chrome/Default/Preferences"),
            format!("{home}/Library/Application Support/Google/Chrome/Profile 1/Preferences"),
            format!("{home}/Library/Application Support/Chromium/Default/Preferences"),
            format!("{home}/Library/Application Support/BraveSoftware/Brave-Browser/Default/Preferences"),
            format!("{home}/Library/Application Support/Microsoft Edge/Default/Preferences"),
        ];

        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            for rel in [
                r"Google\Chrome\User Data\Default\Preferences",
                r"Google\Chrome\User Data\Profile 1\Preferences",
                r"Google\Chrome\User Data\Profile 2\Preferences",
                r"Microsoft\Edge\User Data\Default\Preferences",
                r"Microsoft\Edge\User Data\Profile 1\Preferences",
                r"BraveSoftware\Brave-Browser\User Data\Default\Preferences",
                r"Chromium\User Data\Default\Preferences",
            ] {
                candidate_prefs.push(format!("{local_app_data}\\{rel}"));
            }
        }

        for pref_file in &candidate_prefs {
            if let Ok(content) = fs::read_to_string(pref_file) {
                if let Ok(json) = JsonValue::parse(&content) {
                    if let Some(ext_settings) =
                        json.get("extensions").and_then(|e| e.get("settings"))
                    {
                        if let Some(obj) = ext_settings.as_object() {
                            for (ext_id, val) in obj {
                                if is_unpacked_build(val)
                                    && ext_id.len() == 32
                                    && ext_id.chars().all(|c| c.is_ascii_lowercase())
                                    && !ids.contains(ext_id)
                                {
                                    ids.push(ext_id.clone());
                                }
                            }
                        }
                    }
                }
            }
        }

        ids.into_iter()
            .map(|id| format!("chrome-extension://{id}/"))
            .collect()
    }

    /// Cài đặt tệp cấu hình Native Messaging Host manifest vào thư mục cấu hình trình duyệt người dùng.
    pub fn install_manifests(&self, data_dir: &str) -> Result<Vec<String>, DomainError> {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_else(|_| "/tmp".to_string());
        let mut installed_paths = self.install_manifests_in(&home, data_dir)?;

        #[cfg(windows)]
        {
            let dir =
                Path::new(&self.manifest_fallback_base(data_dir)).join("native-messaging-hosts");
            register_windows_native_host(
                &dir.join("io.hephaestus.secure_vault_manager.json")
                    .to_string_lossy(),
                &dir.join("io.hephaestus.secure_vault_manager.firefox.json")
                    .to_string_lossy(),
            );
        }

        // Tự động cấu hình External Extensions cho các trình duyệt Chromium
        if let Ok(mut ext_paths) =
            crate::external_installer::ExternalExtensionInstaller::install_external_extensions()
        {
            installed_paths.append(&mut ext_paths);
        }
        Ok(installed_paths)
    }

    fn manifest_fallback_base(&self, data_dir: &str) -> String {
        if !data_dir.trim().is_empty() {
            data_dir.to_string()
        } else if !self.data_dir.trim().is_empty() {
            self.data_dir.clone()
        } else {
            svm_storage::resolve_default_data_dir()
        }
    }

    /// Ghi các tệp manifest bên dưới `home` và `data_dir` (không đụng tới registry hay thư mục khác).
    fn install_manifests_in(&self, home: &str, data_dir: &str) -> Result<Vec<String>, DomainError> {
        let host_bin = detect_native_host_binary();
        let host_bin_str = host_bin.to_string_lossy().to_string();

        let mut installed_paths = Vec::new();

        let candidate_dirs = [
            // Linux Chromium-family
            format!("{home}/.config/google-chrome/NativeMessagingHosts"),
            format!("{home}/.config/chromium/NativeMessagingHosts"),
            format!("{home}/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts"),
            format!("{home}/.config/microsoft-edge/NativeMessagingHosts"),
            // Linux Firefox
            format!("{home}/.mozilla/native-messaging-hosts"),
            // macOS Chromium-family & Firefox
            format!("{home}/Library/Application Support/Google/Chrome/NativeMessagingHosts"),
            format!("{home}/Library/Application Support/Chromium/NativeMessagingHosts"),
            format!("{home}/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts"),
            format!("{home}/Library/Application Support/Microsoft Edge/NativeMessagingHosts"),
            format!("{home}/Library/Application Support/Mozilla/NativeMessagingHosts"),
        ];

        let manifest_name = "io.hephaestus.secure_vault_manager.json";

        // Manifest cho các trình duyệt Chromium (Chrome, Brave, Edge, Chromium)
        let mut chrome_manifest = JsonValue::new_object();
        chrome_manifest.insert(
            "name",
            JsonValue::String("io.hephaestus.secure_vault_manager".to_string()),
        );
        chrome_manifest.insert(
            "description",
            JsonValue::String("Secure Vault Manager Native Messaging Host".to_string()),
        );
        chrome_manifest.insert("path", JsonValue::String(host_bin_str.clone()));
        chrome_manifest.insert("type", JsonValue::String("stdio".to_string()));
        let detected_origins = self.detect_chrome_extension_origins(home);
        let mut origins = JsonValue::new_array();
        for orig in detected_origins {
            origins.push(JsonValue::String(orig));
        }
        chrome_manifest.insert("allowed_origins", origins);
        let chrome_json = chrome_manifest.to_json_string();

        // Manifest cho Mozilla Firefox
        let mut firefox_manifest = JsonValue::new_object();
        firefox_manifest.insert(
            "name",
            JsonValue::String("io.hephaestus.secure_vault_manager".to_string()),
        );
        firefox_manifest.insert(
            "description",
            JsonValue::String("Secure Vault Manager Native Messaging Host".to_string()),
        );
        firefox_manifest.insert("path", JsonValue::String(host_bin_str));
        firefox_manifest.insert("type", JsonValue::String("stdio".to_string()));
        let mut extensions = JsonValue::new_array();
        extensions.push(JsonValue::String(
            "secure-vault-manager-extension@hephaestus.dev".to_string(),
        ));
        firefox_manifest.insert("allowed_extensions", extensions);
        let firefox_json = firefox_manifest.to_json_string();

        for dir_str in &candidate_dirs {
            let p = Path::new(dir_str);
            if let Some(parent) = p.parent() {
                if parent.exists() && fs::create_dir_all(p).is_ok() {
                    let manifest_file = p.join(manifest_name);
                    let content = if dir_str.contains("Mozilla") || dir_str.contains("mozilla") {
                        &firefox_json
                    } else {
                        &chrome_json
                    };
                    if fs::write(&manifest_file, content.as_bytes()).is_ok() {
                        installed_paths.push(manifest_file.to_string_lossy().to_string());
                    }
                }
            }
        }

        // Luôn ghi thêm vào thư mục dữ liệu cục bộ làm dự phòng
        let fallback_base = self.manifest_fallback_base(data_dir);
        let fallback_dir = Path::new(&fallback_base).join("native-messaging-hosts");
        let _ = fs::create_dir_all(&fallback_dir);
        let fallback_file = fallback_dir.join(manifest_name);
        let _ = fs::write(&fallback_file, chrome_json.as_bytes());
        installed_paths.push(fallback_file.to_string_lossy().to_string());

        #[cfg(windows)]
        {
            let firefox_file = fallback_dir.join("io.hephaestus.secure_vault_manager.firefox.json");
            let _ = fs::write(&firefox_file, firefox_json.as_bytes());
            installed_paths.push(firefox_file.to_string_lossy().to_string());
        }

        Ok(installed_paths)
    }
}

impl Default for BridgeServer {
    fn default() -> Self {
        Self::with_default_dir()
    }
}

impl Drop for BridgeServer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
fn register_windows_native_host(chrome_manifest_path: &str, firefox_manifest_path: &str) {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_WRITE, REG_SZ,
    };

    let entries = [
        (
            r"Software\Google\Chrome\NativeMessagingHosts\io.hephaestus.secure_vault_manager",
            chrome_manifest_path,
        ),
        (
            r"Software\Chromium\NativeMessagingHosts\io.hephaestus.secure_vault_manager",
            chrome_manifest_path,
        ),
        (
            r"Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\io.hephaestus.secure_vault_manager",
            chrome_manifest_path,
        ),
        (
            r"Software\Microsoft\Edge\NativeMessagingHosts\io.hephaestus.secure_vault_manager",
            chrome_manifest_path,
        ),
        (
            r"Software\Mozilla\NativeMessagingHosts\io.hephaestus.secure_vault_manager",
            firefox_manifest_path,
        ),
    ];

    for (subkey, path_str) in entries {
        let subkey_w: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
        let val_w: Vec<u16> = path_str.encode_utf16().chain(std::iter::once(0)).collect();
        let mut hkey = 0 as _;
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                core::ptr::null(),
                0,
                KEY_WRITE,
                core::ptr::null(),
                &mut hkey,
                core::ptr::null_mut(),
            )
        };
        if rc == ERROR_SUCCESS && !hkey.is_null() {
            let byte_len = (val_w.len() * 2) as u32;
            unsafe {
                RegSetValueExW(
                    hkey,
                    core::ptr::null(),
                    0,
                    REG_SZ,
                    val_w.as_ptr() as *const u8,
                    byte_len,
                );
                RegCloseKey(hkey);
            }
        }
    }
}

/// Extension trong `Preferences` của Chromium do người dùng tự nạp ("Load unpacked") từ
/// thư mục build của dự án này.
fn is_unpacked_build(extension: &JsonValue) -> bool {
    /// `Manifest::Location::kUnpacked` của Chromium.
    const UNPACKED: i64 = 4;
    let path = extension
        .get_str_or("path", "")
        .to_lowercase()
        .replace('\\', "/");
    extension.get_i64_or("location", 0) == UNPACKED
        && (path.contains("secure-vault-manager")
            || path.trim_end_matches('/').ends_with("dist/chrome"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_store_extension_and_unpacked_builds_may_connect() {
        let home = std::env::temp_dir().join(format!("svm_origins_{}", generate_uuid_v4()));
        let profile = home.join(".config/google-chrome/Default");
        fs::create_dir_all(&profile).unwrap();
        let id = |c: &str| c.repeat(32);
        let entry = |id: String, location: u8, path: &str| {
            format!(
                r#""{id}":{{"location":{location},"path":"{path}","manifest":{{"name":"Secure Vault Manager"}}}}"#
            )
        };
        let settings = [
            entry(id("a"), 4, "/src/app/extension/dist/chrome"),
            entry(id("b"), 1, "bbbb/1.0_0"),
            entry(id("c"), 1, "secure-vault-manager/dist/chrome"),
            entry(id("d"), 4, "/home/me/other"),
        ]
        .join(",");
        fs::write(
            profile.join("Preferences"),
            format!(r#"{{"extensions":{{"settings":{{{settings}}}}}}}"#),
        )
        .unwrap();
        let server = BridgeServer::new(home.to_string_lossy().to_string());
        assert_eq!(
            server.detect_chrome_extension_origins(&home.to_string_lossy()),
            [
                format!(
                    "chrome-extension://{}/",
                    crate::external_installer::STORE_CHROME_EXTENSION_ID
                ),
                format!("chrome-extension://{}/", id("a")),
            ]
        );
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn test_install_manifests_stays_inside_given_home() {
        let root = std::env::temp_dir().join(format!("svm_manifest_{}", generate_uuid_v4()));
        let home = root.join("home");
        let data = root.join("data");
        fs::create_dir_all(home.join(".config/google-chrome")).unwrap();
        fs::create_dir_all(home.join(".mozilla")).unwrap();

        let server = BridgeServer::new(data.to_string_lossy().to_string());
        let paths = server
            .install_manifests_in(&home.to_string_lossy(), &data.to_string_lossy())
            .unwrap();
        assert!(paths.len() >= 3);
        for p in &paths {
            assert!(
                Path::new(p).starts_with(&root),
                "wrote outside sandbox: {p}"
            );
        }
        let _ = fs::remove_dir_all(&root);
    }
}
