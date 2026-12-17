//! OS integration the toolkit does not provide: launch at login, session
//! lock / sleep notifications, and detection of installed browsers.

use std::path::{Path, PathBuf};

use futures::channel::mpsc::{unbounded, UnboundedReceiver};

// ── Launch at login ────────────────────────────────────────────────────

/// Registers (or removes) the app to start minimized at login.
pub fn set_launch_on_startup(enable: bool) -> std::io::Result<()> {
    let exe = resolve_startup_exe()?;
    imp::set_launch_on_startup(enable, &exe)
}

fn resolve_startup_exe() -> std::io::Result<String> {
    #[cfg(target_os = "linux")]
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let p = PathBuf::from(&appimage);
        if !appimage.is_empty() && p.is_file() {
            return Ok(p.to_string_lossy().into_owned());
        }
    }

    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy().into_owned();
    #[cfg(windows)]
    if let Some(stripped) = exe_str.strip_prefix(r"\\?\") {
        return Ok(stripped.to_string());
    }
    Ok(exe_str)
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;

    fn autostart_file() -> PathBuf {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        config.join("autostart/secure-vault-manager.desktop")
    }

    pub fn set_launch_on_startup(enable: bool, exe: &str) -> std::io::Result<()> {
        let path = autostart_file();
        if !enable {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            };
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(
            &path,
            format!(
                "[Desktop Entry]\nType=Application\nName=Secure Vault Manager\n\
                 Comment=Zero-Knowledge Password & Secret Manager\n\
                 Exec=\"{exe}\" --minimized\nTerminal=false\n\
                 X-GNOME-Autostart-enabled=true\n"
            ),
        )
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    pub fn set_launch_on_startup(enable: bool, exe: &str) -> std::io::Result<()> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let path = home.join("Library/LaunchAgents/io.hephaestus.secure-vault-manager.plist");
        if !enable {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            };
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(
            &path,
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\"><dict>\n\
                 <key>Label</key><string>io.hephaestus.secure-vault-manager</string>\n\
                 <key>ProgramArguments</key><array><string>{exe}</string>\
                 <string>--minimized</string></array>\n\
                 <key>RunAtLoad</key><true/>\n</dict></plist>\n"
            ),
        )
    }
}

#[cfg(windows)]
mod imp {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    pub fn set_launch_on_startup(enable: bool, exe: &str) -> std::io::Result<()> {
        let mut cmd = Command::new("reg");
        cmd.creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if enable {
            let status = cmd
                .args([
                    "add",
                    RUN_KEY,
                    "/v",
                    "SecureVaultManager",
                    "/t",
                    "REG_SZ",
                    "/f",
                    "/d",
                ])
                .arg(format!("\"{exe}\" --minimized"))
                .status()?;
            if !status.success() {
                return Err(std::io::Error::other(format!(
                    "reg add exited with status {status}"
                )));
            }
            Ok(())
        } else {
            // `reg delete` trả về mã lỗi 1 nếu value chưa tồn tại; bỏ qua trường hợp này.
            let _ = cmd
                .args(["delete", RUN_KEY, "/v", "SecureVaultManager", "/f"])
                .status()?;
            Ok(())
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    pub fn set_launch_on_startup(_enable: bool, _exe: &str) -> std::io::Result<()> {
        Ok(())
    }
}

// ── Sleep / session lock ───────────────────────────────────────────────

/// Yields once each time the system is about to sleep or the session
/// locks. Runs until the process exits.
///
/// Linux watches logind on the system bus (through `gdbus monitor`);
/// macOS polls the screen-lock flag. Elsewhere it never yields.
pub fn session_lock_events() -> UnboundedReceiver<()> {
    let (tx, rx) = unbounded();
    #[cfg(target_os = "linux")]
    std::thread::Builder::new()
        .name("svm-sleep-monitor".into())
        .spawn(move || {
            use std::io::{BufRead, BufReader};
            use std::process::{Command, Stdio};
            let Ok(mut child) = Command::new("gdbus")
                .args(["monitor", "--system", "--dest", "org.freedesktop.login1"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            else {
                return;
            };
            let Some(stdout) = child.stdout.take() else {
                return;
            };
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if (line.contains("PrepareForSleep (true") || line.contains(".Lock ()"))
                    && tx.unbounded_send(()).is_err()
                {
                    break;
                }
            }
            let _ = child.kill();
        })
        .ok();
    #[cfg(target_os = "macos")]
    std::thread::Builder::new()
        .name("svm-sleep-monitor".into())
        .spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let Ok(out) = std::process::Command::new("/usr/sbin/ioreg")
                .args(["-n", "Root", "-d1", "-k", "CGSSessionScreenIsLocked"])
                .output()
            else {
                continue;
            };
            let out = String::from_utf8_lossy(&out.stdout);
            if (out.contains("CGSSessionScreenIsLocked\" = Yes")
                || out.contains("CGSSessionScreenIsLocked = 1"))
                && tx.unbounded_send(()).is_err()
            {
                break;
            }
        })
        .ok();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    drop(tx);
    rx
}

// ── Browsers ───────────────────────────────────────────────────────────

pub struct BrowserInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub store_url: &'static str,
    pub supported: bool,
    binaries: &'static [&'static str],
    desktop_files: &'static [&'static str],
    windows_paths: &'static [&'static str],
    windows_app_paths: &'static [&'static str],
    macos_apps: &'static [&'static str],
}

const CHROME_STORE: &str =
    "https://chromewebstore.google.com/detail/secure-vault-manager/jfgmpgpijiloaglplchmjomeboglioec";

/// Browsers the settings page knows about.
pub const BROWSERS: &[BrowserInfo] = &[
    BrowserInfo {
        id: "chrome",
        name: "Google Chrome",
        description: "Popular Chromium browser - Two-way unlock & Autofill supported",
        icon: "browser_chrome",
        store_url: CHROME_STORE,
        supported: true,
        binaries: &["google-chrome-stable", "google-chrome", "chrome"],
        desktop_files: &["google-chrome.desktop", "com.google.Chrome.desktop"],
        windows_paths: &[r"Google\Chrome\Application\chrome.exe"],
        windows_app_paths: &["chrome.exe"],
        macos_apps: &["Google Chrome.app"],
    },
    BrowserInfo {
        id: "firefox",
        name: "Mozilla Firefox",
        description: "Open-source privacy browser - Autofill & synchronized unlock",
        icon: "browser_firefox",
        store_url: "https://addons.mozilla.org/en-US/firefox/addon/secure-vault-manager-extension/",
        supported: true,
        binaries: &["firefox", "firefox-esr"],
        desktop_files: &[
            "firefox.desktop",
            "firefox-esr.desktop",
            "org.mozilla.firefox.desktop",
        ],
        windows_paths: &[r"Mozilla Firefox\firefox.exe"],
        windows_app_paths: &["firefox.exe"],
        macos_apps: &["Firefox.app"],
    },
    BrowserInfo {
        id: "brave",
        name: "Brave Browser",
        description: "Privacy-focused browser - Full Chromium compatibility",
        icon: "browser_brave",
        store_url: CHROME_STORE,
        supported: true,
        binaries: &["brave-browser", "brave"],
        desktop_files: &["brave-browser.desktop", "com.brave.Browser.desktop"],
        windows_paths: &[r"BraveSoftware\Brave-Browser\Application\brave.exe"],
        windows_app_paths: &["brave.exe"],
        macos_apps: &["Brave Browser.app"],
    },
    BrowserInfo {
        id: "edge",
        name: "Microsoft Edge",
        description: "Modern cross-platform browser - Deep system integration",
        icon: "browser_edge",
        store_url: CHROME_STORE,
        supported: true,
        binaries: &["microsoft-edge", "microsoft-edge-stable", "msedge"],
        desktop_files: &["microsoft-edge.desktop", "com.microsoft.Edge.desktop"],
        windows_paths: &[r"Microsoft\Edge\Application\msedge.exe"],
        windows_app_paths: &["msedge.exe"],
        macos_apps: &["Microsoft Edge.app"],
    },
    BrowserInfo {
        id: "chromium",
        name: "Chromium",
        description: "Standard open-source browser platform",
        icon: "browser_chromium",
        store_url: CHROME_STORE,
        supported: true,
        binaries: &["chromium", "chromium-browser"],
        desktop_files: &[
            "chromium.desktop",
            "chromium-browser.desktop",
            "org.chromium.Chromium.desktop",
        ],
        windows_paths: &[r"Chromium\Application\chrome.exe"],
        windows_app_paths: &["chromium.exe"],
        macos_apps: &["Chromium.app"],
    },
    BrowserInfo {
        id: "opera",
        name: "Opera",
        description: "Feature-rich browser with integrated tools",
        icon: "category_all",
        store_url: "https://addons.opera.com/",
        supported: true,
        binaries: &["opera", "opera-stable"],
        desktop_files: &["opera.desktop", "com.opera.Opera.desktop"],
        windows_paths: &[
            r"Opera\opera.exe",
            r"Opera\launcher.exe",
            r"Programs\Opera\opera.exe",
            r"Programs\Opera\launcher.exe",
            r"Programs\Opera GX\opera.exe",
        ],
        windows_app_paths: &["opera.exe"],
        macos_apps: &["Opera.app"],
    },
    BrowserInfo {
        id: "vivaldi",
        name: "Vivaldi",
        description: "Highly customizable browser for power users",
        icon: "category_all",
        store_url: CHROME_STORE,
        supported: true,
        binaries: &["vivaldi", "vivaldi-stable"],
        desktop_files: &["vivaldi-stable.desktop", "com.vivaldi.Vivaldi.desktop"],
        windows_paths: &[r"Vivaldi\Application\vivaldi.exe"],
        windows_app_paths: &["vivaldi.exe"],
        macos_apps: &["Vivaldi.app"],
    },
    BrowserInfo {
        id: "epiphany",
        name: "GNOME Web (Epiphany)",
        description: "Default browser of the GNOME desktop environment",
        icon: "category_all",
        store_url: "",
        supported: false,
        binaries: &["epiphany", "epiphany-browser"],
        desktop_files: &["org.gnome.Epiphany.desktop"],
        windows_paths: &[],
        windows_app_paths: &[],
        macos_apps: &[],
    },
    BrowserInfo {
        id: "falkon",
        name: "Falkon",
        description: "Lightweight QtWebEngine-based web browser",
        icon: "category_all",
        store_url: "",
        supported: false,
        binaries: &["falkon"],
        desktop_files: &["org.kde.falkon.desktop"],
        windows_paths: &[r"Falkon\falkon.exe"],
        windows_app_paths: &["falkon.exe"],
        macos_apps: &["Falkon.app"],
    },
    BrowserInfo {
        id: "tor",
        name: "Tor Browser",
        description: "Privacy browser built to resist tracking",
        icon: "category_all",
        store_url: "",
        supported: false,
        binaries: &["tor-browser", "torbrowser-launcher"],
        desktop_files: &["torbrowser.desktop"],
        windows_paths: &[r"Tor Browser\Browser\firefox.exe"],
        windows_app_paths: &[],
        macos_apps: &["Tor Browser.app"],
    },
];

impl BrowserInfo {
    pub fn is_installed(&self) -> bool {
        self.binaries.iter().any(|bin| find_executable(bin))
            || desktop_dirs()
                .iter()
                .any(|dir| self.desktop_files.iter().any(|f| dir.join(f).exists()))
            || is_installed_windows(self.windows_paths, self.windows_app_paths)
            || is_installed_macos(self.macos_apps)
    }

    /// Whether one of the connected extension clients is this browser.
    pub fn is_connected(&self, clients: &[String]) -> bool {
        clients
            .iter()
            .any(|c| c.contains(self.id) || (self.id == "chrome" && c.contains("chromium")))
    }

    /// Checks whether the SVM browser extension is currently installed (and enabled)
    /// in any profile of this browser on disk.
    pub fn has_extension_installed(&self) -> bool {
        if self.id == "firefox" {
            return has_firefox_extension_installed();
        }
        let user_data_dirs = chromium_user_data_dirs(self.id);
        for dir in user_data_dirs {
            if !dir.exists() {
                continue;
            }
            let mut profile_dirs = vec![dir.clone()];
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        let name = entry.file_name();
                        let name = name.to_string_lossy();
                        if name == "Default"
                            || name.starts_with("Profile ")
                            || name == "Guest Profile"
                        {
                            profile_dirs.push(p);
                        }
                    }
                }
            }
            for profile_dir in &profile_dirs {
                if has_svm_in_chromium_prefs(&profile_dir.join("Preferences"))
                    || has_svm_in_chromium_prefs(&profile_dir.join("Secure Preferences"))
                    || has_svm_store_extension_dir(&profile_dir.join("Extensions"))
                {
                    return true;
                }
            }
        }
        false
    }
}

fn chromium_user_data_dirs(browser_id: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            let rel = match browser_id {
                "chrome" => Some(r"Google\Chrome\User Data"),
                "edge" => Some(r"Microsoft\Edge\User Data"),
                "brave" => Some(r"BraveSoftware\Brave-Browser\User Data"),
                "chromium" => Some(r"Chromium\User Data"),
                "vivaldi" => Some(r"Vivaldi\User Data"),
                _ => None,
            };
            if let Some(r) = rel {
                dirs.push(local.join(r));
            }
        }
        if browser_id == "opera" {
            if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
                dirs.push(roaming.join(r"Opera Software\Opera Stable"));
                dirs.push(roaming.join(r"Opera Software\Opera GX Stable"));
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            match browser_id {
                "chrome" => {
                    dirs.push(home.join(".config/google-chrome"));
                    dirs.push(home.join(".var/app/com.google.Chrome/config/google-chrome"));
                }
                "edge" => {
                    dirs.push(home.join(".config/microsoft-edge"));
                    dirs.push(home.join(".var/app/com.microsoft.Edge/config/microsoft-edge"));
                }
                "brave" => {
                    dirs.push(home.join(".config/BraveSoftware/Brave-Browser"));
                    dirs.push(
                        home.join(".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser"),
                    );
                }
                "chromium" => {
                    dirs.push(home.join(".config/chromium"));
                    dirs.push(home.join("snap/chromium/current/.config/chromium"));
                }
                "vivaldi" => dirs.push(home.join(".config/vivaldi")),
                "opera" => dirs.push(home.join(".config/opera")),
                _ => {}
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let app_support = home.join("Library/Application Support");
            let rel = match browser_id {
                "chrome" => Some("Google/Chrome"),
                "edge" => Some("Microsoft Edge"),
                "brave" => Some("BraveSoftware/Brave-Browser"),
                "chromium" => Some("Chromium"),
                "vivaldi" => Some("Vivaldi"),
                "opera" => Some("com.operasoftware.Opera"),
                _ => None,
            };
            if let Some(r) = rel {
                dirs.push(app_support.join(r));
            }
        }
    }
    dirs
}

fn has_svm_store_extension_dir(extensions_dir: &Path) -> bool {
    let ext_dir = extensions_dir.join("jfgmpgpijiloaglplchmjomeboglioec");
    let Ok(versions) = std::fs::read_dir(ext_dir) else {
        return false;
    };
    versions
        .flatten()
        .any(|v| v.path().join("manifest.json").is_file())
}

fn has_svm_in_chromium_prefs(pref_path: &Path) -> bool {
    let Ok(content) = std::fs::read_to_string(pref_path) else {
        return false;
    };
    let Ok(json) = svm_domain::JsonValue::parse(&content) else {
        return false;
    };
    let Some(obj) = json
        .get("extensions")
        .and_then(|e| e.get("settings"))
        .and_then(|s| s.as_object())
    else {
        return false;
    };

    const KNOWN_IDS: &[&str] = &[
        "jfgmpgpijiloaglplchmjomeboglioec",
        "nhkjlnifnoicniecninomjjckhnbkmem",
        "cblgnkccngfnmepkgkgljklmjgfkcfhd",
        "dkmcefgkjjfkhdlnodfkblffchgajhgn",
    ];

    for (ext_id, val) in obj {
        let path_str = val.get_str_or("path", "").to_lowercase();
        let name_str = val
            .get("manifest")
            .and_then(|m| m.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_lowercase();
        let matches = KNOWN_IDS.contains(&ext_id.as_str())
            || path_str.contains("secure-vault-manager")
            || path_str.contains("dist/chrome")
            || path_str.contains(r"dist\chrome")
            || name_str.contains("secure vault manager");
        if !matches {
            continue;
        }
        if val.get_bool_or("external_uninstall", false) {
            continue;
        }
        let state = val.get_i64_or("state", -1);
        if state == 0 {
            continue;
        }
        // Chấp nhận nếu `state == 1` (kể cả khi `manifest` nằm ở tệp Preferences/Secure Preferences kia)
        // hoặc có `manifest` / `path` hợp lệ và không bị tắt.
        if state == 1 || val.get("manifest").is_some() || !path_str.is_empty() {
            return true;
        }
    }
    false
}

fn has_firefox_extension_installed() -> bool {
    let mut profile_roots = Vec::new();
    #[cfg(windows)]
    if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
        profile_roots.push(roaming.join(r"Mozilla\Firefox\Profiles"));
    }
    #[cfg(target_os = "linux")]
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        profile_roots.push(home.join(".mozilla/firefox"));
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        profile_roots.push(home.join("Library/Application Support/Firefox/Profiles"));
    }

    for root in profile_roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let ext_json = entry.path().join("extensions.json");
            let Ok(content) = std::fs::read_to_string(&ext_json) else {
                continue;
            };
            let Ok(json) = svm_domain::JsonValue::parse(&content) else {
                continue;
            };
            if let Some(addons) = json.get("addons").and_then(|a| a.as_array()) {
                for addon in addons {
                    if addon.get_str_or("id", "") == "secure-vault-manager-extension@hephaestus.dev"
                        && addon.get_bool_or("active", false)
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[cfg(windows)]
fn is_installed_windows(rel_paths: &[&str], app_paths: &[&str]) -> bool {
    let base_dirs: Vec<PathBuf> = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
        "ProgramW6432",
    ]
    .iter()
    .filter_map(|var| std::env::var_os(var).map(PathBuf::from))
    .collect();

    if base_dirs
        .iter()
        .any(|base| rel_paths.iter().any(|rel| base.join(rel).is_file()))
    {
        return true;
    }

    if let Some(user_profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        let desktop_dir = user_profile.join("Desktop");
        if rel_paths.iter().any(|rel| desktop_dir.join(rel).is_file()) {
            return true;
        }
    }

    app_paths.iter().any(|exe| has_windows_app_path(exe))
}

#[cfg(not(windows))]
fn is_installed_windows(_rel_paths: &[&str], _app_paths: &[&str]) -> bool {
    false
}

#[cfg(windows)]
fn has_windows_app_path(exe_name: &str) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    for hive in ["HKLM", "HKCU"] {
        let key = format!(r"{hive}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe_name}");
        let Ok(out) = Command::new("reg")
            .args(["query", &key, "/ve"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            continue;
        };
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                if let Some((_, val)) = line.split_once("REG_SZ") {
                    let path_str = val.trim().trim_matches('"');
                    if !path_str.is_empty() && PathBuf::from(path_str).is_file() {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[cfg(target_os = "macos")]
fn is_installed_macos(apps: &[&str]) -> bool {
    let mut app_dirs = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        app_dirs.push(home.join("Applications"));
    }
    app_dirs
        .iter()
        .any(|dir| apps.iter().any(|app| dir.join(app).exists()))
}

#[cfg(not(target_os = "macos"))]
fn is_installed_macos(_apps: &[&str]) -> bool {
    false
}

fn find_executable(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let candidate = dir.join(name);
        candidate.is_file() || (cfg!(windows) && dir.join(format!("{name}.exe")).is_file())
    })
}

fn desktop_dirs() -> Vec<PathBuf> {
    if !cfg!(target_os = "linux") {
        return Vec::new();
    }
    let mut dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/snapd/desktop/applications"),
    ];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join(".local/share/applications"));
        dirs.push(home.join(".local/share/flatpak/exports/share/applications"));
    }
    dirs
}
