# GitHub Release Draft (`v0.3.0`)

> Use the fields below when creating the release at
> `https://github.com/Lalitmukesh69/smartconnect-Linux/releases/new`
>
> - **Tag:** `v0.3.0`
> - **Target:** `main`
> - **Release Title:** `Smart Connect for Linux v0.3.0`
> - **Pre-release:** Unchecked *(stable release)*
>
> ## Asset Checklist Before Uploading
> - **Built at `0.3.0` and ready in `dist/` now (required for in-app updater + website curl install):**
>   - `dist/smartconnect-gui` (`5,326,200 B` / `5.1 MiB`, SHA-256 `af4ab2fa7cc66ca2e7759185d310a3506e10a606e58981876531172f20a6263c`)
>   - `dist/smartconnect-gui.sha256`
> - **Existing verified distro bundles currently in `dist/` (built from the same code/performance optimizations at `0.2.0` before bumping versions to `0.3.0`):**
>   - `dist/Smart_Connect-0.2.0-x86_64.flatpak` (`9.9M`, SHA-256 `bcb20b4e7d38ef65807c8d085538a365ede647ac419fee1e213d617468988dd5`) + `.sha256`
>   - `dist/smartconnect-linux-0.2.0-1.fc44.x86_64.rpm` (`11M`, SHA-256 `4644bd1fc9b3b00474aefab466ae7e2af14bfc5b3f5c30b622310d2886914a2a`) + `.sha256`
>   - `dist/smartconnect-linux-0.2.0-1.fc44.src.rpm` (`37M`, SHA-256 `409f23814a228c741346f4a169b18d9da0b1219fdf65cbb79ca5dea708a8f5cf`) + `.sha256`
>   - `dist/smartconnect-linux-0.2.0-1-x86_64.pkg.tar.zst` (`16M`, SHA-256 `b85636f9ca7d33764df6bdbe59ca149e293015233896a308fb0aafe02b1515b3`) + `.sha256`
>   - *(Rebuild with `./packaging/flatpak/make-flatpak.sh`, `./packaging/rpm/make-rpm.sh`, and `./packaging/arch/make-arch.sh` if you want `0.3.0`-versioned filenames instead, or omit the `0.2.0` files from `gh release create` below.)*
> - **Deferred to next week's update:** `.deb` (`packaging/deb/make-deb.sh`) and `.AppImage` (`packaging/appimage/make-appimage.sh`).
>
> Publish command:
> ```sh
> git tag -a v0.3.0 -m "Smart Connect for Linux v0.3.0"
> git push origin main v0.3.0
> gh release create v0.3.0 \
>   dist/smartconnect-gui \
>   dist/smartconnect-gui.sha256 \
>   dist/Smart_Connect-0.2.0-x86_64.flatpak \
>   dist/Smart_Connect-0.2.0-x86_64.flatpak.sha256 \
>   dist/smartconnect-linux-0.2.0-1.fc44.x86_64.rpm \
>   dist/smartconnect-linux-0.2.0-1.fc44.x86_64.rpm.sha256 \
>   dist/smartconnect-linux-0.2.0-1.fc44.src.rpm \
>   dist/smartconnect-linux-0.2.0-1.fc44.src.rpm.sha256 \
>   dist/smartconnect-linux-0.2.0-1-x86_64.pkg.tar.zst \
>   dist/smartconnect-linux-0.2.0-1-x86_64.pkg.tar.zst.sha256 \
>   --repo Lalitmukesh69/smartconnect-Linux \
>   --title "Smart Connect for Linux v0.3.0" \
>   --notes-file docs/releases/v0.3.0.md
> ```

---

<!-- Copy everything below this line into the "Describe this release" box on GitHub (mirrors docs/releases/v0.3.0.md) -->

# Smart Connect for Linux v0.3.0

## What's New
- New Light and Dark Mode themes: live Day, Night, and System theme switching with clean hairline contrast, matching monochrome top-bar logo variants, and updated Accent/Toggle pill controls.
- Better user experience and refined animations: unified Settings view (replacing legacy Preferences, Shortcuts, and About modals), Expanded and Compact sidebar toggle (Ctrl+B), smooth 120-180 ms sidebar/hover transitions, blurred modal backdrops, and an instant cached About Developer card.
- Zero-poll battery and CPU overhaul: idle wakeups dropped to 0.00/s in the daemon, mirror host, and tray background mode (and -64% with the window open).
- Faster startup and smaller binaries: 8 release binaries shrank 35.6% (54.44 MiB to 35.07 MiB; smartconnect-gui is 5.1 MiB), and opening with 100 cached apps is 41% faster (175.83 ms).
- Native Wayland clipboard watcher: replaced wl-paste subprocess spawning, plus event-driven reconnect and off-thread app icon decoding.
- Phone Webcam UI: GTK Webcam tab (Ctrl+6), Noctalia tile/IPC, lens flip, torch, zoom, and live PipeWire / v4l2loopback diagnostics.
- Packaging support: Flatpak (GNOME 50), Fedora RPM and offline COPR SRPM, Arch Linux package and AUR metadata (deb and AppImage planned next update).

## Download & Verification
- Standalone updater binary: smartconnect-gui (x86_64, 5.1 MiB)
- SHA-256: af4ab2fa7cc66ca2e7759185d310a3506e10a606e58981876531172f20a6263c
- Also available via Flatpak, Fedora RPM/COPR, Arch/AUR, or ./packaging/install.sh --enable.
- Full Performance Report tables and package install steps: click "View release notes" below (or scroll down on GitHub).

---

## Performance Report (Before vs After)

Measured on 4 CPUs, 7.4 GiB RAM, Rust 1.100.0. All runs used sandboxed `XDG_*` state, a private `dbus-daemon`, a mock `smartconnectd.sock` and `gtk4-broadwayd`, so the live desktop was never touched.

### Summary

The biggest win is idle CPU use, which matters most for battery. Idle wakeups in the daemon, mirror and tray-mode GUI dropped to about zero. Release binaries are 35.6% smaller, and the main window opens about 41% faster with 100 cached apps. RAM improved only modestly, and three small startup timings got slightly slower.

| Metric | Before | Expected | Measured after | Change |
|---|---:|---:|---:|---|
| Idle wakeups, `smartconnect-mirror --host` | 66.33/s | under 0.5/s | 0.00/s | -100% |
| Idle wakeups, `smartconnectd` (warm) | 2.67/s | under 0.2/s | 0.00/s | -100% |
| Idle wakeups, GUI `--background` | 7.67/s | not given | 0.00/s | -100% |
| Idle wakeups, GUI window open | 10.25/s | under 0.5/s | 3.67/s | -64% |
| Disk, 8 release binaries | 54.44 MiB | 33-37 MiB | 35.07 MiB | -35.6% |
| GUI startup, 100 apps | 297.38 ms | 150-185 ms | 175.83 ms | -41% |
| GUI RAM, `--background` | 55.1 MB | 32-38 MB | 46.8 MB | -15% |
| GUI RAM, window open (empty profile) | 71.9 MB | 15-25 MB lower | 67.9 MB | -5.6% |
| Daemon RAM (warm) | 12.3 MB | 10-12 MB | 10.9 MB | -11% |

### Total savings

| Resource | Before | After | Saved |
|---|---:|---:|---|
| RAM, tray-only (daemon + GUI) | ~70 MB | 57.7 MB | ~12 MB (17%) |
| RAM, window open (isolated, empty profile) | 84.2 MB | 78.8 MB | ~5 MB (6%) |
| Idle wakeups, tray-only | ~12.5/s | 0.00/s | 100% |
| Disk | 54.44 MiB | 35.07 MiB | 19.38 MiB |
| GUI startup, 100 apps | 297 ms | 176 ms | ~122 ms |

RAM savings are tens of MB on a 7.4 GiB machine, so the real-world win is battery life and install size, not memory.

### Release binary sizes

| Binary | Before | After | Change |
|---|---:|---:|---|
| `smartconnectd` | 17,915,872 B | 11,217,296 B | -37.4% |
| `smartconnect-display` | 8,985,096 B | 4,965,248 B | -44.7% |
| `smartconnect-files` | 8,085,048 B | 5,441,960 B | -32.7% |
| `smartconnect-crosscontrol` | 7,107,720 B | 4,174,752 B | -41.3% |
| `smartconnect-gui` | 6,558,664 B | 5,326,200 B | -18.8% |
| `smartconnect-fex` | 5,642,600 B | 3,763,472 B | -33.3% |
| `smartconnect-mirror` | 1,560,736 B | 1,070,816 B | -31.4% |
| `smartconnect-webcam` | 1,233,376 B | 812,760 B | -34.1% |
| **Total** | **57,089,112 B** | **36,772,504 B** | **-35.6%** |

### Startup times

| Scenario | Before | After |
|---|---:|---:|
| GUI, 100 apps | 297.38 ms | 175.83 ms |
| GUI, empty profile | 204.36 ms | 192.01 ms |
| `smartconnectd` cold (RSA gen) | 293.50 ms | 284.21 ms |
| `smartconnectd` warm | 8.08 ms | 11.25 ms (slower) |
| `smartconnect-display --list-outputs` | 33.96 ms | 45.57 ms (slower) |
| `smartconnect-webcam --check --json` | 17.96 ms | 25.52 ms (slower) |
| `smartconnect-mirror --host` | 748.48 ms (cold) | 26.33 ms warm; 1,464.81 ms cold |

The mirror numbers are not like-for-like: the old figure was a cold start, the new 26 ms figure is warm. The three slower timings are small. The daemon one is attributed to the new `NETLINK_ROUTE` setup. The other two may be run variance and are not yet investigated.

### What changed, by phase

1. **Release profile:** `lto = "thin"`, `codegen-units = 1` and `strip = "symbols"` for the whole workspace. Fixed a GTK markup warning in the webcam page.
2. **Idle wakeups:** replaced the 15 ms polling timers in mirror and display with event-driven wakeups. Cross Control now blocks until there is work. The daemon uses watch and `Notify` signals and a `NETLINK_ROUTE` listener instead of 1 s, 5 s and 250 ms loops. The GUI has a lightweight `--background` mode that defers building the UI, and tab timers only run when visible.
3. **Hot paths:** native Wayland clipboard watcher (no `sh` or `wl-paste` fork per copy), single-parse WebSocket messages, cached status snapshots, deduplicated wallpapers and notification images, cached D-Bus capabilities, a prefs cache in the GUI, streaming updater, stack-allocated input buffers and a poll-based thumbnail wait.
4. **GUI laziness:** Apps tiles, Settings and the Display OSK check are built only when opened. App icon scanning and decoding moved off the main thread with a bounded decode count and scaled PNGs. Removed universal CSS selectors and cached icon surfaces.
5. **QML plugin and docs:** the reconnect timer only runs when the daemon or command is unavailable. Updated `docs/architecture.md`, `.notes/performance-audit.md`, `.notes/index.md` and `CHANGELOG.md`.

### Benchmark Verification

- `cargo build --release --workspace --locked`: 0 errors, 0 warnings.
- `cargo test --release --workspace --locked`: 249 passed, 0 failed, 21 ignored. The ignored tests are hardware and desktop-session smoke tests.

### Not re-measured

- Cross Control wakeups. The expected 0/s comes from the code, not a benchmark.
- Live-session GUI numbers (the live 87 MB RSS and 24.5 MB swap baseline).
- Daemon cold RAM and daemon live wakeups.

### Remaining bottlenecks

1. **GTK4 and libadwaita memory floor:** about 68 MB RSS once the window opens. `--background` tray mode avoids it until the window is needed, but still sits at 46.8 MB.
2. **GStreamer cold plugin scan:** about 1.0-1.5 s on the first run with a fresh cache.
3. **GUI window-open wakeups:** 3.67/s remain from the GLib, Broadway and Adwaita frame clock.
4. **Dependency graph:** async, TLS and GLib crates still dominate binary size.

---

## Packages & Installation

### 1. Standalone In-App Updater Binary (`smartconnect-gui`, `x86_64`)

Verify checksum:
```sh
echo "af4ab2fa7cc66ca2e7759185d310a3506e10a606e58981876531172f20a6263c  smartconnect-gui" | sha256sum -c -
```

If you are already running Smart Connect (`v0.2.0` or earlier in `~/.local/bin` or `~/.local/opt/smartconnect-linux`):
1. Open the **Settings** view or App Menu (`...`) and click **Check for Updates…** (or press `Ctrl+K` and type `update`).
2. Click **Update Now**, then click **Restart Smart Connect**.

Standalone frontend replacement (if `smartconnectd` and helpers are already installed):
```sh
chmod +x smartconnect-gui
install -m755 smartconnect-gui ~/.local/bin/smartconnect-gui
```

### 2. Flatpak Bundle (Any Linux Distro)
Runs on `org.gnome.Platform//50` with bundled `wl-clipboard`, `avahi` tools (`gdbm`), and `xkbcli`:
```sh
flatpak install --user Smart_Connect-0.2.0-x86_64.flatpak
flatpak run dev.smartconnect.Linux
```
- Attached asset: `Smart_Connect-0.2.0-x86_64.flatpak` (`9.9M`, SHA-256 `bcb20b4e7d38ef65807c8d085538a365ede647ac419fee1e213d617468988dd5`, built right before bumping version metadata to `0.3.0`).
See `docs/installation.md#flatpak` for sandbox limits (`fusermount3` host FUSE mounts and compositor `wp_security_context_manager_v1` Cross Control limits).

### 3. Fedora RPM & COPR Source Package (`.rpm` / `.src.rpm`)
```sh
sudo dnf install ./smartconnect-linux-0.2.0-1.fc44.x86_64.rpm
systemctl --user enable --now smartconnectd
```
- Attached assets (built right before the `0.3.0` version bump):
  - `smartconnect-linux-0.2.0-1.fc44.x86_64.rpm` (`11M`, SHA-256 `4644bd1fc9b3b00474aefab466ae7e2af14bfc5b3f5c30b622310d2886914a2a`)
  - `smartconnect-linux-0.2.0-1.fc44.src.rpm` (`37M`, SHA-256 `409f23814a228c741346f4a169b18d9da0b1219fdf65cbb79ca5dea708a8f5cf`, offline-vendored for Fedora COPR; spec also includes untested `%if 0%{?suse_version}` openSUSE rules)

### 4. Arch Linux Package & AUR Metadata (`.pkg.tar.zst` / AUR)
```sh
sudo pacman -U ./smartconnect-linux-0.2.0-1-x86_64.pkg.tar.zst
systemctl --user enable --now smartconnectd
```
- Attached asset: `smartconnect-linux-0.2.0-1-x86_64.pkg.tar.zst` (`16M`, SHA-256 `b85636f9ca7d33764df6bdbe59ca149e293015233896a308fb0aafe02b1515b3`, built right before the `0.3.0` version bump).
AUR recipes (`smartconnect-linux` and `smartconnect-linux-git`) live under `packaging/arch/aur/`.

### 5. Full Install from Source (Fedora, Ubuntu, Debian, Arch)
```sh
git clone https://github.com/Lalitmukesh69/smartconnect-Linux.git
cd smartconnect-Linux
./packaging/install.sh --enable
```

### 6. Coming Next Update (`packaging/deb/` & `packaging/appimage/`)
Packaging recipes for Debian 13 / Ubuntu 25.04+ (`.deb`) and portable `.AppImage` bundles are included under `packaging/` and targeted for builds next week.

## Requirements

- 64-bit Linux (`x86_64`), Wayland or X11
- GTK4 >= `4.18`, libadwaita >= `1.7`, GStreamer (`gst-plugins-good`, `gst-plugins-bad`, `libnice`, `gst-libav`), Avahi, BlueZ, `wl-clipboard`
- Matching `smartconnectd` daemon service and helper binaries on `PATH` (when replacing `smartconnect-gui` standalone)
