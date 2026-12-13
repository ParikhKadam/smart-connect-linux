# RPM & COPR source package (`packaging/rpm/`)

## What

Added `packaging/rpm/smartconnect-linux.spec` and `packaging/rpm/make-rpm.sh`, and built `dist/smartconnect-linux-0.2.0-1.fc44.x86_64.rpm` (`11 MiB`) and `dist/smartconnect-linux-0.2.0-1.fc44.src.rpm` (`37 MiB`) on Fedora 44.

## How

- `packaging/rpm/make-rpm.sh`:
  - Stages sources into `${XDG_CACHE_HOME:-$HOME/.cache}/smartconnect-rpm.XXXXXX` (real disk with ~162 GiB free rather than `/tmp` tmpfs at 3.8 GiB, and without spaces or parentheses from the checkout folder name that break Fedora `brp-*` buildroot helper scripts).
  - Packages the working tree as `smartconnect-linux-0.2.0.tar.gz` (`smartconnect-Linux-0.2.0/`) and runs `cargo vendor --offline --locked` into `smartconnect-linux-0.2.0-vendor.tar.xz` (`XZ_OPT="-T0"`) so the resulting `.src.rpm` builds completely offline in Fedora COPR Mock chroots.
  - Runs `rpmbuild -ba` and copies the binary `.rpm`, `.src.rpm`, and `.sha256` files to `dist/`.
- `packaging/rpm/smartconnect-linux.spec`:
  - Sets `%global _lto_cflags %{nil}` (avoids GCC LTO bitcode symbol failures in `ring`) and `%global debug_package %{nil}` (matches root `Cargo.toml` `strip = "symbols"`).
  - Rewrites `smartconnectd.service` (`%%h` escaped for RPM), `dev.smartconnect.Linux.desktop`, and `dev.smartconnect.Display.desktop` to `/usr/bin/...`.
  - Installs all 8 binaries, unit, both desktop files, AppStream metainfo, SVG + PNG icons, `packaging/README.md`, `LICENSE`, and Noctalia plugin files (excluding `settings.json`).
  - Runs `desktop-file-validate` and `cargo test --release --workspace --frozen` in `%check`.

## Why

- Building via a `.spec` file (instead of `cargo-generate-rpm` alone) enables both direct `dnf install` of `.rpm` assets from GitHub Releases and clean source-RPM builds on Fedora COPR.
- Verified exact Fedora 44 runtime package names (`pipewire-gstreamer` rather than `gstreamer1-plugin-pipewire`, and `libxkbcommon-utils` for `xkbcli`).

## Verified

- `./packaging/rpm/make-rpm.sh` succeeded cleanly (`rpmbuild -ba` + `%check` workspace tests + `desktop-file-validate` passed).
- `sha256sum -c` verified both `.rpm` and `.src.rpm` checksums in `dist/`.
- `rpm -qpl`, `rpm -qp --requires`, `rpm -qp --recommends`, `rpm -qp --scripts`, and `rpm2cpio` confirmed all 8 binaries, rewritten `/usr/bin/` unit/desktop files, Noctalia plugin files, and Fedora runtime dependencies (`avahi`, `avahi-tools`, `bluez`, `wl-clipboard`, `gstreamer1-plugins-good`, `gstreamer1-plugins-bad-free`, `libnice-gstreamer1`, `gstreamer1-plugin-libav`, `pipewire-gstreamer`, `hicolor-icon-theme`, plus `NetworkManager`, `fuse3`, `libxkbcommon-utils`).
- `rpm --test -ivh dist/smartconnect-linux-0.2.0-1.fc44.x86_64.rpm` passed 100% dependency & file-conflict verification on Fedora 44.

## Not verified

- Actual installation (`sudo dnf install`) and running the installed `/usr/bin/smartconnect*` binaries against a phone on a live session.
- Building or installing on openSUSE (`%if 0%{?suse_version}` conditional dependencies) or uploading/rebuilding the `.src.rpm` in Fedora COPR.
