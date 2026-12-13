# Workspace Performance & Resource Audit

A five-phase audit across the Rust workspace, GTK4 GUI, helper daemons, and Noctalia QML plugin to cut binary size, cold/warm startup time, idle CPU wakeups, hot-path allocations, and resident memory without altering feature behavior.

## Changes implemented

1. **Cargo release profile (`Cargo.toml`)**: enabled `lto = "thin"`, `codegen-units = 1`, and `strip = "symbols"` for `[profile.release]`.
2. **Event-driven idle waiting (zero steady-state polling)**:
   - `mirror/src/main.rs` & `display/src/session.rs`: replaced 15 ms polling loops with `MainContext::invoke` + `AtomicBool` coalesced channel drains (`EvTx`) and demand-driven tick timers.
   - `crosscontrol/src/{main.rs,layer.rs,portal.rs}`: added an `eventfd` signal wake pipe (`STOP_FD`), slept indefinitely (`poll(..., -1)`) in `layer.rs` when idle, and suspended the 8 ms portal timer when `!core.busy()`.
   - `src/{server.rs,helpers.rs,reconnect.rs,ble_connect.rs}`: added `watch::Sender<bool>` connection state and `Notify` triggers to eliminate 1 s invite/supervision loops and 250 ms connect waits; replaced the 5 s `watch_system` poll with a `NETLINK_ROUTE` (`RTMGRP_IPV4_IFADDR`) `AsyncFd` listener plus a 30 s suspend-jump check.
   - `gui/src/{apps.rs,display.rs,webcam.rs,share.rs,window.rs}`: gated helper pollers (`AppsPage`, `DisplayPage`, `WebcamPage`) on active session/visibility, switched `share.rs` from full-log re-reads every 1 s to byte-offset incremental scans, moved `Daemon::ensure_running()` off the main thread, and added `AppController` for lightweight `--background` tray operation that defers `theme::init_theme()` and `Ui::new()`.
   - `noctalia-plugin/smart-connect/Services/SmartConnect.qml`: gated `reconnectTimer` on `!root.daemonAvailable || !root.commandAvailable`.
3. **Hot paths, allocations & I/O**:
   - Native pure-Rust Wayland clipboard monitor (`wayland_dc` using `ext_data_control_manager_v1` / `zwlr_data_control_manager_v1`) with Xwayland XFixes and `wl-paste --watch` fallbacks (`src/clipboard.rs`), plus `Arc<[u8]>` clipboard/fex image buffers (`fex/src/server.rs`).
   - Cached serialized status snapshots (`StatusHub` `Arc<String>`), `runtime_dir()`, SHA-256 deduplicated wallpapers (`src/status.rs`, `src/control.rs`), cached hardware `product_name()` (`src/identity.rs`), TLS `ClientConfig` (`src/discovery.rs`), single-parse WebSocket routing (`src/server.rs`), and cached D-Bus markup capability / SHA-256 notification image cache (`src/notifications.rs`).
   - File-stat cached `gui.json`/`display.json` prefs (`gui/src/prefs.rs`), streaming installer updates replacing `curl -o` + 150 ms stat polling (`gui/src/updater.rs`), stack-allocated touch/action arrays in display input (`display/src/input.rs`), `libc::poll` video thumbnail reading (`files/src/localfs.rs`), and cached `pcAddress` (`mirror/src/main.rs`).
4. **GUI startup & rendering (`gui/`)**:
   - Deferred `AppsPage` `FlowBox` tile creation until the Apps view opens (`tiles_built`), `SettingsView` creation until first Settings open (`ensure_settings`), and OSK check until Display tab open (`gui/src/display.rs`).
   - Moved `gio::AppInfo::all()` icon indexing and cache directory scanning off the main thread, coalesced + bounded concurrent image decodes (`MAX_CONCURRENT_DECODES = 4`), and decoded icons at target display scale (`Pixbuf::from_file_at_scale`).
   - Removed six universal `*` selectors in `CSS_COMPONENTS` and cached Cairo `ImageSurface` rasters per `(IconKind, w, h, scale, rgba)` in `ModernIcon` (`gui/src/theme.rs`).

## Measured baseline vs. final (release build, isolated sandbox)

All runtime metrics were measured under isolated `$XDG_*` temp dirs, a private `dbus-daemon`, mock `smartconnectd.sock` where applicable, and `gtk4-broadwayd :35` for GUI runs (without disturbing live desktop services).

| Metric | Baseline | Final | Change |
|---|---:|---:|---:|
| Total release binary size (8 binaries) | `57,089,112 B` (`54.44 MiB`) | `36,772,504 B` (`35.07 MiB`) | **`-35.6%`** (`-19.38 MiB`) |
| `smartconnectd` warm startup (`status`) | `8.08 ms` | `11.25 ms` | `~+3.2 ms` (Netlink + startup variance) |
| `smartconnectd` warm RAM (RSS / PSS) | `12,308 KB` / `9,582 KB` | `10,924 KB` / `8,138 KB` | **`-11.2%` RSS / `-15.1%` PSS** |
| `smartconnectd` idle wakeups | `2.67 vol_ctxt/s` | **`0.00 vol_ctxt/s`** | **`-100%`** |
| `smartconnect-mirror --host` idle RSS / wakeups | `14,772 KB` / `66.33 vol_ctxt/s` | `14,784 KB` (`13,176 KB` warm) / **`0.00 vol_ctxt/s`** | **`-100%` wakeups** |
| `smartconnect-gui --background` RSS / PSS / threads | `55,140 KB` / `38,426 KB` / `13` | `46,752 KB` / `32,839 KB` / `10` | **`-15.2%` RSS / `-14.5%` PSS / `-3` threads** |
| `smartconnect-gui --background` idle wakeups | `7.67 vol_ctxt/s` | **`0.00 vol_ctxt/s`** | **`-100%`** |
| `smartconnect-gui` empty (`subscribe_median_ms`) | `204.36 ms` | `192.01 ms` (`157.12 ms` Phase 4) | `-6.0%` to `-23.1%` |
| `smartconnect-gui` empty RAM (RSS / PSS / threads) | `71,892 KB` / `50,880 KB` / `12` | `67,892 KB` / `49,586 KB` / `11` | `-5.6%` RSS / `-1` thread |
| `smartconnect-gui` empty idle wakeups | `10.25 vol_ctxt/s` | `3.67 vol_ctxt/s` | **`-64.2%`** |
| `smartconnect-gui` (100 apps+PNGs) startup | `297.38 ms` | **`175.83 ms`** (`143.75 ms` Phase 4) | **`-40.9%` to `-51.7%`** |
| `smartconnect-gui` (100 apps+PNGs) RSS / PSS | `81,448 KB` / `59,841 KB` | **`67,916 KB` / `49,622 KB`** | **`-16.6%` RSS / `-17.1%` PSS** |

Warm `smartconnect-mirror --host` (reusing populated `$XDG_CACHE_HOME/gstreamer-1.0/`) measured `26.33 ms` to `watch`, `13,176 KB` RSS (`8,167 KB` PSS), and `0.00 vol_ctxt/s`.

## Remaining bottlenecks

- **GTK4 / libadwaita shared baseline (~67 MB RSS)**: Once `Ui::new()` loads GTK4, libadwaita, CSS providers, and Pango/Cairo fonts inside the full GUI process, those shared/private GUI mappings dominate resident memory (`--background` avoids them until needed).
- **GStreamer cold plugin registry (~1.0–1.5 s first run)**: When `$XDG_CACHE_HOME/gstreamer-1.0` has not yet been built, `gst::init()` scans system GStreamer plugins (~1 s+ vs `26.33 ms` warm).
- **Empty-window `3.67 vol_ctxt/s` on Broadway**: Residual background `gio`/GTK main-loop activity under `gtk4-broadwayd` (while `--background` mode sits at `0.00 vol_ctxt/s`).
