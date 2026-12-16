//! OS integration the toolkit does not provide: launch at login, session
//! lock / sleep notifications, and detection of installed browsers. Each
//! mirrors what the Qt front-end did on the same platform.

use std::path::PathBuf;

use futures::channel::mpsc::{unbounded, UnboundedReceiver};

// ── Launch at login ────────────────────────────────────────────────────

/// Registers (or removes) the app to start minimized at login.
pub fn set_launch_on_startup(enable: bool) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let exe = exe.to_string_lossy();
    imp::set_launch_on_startup(enable, &exe)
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
    use std::process::Command;

    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

    pub fn set_launch_on_startup(enable: bool, exe: &str) -> std::io::Result<()> {
        let mut cmd = Command::new("reg");
        if enable {
            cmd.args([
                "add",
                RUN_KEY,
                "/v",
                "SecureVaultManager",
                "/t",
                "REG_SZ",
                "/f",
                "/d",
            ])
            .arg(format!("\"{exe}\" --minimized"));
        } else {
            cmd.args(["delete", RUN_KEY, "/v", "SecureVaultManager", "/f"]);
        }
        cmd.status().map(|_| ())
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
/// Linux watches logind on the system bus (through `gdbus monitor`, like the
/// Qt build); macOS polls the screen-lock flag. Elsewhere it never yields.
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
}

const CHROME_STORE: &str = "https://chromewebstore.google.com/";

/// Browsers the settings page knows about (same catalog as the Qt build).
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
    },
    BrowserInfo {
        id: "edge",
        name: "Microsoft Edge",
        description: "Modern cross-platform browser - Deep system integration",
        icon: "browser_edge",
        store_url: "https://microsoftedge.microsoft.com/addons/",
        supported: true,
        binaries: &["microsoft-edge", "microsoft-edge-stable", "msedge"],
        desktop_files: &["microsoft-edge.desktop", "com.microsoft.Edge.desktop"],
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
    },
];

impl BrowserInfo {
    pub fn is_installed(&self) -> bool {
        self.binaries.iter().any(|bin| find_executable(bin))
            || desktop_dirs()
                .iter()
                .any(|dir| self.desktop_files.iter().any(|f| dir.join(f).exists()))
    }

    /// Whether one of the connected extension clients is this browser.
    pub fn is_connected(&self, clients: &[String]) -> bool {
        clients
            .iter()
            .any(|c| c.contains(self.id) || (self.id == "chrome" && c.contains("chromium")))
    }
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
