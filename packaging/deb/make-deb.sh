#!/usr/bin/env bash
# Builds the Debian/Ubuntu .deb package in a debian:trixie container using cargo-deb.
#
#   packaging/deb/make-deb.sh
#
# Targets Debian 13 (Trixie) / Ubuntu 25.04+ (GTK >= 4.18, libadwaita >= 1.7, glibc >= 2.41).
# Outputs:
#   dist/smartconnect-linux_<version>-1_amd64.deb (+ .sha256)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DIST_DIR="$ROOT/dist"
mkdir -p "$DIST_DIR"

CONTAINER_CMD="${DOCKER:-}"
if [ -z "$CONTAINER_CMD" ]; then
  if command -v podman >/dev/null 2>&1; then
    CONTAINER_CMD="podman"
  elif command -v docker >/dev/null 2>&1; then
    CONTAINER_CMD="docker"
  else
    echo "Neither podman nor docker was found." >&2
    exit 1
  fi
fi

"$CONTAINER_CMD" run --rm --network=host --security-opt label=disable \
  -e HOST_UID="$(id -u)" -e HOST_GID="$(id -g)" \
  -v "$ROOT":/src:ro \
  -v "$DIST_DIR":/out \
  -v smartconnect-deb-cache:/cache \
  debian:trixie \
  bash -c '
    set -euo pipefail
    export DEBIAN_FRONTEND=noninteractive

    echo "==> Installing Debian Trixie build dependencies"
    echo '\''Acquire::ForceIPv4 "true";'\'' > /etc/apt/apt.conf.d/99force-ipv4
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends \
      ca-certificates curl build-essential pkg-config dpkg-dev \
      libdbus-1-dev libwayland-dev libgtk-4-dev libadwaita-1-dev \
      libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
      libgstreamer-plugins-bad1.0-dev >/dev/null

    export RUSTUP_HOME=/cache/rustup
    export CARGO_HOME=/cache/cargo
    export CARGO_TARGET_DIR=/cache/target
    export PATH="$CARGO_HOME/bin:$PATH"

    if ! command -v rustc >/dev/null 2>&1; then
      echo "==> Installing Rust toolchain via rustup"
      for attempt in 1 2 3; do
        curl -4 -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable && break
        echo "rustup attempt $attempt failed, retrying in 3s..." >&2
        sleep 3
      done
    else
      rustup update stable >/dev/null 2>&1 || true
    fi

    if ! command -v cargo-deb >/dev/null 2>&1; then
      echo "==> Installing cargo-deb"
      for attempt in 1 2 3; do
        cargo install cargo-deb --locked && break
        echo "cargo-deb install attempt $attempt failed, retrying in 3s..." >&2
        sleep 3
      done
    fi

    echo "==> Copying checkout (excluding target, dist, .git)"
    rm -rf /build && mkdir -p /build
    (cd /src && tar --exclude=./target --exclude="*/target" --exclude=./dist \
      --exclude=./.git --exclude=./noctalia-plugin/smart-connect/settings.json -cf - .) \
      | tar -xf - -C /build
    cd /build

    echo "==> Staging rewritten unit, desktop entries, and Noctalia plugin"
    stage="packaging/deb/.staging"
    mkdir -p "$stage/noctalia-plugin/smart-connect"
    sed -e "s|%h/\\.local/bin/|/usr/bin/|g" \
      -e "s|%h/\\.local/share/doc/smartconnect-linux/|/usr/share/doc/smartconnect-linux/|g" \
      packaging/systemd/smartconnectd.service > "$stage/smartconnectd.service"
    sed "s|^Exec=smartconnect-gui|Exec=/usr/bin/smartconnect-gui|" \
      packaging/dev.smartconnect.Linux.desktop > "$stage/dev.smartconnect.Linux.desktop"
    sed "s|^Exec=smartconnect-display|Exec=/usr/bin/smartconnect-display|" \
      packaging/dev.smartconnect.Display.desktop > "$stage/dev.smartconnect.Display.desktop"
    cp -a noctalia-plugin/smart-connect/. "$stage/noctalia-plugin/smart-connect/"
    rm -f "$stage/noctalia-plugin/smart-connect/settings.json"
    chmod 755 packaging/deb/postinst packaging/deb/postrm

    echo "==> Building workspace release binaries"
    cargo build --release --workspace --locked

    echo "==> Building .deb package with cargo-deb"
    deb_path="$(cargo deb --no-build --no-strip -p smartconnect-linux -o /out)"
    base="$(basename "$deb_path")"
    (cd /out && sha256sum "$base" > "$base.sha256")
    chown "${HOST_UID}:${HOST_GID}" "/out/$base" "/out/$base.sha256"
  '

echo "==> Debian build complete:"
ls -lh "$DIST_DIR"/*.deb*
