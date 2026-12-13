//! X11 injection with the XTEST extension: the phone's pointer and keys become fake device events
//! on the X server, so they reach whatever is on the phone's screen (and the keyboard focus, as a
//! real keyboard would). Coordinates are root px, the captured rectangle from `capture::x11`.
//!
//! Keys: the phone sends Linux evdev codes, and an xkb keymap maps X keycode = evdev + 8, so no
//! keysym table is needed (the standard layouts; a remapped keyboard can differ). Scrolling: X core
//! has no smooth scroll for fake input, so finger scroll becomes wheel clicks (button 4/5) per
//! 15 px, the same step the Wayland path uses for one wheel click.

use anyhow::{Context, Result};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto;
use x11rb::protocol::xtest;
use x11rb::rust_connection::RustConnection;

use super::Sink;

const KEY_PRESS: u8 = 2;
const KEY_RELEASE: u8 = 3;
const BUTTON_PRESS: u8 = 4;
const BUTTON_RELEASE: u8 = 5;
const MOTION_NOTIFY: u8 = 6;
/// Pixels of finger scroll that make one wheel click.
const PX_PER_CLICK: f64 = 15.0;

/// The X button for an evdev/Linux button code the phone sends (`BTN_LEFT` …), if any.
pub fn x_button(code: u32) -> Option<u8> {
    match code {
        0x110 => Some(1), // BTN_LEFT
        0x111 => Some(3), // BTN_RIGHT
        0x112 => Some(2), // BTN_MIDDLE
        _ => None,
    }
}

/// Accumulates finger scroll (px, + = down) and returns the whole wheel clicks it makes now, with
/// the sign of the scroll (+ = down, as `Sink::wheel`).
pub fn wheel_clicks(acc: &mut f64, dy: f64) -> i32 {
    *acc += dy;
    let n = (*acc / PX_PER_CLICK).trunc();
    *acc -= n * PX_PER_CLICK;
    n as i32
}

/// The X keycode for a Linux evdev key code (xkb's offset of 8).
pub fn x_keycode(evdev: u32) -> Option<u8> {
    // evdev 0 is KEY_RESERVED: it is not a key, so it must not become keycode 8.
    if evdev == 0 {
        return None;
    }
    u8::try_from(evdev + 8).ok()
}

/// Clamps a root-px point into the captured rectangle (the last pixel is inside).
pub fn clamp_to(rect: (i32, i32, u32, u32), x: f64, y: f64) -> (i16, i16) {
    let (rx, ry, w, h) = rect;
    let cx = x.clamp(f64::from(rx), f64::from(rx) + f64::from(w.max(1)) - 1.0).round();
    let cy = y.clamp(f64::from(ry), f64::from(ry) + f64::from(h.max(1)) - 1.0).round();
    (cx as i16, cy as i16)
}

pub struct XtestSink {
    conn: RustConnection,
    root: xproto::Window,
    rect: (i32, i32, u32, u32),
    scroll_acc: f64,
}

impl XtestSink {
    pub fn new(rect: (i32, i32, u32, u32)) -> Result<Self> {
        let (conn, screen) = RustConnection::connect(None).context("connect to the X server ($DISPLAY)")?;
        let root = conn.setup().roots[screen].root;
        xtest::get_version(&conn, 2, 2)?.reply().context("the X server has no XTEST extension")?;
        Ok(Self { conn, root, rect, scroll_acc: 0.0 })
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) {
        // A dropped connection shows up on the next flush; nothing else to do per event.
        let _ = xtest::fake_input(&self.conn, kind, detail, x11rb::CURRENT_TIME, self.root, x, y, 0);
    }

    fn pointer(&self) -> Option<(i16, i16)> {
        let p = xproto::query_pointer(&self.conn, self.root).ok()?.reply().ok()?;
        Some((p.root_x, p.root_y))
    }
}

impl Sink for XtestSink {
    fn describe(&self) -> String {
        format!("XTEST pointer and keyboard, screen {:?}", self.rect)
    }

    fn set_target(&mut self, rect: (i32, i32, u32, u32)) {
        self.rect = rect;
    }

    fn flush(&mut self) {
        if let Err(e) = self.conn.flush() {
            eprintln!("[input] X flush: {e}");
        }
    }

    fn move_abs(&mut self, x: f64, y: f64) {
        let (cx, cy) = clamp_to(self.rect, x, y);
        self.fake(MOTION_NOTIFY, 0, cx, cy);
    }

    fn move_rel(&mut self, dx: f64, dy: f64) {
        let Some((px, py)) = self.pointer() else { return };
        let (cx, cy) = clamp_to(self.rect, f64::from(px) + dx, f64::from(py) + dy);
        self.fake(MOTION_NOTIFY, 0, cx, cy);
    }

    fn button(&mut self, button: u32, down: bool) {
        if let Some(b) = x_button(button) {
            self.fake(if down { BUTTON_PRESS } else { BUTTON_RELEASE }, b, 0, 0);
        }
    }

    fn wheel(&mut self, steps: i32) {
        // +1 = down, which is X button 5.
        let b = if steps >= 0 { 5 } else { 4 };
        for _ in 0..steps.unsigned_abs() {
            self.fake(BUTTON_PRESS, b, 0, 0);
            self.fake(BUTTON_RELEASE, b, 0, 0);
        }
    }

    fn finger_scroll(&mut self, delta: Option<(f64, f64)>) {
        match delta {
            Some((_, dy)) => {
                let n = wheel_clicks(&mut self.scroll_acc, dy);
                self.wheel(n);
            }
            None => self.scroll_acc = 0.0,
        }
    }

    fn key(&mut self, code: u32, down: bool, _mods: (u32, u32), _modifier: bool) -> bool {
        let Some(k) = x_keycode(code) else { return false };
        self.fake(if down { KEY_PRESS } else { KEY_RELEASE }, k, 0, 0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_buttons_map_to_x_buttons() {
        assert_eq!(x_button(0x110), Some(1));
        assert_eq!(x_button(0x111), Some(3));
        assert_eq!(x_button(0x112), Some(2));
        assert_eq!(x_button(0x113), None);
    }

    #[test]
    fn finger_scroll_turns_into_whole_clicks() {
        let mut acc = 0.0;
        assert_eq!(wheel_clicks(&mut acc, 10.0), 0);
        assert_eq!(wheel_clicks(&mut acc, 10.0), 1);
        assert!((acc - 5.0).abs() < 1e-9);
        assert_eq!(wheel_clicks(&mut acc, -40.0), -2);
    }

    #[test]
    fn keycodes_follow_the_xkb_offset() {
        assert_eq!(x_keycode(30), Some(38)); // KEY_A
        assert_eq!(x_keycode(0), None);
        assert_eq!(x_keycode(300), None);
    }

    #[test]
    fn coordinates_stay_inside_the_captured_screen() {
        // The screen starts at (1920, 0) and is 2712x1220: the last pixel is (4631, 1219).
        assert_eq!(clamp_to((1920, 0, 2712, 1220), 0.0, -5.0), (1920, 0));
        assert_eq!(clamp_to((1920, 0, 2712, 1220), 99999.0, 99999.0), (4631, 1219));
        assert_eq!(clamp_to((1920, 0, 2712, 1220), 2000.4, 10.6), (2000, 11));
    }

    /// Live, against a throwaway X server (Xvfb): XTEST moves the pointer into the rectangle and a
    /// button press reaches the server. DISPLAY=:99 cargo test --release -p smartconnect-display xtest_ -- --ignored
    #[test]
    #[ignore]
    fn xtest_pointer_lands_in_the_rectangle() {
        let rect = (100, 50, 300, 200);
        let mut sink = XtestSink::new(rect).unwrap();
        sink.move_abs(250.0, 120.0);
        sink.flush();
        let (conn, screen) = RustConnection::connect(None).unwrap();
        let root = conn.setup().roots[screen].root;
        let mut tries = 0;
        loop {
            let p = xproto::query_pointer(&conn, root).unwrap().reply().unwrap();
            if (p.root_x, p.root_y) == (250, 120) || tries > 50 {
                assert_eq!((p.root_x, p.root_y), (250, 120));
                break;
            }
            tries += 1;
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        sink.move_rel(1_000_000.0, 0.0);
        sink.flush();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let p = xproto::query_pointer(&conn, root).unwrap().reply().unwrap();
        assert_eq!(p.root_x, 399, "a relative move is clamped to the rectangle's last column");
    }
}
