# Flatpak bundle & sandbox verification

## What

Updated and built the standalone Flatpak bundle (`dist/Smart_Connect-0.2.0-x86_64.flatpak`, 9.9 MiB; `dev.smartconnect.Linux`) and verified its sandboxed subsystems on Fedora 44 (niri Wayland + Xwayland).

## How

```mermaid
flowchart LR
  subgraph Host["Host System"]
    Avahi["avahi-daemon (D-Bus org.freedesktop.Avahi)"]
    BlueZ["bluetoothd (D-Bus org.bluez)"]
    PW["PipeWire socket (xdg-run/pipewire-0)"]
    Portals["xdg-desktop-portal (InputCapture / ScreenCast / RemoteDesktop)"]
    SecCtx["Wayland Security Context (blocks wlr-layer-shell / data-control)"]
    Xway["Xwayland (:0 XFixes)"]
  end

  subgraph Sandbox["Flatpak Sandbox (org.gnome.Platform//50)"]
    GUI["smartconnect-gui (child smartconnectd)"]
    Tools["Bundled: wl-clipboard, avahi + gdbm, xkbcli"]
    Daemon["smartconnectd"]
  end

  Daemon -->|system bus| Avahi
  Daemon -->|system bus + bluetooth| BlueZ
  Daemon -->|XFixes fallback| Xway
  Daemon -.->|blocked by niri SecCtx| SecCtx
  GUI --> Portals
  GUI --> PW
```

- **Runtime upgrade (`packaging/flatpak/dev.smartconnect.Linux.json`):** Moved from `org.gnome.Platform//47` (GTK 4.16 / libadwaita 1.6, which could not satisfy `gtk4` `v4_18` and `libadwaita` `v1_7` in `gui/Cargo.toml`) to `org.gnome.Platform//50` with `org.freedesktop.Sdk.Extension.rust-stable//25.08`.
- **Bundled CLI tools:** Added `wl-clipboard` (`v2.2.1`, `-Dfishcompletiondir=no -Dzshcompletiondir=no`), `gdbm` (`1.24` with `-std=gnu17` for GCC 15) + `avahi` (`0.8` client/tools), and `libxkbcommon-tools` (`1.8.1`, `xkbcli`), because `org.gnome.Platform//50` lacked `avahi-publish`, `avahi-browse`, `wl-copy`, `wl-paste`, and `xkbcli`.
- **Permissions:** Switched `--socket=fallback-x11` to `--socket=x11` (so Xwayland `DISPLAY` remains visible on Wayland sessions for XFixes clipboard fallback) and added `--allow=bluetooth`.
- **Builder (`packaging/flatpak/make-flatpak.sh`, `Containerfile`):** Added a cached `localhost/smartconnect-flatpak-builder:f44` container fallback (`ghcr.io/flathub-infra/flatpak-builder:latest` returned 403), offline `cargo vendor` staging from local `~/.cargo`, `--disable-rofiles-fuse` inside containers, same-filesystem `/cache/flatpak-build` + `/cache/builder`, and `/proc/self/uid_map` detection so rootless Podman preserves host file ownership in `dist/`.

## Why

- Building `gdbm` for `avahi` was required because `avahi-browse.c` gates the `-k` (`--no-db-lookup`) option used by `src/discovery.rs` behind `HAVE_GDBM || HAVE_DBM` — without `gdbm`, `avahi-browse -r -p -k _readyformdns._tcp` inside the sandbox exited with `invalid option -- 'k'` (`ExitStatus 256`).
- `--socket=x11` (not `fallback-x11`) is necessary because Wayland compositors with `wp_security_context_manager_v1` (such as niri) hide `ext`/`wlr-data-control`, making Xwayland XFixes the working clipboard fallback inside the sandbox.
- Kept `--talk-name=org.freedesktop.Flatpak` out so the sandbox remains meaningful; FUSE host mounts (`fusermount3`) and compositor-private protocols remain documented limitations rather than punching a full host-spawn hole.

## Verified

- `./packaging/flatpak/make-flatpak.sh` built `dist/Smart_Connect-0.2.0-x86_64.flatpak` (9.9 MiB) and `.sha256` cleanly (`appstreamcli compose` passed).
- `flatpak install --user -y --reinstall dist/Smart_Connect-0.2.0-x86_64.flatpak` succeeded and runs on host `org.gnome.Platform//50`.
- Inside `flatpak run --command=sh dev.smartconnect.Linux`:
  - All 8 workspace binaries + `wl-copy`, `wl-paste`, `avahi-publish`, `avahi-browse`, `xkbcli` present and `--help`/`xkbcli compile-keymap` passed.
  - `avahi-browse -r -p -k _readyformdns._tcp` resolved host `_readyformdns._tcp` services over system D-Bus.
  - Isolated `smartconnectd --port 52029` started BlueZ GATT (`0x5246`), BLE advertising (`hci0`), mDNS publish & browse, `smartconnectd status` CLI over control socket, and Xwayland clipboard watcher cleanly.
  - `smartconnect-webcam --check --json` reported `"ready": true`, `"output": "pipewire"`, and all 8 GStreamer elements (`avdec_h264`, `h264parse`, `nicesrc`, `pipewiresink`, `rtph264depay`, `v4l2sink`, `vah264dec`, `webrtcbin`) `true`.
  - D-Bus checks confirmed `org.freedesktop.Notifications`, `org.kde.StatusNotifierWatcher`, and `org.freedesktop.portal.{Background,RemoteDesktop,InputCapture,ScreenCast}`.
  - `smartconnect-gui` launched cleanly for 2s with no library/icon errors.
- Confirmed sandbox limits on Fedora 44 / niri: `smartconnect-crosscontrol --backend layer-shell` fails (`compositor lacks wlr-layer-shell`), `smartconnect-display --list-outputs` cannot run host `niri` binary, and `wayland_dc` falls back to Xwayland XFixes.

## Not verified

- Live pairing/streaming session with a physical Motorola phone through the Flatpak bundle.
- Live GNOME 45+ portal session (`InputCapture` + `ScreenCast` + `RemoteDesktop`) inside Flatpak.
- `v4l2loopback` `/dev/video*` write test (no `v4l2loopback` device was loaded on the test host).
