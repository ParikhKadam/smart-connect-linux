# Release `v0.3.0` preparation (`2026-12-06`)

## What

Prepared the codebase, packaging metadata, release documentation, website assets, and standalone `smartconnect-gui` binary for the `v0.3.0` release (left uncommitted locally for review before pushing to GitHub).

## How

- Bumped crate versions from `0.2.0` to `0.3.0` in root `Cargo.toml` and all 7 member crates (`crosscontrol/`, `display/`, `fex/`, `files/`, `gui/`, `mirror/`, `webcam/`), synced `Cargo.lock` offline via `cargo update --workspace --offline`.
- Updated `noctalia-plugin/smart-connect/manifest.json` (`0.3.0`), `packaging/flatpak/dev.smartconnect.Linux.metainfo.xml` (prepended `<release version="0.3.0" date="2026-12-06">`), `packaging/rpm/smartconnect-linux.spec` (`Version: 0.3.0` + `%changelog`), `packaging/arch/PKGBUILD` (`pkgver=0.3.0`), and `packaging/arch/aur/{smartconnect-linux,smartconnect-linux-git}/PKGBUILD` (`pkgver=0.3.0`, temporary `sha256sums=('SKIP')` on tagged AUR until `v0.3.0` is pushed) + regenerated `.SRCINFO` files via `./packaging/arch/make-arch.sh --srcinfo-only`.
- Built and tested the full `0.3.0` workspace (`cargo test --release --workspace --locked` + `cargo build --release --workspace --locked`) and staged `dist/smartconnect-gui` (`5,326,200` bytes / `5.1 MiB`, SHA-256 `af4ab2fa7cc66ca2e7759185d310a3506e10a606e58981876531172f20a6263c`) + `.sha256` alongside `target/release/smartconnect-gui.sha256`.
- Added `docs/releases/v0.3.0.md` (including the full sandboxed Performance Report before/after tables matching the exact byte sizes of all 8 `0.3.0` binaries and installation instructions across standalone `smartconnect-gui`, Flatpak, Fedora RPM/COPR, Arch/AUR, source install, and upcoming `.deb`/AppImage), promoted `## [Unreleased]` items into `## [0.3.0] - 2026-12-06` in `CHANGELOG.md`, updated `GITHUB_RELEASE.md`, updated `README.md` and `docs/installation.md` Flatpak bundle examples, and ran `.agents/skills/website-release-publisher/scripts/update_website_version.py --version v0.3.0 --sha256 ...`.

## Why

- `v0.2.0` is already live on GitHub Releases; bumping to `0.3.0` ensures `gui/src/updater.rs` detects the release as newer than `0.2.0` and ships the UI, performance, webcam, and packaging work under a clean SemVer minor tag.
- Existing `dist/` bundles (`.flatpak`, `.rpm`, `.src.rpm`, `.pkg.tar.zst`) remain from the `0.2.0` build step by user choice until `.deb` / AppImage / `0.3.0` package rebuilds next week.

## Verified

- `cargo test --release --workspace --locked`: `249 passed, 0 failed, 21 ignored` across all 9 test targets (`crosscontrol`, `display`, `fex`, `files`, `gui`, `smartconnect`, `handshake`, `mirror`, `webcam`).
- `cargo build --release --workspace --locked`: all 8 release executables compiled cleanly (`smartconnectd --version` prints `smartconnect-linux 0.3.0`); `sha256sum -c smartconnect-gui.sha256` passed in both `target/release/` and `dist/`.
- `appstreamcli validate --no-net packaging/flatpak/dev.smartconnect.Linux.metainfo.xml`: passed (`pedantic: 1`).
- `./packaging/arch/make-arch.sh --srcinfo-only`: generated `0.3.0` `.SRCINFO` files cleanly.
- `update_website_version.py` + `verify_website.py`: passed after final website edits.

## Not verified

- Rebuilding `.flatpak`, `.rpm`, `.src.rpm`, and `.pkg.tar.zst` bundles at `0.3.0` (deferred; current distro packages in `dist/` carry `0.2.0`).
- Refreshing `packaging/arch/aur/smartconnect-linux/PKGBUILD` `sha256sums` (depends on pushing tag `v0.3.0` to GitHub first) and git commit/push + `gh release create`.
