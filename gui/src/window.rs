//! The main window: an Apple Pro Dark Monochrome 280px sidebar split-view with sticky 56px
//! workspace header, Phone / Apps / Display / Files / Notifications views, `Ctrl+K` Command Palette,
//! and Endpoint Telemetry sheet, driven by `smartconnectd` status events.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

use crate::apps::{self, AppsPage};
use crate::components::*;
use crate::crosscontrol::CrossControlPage;
use crate::daemon::{self, Event, Notification, Reply, Status};
use crate::display::DisplayPage;
use crate::files::FilesPage;
use crate::icons::{self, IconSlot, Query};
use crate::lastdevice::{self, LastDevice};
use crate::lifecycle::{self, Daemon};
use crate::mirror::{Exit, Mirror};
use crate::palette::{self, CommandEntry, InlineCommandPalette};
use crate::prefs;
use crate::settings::{SettingsCallbacks, SettingsView};
use crate::theme::{
    format_display_path, overline, set_dot_online, status_dot, IconKind, ModernIcon,
};
use crate::tray;
use crate::webcam::WebcamPage;

/// Single source of truth for spacing, sizing, and radius tokens (4px base scale)
#[allow(dead_code)]
pub mod space {
    pub const S1: i32 = 4;
    pub const S2: i32 = 8;
    pub const S3: i32 = 12;
    pub const S4: i32 = 16;
    pub const S5: i32 = 20;
    pub const S6: i32 = 24;
    pub const S8: i32 = 32;
    pub const S10: i32 = 40;

    pub const S1_U: u32 = 4;
    pub const S2_U: u32 = 8;
    pub const S3_U: u32 = 12;
    pub const S4_U: u32 = 16;
    pub const S5_U: u32 = 20;
    pub const S6_U: u32 = 24;
    pub const S8_U: u32 = 32;
    pub const S10_U: u32 = 40;

    pub const RADIUS_SM: i32 = 8;
    pub const RADIUS_MD: i32 = 12;
    pub const RADIUS_LG: i32 = 16;

    pub const HEIGHT_CHIP: i32 = 28;
    pub const HEIGHT_BTN_SM: i32 = 32;
    pub const HEIGHT_BTN_DEFAULT: i32 = 40;
    pub const HEIGHT_BTN_LG: i32 = 48;
    pub const HEIGHT_HEADER: i32 = 56;
    pub const ICON_TILE_SIZE: i32 = 40;
}

const TABS: [&str; 6] = ["phone", "apps", "display", "webcam", "files", "notifications"];

const SIGNAL_WORDS: [&str; 6] = ["None", "Very weak", "Weak", "Fair", "Good", "Excellent"];

fn signal_level(level: Option<i64>) -> Option<usize> {
    level.map(|l| l.clamp(0, 5) as usize)
}

fn signal_text(level: Option<i64>) -> &'static str {
    signal_level(level).map_or("—", |l| SIGNAL_WORDS[l])
}

fn wifi_summary_word(v: &LastDevice) -> &'static str {
    if !v.wifi {
        return "Off";
    }
    match signal_level(v.wifi_signal) {
        Some(5) => "Optimal",
        Some(4) => "Good",
        Some(3) => "Fair",
        Some(1 | 2) => "Weak",
        Some(0) => "None",
        Some(_) => "On",
        None => "On",
    }
}

fn signal_bars_count(level: Option<i64>) -> usize {
    match signal_level(level) {
        None | Some(0) => 0,
        Some(1) => 1,
        Some(2 | 3) => 2,
        Some(4) => 3,
        Some(_) => 4,
    }
}

fn battery_icon_kind(pct: Option<i64>, charging: bool) -> IconKind {
    IconKind::Battery {
        pct: pct.map(|b| b.clamp(0, 100) as u8),
        charging,
    }
}

fn wifi_icon_kind(v: &LastDevice) -> IconKind {
    if !v.wifi {
        return IconKind::WifiOff;
    }
    let bars = match signal_level(v.wifi_signal) {
        Some(5) => 4,
        Some(4) => 3,
        Some(2 | 3) => 2,
        Some(1) => 1,
        Some(0) => 0,
        _ => 4,
    };
    IconKind::Wifi { bars, on: true }
}

fn view_title(name: &str) -> &'static str {
    match name {
        "apps" => "Apps",
        "display" => "Display",
        "webcam" => "Webcam",
        "files" => "Files",
        "notifications" => "Notifications",
        _ => "Phone",
    }
}

fn format_connect_error(err: &str) -> String {
    let err = err.trim();
    if err.contains("isn't reachable over Wi-Fi") || err.contains("Bluetooth didn't reach it") {
        "Couldn't connect: phone unreachable.\nOpen Smart Connect on phone.".to_string()
    } else if let Some(stripped) = err.strip_prefix("Couldn't connect: ") {
        format!("Couldn't connect:\n{stripped}")
    } else {
        err.to_string()
    }
}

pub struct Ui {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    sidebar_stack: gtk::Stack,
    content_stack: gtk::Stack,
    sidebar_toggle: gtk::Button,
    root: gtk::Stack,
    /// Label under the spinner on the "connecting" page ("Connecting…" / "Starting smartconnectd…").
    connecting_label: gtk::Label,
    /// The views stack (phone, apps, display, webcam, files, notifications).
    views: gtk::Stack,
    sidebar: SidebarNav,
    settings: RefCell<Option<Rc<SettingsView>>>,
    has_tray: Cell<bool>,
    weak_ui: Rc<RefCell<Weak<Self>>>,
    narrow_bp_active: Cell<bool>,
    header: TopHeader,
    command_palette: Rc<InlineCommandPalette>,
    /// The "service isn't running" page (with the last device and a Start button).
    down: DownPage,
    phone: PhonePage,
    notifs: NotifPage,
    pair: PairDialog,
    apps: Rc<AppsPage>,
    display: Rc<DisplayPage>,
    webcam: Rc<WebcamPage>,
    cross: Rc<CrossControlPage>,
    files: Rc<FilesPage>,
    /// The system-tray item, when the desktop has a StatusNotifierHost.
    tray: Rc<RefCell<Option<tray::Tray>>>,
    /// Tracks how the daemon is running, so Quit stops the right thing.
    daemon_ctl: Rc<RefCell<Daemon>>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    status: Option<Status>,
    wallpaper: Option<String>,
    busy: bool,
    /// The daemon was just launched; keep the "Starting…" spinner until the socket answers.
    starting: bool,
    mirror: Option<Mirror>,
    /// A whole-screen mirror request to the stream host is in flight.
    mirror_pending: bool,
    show_qr: bool,
    qr_path: Option<String>,
    rows: HashMap<String, NotifRow>,
    /// Notifications cleared from this PC's list (Dismiss / Clear all).
    dismissed: HashSet<String>,
    logged_first: bool,
    /// Packages whose desktop popups the daemon suppresses (`notif_mute`); `None` until asked.
    muted: Option<Vec<String>>,
    muted_loading: bool,
    muted_rows: Vec<adw::ActionRow>,
    /// App names seen in notifications, by package (for the muted list).
    app_names: HashMap<String, String>,
    /// The last connected phone (persisted; shown while it is away or the daemon is down).
    last: LastDevice,
    /// The daemon's wallpaper value (path + `?md5`) last copied into the cache.
    copied_wallpaper: Option<String>,
    /// Connected at the previous status, to stamp and save the cache on a disconnect.
    was_connected: bool,
    /// Unix seconds of the last cache save (re-saved at most every few minutes while connected).
    last_saved: u64,
    /// Wallpaper shown on the "service isn't running" page.
    down_wallpaper: Option<String>,
    /// "Start service" was pressed and `Daemon::ensure_running` is in flight.
    service_starting: bool,
}

/// What the Phone page shows: the live phone, the last one while it is away, or the pairing prompt.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PhoneState {
    Connected,
    Disconnected,
    Unpaired,
}

/// Device switcher card in the sidebar and its popover (Paired Endpoint, Rename, Telemetry, Pair, Preferences, Connect).
struct DeviceMenu {
    button: gtk::MenuButton,
    popover: gtk::Popover,
    content: gtk::Box,
    text_col: gtk::Box,
    arrow: ModernIcon,
    dot: gtk::Box,
    label: gtk::Label,
    sub_label: gtk::Label,
    pop_active: gtk::Button,
    pop_active_name: gtk::Label,
    pop_active_check: ModernIcon,
    pop_sub: gtk::Label,
    rename: gtk::Button,
    telemetry: gtk::Button,
    pair: gtk::Button,
    prefs: gtk::Button,
    developer: gtk::Button,
    /// Connect / Disconnect, or "Start service" while the daemon is down.
    connect: gtk::Button,
}

/// Left workspace sidebar supporting expanded (240px) and compact (64px) modes.
struct SidebarNav {
    root: gtk::Box,
    brand_box: gtk::Box,
    brand_title: gtk::Label,
    top_col: gtk::Box,
    compact: Cell<bool>,
    cmd_trigger: gtk::Button,
    device: DeviceMenu,
    nav_buttons: Vec<(&'static str, gtk::Button)>,
    nav_rows: Vec<(gtk::Box, gtk::Label, gtk::Box)>,
    nav_icons: Vec<ModernIcon>,
    apps_badge: gtk::Label,
    notif_badge: gtk::Label,
    foot_bat_icon: ModernIcon,
    foot_bat_val: gtk::Label,
    foot_wifi_icon: ModernIcon,
    foot_wifi_val: gtk::Label,
    foot_bt_icon: ModernIcon,
    foot_bt_val: gtk::Label,
    foot_cta: gtk::Button,
    foot_cta_spinner: adw::Spinner,
    foot_cta_dot: gtk::Box,
    foot_cta_compact_icon: ModernIcon,
    foot_cta_label: gtk::Label,
    foot_cta_error: gtk::Label,
}

/// Sticky 56px workspace header bar with inline search bar (`Ctrl+K`) and menu controls.
struct TopHeader {
    crumb_device: gtk::Label,
    crumb_view: gtk::Label,
    status_pill: gtk::Label,
    quick_box: gtk::Box,
    quick_entry: gtk::Entry,
    kbd_chip: gtk::Label,
    hint_wrap: gtk::Box,
    quick_clear: gtk::Button,
    developer: gtk::Button,
    telemetry: gtk::Button,
    connect: gtk::Button,
    connect_spinner: adw::Spinner,
    connect_label: gtk::Label,
}

struct PhonePage {
    hero_top: gtk::Box,
    /// Either a cached phone wallpaper thumbnail OR the crisp monochrome device tile.
    thumb_box: gtk::Widget,
    thumb_stack: gtk::Stack,
    wallpaper: gtk::Picture,
    status_dot: gtk::Box,
    status_pill: gtk::Label,
    model_pill: gtk::Label,
    name_stack: gtk::Stack,
    name: gtk::Label,
    rename_btn: gtk::Button,
    rename_entry: gtk::Entry,
    rename_save: gtk::Button,
    rename_cancel: gtk::Button,
    subtitle: gtk::Label,
    mirror: gtk::Button,
    telemetry: gtk::Button,
    connect: gtk::Button,
    connect_spinner: adw::Spinner,
    connect_label: gtk::Label,
    pair: gtk::Button,
    unread_card: gtk::Button,
    unread_label: gtk::Label,
    /// 4-column Bento telemetry wrap inside the hero card.
    stats_wrap: gtk::Box,
    offline_caption: gtk::Label,
    bat_icon: ModernIcon,
    bat_val: gtk::Label,
    bat_segments: [gtk::Box; 5],
    bat_sub: gtk::Label,
    wifi_icon: ModernIcon,
    wifi_val: gtk::Label,
    wifi_bars: [gtk::Box; 4],
    wifi_sub: gtk::Label,
    cell_icon: ModernIcon,
    cell_val: gtk::Label,
    cell_bars: [gtk::Box; 4],
    cell_sub: gtk::Label,
    bt_icon: ModernIcon,
    bt_val: gtk::Label,
    bt_sub: gtk::Label,
    /// Cross Control quick-launch section.
    cross_section: gtk::Box,
    cross_btn: gtk::Button,
    cross_edge: gtk::Label,
    cross_pills: [gtk::Label; 3],
    /// System Continuity 3-column diagnostics row.
    continuity_section: gtk::Box,
    recent_icon_slot: IconSlot,
    recent_icon_stack: gtk::Stack,
    recent_name: gtk::Label,
    recent_sub: gtk::Label,
    recent_btn: gtk::Button,
    recent_pkg: RefCell<Option<String>>,
    mount_path: gtk::Label,
    mount_status: gtk::Label,
    mount_btn: gtk::Button,
    share_path: gtk::Label,
    share_status: gtk::Label,
    share_btn: gtk::Button,
    webcam_status: gtk::Label,
    webcam_btn: gtk::Button,
}

/// The root "Smart Connect service isn't running" page.
struct DownPage {
    card: gtk::Box,
    wallpaper: gtk::Picture,
    wallpaper_stack: gtk::Stack,
    name: gtk::Label,
    sub: gtk::Label,
    start: gtk::Button,
}

struct NotifPage {
    empty: gtk::Box,
    today: gtk::Box,
    clear_all: gtk::Button,
    list: gtk::ListBox,
    muted_group: adw::PreferencesGroup,
    muted: adw::ExpanderRow,
}

struct PairDialog {
    dialog: adw::Dialog,
    qr: gtk::Picture,
    qr_box: gtk::Box,
    status: gtk::Label,
    spinner: adw::Spinner,
    button: gtk::Button,
    #[allow(dead_code)]
    firewall: std::rc::Rc<crate::setup::FirewallHint>,
}

struct NotifRow {
    row: gtk::ListBoxRow,
    icon: IconSlot,
    header: gtk::Label,
    sub: gtk::Label,
    body: gtk::Label,
    reply_box: gtk::Box,
    entry: gtk::Entry,
    send: gtk::Button,
    menu: gtk::MenuButton,
    open_item: gtk::Button,
    mute_item: gtk::Button,
    data: Notification,
}

/// Shows the image at `path` (a `?md5` suffix is ignored) or the icon placeholder.
fn show_wallpaper(picture: &gtk::Picture, stack: &gtk::Stack, path: Option<&str>) {
    match path.map(|p| p.split('?').next().unwrap_or(p)).map(gdk::Texture::from_filename) {
        Some(Ok(texture)) => {
            picture.set_paintable(Some(&texture));
            stack.set_visible_child_name("picture");
        }
        _ => {
            picture.set_paintable(None::<&gdk::Paintable>);
            stack.set_visible_child_name("placeholder");
        }
    }
}

fn wallpaper_thumb(w: i32, h: i32) -> (gtk::Widget, gtk::Picture, gtk::Stack) {
    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .can_shrink(true)
        .width_request(w)
        .height_request(h)
        .css_classes(["wallpaper"])
        .overflow(gtk::Overflow::Hidden)
        .build();
    let placeholder_icon = ModernIcon::new(IconKind::Smartphone, 20);
    let placeholder = gtk::Box::builder()
        .width_request(w)
        .height_request(h)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .css_classes(["sc-icon-box"])
        .build();
    placeholder.append(placeholder_icon.widget());
    let stack = gtk::Stack::new();
    stack.add_named(&placeholder, Some("placeholder"));
    stack.add_named(&picture, Some("picture"));
    stack.set_width_request(w);
    stack.set_height_request(h);
    stack.set_halign(gtk::Align::Start);
    stack.set_valign(gtk::Align::Center);
    stack.set_hexpand(false);
    stack.set_vexpand(false);
    let tall = adw::Clamp::builder()
        .orientation(gtk::Orientation::Vertical)
        .maximum_size(h)
        .tightening_threshold(h)
        .valign(gtk::Align::Center)
        .vexpand(false)
        .child(&stack)
        .build();
    let thumb = adw::Clamp::builder()
        .orientation(gtk::Orientation::Horizontal)
        .maximum_size(w)
        .tightening_threshold(w)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Center)
        .hexpand(false)
        .vexpand(false)
        .child(&tall)
        .build();
    (thumb.upcast(), picture, stack)
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

fn set_dimmed(w: &impl IsA<gtk::Widget>, dimmed: bool) {
    set_class(w, "sc-dimmed", dimmed);
}

fn set_class(w: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        w.add_css_class(class);
    } else {
        w.remove_css_class(class);
    }
}

fn menu_item(label: &str) -> gtk::Button {
    let l = gtk::Label::builder().label(label).xalign(0.0).hexpand(true).build();
    gtk::Button::builder().css_classes(["flat", "sc-pop-item"]).child(&l).build()
}

fn pop_action_item(label: &str, icon: IconKind) -> gtk::Button {
    let l = gtk::Label::builder().label(label).xalign(0.0).hexpand(true).build();
    let img = ModernIcon::new(icon, 16);
    img.add_css_class("sc-muted");
    let row = gtk::Box::builder().spacing(8).build();
    row.append(&l);
    row.append(img.widget());
    gtk::Button::builder().css_classes(["flat", "sc-pop-item"]).child(&row).build()
}

/// Primary overflow menu (keeps standard GNOME Preferences, Shortcuts, About and explicit Quit reachable).
fn build_app_menu() -> gio::Menu {
    let pair_sec = gio::Menu::new();
    pair_sec.append(Some("Pair new phone…"), Some("win.pair"));
    pair_sec.append(Some("Command Palette…"), Some("win.command-palette"));

    let app_sec = gio::Menu::new();
    app_sec.append(Some("Endpoint Telemetry"), Some("win.telemetry"));
    app_sec.append(Some("Check for Updates…"), Some("win.check-updates"));
    app_sec.append(Some("Settings"), Some("win.preferences"));
    app_sec.append(Some("Keyboard Shortcuts"), Some("win.shortcuts"));
    app_sec.append(Some("About Developer"), Some("win.developer"));
    app_sec.append(Some("About Smart Connect"), Some("win.about"));

    let quit_sec = gio::Menu::new();
    quit_sec.append(Some("Quit"), Some("win.quit"));

    let root = gio::Menu::new();
    root.append_section(None, &pair_sec);
    root.append_section(None, &app_sec);
    root.append_section(None, &quit_sec);
    root
}

fn count_cached_icons(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("png") && e.path().is_file())
        .count()
}

impl DeviceMenu {
    fn build() -> Self {
        let phone_icon = ModernIcon::new(IconKind::Smartphone, 16);
        let icon_tile = gtk::Box::builder()
            .width_request(space::ICON_TILE_SIZE)
            .height_request(space::ICON_TILE_SIZE)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .hexpand(false)
            .vexpand(false)
            .css_classes(["sc-icon-box-sm"])
            .build();
        icon_tile.append(phone_icon.widget());
        phone_icon.widget().set_hexpand(true);
        phone_icon.widget().set_vexpand(true);

        let dot = status_dot(9, true);
        dot.set_halign(gtk::Align::End);
        dot.set_valign(gtk::Align::End);
        let icon_overlay = gtk::Overlay::builder().child(&icon_tile).build();
        icon_overlay.add_overlay(&dot);

        let label = gtk::Label::builder()
            .label("Smart Connect")
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["heading"])
            .build();
        let sub_label = gtk::Label::builder()
            .label("Connecting…")
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["sc-mono", "caption", "sc-secondary"])
            .build();
        let text_col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        text_col.append(&label);
        text_col.append(&sub_label);

        let arrow = ModernIcon::new(IconKind::ChevronDown, 16);
        arrow.add_css_class("sc-muted");
        let content = gtk::Box::builder().spacing(space::S3).build();
        content.append(&icon_overlay);
        content.append(&text_col);
        content.append(arrow.widget());

        // Popover contents
        let over = overline("Paired endpoint");
        over.set_margin_start(8);
        over.set_margin_end(8);
        over.set_margin_top(4);
        over.set_margin_bottom(2);

        let pop_phone_ic = ModernIcon::new(IconKind::Smartphone, 16);
        let pop_active_name = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let pop_active_check = ModernIcon::new(IconKind::Check, 16);
        let active_row = gtk::Box::builder().spacing(8).build();
        active_row.append(pop_phone_ic.widget());
        active_row.append(&pop_active_name);
        active_row.append(pop_active_check.widget());
        let pop_active = gtk::Button::builder().css_classes(["sc-pop-active"]).child(&active_row).build();

        let pop_sub = gtk::Label::builder()
            .xalign(0.0)
            .margin_start(8)
            .margin_end(8)
            .margin_top(2)
            .margin_bottom(2)
            .css_classes(["caption", "sc-muted", "sc-mono"])
            .build();

        let rename = pop_action_item("Rename Device…", IconKind::Edit);
        let telemetry = pop_action_item("System Telemetry…", IconKind::Activity);
        let pair = pop_action_item("Pair new phone…", IconKind::Plus);
        let prefs = pop_action_item("Settings…", IconKind::Settings);
        let developer = pop_action_item("About Developer…", IconKind::User);
        let connect = menu_item("Disconnect");

        let pop_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(3)
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(4)
            .margin_end(4)
            .build();
        pop_box.append(&over);
        pop_box.append(&pop_active);
        pop_box.append(&pop_sub);
        pop_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        pop_box.append(&rename);
        pop_box.append(&telemetry);
        pop_box.append(&pair);
        pop_box.append(&prefs);
        pop_box.append(&developer);
        pop_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        pop_box.append(&connect);

        let popover = gtk::Popover::builder().child(&pop_box).width_request(254).build();
        let button = gtk::MenuButton::builder()
            .child(&content)
            .popover(&popover)
            .height_request(56)
            .margin_bottom(space::S6)
            .css_classes(["sc-device-switcher"])
            .tooltip_text("Paired phone switcher & quick actions")
            .hexpand(true)
            .build();

        Self {
            button,
            popover,
            content,
            text_col,
            arrow,
            dot,
            label,
            sub_label,
            pop_active,
            pop_active_name,
            pop_active_check,
            pop_sub,
            rename,
            telemetry,
            pair,
            prefs,
            developer,
            connect,
        }
    }

    fn set_compact(&self, compact: bool) {
        self.text_col.set_visible(!compact);
        self.arrow.widget().set_visible(!compact);
        self.content.set_spacing(if compact { 0 } else { space::S3 });
        self.content.set_halign(if compact { gtk::Align::Center } else { gtk::Align::Fill });
    }
}

impl SidebarNav {
    fn nav_button(
        kind: IconKind,
        title: &str,
        shortcut: &str,
        tooltip: &str,
        count: Option<gtk::Label>,
    ) -> (gtk::Button, ModernIcon, gtk::Box, gtk::Label, gtk::Box) {
        let icon = ModernIcon::new(kind, crate::tokens::ICON_SIZE_NAV);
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

        let title_lbl = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["sc-nav-title"])
            .hexpand(true)
            .build();

        let right_box = gtk::Box::builder().spacing(space::S2).valign(gtk::Align::Center).build();
        if let Some(c) = count {
            right_box.append(&c);
        }
        let shortcut_lbl = gtk::Label::builder()
            .label(shortcut)
            .xalign(1.0)
            .css_classes(["sc-nav-shortcut", "sc-kbd"])
            .build();
        right_box.append(&shortcut_lbl);

        let row = gtk::Box::builder().spacing(space::S3).valign(gtk::Align::Center).build();
        row.append(&icon_box);
        row.append(&title_lbl);
        row.append(&right_box);

        let btn = gtk::Button::builder()
            .css_classes(["sc-nav-item"])
            .child(&row)
            .height_request(crate::tokens::HEIGHT_NAV_ITEM)
            .tooltip_text(tooltip)
            .hexpand(true)
            .build();
        (btn, icon, row, title_lbl, right_box)
    }

    fn build() -> Self {
        // Top 56px monochrome wide app mark + Smart Connect headline
        let brand_logo = crate::theme::brand_logo_widget(22);
        brand_logo.set_valign(gtk::Align::Center);
        brand_logo.set_halign(gtk::Align::Center);

        let brand_title = gtk::Label::builder()
            .label("Smart Connect")
            .xalign(0.0)
            .valign(gtk::Align::Center)
            .css_classes(["sc-brand-title"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .single_line_mode(true)
            .build();

        let brand_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(space::S2)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .margin_start(0)
            .build();
        brand_box.append(&brand_logo);
        brand_box.append(&brand_title);

        let brand_handle = gtk::WindowHandle::builder().child(&brand_box).hexpand(true).build();

        let brand_header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .height_request(space::HEIGHT_HEADER)
            .css_classes(["sc-sidebar-header"])
            .valign(gtk::Align::Center)
            .build();
        brand_header.append(&brand_handle);

        let device = DeviceMenu::build();

        // Dummy cmd_trigger for internal compatibility
        let cmd_trigger = gtk::Button::new();

        let apps_badge = gtk::Label::builder().css_classes(["sc-nav-count"]).visible(false).build();
        let notif_badge = gtk::Label::builder().css_classes(["sc-nav-count"]).visible(false).build();

        let (btn_phone, ic_phone, row_phone, lbl_phone, right_phone) =
            Self::nav_button(IconKind::Smartphone, "Phone", "^1", "Phone · Ctrl+1", None);
        let (btn_apps, ic_apps, row_apps, lbl_apps, right_apps) = Self::nav_button(
            IconKind::AppsGrid,
            "Apps",
            "^2",
            "Apps · Ctrl+2",
            Some(apps_badge.clone()),
        );
        let (btn_display, ic_display, row_display, lbl_display, right_display) = Self::nav_button(
            IconKind::Monitor,
            "Display",
            "^3",
            "Display · Ctrl+3",
            None,
        );
        let (btn_webcam, ic_webcam, row_webcam, lbl_webcam, right_webcam) = Self::nav_button(
            IconKind::Camera,
            "Webcam",
            "^6",
            "Webcam · Ctrl+6",
            None,
        );
        let (btn_files, ic_files, row_files, lbl_files, right_files) = Self::nav_button(
            IconKind::Folder,
            "Files",
            "^4",
            "Files · Ctrl+4",
            None,
        );
        let (btn_notifs, ic_notifs, row_notifs, lbl_notifs, right_notifs) = Self::nav_button(
            IconKind::Bell,
            "Notifications",
            "^5",
            "Notifications · Ctrl+5",
            Some(notif_badge.clone()),
        );

        let nav_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(space::S1).build();
        nav_box.append(&btn_phone);
        nav_box.append(&btn_apps);
        let divider = gtk::Box::builder().css_classes(["sc-nav-divider"]).build();
        nav_box.append(&divider);
        nav_box.append(&btn_display);
        nav_box.append(&btn_webcam);
        nav_box.append(&btn_files);
        nav_box.append(&btn_notifs);

        let nav_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&nav_box)
            .build();

        let top_col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(0)
            .margin_top(space::S4)
            .margin_bottom(space::S4)
            .margin_start(space::S4)
            .margin_end(space::S4)
            .vexpand(true)
            .build();
        top_col.append(&nav_scroll);

        // Sidebar Footer: Single Connect Control block
        let foot_cta_error = gtk::Label::builder()
            .label("Connection failed")
            .css_classes(["sc-danger-text", "caption"])
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .justify(gtk::Justification::Center)
            .xalign(0.5)
            .max_width_chars(26)
            .visible(false)
            .build();

        let foot_cta_spinner = adw::Spinner::builder().visible(false).build();
        let foot_cta_dot = status_dot(8, false);
        foot_cta_dot.set_visible(false);
        let foot_cta_compact_icon = ModernIcon::new(IconKind::Smartphone, 16);
        foot_cta_compact_icon.widget().set_visible(false);
        let foot_cta_label = gtk::Label::builder().label("Connect").build();
        let foot_cta_inner = gtk::Box::builder().spacing(space::S2).halign(gtk::Align::Center).build();
        foot_cta_inner.append(&foot_cta_spinner);
        foot_cta_inner.append(&foot_cta_dot);
        foot_cta_inner.append(foot_cta_compact_icon.widget());
        foot_cta_inner.append(&foot_cta_label);
        let foot_cta = gtk::Button::builder()
            .child(&foot_cta_inner)
            .css_classes(["sc-btn-primary"])
            .height_request(space::HEIGHT_BTN_DEFAULT)
            .hexpand(true)
            .build();

        let footer_inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(space::S2)
            .build();
        footer_inner.append(&device.button);
        footer_inner.append(&foot_cta_error);
        footer_inner.append(&foot_cta);

        let footer = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["sc-sidebar-footer"])
            .build();
        footer.append(&footer_inner);

        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .width_request(crate::tokens::WIDTH_SIDEBAR)
            .css_classes(["sc-sidebar"])
            .build();
        root.append(&brand_header);
        root.append(&top_col);
        root.append(&footer);

        Self {
            root,
            brand_box,
            brand_title,
            top_col,
            compact: Cell::new(false),
            cmd_trigger,
            device,
            nav_buttons: vec![
                ("phone", btn_phone),
                ("apps", btn_apps),
                ("display", btn_display),
                ("webcam", btn_webcam),
                ("files", btn_files),
                ("notifications", btn_notifs),
            ],
            nav_rows: vec![
                (row_phone, lbl_phone, right_phone),
                (row_apps, lbl_apps, right_apps),
                (row_display, lbl_display, right_display),
                (row_webcam, lbl_webcam, right_webcam),
                (row_files, lbl_files, right_files),
                (row_notifs, lbl_notifs, right_notifs),
            ],
            nav_icons: vec![ic_phone, ic_apps, ic_display, ic_webcam, ic_files, ic_notifs],
            apps_badge,
            notif_badge,
            foot_bat_icon: ModernIcon::new(IconKind::Battery { pct: None, charging: false }, 16),
            foot_bat_val: gtk::Label::new(None),
            foot_wifi_icon: ModernIcon::new(IconKind::WifiOff, 16),
            foot_wifi_val: gtk::Label::new(None),
            foot_bt_icon: ModernIcon::new(IconKind::Bluetooth { on: false }, 16),
            foot_bt_val: gtk::Label::new(None),
            foot_cta,
            foot_cta_spinner,
            foot_cta_dot,
            foot_cta_compact_icon,
            foot_cta_label,
            foot_cta_error,
        }
    }

    fn is_compact(&self) -> bool {
        self.compact.get()
    }

    fn set_compact(&self, compact: bool) {
        self.compact.set(compact);
        if compact {
            self.root.add_css_class("collapsed");
            self.root.set_size_request(crate::tokens::WIDTH_SIDEBAR_COLLAPSED, -1);
            self.top_col.set_margin_start(space::S3);
            self.top_col.set_margin_end(space::S3);
            self.foot_cta_error.set_visible(false);
        } else {
            self.root.remove_css_class("collapsed");
            self.root.set_size_request(crate::tokens::WIDTH_SIDEBAR, -1);
            self.top_col.set_margin_start(space::S4);
            self.top_col.set_margin_end(space::S4);
        }
        self.brand_title.set_visible(!compact);
        self.brand_box.set_spacing(if compact { 0 } else { space::S2 });
        self.brand_box.set_margin_start(0);
        self.brand_box.set_halign(if compact { gtk::Align::Center } else { gtk::Align::Fill });
        self.device.set_compact(compact);
        for ((_, btn), (row, title_lbl, right_box)) in self.nav_buttons.iter().zip(&self.nav_rows) {
            if compact {
                btn.set_hexpand(false);
                btn.set_vexpand(false);
                btn.set_halign(gtk::Align::Center);
                btn.set_valign(gtk::Align::Center);
                btn.set_size_request(space::ICON_TILE_SIZE, space::ICON_TILE_SIZE);
                row.set_hexpand(false);
                row.set_vexpand(false);
            } else {
                btn.set_hexpand(true);
                btn.set_vexpand(false);
                btn.set_halign(gtk::Align::Fill);
                btn.set_valign(gtk::Align::Start);
                btn.set_size_request(-1, crate::tokens::HEIGHT_NAV_ITEM);
                row.set_hexpand(true);
                row.set_vexpand(false);
            }
            title_lbl.set_visible(!compact);
            right_box.set_visible(!compact);
            row.set_spacing(if compact { 0 } else { space::S3 });
            row.set_halign(if compact { gtk::Align::Center } else { gtk::Align::Fill });
            row.set_valign(gtk::Align::Center);
        }
        self.sync_foot_cta_compact();
    }

    fn sync_foot_cta_compact(&self) {
        let compact = self.compact.get();
        let spinner_on = self.foot_cta_spinner.is_visible();
        let dot_on = self.foot_cta_dot.is_visible();
        self.foot_cta_label.set_visible(!compact);
        self.foot_cta_compact_icon
            .widget()
            .set_visible(compact && !spinner_on && !dot_on);
        if compact {
            let lbl = self.foot_cta_label.label();
            self.foot_cta.set_tooltip_text(Some(lbl.as_str()));
        } else {
            self.foot_cta.set_tooltip_text(None);
        }
    }

    fn set_active(&self, tab: &str, enabled: bool) {
        for ((id, btn), icon) in self.nav_buttons.iter().zip(&self.nav_icons) {
            btn.set_sensitive(enabled);
            set_class(btn, "active", enabled && *id == tab);
            icon.queue_draw();
        }
    }
}

impl TopHeader {
    fn build(sidebar_toggle: &gtk::Button, app_menu: &gtk::MenuButton) -> (Self, gtk::Widget) {
        sidebar_toggle.set_size_request(space::ICON_TILE_SIZE, space::ICON_TILE_SIZE);
        app_menu.set_size_request(space::ICON_TILE_SIZE, space::ICON_TILE_SIZE);

        let left_box = gtk::Box::builder().spacing(space::S3).valign(gtk::Align::Center).build();
        left_box.append(sidebar_toggle);

        // Centered inline Command Palette search bar (36px tall pill, collapsing below 1100px)
        let quick_ic = ModernIcon::new(IconKind::Search, 16);
        quick_ic.add_css_class("sc-icon-muted");
        let quick_entry = gtk::Entry::builder()
            .placeholder_text("Search or run a command")
            .has_frame(false)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .css_classes(["sc-header-search-entry"])
            .tooltip_text("Search or run a command (Ctrl+K)")
            .build();
        let kbd_chip = kbd_tag("Ctrl K");
        let hint_wrap = gtk::Box::builder().valign(gtk::Align::Center).build();
        hint_wrap.append(&kbd_chip);

        let clear_ic = ModernIcon::new(IconKind::Close, 14);
        let quick_clear = gtk::Button::builder()
            .child(clear_ic.widget())
            .css_classes(["sc-header-search-clear"])
            .tooltip_text("Clear search (Esc)")
            .can_focus(false)
            .focusable(false)
            .valign(gtk::Align::Center)
            .visible(false)
            .build();

        let quick_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(space::S2)
            .css_classes(["sc-header-search"])
            .tooltip_text("Search or run a command (Ctrl+K)")
            .width_request(340)
            .height_request(crate::tokens::HEIGHT_BTN_MD)
            .valign(gtk::Align::Center)
            .build();
        quick_box.append(quick_ic.widget());
        quick_box.append(&quick_entry);
        quick_box.append(&hint_wrap);
        quick_box.append(&quick_clear);

        let right_box = gtk::Box::builder().spacing(space::S2).valign(gtk::Align::Center).build();
        right_box.append(app_menu);

        let bar = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(true)
            .css_classes(["sc-header"])
            .title_widget(&quick_box)
            .build();
        bar.pack_start(&left_box);
        bar.pack_end(&right_box);

        (
            Self {
                crumb_device: gtk::Label::new(None),
                crumb_view: gtk::Label::new(None),
                status_pill: gtk::Label::new(None),
                quick_box,
                quick_entry,
                kbd_chip,
                hint_wrap,
                quick_clear,
                developer: gtk::Button::new(),
                telemetry: gtk::Button::new(),
                connect: gtk::Button::new(),
                connect_spinner: adw::Spinner::new(),
                connect_label: gtk::Label::new(None),
            },
            bar.upcast(),
        )
    }
}

impl DownPage {
    fn build() -> (Self, gtk::Widget) {
        let (thumb, wallpaper, wallpaper_stack) = wallpaper_thumb(52, 76);
        thumb.add_css_class("sc-dimmed");
        let name = gtk::Label::builder().xalign(0.0).css_classes(["heading"]).wrap(true).build();
        let sub = gtk::Label::builder().xalign(0.0).css_classes(["sc-secondary"]).wrap(true).build();
        let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(3).valign(gtk::Align::Center).build();
        text.append(&name);
        text.append(&sub);
        let card = gtk::Box::builder()
            .spacing(14)
            .halign(gtk::Align::Center)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(14)
            .margin_end(14)
            .css_classes(["sc-stat-tile"])
            .visible(false)
            .build();
        card.append(&thumb);
        card.append(&text);

        let down_ic = ModernIcon::new(IconKind::WifiOff, 20);
        let icon = gtk::Box::builder()
            .width_request(60)
            .height_request(60)
            .css_classes(["sc-icon-box"])
            .halign(gtk::Align::Center)
            .build();
        icon.append(down_ic.widget());
        down_ic.widget().set_hexpand(true);
        down_ic.widget().set_vexpand(true);
        let title = gtk::Label::builder()
            .label("Smart Connect service isn't running")
            .css_classes(["sc-view-title"])
            .wrap(true)
            .justify(gtk::Justification::Center)
            .build();
        let desc = gtk::Label::builder()
            .label("Start it to reach your phone. This window reconnects on its own once it is up.")
            .css_classes(["sc-secondary"])
            .wrap(true)
            .justify(gtk::Justification::Center)
            .max_width_chars(46)
            .build();
        let start = gtk::Button::builder()
            .label("Start service")
            .css_classes(["sc-btn-primary"])
            .halign(gtk::Align::Center)
            .build();

        let inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(32)
            .margin_bottom(32)
            .margin_start(28)
            .margin_end(28)
            .halign(gtk::Align::Center)
            .build();
        inner.append(&icon);
        inner.append(&title);
        inner.append(&desc);
        inner.append(&card);
        inner.append(&start);

        let bento = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["sc-bento"])
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .build();
        bento.append(&inner);

        let clamp = adw::Clamp::builder().maximum_size(540).child(&bento).vexpand(true).valign(gtk::Align::Center).build();
        (Self { card, wallpaper, wallpaper_stack, name, sub, start }, clamp.upcast())
    }
}

impl PhonePage {
    fn build() -> (Self, gtk::Widget) {
        // ── 1. DeviceHeader (Phone screen mockup layout, name 28/36 600, inline rename, status line, ghost Telemetry button) ──
        let (thumb_box, wallpaper, thumb_stack) = wallpaper_thumb(76, 156);
        thumb_box.add_css_class("sc-phone-frame");
        let speaker = gtk::Box::builder()
            .width_request(22)
            .height_request(4)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .margin_top(6)
            .css_classes(["sc-phone-speaker"])
            .build();
        let home_bar = gtk::Box::builder()
            .width_request(28)
            .height_request(3)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .margin_bottom(6)
            .css_classes(["sc-phone-home-bar"])
            .build();
        let phone_mockup = gtk::Overlay::builder()
            .child(&thumb_box)
            .width_request(76)
            .height_request(156)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Center)
            .hexpand(false)
            .vexpand(false)
            .build();
        phone_mockup.add_overlay(&speaker);
        phone_mockup.add_overlay(&home_bar);

        let last = lastdevice::load();
        show_wallpaper(&wallpaper, &thumb_stack, last.wallpaper_path());

        let status_dot = status_dot(8, false);
        let status_pill = gtk::Label::builder().label("Endpoint standby").build();
        let model_pill = gtk::Label::builder().css_classes(["sc-meta-text"]).visible(false).build();

        let name = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["sc-page-title"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();

        let rename_ic = ModernIcon::new(IconKind::Edit, 16);
        let rename_btn = gtk::Button::builder()
            .child(rename_ic.widget())
            .css_classes(["sc-btn-ghost"])
            .tooltip_text("Rename display nickname (saved locally on this PC)")
            .valign(gtk::Align::Center)
            .build();

        let name_view = gtk::Box::builder().spacing(space::S2).valign(gtk::Align::Center).build();
        name_view.append(&name);
        name_view.append(&rename_btn);

        let rename_entry = gtk::Entry::builder()
            .width_chars(20)
            .placeholder_text("Phone display name…")
            .css_classes(["sc-input"])
            .build();
        let save_ic = ModernIcon::new(IconKind::Check, 16);
        let rename_save = gtk::Button::builder()
            .child(save_ic.widget())
            .css_classes(["sc-btn-primary"])
            .tooltip_text("Save nickname")
            .valign(gtk::Align::Center)
            .build();
        let cancel_ic = ModernIcon::new(IconKind::Close, 16);
        let rename_cancel = gtk::Button::builder()
            .child(cancel_ic.widget())
            .css_classes(["sc-btn-secondary"])
            .tooltip_text("Cancel")
            .valign(gtk::Align::Center)
            .build();
        let name_edit = gtk::Box::builder().spacing(space::S2).valign(gtk::Align::Center).build();
        name_edit.append(&rename_entry);
        name_edit.append(&rename_save);
        name_edit.append(&rename_cancel);

        let name_stack = gtk::Stack::new();
        name_stack.add_named(&name_view, Some("display"));
        name_stack.add_named(&name_edit, Some("edit"));

        let subtitle = gtk::Label::builder()
            .label("Disconnected · Offline")
            .xalign(0.0)
            .css_classes(["sc-row-helper"])
            .build();

        let status_row = gtk::Box::builder().spacing(space::S2).valign(gtk::Align::Center).build();
        status_row.append(&status_dot);
        status_row.append(&subtitle);
        status_row.append(&model_pill);

        let id_col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        id_col.append(&name_stack);
        id_col.append(&status_row);

        let left_cluster = gtk::Box::builder()
            .spacing(space::S4)
            .hexpand(true)
            .halign(gtk::Align::Fill)
            .valign(gtk::Align::Center)
            .build();
        left_cluster.append(&phone_mockup);
        left_cluster.append(&id_col);

        // Ghost "Telemetry" secondary button on right side only
        let tel_ic = ModernIcon::new(IconKind::Activity, 16);
        let telemetry_inner = gtk::Box::builder().spacing(space::S2).valign(gtk::Align::Center).halign(gtk::Align::Center).build();
        telemetry_inner.append(tel_ic.widget());
        telemetry_inner.append(&gtk::Label::new(Some("Telemetry")));
        let telemetry = gtk::Button::builder()
            .child(&telemetry_inner)
            .css_classes(["sc-btn-ghost"])
            .height_request(space::HEIGHT_BTN_DEFAULT)
            .tooltip_text("View endpoint telemetry and paths")
            .valign(gtk::Align::Center)
            .build();

        // Hidden/compat controls (Zero extra connect buttons on Phone screen!)
        let mirror = gtk::Button::builder().visible(false).build();
        let connect_spinner = adw::Spinner::builder().visible(false).build();
        let connect_label = gtk::Label::new(None);
        let connect = gtk::Button::builder().visible(false).build();
        let pair = gtk::Button::builder().visible(false).build();

        let hero_top = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(space::S4)
            .valign(gtk::Align::Center)
            .margin_bottom(space::S8)
            .build();
        hero_top.append(&left_cluster);
        hero_top.append(&telemetry);

        // ── 2. Overview Section: ONE Surface with 4-Column Stat Strip ─────────
        let bat_segments: [gtk::Box; 5] = std::array::from_fn(|_| {
            gtk::Box::builder()
                .width_request(14)
                .height_request(4)
                .css_classes(["sc-indicator-empty"])
                .build()
        });
        let bat_bar = gtk::Box::builder().spacing(2).halign(gtk::Align::Start).valign(gtk::Align::Center).build();
        for seg in &bat_segments {
            bat_bar.append(seg);
        }
        let bat_slot = gtk::Box::builder().height_request(4).halign(gtk::Align::Start).valign(gtk::Align::Center).build();
        bat_slot.append(&bat_bar);
        let bat_sub = gtk::Label::builder().label("Offline").xalign(0.0).css_classes(["sc-meta-text"]).visible(false).build();
        let bat_icon = ModernIcon::new(IconKind::Battery { pct: None, charging: false }, 16);
        let (bat_col, bat_val, _) = stat_widget("Battery", "—", Some(&bat_slot));

        let wifi_bars = [
            gtk::Box::builder().width_request(6).height_request(4).valign(gtk::Align::End).css_classes(["sc-indicator-empty"]).build(),
            gtk::Box::builder().width_request(6).height_request(4).valign(gtk::Align::End).css_classes(["sc-indicator-empty"]).build(),
            gtk::Box::builder().width_request(6).height_request(4).valign(gtk::Align::End).css_classes(["sc-indicator-empty"]).build(),
            gtk::Box::builder().width_request(6).height_request(4).valign(gtk::Align::End).css_classes(["sc-indicator-empty"]).build(),
        ];
        let wifi_meter = gtk::Box::builder().spacing(2).height_request(4).halign(gtk::Align::Start).valign(gtk::Align::Center).build();
        for bar in &wifi_bars {
            wifi_meter.append(bar);
        }
        let wifi_sub = gtk::Label::builder().label("Offline").xalign(0.0).css_classes(["sc-meta-text"]).visible(false).build();
        let wifi_icon = ModernIcon::new(IconKind::WifiOff, 16);
        let (wifi_col, wifi_val, _) = stat_widget("Wi-Fi link", "—", Some(&wifi_meter));

        let cell_bars = [
            gtk::Box::builder().width_request(6).height_request(4).valign(gtk::Align::End).css_classes(["sc-indicator-empty"]).build(),
            gtk::Box::builder().width_request(6).height_request(4).valign(gtk::Align::End).css_classes(["sc-indicator-empty"]).build(),
            gtk::Box::builder().width_request(6).height_request(4).valign(gtk::Align::End).css_classes(["sc-indicator-empty"]).build(),
            gtk::Box::builder().width_request(6).height_request(4).valign(gtk::Align::End).css_classes(["sc-indicator-empty"]).build(),
        ];
        let cell_meter = gtk::Box::builder().spacing(2).height_request(4).halign(gtk::Align::Start).valign(gtk::Align::Center).build();
        for bar in &cell_bars {
            cell_meter.append(bar);
        }
        let cell_sub = gtk::Label::builder().label("Mobile signal").xalign(0.0).css_classes(["sc-meta-text"]).visible(false).build();
        let cell_icon = ModernIcon::new(IconKind::Cellular { bars: 0 }, 16);
        let (cell_col, cell_val, _) = stat_widget("Cellular", "—", Some(&cell_meter));

        let bt_spacer = gtk::Box::builder().height_request(4).halign(gtk::Align::Start).build();
        let bt_sub = gtk::Label::builder().label("Radio off").xalign(0.0).css_classes(["sc-meta-text"]).visible(false).build();
        let bt_icon = ModernIcon::new(IconKind::Bluetooth { on: false }, 16);
        let (bt_col, bt_val, _) = stat_widget("Bluetooth", "—", Some(&bt_spacer));

        let stats_strip = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .homogeneous(true)
            .css_classes(["sc-stat-strip"])
            .build();
        stats_strip.append(&bat_col);
        stats_strip.append(&wifi_col);
        stats_strip.append(&cell_col);
        stats_strip.append(&bt_col);

        let overview_surf = surface();
        overview_surf.append(&stats_strip);

        let offline_caption = gtk::Label::builder()
            .label("Showing last known values")
            .css_classes(["sc-row-helper", "caption"])
            .xalign(0.0)
            .margin_top(space::S2)
            .visible(false)
            .build();

        let overview_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(0)
            .build();
        overview_box.append(&overview_surf);
        overview_box.append(&offline_caption);

        let overview_section = section("Overview", None, &overview_box);

        // Compat unread card
        let unread_label = gtk::Label::new(None);
        let unread_card = gtk::Button::builder().visible(false).build();

        // ── 3. Cross Control Section: ONE Surface, ONE Row ───────────────────
        let cross_ic = ModernIcon::new(IconKind::Mouse, 20);
        cross_ic.add_css_class("sc-icon-muted");
        let cross_tile = icon_tile(cross_ic.widget());

        let cross_edge = gtk::Label::builder()
            .label("Edge: Right")
            .css_classes(["sc-meta-text"])
            .valign(gtk::Align::Center)
            .build();

        let (cross_btn, _) = navigating_row(
            Some(cross_tile.upcast_ref()),
            "Cross Control",
            Some("Shared mouse and keyboard, duplicate display or extend display"),
            Some("Edge: Right"),
        );

        let cross_surf = surface();
        cross_surf.append(&cross_btn);
        let cross_section = section("Cross Control", None, &cross_surf);

        let cross_pills = [
            gtk::Label::new(None),
            gtk::Label::new(None),
            gtk::Label::new(None),
        ];

        // ── 4. Continuity Section: ONE Surface with 3 Rows ────────────────────
        let leading_badge = |kind: IconKind| -> gtk::Box {
            let ic = ModernIcon::new(kind, 20);
            ic.add_css_class("sc-icon-muted");
            icon_tile(ic.widget())
        };

        // Row 1: Recent app stream
        let recent_icon_slot = IconSlot::new(crate::tokens::ICON_TILE_SIZE);
        let recent_placeholder = leading_badge(IconKind::AppsGrid);
        let recent_icon_stack = gtk::Stack::new();
        recent_icon_stack.set_size_request(crate::tokens::ICON_TILE_SIZE, crate::tokens::ICON_TILE_SIZE);
        recent_icon_stack.set_hexpand(false);
        recent_icon_stack.add_named(&recent_placeholder, Some("empty"));
        recent_icon_stack.add_named(recent_icon_slot.widget(), Some("app"));

        let recent_name = gtk::Label::builder().label("Recent app stream").build();
        let recent_sub = gtk::Label::builder().label("Last streamed · Ready").build();
        let recent_btn = row_action_button("Launch", false);
        let recent_row = surface_row(
            Some(recent_icon_stack.upcast_ref()),
            "Recent app stream",
            Some("Last streamed · Ready"),
            &recent_btn,
        );

        // Row 2: Mount location
        let mount_icon = leading_badge(IconKind::Folder);
        let mount_path = gtk::Label::builder().label("~/Phone").build();
        let mount_status = gtk::Label::builder().label("Auto-mount ready").build();
        let mount_btn = row_action_button("Files", false);
        let mount_row = surface_row(
            Some(mount_icon.upcast_ref()),
            "Mount location",
            Some("~/Phone · Auto-mount ready"),
            &mount_btn,
        );

        // Row 3: Shared directory
        let share_icon = leading_badge(IconKind::HardDrive);
        let share_path = gtk::Label::builder().label("~").build();
        let share_status = gtk::Label::builder().label("Starts when connected").build();
        let share_btn = row_action_button("Configure", false);
        let share_row = surface_row(
            Some(share_icon.upcast_ref()),
            "Shared directory",
            Some("~ · Starts when connected"),
            &share_btn,
        );

        // Row 4: Phone webcam
        let webcam_icon = leading_badge(IconKind::Camera);
        let webcam_btn = row_action_button("Open", false);
        let (webcam_row, webcam_status) = surface_row_with_helper(
            Some(webcam_icon.upcast_ref()),
            "Phone webcam",
            "1280×720 · 30 fps",
            &webcam_btn,
        );

        let cont_surf = surface();
        cont_surf.append(&recent_row);
        cont_surf.append(&mount_row);
        cont_surf.append(&share_row);
        cont_surf.append(&webcam_row);

        let continuity_section = section("Continuity", Some("Continuity services ready for connection"), &cont_surf);

        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(0)
            .margin_top(crate::tokens::CONTENT_PAD_TOP)
            .margin_bottom(crate::tokens::CONTENT_PAD_BOTTOM)
            .margin_start(crate::tokens::CONTENT_PAD_HORIZ)
            .margin_end(crate::tokens::CONTENT_PAD_HORIZ)
            .build();
        column.append(&hero_top);
        column.append(&overview_section);
        column.append(&cross_section);
        column.append(&continuity_section);

        let page = Self {
            hero_top,
            thumb_box,
            thumb_stack,
            wallpaper,
            status_dot,
            status_pill,
            model_pill,
            name_stack,
            name,
            rename_btn,
            rename_entry,
            rename_save,
            rename_cancel,
            subtitle,
            mirror,
            telemetry,
            connect,
            connect_spinner,
            connect_label,
            pair,
            unread_card,
            unread_label,
            stats_wrap: stats_strip,
            offline_caption,
            bat_icon,
            bat_val,
            bat_segments,
            bat_sub,
            wifi_icon,
            wifi_val,
            wifi_bars,
            wifi_sub,
            cell_icon,
            cell_val,
            cell_bars,
            cell_sub,
            bt_icon,
            bt_val,
            bt_sub,
            cross_section,
            cross_btn,
            cross_edge,
            cross_pills,
            continuity_section,
            recent_icon_slot,
            recent_icon_stack,
            recent_name,
            recent_sub,
            recent_btn,
            recent_pkg: RefCell::default(),
            mount_path,
            mount_status,
            mount_btn,
            share_path,
            share_status,
            share_btn,
            webcam_status,
            webcam_btn,
        };
        (page, page_scroller(&column, crate::tokens::CONTENT_MAX_WIDTH).upcast())
    }
}

impl NotifPage {
    fn build() -> (Self, gtk::Widget) {
        let clear_all = ghost_button("Clear all");
        clear_all.set_visible(false);

        let header = page_header("Notifications", "Alert relay center", Some(&clear_all));

        let muted = adw::ExpanderRow::builder()
            .title("Muted apps")
            .subtitle("Manage notifications muted on this PC")
            .build();
        muted.add_css_class("sc-surface");
        let muted_group = adw::PreferencesGroup::builder().visible(false).build();
        muted_group.add(&muted);

        let empty = empty_state(
            IconKind::Bell,
            "All caught up · New notifications from your phone will appear here in real time.",
        );

        let today_label = section_title("Active alerts");
        let today = gtk::Box::builder().spacing(space::S2).visible(false).build();
        today.append(&today_label);

        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["sc-surface", "sc-list-flush"])
            .visible(false)
            .build();

        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(space::S4)
            .valign(gtk::Align::Start)
            .margin_top(crate::tokens::CONTENT_PAD_TOP)
            .margin_bottom(crate::tokens::CONTENT_PAD_BOTTOM)
            .margin_start(crate::tokens::CONTENT_PAD_HORIZ)
            .margin_end(crate::tokens::CONTENT_PAD_HORIZ)
            .build();
        column.append(&header.0);
        column.append(&muted_group);
        column.append(&empty);
        column.append(&today);
        column.append(&list);

        (Self { empty, today, clear_all, list, muted_group, muted }, page_scroller(&column, crate::tokens::CONTENT_MAX_WIDTH).upcast())
    }
}

impl PairDialog {
    fn build() -> Self {
        let qr = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .width_request(200)
            .height_request(200)
            .css_classes(["qr"])
            .build();
        let qr_box = gtk::Box::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).build();
        qr_box.append(&qr);

        let steps = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).hexpand(true).valign(gtk::Align::Center).build();
        for (i, text) in ["Open Smart Connect on your phone", "Tap + and choose “Scan QR code”", "Point the camera at this code"].iter().enumerate() {
            let row = gtk::Box::builder().spacing(10).build();
            row.append(&gtk::Label::builder().label(&format!("{}", i + 1)).css_classes(["sc-tag"]).valign(gtk::Align::Start).build());
            row.append(&gtk::Label::builder().label(*text).xalign(0.0).wrap(true).build());
            steps.append(&row);
        }
        let spinner = adw::Spinner::new();
        let status = gtk::Label::builder().label("Waiting for phone…").xalign(0.0).hexpand(true).wrap(true).css_classes(["sc-secondary"]).build();
        let status_row = gtk::Box::builder().spacing(8).margin_top(4).build();
        status_row.append(&spinner);
        status_row.append(&status);
        steps.append(&status_row);

        let top = gtk::Box::builder().spacing(18).build();
        top.append(&qr_box);
        top.append(&steps);
        let button = gtk::Button::builder().label("New code").css_classes(["sc-btn-secondary"]).halign(gtk::Align::End).build();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(18)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        content.append(&top);
        let firewall = crate::setup::FirewallHint::build();
        content.append(&firewall.widget);
        content.append(&button);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        let dialog = adw::Dialog::builder().title("Pair a new phone").content_width(520).child(&toolbar).build();
        let fw = firewall.clone();
        dialog.connect_map(move |_| fw.check());
        Self { dialog, qr, qr_box, status, spinner, button, firewall }
    }
}

impl Ui {
    pub fn new(app: &adw::Application) -> Rc<Self> {
        let initial_prefs = prefs::load();
        let win_prefs = initial_prefs.window;
        let compact_initial = initial_prefs.appearance.sidebar_compact;

        let views = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(180)
            .build();
        let (phone, phone_w) = PhonePage::build();
        let (notifs, notifs_w) = NotifPage::build();
        let toasts = adw::ToastOverlay::new();
        let (apps, apps_w) = AppsPage::build(&toasts);
        let (display, display_w) = DisplayPage::build(&toasts);
        let (webcam, webcam_w) = WebcamPage::build(&toasts);
        let (cross, cross_modes, cross_position) = CrossControlPage::build(&toasts, display.clone());
        let display_column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(crate::tokens::SPACE_10)
            .valign(gtk::Align::Start)
            .margin_top(crate::tokens::CONTENT_PAD_TOP)
            .margin_bottom(crate::tokens::CONTENT_PAD_BOTTOM)
            .margin_start(crate::tokens::CONTENT_PAD_HORIZ)
            .margin_end(crate::tokens::CONTENT_PAD_HORIZ)
            .build();
        display_column.append(&cross_modes);
        display_column.append(&cross_position);
        display_column.append(&display_w);
        let display_w = page_scroller(&display_column, crate::tokens::CONTENT_MAX_WIDTH);
        let (files, files_w) = FilesPage::build(&toasts);

        views.add_named(&phone_w, Some("phone"));
        views.add_named(&apps_w, Some("apps"));
        views.add_named(&display_w, Some("display"));
        views.add_named(&webcam_w, Some("webcam"));
        views.add_named(&files_w, Some("files"));
        views.add_named(&notifs_w, Some("notifications"));
        views.set_visible_child_name(&win_prefs.last_tab);

        let (down_page, down) = DownPage::build();
        let spinner = adw::Spinner::builder().width_request(44).height_request(44).build();
        let connecting_label = gtk::Label::builder().label("Connecting…").css_classes(["sc-secondary"]).build();
        let connecting = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(16)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        connecting.append(&spinner);
        connecting.append(&connecting_label);

        let root = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(180)
            .build();
        root.add_named(&connecting, Some("connecting"));
        root.add_named(&down, Some("down"));
        root.add_named(&views, Some("main"));

        let sidebar = SidebarNav::build();
        sidebar.set_compact(compact_initial);

        let weak_slot: Rc<RefCell<Weak<Self>>> = Rc::new(RefCell::new(Weak::new()));

        let sidebar_ic = ModernIcon::new(IconKind::MenuSidebar, 16);
        let sidebar_toggle = gtk::Button::builder()
            .child(sidebar_ic.widget())
            .css_classes(["sc-btn-icon"])
            .tooltip_text("Collapse or expand sidebar (Ctrl+B)")
            .visible(true)
            .valign(gtk::Align::Center)
            .build();
        let app_menu_model = build_app_menu();
        let menu_ic = ModernIcon::new(IconKind::MoreDots, 16);
        let app_menu = gtk::MenuButton::builder()
            .child(menu_ic.widget())
            .menu_model(&app_menu_model)
            .primary(true)
            .css_classes(["sc-btn-icon"])
            .tooltip_text("Main Menu")
            .valign(gtk::Align::Center)
            .build();
        let (header, header_w) = TopHeader::build(&sidebar_toggle, &app_menu);

        let content_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(180)
            .hhomogeneous(false)
            .vhomogeneous(false)
            .build();
        content_stack.add_named(&root, Some("workspace"));
        content_stack.set_visible_child_name("workspace");

        toasts.set_child(Some(&content_stack));
        let workspace_toolbar = adw::ToolbarView::new();
        workspace_toolbar.add_top_bar(&header_w);
        workspace_toolbar.set_content(Some(&toasts));
        workspace_toolbar.add_css_class("sc-canvas");

        let workspace_overlay = gtk::Overlay::new();
        workspace_overlay.set_child(Some(&workspace_toolbar));
        workspace_overlay.set_hexpand(true);
        workspace_overlay.set_vexpand(true);

        let sidebar_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(180)
            .hhomogeneous(false)
            .vhomogeneous(false)
            .hexpand(false)
            .vexpand(true)
            .visible(true)
            .build();
        sidebar_stack.add_named(&sidebar.root, Some("workspace"));
        sidebar_stack.set_visible_child_name("workspace");

        let main_layout = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .hexpand(true)
            .vexpand(true)
            .build();

        sidebar.root.set_hexpand(false);
        sidebar.root.set_vexpand(true);
        sidebar.root.set_visible(true);

        workspace_toolbar.set_hexpand(true);
        workspace_toolbar.set_vexpand(true);

        main_layout.append(&sidebar_stack);
        main_layout.append(&workspace_overlay);

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Smart Connect for Linux")
            .icon_name(crate::APP_ID)
            .default_width(win_prefs.width)
            .default_height(win_prefs.height)
            .maximized(win_prefs.maximized)
            .css_classes(["sc-root"])
            .content(&main_layout)
            .build();

        let ml_blur = main_layout.clone();
        window.connect_visible_dialog_notify(move |win| {
            set_class(&ml_blur, "sc-window-blurred", win.visible_dialog().is_some());
        });

        // Responsiveness breakpoint: below 1100px, hide shortcut hint & narrow inline search bar
        let bp_1100 = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 1100sp").expect("valid breakpoint condition"));
        bp_1100.add_setter(&header.hint_wrap, "visible", Some(&false.to_value()));
        bp_1100.add_setter(&header.quick_box, "width-request", Some(&210i32.to_value()));
        bp_1100.add_setter(&phone.hero_top, "orientation", Some(&gtk::Orientation::Vertical.to_value()));
        window.add_breakpoint(bp_1100);

        // Auto-collapse sidebar below 1000px into compact 64px rail (keep all navigation visible)
        let bp_1000 = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 1000sp").expect("valid breakpoint condition"));

        let command_palette = InlineCommandPalette::attach(
            &window,
            &workspace_overlay,
            &header.quick_box,
            &header.quick_entry,
            &header.kbd_chip,
            &header.quick_clear,
            {
                let slot = weak_slot.clone();
                move || slot.borrow().upgrade().map_or_else(Vec::new, |ui| ui.command_entries())
            },
            {
                let slot = weak_slot.clone();
                move |cmd| {
                    if let Some(ui) = slot.borrow().upgrade() {
                        ui.run_command_id(cmd);
                    }
                }
            },
        );

        let pair = PairDialog::build();

        let ui = Rc::new(Self {
            window,
            toasts,
            sidebar_stack,
            content_stack,
            sidebar_toggle: sidebar_toggle.clone(),
            root,
            connecting_label,
            views: views.clone(),
            sidebar,
            settings: RefCell::default(),
            has_tray: Cell::new(false),
            weak_ui: weak_slot.clone(),
            narrow_bp_active: Cell::new(false),
            header,
            command_palette,
            down: down_page,
            phone,
            notifs,
            pair,
            apps,
            display,
            webcam,
            cross,
            files,
            tray: Rc::default(),
            daemon_ctl: Rc::default(),
            state: RefCell::new(State { last: lastdevice::load(), ..State::default() }),
        });
        *weak_slot.borrow_mut() = Rc::downgrade(&ui);

        {
            let weak = Rc::downgrade(&ui);
            bp_1000.connect_apply(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.narrow_bp_active.set(true);
                    ui.apply_sidebar_compact(true, false);
                }
            });
            let weak = Rc::downgrade(&ui);
            bp_1000.connect_unapply(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.narrow_bp_active.set(false);
                    let saved = prefs::load().appearance.sidebar_compact;
                    ui.apply_sidebar_compact(saved, false);
                }
            });
            ui.window.add_breakpoint(bp_1000);
        }

        ui.setup_actions(app);
        ui.show_switcher(false);
        ui.refresh_header_tab();
        ui.refresh_apps_chrome();
        ui.refresh_device_offline();
        ui.refresh_down();
        ui.refresh_settings_diagnostics();
        ui.connect_signals();

        // Sidebar collapse/expand toggle click handler.
        let weak = Rc::downgrade(&ui);
        ui.sidebar_toggle.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.toggle_sidebar_compact();
            }
        });

        let weak = Rc::downgrade(&ui);
        ui.window.connect_visible_notify(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.sync_tab_visibility();
                if ui.window.is_visible() {
                    if ui.state.borrow().status.is_some() {
                        let name = ui.views.visible_child_name();
                        ui.on_tab_visible(name.as_deref());
                        ui.apps.poll_now();
                        ui.display.poll_now();
                        ui.webcam.poll_now();
                        ui.refresh_phone();
                    } else {
                        ui.refresh_down();
                        ui.refresh_device_offline();
                    }
                }
            }
        });

        let weak = Rc::downgrade(&ui);
        views.connect_visible_child_name_notify(move |views| {
            let Some(ui) = weak.upgrade() else { return };
            ui.refresh_header_tab();
            if ui.root.visible_child_name().as_deref() == Some("main") {
                let name = views.visible_child_name();
                ui.on_tab_visible(name.as_deref());
                ui.save_window_prefs();
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.apps.connect_sessions_changed(move || {
            if let Some(ui) = weak.upgrade() {
                ui.refresh_phone();
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.apps.connect_apps_changed(move || {
            if let Some(ui) = weak.upgrade() {
                ui.refresh_apps_chrome();
                ui.refresh_phone();
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.cross.connect_state_changed(move || {
            if let Some(ui) = weak.upgrade() {
                ui.refresh_phone();
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.files.connect_changed(move || {
            if let Some(ui) = weak.upgrade() {
                ui.refresh_phone();
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.webcam.connect_changed(move || {
            if let Some(ui) = weak.upgrade() {
                ui.refresh_phone();
            }
        });

        ui
    }

    pub(crate) fn switch_tab(&self, name: &str) {
        if !TABS.contains(&name) {
            return;
        }
        self.command_palette.close(false);
        self.close_settings();
        self.views.set_visible_child_name(name);
        self.refresh_header_tab();
    }

    fn refresh_header_tab(&self) {
        let active = self.views.visible_child_name();
        let tab = active.as_deref().unwrap_or("phone");
        let main_up = self.root.visible_child_name().as_deref() == Some("main");
        self.sidebar.set_active(tab, main_up);
        self.header.crumb_view.set_label(if main_up { view_title(tab) } else { "Status" });
    }

    fn refresh_apps_chrome(&self) {
        let count = self.apps.app_count();
        self.sidebar.apps_badge.set_visible(count > 0);
        if count > 0 {
            self.sidebar.apps_badge.set_label(&count.to_string());
        }
    }

    fn resolved_name(&self, raw_name: Option<&str>, model: Option<&str>, unpaired: bool) -> String {
        if unpaired {
            return "No phone paired".to_owned();
        }
        if let Some(alias) = prefs::load().device_alias.map(|a| a.trim().to_owned()).filter(|a| !a.is_empty()) {
            return alias;
        }
        raw_name
            .filter(|n| !n.is_empty())
            .or_else(|| model.filter(|m| !m.is_empty()))
            .unwrap_or("Phone")
            .to_owned()
    }

    fn sync_tab_visibility(&self) {
        let active = self.window.is_visible() && self.root.visible_child_name().as_deref() == Some("main");
        let tab = if active { self.views.visible_child_name() } else { None };
        let name = tab.as_deref();
        self.apps.set_visible(name == Some("apps"));
        self.display.set_visible(name == Some("display"));
        self.webcam.set_visible(name == Some("webcam"));
    }

    fn on_tab_visible(self: &Rc<Self>, name: Option<&str>) {
        self.sync_tab_visibility();
        if !self.window.is_visible() {
            return;
        }
        match name {
            Some("display") => self.cross.refresh(),
            Some("notifications") => self.load_muted(),
            _ => {}
        }
    }

    fn save_window_prefs(&self) {
        let mut p = prefs::load();
        let maximized = self.window.is_maximized();
        if !maximized {
            let (aw, ah) = (self.window.width(), self.window.height());
            let (dw, dh) = self.window.default_size();
            let (w, h) = if self.window.is_visible() && aw > 0 && ah > 0 { (aw, ah) } else { (dw, dh) };
            if w > 0 && h > 0 {
                p.window.width = w;
                p.window.height = h;
            }
        }
        p.window.maximized = maximized;
        if let Some(tab) = self.views.visible_child_name() {
            let name = tab.as_str();
            if TABS.contains(&name) {
                p.window.last_tab = name.to_owned();
            }
        }
        p.window = p.window.clone().sanitized();
        if let Err(e) = prefs::save_gui(&p) {
            eprintln!("smartconnect-gui: could not save window preferences: {e}");
        }
    }

    fn setup_actions(self: &Rc<Self>, app: &adw::Application) {
        let cmd_act = gio::SimpleAction::new("command-palette", None);
        let weak = Rc::downgrade(self);
        cmd_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.open_command_palette();
            }
        });
        self.window.add_action(&cmd_act);

        let pair_act = gio::SimpleAction::new("pair", None);
        let weak = Rc::downgrade(self);
        pair_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                if ui.state.borrow().status.is_some() {
                    ui.open_pair_dialog();
                } else {
                    ui.toast("Start the Smart Connect service before pairing");
                }
            }
        });
        self.window.add_action(&pair_act);

        let prefs_act = gio::SimpleAction::new("preferences", None);
        let weak = Rc::downgrade(self);
        prefs_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.open_preferences();
            }
        });
        self.window.add_action(&prefs_act);

        let shortcuts_act = gio::SimpleAction::new("shortcuts", None);
        let weak = Rc::downgrade(self);
        shortcuts_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.open_shortcuts();
            }
        });
        self.window.add_action(&shortcuts_act);

        let about_act = gio::SimpleAction::new("about", None);
        let weak = Rc::downgrade(self);
        about_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.open_about();
            }
        });
        self.window.add_action(&about_act);

        let dev_act = gio::SimpleAction::new("developer", None);
        let weak = Rc::downgrade(self);
        dev_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.open_developer_dialog();
            }
        });
        self.window.add_action(&dev_act);

        let updates_act = gio::SimpleAction::new("check-updates", None);
        let weak = Rc::downgrade(self);
        updates_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.open_updates_dialog();
            }
        });
        self.window.add_action(&updates_act);

        let focus_search_act = gio::SimpleAction::new("focus-search", None);
        let weak = Rc::downgrade(self);
        focus_search_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                if !ui.in_settings()
                    && ui.root.visible_child_name().as_deref() == Some("main")
                    && ui.window.visible_dialog().is_none()
                {
                    ui.switch_tab("apps");
                    ui.apps.focus_search();
                }
            }
        });
        self.window.add_action(&focus_search_act);

        let hide_act = gio::SimpleAction::new("hide", None);
        let weak = Rc::downgrade(self);
        hide_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.window.close();
            }
        });
        self.window.add_action(&hide_act);

        let quit_act = gio::SimpleAction::new("quit", None);
        let weak = Rc::downgrade(self);
        quit_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.quit();
            }
        });
        self.window.add_action(&quit_act);

        let tab_act = gio::SimpleAction::new("tab", Some(glib::VariantTy::STRING));
        let weak = Rc::downgrade(self);
        tab_act.connect_activate(move |_, param| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.root.visible_child_name().as_deref() != Some("main") || ui.window.visible_dialog().is_some() {
                return;
            }
            if let Some(name) = param.and_then(|v| v.str()) {
                ui.switch_tab(name);
            }
        });
        self.window.add_action(&tab_act);

        let toggle_sidebar_act = gio::SimpleAction::new("toggle-sidebar", None);
        let weak = Rc::downgrade(self);
        toggle_sidebar_act.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.toggle_sidebar_compact();
            }
        });
        self.window.add_action(&toggle_sidebar_act);

        app.set_accels_for_action("win.command-palette", &["<Primary>k"]);
        app.set_accels_for_action("win.preferences", &["<Primary>comma"]);
        app.set_accels_for_action("win.shortcuts", &["<Primary>question"]);
        app.set_accels_for_action("win.pair", &["<Primary><Shift>p"]);
        app.set_accels_for_action("win.focus-search", &["<Primary>f"]);
        app.set_accels_for_action("win.toggle-sidebar", &["<Primary>b", "<Primary>backslash", "F9"]);
        app.set_accels_for_action("win.hide", &["<Primary>w"]);
        app.set_accels_for_action("win.quit", &["<Primary>q"]);
        app.set_accels_for_action("win.tab::phone", &["<Alt>1", "<Primary>1"]);
        app.set_accels_for_action("win.tab::apps", &["<Alt>2", "<Primary>2"]);
        app.set_accels_for_action("win.tab::display", &["<Alt>3", "<Primary>3"]);
        app.set_accels_for_action("win.tab::webcam", &["<Alt>6", "<Primary>6"]);
        app.set_accels_for_action("win.tab::files", &["<Alt>4", "<Primary>4"]);
        app.set_accels_for_action("win.tab::notifications", &["<Alt>5", "<Primary>5"]);

        let telemetry_act = gio::SimpleAction::new("telemetry", None);
        let weak_tel = Rc::downgrade(self);
        telemetry_act.connect_activate(move |_, _| {
            if let Some(ui) = weak_tel.upgrade() {
                ui.open_telemetry_dialog();
            }
        });
        self.window.add_action(&telemetry_act);
    }

    #[cfg(test)]
    pub(crate) fn window(&self) -> &adw::ApplicationWindow { &self.window }
    pub fn present(&self) {
        self.window.present();
        self.refresh_tray();
    }

    pub fn shutdown(&self) {
        {
            let mut st = self.state.borrow_mut();
            let st = &mut *st;
            if let Some(mirror) = st.mirror.as_mut() {
                mirror.stop();
            }
            if st.status.as_ref().is_some_and(|s| s.connected) {
                st.last.last_connected = Some(lastdevice::now_secs());
                if let Err(e) = lastdevice::save(&st.last) {
                    eprintln!("smartconnect-gui: could not save the last device: {e}");
                }
            }
        }
        self.files.shutdown();
        self.cross.shutdown();
    }

    fn connect_signals(self: &Rc<Self>) {
        // Sidebar nav clicks
        for (id, btn) in &self.sidebar.nav_buttons {
            let weak = Rc::downgrade(self);
            let id = *id;
            btn.connect_clicked(move |_| {
                if let Some(ui) = weak.upgrade() {
                    if ui.root.visible_child_name().as_deref() == Some("main") {
                        ui.switch_tab(id);
                    }
                }
            });
        }

        // Legacy sidebar command trigger delegates to inline header search bar
        let weak = Rc::downgrade(self);
        self.sidebar.cmd_trigger.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.open_command_palette();
            }
        });

        // Telemetry modal triggers (header, phone card, popover)
        for btn in [&self.header.telemetry, &self.phone.telemetry, &self.sidebar.device.telemetry] {
            let weak = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.sidebar.device.popover.popdown();
                    ui.open_telemetry_dialog();
                }
            });
        }

        // About Developer modal triggers (header icon + device popover)
        for btn in [&self.header.developer, &self.sidebar.device.developer] {
            let weak = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.sidebar.device.popover.popdown();
                    ui.open_developer_dialog();
                }
            });
        }

        // Primary CTA buttons (sidebar footer + header + phone card)
        for btn in [&self.sidebar.foot_cta, &self.header.connect, &self.phone.connect] {
            let weak = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.primary_cta_clicked();
                }
            });
        }

        // Phone page actions
        let weak = Rc::downgrade(self);
        self.phone.mirror.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.toggle_mirror();
            }
        });
        let weak = Rc::downgrade(self);
        self.phone.cross_btn.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.switch_tab("display");
            }
        });
        let weak = Rc::downgrade(self);
        self.phone.unread_card.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.switch_tab("notifications");
            }
        });
        let weak = Rc::downgrade(self);
        self.phone.pair.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.open_pair_dialog();
            }
        });

        // Phone continuity shortcuts
        let weak = Rc::downgrade(self);
        self.phone.recent_btn.connect_clicked(move |_| {
            let Some(ui) = weak.upgrade() else { return };
            let pkg = ui.phone.recent_pkg.borrow().clone();
            if let Some(pkg) = pkg {
                ui.apps.launch_by_pkg(&pkg);
            } else {
                ui.switch_tab("apps");
            }
        });
        for btn in [&self.phone.mount_btn, &self.phone.share_btn] {
            let weak = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.switch_tab("files");
                }
            });
        }
        let weak = Rc::downgrade(self);
        self.phone.webcam_btn.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.switch_tab("webcam");
            }
        });

        // Inline device rename
        let weak = Rc::downgrade(self);
        self.phone.rename_btn.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.open_rename_editor();
            }
        });
        let weak = Rc::downgrade(self);
        self.phone.rename_save.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.save_device_rename();
            }
        });
        let weak = Rc::downgrade(self);
        self.phone.rename_entry.connect_activate(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.save_device_rename();
            }
        });
        let weak = Rc::downgrade(self);
        self.phone.rename_cancel.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.cancel_device_rename();
            }
        });
        let key_ctl = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        key_ctl.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(ui) = weak.upgrade() {
                    ui.cancel_device_rename();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.phone.rename_entry.add_controller(key_ctl);

        // Down page
        let weak = Rc::downgrade(self);
        self.down.start.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.start_service();
            }
        });

        // Sidebar endpoint popover items
        let pop_w = self.sidebar.device.popover.downgrade();
        self.sidebar.device.pop_active.connect_clicked(move |_| {
            if let Some(p) = pop_w.upgrade() {
                p.popdown();
            }
        });
        let weak = Rc::downgrade(self);
        self.sidebar.device.rename.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.sidebar.device.popover.popdown();
                if ui.root.visible_child_name().as_deref() == Some("main") {
                    ui.switch_tab("phone");
                    ui.open_rename_editor();
                }
            }
        });
        let weak = Rc::downgrade(self);
        self.sidebar.device.connect.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.sidebar.device.popover.popdown();
                ui.primary_cta_clicked();
            }
        });
        let weak = Rc::downgrade(self);
        self.sidebar.device.pair.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.sidebar.device.popover.popdown();
                ui.open_pair_dialog();
            }
        });
        let weak = Rc::downgrade(self);
        self.sidebar.device.prefs.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.sidebar.device.popover.popdown();
                ui.open_preferences();
            }
        });

        // Pair dialog
        let weak = Rc::downgrade(self);
        self.pair.button.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.request_pairing();
            }
        });

        // Notifications clear all
        let weak = Rc::downgrade(self);
        self.notifs.clear_all.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.clear_all_notifications();
            }
        });

        // Window Esc key -> close Settings back to workspace
        let win_key = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        win_key.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(ui) = weak.upgrade() {
                    if ui.in_settings() && ui.window.visible_dialog().is_none() {
                        ui.close_settings();
                        return glib::Propagation::Stop;
                    }
                }
            }
            glib::Propagation::Proceed
        });
        self.window.add_controller(win_key);

        // Window close -> hide to tray or quit
        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.save_window_prefs();
                if prefs::load().window.hide_on_close {
                    ui.window.set_visible(false);
                    ui.refresh_tray();
                } else {
                    ui.quit();
                }
            }
            glib::Propagation::Stop
        });
    }

    fn primary_cta_clicked(self: &Rc<Self>) {
        let state = {
            let st = self.state.borrow();
            match &st.status {
                None => None,
                Some(s) if !s.paired => Some(PhoneState::Unpaired),
                Some(s) if s.connected => Some(PhoneState::Connected),
                Some(_) => Some(PhoneState::Disconnected),
            }
        };
        match state {
            None => self.start_service(),
            Some(PhoneState::Unpaired) => self.open_pair_dialog(),
            Some(PhoneState::Connected | PhoneState::Disconnected) => self.toggle_connection(),
        }
    }

    fn open_rename_editor(&self) {
        let current = self.phone.name.label();
        self.phone.rename_entry.set_text(current.as_str());
        self.phone.name_stack.set_visible_child_name("edit");
        self.phone.rename_entry.grab_focus();
    }

    fn cancel_device_rename(&self) {
        self.phone.name_stack.set_visible_child_name("display");
    }

    fn save_device_rename(&self) {
        let entered = self.phone.rename_entry.text().trim().to_owned();
        self.phone.name_stack.set_visible_child_name("display");
        let mut p = prefs::load();
        let next = (!entered.is_empty()).then_some(entered);
        if p.device_alias != next {
            p.device_alias = next.clone();
            if let Err(e) = prefs::save_gui(&p) {
                self.toast(&format!("Could not save device nickname: {e}"));
                return;
            }
            self.toast(match next {
                Some(ref name) => {
                    let _ = name;
                    "Phone display name updated"
                }
                None => "Restored original phone name",
            });
        }
        if self.state.borrow().status.is_some() {
            self.refresh_phone();
        } else {
            self.refresh_device_offline();
        }
    }

    fn open_command_palette(&self) {
        if self.window.visible_dialog().is_none() {
            self.command_palette.focus_and_open();
        }
    }

    fn command_entries(&self) -> Vec<CommandEntry> {
        let (daemon_up, paired, connected, mirroring, display_name) = {
            let st = self.state.borrow();
            let mirroring = st.mirror.as_ref().is_some_and(Mirror::running) || self.apps.mirror_session().is_some();
            match &st.status {
                None => (false, st.last.known(), false, mirroring, self.resolved_name(st.last.name.as_deref(), st.last.model.as_deref(), false)),
                Some(s) => {
                    let unpaired = !s.paired;
                    let raw = s.name.as_deref().or(st.last.name.as_deref());
                    let model = s.model.as_deref().or(st.last.model.as_deref());
                    (true, s.paired, s.connected, mirroring, self.resolved_name(raw, model, unpaired))
                }
            }
        };

        let mut entries = Vec::new();
        if !daemon_up {
            entries.push(CommandEntry::new("cta:start", "Start Smart Connect service", "Service", "Enter", "daemon"));
        } else if !paired {
            entries.push(CommandEntry::new("action:pair", "Pair a new phone…", "Continuity Link", "Ctrl+Shift+P", "qr"));
        } else {
            entries.push(CommandEntry::new(
                "cta:toggle",
                if connected { format!("Disconnect {display_name}") } else { format!("Connect {display_name}") },
                "Continuity Link",
                "Enter",
                "wifi phone",
            ));
        }

        if daemon_up {
            if connected || mirroring {
                entries.push(CommandEntry::new(
                    "action:mirror",
                    if mirroring { "Stop phone screen mirror" } else { "Mirror phone screen" },
                    "Screen Mirror",
                    "Mirror",
                    "stream display",
                ));
            }
            entries.push(CommandEntry::new("tab:phone", "Go to Phone — Overview & Telemetry", "Navigation", "Ctrl+1", ""));
            entries.push(CommandEntry::new("tab:apps", format!("Go to Apps — Browse {} apps", self.apps.app_count()), "Navigation", "Ctrl+2", ""));
            entries.push(CommandEntry::new("tab:display", "Go to Display — Cross Control Studio", "Navigation", "Ctrl+3", ""));
            entries.push(CommandEntry::new("tab:webcam", "Go to Webcam — Phone Camera & Setup", "Navigation", "Ctrl+6", "camera v4l2 pipewire"));
            entries.push(CommandEntry::new("tab:files", "Go to Files — Storage & SFTP Share", "Navigation", "Ctrl+4", ""));
            entries.push(CommandEntry::new("tab:notifications", "Go to Notifications — Alert Relay", "Navigation", "Ctrl+5", ""));

            let webcam_running = self.webcam.is_running();
            if connected || webcam_running {
                entries.push(CommandEntry::new(
                    "action:webcam",
                    if webcam_running { "Stop phone webcam" } else { "Start phone webcam" },
                    "Webcam",
                    "Camera",
                    "camera stream v4l2 pipewire",
                ));
            }
            if webcam_running && connected {
                entries.push(CommandEntry::new("webcam:switch", "Webcam: Flip front/back camera", "Webcam", "", "camera lens"));
                entries.push(CommandEntry::new("webcam:torch", "Webcam: Toggle phone torch", "Webcam", "", "light flash"));
            }

            let mounted = self.files.is_mounted();
            let mount_path = format_display_path(&prefs::load().files.mount_path());
            entries.push(CommandEntry::new(
                "action:mount",
                if mounted { format!("Unmount {mount_path}") } else { format!("Mount {mount_path} (Read-Only)") },
                "Storage",
                "FUSE",
                "files sftp",
            ));

            if paired {
                entries.push(CommandEntry::new("cc:mouse", "Cross Control: Toggle Shared mouse & keyboard", "Cross Control", "Ctrl+Alt+Esc", ""));
                entries.push(CommandEntry::new("cc:duplicate", "Cross Control: Toggle Duplicate display", "Cross Control", "Mirror", ""));
                entries.push(CommandEntry::new("cc:extend", "Cross Control: Toggle Extend display", "Cross Control", "Extend", ""));
            }
            entries.push(CommandEntry::new("action:telemetry", "View Endpoint Telemetry", "Diagnostics", "", "battery wifi specs"));
            entries.push(CommandEntry::new("action:pair", "Pair a new phone…", "Setup", "Ctrl+Shift+P", "qr"));
        }

        entries.push(CommandEntry::new("action:prefs", "Open Settings", "Settings", "Ctrl+,", "preferences general"));
        entries.push(CommandEntry::new("action:appearance", "Appearance & Night mode", "Settings", "", "theme dark light system sidebar compact"));
        entries.push(CommandEntry::new("action:service", "Service & Diagnostics", "Settings", "", "daemon smartconnectd cache icons config"));
        entries.push(CommandEntry::new("action:updates", "Check for Updates…", "Application", "GitHub", "software update release version changelog"));
        entries.push(CommandEntry::new("action:developer", "About Developer — Lalit mukesh (@Lalitmukesh69)", "Developer", "GitHub", "github bio berlin"));
        entries.push(CommandEntry::new("action:shortcuts", "Keyboard Shortcuts", "Settings", "Ctrl+?", ""));
        entries.push(CommandEntry::new("action:about", "About Smart Connect", "Settings", "", "version source github"));

        if daemon_up {
            entries.extend(palette::build_app_commands(&self.apps.all_apps()));
        }

        entries
    }

    fn run_command_id(self: &Rc<Self>, cmd: &str) {
        if let Some(tab) = cmd.strip_prefix("tab:") {
            self.switch_tab(tab);
        } else if let Some(pkg) = cmd.strip_prefix("app:") {
            self.switch_tab("apps");
            self.apps.launch_by_pkg(pkg);
        } else if let Some(mode) = cmd.strip_prefix("cc:") {
            self.switch_tab("display");
            self.cross.toggle_mode_id(mode);
        } else {
            match cmd {
                "cta:start" | "cta:toggle" => self.primary_cta_clicked(),
                "action:mirror" => self.toggle_mirror(),
                "action:webcam" => {
                    self.switch_tab("webcam");
                    self.webcam.start_or_stop();
                }
                "webcam:switch" => self.webcam.switch_camera(),
                "webcam:torch" => self.webcam.toggle_torch(),
                "action:mount" => {
                    self.switch_tab("files");
                    self.files.toggle_mount();
                }
                "action:telemetry" => self.open_telemetry_dialog(),
                "action:pair" => self.open_pair_dialog(),
                "action:prefs" => self.open_settings("general"),
                "action:appearance" => self.open_settings("appearance"),
                "action:service" => self.open_settings("diagnostics"),
                "action:updates" => self.open_updates_dialog(),
                "action:developer" => self.open_developer_dialog(),
                "action:shortcuts" => self.open_settings("shortcuts"),
                "action:about" => self.open_settings("about"),
                _ => {}
            }
        }
    }

    fn open_telemetry_dialog(&self) {
        let p = prefs::load();
        let st = self.state.borrow();
        let (endpoint, model, status_txt, battery_txt, radio_txt, phone_ip, host_ip) = match &st.status {
            Some(s) if !s.paired => (
                "No phone paired".to_owned(),
                "—".to_owned(),
                "Unpaired".to_owned(),
                "Unknown".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
            ),
            Some(s) => {
                let raw = s.name.as_deref().or(st.last.name.as_deref());
                let mdl = s.model.as_deref().or(st.last.model.as_deref());
                let ep = self.resolved_name(raw, mdl, false);
                let mut v = LastDevice::default();
                if s.connected {
                    v.absorb(s);
                } else {
                    v = st.last.clone();
                }
                let st_line = if s.connected {
                    "Connected over Wi-Fi".to_owned()
                } else {
                    st.last.last_seen().map_or_else(|| "Disconnected".to_owned(), |t| format!("Disconnected · {t}"))
                };
                let bat = v.battery.map_or_else(
                    || "Unknown".to_owned(),
                    |b| if v.charging && s.connected { format!("{b}% · Charging") } else { format!("{b}%") },
                );
                let rad = format!(
                    "Wi-Fi {} · Cell {} · BT {}",
                    wifi_summary_word(&v),
                    signal_text(v.cell_signal),
                    if v.bluetooth { "On" } else { "Off" }
                );
                (
                    ep,
                    mdl.unwrap_or("—").to_owned(),
                    st_line,
                    bat,
                    rad,
                    s.phone_address.as_deref().unwrap_or("—").to_owned(),
                    s.pc_address.as_deref().unwrap_or("—").to_owned(),
                )
            }
            None => (
                self.resolved_name(st.last.name.as_deref(), st.last.model.as_deref(), false),
                st.last.model.clone().unwrap_or_else(|| "—".to_owned()),
                "Service stopped".to_owned(),
                st.last.battery.map_or_else(|| "Unknown".to_owned(), |b| format!("{b}% (cached)")),
                "—".to_owned(),
                "—".to_owned(),
                "—".to_owned(),
            ),
        };
        drop(st);

        let app_cnt = self.apps.app_count();
        let icon_cnt = count_cached_icons(&icons::cache_dir());
        let rows = vec![
            ("Endpoint", endpoint),
            ("Hardware model", model),
            ("Link status", status_txt),
            ("Phone IP", phone_ip),
            ("Host interface", host_ip),
            ("Battery", battery_txt),
            ("Radios", radio_txt),
            ("Apps & icons", format!("{app_cnt} apps · {icon_cnt} cached icons")),
            ("Webcam", self.webcam.summary_line()),
            ("Mount path", format!("{} ({})", format_display_path(&p.files.mount_path()), self.files.mount_status_label())),
            ("Shared path", format!("{} ({})", format_display_path(&p.files.share_path()), self.files.share_status_label())),
        ];
        palette::present_telemetry_dialog(&self.window, &rows);
    }

    fn open_developer_dialog(&self) {
        palette::present_developer_dialog(&self.window);
    }

    fn open_updates_dialog(&self) {
        crate::updater::present_update_dialog(&self.window, false);
    }

    fn start_with_shared(self: &Rc<Self>, daemon_ctl: Rc<RefCell<Daemon>>, tray: Rc<RefCell<Option<tray::Tray>>>) {
        *self.daemon_ctl.borrow_mut() = std::mem::take(&mut *daemon_ctl.borrow_mut());
        let shared_tray = tray.borrow_mut().take();
        let has_tray = shared_tray.is_some();
        *self.tray.borrow_mut() = shared_tray;
        self.has_tray.set(has_tray);
        if let Some(settings) = self.settings.borrow().as_ref() {
            settings.set_has_tray(has_tray);
        }
        self.start_periodic_tasks();
    }

    fn start_periodic_tasks(self: &Rc<Self>) {
        self.refresh_tray();
        let weak = Rc::downgrade(self);
        glib::timeout_add_seconds_local(60, move || {
            let Some(ui) = weak.upgrade() else { return glib::ControlFlow::Break };
            if !ui.window.is_visible() {
                return glib::ControlFlow::Continue;
            }
            if ui.state.borrow().status.is_some() {
                ui.refresh_phone();
            } else {
                ui.refresh_down();
                ui.refresh_device_offline();
            }
            glib::ControlFlow::Continue
        });

        // Non-intrusive background update check on startup
        if prefs::load().updates.auto_check {
            let weak_update = Rc::downgrade(self);
            glib::timeout_add_local_once(Duration::from_secs(5), move || {
                let Some(ui) = weak_update.upgrade() else { return };
                let weak_ui = Rc::downgrade(&ui);
                glib::spawn_future_local(async move {
                    if let Ok(release) = gio::spawn_blocking(crate::updater::fetch_latest_release).await.unwrap_or(Err(String::new())) {
                        if crate::updater::is_newer_version(env!("CARGO_PKG_VERSION"), &release.tag_name, &release.name) {
                            if let Some(ui) = weak_ui.upgrade() {
                                ui.toast(&format!("Smart Connect update available: {}", release.tag_name));
                            }
                        }
                    }
                });
            });
        }
    }

    fn start_service(self: &Rc<Self>) {
        {
            let mut st = self.state.borrow_mut();
            if st.service_starting || st.starting {
                return;
            }
            st.service_starting = true;
        }
        self.down.start.set_sensitive(false);
        self.down.start.set_label("Starting…");
        self.refresh_device_offline();
        self.refresh_settings_diagnostics();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(Daemon::ensure_running).await;
            let Some(ui) = weak.upgrade() else { return };
            ui.state.borrow_mut().service_starting = false;
            ui.down.start.set_sensitive(true);
            ui.down.start.set_label("Start service");
            match result {
                Ok((daemon, true)) => {
                    *ui.daemon_ctl.borrow_mut() = daemon;
                    ui.begin_starting();
                }
                Ok(_) if lifecycle::socket_alive() => {}
                Ok(_) => ui.toast(
                    "Could not start smartconnectd. Is it installed? Run it in a terminal, or check `journalctl --user -u smartconnectd`.",
                ),
                Err(_) => ui.toast("Could not start smartconnectd (worker thread failed)"),
            }
            ui.refresh_device_offline();
            ui.refresh_settings_diagnostics();
        });
    }

    fn handle_tray_command(self: &Rc<Self>, command: tray::Command) {
        match command {
            tray::Command::ToggleWindow => self.toggle_window(),
            tray::Command::Connect => self.tray_connect(true),
            tray::Command::Disconnect => self.tray_connect(false),
            tray::Command::OpenPhone => {
                self.window.present();
                self.switch_tab("phone");
                self.refresh_tray();
            }
            tray::Command::OpenApps => {
                self.window.present();
                self.switch_tab("apps");
                self.refresh_tray();
            }
            tray::Command::OpenDisplay => {
                self.window.present();
                self.switch_tab("display");
                self.refresh_tray();
            }
            tray::Command::OpenFiles => {
                self.window.present();
                self.switch_tab("files");
                self.refresh_tray();
            }
            tray::Command::OpenNotifications => {
                self.window.present();
                self.switch_tab("notifications");
                self.refresh_tray();
            }
            tray::Command::Pair => {
                self.window.present();
                self.open_pair_dialog();
                self.refresh_tray();
            }
            tray::Command::Quit => self.quit(),
        }
    }

    fn toggle_window(self: &Rc<Self>) {
        if self.window.is_visible() {
            self.window.set_visible(false);
        } else {
            self.window.present();
        }
        self.refresh_tray();
    }

    fn tray_connect(self: &Rc<Self>, connect: bool) {
        let act = {
            let st = self.state.borrow();
            !st.busy && st.status.as_ref().is_some_and(|s| s.connected != connect)
        };
        if act {
            self.toggle_connection();
        }
    }

    fn quit(self: &Rc<Self>) {
        self.save_window_prefs();
        self.shutdown();
        self.daemon_ctl.borrow_mut().stop();
        if let Some(app) = self.window.application() {
            app.quit();
        }
    }

    fn apply_sidebar_compact(&self, compact: bool, persist: bool) {
        self.sidebar_stack.set_visible(true);
        self.sidebar.set_compact(compact);
        if let Some(settings) = self.settings.borrow().as_ref() {
            settings.set_compact_state(compact);
        }
        if persist {
            let mut p = prefs::load();
            if p.appearance.sidebar_compact != compact {
                p.appearance.sidebar_compact = compact;
                let _ = prefs::save_gui(&p);
            }
        }
    }

    fn toggle_sidebar_compact(&self) {
        let next = !self.sidebar.is_compact();
        let persist = !self.narrow_bp_active.get();
        self.apply_sidebar_compact(next, persist);
    }

    fn in_settings(&self) -> bool {
        self.content_stack.visible_child_name().as_deref() == Some("settings")
    }

    fn ensure_settings(&self) -> Rc<SettingsView> {
        if let Some(s) = self.settings.borrow().as_ref() {
            return s.clone();
        }
        let slot = self.weak_ui.borrow().clone();
        let make_cb = |slot: &Weak<Self>| slot.clone();
        let s_back = make_cb(&slot);
        let s_login = make_cb(&slot);
        let s_hide = make_cb(&slot);
        let s_upd = make_cb(&slot);
        let s_chk = make_cb(&slot);
        let s_svc = make_cb(&slot);
        let s_dev = make_cb(&slot);
        let s_cmp = make_cb(&slot);
        let s_toast = make_cb(&slot);
        let built = SettingsView::build(
            self.has_tray.get(),
            self.sidebar.is_compact(),
            SettingsCallbacks {
                on_back: Box::new(move || {
                    if let Some(ui) = s_back.upgrade() {
                        ui.close_settings();
                    }
                }),
                on_start_at_login: Box::new(move |_sw, on| {
                    if let Some(ui) = s_login.upgrade() {
                        ui.set_start_at_login(on);
                    }
                }),
                on_hide_on_close: Box::new(move |on| {
                    if let Some(ui) = s_hide.upgrade() {
                        ui.set_hide_on_close(on);
                    }
                }),
                on_auto_update: Box::new(move |on| {
                    if let Some(ui) = s_upd.upgrade() {
                        ui.set_auto_update(on);
                    }
                }),
                on_check_updates: Box::new(move || {
                    if let Some(ui) = s_chk.upgrade() {
                        ui.open_updates_dialog();
                    }
                }),
                on_start_service: Box::new(move || {
                    if let Some(ui) = s_svc.upgrade() {
                        ui.start_service();
                    }
                }),
                on_open_developer: Box::new(move || {
                    if let Some(ui) = s_dev.upgrade() {
                        ui.open_developer_dialog();
                    }
                }),
                on_sidebar_compact: Box::new(move |compact| {
                    if let Some(ui) = s_cmp.upgrade() {
                        ui.sidebar.set_compact(compact);
                    }
                }),
                on_toast: Box::new(move |msg| {
                    if let Some(ui) = s_toast.upgrade() {
                        ui.toast(msg);
                    }
                }),
            },
        );
        self.content_stack.add_named(&built.content_stack, Some("settings"));
        self.sidebar_stack.add_named(&built.sidebar_root, Some("settings"));
        *self.settings.borrow_mut() = Some(built.clone());
        built
    }

    fn open_settings(&self, tab: &str) {
        self.command_palette.close(false);
        let settings = self.ensure_settings();
        settings.switch_tab(tab);
        self.refresh_settings_diagnostics();
        self.sidebar_stack.set_visible_child_name("settings");
        self.content_stack.set_visible_child_name("settings");
    }

    fn close_settings(&self) {
        self.sidebar_stack.set_visible_child_name("workspace");
        self.content_stack.set_visible_child_name("workspace");
    }

    fn refresh_settings_diagnostics(&self) {
        let Some(settings) = self.settings.borrow().as_ref().cloned() else { return };
        let st = self.state.borrow();
        let connected = st.status.as_ref().is_some_and(|s| s.connected);
        let status_known = st.status.is_some();
        let starting = st.starting || st.service_starting;
        drop(st);
        settings.refresh_diagnostics(
            connected,
            status_known,
            starting,
            lifecycle::socket_alive(),
        );
    }

    fn open_preferences(&self) {
        self.open_settings("general");
    }

    fn open_shortcuts(&self) {
        self.open_settings("shortcuts");
    }

    fn open_about(&self) {
        self.open_settings("about");
    }

    fn set_start_at_login(&self, on: bool) {
        match lifecycle::set_autostart(on) {
            Ok(()) => self.toast(if on {
                "Smart Connect will start at login"
            } else {
                "Smart Connect will no longer start at login"
            }),
            Err(e) => {
                self.toast(&format!("Could not change the login setting: {e}"));
                if let Some(settings) = self.settings.borrow().as_ref() {
                    settings.revert_start_at_login(lifecycle::autostart_enabled());
                }
            }
        }
    }

    fn set_hide_on_close(&self, on: bool) {
        let mut p = prefs::load();
        if p.window.hide_on_close == on {
            return;
        }
        p.window.hide_on_close = on;
        match prefs::save_gui(&p) {
            Ok(()) => self.toast(if on {
                "Closing the window will keep Smart Connect running in the background"
            } else {
                "Closing the window will quit Smart Connect"
            }),
            Err(e) => {
                self.toast(&format!("Could not save background setting: {e}"));
                if let Some(settings) = self.settings.borrow().as_ref() {
                    settings.sync_from_prefs();
                }
            }
        }
    }

    fn set_auto_update(&self, on: bool) {
        let mut p = prefs::load();
        if p.updates.auto_check == on {
            return;
        }
        p.updates.auto_check = on;
        match prefs::save_gui(&p) {
            Ok(()) => self.toast(if on {
                "Automatic update checks enabled"
            } else {
                "Automatic update checks disabled"
            }),
            Err(e) => {
                self.toast(&format!("Could not save update setting: {e}"));
                if let Some(settings) = self.settings.borrow().as_ref() {
                    settings.sync_from_prefs();
                }
            }
        }
    }

    fn begin_starting(self: &Rc<Self>) {
        self.state.borrow_mut().starting = true;
        self.connecting_label.set_label("Starting smartconnectd…");
        self.root.set_visible_child_name("connecting");
        self.show_switcher(false);
        self.refresh_header_tab();
        self.refresh_device_offline();
        self.refresh_settings_diagnostics();
        self.refresh_tray();
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_secs(20), move || {
            let Some(ui) = weak.upgrade() else { return };
            let was_starting = std::mem::take(&mut ui.state.borrow_mut().starting);
            ui.connecting_label.set_label("Connecting…");
            if was_starting && ui.state.borrow().status.is_none() {
                ui.set_down();
            }
        });
    }

    fn tray_state(&self) -> tray::State {
        let st = self.state.borrow();
        if st.starting {
            return tray::State::Starting;
        }
        match &st.status {
            Some(s) if s.connected => tray::State::Connected,
            Some(_) => tray::State::Disconnected,
            None => tray::State::DaemonDown,
        }
    }

    fn refresh_tray(&self) {
        let state = self.tray_state();
        let visible = self.window.is_visible();
        let telemetry = {
            let st = self.state.borrow();
            tray_telemetry(state, st.status.as_ref(), &st.last)
        };

        if let Some(tray) = self.tray.borrow().as_ref() {
            tray.set(state, visible, telemetry);
        }
    }

    fn handle_daemon_event(self: &Rc<Self>, event: Event) {
        match event {
            Event::Status(status) => self.apply_status(*status),
            Event::Down => self.set_down(),
            Event::CrossControlRequested => {
                self.present();
                self.switch_tab("display");
                self.cross.refresh();
            }
        }
    }

    fn toast(&self, message: &str) {
        if !message.is_empty() {
            self.toasts.add_toast(adw::Toast::new(message));
        }
    }

    fn show_switcher(&self, on: bool) {
        if let Some(act) = self.window.lookup_action("pair").and_downcast::<gio::SimpleAction>() {
            act.set_enabled(on);
        }
    }

    fn command(self: &Rc<Self>, line: String, done: impl FnOnce(&Rc<Self>, Result<Reply, String>) + 'static) {
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || daemon::command(&line))
                .await
                .unwrap_or_else(|_| Err("command thread failed".into()));
            if let Some(ui) = weak.upgrade() {
                done(&ui, result);
            }
        });
    }

    fn toast_reply(&self, result: &Result<Reply, String>) {
        match result {
            Ok(r) if !r.message.is_empty() => self.toast(&r.message),
            Ok(r) => self.toast(if r.ok { "Done" } else { "Failed" }),
            Err(e) => self.toast(e),
        }
    }

    fn set_down(self: &Rc<Self>) {
        if self.state.borrow().starting {
            self.refresh_tray();
            return;
        }
        self.sync_tab_visibility();
        self.apps.set_connected(false);
        self.display.set_connected(false);
        self.webcam.set_connected(false);
        self.cross.set_connected(false);
        self.files.set_connected(false);
        {
            let mut st = self.state.borrow_mut();
            st.status = None;
            st.busy = false;
            st.muted = None;
            if std::mem::take(&mut st.was_connected) {
                st.last.last_connected = Some(lastdevice::now_secs());
                if let Err(e) = lastdevice::save(&st.last) {
                    eprintln!("smartconnect-gui: could not save the last device: {e}");
                }
            }
        }
        self.root.set_visible_child_name("down");
        self.show_switcher(false);
        self.refresh_header_tab();
        self.refresh_down();
        self.refresh_device_offline();
        self.refresh_settings_diagnostics();
        self.refresh_tray();
    }

    fn apply_status(self: &Rc<Self>, status: Status) {
        let entering_main = self.root.visible_child_name().as_deref() != Some("main");
        {
            let mut st = self.state.borrow_mut();
            if !st.logged_first {
                st.logged_first = true;
                eprintln!(
                    "smartconnect-gui: first status from smartconnectd (connected={}, paired={}, {} notifications)",
                    status.connected,
                    status.paired,
                    status.notifications.len()
                );
            }
            if st.show_qr {
                if let Some(qr) = status.pairing_qr.clone() {
                    st.qr_path = Some(qr);
                }
            }
            st.starting = false;
            st.status = Some(status);
        }
        self.remember_device();
        self.show_switcher(true);
        let (connected, muted_known) = {
            let st = self.state.borrow();
            (st.status.as_ref().is_some_and(|s| s.connected), st.muted.is_some())
        };
        self.apps.set_connected(connected);
        self.display.set_connected(connected);
        self.webcam.set_connected(connected);
        self.cross.set_connected(connected);
        self.files.set_connected(connected);
        self.root.set_visible_child_name("main");
        self.refresh_header_tab();
        if entering_main {
            self.on_tab_visible(self.views.visible_child_name().as_deref());
        }
        self.refresh_phone();
        self.refresh_notifications();
        self.refresh_pair();
        self.refresh_settings_diagnostics();
        self.refresh_tray();
        if !muted_known {
            self.load_muted();
        }
    }

    fn remember_device(&self) {
        let mut guard = self.state.borrow_mut();
        let st = &mut *guard;
        let Some(s) = st.status.as_ref() else { return };
        let now = lastdevice::now_secs();
        let save = if s.connected {
            let mut next = st.last.clone();
            next.absorb(s);
            if s.wallpaper.is_some() && s.wallpaper != st.copied_wallpaper {
                if let Some(copy) = s.wallpaper_path().and_then(|p| lastdevice::copy_wallpaper(Path::new(p))) {
                    next.wallpaper = Some(copy);
                }
                st.copied_wallpaper = s.wallpaper.clone();
            }
            let save = !next.same_fields(&st.last) || !st.was_connected || now.saturating_sub(st.last_saved) >= 300;
            next.last_connected = Some(now);
            st.last = next;
            st.was_connected = true;
            save
        } else if s.paired {
            let mut next = st.last.clone();
            next.absorb(s);
            if s.wallpaper.is_some() && s.wallpaper != st.copied_wallpaper {
                if let Some(copy) = s.wallpaper_path().and_then(|p| lastdevice::copy_wallpaper(Path::new(p))) {
                    next.wallpaper = Some(copy);
                }
                st.copied_wallpaper = s.wallpaper.clone();
            }
            let save = !next.same_fields(&st.last);
            st.last = next;
            if st.was_connected {
                st.last.last_connected = Some(now);
                st.was_connected = false;
                true
            } else {
                save
            }
        } else if st.was_connected {
            st.last.last_connected = Some(now);
            st.was_connected = false;
            true
        } else {
            false
        };
        if save {
            st.last_saved = now;
            if let Err(e) = lastdevice::save(&st.last) {
                eprintln!("smartconnect-gui: could not save the last device: {e}");
            }
        }
    }

    fn refresh_phone(&self) {
        let mut st = self.state.borrow_mut();
        let busy = st.busy;
        let pending = st.mirror_pending;
        let mirroring = st.mirror.as_ref().is_some_and(Mirror::running) || self.apps.mirror_session().is_some();
        let Some(s) = st.status.clone() else { return };
        let last = st.last.clone();
        let p = &self.phone;
        let state = if s.connected {
            PhoneState::Connected
        } else if s.paired {
            PhoneState::Disconnected
        } else {
            PhoneState::Unpaired
        };

        let wall = s
            .wallpaper
            .clone()
            .filter(|_| s.wallpaper_path().is_some_and(|p| Path::new(p).is_file()))
            .or_else(|| last.wallpaper_path().map(str::to_owned))
            .filter(|_| state != PhoneState::Unpaired);
        if wall != st.wallpaper {
            st.wallpaper = wall.clone();
            show_wallpaper(&p.wallpaper, &p.thumb_stack, wall.as_deref());
        }
        drop(st);
        set_dimmed(&p.thumb_box, state != PhoneState::Connected);

        let raw_name = s.name.clone().filter(|n| !n.is_empty()).or_else(|| last.name.clone());
        let model = s.model.clone().filter(|m| !m.is_empty()).or_else(|| last.model.clone());
        let display_name = self.resolved_name(raw_name.as_deref(), model.as_deref(), state == PhoneState::Unpaired);

        p.name.set_label(&display_name);
        p.rename_btn.set_visible(state != PhoneState::Unpaired);

        set_dot_online(&p.status_dot, s.connected);
        p.status_pill.set_label(match state {
            PhoneState::Connected => "Continuity online",
            PhoneState::Disconnected if busy => "Handshaking…",
            PhoneState::Disconnected => "Endpoint standby",
            PhoneState::Unpaired => "No phone paired",
        });

        let model_tag = model.as_deref().filter(|m| state != PhoneState::Unpaired && *m != display_name);
        p.model_pill.set_visible(model_tag.is_some());
        if let Some(m) = model_tag {
            p.model_pill.set_label(m);
        }

        let seen = last.last_seen();
        let line = match state {
            PhoneState::Connected => "Connected over Wi-Fi · Cross Control & storage ready".to_owned(),
            PhoneState::Disconnected if busy => "Negotiating connection over Wi-Fi…".to_owned(),
            PhoneState::Disconnected => seen.as_ref().map_or_else(|| "Disconnected".to_owned(), |t| format!("Disconnected · {t}")),
            PhoneState::Unpaired => "Pair your Motorola phone with Smart Connect to get started".to_owned(),
        };
        p.subtitle.set_label(&line);

        // Live values while connected or paired, last cached values while away.
        let mut v = last.clone();
        v.absorb(&s);
        let values = if state != PhoneState::Unpaired && v.known() {
            Some(v)
        } else {
            None
        };
        p.stats_wrap.set_visible(values.is_some());
        p.offline_caption.set_visible(state != PhoneState::Connected && values.is_some());
        if let Some(v) = &values {
            self.fill_monochrome_telemetry(v, state == PhoneState::Connected);
        }
        set_dimmed(&p.stats_wrap, state != PhoneState::Connected);

        // Unread notifications shortcut
        let unread = s.unread.unwrap_or(0).max(0);
        p.unread_card.set_visible(state == PhoneState::Connected && unread > 0);
        p.unread_label.set_label(&match unread {
            1 => "1 unread notification from your phone".to_owned(),
            n => format!("{n} unread notifications from your phone"),
        });

        // Phone Hero action buttons
        p.mirror.set_visible(state == PhoneState::Connected || mirroring);
        p.mirror.set_sensitive(!pending && (s.connected || mirroring));
        p.mirror.set_label(if pending {
            "Starting…"
        } else if mirroring {
            "Stop Mirror"
        } else {
            "Mirror"
        });
        set_class(&p.mirror, "destructive-action", mirroring);
        set_class(&p.mirror, "sc-btn-secondary", !mirroring);

        p.telemetry.set_visible(state != PhoneState::Unpaired);
        p.pair.set_visible(state == PhoneState::Unpaired);

        p.connect.set_visible(state != PhoneState::Unpaired);
        p.connect.set_sensitive(!busy);
        p.connect_spinner.set_visible(busy);
        p.connect_label.set_label(if busy {
            if s.connected { "Disconnecting…" } else { "Connecting…" }
        } else if s.connected {
            "Disconnect"
        } else {
            "Connect"
        });
        set_class(&p.connect, "sc-btn-primary", !s.connected);
        set_class(&p.connect, "sc-btn-secondary", s.connected);

        // Cross Control Quick-Launch Bento
        p.cross_section.set_visible(s.paired);
        p.cross_edge.set_label(&format!("Edge: {}", self.cross.edge_label()));
        let active_cc = self.cross.active_mode_id();
        for (pill, id) in p.cross_pills.iter().zip(["mouse", "duplicate", "extend"]) {
            let on = active_cc == Some(id);
            set_class(pill, "sc-tag-active", on);
            set_class(pill, "sc-tag", !on);
        }

        // System Continuity 3-Column Diagnostics
        p.continuity_section.set_visible(s.paired);
        if let Some(recent) = self.apps.recent_app() {
            p.recent_icon_slot.set(&recent.query());
            p.recent_icon_stack.set_visible_child_name("app");
            p.recent_name.set_label(&recent.name);
            p.recent_name.set_tooltip_text(Some(&recent.pkg));
            p.recent_sub.set_label("Last streamed · Ready");
            p.recent_btn.set_label("Launch");
            *p.recent_pkg.borrow_mut() = Some(recent.pkg);
        } else {
            p.recent_icon_stack.set_visible_child_name("empty");
            p.recent_name.set_label("No recent streams");
            p.recent_name.set_tooltip_text(None);
            let cnt = self.apps.app_count();
            p.recent_sub.set_label(&if cnt > 0 { format!("{cnt} apps ready in Launchpad") } else { "Browse phone apps".to_owned() });
            p.recent_btn.set_label("Apps");
            *p.recent_pkg.borrow_mut() = None;
        }
        let fp = prefs::load().files;
        p.mount_path.set_label(&format_display_path(&fp.mount_path()));
        p.mount_status.set_label(&self.files.mount_status_label());
        p.share_path.set_label(&format_display_path(&fp.share_path()));
        p.share_status.set_label(&self.files.share_status_label());
        p.webcam_status.set_label(&self.webcam.summary_line());
        p.webcam_btn.set_label(if self.webcam.is_running() { "Manage" } else { "Open" });

        // Sidebar Endpoint Switcher, Footer Telemetry, and Header Breadcrumb/CTA
        self.sync_chrome_online(&display_name, &s, &last, values.as_ref(), state, busy, seen.as_deref());
    }

    fn sync_chrome_online(
        &self,
        display_name: &str,
        s: &Status,
        last: &LastDevice,
        values: Option<&LastDevice>,
        state: PhoneState,
        busy: bool,
        seen: Option<&str>,
    ) {
        let sb = &self.sidebar;
        let d = &sb.device;
        d.label.set_label(display_name);
        set_dot_online(&d.dot, s.connected);

        let bat_opt = s.battery.or(last.battery);
        let compact_bat = bat_opt.filter(|_| state != PhoneState::Unpaired).map(|b| format!(" · {b}%")).unwrap_or_default();
        let sb_sub = match state {
            PhoneState::Connected => format!("Online{compact_bat}"),
            PhoneState::Disconnected if busy => "Connecting…".to_owned(),
            PhoneState::Disconnected => format!("Offline{compact_bat}"),
            PhoneState::Unpaired => "Unpaired".to_owned(),
        };
        d.sub_label.set_label(&sb_sub);

        d.pop_active_name.set_label(display_name);
        d.pop_active_check.widget().set_visible(s.connected);
        d.pop_sub.set_label(&match state {
            PhoneState::Connected => match s.battery {
                Some(b) => format!("Wi-Fi · {b}%"),
                None => "Wi-Fi".to_owned(),
            },
            PhoneState::Disconnected if busy => "Connecting…".to_owned(),
            PhoneState::Disconnected => seen.map_or_else(|| "Disconnected".to_owned(), capitalize),
            PhoneState::Unpaired => "Scan QR to pair a device".to_owned(),
        });
        d.rename.set_sensitive(state != PhoneState::Unpaired);
        d.pair.set_sensitive(true);
        d.connect.set_visible(s.paired);
        d.connect.set_sensitive(!busy);
        if let Some(label) = d.connect.child().and_downcast::<gtk::Label>() {
            label.set_label(if busy {
                "Working…"
            } else if s.connected {
                "Disconnect"
            } else {
                "Connect"
            });
        }

        // Sidebar footer telemetry
        if let Some(v) = values {
            let charging = v.charging && state == PhoneState::Connected;
            sb.foot_bat_icon.set_kind(battery_icon_kind(v.battery, charging));
            sb.foot_bat_val.set_label(&v.battery.map_or_else(|| "—".to_owned(), |b| format!("{b}%")));

            sb.foot_wifi_icon.set_kind(wifi_icon_kind(v));
            set_class(sb.foot_wifi_icon.widget(), "sc-primary", v.wifi);
            set_class(sb.foot_wifi_icon.widget(), "sc-secondary", !v.wifi);
            sb.foot_wifi_icon.queue_draw();
            sb.foot_wifi_val.set_label(wifi_summary_word(v));

            sb.foot_bt_icon.set_kind(IconKind::Bluetooth { on: v.bluetooth });
            set_class(sb.foot_bt_icon.widget(), "sc-primary", v.bluetooth);
            set_class(sb.foot_bt_icon.widget(), "sc-secondary", !v.bluetooth);
            sb.foot_bt_icon.queue_draw();
            sb.foot_bt_val.set_label(if v.bluetooth { "On" } else { "Off" });
        } else {
            sb.foot_bat_icon.set_kind(IconKind::Battery { pct: None, charging: false });
            sb.foot_bat_val.set_label("—");
            sb.foot_wifi_icon.set_kind(IconKind::WifiOff);
            set_class(sb.foot_wifi_icon.widget(), "sc-primary", false);
            set_class(sb.foot_wifi_icon.widget(), "sc-secondary", true);
            sb.foot_wifi_val.set_label("—");
            sb.foot_bt_icon.set_kind(IconKind::Bluetooth { on: false });
            set_class(sb.foot_bt_icon.widget(), "sc-primary", false);
            set_class(sb.foot_bt_icon.widget(), "sc-secondary", true);
            sb.foot_bt_val.set_label("—");
        }

        // Sidebar footer CTA + Header CTA + Breadcrumb
        sb.foot_cta.set_sensitive(!busy);
        sb.foot_cta_spinner.set_visible(busy);
        sb.foot_cta_dot.set_visible(!busy && s.connected);
        set_dot_online(&sb.foot_cta_dot, true);
        sb.foot_cta_label.set_label(match state {
            _ if busy => "Handshaking…",
            PhoneState::Connected => "Disconnect device",
            PhoneState::Disconnected => "Connect device",
            PhoneState::Unpaired => "Pair a phone",
        });
        set_class(&sb.foot_cta, "sc-btn-primary", !s.connected);
        set_class(&sb.foot_cta, "sc-btn-secondary", s.connected);
        sb.sync_foot_cta_compact();

        let h = &self.header;
        h.crumb_device.set_label(display_name);
        h.status_pill.set_label(match state {
            PhoneState::Connected => "Connected",
            PhoneState::Disconnected if busy => "Connecting…",
            PhoneState::Disconnected => "Disconnected",
            PhoneState::Unpaired => "Unpaired",
        });
        h.connect.set_sensitive(!busy);
        h.connect_spinner.set_visible(busy);
        h.connect_label.set_label(match state {
            _ if busy => "Working…",
            PhoneState::Connected => "Disconnect",
            PhoneState::Disconnected => "Connect",
            PhoneState::Unpaired => "Pair",
        });
        set_class(&h.connect, "sc-btn-primary", !s.connected);
        set_class(&h.connect, "sc-btn-secondary", s.connected);
    }

    fn fill_monochrome_telemetry(&self, v: &LastDevice, live: bool) {
        let p = &self.phone;
        let pre = if live { "" } else { "Last known · " };

        match v.battery {
            Some(b) => {
                let b_clamped = b.clamp(0, 100);
                let charging = v.charging && live;
                p.bat_icon.set_kind(battery_icon_kind(Some(b_clamped), charging));
                p.bat_val.set_label(&format!("{b}%"));
                let lit = ((b_clamped as f64) / 20.0).ceil() as usize;
                for (i, seg) in p.bat_segments.iter().enumerate() {
                    set_class(seg, "sc-indicator-fill", i < lit);
                    set_class(seg, "sc-indicator-empty", i >= lit);
                    set_class(seg, "sc-seg-on", i < lit);
                    set_class(seg, "sc-seg-off", i >= lit);
                }
                p.bat_sub.set_label(if charging {
                    "Charging via USB/AC"
                } else if live {
                    "Live battery telemetry"
                } else {
                    "Last known charge"
                });
            }
            None => {
                p.bat_icon.set_kind(IconKind::Battery { pct: None, charging: false });
                p.bat_val.set_label("—");
                for seg in &p.bat_segments {
                    set_class(seg, "sc-indicator-fill", false);
                    set_class(seg, "sc-indicator-empty", true);
                    set_class(seg, "sc-seg-on", false);
                    set_class(seg, "sc-seg-off", true);
                }
                p.bat_sub.set_label(&format!("{pre}Unknown"));
            }
        }

        let wifi_word = wifi_summary_word(v);
        p.wifi_icon.set_kind(wifi_icon_kind(v));
        set_class(p.wifi_icon.widget(), "sc-primary", v.wifi && live);
        set_class(p.wifi_icon.widget(), "sc-secondary", !(v.wifi && live));
        p.wifi_icon.queue_draw();
        let lit_wifi = if v.wifi { signal_bars_count(v.wifi_signal) } else { 0 };
        for (i, bar) in p.wifi_bars.iter().enumerate() {
            set_class(bar, "sc-indicator-fill", i < lit_wifi);
            set_class(bar, "sc-indicator-empty", i >= lit_wifi);
            set_class(bar, "sc-seg-on", i < lit_wifi);
            set_class(bar, "sc-seg-off", i >= lit_wifi);
        }
        match signal_level(v.wifi_signal).filter(|_| v.wifi) {
            Some(_) => {
                p.wifi_val.set_label(wifi_word);
                p.wifi_sub.set_label(if live { "Active Wi-Fi continuity" } else { "Last known signal" });
            }
            None if v.wifi => {
                p.wifi_val.set_label("On");
                p.wifi_sub.set_label(if live { "Wi-Fi radio enabled" } else { "Last known state" });
            }
            None => {
                p.wifi_val.set_label("Off");
                p.wifi_sub.set_label(if live { "Wi-Fi disabled" } else { "Last known state" });
            }
        }

        let cell_word = signal_text(v.cell_signal);
        let lit_cell = signal_bars_count(v.cell_signal);
        p.cell_icon.set_kind(IconKind::Cellular { bars: lit_cell as u8 });
        set_class(p.cell_icon.widget(), "sc-primary", lit_cell > 0 && live);
        set_class(p.cell_icon.widget(), "sc-secondary", !(lit_cell > 0 && live));
        p.cell_icon.queue_draw();
        p.cell_val.set_label(cell_word);
        for (i, bar) in p.cell_bars.iter().enumerate() {
            set_class(bar, "sc-indicator-fill", i < lit_cell);
            set_class(bar, "sc-indicator-empty", i >= lit_cell);
            set_class(bar, "sc-seg-on", i < lit_cell);
            set_class(bar, "sc-seg-off", i >= lit_cell);
        }
        p.cell_sub.set_label(if live { "Mobile signal" } else { "Last known" });

        p.bt_icon.set_kind(IconKind::Bluetooth { on: v.bluetooth });
        set_class(p.bt_icon.widget(), "sc-primary", v.bluetooth);
        set_class(p.bt_icon.widget(), "sc-secondary", !v.bluetooth);
        p.bt_icon.queue_draw();
        if v.bluetooth {
            p.bt_val.set_label("On");
            p.bt_sub.set_label(if live { "BLE proximity active" } else { "Last known state" });
        } else {
            p.bt_val.set_label("Off");
            p.bt_sub.set_label(if live { "Radio disabled" } else { "Last known state" });
        }
    }

    fn refresh_device_offline(&self) {
        let st = self.state.borrow();
        let last = st.last.clone();
        let starting = st.starting || st.service_starting;
        drop(st);

        let display_name = self.resolved_name(last.name.as_deref(), last.model.as_deref(), !last.known());
        let sb = &self.sidebar;
        let d = &sb.device;
        d.label.set_label(if last.known() { &display_name } else { "Smart Connect" });
        d.sub_label.set_label(if starting { "Starting…" } else { "Service stopped" });
        set_dot_online(&d.dot, false);

        d.pop_active_name.set_label(if last.known() { &display_name } else { "Smart Connect" });
        d.pop_sub.set_label(if starting { "Starting the Smart Connect service…" } else { "Smart Connect service isn't running" });
        d.pop_active_check.widget().set_visible(false);
        d.rename.set_sensitive(false);
        d.pair.set_sensitive(false);
        d.connect.set_visible(true);
        d.connect.set_sensitive(!starting);
        if let Some(label) = d.connect.child().and_downcast::<gtk::Label>() {
            label.set_label(if starting { "Starting…" } else { "Start service" });
        }

        sb.foot_bat_icon.set_kind(IconKind::Battery { pct: None, charging: false });
        sb.foot_bat_val.set_label("—");
        sb.foot_wifi_icon.set_kind(IconKind::WifiOff);
        sb.foot_wifi_val.set_label("—");
        sb.foot_bt_icon.set_kind(IconKind::Bluetooth { on: false });
        sb.foot_bt_val.set_label("—");
        sb.foot_cta.set_sensitive(!starting);
        sb.foot_cta_spinner.set_visible(starting);
        sb.foot_cta_dot.set_visible(false);
        sb.foot_cta_label.set_label(if starting { "Starting service…" } else { "Start service" });
        set_class(&sb.foot_cta, "sc-btn-primary", true);
        set_class(&sb.foot_cta, "sc-btn-secondary", false);
        sb.sync_foot_cta_compact();

        let h = &self.header;
        h.crumb_device.set_label(if last.known() { &display_name } else { "Smart Connect" });
        h.status_pill.set_label(if starting { "Starting…" } else { "Service stopped" });
        h.connect.set_sensitive(!starting);
        h.connect_spinner.set_visible(starting);
        h.connect_label.set_label(if starting { "Starting…" } else { "Start service" });
        set_class(&h.connect, "sc-btn-primary", true);
        set_class(&h.connect, "sc-btn-secondary", false);
    }

    fn refresh_down(&self) {
        let mut st = self.state.borrow_mut();
        let last = st.last.clone();
        self.down.card.set_visible(last.known());
        let name = self.resolved_name(last.name.as_deref(), last.model.as_deref(), false);
        self.down.name.set_label(&name);
        self.down.sub.set_label(&last.last_seen().map_or_else(|| "Not connected yet".to_owned(), |t| capitalize(&t)));
        let wall = last.wallpaper_path().map(str::to_owned);
        if wall != st.down_wallpaper {
            st.down_wallpaper = wall.clone();
            show_wallpaper(&self.down.wallpaper, &self.down.wallpaper_stack, wall.as_deref());
        }
    }

    fn toggle_connection(self: &Rc<Self>) {
        let connected = {
            let mut st = self.state.borrow_mut();
            if st.busy {
                return;
            }
            st.busy = true;
            st.status.as_ref().is_some_and(|s| s.connected)
        };
        self.sidebar.foot_cta_error.set_visible(false);
        self.refresh_phone();
        let cmd = if connected { "disconnect" } else { "connect" };
        self.command(cmd.into(), move |ui, result| {
            ui.state.borrow_mut().busy = false;
            match &result {
                Ok(r) if !r.ok => {
                    let why = if r.message.is_empty() { "no reason given" } else { r.message.as_str() };
                    let full_err = format!("Couldn't {cmd}: {why}");
                    ui.sidebar.foot_cta_error.set_label(&format_connect_error(&full_err));
                    ui.sidebar.foot_cta_error.set_visible(true);
                    ui.toast(&full_err);
                }
                Err(e) => {
                    ui.sidebar.foot_cta_error.set_label(&format_connect_error(e));
                    ui.sidebar.foot_cta_error.set_visible(true);
                    ui.toast(e);
                }
                _ => {
                    ui.sidebar.foot_cta_error.set_visible(false);
                    ui.toast_reply(&result);
                }
            }
            ui.refresh_phone();
        });
    }

    fn toggle_mirror(self: &Rc<Self>) {
        if let Some(sid) = self.apps.mirror_session() {
            let weak = Rc::downgrade(self);
            glib::spawn_future_local(async move {
                let result = gio::spawn_blocking(move || apps::close(sid)).await.unwrap_or_else(|_| Err("close thread failed".into()));
                let Some(ui) = weak.upgrade() else { return };
                if let Err(e) = result {
                    ui.toast(&e);
                }
                ui.apps.poll_soon();
            });
            return;
        }
        {
            let mut st = self.state.borrow_mut();
            if st.mirror_pending {
                return;
            }
            if let Some(mirror) = st.mirror.as_mut().filter(|m| m.running()) {
                mirror.stop();
                drop(st);
                self.refresh_phone();
                return;
            }
            st.mirror_pending = true;
        }
        self.refresh_phone();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(apps::start_mirror).await.unwrap_or_else(|_| Err("mirror thread failed".into()));
            let Some(ui) = weak.upgrade() else { return };
            ui.state.borrow_mut().mirror_pending = false;
            match result {
                Ok(_) => {
                    ui.toast("Mirroring opens in its own window");
                    ui.apps.poll_soon();
                }
                Err(e) => {
                    eprintln!("smartconnect-gui: stream host unavailable ({e}); running the viewer standalone");
                    ui.start_viewer();
                }
            }
            ui.refresh_phone();
        });
    }

    fn start_viewer(self: &Rc<Self>) {
        let started = {
            let mut st = self.state.borrow_mut();
            let mirror = st.mirror.get_or_insert_with(Mirror::viewer);
            match mirror.start(&[]) {
                Ok(()) => true,
                Err(e) => {
                    drop(st);
                    self.toast(&e);
                    false
                }
            }
        };
        if started {
            self.watch_mirror();
        }
    }

    fn watch_mirror(self: &Rc<Self>) {
        let weak: Weak<Self> = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(500), move || {
            let Some(ui) = weak.upgrade() else { return glib::ControlFlow::Break };
            let exit = ui.state.borrow_mut().mirror.as_mut().and_then(Mirror::poll);
            match exit {
                None => glib::ControlFlow::Continue,
                Some(exit) => {
                    if let Exit::Failed(msg) = exit {
                        ui.toast(&msg);
                    }
                    ui.apps.poll_soon();
                    ui.refresh_phone();
                    glib::ControlFlow::Break
                }
            }
        });
    }

    // ── Notifications page ──────────────────────────────────────────────────

    fn refresh_notifications(self: &Rc<Self>) {
        let raw = match &self.state.borrow().status {
            Some(s) => s.notifications.clone(),
            None => return,
        };
        let connected = self.state.borrow().status.as_ref().is_some_and(|s| s.connected);

        let notifications: Vec<Notification> = {
            let mut st = self.state.borrow_mut();
            let present: HashSet<&String> = raw.iter().map(|n| &n.key).collect();
            st.dismissed.retain(|k| present.contains(k));
            raw.iter().filter(|n| !st.dismissed.contains(&n.key)).cloned().collect()
        };

        let count = notifications.len();
        self.sidebar.notif_badge.set_visible(count > 0);
        if count > 0 {
            self.sidebar.notif_badge.set_label(&count.to_string());
        }
        self.notifs.empty.set_visible(notifications.is_empty());
        self.notifs.today.set_visible(!notifications.is_empty());
        self.notifs.list.set_visible(!notifications.is_empty());

        let mut st = self.state.borrow_mut();
        for n in notifications.iter().filter(|n| !n.pkg.is_empty() && !n.app.is_empty()) {
            st.app_names.insert(n.pkg.clone(), n.app.clone());
        }
        st.rows.retain(|key, row| {
            let keep = notifications.iter().any(|n| &n.key == key);
            if !keep {
                self.notifs.list.remove(&row.row);
            }
            keep
        });
        for n in &notifications {
            if !st.rows.contains_key(&n.key) {
                let row = self.notification_row(n);
                st.rows.insert(n.key.clone(), row);
            }
            let muted = st.muted.as_ref().is_some_and(|m| m.contains(&n.pkg));
            let row = st.rows.get_mut(&n.key).expect("row just inserted");
            if row.data != *n {
                row.update(n, &self.apps.icon_query(&n.pkg, &n.app));
            }
            row.send.set_sensitive(connected);
            row.entry.set_sensitive(connected);
            row.open_item.set_sensitive(connected);
            row.set_muted(muted);
        }
        let mut child = self.notifs.list.first_child();
        let in_order = notifications.iter().all(|n| {
            let ok = child.as_ref() == Some(st.rows[&n.key].row.upcast_ref());
            child = child.as_ref().and_then(|c| c.next_sibling());
            ok
        });
        if !in_order {
            for n in &notifications {
                let row = &st.rows[&n.key].row;
                if row.parent().is_some() {
                    self.notifs.list.remove(row);
                }
            }
            for n in &notifications {
                self.notifs.list.append(&st.rows[&n.key].row);
            }
        }
    }

    fn notification_row(self: &Rc<Self>, n: &Notification) -> NotifRow {
        let icon = IconSlot::new(32);
        icon.widget().set_valign(gtk::Align::Start);
        let header = gtk::Label::builder().xalign(0.0).wrap(true).hexpand(true).css_classes(["heading"]).build();
        let sub = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["caption", "sc-muted"]).build();
        let name_col = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
        name_col.append(&header);
        name_col.append(&sub);

        let open_item = menu_item("Open on phone");
        let dismiss_item = menu_item("Dismiss");
        let mute_item = menu_item("Mute");
        let menu_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
        menu_box.append(&open_item);
        menu_box.append(&dismiss_item);
        menu_box.append(&mute_item);
        let menu_pop = gtk::Popover::builder().child(&menu_box).width_request(180).build();
        let menu = gtk::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .valign(gtk::Align::Start)
            .css_classes(["flat", "circular"])
            .popover(&menu_pop)
            .build();

        let header_box = gtk::Box::builder().spacing(10).build();
        header_box.append(icon.widget());
        header_box.append(&name_col);
        header_box.append(&menu);

        let body = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .selectable(true)
            .build();
        let entry = gtk::Entry::builder().hexpand(true).placeholder_text("Reply…").build();
        let send = gtk::Button::builder().icon_name("mail-send-symbolic").tooltip_text("Send reply").css_classes(["suggested-action"]).build();
        let reply_box = gtk::Box::builder().spacing(6).margin_top(6).css_classes(["linked"]).build();
        reply_box.append(&entry);
        reply_box.append(&send);
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .css_classes(["sc-notif"])
            .build();
        column.append(&header_box);
        column.append(&body);
        column.append(&reply_box);
        let row = gtk::ListBoxRow::builder().activatable(false).child(&column).build();

        let key = n.key.clone();
        let weak = Rc::downgrade(self);
        let pop = menu_pop.downgrade();
        open_item.connect_clicked(move |_| {
            if let Some(p) = pop.upgrade() {
                p.popdown();
            }
            let Some(ui) = weak.upgrade() else { return };
            let data = ui.state.borrow().rows.get(&key).map(|r| r.data.clone());
            if let Some(n) = data {
                ui.open_on_phone(&n);
            }
        });
        let key = n.key.clone();
        let weak = Rc::downgrade(self);
        let pop = menu_pop.downgrade();
        dismiss_item.connect_clicked(move |_| {
            if let Some(p) = pop.upgrade() {
                p.popdown();
            }
            if let Some(ui) = weak.upgrade() {
                ui.dismiss_notification(&key);
            }
        });
        let key = n.key.clone();
        let weak = Rc::downgrade(self);
        let pop = menu_pop.downgrade();
        mute_item.connect_clicked(move |_| {
            if let Some(p) = pop.upgrade() {
                p.popdown();
            }
            let Some(ui) = weak.upgrade() else { return };
            let data = ui.state.borrow().rows.get(&key).map(|r| r.data.clone());
            if let Some(n) = data.filter(|n| !n.pkg.is_empty()) {
                let muted = ui.state.borrow().muted.as_ref().is_some_and(|m| m.contains(&n.pkg));
                ui.set_app_muted(&n.pkg, !muted);
            }
        });

        let key = n.key.clone();
        let weak = Rc::downgrade(self);
        let entry_ref = entry.downgrade();
        let send_reply = move || {
            let (Some(ui), Some(entry)) = (weak.upgrade(), entry_ref.upgrade()) else { return };
            let text = entry.text().trim().to_owned();
            if text.is_empty() {
                return;
            }
            entry.set_sensitive(false);
            let entry_weak = entry.downgrade();
            ui.command(daemon::reply_line(&key, &text), move |ui, result| {
                if let Some(entry) = entry_weak.upgrade() {
                    entry.set_sensitive(true);
                    if matches!(result, Ok(Reply { ok: true, .. })) {
                        entry.set_text("");
                    }
                }
                ui.toast_reply(&result);
            });
        };
        let send_reply = Rc::new(send_reply);
        let f = send_reply.clone();
        entry.connect_activate(move |_| f());
        send.connect_clicked(move |_| send_reply());

        let mut r = NotifRow { row, icon, header, sub, body, reply_box, entry, send, menu, open_item, mute_item, data: Notification::default() };
        r.update(n, &self.apps.icon_query(&n.pkg, &n.app));
        r.set_muted(false);
        r
    }

    fn open_on_phone(self: &Rc<Self>, n: &Notification) {
        if !self.state.borrow().status.as_ref().is_some_and(|s| s.connected) {
            self.toast("The phone is not connected");
            return;
        }
        self.command(daemon::notif_open_line(&n.key, n.service), |ui, result| ui.toast_reply(&result));
    }

    fn dismiss_notification(self: &Rc<Self>, key: &str) {
        self.state.borrow_mut().dismissed.insert(key.to_owned());
        self.refresh_notifications();
    }

    fn clear_all_notifications(self: &Rc<Self>) {
        {
            let mut st = self.state.borrow_mut();
            let keys: Vec<String> = match &st.status {
                Some(s) => s.notifications.iter().map(|n| n.key.clone()).collect(),
                None => return,
            };
            st.dismissed.extend(keys);
        }
        self.refresh_notifications();
    }

    fn load_muted(self: &Rc<Self>) {
        {
            let mut st = self.state.borrow_mut();
            if st.muted_loading || st.status.is_none() {
                return;
            }
            st.muted_loading = true;
        }
        self.command(daemon::mute_line(None), |ui, result| {
            ui.state.borrow_mut().muted_loading = false;
            let list = result.as_ref().ok().and_then(Reply::muted).unwrap_or_else(|| {
                eprintln!("smartconnect-gui: no muted-app list from smartconnectd");
                Vec::new()
            });
            ui.set_muted_list(list);
        });
    }

    fn app_name(&self, pkg: &str) -> String {
        let known = self.state.borrow().app_names.get(pkg).cloned();
        known.or_else(|| self.apps.app_name(pkg)).unwrap_or_else(|| pkg.to_owned())
    }

    fn set_app_muted(self: &Rc<Self>, pkg: &str, mute: bool) {
        let name = self.app_name(pkg);
        self.command(daemon::mute_line(Some((pkg, mute))), move |ui, result| match &result {
            Ok(reply) if reply.ok => {
                if let Some(list) = reply.muted() {
                    ui.set_muted_list(list);
                }
                ui.toast(&if mute { format!("{name} muted: no more desktop popups from it") } else { format!("{name} unmuted") });
            }
            _ => {
                ui.toast_reply(&result);
                ui.refresh_notifications();
            }
        });
    }

    fn set_muted_list(self: &Rc<Self>, mut list: Vec<String>) {
        list.sort();
        if self.state.borrow().muted.as_ref() == Some(&list) {
            self.refresh_notifications();
            return;
        }
        let old_rows = std::mem::take(&mut self.state.borrow_mut().muted_rows);
        for row in old_rows {
            self.notifs.muted.remove(&row);
        }
        let mut rows = Vec::new();
        for pkg in &list {
            let name = self.app_name(pkg);
            let row = adw::ActionRow::builder().title(&name).use_markup(false).build();
            if name != *pkg {
                row.set_subtitle(pkg);
            }
            let unmute = gtk::Button::builder().label("Unmute").css_classes(["sc-btn-secondary"]).valign(gtk::Align::Center).build();
            let weak = Rc::downgrade(self);
            let pkg = pkg.clone();
            unmute.connect_clicked(move |b| {
                b.set_sensitive(false);
                if let Some(ui) = weak.upgrade() {
                    ui.set_app_muted(&pkg, false);
                }
            });
            row.add_suffix(&unmute);
            self.notifs.muted.add_row(&row);
            rows.push(row);
        }
        self.notifs.muted.set_subtitle(&match list.len() {
            1 => "1 app shows no desktop popups".to_owned(),
            n => format!("{n} apps show no desktop popups"),
        });
        self.notifs.muted_group.set_visible(!list.is_empty());
        {
            let mut st = self.state.borrow_mut();
            st.muted_rows = rows;
            st.muted = Some(list);
        }
        self.refresh_notifications();
    }

    // ── Pair dialog ─────────────────────────────────────────────────────────

    fn open_pair_dialog(self: &Rc<Self>) {
        self.pair.dialog.present(Some(&self.window));
        self.request_pairing();
    }

    fn request_pairing(self: &Rc<Self>) {
        self.pair.button.set_sensitive(false);
        self.command("pair".into(), |ui, result| {
            ui.pair.button.set_sensitive(true);
            if let Ok(reply) = &result {
                if reply.ok {
                    let mut st = ui.state.borrow_mut();
                    st.show_qr = true;
                    st.qr_path = reply
                        .raw
                        .get("qr")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| st.status.as_ref().and_then(|s| s.pairing_qr.clone()));
                    drop(st);
                    ui.pair.qr.set_filename(None::<&std::path::Path>);
                } else {
                    ui.toast_reply(&result);
                }
            } else {
                ui.toast_reply(&result);
            }
            ui.refresh_pair();
        });
    }

    fn refresh_pair(&self) {
        let st = self.state.borrow();
        let path = st.qr_path.as_deref().filter(|_| st.show_qr).map(|p| p.split('?').next().unwrap_or(p));
        match path {
            Some(path) => {
                let current = self.pair.qr.file().and_then(|f| f.path());
                if current.as_deref() != Some(std::path::Path::new(path)) {
                    self.pair.qr.set_filename(Some(path));
                }
                self.pair.qr_box.set_visible(true);
                self.pair.spinner.set_visible(true);
                self.pair.status.set_label("Waiting for phone… the phone connects automatically once pairing finishes.");
            }
            None => {
                self.pair.qr_box.set_visible(false);
                self.pair.spinner.set_visible(true);
                self.pair.status.set_label("Requesting a pairing code…");
            }
        }
    }
}

fn tray_telemetry(
    state: tray::State,
    status: Option<&Status>,
    last: &LastDevice,
) -> Option<tray::PhoneTelemetry> {
    let v = status
        .map(|s| {
            let mut d = last.clone();
            d.absorb(s);
            d
        })
        .unwrap_or_else(|| last.clone());
    if !v.known() {
        return None;
    }
    let name = v.name.clone().or_else(|| v.model.clone()).unwrap_or_else(|| "Phone".to_string());
    let status = match state {
        tray::State::Connected => "Connected".to_string(),
        tray::State::Disconnected => "Standby · Disconnected".to_string(),
        tray::State::Starting => "Starting…".to_string(),
        tray::State::DaemonDown => "Daemon Offline".to_string(),
    };
    Some(tray::PhoneTelemetry {
        name,
        status,
        battery: v.battery,
        charging: v.charging,
        wifi_word: wifi_summary_word(&v).to_string(),
        cell_word: signal_text(v.cell_signal).to_string(),
        bluetooth: v.bluetooth,
    })
}

/// Manages `--background` tray-only mode vs full window initialization. In `--background`, GTK
/// CSS/widgets and child-page helpers stay unconstructed until the window or a UI route is opened.
pub struct AppController {
    app: adw::Application,
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    daemon_ctl: Rc<RefCell<Daemon>>,
    tray: Rc<RefCell<Option<tray::Tray>>>,
    last: RefCell<LastDevice>,
    last_status: RefCell<Option<Status>>,
    starting: Cell<bool>,
    started_services: Cell<bool>,
    was_connected: Cell<bool>,
    init_ui_theme: Rc<dyn Fn()>,
    ui: RefCell<Option<Rc<Ui>>>,
}

impl AppController {
    pub fn new(app: &adw::Application, init_ui_theme: Rc<dyn Fn()>) -> Rc<Self> {
        Rc::new(Self {
            app: app.clone(),
            hold: RefCell::default(),
            daemon_ctl: Rc::default(),
            tray: Rc::default(),
            last: RefCell::new(lastdevice::load()),
            last_status: RefCell::default(),
            starting: Cell::new(false),
            started_services: Cell::new(false),
            was_connected: Cell::new(false),
            init_ui_theme,
            ui: RefCell::default(),
        })
    }

    fn ensure_background_services(self: &Rc<Self>) {
        if self.started_services.replace(true) {
            return;
        }
        *self.hold.borrow_mut() = Some(self.app.hold());
        if let Some((tray, commands)) = tray::Tray::spawn() {
            *self.tray.borrow_mut() = Some(tray);
            let weak = Rc::downgrade(self);
            glib::spawn_future_local(async move {
                while let Ok(cmd) = commands.recv().await {
                    let Some(ctrl) = weak.upgrade() else { break };
                    ctrl.handle_tray_command(cmd);
                }
            });
        }
        let events = daemon::subscribe();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(event) = events.recv().await {
                let Some(ctrl) = weak.upgrade() else { break };
                ctrl.handle_daemon_event(event);
            }
        });
        let daemon_ctl = self.daemon_ctl.clone();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            if let Ok((daemon, started)) = gio::spawn_blocking(Daemon::ensure_running).await {
                *daemon_ctl.borrow_mut() = daemon;
                if started {
                    if let Some(ctrl) = weak.upgrade() {
                        if let Some(ui) = ctrl.ui.borrow().as_ref().cloned() {
                            ui.begin_starting();
                        } else {
                            ctrl.starting.set(true);
                            ctrl.refresh_tray();
                            let weak2 = Rc::downgrade(&ctrl);
                            glib::timeout_add_local_once(Duration::from_secs(20), move || {
                                if let Some(c) = weak2.upgrade() {
                                    c.starting.set(false);
                                    if c.ui.borrow().is_none() {
                                        c.refresh_tray();
                                    }
                                }
                            });
                        }
                    }
                }
            }
        });
        self.refresh_tray();
    }

    pub fn activate(self: &Rc<Self>, show_window: bool) {
        self.ensure_background_services();
        if show_window {
            self.ensure_ui().present();
        }
    }

    fn ensure_ui(self: &Rc<Self>) -> Rc<Ui> {
        if let Some(ui) = self.ui.borrow().as_ref() {
            return ui.clone();
        }
        (self.init_ui_theme)();
        let ui = Ui::new(&self.app);
        ui.start_with_shared(self.daemon_ctl.clone(), self.tray.clone());
        if let Some(status) = self.last_status.borrow().clone() {
            ui.apply_status(status);
        } else if self.starting.get() {
            ui.begin_starting();
        }
        *self.ui.borrow_mut() = Some(ui.clone());
        self.hold.borrow_mut().take();
        ui
    }

    fn tray_state(&self) -> tray::State {
        if self.starting.get() {
            return tray::State::Starting;
        }
        match self.last_status.borrow().as_ref() {
            Some(s) if s.connected => tray::State::Connected,
            Some(_) => tray::State::Disconnected,
            None => tray::State::DaemonDown,
        }
    }

    fn refresh_tray(&self) {
        let state = self.tray_state();
        let telemetry = tray_telemetry(state, self.last_status.borrow().as_ref(), &self.last.borrow());
        if let Some(tray) = self.tray.borrow().as_ref() {
            tray.set(state, false, telemetry);
        }
    }

    fn handle_daemon_event(self: &Rc<Self>, event: Event) {
        if let Some(ui) = self.ui.borrow().as_ref().cloned() {
            ui.handle_daemon_event(event);
            return;
        }
        match event {
            Event::Status(status) => {
                self.starting.set(false);
                {
                    let mut last = self.last.borrow_mut();
                    last.absorb(&status);
                    if status.connected {
                        last.last_connected = Some(lastdevice::now_secs());
                    }
                }
                self.was_connected.set(status.connected);
                let connected = status.connected;
                *self.last_status.borrow_mut() = Some(*status);
                self.refresh_tray();
                // Keep SFTP folder sharing / auto-mount active even before the window opens.
                let files_prefs = prefs::load().files;
                if connected && (files_prefs.share || files_prefs.auto_mount) {
                    let _ = self.ensure_ui();
                }
            }
            Event::Down => {
                *self.last_status.borrow_mut() = None;
                if self.was_connected.replace(false) {
                    let mut last = self.last.borrow_mut();
                    last.last_connected = Some(lastdevice::now_secs());
                    if let Err(e) = lastdevice::save(&last) {
                        eprintln!("smartconnect-gui: could not save the last device: {e}");
                    }
                }
                self.refresh_tray();
            }
            Event::CrossControlRequested => {
                let ui = self.ensure_ui();
                ui.present();
                ui.switch_tab("display");
                ui.cross.refresh();
            }
        }
    }

    fn handle_tray_command(self: &Rc<Self>, command: tray::Command) {
        if let Some(ui) = self.ui.borrow().as_ref().cloned() {
            ui.handle_tray_command(command);
            return;
        }
        match command {
            tray::Command::Quit => {
                if self.was_connected.replace(false) {
                    let mut last = self.last.borrow_mut();
                    last.last_connected = Some(lastdevice::now_secs());
                    let _ = lastdevice::save(&last);
                }
                self.daemon_ctl.borrow_mut().stop();
                self.hold.borrow_mut().take();
                self.app.quit();
            }
            tray::Command::Connect => {
                gio::spawn_blocking(|| {
                    let _ = daemon::command("connect");
                });
            }
            tray::Command::Disconnect => {
                gio::spawn_blocking(|| {
                    let _ = daemon::command("disconnect");
                });
            }
            other => {
                let ui = self.ensure_ui();
                ui.handle_tray_command(other);
            }
        }
    }

    pub fn shutdown(&self) {
        if let Some(ui) = self.ui.borrow().as_ref() {
            ui.shutdown();
        } else if self.was_connected.replace(false) {
            let mut last = self.last.borrow_mut();
            last.last_connected = Some(lastdevice::now_secs());
            let _ = lastdevice::save(&last);
        }
    }
}

impl NotifRow {
    fn update(&mut self, n: &Notification, icon: &Query) {
        self.icon.set(icon);
        let (header, sub) = match (n.title.is_empty(), n.app.is_empty()) {
            (false, _) => (n.title.clone(), n.app.clone()),
            (true, false) => (n.app.clone(), String::new()),
            (true, true) => (String::new(), String::new()),
        };
        self.header.set_label(&header);
        self.sub.set_label(&sub);
        self.sub.set_visible(!sub.is_empty());
        self.body.set_label(&n.body);
        self.body.set_visible(!n.body.is_empty());
        self.reply_box.set_visible(n.replyable);
        self.mute_item.set_visible(!n.pkg.is_empty());
        self.data = n.clone();
    }

    fn set_muted(&self, muted: bool) {
        let app = if self.data.app.is_empty() { "this app" } else { self.data.app.as_str() };
        if let Some(label) = self.mute_item.child().and_downcast::<gtk::Label>() {
            label.set_label(&if muted { format!("Unmute {app}") } else { format!("Mute {app}") });
        }
        self.menu.set_tooltip_text(Some(if muted { "Muted · more actions" } else { "More actions" }));
    }
}
