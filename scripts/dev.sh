#!/bin/sh
# Fast development loop for the daemon (smartconnectd), with Docker instead of the Arch AppImage
# container. See docs/development.md, "Fast loop (Docker)".
#
#   scripts/dev.sh image                 build the image smartconnect-dev:latest
#   scripts/dev.sh test [cargo args]     cargo test --locked -p smartconnect-linux [args]
#   scripts/dev.sh build [--release]     build smartconnectd for the host -> target-host/smartconnectd
#   scripts/dev.sh run [daemon args]     run target-host/smartconnectd in the foreground (needs
#                                        SMARTCONNECT_DEV_APPDIR; see below)
#   scripts/dev.sh clean                 remove the volume smartconnect-dev-cache and target-host/
#
# `run` finds the helper programs and the bundled avahi-publish/xclip in an AppImage extracted with
# `--appimage-extract` (the squashfs-root directory), given as SMARTCONNECT_DEV_APPDIR. It sets
# $SMARTCONNECT_<NAME>_BIN for the helpers it finds there and puts its bin/ on PATH, the same way
# AppRun does; the daemon's own lookup (helpers.rs) does the rest.
#
# Only the image, the volume smartconnect-dev-cache and target-host/ are touched. The AppImage
# volume (smartconnect-appimage-cache) and dist/ are never used here.
set -eu

DOCKER="${DOCKER:-docker}"
IMAGE=smartconnect-dev:latest
CACHE_VOLUME=smartconnect-dev-cache
root=$(cd "$(dirname "$0")/.." && pwd)
out_dir="$root/target-host"

usage() {
	sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'
	exit 2
}

need_docker() {
	command -v "$DOCKER" >/dev/null 2>&1 || { echo "$DOCKER was not found." >&2; exit 1; }
}

ensure_image() {
	if ! "$DOCKER" image inspect "$IMAGE" >/dev/null 2>&1; then
		echo "==> Image $IMAGE is missing; building it"
		build_image
	fi
}

build_image() {
	"$DOCKER" build -t "$IMAGE" "$root/scripts/dev"
}

# Common container options: repo read-only at /src, cache volume at /cache, host uid/gid so every
# file the container writes (target-host/, the volume's new directories) is owned by the user.
run_container() {
	"$DOCKER" run --rm --network=host \
		--user "$(id -u):$(id -g)" \
		-e HOME=/tmp \
		-e CARGO_HOME=/cache/cargo \
		-e CARGO_TARGET_DIR=/cache/target \
		-v "$root":/src:ro \
		-v "$CACHE_VOLUME":/cache \
		-w /src \
		"$@"
}

cmd_test() {
	need_docker
	ensure_image
	run_container "$IMAGE" cargo test --locked -p smartconnect-linux "$@"
}

cmd_build() {
	profile=debug
	release_flag=
	for a do
		case "$a" in
			--release) profile=release; release_flag=--release ;;
			*) echo "build: unknown option: $a" >&2; exit 2 ;;
		esac
	done
	need_docker
	ensure_image
	mkdir -p "$out_dir"
	# Build to the cache volume, then copy: target-host/ holds only the binary. The copy goes via a
	# temporary name and mv, so a running smartconnectd is never overwritten in place.
	run_container -e SC_PROFILE="$profile" -v "$out_dir":/out "$IMAGE" \
		sh -c 'cargo build --locked -p smartconnect-linux --bin smartconnectd "$@" \
			&& cp "$CARGO_TARGET_DIR/$SC_PROFILE/smartconnectd" /out/.smartconnectd.tmp \
			&& mv -f /out/.smartconnectd.tmp /out/smartconnectd' sh $release_flag
	echo "==> $out_dir/smartconnectd ($profile)"
}

cmd_run() {
	bin="$out_dir/smartconnectd"
	case "${1:-}" in
		-h|--help|-V|--version)
			# Nothing to set up for these: they never start the daemon.
			exec "$bin" "$@" ;;
	esac
	[ -x "$bin" ] || { echo "$bin is missing; run scripts/dev.sh build first." >&2; exit 1; }
	appdir="${SMARTCONNECT_DEV_APPDIR:-}"
	if [ -z "$appdir" ]; then
		echo "Set SMARTCONNECT_DEV_APPDIR to an extracted AppImage (the squashfs-root directory)," >&2
		echo "for example: SMARTCONNECT_DEV_APPDIR=/path/to/squashfs-root scripts/dev.sh run" >&2
		exit 1
	fi
	[ -d "$appdir/bin" ] || { echo "$appdir/bin not found: not an extracted AppImage?" >&2; exit 1; }
	appdir=$(cd "$appdir" && pwd)

	# Same as AppRun: the bundled programs are on PATH (avahi-publish, xclip, wl-copy, ...).
	PATH="$appdir/bin:$PATH"
	export PATH APPDIR="$appdir"
	# The daemon's helper lookup (src/helpers.rs) tries $SMARTCONNECT_<NAME>_BIN first.
	for pair in MIRROR:smartconnect-mirror CROSSCONTROL:smartconnect-crosscontrol \
		DISPLAY:smartconnect-display WEBCAM:smartconnect-webcam; do
		var=SMARTCONNECT_${pair%%:*}_BIN
		name=${pair#*:}
		if [ -x "$appdir/bin/$name" ]; then
			export "$var=$appdir/bin/$name"
		else
			echo "note: $name not in $appdir/bin; the daemon will look for it on PATH" >&2
		fi
	done
	export RUST_LOG="${RUST_LOG:-info}"
	exec "$bin" "$@"
}

cmd_clean() {
	volume_exists=0
	"$DOCKER" volume inspect "$CACHE_VOLUME" >/dev/null 2>&1 && volume_exists=1
	dir_exists=0
	[ -e "$out_dir" ] && dir_exists=1
	echo "clean will remove:"
	[ "$volume_exists" = 1 ] && echo "  Docker volume $CACHE_VOLUME (cargo registry and build output)"
	[ "$dir_exists" = 1 ] && echo "  $out_dir (the host binary)"
	if [ "$volume_exists" = 0 ] && [ "$dir_exists" = 0 ]; then
		echo "  nothing: no $CACHE_VOLUME volume and no target-host/ directory"
		return 0
	fi
	if [ "$volume_exists" = 1 ]; then
		"$DOCKER" volume rm "$CACHE_VOLUME" >/dev/null
		echo "removed volume $CACHE_VOLUME"
	fi
	if [ "$dir_exists" = 1 ]; then
		rm -rf "$out_dir"
		echo "removed $out_dir"
	fi
}

[ $# -ge 1 ] || usage
cmd=$1
shift
case "$cmd" in
	image) need_docker; build_image ;;
	test) cmd_test "$@" ;;
	build) cmd_build "$@" ;;
	run) cmd_run "$@" ;;
	clean) need_docker; cmd_clean ;;
	-h|--help|help) usage ;;
	*) echo "unknown subcommand: $cmd" >&2; usage ;;
esac
