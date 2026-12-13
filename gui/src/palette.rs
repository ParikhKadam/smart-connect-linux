//! Inline Command Palette (`Ctrl+K`), Endpoint Telemetry, and static About Developer modal dialogs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::apps::App;
use crate::components::{
    hairline, secondary_button, DialogPrimitive, DialogSize,
};
use crate::theme::{IconKind, ModernIcon};
use crate::tokens::*;

#[derive(Clone)]
pub struct CommandEntry {
    pub id: String,
    pub title: String,
    pub category: String,
    pub shortcut: String,
    pub search_haystack: String,
}

impl CommandEntry {
    pub fn new(id: impl Into<String>, title: impl Into<String>, category: impl Into<String>, shortcut: impl Into<String>, extra: &str) -> Self {
        let title = title.into();
        let category = category.into();
        let search_haystack = format!("{title} {category} {extra}").to_lowercase();
        Self {
            id: id.into(),
            title,
            category,
            shortcut: shortcut.into(),
            search_haystack,
        }
    }
}

pub fn filter_commands<'a>(entries: &'a [CommandEntry], query: &str, max_idle: usize) -> Vec<&'a CommandEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return entries.iter().take(max_idle).collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    entries
        .iter()
        .filter(|e| words.iter().all(|w| e.search_haystack.contains(w)))
        .take(40)
        .collect()
}

pub fn build_app_commands(apps: &[App]) -> Vec<CommandEntry> {
    apps.iter()
        .map(|app| {
            let cat = if app.work { "App Stream · Work" } else { "App Stream" };
            CommandEntry::new(
                format!("app:{}", app.pkg),
                format!("Launch {}", app.name),
                cat,
                "Stream",
                &app.pkg,
            )
        })
        .collect()
}

/// Inline Command Palette rendered directly below the top header search input via `gtk::Overlay`.
pub struct InlineCommandPalette {
    window: adw::ApplicationWindow,
    container: gtk::Box,
    entry: gtk::Entry,
    kbd_chip: gtk::Label,
    clear_btn: gtk::Button,
    dropdown: gtk::Box,
    entries: RefCell<Vec<CommandEntry>>,
    shown_ids: RefCell<Vec<String>>,
    list: gtk::ListBox,
    scroller: gtk::ScrolledWindow,
    empty_label: gtk::Label,
    build_entries: Box<dyn Fn() -> Vec<CommandEntry>>,
    on_run: Box<dyn Fn(&str)>,
    ignore_changes: Cell<bool>,
}

impl InlineCommandPalette {
    pub fn attach(
        window: &adw::ApplicationWindow,
        overlay: &gtk::Overlay,
        container: &gtk::Box,
        entry: &gtk::Entry,
        kbd_chip: &gtk::Label,
        clear_btn: &gtk::Button,
        build_entries: impl Fn() -> Vec<CommandEntry> + 'static,
        on_run: impl Fn(&str) + 'static,
    ) -> Rc<Self> {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["sc-cmd-list"])
            .activate_on_single_click(true)
            .can_focus(false)
            .focusable(false)
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Automatic)
            .max_content_height(340)
            .propagate_natural_height(true)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .can_focus(false)
            .focusable(false)
            .child(&list)
            .build();
        let empty_label = gtk::Label::builder()
            .label("No matching commands or phone apps.")
            .css_classes(["sc-muted"])
            .margin_top(20)
            .margin_bottom(20)
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .visible(false)
            .build();

        let dropdown = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["sc-command-dropdown"])
            .can_focus(false)
            .focusable(false)
            .visible(false)
            .build();
        dropdown.append(&hairline());
        dropdown.append(&scroller);
        dropdown.append(&empty_label);
        overlay.add_overlay(&dropdown);

        {
            let d_w = dropdown.downgrade();
            let c_w = container.downgrade();
            overlay.connect_get_child_position(move |ov, widget| {
                let (Some(d), Some(c)) = (d_w.upgrade(), c_w.upgrade()) else {
                    return None;
                };
                if widget != d.upcast_ref::<gtk::Widget>() {
                    return None;
                }
                let qb = c.compute_bounds(ov)?;
                let w = qb.width().round() as i32;
                let top = (qb.y() + qb.height() - 1.0).round() as i32;
                let (_, nat_h, _, _) = d.measure(gtk::Orientation::Vertical, w);
                let max_h = (ov.height() - top - 12).max(120);
                Some(gdk::Rectangle::new(qb.x().round() as i32, top, w, nat_h.min(max_h)))
            });
        }

        let palette = Rc::new(Self {
            window: window.clone(),
            container: container.clone(),
            entry: entry.clone(),
            kbd_chip: kbd_chip.clone(),
            clear_btn: clear_btn.clone(),
            dropdown,
            entries: RefCell::new(Vec::new()),
            shown_ids: RefCell::new(Vec::new()),
            list,
            scroller,
            empty_label,
            build_entries: Box::new(build_entries),
            on_run: Box::new(on_run),
            ignore_changes: Cell::new(false),
        });

        palette.connect_signals();
        palette
    }

    pub fn is_open(&self) -> bool {
        self.dropdown.is_visible()
    }

    pub fn focus_and_open(&self) {
        self.open_with_refresh(true);
        self.entry.grab_focus();
        self.entry.select_region(0, -1);
    }

    pub fn close(&self, clear_query: bool) {
        if clear_query && !self.entry.text().is_empty() {
            self.ignore_changes.set(true);
            self.entry.set_text("");
            self.ignore_changes.set(false);
        }
        self.sync_right_controls();
        self.container.remove_css_class("search-open");
        if self.dropdown.is_visible() {
            self.dropdown.set_visible(false);
        }
        if self.entry.has_focus() {
            gtk::prelude::RootExt::set_focus(&self.window, None::<&gtk::Widget>);
        }
    }

    fn sync_right_controls(&self) {
        let empty = self.entry.text().is_empty();
        self.kbd_chip.set_visible(empty);
        self.clear_btn.set_visible(!empty);
    }

    fn show_dropdown(&self) {
        self.container.add_css_class("search-open");
        if !self.dropdown.is_visible() {
            self.dropdown.set_visible(true);
        }
        self.dropdown.queue_resize();
    }

    fn open_with_refresh(&self, force_refresh: bool) {
        if force_refresh || !self.dropdown.is_visible() {
            *self.entries.borrow_mut() = (self.build_entries)();
            self.populate(&self.entry.text());
        }
        self.show_dropdown();
    }

    fn populate(&self, query: &str) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        let entries = self.entries.borrow();
        let filtered = filter_commands(&entries, query, 10);
        let mut ids = Vec::with_capacity(filtered.len());
        for item in &filtered {
            ids.push(item.id.clone());
            let title = gtk::Label::builder()
                .label(&item.title)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["sc-cmd-title"])
                .build();
            let cat = gtk::Label::builder()
                .label(&item.category)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["caption", "sc-muted"])
                .build();
            let left = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(2)
                .hexpand(true)
                .valign(gtk::Align::Center)
                .build();
            left.append(&title);
            left.append(&cat);

            let row_box = gtk::Box::builder()
                .spacing(12)
                .css_classes(["sc-cmd-row"])
                .valign(gtk::Align::Center)
                .build();
            row_box.append(&left);
            if !item.shortcut.is_empty() {
                row_box.append(
                    &gtk::Label::builder()
                        .label(&item.shortcut)
                        .css_classes(["sc-kbd"])
                        .valign(gtk::Align::Center)
                        .build(),
                );
            }
            let row = gtk::ListBoxRow::builder()
                .child(&row_box)
                .css_classes(["sc-cmd-list-row"])
                .can_focus(false)
                .focusable(false)
                .build();
            self.list.append(&row);
        }
        *self.shown_ids.borrow_mut() = ids;
        let has_items = !filtered.is_empty();
        self.scroller.set_visible(has_items);
        self.empty_label.set_visible(!has_items);
        if let Some(first) = self.list.row_at_index(0) {
            self.list.select_row(Some(&first));
            self.scroll_row_into_view(&first);
        }
    }

    fn scroll_row_into_view(&self, row: &gtk::ListBoxRow) {
        let Some(bounds) = row.compute_bounds(&self.list) else { return };
        let vadj = self.scroller.vadjustment();
        let top = f64::from(bounds.y());
        let bottom = top + f64::from(bounds.height());
        let cur = vadj.value();
        let page = vadj.page_size();
        if page <= 0.0 {
            return;
        }
        if top < cur {
            vadj.set_value(top);
        } else if bottom > cur + page {
            vadj.set_value((bottom - page).max(0.0));
        }
    }

    fn activate_index(&self, idx: usize) {
        let cmd_id = self.shown_ids.borrow().get(idx).cloned();
        self.close(true);
        if let Some(id) = cmd_id {
            (self.on_run)(&id);
        }
    }

    fn connect_signals(self: &Rc<Self>) {
        // Click anywhere in the header search bar (icon, padding, or input) opens dropdown in place.
        let click = gtk::GestureClick::builder()
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        {
            let weak = Rc::downgrade(self);
            click.connect_pressed(move |_, _, x, y| {
                let Some(p) = weak.upgrade() else { return };
                if p.clear_btn.is_visible() {
                    if let Some(bounds) = p.clear_btn.compute_bounds(&p.container) {
                        if bounds.contains_point(&gtk::graphene::Point::new(x as f32, y as f32)) {
                            return;
                        }
                    }
                }
                p.entry.grab_focus();
                p.open_with_refresh(false);
            });
        }
        self.container.add_controller(click);

        // Clear button clears the query while staying focused inside the top search bar.
        {
            let weak = Rc::downgrade(self);
            self.clear_btn.connect_clicked(move |_| {
                let Some(p) = weak.upgrade() else { return };
                p.ignore_changes.set(true);
                p.entry.set_text("");
                p.ignore_changes.set(false);
                p.sync_right_controls();
                p.entry.grab_focus();
                p.open_with_refresh(true);
            });
        }

        // Typing filters live and pops open dropdown beneath the top search bar.
        {
            let weak = Rc::downgrade(self);
            self.entry.connect_changed(move |e| {
                let Some(p) = weak.upgrade() else { return };
                p.sync_right_controls();
                if p.ignore_changes.get() {
                    return;
                }
                if !p.dropdown.is_visible() {
                    *p.entries.borrow_mut() = (p.build_entries)();
                }
                p.populate(&e.text());
                p.show_dropdown();
            });
        }

        // Single click inside popover executes immediately without shifting focus away first.
        {
            let weak = Rc::downgrade(self);
            self.list.connect_row_activated(move |_, row| {
                let Some(p) = weak.upgrade() else { return };
                if let Ok(idx) = usize::try_from(row.index()) {
                    p.activate_index(idx);
                }
            });
        }

        // Enter key executes highlighted command.
        {
            let weak = Rc::downgrade(self);
            self.entry.connect_activate(move |_| {
                let Some(p) = weak.upgrade() else { return };
                let idx = p.list.selected_row().and_then(|r| usize::try_from(r.index()).ok()).unwrap_or(0);
                p.activate_index(idx);
            });
        }

        // Up/Down/Escape directly from the inline entry.
        let key_ctl = gtk::EventControllerKey::new();
        {
            let weak = Rc::downgrade(self);
            key_ctl.connect_key_pressed(move |_, key, _, _| {
                let Some(p) = weak.upgrade() else { return glib::Propagation::Proceed };
                if key == gdk::Key::Escape {
                    p.close(true);
                    return glib::Propagation::Stop;
                }
                if !p.dropdown.is_visible() {
                    return glib::Propagation::Proceed;
                }
                let len = p.shown_ids.borrow().len() as i32;
                if len <= 0 {
                    return glib::Propagation::Proceed;
                }
                let cur = p.list.selected_row().map_or(0, |r| r.index());
                let next = match key {
                    gdk::Key::Down => Some((cur + 1).min(len - 1)),
                    gdk::Key::Up => Some((cur - 1).max(0)),
                    _ => None,
                };
                if let Some(idx) = next {
                    if let Some(row) = p.list.row_at_index(idx) {
                        p.list.select_row(Some(&row));
                        p.scroll_row_into_view(&row);
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        self.entry.add_controller(key_ctl);

        // Clicking anywhere outside the search bar & dropdown closes cleanly.
        let outside_click = gtk::GestureClick::builder()
            .button(0)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        {
            let weak = Rc::downgrade(self);
            outside_click.connect_pressed(move |_, _, x, y| {
                let Some(p) = weak.upgrade() else { return };
                if !p.is_open() && !p.entry.has_focus() {
                    return;
                }
                let pt = gtk::graphene::Point::new(x as f32, y as f32);
                if p.container.compute_bounds(&p.window).is_some_and(|b| b.contains_point(&pt)) {
                    return;
                }
                if p.dropdown.is_visible() && p.dropdown.compute_bounds(&p.window).is_some_and(|b| b.contains_point(&pt)) {
                    return;
                }
                p.close(false);
            });
        }
        self.window.add_controller(outside_click);

        // Alt-tabbing or deactivating the window dismisses the dropdown.
        {
            let weak = Rc::downgrade(self);
            self.window.connect_is_active_notify(move |win| {
                if !win.is_active() {
                    if let Some(p) = weak.upgrade() {
                        if p.is_open() {
                            p.close(false);
                        }
                    }
                }
            });
        }

        // Tabbing focus away from the search bar closes the dropdown.
        {
            let weak = Rc::downgrade(self);
            self.window.connect_focus_widget_notify(move |win| {
                let Some(p) = weak.upgrade() else { return };
                if !p.is_open() {
                    return;
                }
                let still_in_search = gtk::prelude::GtkWindowExt::focus(win).is_some_and(|w| {
                    w == p.entry || w.is_ancestor(&p.container) || w.is_ancestor(&p.dropdown)
                });
                if !still_in_search {
                    p.close(false);
                }
            });
        }
    }
}

/// Presents a compact, truthful Endpoint Telemetry modal.
pub fn present_telemetry_dialog(parent: &impl IsA<gtk::Widget>, rows: &[(&str, String)]) {
    let dialog = adw::Dialog::builder()
        .content_width(450)
        .can_close(true)
        .css_classes(["sc-dialog"])
        .build();

    let title_row = gtk::Box::builder().spacing(10).build();
    let title_ic = ModernIcon::new(IconKind::Smartphone, 18);
    title_row.append(title_ic.widget());
    title_row.append(&gtk::Label::builder().label("Endpoint Telemetry").xalign(0.0).hexpand(true).css_classes(["heading"]).build());
    let close_ic = ModernIcon::new(IconKind::Close, 16);
    let close_btn = gtk::Button::builder()
        .child(close_ic.widget())
        .css_classes(["sc-btn-ghost"])
        .tooltip_text("Close")
        .build();
    title_row.append(&close_btn);

    let table = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .css_classes(["sc-bento"])
        .build();
    for (idx, (key, value)) in rows.iter().enumerate() {
        if idx > 0 {
            table.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        let k_lbl = gtk::Label::builder()
            .label(*key)
            .xalign(0.0)
            .css_classes(["sc-overline"])
            .build();
        let v_lbl = gtk::Label::builder()
            .label(value)
            .xalign(1.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .selectable(true)
            .css_classes(["sc-mono", "caption"])
            .build();
        let r = gtk::Box::builder()
            .spacing(16)
            .margin_top(10)
            .margin_bottom(10)
            .margin_start(14)
            .margin_end(14)
            .build();
        r.append(&k_lbl);
        r.append(&v_lbl);
        table.append(&r);
    }

    let done_btn = gtk::Button::builder()
        .label("Close")
        .halign(gtk::Align::End)
        .css_classes(["sc-btn-primary"])
        .build();

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(16)
        .margin_top(20)
        .margin_bottom(20)
        .margin_start(20)
        .margin_end(20)
        .build();
    content.append(&title_row);
    content.append(&table);
    content.append(&done_btn);

    let dlg = dialog.downgrade();
    close_btn.connect_clicked(move |_| {
        if let Some(d) = dlg.upgrade() {
            d.close();
        }
    });
    let dlg = dialog.downgrade();
    done_btn.connect_clicked(move |_| {
        if let Some(d) = dlg.upgrade() {
            d.close();
        }
    });

    dialog.set_child(Some(&content));
    dialog.present(Some(parent));
}

const GITHUB_LOGIN: &str = "Lalitmukesh69";
const DEVELOPER_AVATAR_BYTES: &[u8] = include_bytes!("../assets/developer-avatar.jpg");

thread_local! {
    static CACHED_DEVELOPER_AVATAR: RefCell<Option<gdk::Texture>> = const { RefCell::new(None) };
}

fn developer_avatar_texture() -> Option<gdk::Texture> {
    CACHED_DEVELOPER_AVATAR.with(|cell| {
        if let Some(tex) = cell.borrow().as_ref() {
            return Some(tex.clone());
        }
        let bytes = glib::Bytes::from_static(DEVELOPER_AVATAR_BYTES);
        let tex = gdk::Texture::from_bytes(&bytes).ok()?;
        *cell.borrow_mut() = Some(tex.clone());
        Some(tex)
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeveloperProfile {
    pub login: String,
    pub name: String,
    pub html_url: String,
    pub bio: String,
    pub company: String,
    pub location: String,
    pub blog: String,
    pub twitter_username: String,
}

impl Default for DeveloperProfile {
    fn default() -> Self {
        Self::snapshot()
    }
}

impl DeveloperProfile {
    /// Static bundled developer profile shown instantaneously in "About the developer".
    pub fn snapshot() -> Self {
        Self {
            login: GITHUB_LOGIN.into(),
            name: "Lalit mukesh".into(),
            html_url: "https://github.com/Lalitmukesh69".into(),
            bio: "I'm a Ai Software engineer and full stack developer based in Berlin. I love building web apps, AI agent products, automations, and open-source projects.".into(),
            company: "IRM".into(),
            location: "Berlin".into(),
            blog: "lm3.tech".into(),
            twitter_username: "lalit73483".into(),
        }
    }

    pub fn website_url(&self) -> Option<String> {
        normalize_web_url(&self.blog)
    }

    pub fn twitter_url(&self) -> Option<String> {
        let handle = self.twitter_username.trim().trim_start_matches('@');
        (!handle.is_empty()).then(|| format!("https://x.com/{handle}"))
    }
}

pub fn normalize_web_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        Some(trimmed.to_owned())
    } else {
        Some(format!("https://{trimmed}"))
    }
}

fn platform_link_button(
    platform_icon: IconKind,
    label: &str,
    url: &str,
    tooltip: &str,
    accessible_name: &str,
) -> gtk::Button {
    let row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(SPACE_2)
        .valign(gtk::Align::Center)
        .build();
    let p_ic = ModernIcon::new(platform_icon, 16);
    let lbl = gtk::Label::builder().label(label).build();
    let ext_ic = ModernIcon::new(IconKind::ExternalLink, 16);
    ext_ic.add_css_class("sc-secondary");
    row.append(p_ic.widget());
    row.append(&lbl);
    row.append(ext_ic.widget());

    let btn = gtk::Button::builder()
        .child(&row)
        .css_classes(["sc-dialog-link-btn"])
        .tooltip_text(tooltip)
        .valign(gtk::Align::Center)
        .build();
    btn.update_property(&[gtk::accessible::Property::Label(accessible_name)]);

    let url_owned = url.to_owned();
    btn.connect_clicked(move |b| {
        let win = b.root().and_downcast::<gtk::Window>();
        gtk::UriLauncher::new(&url_owned).launch(win.as_ref(), gio::Cancellable::NONE, |_| {});
    });
    btn
}

fn populate_developer_profile(
    prim: &DialogPrimitive,
    profile: &DeveloperProfile,
) {
    // 1. Profile row: compact 64x64 bundled circular avatar + text stack (left-aligned)
    let avatar = adw::Avatar::builder()
        .size(64)
        .text(&profile.name)
        .show_initials(true)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Center)
        .hexpand(false)
        .vexpand(false)
        .css_classes(["sc-dialog-avatar"])
        .build();
    if let Some(tex) = developer_avatar_texture() {
        avatar.set_custom_image(Some(&tex));
    }

    // Text stack
    let name_lbl = gtk::Label::builder()
        .label(&profile.name)
        .xalign(0.0)
        .css_classes(["sc-dialog-dev-name"])
        .build();

    let handle_str = format!("@{}", profile.login);
    let handle_url = profile.html_url.clone();
    let handle_btn = gtk::Button::builder()
        .label(&handle_str)
        .css_classes(["flat", "sc-dialog-dev-handle"])
        .halign(gtk::Align::Start)
        .tooltip_text(format!("View GitHub profile ({})", profile.html_url))
        .build();
    handle_btn.update_property(&[gtk::accessible::Property::Label(
        &format!("GitHub handle @{}, opens in browser", profile.login),
    )]);
    handle_btn.connect_clicked(move |b| {
        let win = b.root().and_downcast::<gtk::Window>();
        gtk::UriLauncher::new(&handle_url).launch(win.as_ref(), gio::Cancellable::NONE, |_| {});
    });

    let meta_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .valign(gtk::Align::Center)
        .build();

    if !profile.location.is_empty() {
        let pin = ModernIcon::new(IconKind::MapPin, 16);
        pin.add_css_class("sc-secondary");
        let loc_lbl = gtk::Label::builder().label(&profile.location).css_classes(["sc-dialog-dev-meta"]).build();
        meta_box.append(pin.widget());
        meta_box.append(&loc_lbl);
    }
    if !profile.location.is_empty() && !profile.company.is_empty() {
        let dot_sep = gtk::Label::builder().label("·").css_classes(["sc-dialog-dev-meta"]).build();
        meta_box.append(&dot_sep);
    }
    if !profile.company.is_empty() {
        let bld = ModernIcon::new(IconKind::Building, 16);
        bld.add_css_class("sc-secondary");
        let comp_lbl = gtk::Label::builder().label(&profile.company).css_classes(["sc-dialog-dev-meta"]).build();
        meta_box.append(bld.widget());
        meta_box.append(&comp_lbl);
    }

    let text_stack = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    text_stack.append(&name_lbl);
    text_stack.append(&handle_btn);
    if !profile.location.is_empty() || !profile.company.is_empty() {
        text_stack.append(&meta_box);
    }

    let profile_row = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(16)
        .valign(gtk::Align::Center)
        .build();
    profile_row.append(&avatar);
    profile_row.append(&text_stack);
    prim.body_box.append(&profile_row);

    // 2. Bio: 14/22, full wide card width, left-aligned
    if !profile.bio.is_empty() {
        let bio_lbl = gtk::Label::builder()
            .label(&profile.bio)
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .css_classes(["sc-dialog-bio"])
            .build();
        prim.body_box.append(&bio_lbl);
    }

    // 3. Links row: secondary 36px link buttons, 8px gap
    let links_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .build();

    // GitHub
    links_box.append(&platform_link_button(
        IconKind::Github,
        "GitHub",
        &profile.html_url,
        &profile.html_url,
        "GitHub profile (opens in browser)",
    ));

    // Blog / Website
    if let Some(site) = profile.website_url() {
        let label = if profile.blog.trim().is_empty() { "Website" } else { profile.blog.trim() };
        links_box.append(&platform_link_button(
            IconKind::Globe,
            label,
            &site,
            &site,
            "Personal website (opens in browser)",
        ));
    }

    // X / Twitter
    if let Some(tw) = profile.twitter_url() {
        let handle = profile.twitter_username.trim().trim_start_matches('@');
        let label = format!("X @{handle}");
        links_box.append(&platform_link_button(
            IconKind::XLogo,
            &label,
            &tw,
            &tw,
            "X profile (opens in browser)",
        ));
    }

    prim.body_box.append(&links_box);
}

/// Builds the static, instant "About the developer" dialog primitive.
pub fn build_developer_dialog(
    dialog: Option<adw::Dialog>,
    profile: &DeveloperProfile,
) -> DialogPrimitive {
    let prim = match dialog {
        Some(d) => DialogPrimitive::with_dialog(d, DialogSize::Lg, "About the developer", None),
        None => DialogPrimitive::new(DialogSize::Lg, "About the developer", None),
    };
    prim.close_button.grab_focus();

    populate_developer_profile(&prim, profile);

    let caption_lbl = gtk::Label::builder()
        .label("Smart Connect for Linux")
        .xalign(0.0)
        .css_classes(["sc-dialog-footer-caption"])
        .build();
    prim.footer_left_caption.append(&caption_lbl);

    let close_btn = secondary_button("Close");
    let d_weak = prim.dialog.downgrade();
    close_btn.connect_clicked(move |_| {
        if let Some(d) = d_weak.upgrade() {
            d.close();
        }
    });
    prim.footer_actions.append(&close_btn);

    prim.announce(&format!("About the developer: {}", profile.name));
    prim
}

/// Presents the static, saved "About the developer" modal immediately without network requests.
pub fn present_developer_dialog(parent: &impl IsA<gtk::Widget>) {
    let profile = DeveloperProfile::snapshot();
    let prim = build_developer_dialog(None, &profile);
    prim.dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_filter_matches_words_and_limits_idle() {
        let entries = vec![
            CommandEntry::new("nav:phone", "Go to Phone — Overview", "Navigation", "^1", ""),
            CommandEntry::new("nav:apps", "Go to Apps", "Navigation", "^2", ""),
            CommandEntry::new("app:org.example.music", "Launch Echo Music", "App Stream", "Stream", "org.example.music"),
        ];
        assert_eq!(filter_commands(&entries, "", 2).len(), 2);
        let m = filter_commands(&entries, "music stream", 10);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].id, "app:org.example.music");
    }

    #[test]
    fn normalizes_developer_links_and_static_snapshot() {
        let p = DeveloperProfile::snapshot();
        assert_eq!(p.login, "Lalitmukesh69");
        assert_eq!(p.name, "Lalit mukesh");
        assert_eq!(p.location, "Berlin");
        assert_eq!(p.company, "IRM");
        assert_eq!(p.blog, "lm3.tech");
        assert_eq!(p.website_url().as_deref(), Some("https://lm3.tech"));
        assert_eq!(p.twitter_url().as_deref(), Some("https://x.com/lalit73483"));
        assert_eq!(normalize_web_url(""), None);
        assert_eq!(normalize_web_url("https://lm3.tech").as_deref(), Some("https://lm3.tech"));
    }

    #[test]
    fn bundled_developer_avatar_decodes_cleanly() {
        crate::theme::run_gtk_test(|| {
            let tex = developer_avatar_texture().expect("bundled developer avatar JPEG must decode cleanly");
            assert_eq!(tex.width(), 460);
            assert_eq!(tex.height(), 460);
        });
    }
}
