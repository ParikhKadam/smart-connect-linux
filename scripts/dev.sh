#!/bin/sh
# Fast development loop with Docker instead of the Arch AppImage container. See docs/development.md,
# "Fast loop (Docker)". Two images: the Ubuntu one for the daemon, and an Arch one (same packages as
# the AppImage) for the helper programs, which need GStreamer and friends.
#
#   scripts/dev.sh image                 build the image smartconnect-dev:latest (Ubuntu, daemon)
#   scripts/dev.sh test [cargo args]     cargo test --locked -p smartconnect-linux [args]
#   scripts/dev.sh build [--release]     build smartconnectd for the host -> target-host/smartconnectd
#   scripts/dev.sh run [daemon args]     run target-host/smartconnectd in the foreground (needs
#                                        SMARTCONNECT_DEV_APPDIR; see below)
#   scripts/dev.sh arch-image            build the image smartconnect-arch-dev:latest (Arch, helpers)
#   scripts/dev.sh helpers [--debug] [crate...]
#                                        build helper crates (default: smartconnect-mirror) in the Arch
#                                        image -> target-host/helpers/<crate>. Release profile, like the
#                                        AppImage, unless --debug. Crates: smartconnect-mirror,
#                                        smartconnect-crosscontrol, smartconnect-display,
#                                        smartconnect-webcam, smartconnect-files, smartconnect-fex,
#                                        smartconnect-gui (GTK 4 app; the GUI is not in the default)
#   scripts/dev.sh install-helpers [--force] <squashfs-root> [crate...]
#                                        copy target-host/helpers/<crate> over the same-named program in
#                                        <squashfs-root>/shared/bin (the real binaries; bin/ is a launcher)
#   scripts/dev.sh clean                 remove the volumes smartconnect-dev-cache and
#                                        smartconnect-arch-dev-cache, and target-host/
#
# `run` finds the helper programs and the bundled avahi-publish/xclip in an AppImage extracted with
# `--appimage-extract` (the squashfs-root directory), given as SMARTCONNECT_DEV_APPDIR. It sets
# $SMARTCONNECT_<NAME>_BIN for the helpers it finds there and puts its bin/ on PATH, the same way
# AppRun does; the daemon's own lookup (helpers.rs) does the rest.
#
# install-helpers refuses while a program from that tree is running (it would keep running the old
# binary, and the daemon starts its helpers from the same tree). Stop the daemon, or pass --force.
#
# Only the images, the volumes smartconnect-dev-cache and smartconnect-arch-dev-cache and target-host/
# are touched. The AppImage volume (smartconnect-appimage-cache) and dist/ are never used here.
set -eu

DOCKER="${DOCKER:-docker}"
IMAGE=smartconnect-dev:latest
CACHE_VOLUME=smartconnect-dev-cache
ARCH_IMAGE=smartconnect-arch-dev:latest
ARCH_CACHE_VOLUME=smartconnect-arch-dev-cache
HELPERS="smartconnect-mirror smartconnect-crosscontrol smartconnect-display smartconnect-webcam smartconnect-files smartconnect-fex smartconnect-gui"
root=$(cd "$(dirname "$0")/.." && pwd)
out_dir="$root/target-host"
helpers_dir="$out_dir/helpers"

usage() {
	sed -n '2,/^set -eu/p' "$0" | sed -e '$d' -e 's/^# \{0,1\}//'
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

ensure_arch_image() {
	if ! "$DOCKER" image inspect "$ARCH_IMAGE" >/dev/null 2>&1; then
		echo "==> Image $ARCH_IMAGE is missing; building it (once: it installs the AppImage's packages)"
		build_arch_image
	fi
}

build_arch_image() {
	"$DOCKER" build -f "$root/scripts/dev/Dockerfile.arch" -t "$ARCH_IMAGE" "$root/scripts/dev"
}

# Common container options: repo read-only at /src, cache volume at /cache, host uid/gid so every
# file the container writes (target-host/, the volume's new directories) is owned by the user.
# The volume is $CACHE_VOLUME; cmd_helpers switches it to the Arch one before calling this.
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

# Helper crates are built in the Arch image: their GStreamer, GTK-era and Mesa libraries are the
# ones the AppImage bundles, so the binaries work in an extracted AppImage with the same libraries.
# A separate volume keeps their (large) GStreamer build apart from the daemon's cache.
is_helper() {
	for h in $HELPERS; do
		[ "$h" = "$1" ] && return 0
	done
	return 1
}

cmd_arch_image() {
	need_docker
	build_arch_image
}

cmd_helpers() {
	profile=release
	names=
	for a do
		case "$a" in
			--debug) profile=debug ;;
			--release) profile=release ;;
			-*) echo "helpers: unknown option: $a" >&2; exit 2 ;;
			*)
				is_helper "$a" || { echo "helpers: $a is not a helper crate (one of: $HELPERS)" >&2; exit 2; }
				names="$names $a" ;;
		esac
	done
	[ -n "$names" ] || names=smartconnect-mirror
	need_docker
	ensure_arch_image
	mkdir -p "$helpers_dir"
	# Build to the volume, then copy each binary to /out via a temporary name and mv, so a running
	# helper is never overwritten in place (install-helpers does the same for the AppImage tree).
	CACHE_VOLUME=$ARCH_CACHE_VOLUME
	# shellcheck disable=SC2086
	run_container -v "$helpers_dir":/out "$ARCH_IMAGE" \
		sh -c '
			set -eu
			profile=$1; shift
			flags=
			[ "$profile" = release ] && flags=--release
			pkgs=
			for n do pkgs="$pkgs -p $n"; done
			cargo build --locked $flags $pkgs
			for n do
				cp "$CARGO_TARGET_DIR/$profile/$n" "/out/.$n.tmp"
				mv -f "/out/.$n.tmp" "/out/$n"
			done
		' sh "$profile" $names
	for n in $names; do
		echo "==> $helpers_dir/$n ($profile)"
	done
}

# Refuse to install into a tree that has programs running from it, unless --force. Prints the pids.
# A process from the tree shows the tree's path in its command line (the launcher runs the program
# through the bundled loader, so the path is there, not necessarily in /proc/PID/exe).
running_from() {
	for proc in /proc/[0-9]*; do
		pid=${proc#/proc/}
		[ "$pid" = "$$" ] && continue
		cmd=$(tr '\0' ' ' < "$proc/cmdline" 2>/dev/null) || continue
		case "$cmd" in
			*"$1/"*) echo "$pid" ;;
		esac
	done
}

cmd_install_helpers() {
	force=0
	appdir_arg=
	names=
	for a do
		case "$a" in
			--force) force=1 ;;
			-*) echo "install-helpers: unknown option: $a" >&2; exit 2 ;;
			*)
				if [ -z "$appdir_arg" ]; then
					appdir_arg=$a
				else
					is_helper "$a" || { echo "install-helpers: $a is not a helper crate (one of: $HELPERS)" >&2; exit 2; }
					names="$names $a"
				fi ;;
		esac
	done
	[ -n "$appdir_arg" ] || { echo "install-helpers: give the extracted AppImage (its squashfs-root directory)" >&2; exit 2; }
	[ -n "$names" ] || names=smartconnect-mirror
	appdir=$(cd "$appdir_arg" 2>/dev/null && pwd) || { echo "install-helpers: $appdir_arg is not a directory" >&2; exit 1; }
	[ -d "$appdir/shared/bin" ] || { echo "$appdir/shared/bin not found: not an extracted AppImage?" >&2; exit 1; }
	for n in $names; do
		[ -x "$helpers_dir/$n" ] || { echo "$helpers_dir/$n is missing; run scripts/dev.sh helpers $n first." >&2; exit 1; }
		[ -e "$appdir/shared/bin/$n" ] || { echo "$appdir/shared/bin/$n does not exist: this AppImage has no $n." >&2; exit 1; }
	done
	busy=$(running_from "$appdir")
	if [ -n "$busy" ] && [ "$force" = 0 ]; then
		echo "refusing: programs running from $appdir (pids: $(echo $busy)). They keep the old binaries," >&2
		echo "and the daemon starts its helpers from this tree. Stop the daemon first" >&2
		echo "(systemctl --user stop smartconnectd, or quit the app), or pass --force." >&2
		exit 1
	fi
	for n in $names; do
		dst="$appdir/shared/bin/$n"
		# Temporary name in the same directory, then mv: the replacement is atomic.
		cp "$helpers_dir/$n" "$dst.tmp"
		chmod 755 "$dst.tmp"
		mv -f "$dst.tmp" "$dst"
		echo "==> installed $n into $appdir/shared/bin/"
	done
	[ -z "$busy" ] || echo "note: pids $(echo $busy) still run the old binaries until they restart."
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
	arch_volume_exists=0
	"$DOCKER" volume inspect "$ARCH_CACHE_VOLUME" >/dev/null 2>&1 && arch_volume_exists=1
	dir_exists=0
	[ -e "$out_dir" ] && dir_exists=1
	echo "clean will remove:"
	[ "$volume_exists" = 1 ] && echo "  Docker volume $CACHE_VOLUME (cargo registry and build output)"
	[ "$arch_volume_exists" = 1 ] && echo "  Docker volume $ARCH_CACHE_VOLUME (helper cargo registry and build output)"
	[ "$dir_exists" = 1 ] && echo "  $out_dir (the host binaries)"
	if [ "$volume_exists" = 0 ] && [ "$arch_volume_exists" = 0 ] && [ "$dir_exists" = 0 ]; then
		echo "  nothing: no dev volumes and no target-host/ directory"
		return 0
	fi
	if [ "$volume_exists" = 1 ]; then
		"$DOCKER" volume rm "$CACHE_VOLUME" >/dev/null
		echo "removed volume $CACHE_VOLUME"
	fi
	if [ "$arch_volume_exists" = 1 ]; then
		"$DOCKER" volume rm "$ARCH_CACHE_VOLUME" >/dev/null
		echo "removed volume $ARCH_CACHE_VOLUME"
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
	arch-image) cmd_arch_image ;;
	helpers) need_docker; cmd_helpers "$@" ;;
	install-helpers) cmd_install_helpers "$@" ;;
	clean) need_docker; cmd_clean ;;
	-h|--help|help) usage ;;
	*) echo "unknown subcommand: $cmd" >&2; usage ;;
esac
