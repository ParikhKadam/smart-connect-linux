# Webcam front-end UI & niri diagnostics — 2026-11-27

## What
- Added full Webcam controls and diagnostics to both desktop front-ends:
  - **GTK app (`gui/src/webcam.rs`, `prefs.rs`, `theme.rs`, `window.rs`):** new *Webcam* tab (`Ctrl+6`, `IconKind::Camera`), *Phone webcam* row under *Continuity* on the *Phone* page, `Ctrl+K` Command Palette commands, Start/Stop/Apply, 10 s `--test-pattern` button, live front/back camera flip, torch toggle, zoom step buttons, shared `~/.config/smartconnect-linux/webcam.json` settings (`quality`, `output`, `device`), and distro-aware setup hints (including Fedora `akmod-v4l2loopback` + UEFI Secure Boot MOK signing warnings and Wayland/niri PipeWire fallback flags).
  - **Noctalia plugin (`Panel.qml`, `Settings.qml`, `Main.qml`, `Services/SmartConnect.qml`):** *Phone webcam* tile beside *Phone files* (cycles quality preset when idle, flips camera while streaming), *Phone webcam* settings, and `webcam` IPC (`toggle|start|stop|switch|torch`).
- **Helper (`webcam/src/main.rs`, `webcam/src/output.rs`):**
  - `--check --json` outputs machine-readable readiness (`output`, `device`, `loopbackDevices`, `v4l2loopbackLoaded`, `secureBootEnabled`, GStreamer `elements`, `ready`, `runningPid`).
  - `webcam.json` now optionally supplies `output` and `device` alongside `quality` (CLI flags and `SMARTCONNECT_WEBCAM_*` env vars still override).
  - `logln!` flushes stdout after every line so detached log files update live.

## How
- Follows the same detached-session pattern as `gui/src/display.rs` and `SmartConnect.qml`: front-ends launch `smartconnect-webcam` through `sh -c 'exec >"$1" 2>&1; echo "pid $$"; shift; exec "$@"'` into `$XDG_RUNTIME_DIR/smartconnect-webcam.log`, detect running instances via `/proc` (15-byte `comm` `"smartconnect-we"` + `cmdline`) and `$XDG_RUNTIME_DIR/smartconnect-webcam.lock`, and also read `$XDG_RUNTIME_DIR/smartconnectd/smartconnect-webcam.log` when `--answer` was started by `smartconnectd`.
- Stopping sends `SIGTERM` to the lock/process PID so sessions started by the phone tile, CLI, Noctalia, or GTK can be stopped interchangeably.
- `output::secure_boot_enabled()` checks `/sys/firmware/efi/efivars/SecureBoot-*` and `/sys/kernel/security/lockdown` directly without spawning external commands.

## Why
- `smartconnect-webcam` already works on `niri` without compositor-specific code (falling back to PipeWire `"Phone Camera (Smart Connect)"` when `v4l2loopback` isn't loaded), but users had no GUI controls, no in-app way to see why Zoom/browsers missed the PipeWire-only node on `niri`/Fedora, and no warning when Secure Boot blocks `modprobe v4l2loopback`.
- Flushing stdout in `smartconnect-webcam` fixes silent/empty log reads while a detached session is running.

## Verified / not verified
- Verified on `niri 26.04` (Fedora 44, Secure Boot enabled, no `v4l2loopback`): `--check --json`, `--test-pattern` PipeWire output, workspace build, and unit tests.
- Not verified in this pass against a physical phone or live Noctalia shell session.
