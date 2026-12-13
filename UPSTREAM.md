# Upstream and licence

This repo is a working copy of
[Lalitmukesh69/smartconnect-Linux](https://github.com/Lalitmukesh69/smartconnect-Linux) at commit
`2948de4` (0.3.0, 2026-12-08), which starts from an import of
[rudrahnpatel/smartconnect-linux](https://github.com/rudrahnpatel/smartconnect-linux). Git history was not
copied. The original (Rudra Patel) was MIT-licensed; Lalitmukesh69's fork relicensed it GPL-3.0-or-later
on 2026-11-23 (`c17775d`). This repo stays GPL-3.0-or-later (see `LICENSE`) and keeps the original MIT
copyright and permission notice in `NOTICE`, as MIT requires.

Unofficial; not affiliated with Motorola or Lenovo.

## What this copy is for

See [PLAN.md](PLAN.md): X11 support (clipboard first), send/receive files (fex), SMS UI, verification on a real
phone. Changes made here are listed in `CHANGELOG.md` under `[Unreleased]`.

## Local build notes (Ubuntu 24.04, X11)

- The system has GTK 4.14 and Rust 1.75, but the GUI needs GTK 4.18 and Rust 1.88. Build the AppImage in
  Docker instead (nothing is installed on the host): `sh packaging/appimage/make-appimage.sh`
  (needs Docker; leftovers: volume `smartconnect-appimage-cache`, image `archlinux:latest`, folder `dist/`).
- The AppImage bundles GStreamer `webrtcbin`/`nicesrc`, so no extra apt packages are needed.
- Known X11 gap (audit, from reading the code): `src/clipboard.rs` only uses its X11 watcher after a Wayland
  data-control failure, and writes with `wl-copy`; a pure X11 session needs `xclip`/XFixes. Cross Control and
  phone-as-display are Wayland-only.
