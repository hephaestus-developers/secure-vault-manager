//! System tray icon with a menu: open, lock/unlock, quit.
//! Linux uses StatusNotifierItem (ksni); Windows uses Shell_NotifyIconW.

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};

#[derive(Clone, Copy, Debug)]
pub enum TrayCommand {
    Open,
    ToggleLock,
    Quit,
}

/// Texts shown in the tray (translated by the caller).
#[derive(Clone, Default)]
pub struct TrayLabels {
    pub title: String,
    pub open: String,
    pub lock: String,
    pub unlock: String,
    pub quit: String,
    pub locked: String,
    pub unlocked: String,
}

pub struct Tray {
    #[cfg(target_os = "linux")]
    handle: Option<ksni::blocking::Handle<imp::SvmTray>>,
    #[cfg(windows)]
    inner: Option<win_imp::WinTrayHandle>,
}

impl Tray {
    /// Shows the tray icon; commands arrive on the returned receiver.
    pub fn spawn(labels: TrayLabels, locked: bool) -> (Self, UnboundedReceiver<TrayCommand>) {
        let (tx, rx) = unbounded();
        (Self::spawn_imp(labels, locked, tx), rx)
    }

    #[cfg(target_os = "linux")]
    fn spawn_imp(labels: TrayLabels, locked: bool, tx: UnboundedSender<TrayCommand>) -> Self {
        use ksni::blocking::TrayMethods as _;
        let tray = imp::SvmTray {
            tx,
            labels,
            locked,
            icon: imp::render_icon(),
        };
        let handle = match tray.spawn() {
            Ok(handle) => Some(handle),
            Err(err) => {
                eprintln!("[tray] unavailable: {err}");
                None
            }
        };
        Self { handle }
    }

    #[cfg(windows)]
    fn spawn_imp(labels: TrayLabels, locked: bool, tx: UnboundedSender<TrayCommand>) -> Self {
        Self {
            inner: win_imp::spawn(labels, locked, tx),
        }
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn spawn_imp(_labels: TrayLabels, _locked: bool, tx: UnboundedSender<TrayCommand>) -> Self {
        drop(tx);
        Self {}
    }

    /// Whether an icon is actually shown (a tray host is running).
    pub fn is_available(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.handle.as_ref().is_some_and(|h| !h.is_closed())
        }
        #[cfg(windows)]
        {
            self.inner.as_ref().is_some_and(|h| h.is_available())
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            false
        }
    }

    pub fn update(&self, labels: TrayLabels, locked: bool) {
        #[cfg(target_os = "linux")]
        if let Some(handle) = &self.handle {
            handle.update(move |tray| {
                tray.labels = labels;
                tray.locked = locked;
            });
        }
        #[cfg(windows)]
        if let Some(handle) = &self.inner {
            handle.update(labels, locked);
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = (labels, locked);
    }

    pub fn shutdown(&self) {
        #[cfg(target_os = "linux")]
        if let Some(handle) = &self.handle {
            handle.shutdown().wait();
        }
        #[cfg(windows)]
        if let Some(handle) = &self.inner {
            handle.shutdown();
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;

    pub struct SvmTray {
        pub tx: UnboundedSender<TrayCommand>,
        pub labels: TrayLabels,
        pub locked: bool,
        pub icon: Vec<ksni::Icon>,
    }

    impl SvmTray {
        fn send(&self, command: TrayCommand) {
            let _ = self.tx.unbounded_send(command);
        }
    }

    impl ksni::Tray for SvmTray {
        fn id(&self) -> String {
            "secure-vault-manager".into()
        }

        fn title(&self) -> String {
            self.labels.title.clone()
        }

        fn icon_name(&self) -> String {
            // Return empty when pixmaps are available; many SNI hosts prefer
            // IconName over IconPixmap whenever IconName is non-empty.
            if self.icon.is_empty() {
                "dialog-password".into()
            } else {
                String::new()
            }
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icon.clone()
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: self.labels.title.clone(),
                description: if self.locked {
                    self.labels.locked.clone()
                } else {
                    self.labels.unlocked.clone()
                },
                ..Default::default()
            }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            self.send(TrayCommand::Open);
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::StandardItem;
            let item = |label: &str, command: TrayCommand| {
                StandardItem {
                    label: label.to_string(),
                    activate: Box::new(move |tray: &mut Self| tray.send(command)),
                    ..Default::default()
                }
                .into()
            };
            vec![
                item(&self.labels.open, TrayCommand::Open),
                item(
                    if self.locked {
                        &self.labels.unlock
                    } else {
                        &self.labels.lock
                    },
                    TrayCommand::ToggleLock,
                ),
                ksni::MenuItem::Separator,
                item(&self.labels.quit, TrayCommand::Quit),
            ]
        }
    }

    /// Rasterises the brand logo to the ARGB32 pixmaps SNI expects.
    pub fn render_icon() -> Vec<ksni::Icon> {
        let Some(svg) = crate::assets::resource("icons/brand/app_logo.svg") else {
            return Vec::new();
        };
        let Ok(tree) = resvg::usvg::Tree::from_data(
            svg,
            &resvg::usvg::Options::default(),
            &resvg::usvg::Resolvers::default(),
        ) else {
            return Vec::new();
        };
        [22u32, 32, 48, 64]
            .into_iter()
            .filter_map(|size| {
                let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
                let scale = size as f32 / tree.size().width().max(tree.size().height());
                resvg::render(
                    &tree,
                    resvg::tiny_skia::Transform::from_scale(scale, scale),
                    &mut pixmap.as_mut(),
                );
                // tiny-skia: premultiplied RGBA → SNI: ARGB, network order.
                let data = pixmap
                    .pixels()
                    .iter()
                    .flat_map(|p| {
                        let c = p.demultiply();
                        [c.alpha(), c.red(), c.green(), c.blue()]
                    })
                    .collect();
                Some(ksni::Icon {
                    width: size as i32,
                    height: size as i32,
                    data,
                })
            })
            .collect()
    }
}

#[cfg(windows)]
mod win_imp {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
        GetWindowLongPtrW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW,
        RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW, TrackPopupMenu,
        TranslateMessage, GWLP_USERDATA, HICON, IDI_APPLICATION, LR_DEFAULTCOLOR, MF_GRAYED,
        MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP,
        WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL,
        WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
    };

    use super::{TrayCommand, TrayLabels, UnboundedSender};

    const WM_TRAYICON: u32 = WM_APP + 1;
    const WM_UPDATE_TRAY: u32 = WM_APP + 2;
    const TRAY_ICON_ID: u32 = 1;

    const CMD_OPEN: usize = 1001;
    const CMD_TOGGLE_LOCK: usize = 1002;
    const CMD_QUIT: usize = 1003;

    const APP_ICON_ICO: &[u8] = include_bytes!("../../../packaging/windows/svm.ico");

    struct SharedTrayState {
        labels: TrayLabels,
        locked: bool,
    }

    struct WindowContext {
        tx: UnboundedSender<TrayCommand>,
        shared: Arc<Mutex<SharedTrayState>>,
        hicon: HICON,
        taskbar_created_msg: u32,
    }

    pub struct WinTrayHandle {
        hwnd_raw: usize,
        available: Arc<AtomicBool>,
        shared: Arc<Mutex<SharedTrayState>>,
        thread: Mutex<Option<JoinHandle<()>>>,
    }

    impl WinTrayHandle {
        pub fn is_available(&self) -> bool {
            self.available.load(Ordering::Acquire)
        }

        pub fn update(&self, labels: TrayLabels, locked: bool) {
            if let Ok(mut guard) = self.shared.lock() {
                guard.labels = labels;
                guard.locked = locked;
            }
            if self.is_available() && self.hwnd_raw != 0 {
                unsafe {
                    PostMessageW(self.hwnd_raw as HWND, WM_UPDATE_TRAY, 0, 0);
                }
            }
        }

        pub fn shutdown(&self) {
            if self.hwnd_raw != 0 {
                unsafe {
                    PostMessageW(self.hwnd_raw as HWND, WM_CLOSE, 0, 0);
                }
            }
            if let Ok(mut guard) = self.thread.lock() {
                if let Some(handle) = guard.take() {
                    let _ = handle.join();
                }
            }
            self.available.store(false, Ordering::Release);
        }
    }

    pub fn spawn(
        labels: TrayLabels,
        locked: bool,
        tx: UnboundedSender<TrayCommand>,
    ) -> Option<WinTrayHandle> {
        let shared = Arc::new(Mutex::new(SharedTrayState { labels, locked }));
        let available = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<usize>(1);

        let thread_shared = shared.clone();
        let thread_avail = available.clone();

        let handle = std::thread::Builder::new()
            .name("svm-win-tray".into())
            .spawn(move || {
                run_tray_loop(tx, thread_shared, thread_avail, ready_tx);
            })
            .ok()?;

        let hwnd_raw = ready_rx.recv().unwrap_or(0);
        if hwnd_raw == 0 {
            let _ = handle.join();
            return None;
        }

        Some(WinTrayHandle {
            hwnd_raw,
            available,
            shared,
            thread: Mutex::new(Some(handle)),
        })
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn load_tray_icon() -> HICON {
        // Đọc tệp .ico nhúng sẵn để hoạt động cả khi chạy `cargo run` lẫn bản đóng gói.
        if APP_ICON_ICO.len() >= 6 && APP_ICON_ICO[0..4] == [0, 0, 1, 0] {
            let count = u16::from_le_bytes([APP_ICON_ICO[4], APP_ICON_ICO[5]]) as usize;
            let mut best: Option<(u32, usize, usize)> = None;
            for i in 0..count {
                let entry_off = 6 + i * 16;
                if entry_off + 16 > APP_ICON_ICO.len() {
                    break;
                }
                let w = match APP_ICON_ICO[entry_off] {
                    0 => 256u32,
                    v => v as u32,
                };
                let size = u32::from_le_bytes([
                    APP_ICON_ICO[entry_off + 8],
                    APP_ICON_ICO[entry_off + 9],
                    APP_ICON_ICO[entry_off + 10],
                    APP_ICON_ICO[entry_off + 11],
                ]) as usize;
                let offset = u32::from_le_bytes([
                    APP_ICON_ICO[entry_off + 12],
                    APP_ICON_ICO[entry_off + 13],
                    APP_ICON_ICO[entry_off + 14],
                    APP_ICON_ICO[entry_off + 15],
                ]) as usize;
                if offset + size <= APP_ICON_ICO.len() {
                    let score = if w == 32 {
                        1000
                    } else if w <= 64 {
                        w
                    } else {
                        0
                    };
                    if best.is_none_or(|(bs, _, _)| score > bs) {
                        best = Some((score, offset, size));
                    }
                }
            }
            if let Some((_, offset, size)) = best {
                let hicon = unsafe {
                    CreateIconFromResourceEx(
                        APP_ICON_ICO[offset..].as_ptr(),
                        size as u32,
                        1,
                        0x0003_0000,
                        32,
                        32,
                        LR_DEFAULTCOLOR,
                    )
                };
                if !hicon.is_null() {
                    return hicon;
                }
            }
        }
        unsafe { LoadIconW(core::ptr::null_mut(), IDI_APPLICATION) }
    }

    fn build_nid(hwnd: HWND, hicon: HICON, tip: &str) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { core::mem::zeroed() };
        nid.cbSize = core::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_ICON_ID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAYICON;
        nid.hIcon = hicon;

        let wide: Vec<u16> = tip.encode_utf16().take(127).collect();
        for (dst, &ch) in nid.szTip.iter_mut().zip(wide.iter()) {
            *dst = ch;
        }
        nid
    }

    fn tooltip_from_state(shared: &Arc<Mutex<SharedTrayState>>) -> String {
        if let Ok(guard) = shared.lock() {
            let status = if guard.locked {
                &guard.labels.locked
            } else {
                &guard.labels.unlocked
            };
            if status.is_empty() {
                guard.labels.title.clone()
            } else {
                format!("{} — {}", guard.labels.title, status)
            }
        } else {
            "Secure Vault Manager".to_string()
        }
    }

    fn run_tray_loop(
        tx: UnboundedSender<TrayCommand>,
        shared: Arc<Mutex<SharedTrayState>>,
        available: Arc<AtomicBool>,
        ready_tx: std::sync::mpsc::SyncSender<usize>,
    ) {
        let hinstance = unsafe { GetModuleHandleW(core::ptr::null()) };
        let class_name = to_wide("SvmTrayWindowClass");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: core::ptr::null_mut(),
            hCursor: core::ptr::null_mut(),
            hbrBackground: core::ptr::null_mut(),
            lpszMenuName: core::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let title_w = to_wide("SVM Tray");
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title_w.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                hinstance,
                core::ptr::null(),
            )
        };

        if hwnd.is_null() {
            let _ = ready_tx.send(0);
            return;
        }

        let hicon = load_tray_icon();
        let taskbar_msg_w = to_wide("TaskbarCreated");
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(taskbar_msg_w.as_ptr()) };

        let ctx = Box::new(WindowContext {
            tx,
            shared: shared.clone(),
            hicon,
            taskbar_created_msg,
        });
        let ctx_ptr = Box::into_raw(ctx);
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);
        }

        let tip = tooltip_from_state(&shared);
        let nid = build_nid(hwnd, hicon, &tip);
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) != 0 };
        available.store(added, Ordering::Release);
        let _ = ready_tx.send(hwnd as usize);

        let mut msg: MSG = unsafe { core::mem::zeroed() };
        unsafe {
            while GetMessageW(&mut msg, core::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        available.store(false, Ordering::Release);
        unsafe {
            let _ = Box::from_raw(ctx_ptr);
        }
    }

    fn show_context_menu(hwnd: HWND, ctx: &WindowContext) {
        let (title, status, open_lbl, toggle_lbl, quit_lbl) = if let Ok(guard) = ctx.shared.lock() {
            let status = if guard.locked {
                guard.labels.locked.clone()
            } else {
                guard.labels.unlocked.clone()
            };
            let toggle = if guard.locked {
                guard.labels.unlock.clone()
            } else {
                guard.labels.lock.clone()
            };
            (
                guard.labels.title.clone(),
                status,
                guard.labels.open.clone(),
                toggle,
                guard.labels.quit.clone(),
            )
        } else {
            return;
        };

        let menu = unsafe { CreatePopupMenu() };
        if menu.is_null() {
            return;
        }

        let header = if status.is_empty() {
            title
        } else {
            format!("{title} ({status})")
        };
        let header_w = to_wide(&header);
        let open_w = to_wide(&open_lbl);
        let toggle_w = to_wide(&toggle_lbl);
        let quit_w = to_wide(&quit_lbl);

        unsafe {
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, header_w.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, core::ptr::null());
            AppendMenuW(menu, MF_STRING, CMD_OPEN, open_w.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_TOGGLE_LOCK, toggle_w.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, core::ptr::null());
            AppendMenuW(menu, MF_STRING, CMD_QUIT, quit_w.as_ptr());

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                hwnd,
                core::ptr::null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowContext };
        if !ptr.is_null() {
            let ctx = unsafe { &*ptr };

            if ctx.taskbar_created_msg != 0 && msg == ctx.taskbar_created_msg {
                let tip = tooltip_from_state(&ctx.shared);
                let nid = build_nid(hwnd, ctx.hicon, &tip);
                unsafe {
                    Shell_NotifyIconW(NIM_ADD, &nid);
                }
                return 0;
            }

            match msg {
                WM_TRAYICON => {
                    let event = (lparam as u32) & 0xFFFF;
                    if event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK {
                        let _ = ctx.tx.unbounded_send(TrayCommand::Open);
                    } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                        show_context_menu(hwnd, ctx);
                    }
                    return 0;
                }
                WM_UPDATE_TRAY => {
                    let tip = tooltip_from_state(&ctx.shared);
                    let nid = build_nid(hwnd, ctx.hicon, &tip);
                    unsafe {
                        Shell_NotifyIconW(NIM_MODIFY, &nid);
                    }
                    return 0;
                }
                WM_COMMAND => {
                    let cmd_id = wparam & 0xFFFF;
                    match cmd_id {
                        CMD_OPEN => {
                            let _ = ctx.tx.unbounded_send(TrayCommand::Open);
                        }
                        CMD_TOGGLE_LOCK => {
                            let _ = ctx.tx.unbounded_send(TrayCommand::ToggleLock);
                        }
                        CMD_QUIT => {
                            let _ = ctx.tx.unbounded_send(TrayCommand::Quit);
                        }
                        _ => {}
                    }
                    return 0;
                }
                WM_CLOSE => {
                    let nid = build_nid(hwnd, ctx.hicon, "");
                    unsafe {
                        Shell_NotifyIconW(NIM_DELETE, &nid);
                        if !ctx.hicon.is_null() {
                            DestroyIcon(ctx.hicon);
                        }
                        DestroyWindow(hwnd);
                    }
                    return 0;
                }
                WM_DESTROY => {
                    unsafe {
                        PostQuitMessage(0);
                    }
                    return 0;
                }
                _ => {}
            }
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use futures::channel::mpsc::unbounded;
    use ksni::Tray as _;

    use super::{imp, TrayLabels};

    fn dummy_labels() -> TrayLabels {
        TrayLabels {
            title: "SVM".into(),
            open: "Open".into(),
            lock: "Lock".into(),
            unlock: "Unlock".into(),
            quit: "Quit".into(),
            locked: "Locked".into(),
            unlocked: "Unlocked".into(),
        }
    }

    #[test]
    fn linux_tray_uses_pixmap_without_overriding_icon_name() {
        let icons = imp::render_icon();
        let sizes: Vec<i32> = icons.iter().map(|i| i.width).collect();
        assert_eq!(sizes, vec![22, 32, 48, 64]);
        assert!(icons.iter().all(|i| i.data.iter().any(|&b| b != 0)));

        let (tx, _rx) = unbounded();
        let tray = imp::SvmTray {
            tx,
            labels: dummy_labels(),
            locked: false,
            icon: icons,
        };
        assert_eq!(tray.icon_name(), "");
        assert_eq!(tray.icon_pixmap().len(), 4);
    }

    #[test]
    fn linux_tray_falls_back_to_icon_name_when_pixmap_empty() {
        let (tx, _rx) = unbounded();
        let tray = imp::SvmTray {
            tx,
            labels: dummy_labels(),
            locked: false,
            icon: Vec::new(),
        };
        assert_eq!(tray.icon_name(), "dialog-password");
    }
}
