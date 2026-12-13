//! Smart Connect for Linux: GTK4/libadwaita front-end for `smartconnectd`.

mod apps;
pub mod components;
mod daemon;
mod crosscontrol;
mod display;
mod files;
mod icons;
mod lastdevice;
mod lifecycle;
mod mirror;
mod palette;
mod prefs;
mod settings;
mod setup;
mod share;
mod theme;
pub mod tokens;
mod tray;
pub mod updater;
mod webcam;
mod window;

pub use components::*;
pub use tokens::*;

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

pub const APP_ID: &str = "dev.smartconnect.Linux";

fn main() -> glib::ExitCode {
    // `--background` starts the app hidden (tray only), for the autostart entry. GApplication never
    // sees the flag: we strip it and forward the rest of argv.
    let mut forwarded: Vec<String> = Vec::new();
    let mut background = false;
    for arg in std::env::args() {
        if arg == "--background" {
            background = true;
        } else {
            forwarded.push(arg);
        }
    }

    let app = adw::Application::builder().application_id(APP_ID).build();
    let theme_ready = Rc::new(Cell::new(false));
    let ensure_theme: Rc<dyn Fn()> = {
        let theme_ready = theme_ready.clone();
        Rc::new(move || {
            if theme_ready.replace(true) {
                return;
            }
            let startup_prefs = prefs::load();
            theme::init_theme(theme::ThemeMode::from_str(&startup_prefs.appearance.theme));
            gtk::Window::set_default_icon_name(APP_ID);
            if let Some(display) = gdk::Display::default() {
                let icon_theme = gtk::IconTheme::for_display(&display);
                if let Ok(exe) = std::env::current_exe() {
                    if let Some(parent) = exe.parent() {
                        let share_icons = parent.join("../share/icons");
                        if share_icons.is_dir() {
                            icon_theme.add_search_path(&share_icons);
                        }
                    }
                }
                let dev_icons = std::path::Path::new("packaging/icons");
                if dev_icons.is_dir() {
                    icon_theme.add_search_path(dev_icons);
                }
            }
        })
    };
    let controller = window::AppController::new(&app, ensure_theme.clone());
    // Only the first activation honours `--background`; launching the app again always shows it.
    let first_activation = Rc::new(Cell::new(true));
    let setup_handled = Rc::new(Cell::new(false));

    {
        let ensure_theme = ensure_theme.clone();
        app.connect_startup(move |_| {
            if !background {
                ensure_theme();
            }
        });
    }

    {
        let ctrl = controller.clone();
        let ensure_theme = ensure_theme.clone();
        let setup_handled = setup_handled.clone();
        app.connect_activate(move |app| {
            let is_first = first_activation.replace(false);
            // Started from the AppImage file: set it up first (or open the installed copy).
            if is_first && !setup_handled.get() {
                if setup::installed_same_build() {
                    setup::open_installed_and_quit(app);
                    return;
                }
                if let Some((appimage, update)) = setup::pending_install() {
                    setup_handled.set(true);
                    ensure_theme();
                    let ctrl = ctrl.clone();
                    setup::welcome(app, appimage, update, move || {
                        ctrl.activate(true);
                    });
                    return;
                }
            }
            ctrl.activate(!(is_first && background));
        });
    }

    {
        let ctrl = controller.clone();
        app.connect_shutdown(move |_| {
            ctrl.shutdown();
        });
    }

    app.run_with_args(&forwarded)
}
