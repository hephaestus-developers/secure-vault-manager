//! Secure Vault Manager — desktop application built on GPUI Kit.
//!
//! Command-line flags: `--minimized` starts in the tray, `--new-item` opens
//! the editor for a new item. A second launch is handed to the running app.

// Release builds on Windows are GUI apps: no console window behind them.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assets;
mod core;
mod i18n;
mod platform;
mod single_instance;
mod state;
mod theme;
mod tray;
mod views;
mod widgets;

use std::rc::Rc;

use futures::StreamExt as _;
use gpui_kit::component::TitleBar;
use gpui_kit::{
    actions, px, size, App, AppContext as _, Bounds, Entity, Global, KeyBinding, QuitMode,
    TaskExt as _, WindowBounds, WindowOptions,
};

use crate::{
    i18n::tr,
    single_instance::Request,
    state::{AppEvent, AppState},
    tray::{Tray, TrayCommand, TrayLabels},
    views::app_root::AppRoot,
};

actions!(
    svm,
    [
        Quit,
        LockVault,
        ToggleTheme,
        ToggleSidebar,
        FocusSearch,
        NewItem,
        OpenSettings,
        EditItem,
        SaveItem,
        CancelEdit,
        ShowShortcuts,
        SelectNextItem,
        SelectPrevItem
    ]
);

#[cfg(target_os = "macos")]
macro_rules! key {
    ($k:literal) => {
        concat!("cmd-", $k)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! key {
    ($k:literal) => {
        concat!("ctrl-", $k)
    };
}

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(key!("q"), Quit, None),
        KeyBinding::new(key!("l"), LockVault, None),
        KeyBinding::new(key!("t"), ToggleTheme, None),
        KeyBinding::new(key!("b"), ToggleSidebar, None),
        KeyBinding::new(key!("f"), FocusSearch, None),
        KeyBinding::new(key!("n"), NewItem, None),
        KeyBinding::new(key!(","), OpenSettings, None),
        KeyBinding::new(key!("e"), EditItem, Some("SvmWorkspace")),
        KeyBinding::new(key!("s"), SaveItem, Some("SvmWorkspace")),
        KeyBinding::new("escape", CancelEdit, Some("SvmWorkspace")),
        KeyBinding::new("down", SelectNextItem, Some("SvmWorkspace")),
        KeyBinding::new("up", SelectPrevItem, Some("SvmWorkspace")),
        KeyBinding::new("f1", ShowShortcuts, None),
    ]);
}

/// App-wide shortcuts. GPUI runs app listeners after the focused element's
/// dispatch path, so these work whatever is focused (or if focus dangles on a
/// dropped view). Shortcuts that need the window (search, new item, sidebar)
/// are handled by the workspace element instead: the window is leased during
/// dispatch, so an app listener cannot update it.
fn register_actions(state: Entity<AppState>, cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());

    let s = state.clone();
    cx.on_action(move |_: &LockVault, cx| {
        s.update(cx, |s, cx| {
            if s.unlocked {
                s.lock(cx);
            }
        })
    });
    let s = state.clone();
    cx.on_action(move |_: &ToggleTheme, cx| {
        s.update(cx, |s, cx| {
            let dark = s.dark_theme();
            s.set_dark_theme(!dark, cx);
        })
    });
    // Keystrokes reset the auto-lock countdown wherever focus is.
    cx.observe_keystrokes(move |_, _, cx| state.update(cx, |s, _| s.note_activity()))
        .detach();
}

/// The tray icon, shared by the window-lifecycle hooks.
struct AppTray(Rc<Tray>);

impl Global for AppTray {}

fn tray_available(cx: &App) -> bool {
    cx.try_global::<AppTray>()
        .is_some_and(|tray| tray.0.is_available())
}

fn tray_labels() -> TrayLabels {
    TrayLabels {
        title: tr("Secure Vault Manager").to_string(),
        open: tr("Open Secure Vault Manager").to_string(),
        lock: tr("Lock Vault").to_string(),
        unlock: tr("Unlock Vault").to_string(),
        toggle_theme: tr("Toggle Theme").to_string(),
        quit: tr("Quit Application").to_string(),
        locked: tr("Locked").to_string(),
        unlocked: tr("Unlocked").to_string(),
    }
}

/// Opens the main window, or brings the existing one to the front.
fn show_main_window(state: &Entity<AppState>, cx: &mut App) {
    if let Some(window) = cx.windows().into_iter().next() {
        let _ = window.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(960.), px(620.))),
        app_id: Some("secure-vault-manager".into()),
        ..TitleBar::window_options()
    };
    let state = state.clone();
    gpui_kit::open_window(options, cx, move |window, cx| {
        window.set_window_title(&tr("Secure Vault Manager"));
        cx.new(|cx| AppRoot::new(state, window, cx))
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}

fn handle_tray_command(command: TrayCommand, state: &Entity<AppState>, cx: &mut App) {
    match command {
        TrayCommand::Open => show_main_window(state, cx),
        TrayCommand::ToggleLock => {
            if state.read(cx).unlocked {
                state.update(cx, |s, cx| s.lock(cx));
            } else {
                show_main_window(state, cx);
            }
        }
        TrayCommand::ToggleTheme => state.update(cx, |s, cx| {
            let dark = s.dark_theme();
            s.set_dark_theme(!dark, cx);
        }),
        TrayCommand::Quit => cx.quit(),
    }
}

fn handle_instance_request(request: Request, state: &Entity<AppState>, cx: &mut App) {
    if request == Request::NewItem {
        state.update(cx, |s, cx| s.request_new_item(cx));
    }
    show_main_window(state, cx);
}

fn main() {
    let launched_minimized = std::env::args().any(|arg| arg == "--minimized");
    let request = if std::env::args().any(|arg| arg == "--new-item") {
        Request::NewItem
    } else {
        Request::Activate
    };
    let Some(mut instance_requests) = single_instance::acquire(request) else {
        // The running instance shows itself.
        return;
    };
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            bind_keys(cx);
            // Closing the window may leave the app running in the tray; the
            // window-closed hook below decides when to quit.
            cx.set_quit_mode(QuitMode::Explicit);

            let state = AppState::new(cx);
            register_actions(state.clone(), cx);
            let (dark, language) = {
                let s = state.read(cx);
                (s.dark_theme(), s.language())
            };
            i18n::set_language(language);
            if let Err(err) = cx.text_system().add_fonts(assets::font_bytes()) {
                eprintln!("failed to register embedded fonts: {err}");
            }
            theme::init(dark, cx);

            let (tray, mut tray_commands) = Tray::spawn(tray_labels(), !state.read(cx).unlocked);
            let tray = Rc::new(tray);
            cx.set_global(AppTray(tray.clone()));
            let tray_state = state.clone();
            cx.spawn(async move |cx| {
                while let Some(command) = tray_commands.next().await {
                    cx.update(|cx| handle_tray_command(command, &tray_state, cx));
                }
            })
            .detach();
            // Keep the tray menu in step with the lock state and language.
            let observed_tray = tray.clone();
            cx.observe(&state, move |state, cx| {
                observed_tray.update(tray_labels(), !state.read(cx).unlocked);
            })
            .detach();

            let instance_state = state.clone();
            cx.spawn(async move |cx| {
                while let Some(request) = instance_requests.next().await {
                    cx.update(|cx| handle_instance_request(request, &instance_state, cx));
                }
            })
            .detach();

            cx.subscribe(&state, |state, event: &AppEvent, cx| {
                if let AppEvent::NeedWindow = event {
                    show_main_window(&state, cx);
                }
            })
            .detach();

            let closing_state = state.clone();
            cx.on_window_closed(move |cx, _| {
                if !cx.windows().is_empty() {
                    return;
                }
                let to_tray = closing_state.read(cx).setting_bool("close_to_tray", true);
                if !(to_tray && tray_available(cx)) {
                    cx.quit();
                }
            })
            .detach();

            let quitting_state = state.clone();
            cx.on_app_quit(move |cx| {
                quitting_state.update(cx, |s, _| s.shutdown());
                tray.shutdown();
                async {}
            })
            .detach();

            if request == Request::NewItem {
                state.update(cx, |s, cx| s.request_new_item(cx));
            }
            let start_hidden = request != Request::NewItem
                && (launched_minimized || state.read(cx).setting_bool("start_minimized", false))
                && tray_available(cx);
            if !start_hidden {
                show_main_window(&state, cx);
            }
        });
}
