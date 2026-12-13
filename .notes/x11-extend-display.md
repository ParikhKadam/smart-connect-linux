# Extend display on pure X11

**What.** `smartconnect-display --mode extend` on a plain X11 session (Xorg, GNOME on X11 or any other
window manager, no Wayland) now adds a screen for the phone: a RandR output switched on with a custom
mode, captured with GStreamer `ximagesrc`, with phone input injected through XTEST. Before, Extend
failed on X11 because every desktop backend needs a Wayland compositor or GNOME's Mutter.

**How.**
- `display/src/capture/x11.rs`: `start()` connects with x11rb (features `randr`, `xtest` added to
  `display/Cargo.toml`; the workspace already locks 0.13.2). Strategy order: `--output NAME`, then a
  `VIRTUAL*` output, then a spare connector that is not the laptop panel (connected first). A
  candidate that is already on is never taken. `candidates()` is pure and unit-tested.
- Mode: `cvt_rb()` is CVT 1.1 reduced blanking at 60 Hz, the numbers `cvt -r` gives (1920x1080 =
  138.50 MHz, htotal 2080, vtotal 1111). Width is rounded up to a multiple of 8.
- Placement: `desktop::Placement::position()` (the side the user chose on the Cross Control page)
  gives the spot; `plan_layout()` grows the X screen to hold it. RandR origins can't be negative,
  so for a left or top placement every other active CRTC moves by the shift and is moved back on
  teardown.
- Capture: `ximagesrc startx/starty/endx/endy` on the root window (cursor shown, damage off,
  30 fps). The screen is a root-window region, so nothing else is streamed.
- Input: `display/src/input/x11.rs` `XtestSink`. Absolute motion is clamped into the captured
  rectangle; relative motion queries the pointer. Buttons map evdev codes 0x110-0x112 to X buttons
  1/3/2. Keys use X keycode = evdev + 8 (evdev 0 is not sent). Finger scroll becomes wheel clicks per
  15 px.
- Teardown: `Undo` records the mode, the new CRTC, the moved CRTCs and the old screen size. `Drop`
  switches the CRTC off, restores the moved CRTCs, restores the screen size and removes the mode from
  the output. It also runs after a failed attempt (rollback). SIGINT/SIGTERM end the session's glib
  main loop, so the normal drop path runs.
- `reconfigure_extend` (phone resolution, rotation) removes and re-adds the screen at the same
  connector; the X screen keeps its windows but the output goes dark for a moment. `reposition`
  does the same when the placement file changes.
- Mirror (Duplicate) is untouched: `capture::start` takes the X11 path only for `Mode::Extend`.

**Why.** The RandR route needs no packages and no dialog. A virtual output would need a kernel
module (vkms) or a dummy driver; the spare-connector route works on the stock modesetting driver
when the connector accepts a forced mode, and an HDMI dummy plug always works. `ximagesrc` was
chosen over a custom GetImage/XShm loop: it is in the GStreamer pipeline the session already
builds and does the shared-memory copy itself.

**Limits.** X has no per-output scale, so `scale` is ignored (the screen is `width`x`height` pixels
at 1:1). Mutter or KWin on X11 may re-apply their own monitor layout when RandR changes. A SIGKILL
skips the cleanup.

**Undo by hand** (the process logs the exact names at start):
`xrandr --output NAME --off; xrandr --delmode NAME SC-WxH; xrandr --rmmode SC-WxH; xrandr --fb ORIGxORIG`
(plus `xrandr --output OTHER --pos XxY` if the other screens had to move).

**Verified (not on a phone).**
- Pure logic, extracted from the real files and run with cargo test (offline, the repo's lockfile):
  12 passed (CVT timing, width rounding, candidates, layout with and without shift, placement next to
  a second screen, XTEST helpers, keycode 0, scroll clicks). The extraction copied only the
  functions; the scratch crate is not in the repo.
- The real `display/src/capture/x11.rs` and `display/src/input/x11.rs` compiled against x11rb 0.13.2
  with `randr`+`xtest` (with a stub `Backend`/`Sink` trait copied from `capture.rs`/`input.rs`).
- Xorg dummy driver (xserver 21.1, RandR, one spare output `DUMMY1`): `x11_extend_roundtrip` passes
  (output chosen as Spare, mode SC-800x600, placed at 1920,240, X screen 1920x1080 -> 2720x1080,
  restored after drop). `xtest_pointer_lands_in_the_rectangle` passes.
- Xvfb (one output `screen`, no spare): the round trip fails with the intended message that names
  the HDMI dummy plug and `--output`.
- Bug found and fixed while testing: the X screen size was read from the connection's setup block
  (stale after a change); it now uses GetGeometry. Keycode 0 is no longer sent.

**Not verified.** The full display crate (GStreamer, `capture.rs`/`input.rs` match arms, Route::X11)
was not compiled locally: GStreamer dev packages and the cargo download on the slow link were too
slow. GitHub Actions is the first full build. The Intel modesetting driver with a forced disconnected
connector, the Named and VIRTUAL strategies, reconfigure and reposition, the phone, and GNOME/Mutter
handling of the new output are all untested.

**Test commands** (against a throwaway server only, never a real session):
`Xorg :99 -config <dummy.conf>` or `Xvfb :99 +extension RANDR +extension XTEST`, then
`DISPLAY=:99 cargo test --release -p smartconnect-display x11 -- --ignored --nocapture` (the
round trip and the XTEST test).
