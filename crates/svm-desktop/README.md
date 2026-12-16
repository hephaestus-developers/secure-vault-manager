# svm-desktop

Native desktop app for Secure Vault Manager (binary `svm`), built on
[gpui-kit](https://crates.io/crates/gpui-kit) 1.0. It talks to the vault
through `svm-core` directly.

```sh
cargo run -p svm-desktop
# isolated data directory, e.g. for testing:
SVM_DATA_DIR=/tmp/svm-test cargo run -p svm-desktop
# open the editor for a new item (handed to the running app if there is one):
cargo run -p svm-desktop -- --new-item
```

Command-line flags: `--minimized` starts in the tray, `--new-item` opens the
new-item editor. Only one instance runs per user: a second launch asks the
running app to show its window (or open the editor) and exits. The running app
listens on `$XDG_RUNTIME_DIR/svm/instance.sock` (Unix) or a loopback TCP port
stored in `instance.port` in the data directory (Windows).

On Linux, building needs `pkg-config`, `libxkbcommon-dev`,
`libxkbcommon-x11-dev`, `libxcb1-dev`, `libwayland-dev` and
`libfontconfig-dev` (see `.github/workflows/ci.yml`). Running needs a Vulkan or
EGL driver.

## Layout

| Module | Role |
| --- | --- |
| `core.rs` | Typed wrapper over `svm_core::FfiContext`; core events → async channel |
| `state.rs` | `AppState`: lock state, vaults, items, settings, services, auto-lock, clipboard wipe, favicons |
| `single_instance.rs` | One instance per user; forwards `--new-item` / activation to the running app |
| `platform.rs` | Launch on startup, sleep / session-lock events, installed-browser detection |
| `tray.rs` | System tray (Linux StatusNotifierItem via `ksni`; no-op elsewhere for now) |
| `theme.rs` | Light / dark design tokens → gpui-component theme |
| `i18n.rs` | Translation catalogs in `resources/i18n/*.json` |
| `assets.rs` | SVG icons from `resources/icons`, embedded by `build.rs` |
| `views/` | Onboarding, lock screen, workspace (sidebar / list / detail), settings, dialogs, revision history, about |

## Shortcuts

`Ctrl` (`Cmd` on macOS) + `L` lock · `N` new item · `F` search ·
`B` toggle sidebar · `T` toggle theme · `,` settings · `E` edit item ·
`S` save item · `Q` quit. `Esc` cancels editing, `F1` lists the shortcuts.

## Not yet done

- A tray icon on macOS and Windows.
- The application icon embedded in the Windows `.exe`.
