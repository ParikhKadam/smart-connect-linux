# Cross Control on X11 (`--backend x11`)

**What:** a third backend in `crosscontrol/src/x11.rs`, for plain Xorg sessions (GNOME on X11). The
portal backend fails there (`libei: parse error: NULL value for non-nullable argument`), and the
layer-shell backend needs Wayland. `Backend::Auto` picks X11 when `DISPLAY` is set and
`WAYLAND_DISPLAY` is not, or when `XDG_SESSION_TYPE=x11` (`main.rs`, `auto_backend`).

**How:**
- Edge detection: an XFixes pointer barrier per monitor whose outer side is the chosen edge
  (`edge_rects`: a side shared with another monitor gets none), covering only `opts.span`
  (`barrier_segment`). XInput 2 `BarrierHit` on the root window reports the push; the barrier is
  released at once and the hit becomes `core.edge_hit(along)`. Without XFixes 5 or XInput 2.3, or
  when the server refuses a barrier, the pointer is polled (`poll_edge`, 12 ms) for the last pixel
  of the edge inside the span. `SMARTCONNECT_X11_NO_BARRIER=1` forces the poll (for testing).
- Capture: `grab_pointer` + `grab_keyboard` on the root window, `XFixesHideCursor`, raw input
  selected on the root (`XI_RawMotion`, `RawButton*`, `RawKey*`; raw events bypass grabs, so the
  deltas do not depend on the pointer position). The pointer is pinned at the monitor centre after
  each batch of motion. Key auto-repeat is skipped (`KEY_REPEAT`).
- Mapping: keycode − 8 = evdev code; buttons 1/2/3 → BTN_LEFT/MIDDLE/RIGHT, 8 → BTN_SIDE (Back),
  9 → BTN_FORWARD (Core ignores it); wheel 4/5 → `on_scroll` ∓1; 6/7 not forwarded.
- Return: `core.leave` → ungrab, show cursor, warp to `inside(zone, edge, edge_fraction())`.
- Safety: `Run::housekeeping` gives control back when no svc 26 message arrives for 120 s, and
  re-asserts the grabs every 500 ms (a lost grab ends the capture). `X::drop` releases grabs,
  cursor hide and barriers, so a panic or error path does too. The X server drops a closed
  client's grabs and cursor hides, so SIGKILL is covered by the server.

**Why:** XFixes barriers and XI2 raw input are what Xorg offers without a compositor protocol; the
portal is not an option on X11. `x11rb` (already in the workspace with xfixes) provides them in pure
Rust, so no libxcb is linked.

**Verified:** pure logic unit-tested (12 crosscontrol tests). An Xvfb integration run (throwaway
Ubuntu container, stand-in daemon, xdotool) passed the poll-mode path end to end: edge touch asks
the phone, pointer pinned at the centre, relative motion, buttons, wheel, keys forwarded, keys kept
from local windows, Ctrl+Alt+Esc returns and releases the grabs, re-entry, SIGTERM cleanup.

**Not verified:** the XFixes barrier itself. On Xvfb, pointer barriers did not stop XTest motion
(tried an empty device list, XIAllDevices (refused), slave and master pointer ids; master pointers
are accepted), so barrier hits never arrive there; the barrier mode is unproven. Raw XI2 events
needed `XIAllDevices` (0) as the select device; `XIAllMasterDevices` gave none. After SIGKILL the
Xvfb XTest pointer ignored xdotool motion while a fresh client could warp it (test artifact, not
diagnosed). Not verified: a phone, real hardware, the cursor hidden on screen, the 120 s silence
timeout, multi-monitor layouts beyond unit tests.
