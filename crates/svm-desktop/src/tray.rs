//! System tray icon with the Qt build's menu: open, lock/unlock, toggle
//! theme, quit. Linux uses StatusNotifierItem (ksni); other platforms have
//! no tray yet, so closing the window quits there.

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};

#[derive(Clone, Copy, Debug)]
pub enum TrayCommand {
    Open,
    ToggleLock,
    ToggleTheme,
    Quit,
}

/// Texts shown in the tray (translated by the caller).
#[derive(Clone, Default)]
pub struct TrayLabels {
    pub title: String,
    pub open: String,
    pub lock: String,
    pub unlock: String,
    pub toggle_theme: String,
    pub quit: String,
    pub locked: String,
    pub unlocked: String,
}

pub struct Tray {
    #[cfg(target_os = "linux")]
    handle: Option<ksni::blocking::Handle<imp::SvmTray>>,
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

    #[cfg(not(target_os = "linux"))]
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
        #[cfg(not(target_os = "linux"))]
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
        #[cfg(not(target_os = "linux"))]
        let _ = (labels, locked);
    }

    pub fn shutdown(&self) {
        #[cfg(target_os = "linux")]
        if let Some(handle) = &self.handle {
            handle.shutdown().wait();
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
            // Used only when no pixmap is available.
            "dialog-password".into()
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
                item(&self.labels.toggle_theme, TrayCommand::ToggleTheme),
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
        let Ok(tree) = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default()) else {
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
