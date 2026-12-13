//! Phone app icons: one resolver for the Apps grid, the Recent chips, the running-session rows and
//! the notification rows.
//!
//! Resolution order (first hit wins):
//! 1. `<cache>/<iconName>` — the phone's own icon. `iconName` comes from the svc 17 app list
//!    (`<pkg>_<cmp>.png`, prefixed `<userId>_` for other users); computed when the list lacks it.
//! 2. `<cache>/<pkg>.png` — harvested by `smartconnect-mirror` from svc 15 `cmd 2` / `cmd 13`
//!    (and the name lite builds use).
//! 3. An **exact** desktop icon: the package itself as a themed icon name (`com.discord`), or an
//!    installed application whose name or desktop-file id equals the app's name (case-insensitive).
//!    No partial or package-segment guessing: that is what gave unrelated apps a browser's icon.
//! 4. An `AdwAvatar` with the app name's initials (libadwaita picks its colour from the name).
//!
//! The cache dir, `$XDG_CACHE_HOME/smartconnect-linux/app-icons/` (default `~/.cache/…`), is a
//! contract shared with the mirror crate's harvest and the fex icon download. PNGs are decoded on a
//! worker thread and kept in memory per path + modification time, so a re-downloaded icon reloads.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use adw::prelude::*;
use gtk::{gdk, gio, glib};

pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"))
        .join("smartconnect-linux/app-icons")
}

/// What is known about an app when looking up its icon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub pkg: String,
    pub name: String,
    pub cmp: Option<String>,
    pub user_id: i64,
    /// The phone's `iconName`, when the app list carried it.
    pub icon_name: Option<String>,
}

impl Query {
    pub fn new(pkg: &str, name: &str) -> Self {
        Self { pkg: pkg.to_owned(), name: name.to_owned(), ..Self::default() }
    }

    /// The phone's file name for this app's icon: `iconName` as sent, else `<pkg>_<cmp>.png` with a
    /// `<userId>_` prefix for another user (needs `cmp`).
    pub fn icon_file(&self) -> Option<String> {
        let sent = self.icon_name.clone().filter(|n| !n.is_empty());
        let computed = || {
            self.cmp.as_deref().filter(|c| !c.is_empty() && !self.pkg.is_empty()).map(|cmp| {
                let base = format!("{}_{cmp}.png", self.pkg);
                if self.user_id != 0 { format!("{}_{base}", self.user_id) } else { base }
            })
        };
        sent.or_else(computed).filter(|n| safe_file_name(n))
    }

    fn label(&self) -> &str {
        if self.name.trim().is_empty() { &self.pkg } else { &self.name }
    }
}

/// A single path component (names come from the phone).
fn safe_file_name(n: &str) -> bool {
    !n.is_empty() && !n.starts_with('.') && !n.contains('/') && !n.contains('\0')
}

#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    File(PathBuf),
    Themed(String),
    /// Key into the installed-applications index (lowercase name or desktop id).
    Desktop(String),
    Initials,
}

/// The resolution order, with the environment passed in: `exists` (a file), `themed` (an icon name
/// in the theme), `desktop` (a lowercase key in the installed-applications index).
pub fn choose(dir: &Path, q: &Query, exists: impl Fn(&Path) -> bool, themed: impl Fn(&str) -> bool, desktop: impl Fn(&str) -> bool) -> Choice {
    let pkg_file = Some(format!("{}.png", q.pkg)).filter(|n| !q.pkg.is_empty() && safe_file_name(n));
    for file in q.icon_file().into_iter().chain(pkg_file) {
        let path = dir.join(file);
        if exists(&path) {
            return Choice::File(path);
        }
    }
    if !q.pkg.is_empty() && themed(&q.pkg) {
        return Choice::Themed(q.pkg.clone());
    }
    for key in [q.name.trim().to_lowercase(), q.pkg.to_lowercase()] {
        if !key.is_empty() && desktop(&key) {
            return Choice::Desktop(key);
        }
    }
    Choice::Initials
}

// ── Runtime (main thread) ───────────────────────────────────────────────────

const MAX_CONCURRENT_DECODES: usize = 4;

struct PendingDesktop {
    query: Query,
    want: Rc<RefCell<Option<PathBuf>>>,
    image: glib::WeakRef<gtk::Image>,
    stack: glib::WeakRef<gtk::Stack>,
    avatar: glib::WeakRef<adw::Avatar>,
}

type Waiter = (
    PathBuf,
    glib::WeakRef<gtk::Image>,
    glib::WeakRef<gtk::Stack>,
    glib::WeakRef<adw::Avatar>,
    Rc<RefCell<Option<PathBuf>>>,
);

struct DecodeJob {
    path: PathBuf,
    target_px: i32,
    stamp: Option<SystemTime>,
}

#[derive(Default)]
struct Cache {
    textures: HashMap<(PathBuf, i32), (Option<SystemTime>, gdk::Texture)>,
    /// Installed applications by lowercase name and lowercase desktop id (without `.desktop`), serialized via `g_icon_to_string`.
    desktop: Option<HashMap<String, String>>,
    desktop_loading: bool,
    pending_desktop: Vec<PendingDesktop>,
    /// Cached file names in `cache_dir()` keyed by directory mtime.
    dir_files: Option<(Option<SystemTime>, HashSet<String>)>,
    /// Coalesced + bounded background image decodes.
    inflight: HashMap<(PathBuf, i32), Vec<Waiter>>,
    queue: VecDeque<DecodeJob>,
    active_decodes: usize,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::default());
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}

fn cached_dir_has(dir: &Path, path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else { return false };
    let dir_mtime = mtime(dir);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let valid = c.dir_files.as_ref().is_some_and(|(m, _)| *m == dir_mtime);
        if !valid {
            let mut files = HashSet::new();
            if let Ok(rd) = std::fs::read_dir(dir) {
                for entry in rd.flatten() {
                    if let Ok(fname) = entry.file_name().into_string() {
                        files.insert(fname);
                    }
                }
            }
            c.dir_files = Some((dir_mtime, files));
        }
        c.dir_files.as_ref().is_some_and(|(_, set)| set.contains(name))
    })
}

fn build_desktop_index() -> HashMap<String, String> {
    let mut map = HashMap::new();
    for info in gio::AppInfo::all() {
        let Some(icon_spec) = info.icon().and_then(|ic| ic.to_string()).map(|s| s.to_string()) else { continue };
        map.entry(info.name().trim().to_lowercase()).or_insert_with(|| icon_spec.clone());
        if let Some(id) = info.id() {
            map.entry(id.trim_end_matches(".desktop").to_lowercase()).or_insert(icon_spec);
        }
    }
    map
}

fn desktop_key_cached(key: &str) -> (bool, bool) {
    CACHE.with(|c| {
        let c = c.borrow();
        match &c.desktop {
            Some(index) => (true, index.contains_key(key)),
            None => (false, false),
        }
    })
}

fn desktop_icon_cached(key: &str) -> (bool, Option<gio::Icon>) {
    let (ready, spec) = CACHE.with(|c| {
        let c = c.borrow();
        match &c.desktop {
            Some(index) => (true, index.get(key).cloned()),
            None => (false, None),
        }
    });
    (ready, spec.and_then(|s| gio::Icon::for_string(&s).ok()))
}

fn ensure_desktop_index_loading() {
    let should_spawn = CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.desktop.is_some() || c.desktop_loading {
            false
        } else {
            c.desktop_loading = true;
            true
        }
    });
    if !should_spawn {
        return;
    }
    glib::spawn_future_local(async move {
        let index = gio::spawn_blocking(build_desktop_index).await.unwrap_or_default();
        let pending = CACHE.with(|c| {
            let mut c = c.borrow_mut();
            c.desktop = Some(index);
            c.desktop_loading = false;
            std::mem::take(&mut c.pending_desktop)
        });
        for item in pending {
            if item.want.borrow().is_some() {
                continue;
            }
            let (Some(image), Some(stack)) = (item.image.upgrade(), item.stack.upgrade()) else { continue };
            let found = [item.query.name.trim().to_lowercase(), item.query.pkg.to_lowercase()]
                .into_iter()
                .filter(|k| !k.is_empty())
                .find_map(|k| desktop_icon_cached(&k).1);
            if let Some(icon) = found {
                image.set_from_gicon(&icon);
                stack.set_visible_child(&image);
            } else if let Some(avatar) = item.avatar.upgrade() {
                stack.set_visible_child(&avatar);
            }
        }
    });
}

/// Forget cached directories and the installed-applications index on refresh.
pub fn rescan() {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.desktop = None;
        c.dir_files = None;
    });
}

fn pump_decode_queue() {
    loop {
        let next = CACHE.with(|c| {
            let mut c = c.borrow_mut();
            if c.active_decodes >= MAX_CONCURRENT_DECODES {
                return None;
            }
            let job = c.queue.pop_front()?;
            c.active_decodes += 1;
            Some(job)
        });
        let Some(job) = next else { break };
        glib::spawn_future_local(async move {
            let p = job.path.clone();
            let px = job.target_px;
            let texture = gio::spawn_blocking(move || {
                gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&p, px, px, true)
                    .ok()
                    .map(|pb| gdk::Texture::for_pixbuf(&pb))
                    .or_else(|| gdk::Texture::from_filename(&p).ok())
            })
            .await
            .ok()
            .flatten();

            let waiters = CACHE.with(|c| {
                let mut c = c.borrow_mut();
                c.active_decodes = c.active_decodes.saturating_sub(1);
                if let Some(t) = &texture {
                    c.textures.insert((job.path.clone(), px), (job.stamp, t.clone()));
                }
                c.inflight.remove(&(job.path.clone(), px)).unwrap_or_default()
            });

            for (path, image, stack, avatar, want) in waiters {
                if want.borrow().as_ref() != Some(&path) {
                    continue;
                }
                let (Some(image), Some(stack), Some(avatar)) = (image.upgrade(), stack.upgrade(), avatar.upgrade()) else {
                    continue;
                };
                match &texture {
                    Some(t) => {
                        image.set_paintable(Some(t));
                        stack.set_visible_child(&image);
                    }
                    None => stack.set_visible_child(&avatar),
                }
            }
            pump_decode_queue();
        });
    }
}

/// An icon-sized widget showing one app's icon, or its initials until/unless one is found.
#[derive(Clone)]
pub struct IconSlot {
    stack: gtk::Stack,
    image: gtk::Image,
    avatar: adw::Avatar,
    size: i32,
    /// The file this slot is waiting for, so a late load for an older query is ignored.
    want: Rc<RefCell<Option<PathBuf>>>,
}

impl IconSlot {
    pub fn new(size: i32) -> Self {
        let avatar = adw::Avatar::new(size, None, true);
        let image = gtk::Image::builder().pixel_size(size).build();
        let stack = gtk::Stack::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).build();
        stack.add_child(&avatar);
        stack.add_child(&image);
        stack.set_visible_child(&avatar);
        Self { stack, image, avatar, size, want: Rc::default() }
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.stack
    }

    fn show_initials(&self) {
        self.stack.set_visible_child(&self.avatar);
    }

    fn show_image(&self) {
        self.stack.set_visible_child(&self.image);
    }

    /// Resolves `q` and shows the result. A file not yet in memory is decoded off the main thread;
    /// meanwhile the slot keeps what it shows (initials for a new slot).
    pub fn set(&self, q: &Query) {
        self.avatar.set_text(Some(q.label()));
        let dir = cache_dir();
        let theme = gdk::Display::default().map(|d| gtk::IconTheme::for_display(&d));
        let desktop_ready = Cell::new(true);
        let choice = choose(
            &dir,
            q,
            |p| cached_dir_has(&dir, p),
            |n| theme.as_ref().is_some_and(|t| t.has_icon(n)),
            |k| {
                let (ready, hit) = desktop_key_cached(k);
                if !ready {
                    desktop_ready.set(false);
                }
                hit
            },
        );
        *self.want.borrow_mut() = None;
        match choice {
            Choice::File(path) => self.load(path),
            Choice::Themed(name) => {
                self.image.set_icon_name(Some(&name));
                self.show_image();
            }
            Choice::Desktop(key) => match desktop_icon_cached(&key).1 {
                Some(icon) => {
                    self.image.set_from_gicon(&icon);
                    self.show_image();
                }
                None => self.show_initials(),
            },
            Choice::Initials => {
                self.show_initials();
                if !desktop_ready.get() {
                    CACHE.with(|c| {
                        c.borrow_mut().pending_desktop.push(PendingDesktop {
                            query: q.clone(),
                            want: self.want.clone(),
                            image: self.image.downgrade(),
                            stack: self.stack.downgrade(),
                            avatar: self.avatar.downgrade(),
                        });
                    });
                    ensure_desktop_index_loading();
                }
            }
        }
    }

    fn load(&self, path: PathBuf) {
        let target_px = (self.size * 2).max(96);
        let stamp = mtime(&path);
        let cached = CACHE.with(|c| {
            c.borrow()
                .textures
                .get(&(path.clone(), target_px))
                .filter(|(m, _)| *m == stamp)
                .map(|(_, t)| t.clone())
        });
        if let Some(texture) = cached {
            self.image.set_paintable(Some(&texture));
            self.show_image();
            return;
        }
        *self.want.borrow_mut() = Some(path.clone());
        let key = (path.clone(), target_px);
        let waiter: Waiter = (
            path.clone(),
            self.image.downgrade(),
            self.stack.downgrade(),
            self.avatar.downgrade(),
            self.want.clone(),
        );
        CACHE.with(|c| {
            let mut c = c.borrow_mut();
            let entry = c.inflight.entry(key);
            let is_new = matches!(entry, std::collections::hash_map::Entry::Vacant(_));
            entry.or_default().push(waiter);
            if is_new {
                c.queue.push_back(DecodeJob { path, target_px, stamp });
            }
        });
        pump_decode_queue();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(pkg: &str, name: &str, cmp: Option<&str>, user: i64) -> Query {
        Query { pkg: pkg.into(), name: name.into(), cmp: cmp.map(Into::into), user_id: user, icon_name: None }
    }

    #[test]
    fn icon_file_names() {
        assert_eq!(q("com.example.notes", "Notes", Some("com.example.notes.Main"), 0).icon_file().as_deref(), Some("com.example.notes_com.example.notes.Main.png"));
        assert_eq!(q("com.example.notes", "Notes", Some("com.example.notes.Main"), 10).icon_file().as_deref(), Some("10_com.example.notes_com.example.notes.Main.png"));
        assert_eq!(q("com.example.notes", "Notes", None, 0).icon_file(), None, "no cmp, no computed name");
        let sent = Query { icon_name: Some("x_y.png".into()), ..q("com.example", "E", Some("c"), 0) };
        assert_eq!(sent.icon_file().as_deref(), Some("x_y.png"), "the phone's iconName wins");
        let evil = Query { icon_name: Some("../../etc/passwd".into()), ..q("com.example", "E", None, 0) };
        assert_eq!(evil.icon_file(), None);
    }

    #[test]
    fn resolver_order() {
        let dir = Path::new("/icons");
        let app = q("com.example.notes", "Notes", Some("com.example.notes.Main"), 0);
        let named = dir.join("com.example.notes_com.example.notes.Main.png");
        let by_pkg = dir.join("com.example.notes.png");
        let none = |_: &str| false;

        // 1. iconName beats everything.
        let all = |p: &Path| p == named || p == by_pkg;
        assert_eq!(choose(dir, &app, all, |_| true, |_| true), Choice::File(named.clone()));
        // 2. <pkg>.png next.
        assert_eq!(choose(dir, &app, |p| p == by_pkg, |_| true, |_| true), Choice::File(by_pkg));
        // 3a. Exact themed name = the package.
        assert_eq!(choose(dir, &app, |_| false, |n| n == "com.example.notes", |_| true), Choice::Themed("com.example.notes".into()));
        // A themed icon named after a package *segment* is not used.
        assert_eq!(choose(dir, &app, |_| false, |n| n == "notes" || n == "example", none), Choice::Initials);
        // 3b. An installed app with exactly that name (case-insensitive).
        assert_eq!(choose(dir, &app, |_| false, none, |k| k == "notes"), Choice::Desktop("notes".into()));
        // A partial name match is not used.
        assert_eq!(choose(dir, &app, |_| false, none, |k| k == "notes app"), Choice::Initials);
        // 4. Nothing: initials.
        assert_eq!(choose(dir, &app, |_| false, none, none), Choice::Initials);
    }
}
