//! Integrated Settings page replacing the Preferences, Shortcuts, and About modals.
//!
//! Provides five sections (`General`, `Appearance`, `Service & diagnostics`, `Shortcuts`, `About`),
//! live Day/Night/System theme switching, Expanded/Compact sidebar control, real daemon/cache
//! diagnostics, and clean navigation back to the main workspace.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{cairo, gio, glib};

use crate::components::{page_header, page_scroller, surface, surface_row, surface_row_with_helper, toggle_switch};
use crate::icons;
use crate::lifecycle;
use crate::prefs;
use crate::theme::{self, format_display_path, overline, IconKind, ModernIcon, ThemeMode};
use crate::tokens::{self, CONTENT_MAX_WIDTH, CONTENT_PAD_BOTTOM, CONTENT_PAD_HORIZ, CONTENT_PAD_TOP, DARK_THEME, HEIGHT_BTN_MD, HEIGHT_NAV_ITEM, ICON_SIZE_NAV, LIGHT_THEME, SPACE_1, SPACE_2, SPACE_3, SPACE_4, SPACE_6, WIDTH_SIDEBAR, WIDTH_SIDEBAR_COLLAPSED};

pub const GITHUB_REPO_URL: &str = "https://github.com/Lalitmukesh69/smartconnect-Linux";

pub struct SettingsCallbacks {
    pub on_back: Box<dyn Fn()>,
    pub on_start_at_login: Box<dyn Fn(&gtk::Switch, bool)>,
    pub on_hide_on_close: Box<dyn Fn(bool)>,
    pub on_auto_update: Box<dyn Fn(bool)>,
    pub on_check_updates: Box<dyn Fn()>,
    pub on_start_service: Box<dyn Fn()>,
    pub on_open_developer: Box<dyn Fn()>,
    pub on_sidebar_compact: Box<dyn Fn(bool)>,
    pub on_toast: Box<dyn Fn(&str)>,
}

pub struct SettingsView {
    pub sidebar_root: gtk::Box,
    pub content_stack: gtk::Stack,
    header_row: gtk::Box,
    sidebar_title: gtk::Label,
    nav_buttons: Vec<(&'static str, gtk::Button, gtk::Box, gtk::Label, ModernIcon)>,
    active_tab: RefCell<&'static str>,
    // General
    start_at_login: gtk::Switch,
    keep_running: gtk::Switch,
    keep_running_helper: gtk::Label,
    auto_update: gtk::Switch,
    // Appearance
    night_switch: gtk::Switch,
    day_card: gtk::ToggleButton,
    night_card: gtk::ToggleButton,
    system_card: gtk::ToggleButton,
    day_check: ModernIcon,
    night_check: ModernIcon,
    system_check: ModernIcon,
    seg_expanded: gtk::ToggleButton,
    seg_compact: gtk::ToggleButton,
    syncing_appearance: Cell<bool>,
    syncing_general: Cell<bool>,
    // Service & diagnostics
    service_helper: gtk::Label,
    service_pill: gtk::Box,
    service_pill_dot: gtk::Box,
    service_pill_lbl: gtk::Label,
    service_start_btn: gtk::Button,
    cache_helper: gtk::Label,
    cache_clear_btn: gtk::Button,
}

impl SettingsView {
    pub fn build(has_tray: bool, compact_initial: bool, cb: SettingsCallbacks) -> Rc<Self> {
        let cb = Rc::new(cb);

        // ── Settings Sidebar ────────────────────────────────────────────────
        let back_ic = ModernIcon::new(IconKind::ArrowLeft, 18);
        let back_btn = gtk::Button::builder()
            .child(back_ic.widget())
            .css_classes(["sc-btn-icon"])
            .width_request(36)
            .height_request(36)
            .tooltip_text("Back to workspace (Esc)")
            .valign(gtk::Align::Center)
            .build();
        {
            let cb = cb.clone();
            back_btn.connect_clicked(move |_| (cb.on_back)());
        }

        let sidebar_title = gtk::Label::builder()
            .label("Settings")
            .xalign(0.0)
            .css_classes(["sc-settings-title"])
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();

        let header_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(SPACE_2)
            .margin_top(SPACE_6)
            .margin_bottom(SPACE_4)
            .margin_start(SPACE_4)
            .margin_end(SPACE_4)
            .valign(gtk::Align::Center)
            .build();
        header_row.append(&back_btn);
        header_row.append(&sidebar_title);

        let nav_specs = [
            ("general", IconKind::Sliders, "General"),
            ("appearance", IconKind::Sun, "Appearance"),
            ("diagnostics", IconKind::Activity, "Service & diagnostics"),
            ("shortcuts", IconKind::Keyboard, "Shortcuts"),
            ("about", IconKind::Info, "About"),
        ];

        let nav_col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(SPACE_1)
            .margin_start(SPACE_3)
            .margin_end(SPACE_3)
            .build();

        let mut nav_buttons = Vec::new();
        for (id, kind, title) in nav_specs {
            let icon = ModernIcon::new(kind, ICON_SIZE_NAV);
            icon.widget().set_hexpand(true);
            icon.widget().set_vexpand(true);
            icon.widget().set_halign(gtk::Align::Center);
            icon.widget().set_valign(gtk::Align::Center);
            let icon_box = gtk::Box::builder()
                .width_request(24)
                .height_request(24)
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                .hexpand(false)
                .vexpand(false)
                .build();
            icon_box.append(icon.widget());

            let lbl = gtk::Label::builder()
                .label(title)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["sc-nav-title"])
                .hexpand(true)
                .build();

            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(SPACE_3)
                .valign(gtk::Align::Center)
                .build();
            row.append(&icon_box);
            row.append(&lbl);

            let btn = gtk::Button::builder()
                .child(&row)
                .css_classes(["sc-nav-item"])
                .height_request(HEIGHT_NAV_ITEM)
                .tooltip_text(title)
                .hexpand(true)
                .build();
            nav_col.append(&btn);
            nav_buttons.push((id, btn, row, lbl, icon));
        }

        let sidebar_root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .width_request(WIDTH_SIDEBAR)
            .css_classes(["sc-sidebar"])
            .hexpand(false)
            .vexpand(true)
            .build();
        sidebar_root.append(&header_row);
        sidebar_root.append(&nav_col);

        // ── Content Stack ───────────────────────────────────────────────────
        let content_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(180)
            .hexpand(true)
            .vexpand(true)
            .build();

        // 1. General
        let (general_page, start_at_login, keep_running, keep_running_helper, auto_update) =
            build_general_page(has_tray, &cb);
        content_stack.add_named(&general_page, Some("general"));

        // 2. Appearance
        let (
            appearance_page,
            night_switch,
            day_card,
            night_card,
            system_card,
            day_check,
            night_check,
            system_check,
            seg_expanded,
            seg_compact,
        ) = build_appearance_page();
        content_stack.add_named(&appearance_page, Some("appearance"));

        // 3. Service & diagnostics
        let (
            diag_page,
            service_helper,
            service_pill,
            service_pill_dot,
            service_pill_lbl,
            service_start_btn,
            cache_helper,
            cache_clear_btn,
        ) = build_diagnostics_page(&cb);
        content_stack.add_named(&diag_page, Some("diagnostics"));

        // 4. Shortcuts
        let shortcuts_page = build_shortcuts_page();
        content_stack.add_named(&shortcuts_page, Some("shortcuts"));

        // 5. About
        let about_page = build_about_page(&cb);
        content_stack.add_named(&about_page, Some("about"));

        let view = Rc::new(Self {
            sidebar_root,
            content_stack,
            header_row,
            sidebar_title,
            nav_buttons,
            active_tab: RefCell::new("general"),
            start_at_login,
            keep_running,
            keep_running_helper,
            auto_update,
            night_switch,
            day_card,
            night_card,
            system_card,
            day_check,
            night_check,
            system_check,
            seg_expanded,
            seg_compact,
            syncing_appearance: Cell::new(false),
            syncing_general: Cell::new(false),
            service_helper,
            service_pill,
            service_pill_dot,
            service_pill_lbl,
            service_start_btn,
            cache_helper,
            cache_clear_btn,
        });

        view.connect_signals(&cb);
        view.set_compact(compact_initial);
        view.sync_from_prefs();
        view.switch_tab("general");
        view
    }

    pub fn switch_tab(self: &Rc<Self>, tab: &str) {
        let target = match tab {
            "appearance" => "appearance",
            "diagnostics" | "service" => "diagnostics",
            "shortcuts" => "shortcuts",
            "about" => "about",
            _ => "general",
        };
        *self.active_tab.borrow_mut() = target;
        self.content_stack.set_visible_child_name(target);
        for (id, btn, _, _, icon) in &self.nav_buttons {
            if *id == target {
                btn.add_css_class("active");
            } else {
                btn.remove_css_class("active");
            }
            icon.queue_draw();
        }
        if target == "diagnostics" {
            self.refresh_cache();
        }
    }

    pub fn set_compact(&self, compact: bool) {
        if compact {
            self.sidebar_root.add_css_class("collapsed");
            self.sidebar_root.set_size_request(WIDTH_SIDEBAR_COLLAPSED, -1);
            self.header_row.set_spacing(0);
            self.header_row.set_margin_start(SPACE_3);
            self.header_row.set_margin_end(SPACE_3);
            self.header_row.set_halign(gtk::Align::Center);
        } else {
            self.sidebar_root.remove_css_class("collapsed");
            self.sidebar_root.set_size_request(WIDTH_SIDEBAR, -1);
            self.header_row.set_spacing(SPACE_2);
            self.header_row.set_margin_start(SPACE_4);
            self.header_row.set_margin_end(SPACE_4);
            self.header_row.set_halign(gtk::Align::Fill);
        }
        self.sidebar_title.set_visible(!compact);
        for (_, btn, row, lbl, _) in &self.nav_buttons {
            if compact {
                btn.set_hexpand(false);
                btn.set_vexpand(false);
                btn.set_halign(gtk::Align::Center);
                btn.set_valign(gtk::Align::Center);
                btn.set_size_request(40, 40);
                row.set_hexpand(false);
                row.set_vexpand(false);
            } else {
                btn.set_hexpand(true);
                btn.set_vexpand(false);
                btn.set_halign(gtk::Align::Fill);
                btn.set_valign(gtk::Align::Start);
                btn.set_size_request(-1, HEIGHT_NAV_ITEM);
                row.set_hexpand(true);
                row.set_vexpand(false);
            }
            lbl.set_visible(!compact);
            row.set_spacing(if compact { 0 } else { SPACE_3 });
            row.set_halign(if compact { gtk::Align::Center } else { gtk::Align::Fill });
            row.set_valign(gtk::Align::Center);
        }
    }

    pub fn set_compact_state(&self, compact: bool) {
        self.set_compact(compact);
        self.syncing_appearance.set(true);
        self.seg_expanded.set_active(!compact);
        self.seg_compact.set_active(compact);
        self.syncing_appearance.set(false);
    }

    pub fn sync_from_prefs(&self) {
        let p = prefs::load();

        self.syncing_general.set(true);
        self.start_at_login.set_active(lifecycle::autostart_enabled());
        self.keep_running.set_active(p.window.hide_on_close);
        self.auto_update.set_active(p.updates.auto_check);
        self.syncing_general.set(false);

        let mode = ThemeMode::from_str(&p.appearance.theme);
        self.sync_appearance_controls(mode, p.appearance.sidebar_compact);
    }

    pub fn set_has_tray(&self, has_tray: bool) {
        self.keep_running_helper.set_label(if has_tray {
            "Closing the window hides it to the system tray instead of quitting"
        } else {
            "Closing the window keeps Smart Connect running in the background; reopen from the app launcher"
        });
    }

    pub fn refresh_diagnostics(&self, connected: bool, status_known: bool, starting: bool, socket_up: bool) {
        let (subtitle, pill_text, stopped) = if status_known && connected {
            ("Connected to your phone", Some("Connected"), false)
        } else if status_known {
            ("Running · phone disconnected", Some("Running"), false)
        } else if starting {
            ("Starting…", Some("Starting"), false)
        } else if socket_up {
            ("Running", Some("Running"), false)
        } else {
            ("Stopped", None, true)
        };
        self.service_helper.set_label(subtitle);
        self.service_start_btn.set_visible(stopped);
        self.service_start_btn.set_sensitive(!starting);
        self.service_start_btn.set_label(if starting { "Starting…" } else { "Start" });

        self.service_pill.set_visible(!stopped);
        if let Some(txt) = pill_text {
            self.service_pill_lbl.set_label(txt);
            if starting {
                self.service_pill.remove_css_class("sc-status-pill-running");
                self.service_pill.add_css_class("sc-status-pill-stopped");
                self.service_pill_dot.remove_css_class("sc-status-pill-dot");
                self.service_pill_dot.add_css_class("sc-status-pill-dot-off");
            } else {
                self.service_pill.remove_css_class("sc-status-pill-stopped");
                self.service_pill.add_css_class("sc-status-pill-running");
                self.service_pill_dot.remove_css_class("sc-status-pill-dot-off");
                self.service_pill_dot.add_css_class("sc-status-pill-dot");
            }
        }
    }

    pub fn refresh_cache(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let count = gio::spawn_blocking(|| count_cached_icons(&icons::cache_dir())).await.unwrap_or(0);
            let Some(view) = weak.upgrade() else { return };
            let subtitle = match count {
                0 => "No cached icons".to_owned(),
                1 => "1 cached icon".to_owned(),
                n => format!("{n} cached icons"),
            };
            view.cache_helper.set_label(&subtitle);
            view.cache_clear_btn.set_sensitive(count > 0);
        });
    }

    pub fn revert_start_at_login(&self, active: bool) {
        self.syncing_general.set(true);
        self.start_at_login.set_active(active);
        self.syncing_general.set(false);
    }

    fn sync_appearance_controls(&self, mode: ThemeMode, compact: bool) {
        self.syncing_appearance.set(true);
        self.day_card.set_active(mode == ThemeMode::Day);
        self.night_card.set_active(mode == ThemeMode::Night);
        self.system_card.set_active(mode == ThemeMode::System);
        self.day_check.widget().set_visible(mode == ThemeMode::Day);
        self.night_check.widget().set_visible(mode == ThemeMode::Night);
        self.system_check.widget().set_visible(mode == ThemeMode::System);

        let effective_dark = match mode {
            ThemeMode::Day => false,
            ThemeMode::Night => true,
            ThemeMode::System => adw::StyleManager::default().is_dark(),
        };
        self.night_switch.set_active(effective_dark);
        self.seg_expanded.set_active(!compact);
        self.seg_compact.set_active(compact);
        self.syncing_appearance.set(false);
    }

    fn apply_theme_choice(&self, mode: ThemeMode) {
        theme::set_theme_mode(mode);
        let mut p = prefs::load();
        if p.appearance.theme != mode.as_str() {
            p.appearance.theme = mode.as_str().to_owned();
            let _ = prefs::save_gui(&p);
        }
        self.sync_appearance_controls(mode, p.appearance.sidebar_compact);
    }

    fn connect_signals(self: &Rc<Self>, cb: &Rc<SettingsCallbacks>) {
        for (id, btn, _, _, _) in &self.nav_buttons {
            let weak = Rc::downgrade(self);
            let id = *id;
            btn.connect_clicked(move |_| {
                if let Some(v) = weak.upgrade() {
                    v.switch_tab(id);
                }
            });
        }

        // General switches
        {
            let weak = Rc::downgrade(self);
            let cb = cb.clone();
            self.start_at_login.connect_active_notify(move |sw| {
                if weak.upgrade().is_some_and(|v| v.syncing_general.get()) {
                    return;
                }
                (cb.on_start_at_login)(sw, sw.is_active());
            });
        }
        {
            let weak = Rc::downgrade(self);
            let cb = cb.clone();
            self.keep_running.connect_active_notify(move |sw| {
                if weak.upgrade().is_some_and(|v| v.syncing_general.get()) {
                    return;
                }
                (cb.on_hide_on_close)(sw.is_active());
            });
        }
        {
            let weak = Rc::downgrade(self);
            let cb = cb.clone();
            self.auto_update.connect_active_notify(move |sw| {
                if weak.upgrade().is_some_and(|v| v.syncing_general.get()) {
                    return;
                }
                (cb.on_auto_update)(sw.is_active());
            });
        }

        // Appearance controls
        {
            let weak = Rc::downgrade(self);
            self.night_switch.connect_active_notify(move |sw| {
                let Some(v) = weak.upgrade() else { return };
                if v.syncing_appearance.get() {
                    return;
                }
                let next = if sw.is_active() { ThemeMode::Night } else { ThemeMode::Day };
                v.apply_theme_choice(next);
            });
        }
        for (card, mode) in [
            (&self.day_card, ThemeMode::Day),
            (&self.night_card, ThemeMode::Night),
            (&self.system_card, ThemeMode::System),
        ] {
            let weak = Rc::downgrade(self);
            card.connect_toggled(move |btn| {
                if !btn.is_active() {
                    return;
                }
                let Some(v) = weak.upgrade() else { return };
                if v.syncing_appearance.get() {
                    return;
                }
                v.apply_theme_choice(mode);
            });
        }
        for (btn, compact) in [(&self.seg_expanded, false), (&self.seg_compact, true)] {
            let weak = Rc::downgrade(self);
            let cb = cb.clone();
            btn.connect_toggled(move |b| {
                if !b.is_active() {
                    return;
                }
                let Some(v) = weak.upgrade() else { return };
                if v.syncing_appearance.get() {
                    return;
                }
                let mut p = prefs::load();
                if p.appearance.sidebar_compact != compact {
                    p.appearance.sidebar_compact = compact;
                    let _ = prefs::save_gui(&p);
                }
                v.set_compact(compact);
                (cb.on_sidebar_compact)(compact);
            });
        }

        // Diagnostics start service button
        {
            let cb = cb.clone();
            self.service_start_btn.connect_clicked(move |_| {
                (cb.on_start_service)();
            });
        }

        // Clear icon cache
        {
            let weak = Rc::downgrade(self);
            let cb = cb.clone();
            self.cache_clear_btn.connect_clicked(move |btn| {
                btn.set_sensitive(false);
                let weak = weak.clone();
                let cb = cb.clone();
                glib::spawn_future_local(async move {
                    let res = gio::spawn_blocking(|| clear_cached_icons(&icons::cache_dir()))
                        .await
                        .unwrap_or_else(|_| Err(std::io::Error::other("worker thread failed")));
                    match res {
                        Ok(n) => {
                            icons::rescan();
                            if let Some(v) = weak.upgrade() {
                                v.refresh_cache();
                            }
                            let msg = match n {
                                0 => "App icon cache is already empty".to_owned(),
                                1 => "Cleared 1 cached app icon".to_owned(),
                                n => format!("Cleared {n} cached app icons"),
                            };
                            (cb.on_toast)(&msg);
                        }
                        Err(e) => {
                            if let Some(v) = weak.upgrade() {
                                v.cache_clear_btn.set_sensitive(true);
                            }
                            (cb.on_toast)(&format!("Could not clear icon cache: {e}"));
                        }
                    }
                });
            });
        }
    }
}

// ── Page Builders ───────────────────────────────────────────────────────────

fn settings_column() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(0)
        .margin_top(CONTENT_PAD_TOP)
        .margin_bottom(CONTENT_PAD_BOTTOM)
        .margin_start(CONTENT_PAD_HORIZ)
        .margin_end(CONTENT_PAD_HORIZ)
        .build()
}

fn settings_section(label: &str, card: &impl IsA<gtk::Widget>) -> gtk::Box {
    let title = overline(label);
    let sec = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(SPACE_2)
        .margin_bottom(SPACE_6)
        .build();
    sec.append(&title);
    sec.append(card);
    sec
}

fn build_general_page(
    has_tray: bool,
    cb: &Rc<SettingsCallbacks>,
) -> (gtk::Widget, gtk::Switch, gtk::Switch, gtk::Label, gtk::Switch) {
    let (header, _, _) = page_header("General", "Startup, background behavior and updates.", None::<&gtk::Widget>);

    let start_at_login = toggle_switch(false);
    let start_row = surface_row(
        None,
        "Start at login",
        Some("Launch Smart Connect in the background when you sign in"),
        &start_at_login,
    );

    let keep_running = toggle_switch(true);
    let keep_sub = if has_tray {
        "Closing the window hides it to the system tray instead of quitting"
    } else {
        "Closing the window keeps Smart Connect running in the background; reopen from the app launcher"
    };
    let (keep_row, keep_running_helper) =
        surface_row_with_helper(None, "Keep running in background", keep_sub, &keep_running);

    let startup_card = surface();
    startup_card.append(&start_row);
    startup_card.append(&keep_row);

    let auto_update = toggle_switch(true);
    let auto_row = surface_row(
        None,
        "Automatically check for updates",
        Some("Query GitHub Releases for new versions on startup"),
        &auto_update,
    );

    let check_btn = gtk::Button::builder()
        .label("Check now")
        .css_classes(["sc-btn-secondary", "sc-btn-row-action"])
        .height_request(HEIGHT_BTN_MD)
        .valign(gtk::Align::Center)
        .build();
    {
        let cb = cb.clone();
        check_btn.connect_clicked(move |_| (cb.on_check_updates)());
    }
    let update_row = surface_row(
        None,
        "Software update",
        Some(concat!("Smart Connect v", env!("CARGO_PKG_VERSION"), " · GitHub")),
        &check_btn,
    );

    let updates_card = surface();
    updates_card.append(&auto_row);
    updates_card.append(&update_row);

    let col = settings_column();
    col.append(&header);
    col.append(&settings_section("Startup", &startup_card));
    col.append(&settings_section("Updates", &updates_card));

    (
        page_scroller(&col, CONTENT_MAX_WIDTH).upcast(),
        start_at_login,
        keep_running,
        keep_running_helper,
        auto_update,
    )
}

fn build_appearance_page() -> (
    gtk::Widget,
    gtk::Switch,
    gtk::ToggleButton,
    gtk::ToggleButton,
    gtk::ToggleButton,
    ModernIcon,
    ModernIcon,
    ModernIcon,
    gtk::ToggleButton,
    gtk::ToggleButton,
) {
    let (header, _, _) = page_header("Appearance", "Choose how Smart Connect looks on your desktop.", None::<&gtk::Widget>);

    let night_switch = toggle_switch(false);
    let night_row = surface_row(
        None,
        "Night mode",
        Some("Switch between day and night."),
        &night_switch,
    );

    let (day_card, day_check) = theme_preview_card("Day", PreviewKind::Day, None);
    let (night_card, night_check) = theme_preview_card("Night", PreviewKind::Night, Some(&day_card));
    let (system_card, system_check) = theme_preview_card("System", PreviewKind::System, Some(&day_card));

    let cards_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .homogeneous(true)
        .spacing(SPACE_3)
        .margin_top(SPACE_4)
        .margin_bottom(SPACE_4)
        .margin_start(SPACE_4)
        .margin_end(SPACE_4)
        .build();
    cards_row.append(&day_card);
    cards_row.append(&night_card);
    cards_row.append(&system_card);

    let theme_card = surface();
    theme_card.append(&night_row);
    theme_card.append(&cards_row);

    let seg_expanded = gtk::ToggleButton::builder()
        .label("Expanded")
        .css_classes(["sc-seg-btn"])
        .build();
    let seg_compact = gtk::ToggleButton::builder()
        .label("Compact")
        .group(&seg_expanded)
        .css_classes(["sc-seg-btn"])
        .build();
    let seg_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(2)
        .css_classes(["sc-seg-control"])
        .valign(gtk::Align::Center)
        .build();
    seg_box.append(&seg_expanded);
    seg_box.append(&seg_compact);

    let sidebar_row = surface_row(
        None,
        "Sidebar",
        Some("Show labels or icons only"),
        &seg_box,
    );
    let layout_card = surface();
    layout_card.append(&sidebar_row);

    let col = settings_column();
    col.append(&header);
    col.append(&settings_section("Theme", &theme_card));
    col.append(&settings_section("Layout", &layout_card));

    (
        page_scroller(&col, CONTENT_MAX_WIDTH).upcast(),
        night_switch,
        day_card,
        night_card,
        system_card,
        day_check,
        night_check,
        system_check,
        seg_expanded,
        seg_compact,
    )
}

#[derive(Clone, Copy)]
enum PreviewKind {
    Day,
    Night,
    System,
}

fn theme_preview_card(
    title: &str,
    kind: PreviewKind,
    group: Option<&gtk::ToggleButton>,
) -> (gtk::ToggleButton, ModernIcon) {
    let preview = gtk::DrawingArea::builder()
        .content_height(96)
        .hexpand(true)
        .build();
    preview.set_draw_func(move |_, cr, w, h| {
        draw_theme_preview(cr, f64::from(w), f64::from(h), kind);
    });

    let lbl = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["sc-theme-card-label"])
        .build();

    let check = ModernIcon::new(IconKind::Check, 16);
    check.add_css_class("sc-theme-card-check");
    check.widget().set_visible(false);

    let footer = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(SPACE_2)
        .valign(gtk::Align::Center)
        .margin_top(SPACE_2)
        .build();
    footer.append(&lbl);
    footer.append(check.widget());

    let inner = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(SPACE_1)
        .build();
    inner.append(&preview);
    inner.append(&footer);

    let btn = gtk::ToggleButton::builder()
        .child(&inner)
        .css_classes(["sc-theme-card"])
        .hexpand(true)
        .build();
    if let Some(g) = group {
        btn.set_group(Some(g));
    }
    (btn, check)
}

fn draw_theme_preview(cr: &cairo::Context, w: f64, h: f64, kind: PreviewKind) {
    let draw_half = |cr: &cairo::Context, pal: &tokens::ThemePalette, dark: bool| {
        rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 10.0);
        cr.set_source_rgba(pal.bg.0, pal.bg.1, pal.bg.2, 1.0);
        let _ = cr.fill();

        let pad = 8.0;
        let sb_w = (w - pad * 3.0) * 0.24;
        let sb_h = h - pad * 2.0;
        rounded_rect(cr, pad, pad, sb_w, sb_h, 5.0);
        if dark {
            cr.set_source_rgba(pal.raised.0, pal.raised.1, pal.raised.2, 1.0);
        } else {
            cr.set_source_rgba(pal.active_fill.0, pal.active_fill.1, pal.active_fill.2, 1.0);
        }
        let _ = cr.fill();

        let rx = pad * 2.0 + sb_w;
        let rw = w - rx - pad;
        let rh = (sb_h - 6.0) / 2.0;
        for ry in [pad, pad + rh + 6.0] {
            rounded_rect(cr, rx, ry, rw, rh, 5.0);
            cr.set_source_rgba(pal.surface.0, pal.surface.1, pal.surface.2, 1.0);
            let _ = cr.fill_preserve();
            if dark {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
            } else {
                cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, 1.0);
            }
            cr.set_line_width(1.0);
            let _ = cr.stroke();
        }
    };

    match kind {
        PreviewKind::Day => {
            draw_half(cr, &LIGHT_THEME, false);
        }
        PreviewKind::Night => {
            draw_half(cr, &DARK_THEME, true);
        }
        PreviewKind::System => {
            let _ = cr.save();
            cr.rectangle(0.0, 0.0, w / 2.0, h);
            cr.clip();
            draw_half(cr, &LIGHT_THEME, false);
            let _ = cr.restore();

            let _ = cr.save();
            cr.rectangle(w / 2.0, 0.0, w / 2.0, h);
            cr.clip();
            draw_half(cr, &DARK_THEME, true);
            let _ = cr.restore();
        }
    }

    rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, 10.0);
    let pal = tokens::active_palette();
    cr.set_source_rgba(pal.border.0, pal.border.1, pal.border.2, pal.border.3.max(0.14));
    cr.set_line_width(1.0);
    let _ = cr.stroke();
}

fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
    cr.close_path();
}

fn build_diagnostics_page(
    cb: &Rc<SettingsCallbacks>,
) -> (
    gtk::Widget,
    gtk::Label,
    gtk::Box,
    gtk::Box,
    gtk::Label,
    gtk::Button,
    gtk::Label,
    gtk::Button,
) {
    let (header, _, _) = page_header(
        "Service & diagnostics",
        "Background service status and local data.",
        None::<&gtk::Widget>,
    );

    let service_pill_dot = gtk::Box::builder()
        .width_request(8)
        .height_request(8)
        .valign(gtk::Align::Center)
        .css_classes(["sc-status-pill-dot"])
        .build();
    let service_pill_lbl = gtk::Label::builder().label("Running").build();
    let service_pill = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(SPACE_2)
        .valign(gtk::Align::Center)
        .css_classes(["sc-status-pill-running"])
        .build();
    service_pill.append(&service_pill_dot);
    service_pill.append(&service_pill_lbl);

    let service_start_btn = gtk::Button::builder()
        .label("Start")
        .css_classes(["sc-btn-primary", "sc-btn-row-action"])
        .height_request(HEIGHT_BTN_MD)
        .valign(gtk::Align::Center)
        .visible(false)
        .build();

    let trailing = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(SPACE_2)
        .valign(gtk::Align::Center)
        .build();
    trailing.append(&service_pill);
    trailing.append(&service_start_btn);

    let (service_row, service_helper) = surface_row_with_helper(
        None,
        "Background service (smartconnectd)",
        "Checking…",
        &trailing,
    );
    let service_card = surface();
    service_card.append(&service_row);

    let cache_clear_btn = gtk::Button::builder()
        .label("Clear")
        .css_classes(["sc-btn-secondary", "sc-btn-row-action"])
        .height_request(HEIGHT_BTN_MD)
        .valign(gtk::Align::Center)
        .build();
    let (cache_row, cache_helper) =
        surface_row_with_helper(None, "App icon cache", "No cached icons", &cache_clear_btn);

    let config_dir = prefs::config_dir();
    let config_btn = gtk::Button::builder()
        .label("Open")
        .css_classes(["sc-btn-secondary", "sc-btn-row-action"])
        .height_request(HEIGHT_BTN_MD)
        .valign(gtk::Align::Center)
        .build();
    {
        let cb = cb.clone();
        config_btn.connect_clicked(move |btn| {
            let dir = prefs::config_dir();
            let _ = std::fs::create_dir_all(&dir);
            let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&dir)));
            let win = btn.root().and_downcast::<gtk::Window>();
            let cb = cb.clone();
            launcher.launch(win.as_ref(), gio::Cancellable::NONE, move |res| {
                if let Err(e) = res {
                    if !e.matches(gtk::DialogError::Dismissed) {
                        (cb.on_toast)(&format!("Could not open folder: {e}"));
                    }
                }
            });
        });
    }
    let config_row = surface_row(
        None,
        "Configuration folder",
        Some(&format_display_path(&config_dir)),
        &config_btn,
    );

    let data_card = surface();
    data_card.append(&cache_row);
    data_card.append(&config_row);

    let col = settings_column();
    col.append(&header);
    col.append(&settings_section("Background service", &service_card));
    col.append(&settings_section("Local data", &data_card));

    (
        page_scroller(&col, CONTENT_MAX_WIDTH).upcast(),
        service_helper,
        service_pill,
        service_pill_dot,
        service_pill_lbl,
        service_start_btn,
        cache_helper,
        cache_clear_btn,
    )
}

fn build_shortcuts_page() -> gtk::Widget {
    let (header, _, _) = page_header(
        "Keyboard shortcuts",
        "Navigate faster without leaving the keyboard.",
        None::<&gtk::Widget>,
    );

    let shortcut_row = |title: &str, keys: &[&str]| -> gtk::Box {
        let box_ = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(SPACE_1)
            .valign(gtk::Align::Center)
            .build();
        for k in keys {
            let cap = gtk::Label::builder()
                .label(*k)
                .css_classes(["sc-kbd"])
                .valign(gtk::Align::Center)
                .build();
            box_.append(&cap);
        }
        surface_row(None, title, None, &box_)
    };

    let nav_card = surface();
    for (title, keys) in [
        ("Phone", &["Alt", "1"][..]),
        ("Apps", &["Alt", "2"][..]),
        ("Display", &["Alt", "3"][..]),
        ("Webcam", &["Alt", "6"][..]),
        ("Files", &["Alt", "4"][..]),
        ("Notifications", &["Alt", "5"][..]),
        ("Search phone apps", &["Ctrl", "F"][..]),
    ] {
        nav_card.append(&shortcut_row(title, keys));
    }

    let actions_card = surface();
    for (title, keys) in [
        ("Command palette", &["Ctrl", "K"][..]),
        ("Open settings", &["Ctrl", ","][..]),
        ("Toggle sidebar", &["Ctrl", "B"][..]),
        ("Pair a new phone", &["Ctrl", "Shift", "P"][..]),
        ("Keyboard shortcuts", &["Ctrl", "?"][..]),
        ("Close or hide window", &["Ctrl", "W"][..]),
        ("Quit Smart Connect", &["Ctrl", "Q"][..]),
        ("Close panels", &["Esc"][..]),
    ] {
        actions_card.append(&shortcut_row(title, keys));
    }

    let col = settings_column();
    col.append(&header);
    col.append(&settings_section("Navigation", &nav_card));
    col.append(&settings_section("Quick actions", &actions_card));

    page_scroller(&col, CONTENT_MAX_WIDTH).upcast()
}

fn build_about_page(cb: &Rc<SettingsCallbacks>) -> gtk::Widget {
    let (header, _, _) = page_header("About", "Smart Connect for Linux", None::<&gtk::Widget>);

    let check_btn = gtk::Button::builder()
        .label("Check now")
        .css_classes(["sc-btn-secondary", "sc-btn-row-action"])
        .height_request(HEIGHT_BTN_MD)
        .valign(gtk::Align::Center)
        .build();
    {
        let cb = cb.clone();
        check_btn.connect_clicked(move |_| (cb.on_check_updates)());
    }
    let version_row = surface_row(
        None,
        "Version",
        Some(concat!("Smart Connect v", env!("CARGO_PKG_VERSION"))),
        &check_btn,
    );

    let source_btn = external_link_row("Source code", "Releases and issues on GitHub");
    source_btn.connect_clicked(move |b| {
        let win = b.root().and_downcast::<gtk::Window>();
        gtk::UriLauncher::new(GITHUB_REPO_URL).launch(win.as_ref(), gio::Cancellable::NONE, |_| {});
    });

    let app_card = surface();
    app_card.append(&version_row);
    app_card.append(&source_btn);

    let dev_btn = external_link_row("Lalit mukesh", "@Lalitmukesh69 · GitHub");
    {
        let cb = cb.clone();
        dev_btn.connect_clicked(move |_| (cb.on_open_developer)());
    }
    let dev_card = surface();
    dev_card.append(&dev_btn);

    let col = settings_column();
    col.append(&header);
    col.append(&settings_section("App", &app_card));
    col.append(&settings_section("Developer", &dev_card));

    page_scroller(&col, CONTENT_MAX_WIDTH).upcast()
}

fn external_link_row(label: &str, helper: &str) -> gtk::Button {
    let icon = ModernIcon::new(IconKind::ExternalLink, 16);
    icon.add_css_class("sc-icon-muted");
    let row = surface_row(None, label, Some(helper), icon.widget());
    row.add_css_class("sc-row-interactive");
    gtk::Button::builder()
        .child(&row)
        .css_classes(["sc-btn-surface-row"])
        .hexpand(true)
        .build()
}

fn count_cached_icons(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("png") && e.path().is_file())
        .count()
}

fn clear_cached_icons(dir: &Path) -> std::io::Result<usize> {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let mut removed = 0;
    for entry in entries.filter_map(Result::ok) {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) == Some("png") && p.is_file() {
            std::fs::remove_file(&p)?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_tabs_and_compact_toggle() {
        crate::theme::run_gtk_test(|| {
            let view = SettingsView::build(
                true,
                false,
                SettingsCallbacks {
                    on_back: Box::new(|| {}),
                    on_start_at_login: Box::new(|_, _| {}),
                    on_hide_on_close: Box::new(|_| {}),
                    on_auto_update: Box::new(|_| {}),
                    on_check_updates: Box::new(|| {}),
                    on_start_service: Box::new(|| {}),
                    on_open_developer: Box::new(|| {}),
                    on_sidebar_compact: Box::new(|_| {}),
                    on_toast: Box::new(|_| {}),
                },
            );
            view.switch_tab("appearance");
            assert_eq!(view.content_stack.visible_child_name().as_deref(), Some("appearance"));
            view.switch_tab("diagnostics");
            assert_eq!(view.content_stack.visible_child_name().as_deref(), Some("diagnostics"));
            view.switch_tab("shortcuts");
            assert_eq!(view.content_stack.visible_child_name().as_deref(), Some("shortcuts"));
            view.switch_tab("about");
            assert_eq!(view.content_stack.visible_child_name().as_deref(), Some("about"));

            view.set_compact_state(true);
            assert!(view.sidebar_root.has_css_class("collapsed"));
            assert!(view.seg_compact.is_active());
            assert!(!view.seg_expanded.is_active());
            assert_eq!(view.nav_buttons[0].1.size_request(), (40, 40));

            view.set_compact_state(false);
            assert!(!view.sidebar_root.has_css_class("collapsed"));
            assert!(view.seg_expanded.is_active());
            assert!(!view.seg_compact.is_active());
            assert_eq!(view.nav_buttons[0].1.size_request(), (-1, HEIGHT_NAV_ITEM));
        });
    }
}
