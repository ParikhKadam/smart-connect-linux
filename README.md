<div align="center">

<img src="packaging/dev.smartconnect.Linux.png" alt="Smart Connect for Linux: Motorola Ready For companion app icon" width="96" height="96">

# Smart Connect for Linux

Unofficial Motorola Smart Connect and Ready For desktop companion for Linux (Wayland and X11), written in Rust and GTK4. Pair your phone with the stock Motorola app, without root, ADB, or extra Android apps.

[![GitHub Stars](https://img.shields.io/github/stars/Lalitmukesh69/smartconnect-Linux?style=flat-square&logo=github)](https://github.com/Lalitmukesh69/smartconnect-Linux/stargazers)
[![GitHub Release](https://img.shields.io/github/v/release/Lalitmukesh69/smartconnect-Linux?style=flat-square&color=blue)](https://github.com/Lalitmukesh69/smartconnect-Linux/releases)
[![Installation Guide](https://img.shields.io/badge/Docs-Installation%20Website-0066cc?style=flat-square&logo=safari&logoColor=white)](https://lalitmukesh69.github.io/smartconnect-Linux/)
[![License: GPL-3.0](https://img.shields.io/badge/License-GPL%20v3-blue.svg?style=flat-square)](LICENSE)
[![Platform: Linux](https://img.shields.io/badge/Platform-Linux%20%7C%20Wayland-informational?style=flat-square)](docs/requirements.md)
[![Rust](https://img.shields.io/badge/Built%20with-Rust%20%7C%20GTK4-orange.svg?style=flat-square)](Cargo.toml)

</div>

<p align="center">
  <img src="Media/main%20smart%20connect%200.3.0.gif" width="840" alt="Smart Connect for Linux walkthrough: Phone telemetry, Apps, Display, Webcam, Files, Notifications, and Settings">
</p>

Smart Connect for Linux connects directly to Motorola's stock **Smart Connect** app (formerly **Ready For**) over local Wi-Fi and Bluetooth LE. Your phone recognizes your Linux desktop the same way it recognizes Motorola's official Windows companion, giving Motorola owners a dedicated alternative on Linux beyond basic notification relays.

Follow the interactive [installation website](https://lalitmukesh69.github.io/smartconnect-Linux/) for copyable Fedora, Ubuntu, Debian, and Arch Linux commands.

## Features

<p align="center">
  <img src="Media/paring%20demo%20smartconnect%20for%20linux%200.3.0.gif" width="840" alt="Smart Connect for Linux pairing and auto-connect demo with the native Motorola Smart Connect app">
</p>

- **Works with Motorola's native Smart Connect app right away**: Pair via QR code directly with the stock Motorola Smart Connect (formerly Ready For) Android app over local Wi-Fi and Bluetooth LE, with automatic reconnect and no root, ADB, or extra Android apps required.

<p align="center">
  <img src="Media/smart%20connect%20for%20linux%20app%20streaming%20demo.gif" width="840" alt="Screen mirroring and individual Android app streaming demo in Smart Connect for Linux">
</p>

- **Screen mirroring and individual app streaming**: Stream your full Android screen or run individual phone apps in separate Linux desktop windows over low-latency WebRTC H.264, with mouse and keyboard input.

<p align="center">
  <img src="Media/Wireless%20second%20monitor%200.3.0.gif" width="840" alt="Wireless second monitor demo in Smart Connect for Linux">
</p>

- **Wireless second monitor**: Extend or duplicate your Linux desktop onto your phone or tablet on GNOME, KDE Plasma, Hyprland, sway, or niri, with touch input and an on-screen keyboard.

<p align="center">
  <img src="Media/Cross%20Control%20(mouse%20and%20keyboard%20sharing)%200.3.0.gif" width="840" alt="Cross Control mouse and keyboard sharing demo in Smart Connect for Linux">
</p>

- **Cross Control (mouse and keyboard sharing)**: Push your cursor past a chosen monitor edge to control and type directly on your phone.

<p align="center">
  <img src="Media/webcam%20demo%200.3.0.gif" width="840" alt="Phone camera as Linux webcam demo in Smart Connect for Linux">
</p>

- **Phone camera as Linux webcam**: Expose your phone's front or rear camera (with live lens switch, torch, and zoom) as a native PipeWire camera node or a `v4l2loopback` virtual camera (`/dev/video*`) for Zoom, Meet, Teams, Slack, browsers, and OBS, from the *Webcam* tab (`Ctrl+6`) or Noctalia tile.

<p align="center">
  <img src="Media/Phone%20storage%20mount%20and%20PC%20folder%20sharing%200.3.0.gif" width="840" alt="Phone storage mount and PC folder sharing demo in Smart Connect for Linux">
</p>

- **Phone storage mount and PC folder sharing**: Mount `/sdcard` into your Linux file manager at `~/Phone` over FUSE (`smartconnect-files`), and share local PC directories back to your phone.

<p align="center">
  <img src="Media/Notifications%20and%20quick%20reply%200.3.0.gif" width="840" alt="Notifications and quick reply demo in Smart Connect for Linux">
</p>

- **Notifications and quick reply**: Mirror phone notifications to FreeDesktop notification daemons with inline text replies, action buttons (*Mark as read*, *Archive*, *Pause*), and per-app mute.
- **Two-way clipboard sync**: Sync plain text between Linux (`wl-clipboard` or GNOME Xwayland) and Android while skipping password-manager entries.

<p align="center">
  <img src="Media/Native%20desktop%20app%20and%20tray%20integration%20demo%200.3.0.gif" width="840" alt="Native desktop app and StatusNotifierItem tray telemetry demo in Smart Connect for Linux">
</p>

- **Native desktop app and tray integration**: GTK4 / libadwaita app with a 4-column phone app grid, `Ctrl+K` Command Palette, live StatusNotifierItem tray tooltip telemetry (connection status, battery, charging, Wi-Fi, cellular signal, Bluetooth), and an optional [Noctalia Shell plugin](docs/installation.md#noctalia-plugin).

## Feature Status & Compatibility

Key: ✅ verified on a physical Motorola phone · 🟡 implemented and unit/mock tested, awaiting phone verification · ❌ protocol analyzed, pending implementation. Full breakdown in [Feature Status & Compatibility](docs/feature-status.md).

| Area | Capabilities | Status | Notes |
|---|---|---|---|
| **Pairing & Reconnect** | QR code pairing, auto-reconnect, Bluetooth LE wake | ✅ | No root, ADB, or phone-side mods required |
| **Screen & App Streaming** | Full-screen mirror, individual app windows, high-res icons | ✅ | H.264 over WebRTC (`smartconnect-mirror`); dynamic window resize 🟡 |
| **Wireless Second Display** | Extend/duplicate desktop to phone, scaling, touch & OSK | ✅ | Tested on GNOME, Hyprland, niri (`vkms`); KDE & sway 🟡; Extend on pure X11 (RandR spare output) 🟡 |
| **Cross Control** | Edge-triggered mouse and keyboard sharing | ✅ | Wayland layer-shell (wlroots/niri) & InputCapture portal (GNOME); pure X11 (XFixes barrier + grab) ✅ |
| **Phone Webcam** | PipeWire node & `v4l2loopback`, camera flip, GTK/Noctalia UI | ✅ | Core streaming + flip verified on phone; UI controls & profiles 🟡 |
| **Files & Storage** | Mount `/sdcard` at `~/Phone`, share PC folder to phone | ✅ | NFSv3 over mutual TLS (`smartconnect-files`); file push/pull CLI ❌ |
| **Notifications & Clipboard** | Desktop notifications, quick reply, two-way text clipboard | ✅ | Remote action buttons, per-app mute, and SMS API 🟡 |
| **Linux Desktop App** | GTK4 / libadwaita UI, `Ctrl+K` palette, tray telemetry | ✅ | Includes in-app GitHub release updater |

### Supported Environments

- **Distributions**: Fedora, Ubuntu, Debian, and Arch Linux (source installer, local `.flatpak`, and portable `.AppImage`).
- **Compositors & Desktops**: GNOME 46+, KDE Plasma 6+, Hyprland, sway, and niri (with `vkms` for virtual displays and built-in PipeWire camera support for webcam).
- **Phones**: Tested with Motorola Edge 50 series and Edge 60 Stylus running stock Smart Connect (09.0.3+), and compatible with Motorola phones that ship stock Smart Connect or Ready For.

## Quick Start (Install from Source)

> GitHub Releases currently publishes the standalone `smartconnect-gui` binary, which requires `smartconnectd` and its helpers. Use the source installer below for a complete setup, or build a Flatpak or AppImage locally.

1. Install build and runtime dependencies (Rust 1.88 or newer, GTK4, libadwaita, GStreamer with WebRTC and libnice, Avahi, BlueZ, `wl-clipboard`, and `fuse3`) listed for your distribution in the [installation guide](docs/installation.md#packages) or on the [installation website](https://lalitmukesh69.github.io/smartconnect-Linux/).
2. Enable mDNS discovery and Bluetooth:
   ```bash
   sudo systemctl enable --now avahi-daemon bluetooth
   ```
3. Clone the repository and run the installer to compile all eight workspace binaries, install them to `~/.local/bin`, add the desktop launcher, and start the `smartconnectd` user service:
   ```bash
   git clone https://github.com/Lalitmukesh69/smartconnect-Linux.git
   cd smartconnect-Linux
   ./packaging/install.sh --enable
   ```
4. Allow TCP port `52020` and mDNS through your firewall (and `2049/tcp` if sharing local PC folders to your phone):
   ```bash
   # firewalld (Fedora)
   sudo firewall-cmd --permanent --add-port=52020/tcp
   sudo firewall-cmd --permanent --add-service=mdns
   sudo firewall-cmd --reload
   ```
   ```bash
   # ufw (Ubuntu / Debian)
   sudo ufw allow 52020/tcp
   sudo ufw allow 5353/udp
   sudo ufw reload
   ```

### Alternative Packages: Flatpak & AppImage

- **Local Flatpak** (requires `flatpak-builder`, `podman`, or `docker`):
  ```bash
  ./packaging/flatpak/make-flatpak.sh
  flatpak install dist/Smart_Connect-0.3.0-x86_64.flatpak
  flatpak run dev.smartconnect.Linux
  ```
- **Local AppImage** (requires `docker`, or run with `DOCKER=podman`):
  ```bash
  ./packaging/appimage/make-appimage.sh
  chmod +x dist/Smart_Connect-*.AppImage
  ./dist/Smart_Connect-*.AppImage
  ```

## Pair Your Phone

1. Open **Smart Connect for Linux** from your application launcher (or run `smartconnect-gui`) and click **Pair new phone…** to display a QR code.
2. Open the stock **Smart Connect** app on your Motorola phone, tap **+**, choose **Scan QR code**, and scan the code on screen.
3. Once the dialog closes, your PC and phone reconnect automatically whenever both are on the same Wi-Fi network.

## FAQ

- **Do I need root, an unlocked bootloader, or USB debugging (ADB)?**
  No. Smart Connect for Linux talks directly to the unmodified Motorola Smart Connect Android app over your local network.
- **How do I use my Motorola phone camera in browsers, Zoom, or OBS on Wayland/niri?**
  Without `v4l2loopback`, `smartconnect-webcam` exposes a PipeWire camera node (`Phone Camera (Smart Connect)`) usable in OBS, Firefox (`media.webrtc.camera.allow-pipewire`), and Chromium (`#enable-webrtc-pipewire-camera`). Install and load `v4l2loopback` if apps like Zoom or Slack require `/dev/video*` devices. See [Webcam Setup](docs/usage.md#webcam).
- **How does this relate to Motorola Ready For?**
  Motorola rebranded Ready For to Smart Connect. This project implements that companion protocol natively on Linux.

## Documentation

- [Installation guide](docs/installation.md): Arch, Fedora, Ubuntu, and Debian packages, systemd user unit, and firewall rules.
- [Feature status & compatibility](docs/feature-status.md): Hardware verification matrix across phones and Wayland compositors.
- [Requirements](docs/requirements.md): Ports, compositor backends, and optional kernel modules (`v4l2loopback`, `vkms`).
- [User guide](docs/usage.md): Pairing, app streaming, wireless monitor, Cross Control, webcam, file sharing, and CLI reference.
- [Architecture & components](docs/components.md): How `smartconnectd` and the helper binaries work together.
- [Software updates](docs/updater.md): In-app GitHub release checker and atomic binary updater.
- [Troubleshooting](docs/troubleshooting.md): Connection, mDNS, Bluetooth LE wake, firewall, and webcam fixes.
- [Security & privacy](docs/security.md): TLS pinning, pairing keys, and log redaction.
- [Control socket API](docs/control-socket-api.md): JSON-RPC IPC at `$XDG_RUNTIME_DIR/smartconnectd.sock`.

## Contributing & Community

Contributions, device compatibility reports, and compositor test notes are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md), join [GitHub Discussions](https://github.com/Lalitmukesh69/smartconnect-Linux/discussions), or review the [known issues](ISSUE.md) and [CHANGELOG.md](CHANGELOG.md).

## Disclaimer

Smart Connect for Linux is an independent, unofficial open-source project. It is not affiliated with, endorsed by, or sponsored by Motorola Mobility LLC or Lenovo. Motorola, Smart Connect, Ready For, and associated trademarks belong to their respective owners and are used only to identify compatibility.

## License

Licensed under the [GNU General Public License v3.0](LICENSE).
