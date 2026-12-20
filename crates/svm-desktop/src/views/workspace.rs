//! The unlocked workspace: sidebar (vaults, collections, categories), the
//! searchable item list, and the item inspector.

use std::ops::Range;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::{h_flex, v_flex, Side, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    div, px, uniform_list, App, ClickEvent, Context, Entity, FocusHandle, FontWeight, Hsla, Pixels,
    ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, WeakEntity, Window,
};
use svm_domain::{Category, VaultItem};

use super::{
    detail::{DetailEvent, ItemDetail},
    dialogs,
    fields::{self, ALL_CATEGORIES},
    settings, vault_form, wifi_qr,
};
use crate::{
    i18n::{language, tr, tr_args, Language},
    state::{AppEvent, AppState, ItemCommand},
    theme::{metrics, Palette},
    widgets, CancelEdit, EditItem, FocusSearch, NewItem, SaveItem, SelectNextItem, SelectPrevItem,
    ToggleSidebar,
};

/// Something done to an item from its list-card context menu.
#[derive(Clone)]
enum ItemAction {
    Copy(fields::Field),
    CopyTotp,
    OpenWebsite,
    ShowWifiQr,
    Edit,
    ToggleFavorite,
    MoveTo(String),
    Trash,
    Restore,
    Purge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Favorites,
    Category(Category),
    Trash,
}

impl Filter {
    fn matches(self, item: &VaultItem) -> bool {
        match self {
            Self::Trash => item.trashed,
            _ if item.trashed => false,
            Self::All => true,
            Self::Favorites => item.favorite,
            Self::Category(c) => item.category == c,
        }
    }
}

pub struct Workspace {
    #[cfg(test)]
    pub renders: usize,
    focus_handle: FocusHandle,
    state: Entity<AppState>,
    search: Entity<InputState>,
    detail: Entity<ItemDetail>,
    filter: Filter,
    selected: Option<String>,
    /// Indices into `AppState::items` that pass the filter and search.
    visible: Vec<usize>,
    /// The [`AppState::items_revision`] that `visible` indexes.
    visible_revision: u64,
    list_scroll: UniformListScrollHandle,
    /// Language the input placeholders were last rendered in.
    placeholder_lang: Language,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search vault... (Ctrl+F)")));
        let detail = cx.new(|cx| ItemDetail::new(state.clone(), window, cx));

        let subscriptions = vec![
            cx.subscribe_in(
                &search,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => this.recompute(cx),
                    InputEvent::PressEnter { .. } => {
                        this.sync_visible(cx);
                        if !this.visible.is_empty() {
                            let keep = this.selected.as_ref().is_some_and(|id| {
                                let items = &this.state.read(cx).items;
                                this.visible.iter().any(|&i| &items[i].id == id)
                            });
                            if !keep {
                                let first_id =
                                    this.state.read(cx).items[this.visible[0]].id.clone();
                                this.select(Some(first_id), window, cx);
                                this.scroll_to_selected(cx);
                            }
                        }
                        this.reclaim_focus(window, cx);
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(&state, window, |this, _, event: &AppEvent, window, cx| {
                if matches!(event, AppEvent::NewItemRequested)
                    && this.state.update(cx, |s, _| s.take_new_item_request())
                {
                    this.new_item(window, cx);
                }
                if let AppEvent::ItemCommand(command) = event {
                    let action = match command {
                        ItemCommand::Edit => ItemAction::Edit,
                        ItemCommand::ToggleFavorite => ItemAction::ToggleFavorite,
                        ItemCommand::MoveTo(vault) => ItemAction::MoveTo(vault.clone()),
                        ItemCommand::Trash => ItemAction::Trash,
                    };
                    this.selected_item_action(action, window, cx);
                }
                if matches!(event, AppEvent::ToggleSidebar) {
                    cx.notify();
                }
                if matches!(event, AppEvent::ItemsReloaded) {
                    this.show_notice(window, cx);
                    this.recompute(cx);
                    // The selected item may have been purged elsewhere.
                    let selected = this.selected.clone();
                    let exists = selected
                        .as_ref()
                        .is_some_and(|id| this.state.read(cx).items.iter().any(|it| &it.id == id));
                    if !exists && selected.is_some() {
                        this.select(None, window, cx);
                    }
                }
            }),
            cx.subscribe_in(
                &detail,
                window,
                |this, _, event: &DetailEvent, window, cx| match event {
                    DetailEvent::Saved(id) => {
                        this.state.update(cx, |s, cx| s.reload_items(cx));
                        this.set_selected(Some(id.clone()), cx);
                        this.scroll_to_selected(cx);
                        this.reclaim_focus(window, cx);
                    }
                    DetailEvent::Removed => {
                        this.state.update(cx, |s, cx| s.reload_items(cx));
                        this.select(None, window, cx);
                        this.reclaim_focus(window, cx);
                    }
                    DetailEvent::Changed => this.state.update(cx, |s, cx| s.reload_items(cx)),
                    DetailEvent::EditorClosed => this.reclaim_focus(window, cx),
                },
            ),
        ];

        let focus_handle = cx.focus_handle();
        // Take focus from the (now dropped) lock-screen input, so shortcuts
        // dispatch through this view. Deferred: this view is built while the
        // root renders, and focus changes made mid-render do not stick.
        let handle = focus_handle.clone();
        let workspace = cx.entity().downgrade();
        let new_item_state = state.clone();
        window.defer(cx, move |window, cx| {
            window.focus(&handle, cx);
            let _ = workspace.update(cx, |this, cx| this.show_notice(window, cx));
            // `svm --new-item` launched while the vault was locked.
            if new_item_state.update(cx, |s, _| s.take_new_item_request()) {
                let _ = workspace.update(cx, |this, cx| this.new_item(window, cx));
            }
        });
        let mut this = Self {
            #[cfg(test)]
            renders: 0,
            focus_handle,
            state,
            search,
            detail,
            filter: Filter::All,
            selected: None,
            visible: Vec::new(),
            visible_revision: 0,
            list_scroll: UniformListScrollHandle::new(),
            placeholder_lang: language(),
            _subscriptions: subscriptions,
        };
        // The items were read before the vault was shown.
        this.recompute(cx);
        this
    }

    fn recompute(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let state = self.state.read(cx);
        let mut visible: Vec<usize> = state
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| self.filter.matches(it))
            .filter(|(_, it)| {
                query.is_empty()
                    || it.title.to_lowercase().contains(&query)
                    || it.username.to_lowercase().contains(&query)
                    || it.website_url.to_lowercase().contains(&query)
                    || it.card_details.card_type.to_lowercase().contains(&query)
                    || it.card_details.issuing_bank.to_lowercase().contains(&query)
                    || it
                        .identity_details
                        .first_name
                        .to_lowercase()
                        .contains(&query)
                    || it
                        .identity_details
                        .last_name
                        .to_lowercase()
                        .contains(&query)
                    || it
                        .bank_account_details
                        .bank_name
                        .to_lowercase()
                        .contains(&query)
                    || it
                        .crypto_wallet_details
                        .wallet_app
                        .to_lowercase()
                        .contains(&query)
                    || it
                        .crypto_wallet_details
                        .network
                        .to_lowercase()
                        .contains(&query)
                    || it.wifi_ssid.to_lowercase().contains(&query)
                    || it
                        .custom_fields
                        .iter()
                        .any(|f| f.label.to_lowercase().contains(&query))
                    || it
                        .wifi_details
                        .base_station_name
                        .to_lowercase()
                        .contains(&query)
                    || it.identity_details.company.to_lowercase().contains(&query)
                    || it.identity_details.email.to_lowercase().contains(&query)
                    || it
                        .server_details
                        .console_url
                        .to_lowercase()
                        .contains(&query)
                    || it
                        .server_details
                        .provider_name
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|(i, _)| i)
            .collect();
        visible.sort_by_cached_key(|&i| state.items[i].title.to_lowercase());
        self.visible_revision = state.items_revision;
        self.visible = visible;
        cx.notify();
    }

    /// Brings `visible` up to date with the items. `AppEvent::ItemsReloaded` is
    /// delivered only after the current update, and the window may be drawn
    /// before that.
    fn sync_visible(&mut self, cx: &mut Context<Self>) {
        if self.visible_revision != self.state.read(cx).items_revision {
            self.recompute(cx);
        }
    }

    fn set_filter(&mut self, filter: Filter, window: &mut Window, cx: &mut Context<Self>) {
        self.filter = filter;
        self.recompute(cx);
        let keep = self.selected.as_ref().is_some_and(|id| {
            let items = &self.state.read(cx).items;
            self.visible.iter().any(|&i| &items[i].id == id)
        });
        if !keep {
            self.select(None, window, cx);
        }
    }

    /// Records the selection here and in the app state (for the Item menu).
    fn set_selected(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.selected = id.clone();
        self.state.update(cx, |s, _| s.selected_item = id);
    }

    /// Runs a menubar Item-menu action on the selected item, if any.
    fn selected_item_action(
        &mut self,
        action: ItemAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.selected.clone() {
            self.item_action(id, action, window, cx);
        }
    }

    fn select(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.set_selected(id.clone(), cx);
        self.detail.update(cx, |d, cx| d.show(id, window, cx));
        cx.notify();
    }

    fn select_step(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_visible(cx);
        if self.visible.is_empty() {
            return;
        }
        let items = &self.state.read(cx).items;
        let current = self
            .selected
            .as_ref()
            .and_then(|id| self.visible.iter().position(|&i| &items[i].id == id));
        let last = self.visible.len() - 1;
        let next = match current {
            Some(pos) => (pos as isize + delta).clamp(0, last as isize) as usize,
            None if delta >= 0 => 0,
            None => last,
        };
        let id = items[self.visible[next]].id.clone();
        self.select(Some(id), window, cx);
        self.scroll_to_selected(cx);
    }

    fn scroll_to_selected(&mut self, cx: &mut Context<Self>) {
        self.sync_visible(cx);
        let Some(id) = &self.selected else { return };
        let items = &self.state.read(cx).items;
        if let Some(row) = self.visible.iter().position(|&i| &items[i].id == id) {
            self.list_scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
    }

    /// Re-focuses the workspace after the focused editor input was dropped;
    /// GPUI dispatches shortcuts from the focused element, so a dangling focus
    /// would silently disable them.
    fn item_action(
        &mut self,
        id: String,
        action: ItemAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let core = self.state.read(cx).core.clone();
        let item = match core.get_item(&id) {
            Ok(item) => item,
            Err(err) => {
                window.push_notification(err, cx);
                return;
            }
        };
        let result = match action {
            ItemAction::Copy(field) => {
                let spec = fields::fields(item.category)
                    .into_iter()
                    .find(|spec| spec.field == field);
                let sensitive = spec.is_some_and(|spec| spec.concealed);
                let value = fields::get(&item, field);
                if value.is_empty() {
                    window.push_notification(tr("This field is empty."), cx);
                } else {
                    self.copy(value, sensitive, window, cx);
                }
                Ok(())
            }
            ItemAction::CopyTotp => {
                let code = core.totp(&item.id, crate::views::detail::now_unix());
                self.copy(code.map(|c| c.0).unwrap_or_default(), true, window, cx);
                Ok(())
            }
            ItemAction::OpenWebsite => {
                let url = item.website_url.trim();
                if url.contains("://") {
                    cx.open_url(url);
                } else {
                    cx.open_url(&format!("https://{url}"));
                }
                Ok(())
            }
            ItemAction::ShowWifiQr => {
                wifi_qr::open(self.state.clone(), id, window, cx);
                return;
            }
            ItemAction::Edit => {
                self.select(Some(id), window, cx);
                self.detail.update(cx, |d, cx| d.edit(window, cx));
                return;
            }
            ItemAction::ToggleFavorite => {
                let mut item = item;
                item.favorite = !item.favorite;
                core.upsert_item(&item).map(|_| ())
            }
            ItemAction::MoveTo(vault_id) => {
                let mut item = item;
                item.vault_id = vault_id;
                core.upsert_item(&item).map(|_| ())
            }
            ItemAction::Trash => core.trash_item(&id),
            ItemAction::Restore => core.restore_item(&id),
            ItemAction::Purge => {
                let weak = cx.entity().downgrade();
                dialogs::ask(
                    window,
                    cx,
                    dialogs::Question {
                        title: tr("Delete Permanently?"),
                        message: tr_args(
                            "\"%1\" will be erased forever. This cannot be undone.",
                            &[&item.title],
                        ),
                        ok: tr("Delete Permanently"),
                        cancel: tr("Cancel"),
                        danger: true,
                    },
                    move |yes, window, cx| {
                        if !yes {
                            return;
                        }
                        if let Err(err) = core.purge_item(&id) {
                            window.push_notification(err, cx);
                        }
                        let _ = weak.update(cx, |this, cx| this.after_item_change(window, cx));
                    },
                );
                return;
            }
        };
        match result {
            Ok(()) => self.after_item_change(window, cx),
            Err(err) => window.push_notification(err, cx),
        }
    }

    /// Reloads the list (and the open item) after a change made from the list.
    fn after_item_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| s.reload_items(cx));
        let selected = self.selected.clone();
        if !self.detail.read(cx).is_editing() {
            self.detail.update(cx, |d, cx| d.show(selected, window, cx));
        }
    }

    fn copy(
        &mut self,
        value: String,
        sensitive: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if value.is_empty() {
            return;
        }
        self.state
            .update(cx, |s, cx| s.copy_to_clipboard(value, sensitive, cx));
        window.push_notification(tr("Copied to clipboard"), cx);
    }

    fn empty_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        settings::empty_trash(self.state.clone(), window, cx);
    }

    fn reclaim_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
    }

    /// Shows the message the last unlock left, such as passkeys that became logins.
    fn show_notice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(notice) = self.state.update(cx, |s, _| s.take_notice()) {
            window.push_notification(notice, cx);
        }
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        // AppState owns the flag (the View menu reads it) and emits
        // `AppEvent::ToggleSidebar`, which re-renders this view.
        self.state.update(cx, |s, cx| s.toggle_sidebar(cx));
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.focus(window, cx));
    }

    pub fn new_item(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let category = match self.filter {
            Filter::Category(c) => c,
            _ => Category::Login,
        };
        if self.filter == Filter::Trash {
            self.filter = Filter::All;
            self.recompute(cx);
        }
        self.set_selected(None, cx);
        self.detail
            .update(cx, |d, cx| d.create(category, window, cx));
        cx.notify();
    }

    fn count(&self, filter: Filter, cx: &App) -> usize {
        self.state
            .read(cx)
            .items
            .iter()
            .filter(|it| filter.matches(it))
            .count()
    }

    // ── Sidebar ────────────────────────────────────────────────────────

    fn nav_row(
        &self,
        id: impl Into<SharedString>,
        icon: &str,
        icon_color: Hsla,
        label: SharedString,
        filter: Filter,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = *Palette::get(cx);
        let active = self.filter == filter;
        let count = self.count(filter, cx);
        let collapsed = self.state.read(cx).sidebar_collapsed;
        let id: SharedString = id.into();
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2p5()
            .h(px(36.))
            .rounded(metrics::RADIUS_MD)
            .cursor_pointer()
            .text_sm()
            .when(collapsed, |el| el.w(px(36.)).justify_center())
            .when(!collapsed, |el| el.w_full().px(px(10.)))
            // Neutral fill: the accent tint is kept for the item list's
            // selection, so the two panes do not compete.
            .when(active, |el| {
                el.bg(p.hover2)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.foreground)
            })
            .when(!active, |el| {
                el.text_color(p.muted_foreground)
                    .hover(|s| s.bg(p.hover1).text_color(p.foreground))
            })
            .child(widgets::icon(icon, px(16.), icon_color))
            .when(!collapsed, |el| {
                el.child(div().flex_1().min_w_0().truncate().child(label.clone()))
                    .child(
                        div()
                            .text_xs()
                            .when(active, |c| c.text_color(p.foreground))
                            .when(!active && count > 0, |c| c.text_color(p.muted_foreground))
                            .when(!active && count == 0, |c| {
                                c.text_color(p.muted_foreground.opacity(0.55))
                            })
                            .child(count.to_string()),
                    )
            })
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.set_filter(filter, window, cx)
            }))
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        let collapsed = self.state.read(cx).sidebar_collapsed;
        let (vaults, active_vault) = {
            let s = self.state.read(cx);
            (s.vaults.clone(), s.active_vault.clone())
        };
        let current_vault = vaults
            .iter()
            .find(|v| v.id == active_vault)
            .or_else(|| vaults.first())
            .cloned();
        let vault_name = current_vault
            .as_ref()
            .map(|v| v.name.clone())
            .unwrap_or_else(|| tr("Vault").to_string());
        let vault_icon = current_vault
            .as_ref()
            .map(|v| v.icon_name.clone())
            .unwrap_or_else(|| "vault_personal".to_string());

        let workspace = cx.entity().downgrade();
        let vault_switcher = Button::new("vault-switcher")
            .outline()
            .when(!collapsed, |b| {
                b.w_full().label(vault_name).dropdown_caret(true)
            })
            .icon(widgets::button_icon(&vault_icon))
            .tooltip(tr("Switch Vault"))
            .dropdown_menu(move |mut menu, _, _| {
                menu = menu.min_w(px(200.)).check_side(Side::Right);
                for vault in &vaults {
                    let id = vault.id.clone();
                    let active = vault.id == active_vault;
                    let workspace = workspace.clone();
                    menu = menu.item(
                        widgets::menu_item(vault.name.clone())
                            .icon(widgets::button_icon(&vault.icon_name))
                            .checked(active)
                            .on_click(move |_, window, cx| {
                                let id = id.clone();
                                let _ = workspace.update(cx, |this, cx| {
                                    this.state.update(cx, |s, cx| s.set_active_vault(id, cx));
                                    this.select(None, window, cx);
                                });
                            }),
                    );
                }
                menu
            });

        let mut nav = v_flex()
            .gap_0p5()
            .child(self.nav_row(
                "nav-all",
                "category_all",
                p.foreground,
                tr("All Items"),
                Filter::All,
                cx,
            ))
            .child(self.nav_row(
                "nav-fav",
                "star",
                p.warning,
                tr("Favorites"),
                Filter::Favorites,
                cx,
            ))
            .child(self.nav_row(
                "nav-trash",
                "category_trash",
                p.danger,
                tr("Trash"),
                Filter::Trash,
                cx,
            ));
        // The divider alone separates the categories; no heading above them.
        nav = nav.child(div().h(px(1.)).my_2().bg(p.border));
        for category in ALL_CATEGORIES {
            nav = nav.child(self.nav_row(
                format!("nav-{}", category.as_str()),
                fields::category_icon(category),
                p.categories[fields::category_tone(category)],
                tr(fields::category_label(category)),
                Filter::Category(category),
                cx,
            ));
        }

        v_flex()
            .h_full()
            .when(collapsed, |el| {
                el.w(px(52.))
                    .flex_none()
                    .border_r_1()
                    .border_color(p.border)
            })
            .when(!collapsed, |el| el.w_full())
            .bg(p.chrome)
            .child(if collapsed {
                h_flex()
                    .w_full()
                    .justify_center()
                    .px_2()
                    .py_3()
                    .border_b_1()
                    .border_color(p.border)
                    .child(vault_switcher)
            } else {
                h_flex()
                    .w_full()
                    .gap_1p5()
                    .p_3()
                    .border_b_1()
                    .border_color(p.border)
                    .child(div().flex_1().min_w_0().child(vault_switcher))
                    .child(
                        Button::new("new-vault")
                            .outline()
                            .icon(widgets::button_icon("plus"))
                            .tooltip(tr("New Vault..."))
                            .on_click(cx.listener(|this, _, window, cx| {
                                vault_form::open(this.state.clone(), None, window, cx)
                            })),
                    )
            })
            .child(
                v_flex()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .gap_0p5()
                    .child(nav),
            )
            .child(
                h_flex()
                    .py_3()
                    .px(if collapsed { px(8.) } else { px(12.) })
                    .gap_1p5()
                    .border_t_1()
                    .border_color(p.border)
                    .when(collapsed, |el| el.flex_col().items_center())
                    .child(
                        Button::new("sidebar-lock")
                            .outline()
                            .when(!collapsed, |b| b.flex_1().label(tr("Lock Vault")))
                            .icon(widgets::button_icon("lock_neutral"))
                            .tooltip(tr("Lock vault immediately (Ctrl+L)"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.update(cx, |s, cx| s.lock(cx))
                            })),
                    ),
            )
    }

    // ── Item list ──────────────────────────────────────────────────────

    fn render_rows(
        &self,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let p = *Palette::get(cx);
        let state = self.state.read(cx);
        let row_height = row_height(state);
        let compact = row_height < 60.;
        let logo_size = if compact { 34. } else { 40. };
        let img_size = if compact { 18. } else { 22. };
        let icon_size = if compact { 17. } else { 20. };
        let logo_radius = if compact { 8. } else { 10. };
        let vaults: Vec<(String, String, String)> = state
            .vaults
            .iter()
            .map(|v| (v.id.clone(), v.name.clone(), v.icon_name.clone()))
            .collect();
        let items = &state.items;
        let mut wanted_icons = Vec::new();
        let rows: Vec<gpui_kit::AnyElement> = range
            .filter_map(|row| self.visible.get(row).map(|&i| (row, items[i].clone())))
            .map(|(row, item)| {
                let selected = self.selected.as_deref() == Some(item.id.as_str());
                let tone = p.categories[fields::category_tone(item.category)];
                let id = item.id.clone();
                let subtitle = fields::subtitle(&item);
                // Scored on save; 1-49 means a weak password (0: none set).
                let weak = !item.trashed && (1..50).contains(&item.password_strength_score);
                let menu = item_menu(cx.entity().downgrade(), &item, &vaults);
                let logo = state.logo(&item.id);
                let favicon = state.favicon(&item.website_url);
                if logo.is_none() && favicon.is_none() && !item.website_url.trim().is_empty() {
                    wanted_icons.push(item.website_url.clone());
                }
                div()
                    .id(("item-row", row))
                    .h(px(row_height))
                    .px_2()
                    .py_1()
                    .child(
                        h_flex()
                            .size_full()
                            .gap(metrics::SPACE_MD)
                            .px(metrics::SPACE_MD)
                            .rounded(metrics::RADIUS_MD)
                            .cursor_pointer()
                            .when(selected, |el| el.bg(p.selection))
                            .when(!selected, |el| el.hover(|s| s.bg(p.hover1)))
                            .child(
                                div()
                                    .size(px(logo_size))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(logo_radius))
                                    .bg(tone.opacity(0.14))
                                    .child(
                                        match logo
                                            .map(|l| (l, logo_size - 6.))
                                            .or(favicon.map(|f| (f, img_size)))
                                        {
                                            Some((image, size)) => gpui_kit::img(image)
                                                .size(px(size))
                                                .into_any_element(),
                                            None => widgets::icon(
                                                fields::category_icon(item.category),
                                                px(icon_size),
                                                tone,
                                            )
                                            .into_any_element(),
                                        },
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate()
                                            .child(if item.title.is_empty() {
                                                tr("Untitled").to_string()
                                            } else {
                                                item.title.clone()
                                            }),
                                    )
                                    .when(!subtitle.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(p.muted_foreground)
                                                .truncate()
                                                .child(subtitle),
                                        )
                                    }),
                            )
                            .when(weak, |el| {
                                el.child(widgets::tag(tr("Weak"), p.warning, p.warning_bg))
                            })
                            .when(item.has_passkey(), |el| {
                                el.child(widgets::tag("Passkey", p.success, p.success_bg))
                            })
                            .when(item.has_totp, |el| {
                                el.child(widgets::tag("2FA", p.info, p.info_bg))
                            })
                            .when(item.favorite, |el| {
                                el.child(widgets::icon("star_filled", px(14.), p.warning))
                            }),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.select(Some(id.clone()), window, cx)
                    }))
                    .context_menu(menu)
                    .into_any_element()
            })
            .collect();
        if !wanted_icons.is_empty() {
            let state = self.state.clone();
            cx.defer(move |cx| state.update(cx, |s, cx| s.request_favicons(wanted_icons, cx)));
        }
        rows
    }

    fn render_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *Palette::get(cx);
        let count = self.visible.len();
        let empty_hint = if self.search.read(cx).value().trim().is_empty() {
            tr("No items yet")
        } else {
            tr("No matching items")
        };
        let searching = !self.search.read(cx).value().is_empty();
        let in_trash = self.filter == Filter::Trash;
        let workspace = cx.entity().downgrade();

        v_flex()
            .h_full()
            .w_full()
            .bg(p.background)
            .child(
                h_flex()
                    .gap_2()
                    .p_3()
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.search)
                                .prefix(widgets::icon("search", px(14.), p.muted_foreground))
                                .cleanable(true),
                        ),
                    )
                    .when(self.filter == Filter::Trash && count > 0, |el| {
                        el.child(
                            Button::new("empty-trash")
                                .danger()
                                .icon(widgets::button_icon("trash"))
                                .tooltip(tr("Empty Trash"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.empty_trash(window, cx)),
                                ),
                        )
                    })
                    .when(self.filter != Filter::Trash, |el| {
                        el.child(
                            Button::new("new-item")
                                .primary()
                                .icon(widgets::button_icon("plus"))
                                .tooltip(tr("Create new item (Ctrl+N)"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.new_item(window, cx)),
                                ),
                        )
                    }),
            )
            .child(if count == 0 {
                let empty = v_flex()
                    .id("item-list-empty")
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(widgets::icon("folder_empty", px(32.), p.muted_foreground))
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.muted_foreground)
                            .child(empty_hint),
                    );
                // An empty trash has nothing to act on.
                if in_trash && !searching {
                    empty.into_any_element()
                } else {
                    empty
                        .context_menu(empty_list_menu(workspace, !in_trash, searching))
                        .into_any_element()
                }
            } else {
                uniform_list(
                    "item-list",
                    count,
                    cx.processor(|this, range, _, cx| this.render_rows(range, cx)),
                )
                .track_scroll(&self.list_scroll)
                .flex_1()
                .py_1()
                .into_any_element()
            })
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        self.sync_visible(cx);
        if self.placeholder_lang != language() {
            self.placeholder_lang = language();
            self.search.update(cx, |input, cx| {
                input.set_placeholder(tr("Search vault... (Ctrl+F)"), window, cx)
            });
        }
        let panes = if self.state.read(cx).sidebar_collapsed {
            h_flex()
                .size_full()
                .child(self.render_sidebar(cx))
                .child(
                    div().flex_1().min_w_0().h_full().child(
                        h_resizable("workspace-list-detail")
                            .child(
                                resizable_panel()
                                    .size(px(340.))
                                    .size_range(px(260.)..px(480.))
                                    .fixed()
                                    .child(self.render_list(cx)),
                            )
                            .child(
                                resizable_panel()
                                    .size_range(px(320.)..Pixels::MAX)
                                    .child(div().size_full().child(self.detail.clone())),
                            ),
                    ),
                )
                .into_any_element()
        } else {
            h_resizable("workspace-panes")
                .child(
                    resizable_panel()
                        .size(px(232.))
                        .size_range(px(180.)..px(320.))
                        .fixed()
                        .child(self.render_sidebar(cx)),
                )
                .child(
                    resizable_panel()
                        .size(px(340.))
                        .size_range(px(260.)..px(480.))
                        .fixed()
                        .child(self.render_list(cx)),
                )
                .child(
                    resizable_panel()
                        .size_range(px(320.)..Pixels::MAX)
                        .child(div().size_full().child(self.detail.clone())),
                )
                .into_any_element()
        };

        h_flex()
            .key_context("SvmWorkspace")
            .track_focus(&self.focus_handle)
            .size_full()
            .on_action(cx.listener(|this, _: &EditItem, window, cx| {
                this.detail.update(cx, |d, cx| d.edit(window, cx))
            }))
            .on_action(cx.listener(|this, _: &SaveItem, window, cx| {
                if this.detail.read(cx).is_editing() {
                    this.detail.update(cx, |d, cx| d.save(window, cx))
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &CancelEdit, window, cx| {
                if this.detail.read(cx).is_editing() {
                    this.detail.update(cx, |d, cx| d.cancel(window, cx))
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(
                cx.listener(|this, _: &FocusSearch, window, cx| this.focus_search(window, cx)),
            )
            .on_action(cx.listener(|this, _: &NewItem, window, cx| this.new_item(window, cx)))
            .on_action(
                cx.listener(|this, _: &SelectNextItem, window, cx| this.select_step(1, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectPrevItem, window, cx| {
                    this.select_step(-1, window, cx)
                }),
            )
            .child(panes)
    }
}

/// List card height for the chosen density (68 comfortable, 52 compact).
fn row_height(state: &AppState) -> f32 {
    if state.setting_str("list_density", "comfortable") == "compact" {
        52.
    } else {
        68.
    }
}

/// The right-click menu of the list while it shows no items.
fn empty_list_menu(
    workspace: WeakEntity<Workspace>,
    can_create: bool,
    searching: bool,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |menu, _, _| {
        menu.min_w(px(210.))
            .when(can_create, |menu| {
                let workspace = workspace.clone();
                menu.item(
                    widgets::shortcut_menu_item(tr("New Item"), NewItem)
                        .icon(widgets::button_icon("plus"))
                        .on_click(move |_, window, cx| {
                            let _ = workspace.update(cx, |this, cx| this.new_item(window, cx));
                        }),
                )
            })
            .when(searching, |menu| {
                let workspace = workspace.clone();
                menu.item(
                    widgets::menu_item(tr("Clear Search"))
                        .icon(widgets::button_icon("search"))
                        .on_click(move |_, window, cx| {
                            let _ = workspace.update(cx, |this, cx| {
                                this.search
                                    .update(cx, |input, cx| input.set_value("", window, cx));
                                this.recompute(cx);
                                cx.notify();
                            });
                        }),
                )
            })
    }
}

/// The right-click menu of a list card.
fn item_menu(
    workspace: WeakEntity<Workspace>,
    item: &VaultItem,
    vaults: &[(String, String, String)],
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    let id = item.id.clone();
    let trashed = item.trashed;
    let favorite = item.favorite;
    let current_vault = item.vault_id.clone();
    let mut copies: Vec<(&'static str, &'static str, ItemAction)> = Vec::new();
    // The list holds summaries without secrets: offer secret fields by
    // category and read their value when the action runs.
    let has = |field| !fields::get(item, field).trim().is_empty();
    let offers = |field| {
        fields::fields(item.category)
            .iter()
            .any(|s| s.field == field)
    };
    if has(fields::Field::Username) {
        copies.push((
            match item.category {
                Category::Identity => "Copy Full Name",
                Category::Card => "Copy Cardholder Name",
                Category::BankAccount => "Copy Name on Account",
                _ => "Copy Username",
            },
            "copy",
            ItemAction::Copy(fields::Field::Username),
        ));
    }
    if offers(fields::Field::Password) {
        copies.push((
            "Copy Password",
            "copy",
            ItemAction::Copy(fields::Field::Password),
        ));
    }
    if offers(fields::Field::ServerConsolePassword) {
        copies.push((
            "Copy Console Password",
            "copy",
            ItemAction::Copy(fields::Field::ServerConsolePassword),
        ));
    }
    if offers(fields::Field::CardNumber) {
        copies.push((
            match item.category {
                Category::Identity => "Copy ID Number",
                _ => "Copy Card Number",
            },
            "copy",
            ItemAction::Copy(fields::Field::CardNumber),
        ));
    }
    if offers(fields::Field::CardCvv) {
        copies.push(("Copy CVV", "copy", ItemAction::Copy(fields::Field::CardCvv)));
    }
    if offers(fields::Field::CardPin) {
        copies.push(("Copy PIN", "copy", ItemAction::Copy(fields::Field::CardPin)));
    }
    for (field, label) in [
        (fields::Field::BankAccountNumber, "Copy Account Number"),
        (fields::Field::BankIban, "Copy IBAN"),
        (fields::Field::BankPin, "Copy PIN"),
        (fields::Field::WalletAddress, "Copy Wallet Address"),
        (fields::Field::WalletRecoveryPhrase, "Copy Recovery Phrase"),
        (fields::Field::WalletPin, "Copy PIN"),
    ] {
        if offers(field) {
            copies.push((label, "copy", ItemAction::Copy(field)));
        }
    }
    if item.has_totp {
        copies.push(("Copy 2FA Code", "shield_check", ItemAction::CopyTotp));
    }
    if has(fields::Field::Email) {
        copies.push(("Copy Email", "copy", ItemAction::Copy(fields::Field::Email)));
    }
    // An address that could not be told apart from free text is not a link.
    if has(fields::Field::Website) && !item.website_url.trim().contains(char::is_whitespace) {
        copies.push(("Open Website", "external_link", ItemAction::OpenWebsite));
    }
    if item.category == Category::Wifi {
        copies.push(("Show QR Code", "qr_code", ItemAction::ShowWifiQr));
    }
    let vaults = vaults.to_vec();

    move |menu, window, cx| {
        let entry = |label: SharedString, icon: Option<&str>, action: ItemAction| {
            menu_entry(workspace.clone(), id.clone(), label, icon, action)
        };
        if trashed {
            return menu
                .min_w(px(200.))
                .item(entry(tr("Restore"), None, ItemAction::Restore))
                .separator()
                .item(danger_menu_entry(
                    workspace.clone(),
                    id.clone(),
                    tr("Delete Permanently"),
                    Some("trash"),
                    ItemAction::Purge,
                ));
        }
        let mut menu = menu.min_w(px(210.));
        for (label, icon, action) in &copies {
            menu = menu.item(entry(tr(label), Some(icon), action.clone()));
        }
        if !copies.is_empty() {
            menu = menu.separator();
        }
        menu = menu
            .item(entry(tr("Edit"), Some("edit"), ItemAction::Edit))
            .item(entry(
                if favorite {
                    tr("Remove from Favorites")
                } else {
                    tr("Add to Favorites")
                },
                Some(if favorite { "star_filled" } else { "star" }),
                ItemAction::ToggleFavorite,
            ));
        let targets = vaults.clone();
        let current = current_vault.clone();
        let (move_workspace, move_id) = (workspace.clone(), id.clone());
        menu = menu.submenu_with_icon(
            Some(widgets::submenu_icon("vault_safe")),
            tr("Move to Vault"),
            window,
            cx,
            move |sub, _, _| {
                let mut sub = sub;
                let mut movable = 0;
                for (vault_id, name, icon) in &targets {
                    let icon = if icon.is_empty() {
                        "vault_personal"
                    } else {
                        icon.as_str()
                    };
                    if *vault_id == current {
                        sub = sub.item(
                            widgets::menu_item(tr_args("%1 (Current)", &[name]))
                                .icon(widgets::button_icon(icon))
                                .disabled(true),
                        );
                    } else {
                        movable += 1;
                        sub = sub.item(menu_entry(
                            move_workspace.clone(),
                            move_id.clone(),
                            name.clone().into(),
                            Some(icon),
                            ItemAction::MoveTo(vault_id.clone()),
                        ));
                    }
                }
                if movable == 0 {
                    sub = sub
                        .separator()
                        .item(widgets::menu_item(tr("No other vaults available")).disabled(true));
                }
                sub
            },
        );
        menu.separator().item(danger_menu_entry(
            workspace.clone(),
            id.clone(),
            tr("Move to Trash"),
            Some("trash"),
            ItemAction::Trash,
        ))
    }
}

fn menu_entry(
    workspace: WeakEntity<Workspace>,
    id: String,
    label: SharedString,
    icon: Option<&str>,
    action: ItemAction,
) -> PopupMenuItem {
    let entry = widgets::menu_item(label).on_click(move |_, window, cx| {
        let (id, action) = (id.clone(), action.clone());
        let _ = workspace.update(cx, |this, cx| this.item_action(id, action, window, cx));
    });
    match icon {
        Some(icon) => entry.icon(widgets::button_icon(icon)),
        None => entry,
    }
}

fn danger_menu_entry(
    workspace: WeakEntity<Workspace>,
    id: String,
    label: SharedString,
    icon: Option<&str>,
    action: ItemAction,
) -> PopupMenuItem {
    let entry = widgets::danger_menu_item(label).on_click(move |_, window, cx| {
        let (id, action) = (id.clone(), action.clone());
        let _ = workspace.update(cx, |this, cx| this.item_action(id, action, window, cx));
    });
    match icon {
        Some(icon) => entry.icon(widgets::button_icon(icon)),
        None => entry,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Switching goes through the menu, one window update per user action, as in the app.
    #[gpui_kit::test]
    fn switching_vaults_back_and_forth_shows_each_list(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::base::Root;
        use gpui_kit::test::TestWindowExt as _;

        let dir = std::env::temp_dir().join("svm-desktop-switch-vaults");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let core = crate::core::Core::open_at(&dir);
        core.create_initial_vault("Big", "correct horse battery", "recovery-key")
            .expect("vault");
        let big = core.list_vaults().vaults[0].id.clone();
        let small = core.create_vault("Small", "vault_work", "").expect("vault");
        for (vault, count) in [(&big, 40), (&small, 2)] {
            for n in 0..count {
                let item = svm_domain::VaultItem {
                    title: format!("Item {n:02}"),
                    vault_id: vault.clone(),
                    ..Default::default()
                };
                core.upsert_item(&item).expect("item");
            }
        }
        let state = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(false, cx);
            let state = AppState::for_test(core, cx);
            state.update(cx, |s, cx| s.reload_items(cx));
            state
        });
        let mut view = None;
        let window = cx.open_window(gpui_kit::size(px(1200.), px(800.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state.clone(), window, cx));
            view = Some(workspace.clone());
            Root::new(workspace, window, cx)
        });
        let workspace = view.expect("workspace");
        cx.run_until_parked();
        for (downs, vault, count) in [(2, &small, 2), (1, &big, 40), (2, &small, 2), (1, &big, 40)]
        {
            // Scrolled to the end with an item open, the state most at odds
            // with the other list.
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                workspace.update(cx, |this, cx| {
                    let last = *this.visible.last().expect("items");
                    let id = this.state.read(cx).items[last].id.clone();
                    this.select(Some(id), window, cx);
                    this.scroll_to_selected(cx);
                });
                window.render_frame(cx);
            })
            .expect("select");
            cx.run_until_parked();
            let downs = std::iter::repeat_n("down", downs);
            for step in std::iter::once("open").chain(downs).chain(["enter"]) {
                cx.update_window(window.into(), |_, window, cx| {
                    window.render_frame(cx);
                    match step {
                        "open" => window.click("vault-switcher", cx),
                        key => window.press(key, cx),
                    }
                })
                .expect("step");
                cx.run_until_parked();
            }
            let shown = cx.update(|cx| {
                (
                    state.read(cx).active_vault.clone(),
                    workspace.read(cx).visible.len(),
                )
            });
            assert_eq!(shown, (vault.clone(), count));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn right_clicking_an_empty_list_offers_to_create_or_clear(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::base::Root;
        use gpui_kit::test::TestWindowExt as _;

        let dir = std::env::temp_dir().join("svm-desktop-empty-list-menu");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let core = crate::core::Core::open_at(&dir);
        core.create_initial_vault("Empty", "correct horse battery", "recovery-key")
            .expect("vault");
        let state = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::init(false, cx);
            AppState::for_test(core, cx)
        });
        let mut view = None;
        let window = cx.open_window(gpui_kit::size(px(1200.), px(800.)), |window, cx| {
            let workspace = cx.new(|cx| Workspace::new(state.clone(), window, cx));
            view = Some(workspace.clone());
            Root::new(workspace, window, cx)
        });
        let workspace = view.expect("workspace");
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            workspace.update(cx, |this, cx| {
                this.search
                    .update(cx, |input, cx| input.set_value("nothing", window, cx))
            });
        })
        .expect("search");
        cx.run_until_parked();
        // The second entry clears the search; the first creates an item.
        for downs in [2, 1] {
            let downs = std::iter::repeat_n("down", downs);
            for step in std::iter::once("open").chain(downs).chain(["enter"]) {
                cx.update_window(window.into(), |_, window, cx| {
                    window.render_frame(cx);
                    match step {
                        "open" => {
                            // The middle of the second column.
                            let event = gpui_kit::MouseDownEvent {
                                button: gpui_kit::MouseButton::Right,
                                position: gpui_kit::point(px(400.), px(450.)),
                                click_count: 1,
                                ..Default::default()
                            };
                            window.dispatch_event(gpui_kit::PlatformInput::MouseDown(event), cx);
                        }
                        key => window.press(key, cx),
                    }
                })
                .expect("step");
                cx.run_until_parked();
            }
            cx.update(|cx| assert_eq!(workspace.read(cx).search.read(cx).value(), ""));
        }
        assert!(cx.update(|cx| workspace.read(cx).detail.read(cx).is_editing()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
