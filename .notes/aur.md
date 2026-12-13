# AUR & Arch Linux package (`packaging/arch/`)

## What

Built and verified `dist/smartconnect-linux-0.2.0-1-x86_64.pkg.tar.zst` (`16M`, compressed `15.06 MiB`, installed `34.93 MiB`) in an `archlinux:latest` container using `packaging/arch/make-arch.sh`, alongside AUR metadata (`.SRCINFO` + `PKGBUILD` + `smartconnect-linux.install`) for both `smartconnect-linux` (`v0.2.0`) and `smartconnect-linux-git`.

## How

- `packaging/arch/PKGBUILD` (local checkout build):
  - Sets `options=('!lto' '!debug')` so `ring` links cleanly and stripped release binaries (`strip = "symbols"` in `Cargo.toml`) do not generate an empty `-debug` split package.
  - Installs all 8 binaries, `/usr/bin/`-rewritten `smartconnectd.service`, both rewritten desktop entries (`dev.smartconnect.Linux.desktop` and `dev.smartconnect.Display.desktop`), `dev.smartconnect.Linux.metainfo.xml`, SVG + 8 PNG icons, `packaging/README.md`, `LICENSE`, and Noctalia plugin files (excluding `settings.json`).
- `packaging/arch/aur/smartconnect-linux/` & `packaging/arch/aur/smartconnect-linux-git/`:
  - Release AUR targets `https://github.com/Lalitmukesh69/smartconnect-Linux/archive/refs/tags/v0.2.0.tar.gz` with verified SHA-256 `63afa43faff87093f592366f3ef4a7a219149b35f9847596e5c59d4de88b1bf1`.
  - VCS `-git` AUR tracks `git+https://github.com/Lalitmukesh69/smartconnect-Linux.git` with `provides=('smartconnect-linux')` and `conflicts=('smartconnect-linux')`.
- `packaging/arch/make-arch.sh`:
  - Supports both full container `.pkg.tar.zst` builds and `--srcinfo-only` metadata regeneration.
  - Fixes rootless Podman UID mapping via `/proc/self/uid_map` so exported `.pkg.tar.zst`, `.sha256`, and `.SRCINFO` files retain host user ownership (`lalitmukesh:lalitmukesh`).

## Verified

- `bash -n` syntax checks passed on `make-arch.sh`, `packaging/arch/PKGBUILD`, and both AUR `PKGBUILD` + `smartconnect-linux.install` files.
- `./packaging/arch/make-arch.sh` succeeded (`Command exited with code 0`, `1h1m59s` total including cold Arch package download + `24m 33s` release compile):
  - `check()` (`cargo test --frozen --release --workspace`) passed inside `archlinux:latest` with 0 failures (`crosscontrol`: 4 passed; `display`: 42 passed, 17 ignored; `fex`: 27 passed; `files`: 28 passed, 1 ignored; `gui`: 53 passed, 2 ignored; `smartconnect` lib: 48 passed, 1 ignored; `handshake`: 6 passed; `mirror`: 29 passed; `webcam`: 12 passed — 249 passed, 0 failed, 21 ignored).
  - Generated `dist/smartconnect-linux-0.2.0-1-x86_64.pkg.tar.zst` (`16M`) + `.sha256` (`sha256sum -c`: `OK`) and both `1.7K` AUR `.SRCINFO` files.
- Inspected `.pkg.tar.zst` archive (`tar --zstd -tvf` and `.PKGINFO` / `smartconnectd.service` / `.desktop` extraction): confirmed all 8 binaries, rewritten `/usr/bin/` unit and desktop files, icons, metainfo, and Noctalia plugin files without `settings.json`.
- Validated extracted `.desktop` entries (`desktop-file-validate`: OK) and metainfo (`appstreamcli validate --no-net`: `Validation was successful: pedantic: 1`).
- Tested `pacman -Qip` and `pacman -Udd --noconfirm` inside a throwaway `archlinux:latest` container (verified `.PKGINFO` fields, `/usr/bin/smartconnect*` + systemd unit installation, and `.INSTALL` `post_install` output; dependency resolution itself was skipped with `-Udd`, though all Arch `depends`, `makedepends`, and repo `optdepends` resolved cleanly via `pacman -Sp` in `archlinux:latest`).
- Verified against the live `v0.2.0` GitHub tarball (`curl -4`) that `Cargo.lock`, `Cargo.toml`, `LICENSE`, `packaging/systemd/smartconnectd.service`, both `.desktop` files, `dev.smartconnect.Linux.metainfo.xml`, icons, `packaging/README.md`, and `noctalia-plugin/smart-connect/` exist under `smartconnect-Linux-0.2.0/` with SHA-256 `63afa43faff87093f592366f3ef4a7a219149b35f9847596e5c59d4de88b1bf1`.

## Not verified

- Running the built `v0.2.0` AUR release tarball through `makepkg` (only verified `packaging/arch/PKGBUILD` from the current checkout) or building `-git` in a clean Arch chroot (`extra-x86_64-build`).
- Launching installed `/usr/bin/smartconnect*` binaries on a live Arch Linux desktop session or resolving runtime deps with plain `pacman -U` (without `-dd`).
