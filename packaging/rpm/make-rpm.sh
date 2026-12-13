#!/usr/bin/env bash
# Builds the RPM (.rpm) and COPR-ready source RPM (.src.rpm) on an RPM-based host (Fedora/openSUSE).
#
#   packaging/rpm/make-rpm.sh
#
# Outputs:
#   dist/smartconnect-linux-<version>-<release>.<dist>.<arch>.rpm (+ .sha256)
#   dist/smartconnect-linux-<version>-<release>.<dist>.src.rpm (+ .sha256)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SPEC="$ROOT/packaging/rpm/smartconnect-linux.spec"
DIST_DIR="$ROOT/dist"
mkdir -p "$DIST_DIR"

command -v rpmbuild >/dev/null 2>&1 || { echo "rpmbuild not found (install rpm-build)" >&2; exit 1; }
command -v cargo >/dev/null 2>&1 || { echo "cargo not found" >&2; exit 1; }

VERSION="$(awk -F'"' '/^version/ {print $2; exit}' "$ROOT/Cargo.toml")"
# Use ~/.cache so the buildroot is on disk (not small tmpfs /tmp) and has no spaces or parentheses.
CACHE_BASE="${XDG_CACHE_HOME:-$HOME/.cache}"
mkdir -p "$CACHE_BASE"
STAGE="$(mktemp -d "$CACHE_BASE/smartconnect-rpm.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT

TOPDIR="$STAGE/rpmbuild"
mkdir -p "$TOPDIR"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
cp -f "$SPEC" "$TOPDIR/SPECS/smartconnect-linux.spec"

SRC_TREE="$STAGE/smartconnect-Linux-${VERSION}"
mkdir -p "$SRC_TREE"
echo "==> Packaging source tree (excluding target, dist, .git)"
(cd "$ROOT" && tar --exclude=./target --exclude="*/target" --exclude=./dist \
  --exclude=./.git --exclude=./packaging/rpm/.staging'*' --exclude=./packaging/deb/.staging'*' \
  --exclude=./noctalia-plugin/smart-connect/settings.json -cf - .) \
  | tar -xf - -C "$SRC_TREE"

echo "==> Vendoring Cargo crates for offline SRPM/COPR reproducibility"
(cd "$SRC_TREE" && cargo vendor --offline --locked vendor >/dev/null || cargo vendor --locked vendor >/dev/null)
XZ_OPT="-T0" tar -C "$SRC_TREE" -cJf "$TOPDIR/SOURCES/smartconnect-linux-${VERSION}-vendor.tar.xz" vendor
rm -rf "$SRC_TREE/vendor"

tar -C "$STAGE" -czf "$TOPDIR/SOURCES/smartconnect-linux-${VERSION}.tar.gz" "smartconnect-Linux-${VERSION}"

echo "==> Running rpmbuild -ba"
rpmbuild --define "_topdir $TOPDIR" -ba "$TOPDIR/SPECS/smartconnect-linux.spec"

echo "==> Copying RPMs to $DIST_DIR"
for f in "$TOPDIR"/RPMS/*/*.rpm "$TOPDIR"/SRPMS/*.src.rpm; do
  [ -f "$f" ] || continue
  base="$(basename "$f")"
  cp -f "$f" "$DIST_DIR/$base"
  (cd "$DIST_DIR" && sha256sum "$base" > "$base.sha256")
done

ls -lh "$DIST_DIR"/*.rpm*
