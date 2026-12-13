#!/usr/bin/env bash
# Builds the Smart Connect standalone Flatpak bundle (.flatpak) and ostree repo.
#
#   packaging/flatpak/make-flatpak.sh
#
# Creates:
#   dist/Smart_Connect-<version>-x86_64.flatpak (+ .sha256)
#   dist/dev.smartconnect.Linux.flatpak
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
MANIFEST="$ROOT/packaging/flatpak/dev.smartconnect.Linux.json"
DIST_DIR="$ROOT/dist"
REPO_DIR="$DIST_DIR/flatpak-repo"
BUILD_DIR="$DIST_DIR/flatpak-build"
APP_ID="dev.smartconnect.Linux"
VERSION="$(awk -F'"' '/^version/ {print $2; exit}' "$ROOT/Cargo.toml")"
BUNDLE_NAME="Smart_Connect-${VERSION}-x86_64.flatpak"

mkdir -p "$DIST_DIR"

say() { printf '\033[1;34m==>\033[0m %s\n' "$*"; }
ok()  { printf '\033[1;32m[ok]\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m[!]\033[0m %s\n' "$*"; }
die() { printf '\033[1;31m[x]\033[0m %s\n' "$*" >&2; exit 1; }

if command -v flatpak-builder >/dev/null 2>&1; then
  say "Building Flatpak locally using host flatpak-builder"

  if ! flatpak info org.gnome.Sdk//50 >/dev/null 2>&1 \
    || ! flatpak info org.freedesktop.Sdk.Extension.rust-stable//25.08 >/dev/null 2>&1; then
    say "Installing org.gnome.Platform//50, Sdk//50, and rust-stable//25.08..."
    flatpak install -y --user flathub \
      org.gnome.Platform//50 \
      org.gnome.Sdk//50 \
      org.freedesktop.Sdk.Extension.rust-stable//25.08 || true
  fi

  flatpak-builder --force-clean --user --install-deps-from=flathub \
    --repo="$REPO_DIR" "$BUILD_DIR" "$MANIFEST"

  say "Exporting standalone Flatpak bundle to $DIST_DIR/$BUNDLE_NAME"
  flatpak build-bundle "$REPO_DIR" "$DIST_DIR/$BUNDLE_NAME" "$APP_ID"
  cp -f "$DIST_DIR/$BUNDLE_NAME" "$DIST_DIR/$APP_ID.flatpak"
  (cd "$DIST_DIR" && sha256sum "$BUNDLE_NAME" > "$BUNDLE_NAME.sha256")

  ok "Flatpak bundle successfully created:"
  echo "    $DIST_DIR/$BUNDLE_NAME"
  echo "    $DIST_DIR/$APP_ID.flatpak"
  exit 0
fi

CONTAINER_CMD="${DOCKER:-}"
if [ -z "$CONTAINER_CMD" ]; then
  if command -v podman >/dev/null 2>&1; then
    CONTAINER_CMD="podman"
  elif command -v docker >/dev/null 2>&1; then
    CONTAINER_CMD="docker"
  fi
fi

if [ -n "$CONTAINER_CMD" ]; then
  say "flatpak-builder not found on host; building inside $CONTAINER_CMD container"
  BUILDER_IMAGE="localhost/smartconnect-flatpak-builder:f44"
  if ! "$CONTAINER_CMD" image exists "$BUILDER_IMAGE" >/dev/null 2>&1; then
    say "Preparing cached builder image ($BUILDER_IMAGE)"
    "$CONTAINER_CMD" build --network=host -t "$BUILDER_IMAGE" "$ROOT/packaging/flatpak"
  fi

  CACHE_BASE="${XDG_CACHE_HOME:-$HOME/.cache}"
  mkdir -p "$CACHE_BASE"
  VENDOR_TMP="$(mktemp -d "$CACHE_BASE/smartconnect-fp-vendor.XXXXXX")"
  trap 'rm -rf "$VENDOR_TMP"' EXIT
  if command -v cargo >/dev/null 2>&1; then
    say "Vendoring cached Cargo crates offline for flatpak-builder"
    (cd "$ROOT" && cargo vendor --offline --locked "$VENDOR_TMP/vendor" >/dev/null)
  fi

  "$CONTAINER_CMD" run --rm --privileged --network=host --security-opt label=disable \
    -e HOST_UID="$(id -u)" -e HOST_GID="$(id -g)" \
    -v "$ROOT":/src:ro \
    -v "$VENDOR_TMP":/vendor_in:ro \
    -v "$DIST_DIR":/out \
    -v smartconnect-flatpak-cache:/cache \
    "$BUILDER_IMAGE" \
    bash -c "
      set -euo pipefail
      rm -rf /build
      mkdir -p /build /cache/xdg-data /cache/builder /cache/flatpak-build
      (cd /src && tar --exclude=./target --exclude='*/target' --exclude=./dist \
        --exclude=./.git --exclude=./noctalia-plugin/smart-connect/settings.json -cf - .) \
        | tar -xf - -C /build
      if [ -d /vendor_in/vendor ]; then
        cp -a /vendor_in/vendor /build/vendor
        mkdir -p /build/.cargo
        printf '[source.crates-io]\nreplace-with = \"vendored-sources\"\n\n[source.vendored-sources]\ndirectory = \"vendor\"\n' > /build/.cargo/config.toml
      fi
      export XDG_DATA_HOME=/cache/xdg-data
      flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
      if ! flatpak info --user org.gnome.Sdk//50 >/dev/null 2>&1 \
        || ! flatpak info --user org.freedesktop.Sdk.Extension.rust-stable//25.08 >/dev/null 2>&1; then
        flatpak install --user -y --noninteractive flathub \
          org.gnome.Platform//50 \
          org.gnome.Sdk//50 \
          org.freedesktop.Sdk.Extension.rust-stable//25.08
      fi
      flatpak-builder --force-clean --disable-rofiles-fuse --user --state-dir=/cache/builder \
        --repo=/out/flatpak-repo /cache/flatpak-build /build/packaging/flatpak/dev.smartconnect.Linux.json
      flatpak build-bundle /out/flatpak-repo /out/$BUNDLE_NAME $APP_ID
      cp -f /out/$BUNDLE_NAME /out/$APP_ID.flatpak
      (cd /out && sha256sum $BUNDLE_NAME > $BUNDLE_NAME.sha256)
      if [ \"\$(awk 'NR==1{print \$2}' /proc/self/uid_map)\" = \"0\" ]; then
        chown -R \${HOST_UID}:\${HOST_GID} /out
      fi
    "
  ok "Flatpak bundle successfully created: $DIST_DIR/$BUNDLE_NAME"
  exit 0
fi

die "Neither flatpak-builder nor podman/docker was found. Please install flatpak-builder or podman."
