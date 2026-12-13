//! Plain X11 (Xorg, GNOME or any other window manager on X11): Extend makes the phone a screen of
//! its own with RandR, and captures that part of the X screen with GStreamer's `ximagesrc`.
//!
//! X has no virtual outputs of its own, so the screen is a real RandR output that is switched on
//! with a custom mode (`RRCreateMode` + `RRAddOutputMode` + `RRSetCrtcConfig`), the way
//! `xrandr --newmode` / `--addmode` / `--output --mode` would do it:
//!
//! 1. the output the user named with `--output NAME`;
//! 2. else a `VIRTUAL*` output (dummy-driver or vkms style);
//! 3. else a spare connector that is not the laptop panel (HDMI, DP, …), connected ones first:
//!    forced on, which the modesetting driver accepts for many connectors even when nothing is
//!    plugged in (an HDMI dummy plug always works).
//!
//! The mode is CVT reduced blanking at 60 Hz (the timing `cvt -r` computes). The X screen is grown
//! to hold the new screen beside the primary one (`desktop::Placement` decides the side). When the
//! new screen lies left of or above the old origin, every other active CRTC is moved by the same
//! amount, because RandR origins can't be negative; those CRTCs are put back on teardown.
//!
//! Teardown (Drop, also after a failed start or a panic): the new CRTC is switched off, the moved
//! CRTCs get their old positions back, the screen size is restored, and the mode is removed from
//! the output again. Only what this module changed is touched: the laptop panel is left alone
//! unless the phone sits on its left or top side.
//!
//! A SIGKILL skips Drop. The screen then stays; undo it with the commands the log printed when it
//! was added (`xrandr --output NAME --off`, `xrandr --delmode NAME SC-WxH`, `xrandr --rmmode
//! SC-WxH`, `xrandr --fb ORIGxORIG`).
//!
//! Limits: X has no per-output scale, so `scale` is ignored (the screen is `width`x`height`
//! pixels, shown 1:1 on the phone); the width is rounded up to a multiple of 8 (CVT). Mutter/KWin
//! on X11 may re-apply their own monitor layout when RandR changes; see docs/usage.md.

use anyhow::{Context, Result, bail};
use x11rb::connection::Connection as _;
use x11rb::protocol::randr::{self, ModeFlag, Rotation, SetConfig};
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

use super::{Backend, Mode};
use crate::desktop::Placement;
use crate::input::Route;

/// The refresh rate of the phone's screen (CVT reduced blanking is computed for it).
const HZ: f64 = 60.0;

// ---------------------------------------------------------------------------------------------
// Pure logic (unit-tested)
// ---------------------------------------------------------------------------------------------

/// A video timing in RandR terms: pixel clock in kHz, then the usual display/sync/total lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub clock_khz: u32,
    pub hdisp: u32,
    pub hsync_start: u32,
    pub hsync_end: u32,
    pub htotal: u32,
    pub vdisp: u32,
    pub vsync_start: u32,
    pub vsync_end: u32,
    pub vtotal: u32,
}

/// CVT 1.1 reduced-blanking timing for `w`x`h` at `hz`. The width is rounded up to a multiple of 8
/// (a CVT rule). For 1920x1080 at 60 Hz it gives the same numbers as `cvt -r 1920 1080 60`:
/// 138.50 MHz, htotal 2080, vtotal 1111, sync 1968-2000 and 1083-1088.
pub fn cvt_rb(w: u32, h: u32, hz: f64) -> Timing {
    const RB_MIN_VBLANK_US: f64 = 460.0;
    const H_BLANK: u32 = 160;
    const H_SYNC: u32 = 32;
    const H_FRONT: u32 = 48;
    const V_FRONT: u32 = 3;
    const V_SYNC: u32 = 5;
    const V_MIN_BACK: u32 = 6;

    let hdisp = w.div_ceil(8) * 8;
    let h_period_us = (1e6 / hz - RB_MIN_VBLANK_US) / f64::from(h);
    let vbi = ((RB_MIN_VBLANK_US / h_period_us).floor() as u32 + 1).max(V_FRONT + V_SYNC + V_MIN_BACK);
    let htotal = hdisp + H_BLANK;
    let vtotal = h + vbi;
    // The pixel clock is rounded down to 0.25 MHz steps, as CVT does.
    let mhz = (f64::from(htotal) / h_period_us * 4.0).floor() / 4.0;
    let hsync_start = hdisp + H_FRONT;
    let vsync_start = h + V_FRONT;
    Timing {
        clock_khz: (mhz * 1000.0).round() as u32,
        hdisp,
        hsync_start,
        hsync_end: hsync_start + H_SYNC,
        htotal,
        vdisp: h,
        vsync_start,
        vsync_end: vsync_start + V_SYNC,
        vtotal,
    }
}

/// A RandR output as far as choosing one for Extend is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    pub connected: bool,
    /// Already driving a CRTC: a screen in use, never taken over.
    pub in_use: bool,
    /// Has a CRTC that could drive it right now.
    pub can_drive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    Named,
    Virtual,
    Spare,
}

/// Outputs to try, in order, as indexes into `ports` with the strategy that picked each.
pub fn candidates(ports: &[Port], wanted: Option<&str>) -> Result<Vec<(Strategy, usize)>> {
    let names = || ports.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
    if let Some(name) = wanted {
        let Some(i) = ports.iter().position(|p| p.name == name) else {
            bail!("there is no output named {name} (the X server has: {})", names());
        };
        if ports[i].in_use {
            bail!("{name} is already on; switch it off (xrandr --output {name} --off) or choose another output");
        }
        if !ports[i].can_drive {
            bail!("{name} has no free CRTC to drive it");
        }
        return Ok(vec![(Strategy::Named, i)]);
    }
    let free = |p: &Port| !p.in_use && p.can_drive;
    let mut out: Vec<(Strategy, usize)> = ports
        .iter()
        .enumerate()
        .filter(|(_, p)| free(p) && p.name.to_ascii_uppercase().starts_with("VIRTUAL"))
        .map(|(i, _)| (Strategy::Virtual, i))
        .collect();
    // Connected spares first: a monitor that is plugged in is more likely to show the picture.
    let spare = |connected: bool| {
        ports
            .iter()
            .enumerate()
            .filter(move |(_, p)| free(p) && p.connected == connected && !is_internal(&p.name) && !p.name.to_ascii_uppercase().starts_with("VIRTUAL"))
            .map(|(i, _)| (Strategy::Spare, i))
    };
    out.extend(spare(true));
    out.extend(spare(false));
    if out.is_empty() {
        bail!(
            "no output is free for the phone's screen (outputs: {}). Plug in an HDMI dummy plug, or a \
             spare monitor, and choose it with --output NAME; `xrandr` shows the outputs and their status",
            names()
        );
    }
    Ok(out)
}

/// The laptop panel is never taken for the phone.
pub fn is_internal(name: &str) -> bool {
    ["eDP", "LVDS", "DSI"].iter().any(|p| name.starts_with(p))
}

/// Where the new screen goes, and what else has to move so that every origin is >= 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// The new screen's top-left corner, after `shift`.
    pub at: (i32, i32),
    /// How far every other active screen moves (and the new one was pushed).
    pub shift: (i32, i32),
    /// Size of the X screen that holds everything.
    pub bbox: (u32, u32),
}

/// `primary`, `others` (active screens other than the primary, root px), `size` of the new screen.
pub fn plan_layout(
    primary: (i32, i32, u32, u32),
    others: &[(i32, i32, u32, u32)],
    size: (u32, u32),
    placement: &Placement,
) -> Layout {
    let (mut x, mut y) = placement.position(primary, size, others);
    let (mut min_x, mut min_y) = (x.min(primary.0), y.min(primary.1));
    for r in others {
        min_x = min_x.min(r.0);
        min_y = min_y.min(r.1);
    }
    let shift = ((-min_x).max(0), (-min_y).max(0));
    x += shift.0;
    y += shift.1;
    // Everything active after the move: the others and the primary shifted, plus the new screen.
    let moved = others.iter().copied().chain(std::iter::once(primary)).map(|r| (r.0 + shift.0, r.1 + shift.1, r.2, r.3));
    let (mut bw, mut bh) = (0i64, 0i64);
    for r in moved.chain(std::iter::once((x, y, size.0, size.1))) {
        bw = bw.max(i64::from(r.0) + i64::from(r.2));
        bh = bh.max(i64::from(r.1) + i64::from(r.3));
    }
    Layout { at: (x, y), shift, bbox: (bw as u32, bh as u32) }
}

/// The X screen name for a mode we add (`SC-1920x1080`); also what the undo commands use.
pub fn mode_name(w: u32, h: u32) -> String {
    format!("SC-{w}x{h}")
}

// ---------------------------------------------------------------------------------------------
// RandR state
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct CrtcInfo {
    id: randr::Crtc,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    mode: randr::Mode,
    rotation: Rotation,
    outputs: Vec<randr::Output>,
}

#[derive(Debug, Clone)]
struct OutputInfo {
    id: randr::Output,
    name: String,
    connected: bool,
    crtc: randr::Crtc,
    possible: Vec<randr::Crtc>,
}

/// The state of the X screen at one moment (RandR config timestamps change with every change).
struct Snapshot {
    root_size: (u16, u16),
    root_mm: (u32, u32),
    max_size: (u16, u16),
    crtcs: Vec<CrtcInfo>,
    outputs: Vec<OutputInfo>,
    primary: Option<randr::Output>,
}

fn snapshot(conn: &RustConnection, root: xproto::Window) -> Result<Snapshot> {
    let res = randr::get_screen_resources_current(conn, root)?.reply().context("RandR: screen resources")?;
    let ts = res.config_timestamp;
    let mut crtcs = Vec::new();
    for &c in &res.crtcs {
        let i = randr::get_crtc_info(conn, c, ts)?.reply().context("RandR: CRTC info")?;
        crtcs.push(CrtcInfo {
            id: c,
            x: i32::from(i.x),
            y: i32::from(i.y),
            w: u32::from(i.width),
            h: u32::from(i.height),
            mode: i.mode,
            rotation: i.rotation,
            outputs: i.outputs,
        });
    }
    let mut outputs = Vec::new();
    for &o in &res.outputs {
        let i = randr::get_output_info(conn, o, ts)?.reply().context("RandR: output info")?;
        outputs.push(OutputInfo {
            id: o,
            name: String::from_utf8_lossy(&i.name).into_owned(),
            connected: i.connection == randr::Connection::CONNECTED,
            crtc: i.crtc,
            possible: i.crtcs,
        });
    }
    let range = randr::get_screen_size_range(conn, root)?.reply().context("RandR: screen size range")?;
    let primary = randr::get_output_primary(conn, root)?.reply().ok().map(|p| p.output).filter(|&o| o != 0);
    // The live size: the connection's setup block keeps the size from connect time.
    let geo = conn.get_geometry(root)?.reply().context("X: root geometry")?;
    let screen = conn.setup().roots.iter().find(|s| s.root == root).context("X: root window")?;
    Ok(Snapshot {
        root_size: (geo.width, geo.height),
        root_mm: (u32::from(screen.width_in_millimeters), u32::from(screen.height_in_millimeters)),
        max_size: (range.max_width, range.max_height),
        crtcs,
        outputs,
        primary,
    })
}

impl Snapshot {
    fn crtc(&self, id: randr::Crtc) -> Option<&CrtcInfo> {
        self.crtcs.iter().find(|c| c.id == id)
    }

    fn active(&self) -> impl Iterator<Item = &CrtcInfo> {
        self.crtcs.iter().filter(|c| c.mode != 0)
    }

    /// A CRTC that can drive `o` now: listed as possible for it and off.
    fn free_crtc(&self, o: &OutputInfo) -> Option<randr::Crtc> {
        o.possible.iter().copied().find(|&c| self.crtc(c).is_some_and(|i| i.mode == 0 && i.outputs.is_empty()))
    }

    fn ports(&self) -> Vec<Port> {
        self.outputs
            .iter()
            .map(|o| Port {
                name: o.name.clone(),
                connected: o.connected,
                in_use: self.crtc(o.crtc).is_some_and(|c| c.mode != 0),
                can_drive: self.free_crtc(o).is_some(),
            })
            .collect()
    }

    /// The screen the phone goes beside: the primary output's CRTC if it is on, else the active
    /// CRTC at the origin, else the first active one.
    fn primary_crtc(&self) -> Option<&CrtcInfo> {
        let by_output = self.primary.and_then(|p| self.outputs.iter().find(|o| o.id == p)).and_then(|o| self.crtc(o.crtc));
        by_output
            .filter(|c| c.mode != 0)
            .or_else(|| self.active().find(|c| (c.x, c.y) == (0, 0)))
            .or_else(|| self.active().next())
    }
}

/// What has been changed for one Extend screen, so it can be put back exactly.
#[derive(Debug, Default, Clone)]
struct Undo {
    /// The mode added to the output (output, mode).
    mode: Option<(randr::Output, randr::Mode)>,
    /// The new CRTC, switched off again.
    crtc_on: Option<randr::Crtc>,
    /// Active CRTCs moved to make room: their old configuration.
    moved: Vec<CrtcInfo>,
    /// The X screen size before (w, h, mm w, mm h).
    screen: Option<(u16, u16, u32, u32)>,
}

/// One Extend screen that is on.
struct Applied {
    output_name: String,
    mode_name: String,
    geometry: (i32, i32, u32, u32),
    /// The placement it was laid out with (a changed file moves it).
    placement: Placement,
    undo: Undo,
}

fn config_timestamp(conn: &RustConnection, root: xproto::Window) -> Result<u32> {
    Ok(randr::get_screen_resources_current(conn, root)?.reply().context("RandR: screen resources")?.config_timestamp)
}

fn set_crtc(conn: &RustConnection, root: xproto::Window, c: &CrtcInfo, x: i32, y: i32, mode: randr::Mode, outputs: &[randr::Output]) -> Result<()> {
    let ts = config_timestamp(conn, root)?;
    let x16 = i16::try_from(x).context("CRTC x out of range")?;
    let y16 = i16::try_from(y).context("CRTC y out of range")?;
    let r = randr::set_crtc_config(conn, c.id, 0, ts, x16, y16, mode, c.rotation, outputs)?.reply().context("RandR: set CRTC")?;
    if r.status != SetConfig::SUCCESS {
        bail!("the X server refused CRTC {} ({:?})", c.id, r.status);
    }
    Ok(())
}

fn set_screen_size(conn: &RustConnection, root: xproto::Window, w: u16, h: u16, mm: (u32, u32)) -> Result<()> {
    randr::set_screen_size(conn, root, w, h, mm.0, mm.1)?.check().context("RandR: set screen size")?;
    Ok(())
}

/// Puts the X screen back the way `u` found it. Every step is attempted; the first error is returned.
fn undo(conn: &RustConnection, root: xproto::Window, u: &Undo, snap: &Snapshot) -> Result<()> {
    let mut first: Option<anyhow::Error> = None;
    let mut keep = |r: Result<()>| {
        if let Err(e) = r {
            first.get_or_insert(e);
        }
    };
    if let Some(info) = u.crtc_on.and_then(|c| snap.crtc(c)) {
        keep(set_crtc(conn, root, info, 0, 0, 0, &[]));
    }
    for m in &u.moved {
        keep(set_crtc(conn, root, m, m.x, m.y, m.mode, &m.outputs));
    }
    if let Some((w, h, mw, mh)) = u.screen {
        keep(set_screen_size(conn, root, w, h, (mw, mh)));
    }
    if let Some((o, m)) = u.mode {
        keep(randr::delete_output_mode(conn, o, m).map_err(anyhow::Error::from).and_then(|c| c.check().map_err(anyhow::Error::from)));
        keep(randr::destroy_mode(conn, m).map_err(anyhow::Error::from).and_then(|c| c.check().map_err(anyhow::Error::from)));
    }
    match first {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

// ---------------------------------------------------------------------------------------------
// The capture
// ---------------------------------------------------------------------------------------------

pub struct X11Capture {
    conn: RustConnection,
    root: xproto::Window,
    /// Stream size in pixels (the mode).
    size: (u32, u32),
    applied: Option<Applied>,
}

pub fn start(mode: &Mode) -> Result<X11Capture> {
    let Mode::Extend { width, height, output, scale } = mode else {
        bail!("the X11 backend only makes Extend screens");
    };
    if scale.is_some_and(|s| (s - 1.0).abs() > 1e-6) {
        eprintln!("[x11] scale {scale:?} is ignored: X11 has no per-output scale; the screen is {width}x{height} pixels");
    }
    let (conn, screen) = RustConnection::connect(None).context("connect to the X server ($DISPLAY)")?;
    let root = conn.setup().roots[screen].root;
    let ver = randr::query_version(&conn, 1, 2)?.reply().context("RandR: query version")?;
    if (ver.major_version, ver.minor_version) < (1, 2) {
        bail!("the X server's RandR is {}.{}; Extend needs 1.2", ver.major_version, ver.minor_version);
    }
    let mut cap = X11Capture { conn, root, size: (0, 0), applied: None };
    cap.enable((*width, *height), output.as_deref())?;
    Ok(cap)
}

impl X11Capture {
    /// Adds the screen: tries each candidate output until one takes the mode.
    fn enable(&mut self, want: (u32, u32), only: Option<&str>) -> Result<()> {
        let snap = snapshot(&self.conn, self.root)?;
        let ports = snap.ports();
        let plan = candidates(&ports, only)?;
        let mut tried = Vec::new();
        for (strategy, idx) in plan {
            let name = ports[idx].name.clone();
            match self.try_enable(&snap, idx, want, strategy) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    eprintln!("[x11] {name} ({strategy:?}): {e:#}");
                    tried.push(format!("{name}: {e:#}"));
                }
            }
        }
        bail!("could not add a screen for the phone: {}", tried.join("; "))
    }

    fn try_enable(&mut self, snap: &Snapshot, idx: usize, want: (u32, u32), strategy: Strategy) -> Result<()> {
        let conn = &self.conn;
        let root = self.root;
        let out = &snap.outputs[idx];
        let crtc_id = snap.free_crtc(out).context("no free CRTC")?;
        let primary = snap.primary_crtc().context("no active screen to place the phone beside")?;
        let placement = Placement::current();
        let primary_rect = (primary.x, primary.y, primary.w, primary.h);
        let others: Vec<_> = snap
            .active()
            .filter(|c| c.id != primary.id)
            .map(|c| (c.x, c.y, c.w, c.h))
            .collect();
        let size = (want.0.div_ceil(8) * 8, want.1);
        let t = cvt_rb(size.0, size.1, HZ);
        let layout = plan_layout(primary_rect, &others, (t.hdisp, t.vdisp), &placement);
        if layout.bbox.0 > u32::from(snap.max_size.0) || layout.bbox.1 > u32::from(snap.max_size.1) {
            bail!("the X screen would be {}x{}, larger than the server allows ({}x{})", layout.bbox.0, layout.bbox.1, snap.max_size.0, snap.max_size.1);
        }
        if layout.bbox.0 > 0xffff || layout.bbox.1 > 0xffff {
            bail!("the X screen would be too large");
        }
        let name = mode_name(t.hdisp, t.vdisp);
        let info = randr::ModeInfo {
            id: 0,
            width: t.hdisp as u16,
            height: t.vdisp as u16,
            dot_clock: t.clock_khz * 1000,
            hsync_start: t.hsync_start as u16,
            hsync_end: t.hsync_end as u16,
            htotal: t.htotal as u16,
            hskew: 0,
            vsync_start: t.vsync_start as u16,
            vsync_end: t.vsync_end as u16,
            vtotal: t.vtotal as u16,
            name_len: name.len() as u16,
            mode_flags: ModeFlag::HSYNC_POSITIVE | ModeFlag::VSYNC_NEGATIVE,
        };
        let mode = randr::create_mode(conn, root, info, name.as_bytes())?.reply().context("RandR: create mode")?.mode;
        let mut changes = Undo { mode: Some((out.id, mode)), ..Undo::default() };
        let result = (|| -> Result<()> {
            randr::add_output_mode(conn, out.id, mode)?.check().context("RandR: add mode to output")?;
            changes.screen = Some((snap.root_size.0, snap.root_size.1, snap.root_mm.0, snap.root_mm.1));
            // Physical size scales with the pixels, so the panel's DPI stays what it was.
            let mm = |px: u32, orig_px: u16, orig_mm: u32| {
                if orig_px == 0 { 0 } else { (u64::from(px) * u64::from(orig_mm) / u64::from(orig_px)) as u32 }
            };
            let (bw, bh) = layout.bbox;
            let mm_new = (mm(bw, snap.root_size.0, snap.root_mm.0), mm(bh, snap.root_size.1, snap.root_mm.1));
            set_screen_size(conn, root, bw as u16, bh as u16, mm_new)?;
            // Origins can't be negative: move the active screens by the shift (undo puts them back).
            let (dx, dy) = layout.shift;
            if (dx, dy) != (0, 0) {
                for c in snap.active() {
                    changes.moved.push(c.clone());
                    set_crtc(conn, root, c, c.x + dx, c.y + dy, c.mode, &c.outputs)?;
                }
            }
            changes.crtc_on = Some(crtc_id);
            let new_crtc = snap.crtc(crtc_id).context("CRTC vanished")?;
            set_crtc(conn, root, new_crtc, layout.at.0, layout.at.1, mode, &[out.id])?;
            Ok(())
        })();
        if let Err(e) = result {
            // Put back whatever was changed before the failure, then report it.
            let snap_now = snapshot(conn, root)?;
            if let Err(u) = undo(conn, root, &changes, &snap_now) {
                eprintln!("[x11] rollback after a failed attempt: {u:#}");
            }
            return Err(e);
        }
        let (ox, oy) = layout.at;
        let geometry = (ox, oy, t.hdisp, t.vdisp);
        self.size = (t.hdisp, t.vdisp);
        let orig = snap.root_size;
        eprintln!(
            "[x11] extend on {} ({strategy:?}): CRTC {crtc_id}, mode {name} {}x{} at {HZ} Hz (CVT-RB {} kHz, htotal {}, vtotal {}), \
             at {ox},{oy}; X screen {}x{} -> {}x{}, placement {placement:?}",
            out.name, t.hdisp, t.vdisp, t.clock_khz, t.htotal, t.vtotal, orig.0, orig.1, layout.bbox.0, layout.bbox.1,
        );
        eprintln!(
            "[x11] if the screen stays after a crash, undo by hand: xrandr --output {out} --off; xrandr --delmode {out} {name}; \
             xrandr --rmmode {name}; xrandr --fb {}x{}{}",
            orig.0,
            orig.1,
            if layout.shift != (0, 0) { "; and move the other screens back with xrandr --output NAME --pos XxY" } else { "" },
            out = out.name,
        );
        self.applied = Some(Applied {
            output_name: out.name.clone(),
            mode_name: name,
            geometry,
            placement,
            undo: changes,
        });
        Ok(())
    }

    /// Takes the screen away again; on failure the screen stays owned by this capture.
    fn remove(&mut self) -> Result<()> {
        let Some(a) = self.applied.take() else { return Ok(()) };
        let snap = snapshot(&self.conn, self.root)?;
        match undo(&self.conn, self.root, &a.undo, &snap) {
            Ok(()) => {
                eprintln!("[x11] {} is off again; mode {} removed; the desktop layout is back", a.output_name, a.mode_name);
                Ok(())
            }
            Err(e) => {
                self.applied = Some(a);
                Err(e)
            }
        }
    }
}

impl Drop for X11Capture {
    fn drop(&mut self) {
        if let Err(e) = self.remove() {
            eprintln!("[x11] could not remove the phone's screen: {e:#} (see the undo commands logged at start)");
        }
    }
}

impl Backend for X11Capture {
    fn source_description(&self) -> String {
        let (x, y, w, h) = self.geometry();
        format!(
            "ximagesrc startx={x} starty={y} endx={} endy={} use-damage=false show-pointer=true ! video/x-raw,framerate=30/1 ! videoconvert",
            x + w as i32 - 1,
            y + h as i32 - 1
        )
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn geometry(&self) -> (i32, i32, u32, u32) {
        self.applied.as_ref().map(|a| a.geometry).unwrap_or((0, 0, self.size.0, self.size.1))
    }

    fn output_name(&self) -> String {
        self.applied.as_ref().map(|a| a.output_name.clone()).unwrap_or_default()
    }

    fn is_extend(&self) -> bool {
        self.applied.is_some()
    }

    fn route(&self) -> Route {
        Route::X11
    }

    /// Re-adds the screen at the new size, beside the primary, at the same connector. The X screen
    /// keeps its windows (X does not move them); the screen is off for a moment.
    fn reconfigure_extend(&mut self, width: u32, height: u32) -> Result<()> {
        let Some(a) = self.applied.as_ref() else { bail!("the phone's screen is not on") };
        let only = a.output_name.clone();
        self.remove()?;
        self.enable((width, height), Some(&only))
    }

    fn reposition(&mut self) -> Result<bool> {
        let Some(a) = self.applied.as_ref() else { return Ok(false) };
        if Placement::current() == a.placement {
            return Ok(false);
        }
        let (only, size) = (a.output_name.clone(), self.size);
        self.remove()?;
        self.enable(size, Some(&only))?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Edge;

    fn port(name: &str, connected: bool, in_use: bool) -> Port {
        Port { name: name.into(), connected, in_use, can_drive: true }
    }

    #[test]
    fn cvt_rb_matches_cvt_for_1080p() {
        let t = cvt_rb(1920, 1080, 60.0);
        assert_eq!(
            t,
            Timing { clock_khz: 138_500, hdisp: 1920, hsync_start: 1968, hsync_end: 2000, htotal: 2080, vdisp: 1080, vsync_start: 1083, vsync_end: 1088, vtotal: 1111 }
        );
    }

    #[test]
    fn cvt_rb_rounds_width_to_eight_and_keeps_sync_order() {
        let t = cvt_rb(1221, 2712, 60.0);
        assert_eq!(t.hdisp, 1224);
        assert!(t.hsync_start < t.hsync_end && t.hsync_end < t.htotal);
        assert!(t.vdisp < t.vsync_start && t.vsync_start < t.vsync_end && t.vsync_end < t.vtotal);
        // htotal 1384 over a ~6 us line: about 231.5 MHz.
        assert!((225_000..240_000).contains(&t.clock_khz), "{}", t.clock_khz);
        // The refresh the timing really gives is within 1 % of the asked 60 Hz.
        let hz = f64::from(t.clock_khz) * 1000.0 / (f64::from(t.htotal) * f64::from(t.vtotal));
        assert!((hz - 60.0).abs() < 0.6, "{hz}");
    }

    #[test]
    fn candidates_prefer_named_then_virtual_then_connected_spares() {
        let ports = vec![
            port("eDP-1", true, true),
            port("HDMI-1", false, false),
            port("DP-2", true, false),
            port("VIRTUAL1", false, false),
        ];
        let c = candidates(&ports, None).unwrap();
        assert_eq!(c, vec![(Strategy::Virtual, 3), (Strategy::Spare, 2), (Strategy::Spare, 1)]);
        assert_eq!(candidates(&ports, Some("HDMI-1")).unwrap(), vec![(Strategy::Named, 1)]);
    }

    #[test]
    fn candidates_never_take_the_panel_or_a_lit_screen() {
        let ports = vec![port("eDP-1", true, false), port("HDMI-1", true, true)];
        let err = candidates(&ports, None).unwrap_err().to_string();
        assert!(err.contains("HDMI dummy plug"), "{err}");
        assert!(candidates(&ports, Some("HDMI-1")).unwrap_err().to_string().contains("already on"));
        assert!(candidates(&ports, Some("DP-9")).unwrap_err().to_string().contains("no output named DP-9"));
    }

    #[test]
    fn layout_right_keeps_primary_and_grows_screen() {
        let p = Placement::default(); // right, centred on the whole edge
        let l = plan_layout((0, 0, 1920, 1080), &[], (2712, 1220), &p);
        assert_eq!(l.shift, (0, 70));
        assert_eq!(l.at, (1920, 0));
        // The primary moves down 70 px to make room; the phone's 1220 px screen sets the height.
        assert_eq!(l.bbox, (4632, 1220));
    }

    #[test]
    fn layout_left_moves_everything_right_so_origins_stay_positive() {
        let p = Placement { edge: Edge::Left, start: 0.0, end: 1.0 };
        let l = plan_layout((0, 0, 1920, 1080), &[], (1220, 2712), &p);
        assert!(l.shift.0 >= 1220, "{l:?}");
        assert_eq!(l.at.0, 0, "the phone is the leftmost screen");
        assert!(l.bbox.0 >= 1920 + 1220);
    }

    #[test]
    fn layout_places_beside_a_second_screen() {
        let p = Placement { edge: Edge::Right, start: 0.0, end: 1.0 };
        let others = [(1920, 0, 1920, 1080)];
        let l = plan_layout((0, 0, 1920, 1080), &others, (1000, 800), &p);
        // Right of the primary is taken by the second screen: the phone goes past it.
        assert_eq!(l.at.0, 3840);
        assert_eq!(l.shift, (0, 0));
    }

    #[test]
    fn mode_name_is_stable() {
        assert_eq!(mode_name(2712, 1220), "SC-2712x1220");
    }

    /// Live, against a throwaway X server with RandR and a spare output (Xvfb, Xorg dummy). Never
    /// point it at a real session: it switches an output on and off.
    /// DISPLAY=:99 cargo test --release -p smartconnect-display x11_extend_roundtrip -- --ignored --nocapture
    #[test]
    #[ignore]
    fn x11_extend_roundtrip() {
        let (conn, screen) = RustConnection::connect(None).unwrap();
        let root = conn.setup().roots[screen].root;
        let before = snapshot(&conn, root).unwrap();
        let cap = start(&Mode::Extend { width: 800, height: 600, output: None, scale: None }).expect("start the X11 extend screen");
        let (x, y, w, h) = cap.geometry();
        eprintln!("screen {} at {x},{y} {w}x{h}; source: {}", cap.output_name(), cap.source_description());
        assert_eq!((w, h), (800, 600));
        let during = snapshot(&conn, root).unwrap();
        assert_eq!(during.active().count(), before.active().count() + 1, "one more active screen while the phone has its screen");
        assert!(i64::from(during.root_size.0) >= i64::from(x) + i64::from(w), "the X screen covers the new screen");
        drop(cap);
        let after = snapshot(&conn, root).unwrap();
        assert_eq!(after.root_size, before.root_size, "the X screen size is back");
        assert_eq!(after.active().count(), before.active().count(), "no screen left on");
        assert_eq!(
            after.outputs.iter().map(|o| o.id).collect::<Vec<_>>(),
            before.outputs.iter().map(|o| o.id).collect::<Vec<_>>()
        );
    }
}
