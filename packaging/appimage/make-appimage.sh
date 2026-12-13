#!/bin/sh
# Builds dist/Smart_Connect-<version>-x86_64.AppImage in a throwaway Arch Linux container.
#
#   packaging/appimage/make-appimage.sh
#
# Needs Docker (or Podman: DOCKER=podman). The checkout is mounted read-only; Rust, cargo and the
# build output are kept in the volume "smartconnect-appimage-cache" so rebuilds are quick
# (`docker volume rm smartconnect-appimage-cache` frees the space). See docs/installation.md.
set -eu

DOCKER="${DOCKER:-}"
if [ -z "$DOCKER" ]; then
	if command -v docker >/dev/null 2>&1; then
		DOCKER=docker
	elif command -v podman >/dev/null 2>&1; then
		DOCKER=podman
	else
		echo "Neither docker nor podman was found." >&2
		exit 1
	fi
fi
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/dist"

"$DOCKER" run --rm --network=host --security-opt label=disable \
	-e CI=1 -e SMARTCONNECT_PACMAN_MIRROR -e HOST_UID="$(id -u)" -e HOST_GID="$(id -g)" \
	-v "$root":/src:ro \
	-v "$root/dist":/out \
	-v smartconnect-appimage-cache:/cache \
	archlinux:latest \
	sh /src/packaging/appimage/build-in-container.sh

for f in "$root"/dist/*.AppImage; do
	[ -f "$f" ] || continue
	(cd "$root/dist" && sha256sum "$(basename "$f")" > "$(basename "$f").sha256")
done
