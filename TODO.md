# TODO / backlog

Known limitations and planned work. See [README.md](README.md#known-issues) for user-facing notes
and [docs/](docs/) for details.

## Roadmap for this fork (X11-first, versions stay 0.x)

Priorities after the first rounds of on-device testing. Keep `docs/feature-status.md` in step.

**Done and verified on a phone (X11 laptop):** text and image clipboard both ways, image-file copy,
receive any file from the phone ("File share"), send files and folders to the phone
(`smartconnectd send`), notifications, reconnect, QR pairing, app streaming with NACK/RTX and a
400 ms jitter buffer, window and picture following the phone's rotation (full-screen video), screen
share (mirror and virtual phone), and moving the laptop to the phone's 5 GHz hotspot (a clean link:
about 3 ms ping instead of 49 ms average with 200 ms spikes on a crowded 2.4 GHz Wi-Fi),
Cross Control (shared mouse and keyboard) on pure X11 through the GUI, and Duplicate display. Also
verified: the GUI's "Phone as display" **Extend display** mode did not work on X11; it is now built (item 3, not yet verified on a phone).

1. **App-streaming quality (in progress).**
   - [x] NACK/RTX (`do-nack`) and the 400 ms jitter buffer: the picture is clean on a good link;
     residual blocks on a jittery 2.4 GHz Wi-Fi are network jitter.
   - [ ] The phone streams apps at about half its screen (600x1334): find which request field sets
     it (our cmd 1 bound is 1920x1080 at density 160) and try larger bounds. Window resize
     (`SMARTCONNECT_MIRROR_RESIZE=1`) answered `success false` once, but the protocol notes say that is the reply when the new bound maps to the current size, and that window was already 600 px wide: retest with a larger window.
   - [ ] Try `SMARTCONNECT_MIRROR_SIZE=2560x1440` and `SMARTCONNECT_MIRROR_DENSITY` values and see what the phone answers in cmd 3 (`width`/`height` of the stream).
   - [ ] Check that TWCC feedback really flows (our answer has no header extensions): dump the
     answer SDP, consider adding the transport-wide-cc extmap; test REMB/PLI behaviour.
   - [ ] Jitter-buffer latency and keyframe-recovery tuning; measure frame rate and loss.
2. **Audio.** Nothing carries phone audio to the PC today.
   - [x] Quick win: the phone's audio plays on the PC over Bluetooth (A2DP). Pairing by hand verified on a phone; the daemon now connects it while a stream runs (`bt_audio`, not yet verified on a phone). Documented in docs/usage.md (App streaming).
   - [ ] Capture the service 21 (R4 audio) command numbers, then Opus over WebRTC for app streams.
   - [ ] Volume both ways and audio-output selection (needs a capture).
3. **X11 ports of Wayland-only features.**
   - [x] Cross control on X11 (`--backend x11`: XFixes pointer barrier, XInput 2 raw input, pointer grab). Verified on a phone from the GUI. Still to check: multi-monitor layouts, the 120 s silence timeout, the barrier path versus the polling fallback.
   - [~] Phone as display on X11: **Extend display** is built (`display/src/capture/x11.rs`: a RandR spare or `VIRTUAL*` output with a CVT-RB mode, `ximagesrc`, XTEST input). Verified on the Xorg dummy driver and Xvfb only. Still to do: a phone session, Intel hardware (modesetting, forcing a disconnected connector on), and how GNOME/Mutter treats the new output. Duplicate display works.
   - [ ] Screen share / mirror: confirm the existing mirror works on X11 and test it.
   - [ ] Mobile desktop: test on X11 (window management, keyboard and mouse).
4. **Webcam.** Test with `v4l2loopback` (needs a signed kernel module under Secure Boot): flip
   camera, repeat-offer handling (upstream b160e0e), the 60 s and 30 s phone timers. Fixed at
   1280x720@30 by the phone.
5. **PC lock.** Test the tile on GNOME/X11 (`loginctl lock-session`) and the lock-state message.
6. **File transfer follow-ups.**
   - [ ] Stop the PC's download when the phone cancels (today it keeps going).
   - [ ] Test a transfer over 4 GiB in each direction (Zip64 is unit-tested only).
   - [ ] "Send to phone" in the file manager (Nautilus script / `.desktop` action) and a GTK drop
     target; GUI progress and a notification when a transfer finishes.
   - [ ] The phone's progress bar stays at 0% for large receives: the protocol has no byte count
     (`status` type 0 carries none); look for another frame, or accept it.
   - [ ] Share Hub (service 30) capture and support.
   - [ ] Clipboard: phone to PC image test; Wayland handling of image-file copies.
7. **Messages (SMS) UI** over the existing backend, then notification reply polish.
8. **Calls.** Not reverse-engineered and not confirmed in the official app: research first
   (Bluetooth HFP is the likely route; Linux support is weak).
9. **Packaging and releases.** Rebuild AppImage per release and publish it as a GitHub Release on
   `ParikhKadam/smart-connect-linux`; checksums; version stays 0.x; add CI later (a token with the
   `workflow` scope is needed to push `.github/workflows`, upstream's Pages workflow was left out).
10. **Reliability.**
    - [x] (fix written, needs a real network switch to verify) Address change: the daemon noticed the laptop's new address at once but kept the dead session
      for 85 s (the watchdog) and then redialled the phone's OLD address before falling back to a
      Bluetooth wake. On an address change, drop the session immediately and also try the default
      gateway as the phone's address (on the phone's hotspot the phone is the gateway); check whether
      mDNS finds the phone on the hotspot interface. Test a real Wi-Fi switch (address change), the phone's early "No used" close
    after a Bluetooth wake, and the event-driven reconnect rewrite (upstream 86538fb, ef84d3a,
    45e5a82: lost-wake-up risk in `invite_notify`/`connected_tx`; netlink fallback).
11. **Not planned for now:** Moto AI, Buds/Tag dashboard, several phones at once, NFS write support
    (see below), an Android companion app (would be a separate repo).

## Bugs / limitations

- **Only one phone at a time.** The daemon pairs and connects a single phone. While one phone is
  connected, pairing or connecting a second fails; the first must be disconnected first, and can
  only be reconnected after the second is disconnected. Investigate supporting multiple paired
  devices (per-device identity/state is already keyed by the phone's device id in several places;
  the server likely accepts a single active connection). Decide whether to allow several concurrent
  connections or just make switching between paired phones seamless.

## Features in progress

- **File access.** Phone→PC browsing **works** (`smartconnect-files mount`, read-only FUSE mount of
  `/sdcard` over NFSv3-on-mutual-TLS; verified on device). Remaining:
  - **Write support** — the NFS write path (WRITE/CREATE/MKDIR/REMOVE/RENAME) plus the
    `nfs_dependency` bit-16 "data channel" the phone opens for write-back.
  - **PC→phone** — the phone *mounts the PC* (it actively requests this with its own `type:0`).
    ~~PC-side NFS server over a rustls listener, replying `type:1`~~ (done: `smartconnect-files
    serve`), ~~verify it with a real phone~~ (done: works after the 64-byte handle fix), ~~GTK
    switch~~ (done: *Share with the phone*). ~~Files tab, thumbnails, delete~~ (done: Lenovo procedures 22/23/27,
    delete moves to the Trash). Left: a Noctalia panel entry; sharing without a front-end
    (daemon-supervised `serve`); creating/uploading files from the phone (Lenovo `CREATEPATH` + NFS
    writes); several shared folders.
  - **Read caching** — every directory and file read is an NFS round-trip over TLS, so large folders
    are slow; cache attributes and directory listings, and read ahead for big files.
  - **Lifecycle & UX** — ~~unmount on SIGINT/SIGTERM~~ (done: SIGINT/SIGTERM/SIGHUP unmount
    cleanly, lazily if busy), ~~a stable default mountpoint `~/Phone`~~ (done), ~~GUI/plugin
    button~~ (done), ~~re-handshake on reconnect~~ (done: the mount survives a phone reconnect or a
    daemon restart, gives up after 10 min or when unpaired), ~~stale-mount detection/cleanup~~ (done:
    `statfs` probe in the helper, the GTK app and the plugin). Left: the daemon spawning/supervising
    `smartconnect-files` itself (auto-mount without a front-end), and verifying the reconnect against
    a real phone (tested end to end against this crate's own NFS-over-TLS server).
- **Clipboard images and files.** (Images are done both ways, see the roadmap above; the notes below are historical.) Control plane understood (service 9 file-list + PULL); the daemon
  now recognises an incoming image/file clip but does not fetch it yet. The bytes move over **fex**
  (service 2), which is now fully reverse-engineered and implemented for app icons: TLS pinned to
  the advertised fingerprint, a WebSocket of `action`/`ack` text frames, `GET /download` of a zip,
  `status` type 1 (see `docs/protocol/file-exchange.md` §3; the X25519/HKDF/Ed25519 crypto in the
  older notes is the cloud path, not the LAN one). Left: send PULL for an image clip, catch the
  service 2 `FileExSendData`, pull it with `smartconnect_fex::client::pull` (check whether clipboard
  sends use the zip mode or the per-file `/downloadFile` mode), and put the image on the clipboard.
- **Send and receive single files (fex).** The fex client can pull an offer (`smartconnect-fex
  pull`), but there's no way to send a file to the phone or to accept one the phone sends, and no UI.

## App streaming

- ~~**App icons in the app list.**~~ Done: the daemon downloads the service 17 icon transfer over fex
  on every connection into `~/.cache/smartconnect-linux/app-icons/` (`smartconnect-fex
  fetch-app-icons` by hand); the GTK app reads them. Possible follow-ups: prune icons of uninstalled
  apps; skip the download when the app list is unchanged (it would then also skip the phone's
  recent-apps `cmd 10`, which only follows a completed pull).
- **Hand off an app from the phone's Recents.** Let the phone push an already-open app (from its
  recent-apps list) into an app-streaming window on the PC, not just launch from the PC side.

## Audio

- **Two-way audio passthrough + mutual volume control + audio-out selection.** Reverse-engineered —
  full spec in the author's private research notes. There are FOUR audio paths:
  - **Display-session audio (svc 202)** — PC→phone Opus in a phone-as-display session. Already done.
  - **Bluetooth A2DP sink** — the everyday "phone media plays on the PC speakers," over classic BT
    A2DP (no WS). On Linux this is nearly free: BlueZ A2DP-sink profile + PipeWire `module-bluez5`;
    the phone routes to it via its "Desktop" audio output. **Lowest-effort — build this first.**
  - **R4 Audio Stream = service 21** — bidirectional PC↔phone audio independent of a display session
    (Opus over WebRTC, or SRTP-over-superlink; `protocol:int` selects). Beans fully recovered
    (`R4AudioData.PeerStart/SetParameters/WebRTC/StateChange/StartSuccessful`), but the numeric cmd
    values are obfuscated — **needs one live capture (or Ghidra) to get the cmd numbers** before
    building. This is the general two-way passthrough.
  - **Desktop/RDP audio (svc 6/7)** — noted, not reverse-engineered.
  - **Volume (both ways)** rides Android `MediaRouter` (not the audio beans): phone→PC →
    `IAudioEndpointVolume` (WASAPI) / on Linux a PipeWire sink volume; PC→phone → `AudioManager`
    `setStreamVolume`/`adjustStreamVolume` on `STREAM_MUSIC`. The exact wire message carrying the
    volume *level* (min/max/step) is still unknown (needs a capture).
  - **Audio-out selection**: the phone's `AudioOutputRouteControl` (speaker / earpiece / BT headset /
    **Desktop = the PC via A2DP**); route-type enum unknown.
  - Build order: (1) A2DP sink (phone→PC media, free-ish); (2) capture svc-21 cmd numbers, then
    bidirectional WebRTC/SRTP audio; (3) MediaRoute-style variable volume both ways + CLI/GUI.

## Connectivity

- **Connect over the phone's hotspot (no shared Wi-Fi).** Today pairing/connect need the phone and PC
  on the same Wi-Fi (mDNS discovery on a shared subnet). Investigate the PC joining the *phone's*
  hotspot instead, so they talk directly with no router. On the phone's AP the two are on one subnet,
  so discovery/connect should work in principle — open questions: whether mDNS/avahi and the Wi-Fi
  dial-back behave over the phone's AP interface and the phone's own gateway IP, and whether the
  Smart Connect app advertises/accepts the link in that mode. Note this is the *reverse* of the
  existing Hotspot tile (service 13), where the PC starts a SoftAP the phone joins; here the phone is
  the AP and the PC the client. (The BLE wake + reconnect paths may also need the phone's AP address.)

## Smaller items

- **Background reconnect, still to verify on a device:** the early-retry triggers (phone back on
  Wi-Fi, resume from suspend, network change, Bluetooth switched on), the 70 s dead-link drop, and a
  wake with the phone's screen off. Consider also a Lenovo-account (cloud) channel for when the PC's
  Bluetooth is off; without it a backgrounded phone can't be reached then. Possible refinement: skip
  the periodic Bluetooth scan while a Bluetooth audio device is streaming, if scans turn out to
  disturb earbuds.

- Verify the phone-started feature paths that are currently implemented-but-unverified (notification
  background actions, phone-started app streaming / cross control / display, mute UI, SMS).

## Shelved

- **Fast dev loop for the helper binaries** (`scripts/dev.sh arch-image|helpers|install-helpers`,
  `scripts/dev/Dockerfile.arch`): the idea was to build mirror/display/webcam/gui quickly in an
  Arch image matching the AppImage. Unfinished and never verified end to end; the image needs about
  1.3 GB of packages, which was too slow on the development machine. The AppImage is built on
  GitHub Actions instead (`.github/workflows/build-appimage.yml`, about 10 minutes). Revive it only
  if local helper builds are needed again; until then treat those `dev.sh` subcommands as untested.
