//! Create or edit a vault: name, description and icon (Qt NewVaultDialog).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, App, Context, Entity, SharedString, Window};
use svm_domain::VaultProfile;

use crate::{
    i18n::tr,
    state::AppState,
    theme::Palette,
    widgets::{self, Tone},
};

const ICONS: [&str; 8] = [
    "vault_personal",
    "vault_work",
    "vault_home",
    "vault_shield",
    "vault_safe",
    "vault_finance",
    "vault_cloud",
    "vault_team",
];

/// Opens the form; `existing` edits that vault, `None` creates one.
pub fn open(
    state: Entity<AppState>,
    existing: Option<VaultProfile>,
    window: &mut Window,
    cx: &mut App,
) {
    let title = if existing.is_some() {
        tr("Edit Vault")
    } else {
        tr("Create New Vault")
    };
    let form = cx.new(|cx| VaultForm::new(state, existing, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(title.clone())
            .w(px(460.))
            .on_ok(|_, _, _| false)
            .child(form.clone())
    });
}

struct VaultForm {
    state: Entity<AppState>,
    existing: Option<VaultProfile>,
    name: Entity<InputState>,
    description: Entity<InputState>,
    icon: &'static str,
    error: Option<SharedString>,
}

impl VaultForm {
    fn new(
        state: Entity<AppState>,
        existing: Option<VaultProfile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (name, description, icon) = existing
            .as_ref()
            .map(|v| {
                let icon = ICONS
                    .iter()
                    .find(|i| **i == v.icon_name)
                    .copied()
                    .unwrap_or(ICONS[0]);
                (v.name.clone(), v.description.clone(), icon)
            })
            .unwrap_or_else(|| (String::new(), String::new(), ICONS[1]));
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("e.g. Work, Family, Finance"))
                .default_value(name)
        });
        let description = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("Optional description"))
                .default_value(description)
        });
        for input in [&name, &description] {
            cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.save(window, cx);
                }
            })
            .detach();
        }
        let focus = name.clone();
        window.defer(cx, move |window, cx| {
            focus.update(cx, |i, cx| i.focus(window, cx))
        });
        Self {
            state,
            existing,
            name,
            description,
            icon,
            error: None,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error = Some(tr("Vault name cannot be empty."));
            cx.notify();
            return;
        }
        let description = self.description.read(cx).value().trim().to_string();
        let icon = self.icon;
        let existing = self.existing.as_ref().map(|v| v.id.clone());
        let result = self.state.update(cx, |s, cx| {
            s.update_vaults(
                |core| match &existing {
                    Some(id) => core.update_vault(id, &name, icon, &description),
                    None => core.create_vault(&name, icon, &description).map(|_| ()),
                },
                cx,
            )
        });
        match result {
            Ok(()) => window.close_dialog(cx),
            Err(err) => {
                self.error = Some(err.into());
                cx.notify();
            }
        }
    }
}

impl Render for VaultForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        v_flex()
            .gap_3()
            .child(widgets::caption(tr("Vault Name"), cx))
            .child(Input::new(&self.name))
            .child(widgets::caption(tr("Description"), cx))
            .child(Input::new(&self.description))
            .child(widgets::caption(tr("Icon"), cx))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .children(ICONS.iter().map(|icon| {
                        let selected = *icon == self.icon;
                        let icon = *icon;
                        div()
                            .id(icon)
                            .size(px(40.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .border_1()
                            .cursor_pointer()
                            .border_color(if selected { p.border_focus } else { p.border })
                            .when(selected, |el| el.bg(p.selection))
                            .hover(|s| s.bg(p.hover1))
                            .child(widgets::icon(icon, px(20.), p.foreground))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.icon = icon;
                                cx.notify();
                            }))
                    })),
            )
            .when_some(self.error.clone(), |el, err| {
                el.child(widgets::banner(Tone::Danger, err, cx))
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("vault-cancel")
                            .ghost()
                            .label(tr("Cancel"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("vault-save")
                            .primary()
                            .label(if self.existing.is_some() {
                                tr("Save Changes")
                            } else {
                                tr("Create Vault")
                            })
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}
