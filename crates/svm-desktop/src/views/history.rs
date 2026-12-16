//! Revision history of an item: pick an earlier snapshot, preview it and
//! restore it (Qt RevisionHistoryDialog).

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, Disableable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{div, px, App, Context, Entity, SharedString, Window};
use svm_domain::VaultItem;

use super::fields;
use crate::{
    i18n::{tr, tr_args},
    state::AppState,
    theme::Palette,
    widgets::{self, Tone},
};

type OnRestored = Rc<dyn Fn(&mut Window, &mut App)>;

pub fn open(
    state: Entity<AppState>,
    item_id: String,
    on_restored: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let on_restored: OnRestored = Rc::new(on_restored);
    let view = cx.new(|cx| HistoryView::new(state, item_id, on_restored, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(tr("Revision History"))
            .w(px(720.))
            .on_ok(|_, _, _| false)
            .child(view.clone())
    });
}

struct HistoryView {
    state: Entity<AppState>,
    item_id: String,
    revisions: Vec<(i32, i64, VaultItem)>,
    selected: usize,
    error: Option<SharedString>,
    on_restored: OnRestored,
}

impl HistoryView {
    fn new(
        state: Entity<AppState>,
        item_id: String,
        on_restored: OnRestored,
        cx: &mut Context<Self>,
    ) -> Self {
        let core = state.read(cx).core.clone();
        let (revisions, error) = match core.list_history(&item_id) {
            Ok(list) => (list, None),
            Err(err) => (Vec::new(), Some(err.into())),
        };
        Self {
            state,
            item_id,
            revisions,
            selected: 0,
            error,
            on_restored,
        }
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((revision, _, _)) = self.revisions.get(self.selected) else {
            return;
        };
        let core = self.state.read(cx).core.clone();
        match core.restore_history(&self.item_id, *revision) {
            Ok(()) => {
                let on_restored = self.on_restored.clone();
                window.close_dialog(cx);
                on_restored(window, cx);
            }
            Err(err) => {
                self.error = Some(err.into());
                cx.notify();
            }
        }
    }

    fn render_preview(&self, snapshot: &VaultItem, cx: &App) -> impl IntoElement {
        let p = Palette::get(cx);
        let row = |label: SharedString, value: String| {
            h_flex()
                .gap_3()
                .text_sm()
                .child(
                    div()
                        .w(px(110.))
                        .text_color(p.muted_foreground)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().truncate().child(value))
        };
        let mut card = widgets::section_card(tr("SNAPSHOT PREVIEW"), cx)
            .child(row(tr("Title"), snapshot.title.clone()))
            .child(row(
                tr("Category"),
                tr(fields::category_label(snapshot.category)).to_string(),
            ));
        for spec in fields::fields(snapshot.category) {
            let value = fields::get(snapshot, spec.field);
            if value.is_empty() {
                continue;
            }
            let shown = if spec.concealed {
                widgets::masked(&value).to_string()
            } else {
                value
            };
            card = card.child(row(tr(spec.label), shown));
        }
        if !snapshot.custom_fields.is_empty() {
            card = card.child(
                div()
                    .text_xs()
                    .text_color(p.muted_foreground)
                    .child(tr_args(
                        "%1 custom fields",
                        &[&snapshot.custom_fields.len().to_string()],
                    )),
            );
        }
        card
    }
}

impl Render for HistoryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        let footer = h_flex()
            .justify_end()
            .gap_2()
            .child(
                Button::new("history-close")
                    .ghost()
                    .label(tr("Close"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("history-restore")
                    .primary()
                    .label(tr("Restore Selected"))
                    .disabled(self.revisions.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.restore(window, cx))),
            );

        if self.revisions.is_empty() {
            return v_flex()
                .gap_4()
                .when_some(self.error.clone(), |el, err| {
                    el.child(widgets::banner(Tone::Danger, err, cx))
                })
                .child(
                    div()
                        .py_6()
                        .text_center()
                        .text_sm()
                        .text_color(p.muted_foreground)
                        .child(tr("No revision snapshots recorded for this item yet.")),
                )
                .child(footer);
        }

        let list = v_flex()
            .id("history-list")
            .w(px(240.))
            .flex_none()
            .max_h(px(380.))
            .overflow_y_scroll()
            .gap_1()
            .children(
                self.revisions
                    .iter()
                    .enumerate()
                    .map(|(ix, (revision, ts, snap))| {
                        let active = ix == self.selected;
                        let subtitle = fields::subtitle(snap);
                        div()
                            .id(("revision", ix))
                            .p_2()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .when(active, |el| el.bg(p.selection))
                            .when(!active, |el| el.hover(|s| s.bg(p.hover1)))
                            .child(
                                h_flex()
                                    .justify_between()
                                    .text_sm()
                                    .child(tr_args("Revision %1", &[&revision.to_string()]))
                                    .when(ix == 0, |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(p.success)
                                                .child(tr("Latest")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.muted_foreground)
                                    .child(widgets::format_timestamp(*ts)),
                            )
                            .when(!subtitle.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .truncate()
                                        .text_color(p.muted_foreground)
                                        .child(subtitle),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected = ix;
                                cx.notify();
                            }))
                    }),
            );

        let preview = self
            .revisions
            .get(self.selected)
            .map(|(_, _, snap)| self.render_preview(snap, cx).into_any_element());

        v_flex()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted_foreground)
                    .child(tr("Select a previous revision snapshot to restore:")),
            )
            .when_some(self.error.clone(), |el, err| {
                el.child(widgets::banner(Tone::Danger, err, cx))
            })
            .child(
                h_flex()
                    .items_start()
                    .gap_3()
                    .child(list)
                    .child(div().flex_1().min_w_0().children(preview)),
            )
            .child(footer)
    }
}
