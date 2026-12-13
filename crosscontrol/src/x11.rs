//! X11 backend (a plain Xorg session, GNOME on X11 included). Nothing is grabbed until the phone
//! accepts; until then the only thing that happens is the pointer meeting the edge:
//! - An XFixes pointer barrier sits on the chosen edge of each monitor that has that edge on the
//!   outside of the desktop, covering only the span that leads to the phone. XInput 2 reports each
//!   push as `BarrierHit`; the barrier is released at once (the server would otherwise hold the
//!   pointer there) and the hit goes to the [`Core`] as an edge hit. When the barrier extension is
//!   missing (XFixes < 5 or XInput < 2.3) or the server refuses a barrier, the pointer is polled
//!   instead: a touch of the edge pixel inside the span is the hit.
//! - While the phone is in control the pointer and keyboard are grabbed on the root window, the
//!   cursor is hidden and the pointer is pinned to the middle of the monitor. Motion, buttons and
//!   keys come from XI2 raw events on the root window, which the server delivers whatever the grabs
//!   are, so the deltas don't depend on where the pointer is. The pinned pointer is warped back to
//!   the middle after each batch of motion.
//! - Giving control back: the grabs are released, the cursor shown again, and the pointer warped
//!   just inside the edge at the height the phone's pointer had.
//!
//! Every way out of the capture goes through [`X::release`], also from `Drop` (errors, panics).
//! The X server drops grabs and cursor hides of a client whose connection closes, so even a killed
//! process doesn't leave the input grabbed. Verified in an Xvfb test only; see docs/usage.md.

use std::os::fd::AsRawFd;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::randr;
use x11rb::protocol::xfixes::{self, BarrierDirections};
use x11rb::protocol::xinput::{self, BarrierReleasePointerInfo, Fp3232, XIEventMask};
use x11rb::protocol::xproto::{self, EventMask, GrabMode, GrabStatus};
use x11rb::rust_connection::RustConnection;

use crate::core::{Action, Core, Edge};

/// Give control back when the phone has sent nothing on svc 26 for this long while we hold input.
const PHONE_SILENCE: Duration = Duration::from_secs(120);
/// How often the grabs are asserted again while captured. A lost grab ends the capture.
const GRAB_CHECK: Duration = Duration::from_millis(500);
/// Pointer poll interval when there is no barrier (ms).
const POLL_MS: i32 = 12;
/// Wake-up interval while something is in flight (ms).
const BUSY_MS: i32 = 8;

/// XI2 event mask bits (XI_RawKeyPress = 13 … XI_RawMotion = 17) and XI_BarrierHit = 25.
const XI_RAW_MASK: u32 = (1 << 13) | (1 << 14) | (1 << 15) | (1 << 16) | (1 << 17);
const XI_BARRIER_HIT_MASK: u32 = 1 << 25;
/// XIAllDevices. Raw events are only delivered when selected on this id; selecting on
/// XIAllMasterDevices (1) gave no raw events on the X servers tested (Xvfb).
const XI_ALL_DEVICES: u16 = 0;
/// XKeyEvent flag: auto-repeat of a held key (not a new press).
const KEY_REPEAT: u32 = 1 << 16;

/// A monitor or the whole desktop, in root coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// A barrier line, root coordinates (x1 ≤ x2, y1 ≤ y2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
}

/// The barrier for `edge` of monitor `r`, limited to `span` (fractions along that edge). The line
/// sits just outside the monitor, so the pointer stops on its last pixel.
pub fn barrier_segment(r: Rect, edge: Edge, (s, e): (f64, f64)) -> Segment {
    let at = |from: i32, len: i32, f: f64| from + (f * len as f64).round() as i32;
    match edge {
        Edge::Right => Segment { x1: r.x + r.w, y1: at(r.y, r.h, s), x2: r.x + r.w, y2: at(r.y, r.h, e) },
        Edge::Left => Segment { x1: r.x, y1: at(r.y, r.h, s), x2: r.x, y2: at(r.y, r.h, e) },
        Edge::Top => Segment { x1: at(r.x, r.w, s), y1: r.y, x2: at(r.x, r.w, e), y2: r.y },
        Edge::Bottom => Segment { x1: at(r.x, r.w, s), y1: r.y + r.h, x2: at(r.x, r.w, e), y2: r.y + r.h },
    }
}

/// The monitors whose `edge` is on the outside of the whole desktop. A side shared with another
/// monitor gets no barrier (the pointer must cross it), which leaves only the outer edges.
pub fn edge_rects(monitors: &[Rect], edge: Edge) -> Vec<Rect> {
    let min_x = monitors.iter().map(|r| r.x).min().unwrap_or(0);
    let min_y = monitors.iter().map(|r| r.y).min().unwrap_or(0);
    let max_x = monitors.iter().map(|r| r.x + r.w).max().unwrap_or(0);
    let max_y = monitors.iter().map(|r| r.y + r.h).max().unwrap_or(0);
    monitors
        .iter()
        .copied()
        .filter(|r| match edge {
            Edge::Right => r.x + r.w == max_x,
            Edge::Left => r.x == min_x,
            Edge::Top => r.y == min_y,
            Edge::Bottom => r.y + r.h == max_y,
        })
        .collect()
}

/// Barrier directions that block the pointer from leaving the desktop through `edge`.
fn barrier_dirs(edge: Edge) -> BarrierDirections {
    match edge {
        Edge::Right => BarrierDirections::POSITIVE_X,
        Edge::Left => BarrierDirections::NEGATIVE_X,
        Edge::Top => BarrierDirections::NEGATIVE_Y,
        Edge::Bottom => BarrierDirections::POSITIVE_Y,
    }
}

/// 0..1 along `edge` of `r` for a root position (from the top or the left).
pub fn along(r: Rect, edge: Edge, x: i32, y: i32) -> f64 {
    let f = match edge {
        Edge::Left | Edge::Right => (y - r.y) as f64 / r.h.max(1) as f64,
        Edge::Top | Edge::Bottom => (x - r.x) as f64 / r.w.max(1) as f64,
    };
    f.clamp(0.0, 1.0)
}

/// Root position just inside `edge` of `r`, `f` along it: where the pointer goes back to the PC.
pub fn inside(r: Rect, edge: Edge, f: f64) -> (i32, i32) {
    let px = r.x + ((f * r.w as f64) as i32).clamp(0, r.w - 1);
    let py = r.y + ((f * r.h as f64) as i32).clamp(0, r.h - 1);
    match edge {
        Edge::Right => (r.x + r.w - 4, py),
        Edge::Left => (r.x + 3, py),
        Edge::Bottom => (px, r.y + r.h - 4),
        Edge::Top => (px, r.y + 3),
    }
}

/// `Some(along)` when a root position is on the last pixel row/column of `edge` of `r`. Without a
/// barrier this is the hit; the caller checks the span.
pub fn touches(r: Rect, edge: Edge, x: i32, y: i32) -> Option<f64> {
    let inside_rect = x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
    let on_edge = match edge {
        Edge::Right => x == r.x + r.w - 1,
        Edge::Left => x == r.x,
        Edge::Bottom => y == r.y + r.h - 1,
        Edge::Top => y == r.y,
    };
    (inside_rect && on_edge).then(|| along(r, edge, x, y))
}

/// Centre of a monitor: where the pinned pointer rests while captured.
fn centre(r: Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

/// X keycode → Linux evdev keycode (evdev-driven servers: keycode = evdev code + 8).
pub fn evdev_from_keycode(keycode: u32) -> Option<u32> {
    keycode.checked_sub(8).filter(|&c| c != 0)
}

/// X button → Linux `BTN_*` code for [`Core::on_button`]. Button 9 (forward) is passed on but
/// Core has no mapping for it yet, so it does nothing.
pub fn button_code(button: u32) -> Option<u32> {
    Some(match button {
        1 => 0x110, // BTN_LEFT
        2 => 0x112, // BTN_MIDDLE
        3 => 0x111, // BTN_RIGHT
        8 => 0x113, // BTN_SIDE → Android Back
        9 => 0x115, // BTN_FORWARD
        _ => return None,
    })
}

/// Wheel buttons 4/5 as [`Core::on_scroll`] notches (wheel down, 5, is positive). Buttons 6/7
/// (horizontal) are not forwarded.
pub fn scroll_notches(button: u32) -> Option<f64> {
    match button {
        4 => Some(-1.0),
        5 => Some(1.0),
        _ => None,
    }
}

/// Relative motion of an XI2 raw event: the raw values of valuators 0 (x) and 1 (y). `values` holds
/// one entry per set bit of `mask`, in bit order.
pub fn raw_deltas(mask: &[u32], values: &[Fp3232]) -> (f64, f64) {
    let (mut dx, mut dy) = (0.0, 0.0);
    let mut next = 0usize;
    for bit in 0..mask.len() * 32 {
        if mask[bit / 32] & (1 << (bit % 32)) == 0 {
            continue;
        }
        let Some(v) = values.get(next) else { break };
        next += 1;
        let value = v.integral as f64 + v.frac as f64 / 4_294_967_296.0;
        match bit {
            0 => dx = value,
            1 => dy = value,
            _ => {}
        }
        if bit >= 1 {
            break;
        }
    }
    (dx, dy)
}

fn fp1616(v: i32) -> f64 {
    f64::from(v) / 65536.0
}

fn monitor_rects(conn: &RustConnection, root: xproto::Window, desktop: Rect) -> Vec<Rect> {
    let found: Vec<Rect> = randr::query_version(conn, 1, 5)
        .ok()
        .and_then(|_| randr::get_monitors(conn, root, true).ok())
        .and_then(|c| c.reply().ok())
        .map(|r| {
            r.monitors
                .iter()
                .map(|m| Rect { x: i32::from(m.x), y: i32::from(m.y), w: i32::from(m.width), h: i32::from(m.height) })
                .collect()
        })
        .unwrap_or_default();
    if found.is_empty() { vec![desktop] } else { found }
}

/// The X connection and everything it has grabbed, selected or hidden. Dropping it releases all of
/// it, so the input is never left grabbed.
struct X {
    conn: RustConnection,
    root: xproto::Window,
    desktop: Rect,
    monitors: Vec<Rect>,
    /// Barrier id and the monitor it is on.
    barriers: Vec<(u32, Rect)>,
    /// Barriers are in use (else the pointer is polled).
    barrier_mode: bool,
    can_barrier: bool,
    grabbed: bool,
    hidden: bool,
    /// Raw input is selected on the root window (only while captured).
    raw: bool,
}

impl X {
    fn open() -> Result<Self> {
        let (conn, screen_num) = x11rb::connect(None).context("cannot connect to the X server (is DISPLAY set?)")?;
        let (root, desktop) = {
            let screen = &conn.setup().roots[screen_num];
            (screen.root, Rect { x: 0, y: 0, w: i32::from(screen.width_in_pixels), h: i32::from(screen.height_in_pixels) })
        };
        let xi = xinput::xi_query_version(&conn, 2, 3)?.reply().context("XInput 2 is needed for raw input")?;
        let xf = xfixes::query_version(&conn, 5, 0)?.reply().context("the XFixes extension is needed")?;
        // SMARTCONNECT_X11_NO_BARRIER=1 forces the pointer poll (for testing the fallback).
        let forced_poll = std::env::var_os("SMARTCONNECT_X11_NO_BARRIER").is_some_and(|v| !v.is_empty());
        let can_barrier = !forced_poll && (xi.major_version, xi.minor_version) >= (2, 3) && xf.major_version >= 5;
        let monitors = monitor_rects(&conn, root, desktop);
        Ok(Self {
            conn,
            root,
            desktop,
            monitors,
            barriers: Vec::new(),
            barrier_mode: false,
            can_barrier,
            grabbed: false,
            hidden: false,
            raw: false,
        })
    }

    /// Creates one barrier per edge monitor and selects BarrierHit events.
    /// Enabled slave pointers (the devices the barriers must name: a barrier on device 0 is refused,
    /// and an empty list silently applies to nothing, so XTest and real mice are listed here).
    fn slave_pointers(&self) -> Result<Vec<u16>> {
        let infos = xinput::xi_query_device(&self.conn, 0u16)?.reply()?.infos;
        Ok(infos.iter().filter(|d| d.enabled && d.type_ == xinput::DeviceType::MASTER_POINTER).map(|d| d.deviceid).collect())
    }

    fn arm(&mut self, rects: &[Rect], edge: Edge, span: (f64, f64)) -> Result<()> {
        let pointers = self.slave_pointers()?;
        if pointers.is_empty() {
            anyhow::bail!("no enabled pointer device");
        }
        for r in rects {
            let s = barrier_segment(*r, edge, span);
            let (Ok(x1), Ok(y1), Ok(x2), Ok(y2)) = (u16::try_from(s.x1), u16::try_from(s.y1), u16::try_from(s.x2), u16::try_from(s.y2)) else {
                eprintln!("monitor at {},{} is left of or above the X origin: no barrier for it", r.x, r.y);
                continue;
            };
            let id = self.conn.generate_id()?;
            xfixes::create_pointer_barrier(&self.conn, id, self.root, x1, y1, x2, y2, barrier_dirs(edge), &pointers)?.check()?;
            self.barriers.push((id, *r));
        }
        self.select()?;
        self.conn.flush()?;
        Ok(())
    }

    fn drop_barriers(&mut self) {
        for (id, _) in self.barriers.drain(..) {
            let _ = xfixes::delete_pointer_barrier(&self.conn, id);
        }
        let _ = self.select();
        let _ = self.conn.flush();
    }

    /// Sets the XI2 event selection on the root window: BarrierHit always, raw input while captured.
    fn select(&self) -> Result<()> {
        let mut bits = XI_BARRIER_HIT_MASK;
        if self.raw {
            bits |= XI_RAW_MASK;
        }
        let masks = [xinput::EventMask { deviceid: XI_ALL_DEVICES, mask: vec![XIEventMask::from(bits)] }];
        xinput::xi_select_events(&self.conn, self.root, &masks)?.check()?;
        Ok(())
    }

    /// Grabs the pointer and keyboard on the root window, hides the cursor and starts raw input.
    /// `Ok(false)` when another client holds one of them (nothing is grabbed then).
    fn grab(&mut self) -> Result<bool> {
        if !self.grab_both()? {
            return Ok(false);
        }
        self.grabbed = true;
        xfixes::hide_cursor(&self.conn, self.root)?;
        self.hidden = true;
        self.raw = true;
        self.select()?;
        self.conn.flush()?;
        Ok(true)
    }

    /// Asks for both grabs (again, when already held: the server answers Success). A failed
    /// keyboard grab gives back the pointer grab.
    fn grab_both(&self) -> Result<bool> {
        let p = xproto::grab_pointer(
            &self.conn,
            false,
            self.root,
            EventMask::NO_EVENT,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            x11rb::CURRENT_TIME,
        )?
        .reply()?;
        if p.status != GrabStatus::SUCCESS {
            return Ok(false);
        }
        let k = xproto::grab_keyboard(&self.conn, false, self.root, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC)?.reply()?;
        if k.status != GrabStatus::SUCCESS {
            xproto::ungrab_pointer(&self.conn, x11rb::CURRENT_TIME)?;
            self.conn.flush()?;
            return Ok(false);
        }
        Ok(true)
    }

    /// Re-asserts the grabs. False when the server no longer gives them to us.
    fn still_grabbed(&self) -> Result<bool> {
        self.grab_both()
    }

    /// Gives the input back: ungrab, show the cursor, stop raw input. Idempotent, never fails.
    fn release(&mut self) {
        if self.grabbed {
            let _ = xproto::ungrab_pointer(&self.conn, x11rb::CURRENT_TIME);
            let _ = xproto::ungrab_keyboard(&self.conn, x11rb::CURRENT_TIME);
            self.grabbed = false;
        }
        if self.hidden {
            let _ = xfixes::show_cursor(&self.conn, self.root);
            self.hidden = false;
        }
        if self.raw {
            self.raw = false;
            let _ = self.select();
        }
        let _ = self.conn.flush();
    }

    fn warp(&self, (x, y): (i32, i32)) -> Result<()> {
        xproto::warp_pointer(&self.conn, x11rb::NONE, self.root, 0, 0, 0, 0, x as i16, y as i16)?;
        Ok(())
    }

    fn pointer(&self) -> Result<(i32, i32)> {
        let p = xproto::query_pointer(&self.conn, self.root)?.reply()?;
        Ok((i32::from(p.root_x), i32::from(p.root_y)))
    }
}

impl Drop for X {
    fn drop(&mut self) {
        self.release();
        for (id, _) in self.barriers.drain(..) {
            let _ = xfixes::delete_pointer_barrier(&self.conn, id);
        }
        let _ = self.conn.flush();
    }
}

/// The running backend: the [`Core`] plus the X side and what the loop remembers between events.
struct Run {
    core: Core,
    x: X,
    /// Monitors with the edge on the outside of the desktop (barrier or poll targets).
    edge_rects: Vec<Rect>,
    /// Monitor the pointer went through (for the return position).
    zone: Option<Rect>,
    /// Where the pinned pointer rests while captured.
    pin: (i32, i32),
    /// Relative motion received but not yet given to the core.
    acc: (f64, f64),
    /// Poll mode: the pointer is on the edge within the span (a hit is only counted once per touch).
    on_edge: bool,
    last_phone: Instant,
    last_grab_check: Instant,
}

impl Run {
    fn new(core: Core) -> Result<Self> {
        let mut x = X::open()?;
        let edge = core.opts.edge;
        let mut edge_rects = edge_rects(&x.monitors, edge);
        if edge_rects.is_empty() {
            edge_rects = vec![x.desktop];
        }
        if core.opts.output.is_some() {
            println!("--output is not used by the x11 backend: the barrier goes on every monitor's outer {edge:?} edge");
        }
        if x.can_barrier {
            match x.arm(&edge_rects, edge, core.opts.span) {
                Ok(()) if !x.barriers.is_empty() => {}
                Ok(()) => {
                    println!("no pointer barrier could be placed on the {edge:?} edge: polling the pointer instead");
                    x.drop_barriers();
                }
                Err(e) => {
                    eprintln!("pointer barrier refused ({e:#}): polling the pointer instead");
                    x.drop_barriers();
                }
            }
        } else {
            println!("pointer barrier not used (XFixes 5 / XInput 2.3 missing, or SMARTCONNECT_X11_NO_BARRIER): polling the pointer");
        }
        x.barrier_mode = !x.barriers.is_empty();
        if x.barrier_mode {
            println!("pointer barrier on the {edge:?} edge of {} monitor(s)", x.barriers.len());
        }
        Ok(Self {
            core,
            x,
            edge_rects,
            zone: None,
            pin: (0, 0),
            acc: (0.0, 0.0),
            on_edge: false,
            last_phone: Instant::now(),
            last_grab_check: Instant::now(),
        })
    }

    fn act(&mut self, action: Action) -> Result<()> {
        match action {
            Action::None => Ok(()),
            Action::Enter => self.enter(),
            Action::Leave(why) => self.leave(why),
        }
    }

    /// Grabs the input, pins the pointer and shows the phone pointer. When the grab fails the
    /// capture doesn't start; the next push at the edge tries again.
    fn enter(&mut self) -> Result<()> {
        if self.core.captured {
            return Ok(());
        }
        let zone = self.zone.or(self.edge_rects.first().copied()).unwrap_or(self.x.desktop);
        if !self.x.grab()? {
            eprintln!("cannot grab the pointer and keyboard (another program holds them); not entering the phone");
            return Ok(());
        }
        self.zone = Some(zone);
        self.pin = centre(zone);
        self.x.warp(self.pin)?;
        self.core.enter();
        self.last_phone = Instant::now();
        self.last_grab_check = Instant::now();
        Ok(())
    }

    /// Gives the input back and puts the pointer just inside the edge (idempotent).
    fn leave(&mut self, why: &str) -> Result<()> {
        if !self.core.leave(why) {
            return Ok(());
        }
        self.acc = (0.0, 0.0);
        self.x.release();
        if let Some(zone) = self.zone.take() {
            let edge = self.core.opts.edge;
            self.x.warp(inside(zone, edge, self.core.edge_fraction()))?;
        }
        self.on_edge = false;
        Ok(())
    }

    /// Gives the accumulated relative motion to the core, then re-pins the pointer.
    fn flush_rel(&mut self) -> Result<()> {
        let (dx, dy) = std::mem::take(&mut self.acc);
        if (dx == 0.0 && dy == 0.0) || !self.core.captured {
            return Ok(());
        }
        let action = self.core.on_relative(dx, dy);
        self.act(action)?;
        if self.core.captured {
            self.x.warp(self.pin)?;
        }
        Ok(())
    }

    fn button(&mut self, detail: u32, down: bool) -> Result<()> {
        self.flush_rel()?;
        if let Some(notches) = scroll_notches(detail) {
            if down {
                self.core.on_scroll(notches);
            }
        } else if let Some(code) = button_code(detail) {
            self.core.on_button(code, down);
        }
        Ok(())
    }

    fn key(&mut self, keycode: u32, down: bool) -> Result<()> {
        self.flush_rel()?;
        if let Some(code) = evdev_from_keycode(keycode) {
            let action = self.core.on_key(code, down);
            self.act(action)?;
        }
        Ok(())
    }

    fn on_x(&mut self, ev: Event) -> Result<()> {
        match ev {
            Event::XinputBarrierHit(h) => {
                // Release at once: the hit is only a signal, and the pointer is pinned once captured.
                xinput::xi_barrier_release_pointer(
                    &self.x.conn,
                    &[BarrierReleasePointerInfo { deviceid: h.deviceid, barrier: h.barrier, eventid: h.eventid }],
                )?
                .check()?;
                if self.core.captured {
                    return Ok(());
                }
                let Some(rect) = self.x.barriers.iter().find(|(id, _)| *id == h.barrier).map(|(_, r)| *r) else {
                    return Ok(());
                };
                let (x, y) = (fp1616(h.root_x).round() as i32, fp1616(h.root_y).round() as i32);
                self.zone = Some(rect);
                let action = self.core.edge_hit(along(rect, self.core.opts.edge, x, y));
                self.act(action)?;
            }
            Event::XinputRawMotion(m) => {
                let (dx, dy) = raw_deltas(&m.valuator_mask, &m.axisvalues_raw);
                self.acc.0 += dx;
                self.acc.1 += dy;
            }
            Event::XinputRawButtonPress(b) => self.button(b.detail, true)?,
            Event::XinputRawButtonRelease(b) => self.button(b.detail, false)?,
            Event::XinputRawKeyPress(k) => {
                if u32::from(k.flags) & KEY_REPEAT == 0 {
                    self.key(k.detail, true)?;
                }
            }
            Event::XinputRawKeyRelease(k) => self.key(k.detail, false)?,
            _ => {}
        }
        Ok(())
    }

    /// Poll mode: a touch of the edge pixel inside the span counts as a hit, once per touch.
    fn poll_edge(&mut self) -> Result<()> {
        let (x, y) = self.x.pointer()?;
        let edge = self.core.opts.edge;
        let hit = self.edge_rects.iter().find_map(|r| touches(*r, edge, x, y).map(|a| (*r, a)));
        match hit {
            Some((rect, a)) if self.core.in_span(a) => {
                if !self.on_edge {
                    self.on_edge = true;
                    self.zone = Some(rect);
                    let action = self.core.edge_hit(a);
                    self.act(action)?;
                }
            }
            _ => self.on_edge = false,
        }
        Ok(())
    }

    /// Safety checks while captured: the phone must keep talking, and the grabs must still be ours.
    fn housekeeping(&mut self) -> Result<()> {
        if !self.core.captured {
            return Ok(());
        }
        if self.last_phone.elapsed() > PHONE_SILENCE {
            eprintln!("no svc 26 message from the phone for {} s: giving control back", PHONE_SILENCE.as_secs());
            return self.leave("phone silent");
        }
        if self.last_grab_check.elapsed() >= GRAB_CHECK {
            self.last_grab_check = Instant::now();
            if !self.x.still_grabbed()? {
                eprintln!("the pointer or keyboard grab was taken away: giving control back");
                return self.leave("grab lost");
            }
        }
        Ok(())
    }

    fn event_loop(&mut self) -> Result<()> {
        let x_fd = self.x.conn.stream().as_raw_fd();
        let d_fd = self.core.daemon.watch.as_raw_fd();
        let s_fd = crate::stop_fd();
        let edge = self.core.opts.edge;
        println!("ready: push the pointer into the {edge:?} edge; push back or Ctrl+Alt+Esc to return; Ctrl+C quits");
        while !crate::STOP.load(Ordering::SeqCst) {
            // Drain X first: poll() only wakes for data that arrives after this.
            loop {
                match self.x.conn.poll_for_event() {
                    Ok(Some(ev)) => self.on_x(ev)?,
                    Ok(None) => break,
                    Err(e) => return Err(anyhow::Error::from(e).context("X connection lost")),
                }
            }
            self.flush_rel()?;
            if !self.x.barrier_mode && !self.core.captured {
                self.poll_edge()?;
            }
            self.core.tick();
            self.housekeeping()?;
            self.x.conn.flush()?;
            match self.core.daemon.poll_lines() {
                Ok(msgs) => {
                    for m in msgs {
                        if m.get("service").and_then(|s| s.as_i64()) == Some(26) {
                            self.last_phone = Instant::now();
                        }
                        let action = self.core.on_daemon(m);
                        self.act(action)?;
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    self.leave("daemon gone")?;
                    return Ok(());
                }
            }
            let timeout = if self.core.busy() {
                BUSY_MS
            } else if !self.x.barrier_mode {
                POLL_MS
            } else {
                -1
            };
            let mut fds = [
                libc::pollfd { fd: x_fd, events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: d_fd, events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: s_fd, events: libc::POLLIN, revents: 0 },
            ];
            let nfds = if s_fd >= 0 { 3 } else { 2 };
            // SAFETY: fds is a valid array of nfds pollfd structs.
            unsafe { libc::poll(fds.as_mut_ptr(), nfds, timeout) };
        }
        Ok(())
    }

    fn finish(&mut self) {
        println!("exiting");
        let _ = self.leave("exit");
        self.x.release();
        self.core.shutdown();
    }
}

pub fn run(core: Core) -> Result<()> {
    let mut run = Run::new(core)?;
    if run.core.opts.accept {
        // The phone asked (svc 26 cmd 0) before we were running: answer it now.
        run.core.request_control();
    }
    let result = run.event_loop();
    run.finish();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: (f64, f64) = (0.0, 1.0);
    const RIGHT_SCREEN: Rect = Rect { x: 1920, y: 0, w: 1920, h: 1080 };
    const LEFT_SCREEN: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };

    #[test]
    fn span_maps_to_barrier_segment() {
        let full = barrier_segment(LEFT_SCREEN, Edge::Right, FULL);
        assert_eq!(full, Segment { x1: 1920, y1: 0, x2: 1920, y2: 1080 });
        let part = barrier_segment(LEFT_SCREEN, Edge::Right, (0.25, 0.75));
        assert_eq!(part, Segment { x1: 1920, y1: 270, x2: 1920, y2: 810 });
        let top = barrier_segment(RIGHT_SCREEN, Edge::Top, (0.5, 1.0));
        assert_eq!(top, Segment { x1: 2880, y1: 0, x2: 3840, y2: 0 });
        assert_eq!(barrier_segment(LEFT_SCREEN, Edge::Left, FULL), Segment { x1: 0, y1: 0, x2: 0, y2: 1080 });
        assert_eq!(barrier_segment(LEFT_SCREEN, Edge::Bottom, (0.0, 0.5)), Segment { x1: 0, y1: 1080, x2: 960, y2: 1080 });
    }

    #[test]
    fn only_outer_edges_get_barriers() {
        let both = [LEFT_SCREEN, RIGHT_SCREEN];
        assert_eq!(edge_rects(&both, Edge::Right), vec![RIGHT_SCREEN]);
        assert_eq!(edge_rects(&both, Edge::Left), vec![LEFT_SCREEN]);
        assert_eq!(edge_rects(&both, Edge::Top), both.to_vec());
        assert_eq!(edge_rects(&both, Edge::Bottom), both.to_vec());
        assert!(edge_rects(&[], Edge::Right).is_empty());
    }

    #[test]
    fn along_and_return_position() {
        assert_eq!(along(LEFT_SCREEN, Edge::Right, 1919, 540), 0.5);
        assert_eq!(along(LEFT_SCREEN, Edge::Top, 960, 0), 0.5);
        assert_eq!(along(LEFT_SCREEN, Edge::Right, 0, -50), 0.0, "clamped");
        assert_eq!(inside(LEFT_SCREEN, Edge::Right, 0.5), (1916, 540));
        assert_eq!(inside(LEFT_SCREEN, Edge::Left, 0.0), (3, 0));
        assert_eq!(inside(LEFT_SCREEN, Edge::Bottom, 1.0), (1919, 1076));
        assert_eq!(inside(LEFT_SCREEN, Edge::Top, 1.0), (1919, 3));
    }

    #[test]
    fn edge_touch_is_the_last_pixel() {
        assert_eq!(touches(LEFT_SCREEN, Edge::Right, 1919, 270), Some(0.25));
        assert_eq!(touches(LEFT_SCREEN, Edge::Right, 1918, 270), None);
        assert_eq!(touches(LEFT_SCREEN, Edge::Left, 0, 540), Some(0.5));
        assert_eq!(touches(LEFT_SCREEN, Edge::Right, 2000, 0), None, "outside the monitor");
    }

    #[test]
    fn keycodes_and_buttons() {
        assert_eq!(evdev_from_keycode(38), Some(30), "X keycode 38 is KEY_A");
        assert_eq!(evdev_from_keycode(9), Some(1), "Esc");
        assert_eq!(evdev_from_keycode(8), None);
        assert_eq!(evdev_from_keycode(3), None);
        assert_eq!(button_code(1), Some(0x110));
        assert_eq!(button_code(2), Some(0x112));
        assert_eq!(button_code(3), Some(0x111));
        assert_eq!(button_code(8), Some(0x113));
        assert_eq!(button_code(9), Some(0x115));
        assert_eq!(button_code(4), None);
        assert_eq!(scroll_notches(5), Some(1.0), "wheel down is positive");
        assert_eq!(scroll_notches(4), Some(-1.0));
        assert_eq!(scroll_notches(7), None);
    }

    #[test]
    fn raw_motion_values_follow_the_mask() {
        let v = |integral: i32, frac: u32| Fp3232 { integral, frac };
        assert_eq!(raw_deltas(&[0b11], &[v(3, 0), v(-2, 0x8000_0000)]), (3.0, -1.5));
        assert_eq!(raw_deltas(&[0b10], &[v(5, 0)]), (0.0, 5.0), "only y moved");
        assert_eq!(raw_deltas(&[0b1000], &[v(9, 0)]), (0.0, 0.0), "scroll valuator ignored");
        assert_eq!(raw_deltas(&[0b1], &[]), (0.0, 0.0), "no values");
    }
}
