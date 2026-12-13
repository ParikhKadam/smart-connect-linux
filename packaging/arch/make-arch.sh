#!/usr/bin/env bash
# Builds the Arch Linux package (.pkg.tar.zst) from this checkout in a throwaway Arch container
# and generates AUR .SRCINFO files.
#
#   packaging/arch/make-arch.sh [--srcinfo-only]
#
# Options:
#   --srcinfo-only  Only generate AUR .SRCINFO files (no pacman install or Rust build).
#
# Outputs:
#   dist/smartconnect-linux-<pkgver>-<pkgrel>-x86_64.pkg.tar.zst (+ .sha256)  [full build]
#   packaging/arch/aur/smartconnect-linux/.SRCINFO
#   packaging/arch/aur/smartconnect-linux-git/.SRCINFO
set -euo pipefail

SRCINFO_ONLY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --srcinfo-only)
      SRCINFO_ONLY=1
      shift
      ;;
    -h|--help)
      sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      echo "Usage: $0 [--srcinfo-only]" >&2
      exit 2
      ;;
  esac
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DIST_DIR="$ROOT/dist"
mkdir -p "$DIST_DIR/.srcinfo"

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

CONTAINER_ARGS=(
  run --rm --network=host --security-opt label=disable
  -e "HOST_UID=$(id -u)"
  -e "HOST_GID=$(id -g)"
  -e "SRCINFO_ONLY=$SRCINFO_ONLY"
  -v "$ROOT":/src:ro
  -v "$DIST_DIR":/out
)
if [ "$SRCINFO_ONLY" -eq 0 ]; then
  CONTAINER_ARGS+=(-v smartconnect-arch-cache:/cache)
fi

"$CONTAINER_CMD" "${CONTAINER_ARGS[@]}" \
  archlinux:latest \
  bash -c '
    set -euo pipefail
    IS_REAL_ROOT=0
    if [ "$(awk '\''NR==1{print $2}'\'' /proc/self/uid_map)" = "0" ]; then
      IS_REAL_ROOT=1
    fi

    mkdir -p /build/.srcinfo-out /out/.srcinfo

    if [ "$SRCINFO_ONLY" -eq 0 ]; then
      echo "==> Configuring IPv4 pacman downloader and installing Arch build tools"
      mkdir -p /cache/pacman /cache/cargo /cache/target
      sed -i "s|^#XferCommand = /usr/bin/curl.*|XferCommand = /usr/bin/curl -4 --retry 3 --retry-delay 2 -sSL -C - -f -o %o %u|" /etc/pacman.conf
      for attempt in 1 2 3; do
        pacman -Syu --noconfirm --needed --cachedir /cache/pacman \
          base-devel git cargo pkgconf \
          avahi dbus glib2 glibc gst-plugins-bad gst-plugins-bad-libs \
          gst-plugins-base-libs gst-plugins-good gstreamer gtk4 \
          hicolor-icon-theme libadwaita libgcc libnice pango && break
        echo "pacman attempt $attempt failed, retrying..." >&2
        sleep 2
      done

      echo "==> Copying checkout (excluding target, dist, .git)"
      (cd /src && tar --exclude=./target --exclude="*/target" --exclude=./dist \
        --exclude=./.git --exclude=./noctalia-plugin/smart-connect/settings.json -cf - .) \
        | tar -xf - -C /build
    else
      echo "==> Copying AUR metadata only (--srcinfo-only)"
      mkdir -p /build/packaging/arch
      cp -a /src/packaging/arch/aur /build/packaging/arch/aur
    fi

    id -u builder >/dev/null 2>&1 || useradd -m -s /bin/bash builder
    chown -R builder:builder /build
    if [ "$SRCINFO_ONLY" -eq 0 ]; then
      chown -R builder:builder /cache
    fi

    su - builder -c "
      set -euo pipefail
      echo \"==> Generating AUR .SRCINFO files\"
      cd /build/packaging/arch/aur/smartconnect-linux
      makepkg --printsrcinfo > /build/.srcinfo-out/smartconnect-linux.SRCINFO
      cd /build/packaging/arch/aur/smartconnect-linux-git
      makepkg --printsrcinfo > /build/.srcinfo-out/smartconnect-linux-git.SRCINFO

      if [ \"$SRCINFO_ONLY\" -eq 0 ]; then
        export CARGO_HOME=/cache/cargo
        export CARGO_TARGET_DIR=/cache/target
        export PKGDEST=/build/pkgout
        mkdir -p \"\$PKGDEST\"

        echo \"==> Building Arch package from checkout\"
        cd /build/packaging/arch
        makepkg -s --noconfirm
      fi
    "

    cp -f /build/.srcinfo-out/smartconnect-linux.SRCINFO /out/.srcinfo/smartconnect-linux.SRCINFO
    cp -f /build/.srcinfo-out/smartconnect-linux-git.SRCINFO /out/.srcinfo/smartconnect-linux-git.SRCINFO
    if [ "$IS_REAL_ROOT" -eq 1 ]; then
      chown -R "${HOST_UID}:${HOST_GID}" /out/.srcinfo
    fi

    if [ "$SRCINFO_ONLY" -eq 0 ]; then
      for f in /build/pkgout/*.pkg.tar*; do
        base="$(basename "$f")"
        cp -f "$f" "/out/$base"
        (cd /out && sha256sum "$base" > "$base.sha256")
        if [ "$IS_REAL_ROOT" -eq 1 ]; then
          chown "${HOST_UID}:${HOST_GID}" "/out/$base" "/out/$base.sha256"
        fi
      done
    fi
  '

cp -f "$DIST_DIR/.srcinfo/smartconnect-linux.SRCINFO" "$ROOT/packaging/arch/aur/smartconnect-linux/.SRCINFO"
cp -f "$DIST_DIR/.srcinfo/smartconnect-linux-git.SRCINFO" "$ROOT/packaging/arch/aur/smartconnect-linux-git/.SRCINFO"
rm -rf "$DIST_DIR/.srcinfo"

if [ "$SRCINFO_ONLY" -eq 1 ]; then
  echo "==> AUR .SRCINFO generation complete:"
  ls -lh "$ROOT"/packaging/arch/aur/*/.SRCINFO
else
  echo "==> Arch build complete:"
  ls -lh "$DIST_DIR"/*.pkg.tar* "$ROOT"/packaging/arch/aur/*/.SRCINFO
fi
