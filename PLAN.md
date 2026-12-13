# Plan: close the feature gap vs the official Smart Connect app (Linux)

## Context
Two open-source Linux peers exist in this folder (`smartconnect-linux` by rudrahnpatel, `smartconnect-Linux-other` by Lalitmukesh69).
They share one code base (Lalitmukesh69's history starts with "initial import of smartconnect-linux"). Goal: a fast, reliable
Linux Smart Connect that covers the official Windows app's features. Nothing is installed or built yet; this plan is
research-only, based on the repos' protocol docs and source plus press coverage of the official app.

Correction to my earlier answer: both repos' **source** already implements clipboard images in both directions
(`src/clipboard.rs`, `src/fex_host.rs`, `fex/src/{client,server}.rs`). Their README/docs still say "not implemented". It is
written and unit-tested but not verified on a phone.

## Base to build on
`smartconnect-Linux-other` (Lalitmukesh69): newer (0.3.0, 2026-12-08), more packaging, more UI, 270 tests.
Treat `smartconnect-linux` as a reference only. Both would be forked, not rewritten.

## 1. Official features still missing in both repos
| Feature | State | Effort |
|---|---|---|
| **Share Hub / "File share"**: send any file PC<->phone, drag and drop | Not built. `fex` pull client and sender (`fex/src/server.rs`) exist; only app icons and clipboard images are wired | Small-medium |
| Write to the phone's storage (Files drive is read-only) | Not built. Needs NFS WRITE/CREATE/MKDIR/REMOVE/RENAME plus the bit-16 data channel | Medium-high |
| Clipboard images | Coded, unverified on a phone | Hours, needs a phone |
| SMS / messages on the PC | Backend only (`src/sms.rs`), no UI | Small-medium |
| Calls on the PC, Buds/Tag dashboard, Moto AI | Not reverse-engineered; cloud/account features | Out of scope |
| Two-way audio, several phones at once | Listed in TODO.md / ISSUE.md (#1) | Medium, optional |
| Mobile Desktop, hotspot, PC lock | Implemented, unverified (🟡) | Verification only |

## 2. Networking (what the code actually does)
- **Discovery:** mDNS via Avahi (UDP 5353) plus a Bluetooth LE wake when the phone app is backgrounded. Same Wi-Fi subnet required.
- **Control channel:** TLS then WebSocket, path `/readyfor/`, one TCP port (default 52020). The phone pins the PC's self-signed cert by SHA-256. No client cert. JSON text frames, each routed by `serviceId`.
- **Pairing:** QR with the PC's IP/port, name and token. The reconnect check is on the phone's device ID.
- **Services used:** 9 clipboard, 5/37 notifications, 1/15/16/17 mirroring and app streaming, 26 cross control, 202 phone-as-display, 3 webcam, 168 file station, 2 fex, 30 Share Hub, 22 PC lock, 13 hotspot, 25 device status/tiles.
- **Media:** WebRTC (H.264) via GStreamer `webrtcbin`/libnice.
- **File bytes:** NFSv3 over mutual-TLS TCP (`dt2type:2`, fingerprint-pinned; the QUIC tunnel is never needed). Clipboard/send files use **fex**: the sender runs an HTTPS+WebSocket server on a port (phone: 50000-59999; PC: the daemon's own port), the receiver pins the advertised fingerprint, exchanges `action`/`ack` text frames, then `GET /download` returns a zip.
- **Firewall:** TCP 52020, UDP 5353, TCP 2049 (sharing a PC folder), plus the phone's ephemeral 50000-59999 range must be reachable from the PC.

## 3. Machine dependencies
- Required: Rust 1.88+, GTK 4.18 + libadwaita 1.7, GStreamer 1.22+ (`webrtcbin`, libnice, libav, VA plugin), Avahi, BlueZ, `wl-clipboard`, `fuse3`, a Wayland compositor with a systemd user session, a Bluetooth adapter (for the background wake), PipeWire for display/camera.
- Optional: `v4l2loopback` kernel module (webcam in Zoom/Slack; needs module signing under Secure Boot), `vkms` or an HDMI dummy plug (extend display on niri), `wvkbd`, `ffmpeg` (video thumbnails), Quickshell/Noctalia.
- No root, ADB or phone mods. No custom kernel or driver work for the file-transfer features.

## 4. Can it be built without extreme effort? Yes, for the file-transfer gap
The hard reverse-engineering (TLS pinning, fex framing, NFS-over-TLS) is already done and tested. The remaining work is mostly wiring.
Recommended order (fast and reliable first):
1. **Baseline, no code changes:** build the Lalitmukesh69 repo in a container or throwaway user (`cargo build --release --workspace`, `cargo test --workspace`; `install.sh --dry-run` shows installs first). Confirm tests pass on this machine before trusting it.
2. **Verify on the real phone**, using the daemon's control-socket `watch`/`send` to log service 2 and 9 traffic: clipboard text and images, then Share Hub "File share" from the phone's share sheet to capture the exact service-2 frames it sends. Update the stale README rows.
3. **Receive files (phone -> PC):** in `src/server.rs`/`src/clipboard.rs` handle a service-2 `FileExSendData` whose `serviceId != 9`, call `smartconnect_fex::client::pull` into `~/Downloads/SmartConnect`, notify. Reuses `fex/src/client.rs`.
4. **Send files (PC -> phone):** reuse `LocalClipboard::offer_current_image`'s mechanism (fex server on the daemon port + service-2 `cmd 1` advert) for arbitrary files; add a `smartconnect send <files>` CLI, a GTK drop target, and a file-manager "Send to phone" action. Open question to settle with a capture: whether the phone shows an accept prompt and which advert fields it needs.
5. **SMS UI** over the existing `sms` control-socket API (GTK page).
6. Defer: NFS write support, multi-phone, audio, AI/Buds/Tag.

Each step is independent and testable; steps 3-4 have a mock fex server/client already in `fex/src/mock_tests.rs`.

## 5. Risks
- Protocol is unofficial; a Smart Connect app update can break things (tested only against phone app 09.0.3.013). Pin the phone app version for reliability.
- Only an Edge 60 stylus / Edge 50 are reported tested; other phones may differ.
- Several features are unverified on hardware; I cannot verify without the user's phone.
- Reverse-engineered interoperability is a grey area; both projects disclaim affiliation.

## Verification
- `cargo test --workspace` green; loopback fex and NFS tests already exist.
- With the phone on the same Wi-Fi: pair via QR; copy text/image both ways; send a file each direction; confirm via `journalctl --user -u smartconnectd`.
- Packet-level check: `ss -tlnp` for 52020 and the fex port; `avahi-browse -a` for the mDNS record.
