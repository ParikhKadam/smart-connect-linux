//! Webcam page: phone camera as a Linux webcam via `smartconnect-webcam` (service 3).
//!
//! Sessions are started detached through the same wrapper as `display.rs` (`pid N` written to
//! `$XDG_RUNTIME_DIR/smartconnect-webcam.log`), and we also detect sessions started from the
//! terminal or by `smartconnectd` (`smartconnect-webcam --answer` logging to
//! `$XDG_RUNTIME_DIR/smartconnectd/smartconnect-webcam.log`) via `/proc` and the helper's lock
//! file (`$XDG_RUNTIME_DIR/smartconnect-webcam.lock`).
//!
//! Settings (`quality`, `output`, `device`) are persisted in the shared
//! `$XDG_CONFIG_HOME/smartconnect-linux/webcam.json`, so sessions started from the phone's Webcam
//! tile or the Noctalia plugin use the same choices.

use std::cell::{Cell, RefCell};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::Value;

use crate::components::*;
use crate::mirror::binary;
use crate::prefs::{self, WebcamPrefs};
use crate::theme::{IconKind, ModernIcon};

const BIN: &str = "smartconnect-webcam";
const WRAPPER: &str = r#"exec >"$1" 2>&1; echo "pid $$"; shift; exec "$@""#;
const POLL: Duration = Duration::from_millis(500);
const CHECK_EVERY: Duration = Duration::from_secs(5);
const STOP_TIMEOUT: Duration = Duration::from_secs(8);
const START_GRACE: Duration = Duration::from_secs(5);
const RESTART_GAP: Duration = Duration::from_millis(800);

const QUALITIES: [(&str, &str); 4] = [
    ("low", "Low · 1.5 Mbit/s"),
    ("medium", "Medium · 4 Mbit/s"),
    ("high", "High · 8 Mbit/s"),
    ("max", "Max · 15 Mbit/s"),
];

const OUTPUTS: [(&str, &str); 3] = [
    ("auto", "Automatic (v4l2loopback, else PipeWire)"),
    ("v4l2", "v4l2loopback (/dev/video*)"),
    ("pipewire", "PipeWire camera node"),
];

const MODPROBE_CMD: &str = "sudo modprobe v4l2loopback devices=1 video_nr=10 card_label=\"Phone Camera\" exclusive_caps=1";
const PERSIST_CMD: &str = "echo v4l2loopback | sudo tee /etc/modules-load.d/v4l2loopback.conf && echo 'options v4l2loopback devices=1 video_nr=10 card_label=\"Phone Camera\" exclusive_caps=1' | sudo tee /etc/modprobe.d/v4l2loopback.conf";

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

fn gui_log_path() -> PathBuf {
    runtime_dir().join("smartconnect-webcam.log")
}

fn daemon_log_path() -> PathBuf {
    runtime_dir().join("smartconnectd").join("smartconnect-webcam.log")
}

fn lock_path() -> PathBuf {
    runtime_dir().join("smartconnect-webcam.lock")
}

fn program() -> (PathBuf, String) {
    let bin = binary(BIN);
    let name = bin.file_name().and_then(|n| n.to_str()).unwrap_or(BIN).to_owned();
    (bin, name)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Running {
    pid: u32,
    args: Vec<String>,
}

fn running_sessions(name: &str) -> Vec<Running> {
    let comm: String = name.chars().take(15).collect();
    let mut found = Vec::new();
    let Ok(dir) = std::fs::read_dir("/proc") else { return found };
    for entry in dir.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if std::fs::read_to_string(entry.path().join("comm")).map_or(true, |c| c.trim_end() != comm) {
            continue;
        }
        let Ok(raw) = std::fs::read(entry.path().join("cmdline")) else { continue };
        let args: Vec<String> = raw.split(|b| *b == 0).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
        let is_us = |a: &String| Path::new(a).file_name().and_then(|f| f.to_str()) == Some(name);
        if let Some(i) = args.iter().take(2).position(is_us) {
            let rest: Vec<String> = args[i + 1..].iter().filter(|a| !a.is_empty()).cloned().collect();
            found.push(Running { pid, args: rest });
        }
    }
    found.sort_by_key(|r| r.pid);
    found
}

fn lock_pid() -> Option<u32> {
    let f = std::fs::File::open(lock_path()).ok()?;
    // SAFETY: flock on an fd we own; shared lock fails while an instance holds its exclusive lock.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0 {
        return None;
    }
    std::fs::read_to_string(lock_path()).ok()?.trim().parse().ok()
}

fn spawn_detached(bin: &Path, args: &[String], log: &Path) -> Result<Child, String> {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", WRAPPER, "sh"])
        .arg(log)
        .arg(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    // SAFETY: only async-signal-safe signal(2) calls between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGTERM, libc::SIG_DFL);
            Ok(())
        });
    }
    cmd.spawn().map_err(|e| format!("Could not start {}: {e}", bin.display()))
}

fn signal_term(pid: u32) {
    if let Ok(pid) = libc::pid_t::try_from(pid) {
        // SAFETY: pid was read from /proc or the webcam lock file.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct LogState {
    pid: Option<u32>,
    output_desc: Option<String>,
    test_pattern: bool,
    streaming: bool,
    lost: bool,
    frames: Option<u64>,
    fps: Option<String>,
    size: Option<String>,
    facing: Option<String>,
    torch: Option<bool>,
    zoom: Option<(i64, i64)>,
    stopped: Option<String>,
    error: Option<String>,
}

fn parse_log(text: &str, expect_pid_header: bool) -> LogState {
    let mut lines = text.lines();
    let mut s = LogState::default();
    if expect_pid_header {
        let Some(pid) = lines.next().and_then(|l| l.strip_prefix("pid ")).and_then(|p| p.trim().parse().ok()) else {
            return s;
        };
        s.pid = Some(pid);
    }
    let mut cause_next = false;
    for line in lines.map(str::trim_end).filter(|l| !l.trim().is_empty()) {
        if cause_next && line.starts_with(char::is_whitespace) {
            let cause = line.trim();
            let cause = cause.split_once(": ").filter(|(n, _)| n.parse::<u32>().is_ok()).map_or(cause, |(_, c)| c);
            if let Some(e) = s.error.as_mut() {
                *e = format!("{e} ({cause})");
            }
            cause_next = false;
        } else if line != "Caused by:" {
            cause_next = false;
        }
        if let Some(rest) = line.strip_prefix("output: ") {
            s.output_desc = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("writing frames to ") {
            s.output_desc = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("test pattern → ") {
            s.test_pattern = true;
            s.streaming = true;
            s.output_desc = rest.split(" for ").next().map(|d| d.trim().to_owned());
        } else if let Some(state) = line.strip_prefix("ICE: ") {
            match state.trim() {
                "Connected" => {
                    s.streaming = true;
                    s.lost = false;
                    s.error = None;
                }
                "Failed" | "Disconnected" | "Closed" => {
                    s.lost |= s.streaming;
                    s.streaming = false;
                }
                _ => {}
            }
        } else if line == "first decoded frame" {
            s.streaming = true;
            s.error = None;
        } else if let Some(rest) = line.strip_prefix("frames: ") {
            // `frames: 150 total, 30.0 fps, decoded size 1280x720`
            let mut parts = rest.split(", ");
            if let Some(t) = parts.next().and_then(|p| p.split_whitespace().next()).and_then(|n| n.parse::<u64>().ok()) {
                s.frames = Some(t);
            }
            if let Some(f) = parts.next() {
                s.fps = Some(f.trim().to_owned());
            }
            if let Some(sz) = parts.next().and_then(|p| p.strip_prefix("decoded size ")) {
                let sz = sz.trim();
                if sz != "?" {
                    s.size = Some(sz.to_owned());
                }
            }
        } else if let Some(rest) = line.strip_prefix("camera: ") {
            // `camera: front, torch off, zoom 0/8`
            let parts: Vec<&str> = rest.split(", ").collect();
            if let Some(facing) = parts.first() {
                s.facing = Some((*facing).trim().to_owned());
            }
            if let Some(torch) = parts.get(1) {
                s.torch = Some(torch.contains("on"));
            }
            if let Some(z) = parts.get(2).and_then(|p| p.strip_prefix("zoom ")) {
                if let Some((cur, max)) = z.split_once('/') {
                    if let (Ok(c), Ok(m)) = (cur.trim().parse::<i64>(), max.trim().parse::<i64>()) {
                        s.zoom = Some((c, m));
                    }
                }
            }
        } else if let Some(reason) = line.strip_prefix("stopping: ") {
            s.stopped = Some(reason.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("phone error ") {
            let msg = rest.split_once(": ").map_or(rest, |(_, m)| m);
            s.error = Some(msg.trim().to_owned());
        } else if let Some(e) = line.strip_prefix("Error: ") {
            s.error = Some(e.trim().to_owned());
            cause_next = true;
        } else if let Some(e) = line.strip_prefix("pipeline error: ") {
            s.error = Some(e.split(" (").next().unwrap_or(e).trim().to_owned());
        } else if line.starts_with("the phone did not ") {
            s.error = Some(line.trim().to_owned());
        } else if line.starts_with("sh:") && line.contains("exec") {
            s.error = Some(line.to_owned());
        }
    }
    s
}

fn read_tail(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    const TAIL: u64 = 128 * 1024;
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut buf = Vec::new();
    if len <= 2 * TAIL {
        f.read_to_end(&mut buf).ok()?;
    } else {
        let mut head = [0u8; 64];
        let n = f.read(&mut head).ok()?;
        buf.extend_from_slice(head[..n].split(|b| *b == b'\n').next().unwrap_or_default());
        buf.push(b'\n');
        f.seek(SeekFrom::Start(len - TAIL)).ok()?;
        let mut tail = Vec::new();
        f.read_to_end(&mut tail).ok()?;
        let start = tail.iter().position(|b| *b == b'\n').map_or(0, |i| i + 1);
        buf.extend_from_slice(&tail[start..]);
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

type Stamp = (u64, SystemTime);

fn file_stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

#[derive(Clone, Debug, Default, PartialEq)]
struct CheckReport {
    output: String,
    device: Option<String>,
    label: Option<String>,
    description: Option<String>,
    error: Option<String>,
    loopback_devices: Vec<(String, String)>,
    v4l2loopback_loaded: bool,
    secure_boot_enabled: bool,
    missing_elements: Vec<String>,
    has_hw_decode: bool,
    ready: bool,
}

fn parse_check_json(bytes: &[u8]) -> Result<CheckReport, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| format!("unexpected --check output ({e})"))?;
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    let loopback_devices = v
        .get("loopbackDevices")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    Some((
                        item.get("device")?.as_str()?.to_owned(),
                        item.get("label").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let elems = v.get("elements").and_then(Value::as_object);
    let has_el = |k: &str| elems.and_then(|m| m.get(k)).and_then(Value::as_bool).unwrap_or(false);
    let output = s("output").unwrap_or_else(|| "auto".into());
    let mut missing = Vec::new();
    for req in ["webrtcbin", "nicesrc", "rtph264depay", "h264parse"] {
        if !has_el(req) {
            missing.push(req.to_owned());
        }
    }
    if !has_el("vah264dec") && !has_el("avdec_h264") {
        missing.push("avdec_h264 or vah264dec".into());
    }
    match output.as_str() {
        "v4l2" if !has_el("v4l2sink") => missing.push("v4l2sink".into()),
        "pipewire" if !has_el("pipewiresink") => missing.push("pipewiresink".into()),
        _ => {}
    }
    Ok(CheckReport {
        output,
        device: s("device"),
        label: s("label"),
        description: s("description"),
        error: s("error"),
        loopback_devices,
        v4l2loopback_loaded: b("v4l2loopbackLoaded"),
        secure_boot_enabled: b("secureBootEnabled"),
        missing_elements: missing,
        has_hw_decode: has_el("vah264dec"),
        ready: b("ready"),
    })
}

fn run_check(output: &str, device: &str) -> Result<CheckReport, String> {
    let (bin, _) = program();
    let mut cmd = Command::new(&bin);
    cmd.args(["--check", "--json", "--output", output]);
    if !device.is_empty() && output != "pipewire" {
        cmd.args(["--device", device]);
    }
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not run {BIN} ({e})"))?;
    if out.stdout.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        let first = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("failed").trim().trim_start_matches("Error: ");
        return Err(format!("{BIN} --check --json: {first} (reinstall {BIN})"));
    }
    parse_check_json(&out.stdout)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Distro {
    Fedora,
    Arch,
    Debian,
    Other,
}

fn detect_distro() -> Distro {
    let Ok(text) = std::fs::read_to_string("/etc/os-release") else {
        return Distro::Other;
    };
    let lower = text.to_ascii_lowercase();
    if lower.contains("id=fedora") || lower.contains("id_like=fedora") || lower.contains("id_like=\"fedora") {
        Distro::Fedora
    } else if lower.contains("id=arch") || lower.contains("id_like=arch") {
        Distro::Arch
    } else if lower.contains("debian") || lower.contains("ubuntu") {
        Distro::Debian
    } else {
        Distro::Other
    }
}

fn install_pkg_cmd(d: Distro) -> &'static str {
    match d {
        Distro::Fedora => "sudo dnf install -y akmod-v4l2loopback v4l2loopback kernel-devel",
        Distro::Arch => "sudo pacman -S --needed v4l2loopback-dkms linux-headers",
        Distro::Debian => "sudo apt install -y v4l2loopback-dkms",
        Distro::Other => "sudo modprobe v4l2loopback devices=1 video_nr=10 card_label=\"Phone Camera\" exclusive_caps=1",
    }
}

fn build_start_args(p: &WebcamPrefs) -> Vec<String> {
    let mut args = vec!["--quality".into(), p.quality.clone(), "--output".into(), p.output.clone()];
    if p.output != "pipewire" && !p.device.is_empty() {
        args.extend(["--device".into(), p.device.clone()]);
    }
    args
}

struct Snapshot {
    sessions: Vec<Running>,
    lock_pid: Option<u32>,
    gui_log: Option<(Option<Stamp>, LogState)>,
    daemon_log: Option<(Option<Stamp>, LogState)>,
}

fn snapshot(name: &str, gui_stamp: Option<Stamp>, daemon_stamp: Option<Stamp>) -> Snapshot {
    let sessions = running_sessions(name);
    let lock_pid = lock_pid();
    let gui_p = gui_log_path();
    let gui_now = file_stamp(&gui_p);
    let gui_log = (gui_now != gui_stamp).then(|| (gui_now, read_tail(&gui_p).map(|t| parse_log(&t, true)).unwrap_or_default()));
    let dmn_p = daemon_log_path();
    let dmn_now = file_stamp(&dmn_p);
    let daemon_log = (dmn_now != daemon_stamp).then(|| (dmn_now, read_tail(&dmn_p).map(|t| parse_log(&t, false)).unwrap_or_default()));
    Snapshot { sessions, lock_pid, gui_log, daemon_log }
}

enum Pending {
    Starting { pid: u32, since: Instant },
    Stopping { since: Instant },
    Restarting { since: Instant, gone_at: Option<Instant> },
}

#[derive(Default)]
struct State {
    prefs: WebcamPrefs,
    connected: bool,
    check: Option<Result<CheckReport, String>>,
    checked_at: Option<Instant>,
    device_choices: Vec<String>,
    device_labels: Vec<String>,
    sessions: Vec<Running>,
    lock_pid: Option<u32>,
    gui_log: LogState,
    gui_stamp: Option<Stamp>,
    daemon_log: LogState,
    daemon_stamp: Option<Stamp>,
    pending: Option<Pending>,
    own: Option<(u32, WebcamPrefs)>,
    last_zoom: i64,
    command_busy: bool,
}

impl State {
    fn running_pid(&self) -> Option<u32> {
        self.lock_pid.or_else(|| self.sessions.first().map(|r| r.pid))
    }

    fn is_test_pattern(&self) -> bool {
        self.sessions.iter().any(|r| r.args.iter().any(|a| a == "--test-pattern"))
    }

    fn is_daemon_answer(&self) -> bool {
        self.sessions.iter().any(|r| r.args.iter().any(|a| a == "--answer"))
    }

    fn active_log(&self) -> Option<&LogState> {
        let pid = self.running_pid();
        if let Some(p) = pid {
            if self.gui_log.pid == Some(p) {
                return Some(&self.gui_log);
            }
            if self.is_daemon_answer() {
                return Some(&self.daemon_log);
            }
        }
        None
    }

    fn latest_log(&self) -> Option<&LogState> {
        self.active_log().or_else(|| {
            match (self.gui_stamp.map(|s| s.1), self.daemon_stamp.map(|s| s.1)) {
                (Some(g), Some(d)) => Some(if d > g { &self.daemon_log } else { &self.gui_log }),
                (Some(_), None) => Some(&self.gui_log),
                (None, Some(_)) => Some(&self.daemon_log),
                _ => None,
            }
        })
    }
}

pub struct WebcamPage {
    toasts: adw::ToastOverlay,
    status: gtk::Label,
    detail: gtk::Label,
    start: gtk::Button,
    apply: gtk::Button,
    test_btn: gtk::Button,
    controls_group: adw::PreferencesGroup,
    lens_row: adw::ActionRow,
    flip_btn: gtk::Button,
    torch_row: adw::ActionRow,
    torch_btn: gtk::Button,
    zoom_minus: gtk::Button,
    zoom_val: gtk::Label,
    zoom_plus: gtk::Button,
    hints: adw::PreferencesGroup,
    gst_hint: adw::ActionRow,
    v4l2_hint: adw::ActionRow,
    v4l2_install_copy: gtk::Button,
    v4l2_modprobe_copy: gtk::Button,
    pipewire_hint: adw::ActionRow,
    vaapi_hint: adw::ActionRow,
    quality: adw::ComboRow,
    output: adw::ComboRow,
    device: adw::ComboRow,
    exited: async_channel::Sender<u32>,
    st: RefCell<State>,
    visible: Cell<bool>,
    polling: Cell<bool>,
    poll_timer: RefCell<Option<glib::SourceId>>,
    checking: Cell<bool>,
    syncing: Cell<bool>,
    on_changed: RefCell<Option<Box<dyn Fn()>>>,
}

fn hint_row(icon: &str, title: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).subtitle_selectable(true).build();
    row.add_prefix(&gtk::Image::from_icon_name(icon));
    row
}

fn copy_button(text: &'static str, tooltip: &str, toasts: &adw::ToastOverlay) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name("edit-copy-symbolic")
        .tooltip_text(tooltip)
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let toasts = toasts.clone();
    button.connect_clicked(move |b| {
        b.clipboard().set_text(text);
        toasts.add_toast(adw::Toast::new("Copied command to clipboard"));
    });
    button
}

impl WebcamPage {
    pub fn build(toasts: &adw::ToastOverlay) -> (Rc<Self>, gtk::Widget) {
        let test_btn = ghost_button("Test pattern");
        test_btn.set_tooltip_text(Some("Send a 10 s test pattern to the camera output (no phone needed)"));
        let (header_row, _, _) = page_header(
            "Webcam",
            "Use your phone's camera as a Linux webcam (1280×720 · 30 fps)",
            Some(&test_btn),
        );

        let icon_inner = ModernIcon::new(IconKind::Camera, 20);
        let icon = icon_tile(icon_inner.widget());
        let status = gtk::Label::builder().label("Off").xalign(0.0).css_classes(["title-4"]).wrap(true).build();
        let detail = gtk::Label::builder()
            .css_classes(["dim-label"])
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .selectable(true)
            .build();
        let start = row_action_button("Start", true);
        let apply = ghost_button("Apply");
        apply.set_tooltip_text(Some("Restart webcam with the new settings"));
        apply.set_valign(gtk::Align::Center);
        apply.set_visible(false);
        let buttons = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).valign(gtk::Align::Center).build();
        buttons.append(&start);
        buttons.append(&apply);

        let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).valign(gtk::Align::Center).build();
        text.append(&status);
        text.append(&detail);
        let head = gtk::Box::builder().spacing(12).build();
        head.append(&icon);
        head.append(&text);
        head.append(&buttons);
        let hero_card = gtk::Box::builder().css_classes(["sc-surface", "sc-row"]).hexpand(true).build();
        hero_card.append(&head);

        // Live controls (shown when streaming from the phone).
        let controls_group = adw::PreferencesGroup::builder()
            .title("Live camera controls")
            .css_classes(["sc-pref-group"])
            .visible(false)
            .build();
        let lens_row = adw::ActionRow::builder().title("Camera lens").subtitle("Switch between front and rear camera").build();
        let flip_btn = row_action_button("Flip camera", false);
        lens_row.add_suffix(&flip_btn);
        let torch_row = adw::ActionRow::builder().title("Studio light (torch)").subtitle("Toggle the rear flash").build();
        let torch_btn = row_action_button("Toggle", false);
        torch_row.add_suffix(&torch_btn);
        let zoom_row = adw::ActionRow::builder().title("Zoom").subtitle("Optical / digital zoom level").build();
        let zoom_minus = gtk::Button::builder().label("−").css_classes(["sc-btn-secondary"]).valign(gtk::Align::Center).build();
        let zoom_val = gtk::Label::builder().label("0×").width_chars(4).css_classes(["sc-meta-text"]).valign(gtk::Align::Center).build();
        let zoom_plus = gtk::Button::builder().label("+").css_classes(["sc-btn-secondary"]).valign(gtk::Align::Center).build();
        let zoom_box = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
        zoom_box.append(&zoom_minus);
        zoom_box.append(&zoom_val);
        zoom_box.append(&zoom_plus);
        zoom_row.add_suffix(&zoom_box);
        controls_group.add(&lens_row);
        controls_group.add(&torch_row);
        controls_group.add(&zoom_row);

        // Setup & compatibility hints.
        let distro = detect_distro();
        let hints = adw::PreferencesGroup::builder().title("Setup &amp; compatibility").css_classes(["sc-pref-group"]).build();
        let gst_hint = hint_row("dialog-error-symbolic", "Missing GStreamer webcam elements");
        gst_hint.set_visible(false);

        let v4l2_hint = hint_row("dialog-warning-symbolic", "v4l2loopback is not loaded (PipeWire camera only)");
        let v4l2_install_copy = copy_button(install_pkg_cmd(distro), "Copy package install command", toasts);
        let v4l2_modprobe_copy = copy_button(MODPROBE_CMD, "Copy modprobe command", toasts);
        let v4l2_persist_copy = copy_button(PERSIST_CMD, "Copy boot persistence command", toasts);
        let v4l2_refresh = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Check again")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        v4l2_hint.add_suffix(&v4l2_install_copy);
        v4l2_hint.add_suffix(&v4l2_modprobe_copy);
        v4l2_hint.add_suffix(&v4l2_persist_copy);
        v4l2_hint.add_suffix(&v4l2_refresh);

        let pipewire_hint = hint_row("camera-web-symbolic", "Using the PipeWire camera node");
        pipewire_hint.set_subtitle(
            "Works in OBS Studio (PipeWire source), Firefox (about:config → media.webrtc.camera.allow-pipewire = true), \
             and Chromium/Brave (chrome://flags → #enable-webrtc-pipewire-camera). Start the webcam before opening the app.",
        );

        let vaapi_hint = hint_row("dialog-information-symbolic", "Software H.264 decode active (avdec_h264)");
        vaapi_hint.set_visible(false);

        for row in [&gst_hint, &v4l2_hint, &pipewire_hint, &vaapi_hint] {
            hints.add(row);
        }

        // Settings group (persisted to webcam.json).
        let settings_group = adw::PreferencesGroup::builder()
            .title("Webcam settings")
            .description("Saved to ~/.config/smartconnect-linux/webcam.json (shared with the phone's Webcam tile and Noctalia).")
            .css_classes(["sc-pref-group"])
            .build();
        let quality_labels: Vec<&str> = QUALITIES.iter().map(|(_, l)| *l).collect();
        let quality = adw::ComboRow::builder()
            .title("Stream quality")
            .subtitle("Maximum encoder bitrate on the phone (resolution is fixed at 1280×720 @ 30 fps)")
            .model(&gtk::StringList::new(&quality_labels))
            .build();
        let output_labels: Vec<&str> = OUTPUTS.iter().map(|(_, l)| *l).collect();
        let output = adw::ComboRow::builder()
            .title("Output backend")
            .subtitle("v4l2loopback works in every app; PipeWire works without kernel modules")
            .model(&gtk::StringList::new(&output_labels))
            .build();
        let device = adw::ComboRow::builder()
            .title("Loopback device")
            .subtitle("Virtual /dev/video* device to feed (real cameras are never touched)")
            .model(&gtk::StringList::new(&["Automatic (prefer \"Phone Camera\")"]))
            .build();
        let device_refresh = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Refresh output status")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        device.add_suffix(&device_refresh);
        for row in [quality.upcast_ref::<gtk::Widget>(), output.upcast_ref(), device.upcast_ref()] {
            settings_group.add(row);
        }

        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(crate::tokens::CONTENT_PAD_TOP)
            .margin_bottom(crate::tokens::CONTENT_PAD_BOTTOM)
            .margin_start(crate::tokens::CONTENT_PAD_HORIZ)
            .margin_end(crate::tokens::CONTENT_PAD_HORIZ)
            .build();
        column.append(&header_row);
        column.append(&hero_card);
        column.append(&controls_group);
        column.append(&hints);
        column.append(&settings_group);

        let (exited, exits) = async_channel::unbounded();
        let page = Rc::new(Self {
            toasts: toasts.clone(),
            status,
            detail,
            start,
            apply,
            test_btn,
            controls_group,
            lens_row,
            flip_btn,
            torch_row,
            torch_btn,
            zoom_minus,
            zoom_val,
            zoom_plus,
            hints,
            gst_hint,
            v4l2_hint,
            v4l2_install_copy,
            v4l2_modprobe_copy,
            pipewire_hint,
            vaapi_hint,
            quality,
            output,
            device,
            exited,
            st: RefCell::new(State { prefs: prefs::load_webcam(), ..State::default() }),
            visible: Cell::new(false),
            polling: Cell::new(false),
            poll_timer: RefCell::default(),
            checking: Cell::new(false),
            syncing: Cell::new(false),
            on_changed: RefCell::default(),
        });

        page.connect_signals(&[&v4l2_refresh, &device_refresh]);
        page.sync_widgets();

        let weak = Rc::downgrade(&page);
        glib::spawn_future_local(async move {
            while let Ok(pid) = exits.recv().await {
                let Some(p) = weak.upgrade() else { break };
                p.on_exit(pid);
            }
        });
        (page, page_scroller(&column, crate::tokens::CONTENT_MAX_WIDTH).upcast())
    }

    fn connect_signals(self: &Rc<Self>, refresh_buttons: &[&gtk::Button]) {
        let weak = Rc::downgrade(self);
        self.start.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.start_or_stop();
            }
        });
        let weak = Rc::downgrade(self);
        self.apply.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.restart();
            }
        });
        let weak = Rc::downgrade(self);
        self.test_btn.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.start_test_pattern();
            }
        });
        let weak = Rc::downgrade(self);
        self.flip_btn.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.switch_camera();
            }
        });
        let weak = Rc::downgrade(self);
        self.torch_btn.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.toggle_torch();
            }
        });
        let weak = Rc::downgrade(self);
        self.zoom_minus.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.step_zoom(-1);
            }
        });
        let weak = Rc::downgrade(self);
        self.zoom_plus.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.step_zoom(1);
            }
        });
        for btn in refresh_buttons {
            let weak = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Some(p) = weak.upgrade() {
                    p.run_checks();
                }
            });
        }
        let weak = Rc::downgrade(self);
        self.quality.connect_selected_notify(move |row| {
            if let (Some(p), Some((key, _))) = (weak.upgrade(), QUALITIES.get(row.selected() as usize)) {
                p.update_prefs(|w| w.quality = (*key).to_owned());
            }
        });
        let weak = Rc::downgrade(self);
        self.output.connect_selected_notify(move |row| {
            if let (Some(p), Some((key, _))) = (weak.upgrade(), OUTPUTS.get(row.selected() as usize)) {
                p.update_prefs(|w| w.output = (*key).to_owned());
                p.run_checks();
            }
        });
        let weak = Rc::downgrade(self);
        self.device.connect_selected_notify(move |row| {
            let Some(p) = weak.upgrade() else { return };
            let dev = p.st.borrow().device_choices.get(row.selected() as usize).cloned();
            if let Some(dev) = dev {
                p.update_prefs(|w| w.device = dev);
                p.run_checks();
            }
        });
    }

    pub fn connect_changed(&self, f: impl Fn() + 'static) {
        *self.on_changed.borrow_mut() = Some(Box::new(f));
    }

    fn notify_changed(&self) {
        if let Some(cb) = self.on_changed.borrow().as_ref() {
            cb();
        }
    }

    fn toast(&self, msg: &str) {
        self.toasts.add_toast(adw::Toast::new(msg));
    }

    pub fn set_connected(&self, connected: bool) {
        let changed = {
            let mut st = self.st.borrow_mut();
            std::mem::replace(&mut st.connected, connected) != connected
        };
        if changed {
            self.refresh();
            self.notify_changed();
        }
    }

    fn is_active(&self) -> bool {
        let st = self.st.borrow();
        st.pending.is_some() || st.running_pid().is_some()
    }

    fn sync_poll(self: &Rc<Self>) {
        if self.visible.get() || self.is_active() {
            if self.poll_timer.borrow().is_some() {
                return;
            }
            let weak = Rc::downgrade(self);
            let id = glib::timeout_add_local(POLL, move || {
                let Some(p) = weak.upgrade() else { return glib::ControlFlow::Break };
                if !p.visible.get() && !p.is_active() {
                    p.poll_timer.borrow_mut().take();
                    return glib::ControlFlow::Break;
                }
                p.tick();
                glib::ControlFlow::Continue
            });
            *self.poll_timer.borrow_mut() = Some(id);
        } else if let Some(id) = self.poll_timer.borrow_mut().take() {
            id.remove();
        }
    }

    pub fn set_visible(self: &Rc<Self>, visible: bool) {
        self.visible.set(visible);
        if visible {
            let fresh = prefs::load_webcam();
            let changed = {
                let mut st = self.st.borrow_mut();
                let diff = st.prefs != fresh;
                st.prefs = fresh;
                diff
            };
            if changed {
                self.sync_widgets();
            }
            self.run_checks();
            self.poll_now();
        }
        self.sync_poll();
    }

    pub fn is_running(&self) -> bool {
        self.st.borrow().running_pid().is_some()
    }

    pub fn summary_line(&self) -> String {
        let st = self.st.borrow();
        if st.running_pid().is_some() {
            if st.is_test_pattern() {
                return "Test pattern streaming".into();
            }
            let log = st.active_log();
            if log.is_some_and(|l| l.streaming) {
                let target = log.and_then(|l| l.output_desc.as_deref()).unwrap_or("1280×720");
                return format!("Streaming · {target}");
            }
            return "Starting phone camera…".into();
        }
        match &st.check {
            Some(Ok(c)) if c.v4l2loopback_loaded && !c.loopback_devices.is_empty() => {
                let (dev, _) = &c.loopback_devices[0];
                format!("v4l2loopback ready ({dev})")
            }
            Some(Ok(c)) if c.ready => "PipeWire camera ready".into(),
            Some(Ok(_)) => "Setup needed".into(),
            _ => "1280×720 · 30 fps".into(),
        }
    }

    fn update_prefs(&self, change: impl FnOnce(&mut WebcamPrefs)) {
        if self.syncing.get() {
            return;
        }
        let next = {
            let mut st = self.st.borrow_mut();
            change(&mut st.prefs);
            st.prefs = std::mem::take(&mut st.prefs).sanitized();
            st.prefs.clone()
        };
        if let Err(e) = prefs::save_webcam(&next) {
            eprintln!("smartconnect-gui: could not save webcam settings: {e}");
        }
        self.refresh();
        self.notify_changed();
    }

    fn sync_widgets(&self) {
        let w = self.st.borrow().prefs.clone();
        self.syncing.set(true);
        let q_idx = QUALITIES.iter().position(|(k, _)| *k == w.quality).unwrap_or(2);
        self.quality.set_selected(q_idx as u32);
        let o_idx = OUTPUTS.iter().position(|(k, _)| *k == w.output).unwrap_or(0);
        self.output.set_selected(o_idx as u32);
        self.syncing.set(false);
        self.rebuild_devices();
        self.refresh();
    }

    fn rebuild_devices(&self) {
        let (choices, labels, selected) = {
            let st = self.st.borrow();
            let saved = st.prefs.device.clone();
            let mut choices = vec![String::new()];
            let mut labels = vec!["Automatic (prefer \"Phone Camera\")".to_owned()];
            if let Some(Ok(c)) = &st.check {
                for (dev, lbl) in &c.loopback_devices {
                    choices.push(dev.clone());
                    labels.push(if lbl.is_empty() { dev.clone() } else { format!("{dev} ({lbl})") });
                }
            }
            if !saved.is_empty() && !choices.contains(&saved) {
                choices.push(saved.clone());
                labels.push(format!("{saved} (not present)"));
            }
            let selected = choices.iter().position(|c| *c == saved).unwrap_or(0);
            if choices == st.device_choices && labels == st.device_labels && self.device.selected() as usize == selected {
                return;
            }
            (choices, labels, selected)
        };
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        {
            let mut st = self.st.borrow_mut();
            st.device_choices = choices;
            st.device_labels = labels.clone();
        }
        self.syncing.set(true);
        self.device.set_model(Some(&gtk::StringList::new(&refs)));
        self.device.set_selected(selected as u32);
        self.syncing.set(false);
    }

    fn tick(self: &Rc<Self>) {
        let (active, check_due) = {
            let st = self.st.borrow();
            let active = st.pending.is_some() || st.running_pid().is_some();
            (active, st.checked_at.is_none_or(|t| t.elapsed() >= CHECK_EVERY))
        };
        let visible = self.visible.get();
        if visible || active {
            self.poll_now();
        }
        if visible && check_due {
            self.run_checks();
        }
    }

    pub(crate) fn poll_now(self: &Rc<Self>) {
        if self.polling.replace(true) {
            return;
        }
        let (gui_stamp, daemon_stamp) = {
            let st = self.st.borrow();
            (st.gui_stamp, st.daemon_stamp)
        };
        let (_, name) = program();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let snap = gio::spawn_blocking(move || snapshot(&name, gui_stamp, daemon_stamp)).await;
            let Some(page) = weak.upgrade() else { return };
            page.polling.set(false);
            if let Ok(snap) = snap {
                page.apply_snapshot(snap);
            }
        });
    }

    fn apply_snapshot(self: &Rc<Self>, snap: Snapshot) {
        let mut toasts = Vec::new();
        let mut start_again = false;
        let was_running = self.st.borrow().running_pid().is_some();
        {
            let mut st = self.st.borrow_mut();
            st.sessions = snap.sessions;
            st.lock_pid = snap.lock_pid;
            if let Some((stamp, log)) = snap.gui_log {
                st.gui_stamp = stamp;
                st.gui_log = log;
            }
            if let Some((stamp, log)) = snap.daemon_log {
                st.daemon_stamp = stamp;
                st.daemon_log = log;
            }
            if let Some((_, z)) = st.active_log().and_then(|l| l.zoom) {
                st.last_zoom = z;
            } else if st.running_pid().is_none() {
                st.last_zoom = 0;
            }
            let running = st.running_pid().is_some();
            let now = Instant::now();
            match st.pending {
                Some(Pending::Starting { pid, since })
                    if st.sessions.iter().any(|r| r.pid == pid) || st.lock_pid == Some(pid) || since.elapsed() > START_GRACE =>
                {
                    st.pending = None;
                }
                Some(Pending::Stopping { since }) => {
                    if !running {
                        st.pending = None;
                    } else if since.elapsed() > STOP_TIMEOUT {
                        st.pending = None;
                        toasts.push("The webcam session is still stopping; press Stop again".to_owned());
                    }
                }
                Some(Pending::Restarting { since, gone_at }) => {
                    if running {
                        if since.elapsed() > STOP_TIMEOUT {
                            st.pending = None;
                            toasts.push("The old webcam session did not stop".to_owned());
                        }
                    } else if let Some(gone) = gone_at {
                        if gone.elapsed() >= RESTART_GAP {
                            st.pending = None;
                            start_again = true;
                        }
                    } else {
                        st.pending = Some(Pending::Restarting { since, gone_at: Some(now) });
                    }
                }
                _ => {}
            }
        }
        for t in toasts {
            self.toast(&t);
        }
        self.sync_poll();
        if start_again {
            self.start();
        }
        let now_running = self.st.borrow().running_pid().is_some();
        self.refresh();
        if was_running != now_running {
            self.notify_changed();
        }
    }

    fn on_exit(self: &Rc<Self>, pid: u32) {
        {
            let mut st = self.st.borrow_mut();
            if matches!(st.pending, Some(Pending::Starting { pid: p, .. }) if p == pid) {
                st.pending = None;
            }
        }
        self.poll_now();
    }

    fn run_checks(self: &Rc<Self>) {
        if self.checking.replace(true) {
            return;
        }
        let (output, device) = {
            let st = self.st.borrow();
            (st.prefs.output.clone(), st.prefs.device.clone())
        };
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let res = gio::spawn_blocking(move || run_check(&output, &device)).await;
            let Some(page) = weak.upgrade() else { return };
            page.checking.set(false);
            if let Ok(check) = res {
                let mut st = page.st.borrow_mut();
                st.check = Some(check);
                st.checked_at = Some(Instant::now());
            }
            page.rebuild_devices();
            page.refresh();
            page.notify_changed();
        });
    }

    pub fn start_or_stop(self: &Rc<Self>) {
        if self.st.borrow().running_pid().is_some() {
            self.stop(false);
        } else {
            self.start();
        }
    }

    fn blocked(st: &State) -> Option<String> {
        if !st.connected {
            return Some("Connect the phone first".into());
        }
        if let Some(Ok(c)) = &st.check {
            if !c.ready {
                return Some(c.error.clone().unwrap_or_else(|| "Required GStreamer or output backend is missing".into()));
            }
        }
        None
    }

    fn start(self: &Rc<Self>) {
        let (prefs, blocked) = {
            let st = self.st.borrow();
            (st.prefs.clone(), Self::blocked(&st))
        };
        if let Some(why) = blocked {
            self.toast(&why);
            self.refresh();
            return;
        }
        if let Err(e) = prefs::save_webcam(&prefs) {
            eprintln!("smartconnect-gui: could not save webcam settings: {e}");
        }
        let (bin, _) = program();
        let args = build_start_args(&prefs);
        match spawn_detached(&bin, &args, &gui_log_path()) {
            Ok(mut child) => {
                let pid = child.id();
                {
                    let mut st = self.st.borrow_mut();
                    st.own = Some((pid, prefs));
                    st.pending = Some(Pending::Starting { pid, since: Instant::now() });
                    st.gui_log = LogState::default();
                    st.gui_stamp = None;
                }
                let exited = self.exited.clone();
                std::thread::spawn(move || {
                    let _ = child.wait();
                    let _ = exited.send_blocking(pid);
                });
            }
            Err(e) => self.toast(&e),
        }
        self.refresh();
        self.sync_poll();
        self.poll_now();
    }

    fn start_test_pattern(self: &Rc<Self>) {
        if self.st.borrow().running_pid().is_some() {
            self.toast("Stop the active webcam session first");
            return;
        }
        let prefs = self.st.borrow().prefs.clone();
        let mut args = vec!["--test-pattern".into(), "10".into(), "--output".into(), prefs.output.clone()];
        if prefs.output != "pipewire" && !prefs.device.is_empty() {
            args.extend(["--device".into(), prefs.device.clone()]);
        }
        let (bin, _) = program();
        match spawn_detached(&bin, &args, &gui_log_path()) {
            Ok(mut child) => {
                let pid = child.id();
                {
                    let mut st = self.st.borrow_mut();
                    st.pending = Some(Pending::Starting { pid, since: Instant::now() });
                    st.gui_log = LogState::default();
                    st.gui_stamp = None;
                }
                self.toast("Sending 10 s test pattern to camera output");
                let exited = self.exited.clone();
                std::thread::spawn(move || {
                    let _ = child.wait();
                    let _ = exited.send_blocking(pid);
                });
            }
            Err(e) => self.toast(&e),
        }
        self.refresh();
        self.sync_poll();
        self.poll_now();
    }

    fn stop(self: &Rc<Self>, restart: bool) {
        {
            let mut st = self.st.borrow_mut();
            let mut pids = Vec::new();
            if let Some(p) = st.lock_pid {
                pids.push(p);
            }
            for r in &st.sessions {
                if !pids.contains(&r.pid) {
                    pids.push(r.pid);
                }
            }
            for pid in pids {
                signal_term(pid);
            }
            let since = Instant::now();
            st.pending = Some(if restart { Pending::Restarting { since, gone_at: None } } else { Pending::Stopping { since } });
        }
        self.refresh();
        self.sync_poll();
        self.poll_now();
    }

    fn restart(self: &Rc<Self>) {
        if let Some(why) = Self::blocked(&self.st.borrow()) {
            self.toast(&why);
            return;
        }
        self.stop(true);
    }

    pub fn switch_camera(self: &Rc<Self>) {
        self.run_camera_cmd(&["--switch-camera"], "Switched phone camera");
    }

    pub fn toggle_torch(self: &Rc<Self>) {
        self.run_camera_cmd(&["--torch"], "Toggled phone light");
    }

    fn step_zoom(self: &Rc<Self>, delta: i64) {
        let next = {
            let st = self.st.borrow();
            let max = st.active_log().and_then(|l| l.zoom).map_or(8, |(_, m)| m.max(1));
            (st.last_zoom + delta).clamp(0, max)
        };
        self.st.borrow_mut().last_zoom = next;
        self.run_camera_cmd(&["--zoom", &next.to_string()], &format!("Zoom set to {next}×"));
    }

    fn run_camera_cmd(self: &Rc<Self>, args: &[&str], ok_toast: &str) {
        if self.st.borrow().command_busy {
            return;
        }
        self.st.borrow_mut().command_busy = true;
        let (bin, _) = program();
        let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let ok_msg = ok_toast.to_owned();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let out = gtk::gio::spawn_blocking(move || {
                Command::new(&bin)
                    .args(&owned)
                    .stdin(Stdio::null())
                    .output()
                    .map_err(|e| format!("Could not run {BIN}: {e}"))
            })
            .await;
            let Some(page) = weak.upgrade() else { return };
            page.st.borrow_mut().command_busy = false;
            match out {
                Ok(Ok(o)) if o.status.success() => page.toast(&ok_msg),
                Ok(Ok(o)) => {
                    let err = String::from_utf8_lossy(&o.stderr).trim().to_owned();
                    page.toast(if err.is_empty() { "Camera command failed" } else { &err });
                }
                Ok(Err(e)) => page.toast(&e),
                Err(_) => page.toast("Camera command failed"),
            }
            page.poll_now();
        });
    }

    fn refresh(&self) {
        let st = self.st.borrow();
        let running_pid = st.running_pid();
        let running = running_pid.is_some();
        let is_test = st.is_test_pattern();
        let log = st.active_log().or_else(|| if running { None } else { st.latest_log() });
        let blocked = Self::blocked(&st);
        let mut detail_error = false;

        let (status, detail): (String, String) = match (&st.pending, running) {
            (Some(Pending::Restarting { .. }), _) => ("Restarting…".into(), "Applying the new webcam settings".into()),
            (Some(Pending::Stopping { .. }), true) => ("Stopping…".into(), "Telling the phone to close its camera".into()),
            (Some(Pending::Starting { .. }), false) => ("Starting…".into(), "Asking the phone to start its camera".into()),
            (_, true) if is_test => {
                let target = log.and_then(|l| l.output_desc.as_deref()).unwrap_or("camera output");
                let rate = log.and_then(|l| l.fps.as_deref()).unwrap_or("30 fps");
                ("Test pattern active".into(), format!("{target} · {rate}"))
            }
            (_, true) => {
                let target = log.and_then(|l| l.output_desc.as_deref()).unwrap_or("camera output");
                if let Some(l) = log {
                    if let Some(e) = &l.error {
                        detail_error = true;
                        ("Error".into(), e.clone())
                    } else if l.streaming {
                        let sz = l.size.as_deref().unwrap_or("1280×720");
                        let fps = l.fps.as_deref().unwrap_or("30.0 fps");
                        let cam = match l.facing.as_deref() {
                            Some("front") => " · Front camera",
                            Some("back") => " · Back camera",
                            _ => "",
                        };
                        (format!("Streaming {sz} · {fps}"), format!("{target}{cam}"))
                    } else if l.lost {
                        ("Connection interrupted".into(), "Waiting for the phone WebRTC stream…".into())
                    } else {
                        ("Connecting…".into(), format!("Waiting for phone camera → {target}"))
                    }
                } else {
                    ("Running".into(), "Active session".into())
                }
            }
            (_, false) => {
                let msg = if let Some(l) = log.filter(|_| st.connected) {
                    if let Some(e) = &l.error {
                        detail_error = true;
                        format!("Last session failed: {e}")
                    } else if let Some(r) = &l.stopped {
                        format!("Last session: {r}")
                    } else {
                        Self::idle_subtitle(&st)
                    }
                } else {
                    Self::idle_subtitle(&st)
                };
                ("Off".into(), msg)
            }
        };

        self.status.set_label(&status);
        self.detail.set_label(&detail);
        self.detail.set_visible(!detail.is_empty());
        if detail_error {
            self.detail.remove_css_class("dim-label");
            self.detail.add_css_class("error");
        } else {
            self.detail.remove_css_class("error");
            self.detail.add_css_class("dim-label");
        }

        let stopping = matches!(st.pending, Some(Pending::Stopping { .. }));
        let starting = matches!(st.pending, Some(Pending::Starting { .. }));
        let restarting = matches!(st.pending, Some(Pending::Restarting { .. }));
        let (btn_lbl, btn_sens, destructive) = if restarting {
            ("Restarting…", false, false)
        } else if running {
            (if stopping { "Stopping…" } else { "Stop" }, !stopping, true)
        } else if starting {
            ("Starting…", false, false)
        } else {
            ("Start", blocked.is_none(), false)
        };
        self.start.set_label(btn_lbl);
        self.start.set_sensitive(btn_sens);
        self.start.set_tooltip_text(if !running { blocked.as_deref() } else { None });
        if destructive {
            self.start.remove_css_class("sc-btn-primary");
            self.start.add_css_class("destructive-action");
        } else {
            self.start.remove_css_class("destructive-action");
            self.start.add_css_class("sc-btn-primary");
        }
        self.test_btn.set_sensitive(!running && !starting && !restarting);

        let differs = running && !is_test && st.own.as_ref().is_some_and(|(p, asked)| Some(*p) == running_pid && *asked != st.prefs);
        self.apply.set_visible(differs && st.pending.is_none());

        // Live controls only while streaming a phone camera session.
        let show_controls = running && !is_test && log.is_some_and(|l| l.streaming);
        self.controls_group.set_visible(show_controls);
        if show_controls {
            let facing_txt = match log.and_then(|l| l.facing.as_deref()) {
                Some("front") => "Active: Front camera",
                Some("back") => "Active: Back camera",
                _ => "Switch between front and rear camera",
            };
            self.lens_row.set_subtitle(facing_txt);
            let torch_txt = match log.and_then(|l| l.torch) {
                Some(true) => "Light is ON",
                Some(false) => "Light is off",
                None => "Toggle the rear flash",
            };
            self.torch_row.set_subtitle(torch_txt);
            let (cur_z, max_z) = log.and_then(|l| l.zoom).unwrap_or((st.last_zoom, 8));
            self.zoom_val.set_label(&format!("{cur_z}×"));
            self.zoom_minus.set_sensitive(cur_z > 0);
            self.zoom_plus.set_sensitive(cur_z < max_z);
        }

        // Settings sensitivity.
        self.device.set_sensitive(st.prefs.output != "pipewire");

        // Setup hints.
        let distro = detect_distro();
        match &st.check {
            Some(Ok(c)) => {
                if !c.missing_elements.is_empty() {
                    self.gst_hint.set_visible(true);
                    self.gst_hint.set_subtitle(&glib::markup_escape_text(&format!(
                        "Missing: {}. Install GStreamer good/bad, libnice, and pipewire/v4l2 plugins.",
                        c.missing_elements.join(", ")
                    )));
                } else if let Some(err) = &c.error {
                    self.gst_hint.set_visible(true);
                    self.gst_hint.set_title("Selected webcam output is unavailable");
                    self.gst_hint.set_subtitle(&glib::markup_escape_text(err));
                } else {
                    self.gst_hint.set_visible(false);
                }

                let show_v4l2 = !c.v4l2loopback_loaded || c.loopback_devices.is_empty();
                self.v4l2_hint.set_visible(show_v4l2);
                self.v4l2_install_copy.set_visible(distro != Distro::Other);
                self.v4l2_modprobe_copy.set_visible(true);
                if show_v4l2 {
                    let sb_note = if c.secure_boot_enabled {
                        " Secure Boot is enabled: on Fedora, sign the akmod module with an enrolled MOK key (kmodgenca + mokutil) or disable Secure Boot before modprobe."
                    } else {
                        ""
                    };
                    self.v4l2_hint.set_subtitle(&glib::markup_escape_text(&format!(
                        "For Zoom, Discord, Slack, and default browsers: install v4l2loopback ({}) then run sudo modprobe v4l2loopback devices=1 video_nr=10 card_label=\"Phone Camera\" exclusive_caps=1.{sb_note}",
                        install_pkg_cmd(distro)
                    )));
                }

                let using_pw = c.output == "pipewire" || st.prefs.output == "pipewire";
                self.pipewire_hint.set_visible(using_pw);
                self.vaapi_hint.set_visible(!c.has_hw_decode && c.missing_elements.is_empty());
                if !c.has_hw_decode {
                    self.vaapi_hint.set_subtitle(match distro {
                        Distro::Fedora => "Using CPU decoding (avdec_h264). Optional: install mesa-va-drivers-freeworld and gstreamer1-vaapi for GPU decode.",
                        Distro::Arch => "Using CPU decoding (avdec_h264). Optional: install gst-plugin-va and your VA-API driver for GPU decode.",
                        _ => "Using CPU decoding (avdec_h264); hardware vah264dec is optional.",
                    });
                }
                self.hints.set_visible(true);
            }
            Some(Err(e)) => {
                self.gst_hint.set_visible(true);
                self.gst_hint.set_title("Could not inspect webcam helper");
                self.gst_hint.set_subtitle(&glib::markup_escape_text(e));
                self.v4l2_hint.set_visible(false);
                self.pipewire_hint.set_visible(false);
                self.vaapi_hint.set_visible(false);
                self.hints.set_visible(true);
            }
            None => {
                self.hints.set_visible(false);
            }
        }
    }

    fn idle_subtitle(st: &State) -> String {
        if !st.connected {
            return "Connect your phone to stream its camera, or run Test pattern".into();
        }
        match &st.check {
            Some(Ok(c)) if c.ready => match &c.description {
                Some(desc) => format!("Ready → {desc}"),
                None => "Ready".into(),
            },
            Some(Ok(c)) => c.error.clone().unwrap_or_else(|| "Output backend needs setup below".into()),
            Some(Err(e)) => e.clone(),
            None => "Checking output backends…".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_check_json_report() {
        let json = br#"{
          "output": "pipewire",
          "device": null,
          "label": null,
          "description": "PipeWire camera node \"Phone Camera (Smart Connect)\"",
          "error": null,
          "loopbackDevices": [],
          "v4l2loopbackLoaded": false,
          "secureBootEnabled": true,
          "elements": {
            "webrtcbin": true,
            "nicesrc": true,
            "rtph264depay": true,
            "h264parse": true,
            "vah264dec": false,
            "avdec_h264": true,
            "v4l2sink": true,
            "pipewiresink": true
          },
          "ready": true,
          "runningPid": null
        }"#;
        let r = parse_check_json(json).unwrap();
        assert_eq!(r.output, "pipewire");
        assert!(!r.v4l2loopback_loaded);
        assert!(r.secure_boot_enabled);
        assert!(!r.has_hw_decode);
        assert!(r.missing_elements.is_empty());
        assert!(r.ready);
    }

    #[test]
    fn parses_gui_and_daemon_logs() {
        let gui_log = "pid 4321\n\
            output: PipeWire camera node \"Phone Camera (Smart Connect)\"\n\
            asking the phone to start its camera\n\
            ICE: Connected\n\
            first decoded frame\n\
            frames: 90 total, 30.0 fps, decoded size 1280x720\n\
            camera: back, torch on, zoom 2/8\n";
        let s = parse_log(gui_log, true);
        assert_eq!(s.pid, Some(4321));
        assert!(s.streaming);
        assert_eq!(s.frames, Some(90));
        assert_eq!(s.fps.as_deref(), Some("30.0 fps"));
        assert_eq!(s.size.as_deref(), Some("1280x720"));
        assert_eq!(s.facing.as_deref(), Some("back"));
        assert_eq!(s.torch, Some(true));
        assert_eq!(s.zoom, Some((2, 8)));

        let daemon_log = "output: v4l2loopback /dev/video10 (\"Phone Camera\")\n\
            answering the phone's webcam request\n\
            stopping: the phone stopped the webcam\n";
        let d = parse_log(daemon_log, false);
        assert_eq!(d.pid, None);
        assert_eq!(d.output_desc.as_deref(), Some("v4l2loopback /dev/video10 (\"Phone Camera\")"));
        assert_eq!(d.stopped.as_deref(), Some("the phone stopped the webcam"));
    }

    #[test]
    fn builds_expected_cli_args() {
        let mut p = WebcamPrefs::default();
        assert_eq!(build_start_args(&p), vec!["--quality", "high", "--output", "auto"]);
        p.quality = "max".into();
        p.output = "v4l2".into();
        p.device = "/dev/video10".into();
        assert_eq!(build_start_args(&p), vec!["--quality", "max", "--output", "v4l2", "--device", "/dev/video10"]);
        p.output = "pipewire".into();
        assert_eq!(build_start_args(&p), vec!["--quality", "max", "--output", "pipewire"]);
    }
}
