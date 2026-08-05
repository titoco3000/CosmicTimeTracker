#!/usr/bin/env bash
# Fallback for building this applet WITHOUT sudo access.
#
# The normal, recommended setup is just:
#
#   sudo dnf install wayland-devel libxkbcommon-devel mesa-libEGL-devel \
#       fontconfig-devel freetype-devel expat-devel
#
# If you can't use sudo (e.g. a sandboxed dev environment), this script
# downloads the same -devel RPMs as an unprivileged user (`dnf5 download`
# needs no root) and extracts them into a local sysroot under
# .dev-sysroot/, then tells you what env vars to export so `cargo build`
# picks them up via PKG_CONFIG_SYSROOT_DIR.
#
# Don't leave these env vars set permanently on a machine where you *can*
# run the sudo command above — PKG_CONFIG_SYSROOT_DIR applies to every
# .pc file pkg-config resolves in a build, not just the ones this script
# provides, so it's a scoped workaround, not something to bake into
# .cargo/config.toml for everyone.

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RPM_DIR="$ROOT_DIR/.dev-sysroot-rpms"
SYSROOT="$ROOT_DIR/.dev-sysroot"

PACKAGES=(
    wayland-devel
    libxkbcommon-devel
    mesa-libEGL-devel
    fontconfig-devel
    freetype-devel
    expat-devel
)

mkdir -p "$RPM_DIR" "$SYSROOT"

echo "==> Downloading devel packages (no root required)..."
dnf5 download --resolve --destdir="$RPM_DIR" "${PACKAGES[@]}"

echo "==> Extracting into $SYSROOT ..."
(
    cd "$SYSROOT"
    for f in "$RPM_DIR"/*.x86_64.rpm; do
        rpm2cpio "$f" | cpio -idmu --quiet
    done
)

echo "==> Repointing unversioned .so symlinks at real system libraries..."
cd "$SYSROOT/usr/lib64"
for f in *.so; do
    [ -L "$f" ] && [ ! -e "$f" ] || continue
    name="${f%.so}"
    # Find the real versioned library this symlink is meant to point at.
    real=$(ldconfig -p | awk -v n="$name.so." '$1 ~ ("^"n) {print $NF; exit}')
    if [ -z "$real" ]; then
        echo "  WARNING: no system match for $f — leaving as-is" >&2
        continue
    fi
    ln -sf "$real" "$f"
    echo "  fixed $f -> $real"
done

cat <<EOF

==> Done. Before running cargo, export:

    export PKG_CONFIG_SYSROOT_DIR="$SYSROOT"
    export PKG_CONFIG_PATH="$SYSROOT/usr/lib64/pkgconfig:$SYSROOT/usr/share/pkgconfig"

EOF
