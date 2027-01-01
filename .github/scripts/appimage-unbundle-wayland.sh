#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

#
# Un-bundle the Wayland client libraries from the freshly built AppImage(s).
#
# linuxdeploy pulls libwebkit2gtk's transitive libwayland-{client,cursor,egl,server}
# into the AppImage. Those copies come from the build container, which is older than
# the Mesa the *user* is running, so when libEGL_mesa initialises the Wayland platform
# it hits a protocol/ABI mismatch and aborts:
#
#     Could not create default EGL display: EGL_BAD_PARAMETER. Aborting...
#
# The webview never paints and the window stays blank white. This happens inside EGL
# display init, before WebKit ever reads WEBKIT_DISABLE_DMABUF_RENDERER, which is why
# none of the usual WEBKIT_*/GDK_BACKEND/LIBGL_* workarounds have any effect.
#
# libwayland — like libGL/libEGL/libgbm/libdrm, which linuxdeploy already excludes —
# has to come from the running system so it matches the loaded EGL stack. Its soname
# has been frozen for over a decade, so deferring to the host is safe. Only the
# AppImage bundles libraries; the .deb links the system libwayland and is unaffected.
#
# See: https://github.com/armbian/imager/issues/67
#
# Usage: .github/scripts/appimage-unbundle-wayland.sh [bundle-dir]
#
set -euo pipefail

BUNDLE_DIR="${1:-src-tauri/target/release/bundle/appimage}"
ARCH="${ARCH:-$(uname -m)}"

# The runtime ends up inside the published AppImage: a download that changed must stop the build.
APPIMAGETOOL_VERSION="1.9.1"
RUNTIME_VERSION="20251108"
case "$ARCH" in
    x86_64)
        APPIMAGETOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
        RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"
        ;;
    aarch64)
        APPIMAGETOOL_SHA256="f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158"
        RUNTIME_SHA256="00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444"
        ;;
    *)
        echo "ERROR: no pinned appimagetool for $ARCH" >&2
        exit 1
        ;;
esac

fetch() {
    local url="$1" file="$2" sha256="$3"
    curl -fsSL -o "$file" "$url"
    echo "$sha256  $file" | sha256sum -c - >/dev/null
}

if [[ ! -d "$BUNDLE_DIR" ]]; then
    echo "No AppImage bundle directory at $BUNDLE_DIR — nothing to do."
    exit 0
fi

shopt -s nullglob
APPIMAGES=("$BUNDLE_DIR"/*.AppImage)
if [[ ${#APPIMAGES[@]} -eq 0 ]]; then
    echo "No AppImage found in $BUNDLE_DIR — nothing to do."
    exit 0
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

APPIMAGETOOL="$WORK_DIR/appimagetool"
RUNTIME="$WORK_DIR/runtime"
echo "Fetching appimagetool $APPIMAGETOOL_VERSION for $ARCH"
fetch "https://github.com/AppImage/appimagetool/releases/download/$APPIMAGETOOL_VERSION/appimagetool-${ARCH}.AppImage" \
    "$APPIMAGETOOL" "$APPIMAGETOOL_SHA256"
fetch "https://github.com/AppImage/type2-runtime/releases/download/$RUNTIME_VERSION/runtime-${ARCH}" \
    "$RUNTIME" "$RUNTIME_SHA256"
chmod +x "$APPIMAGETOOL"

for APP in "${APPIMAGES[@]}"; do
    echo "==> Repacking $(basename "$APP") without bundled libwayland"

    EXTRACT_DIR="$WORK_DIR/extract"
    rm -rf "$EXTRACT_DIR"
    mkdir -p "$EXTRACT_DIR"
    # Resolve before the cd: realpath inside the subshell would run in $EXTRACT_DIR
    # and fail to find the relative $APP. The AppImage self-extracts, no FUSE needed.
    APP_ABS="$(realpath "$APP")"
    (cd "$EXTRACT_DIR" && "$APP_ABS" --appimage-extract >/dev/null)

    # Path-tolerant, and a no-op if a future linuxdeploy stops bundling these.
    find "$EXTRACT_DIR/squashfs-root" -type f \( \
        -name 'libwayland-client.so.*' -o \
        -name 'libwayland-cursor.so.*' -o \
        -name 'libwayland-egl.so.*' -o \
        -name 'libwayland-server.so.*' \) -print -delete

    # Extraction leaves 0700 directories, which nobody else could read once packed.
    chmod -R u+rwX,go+rX "$EXTRACT_DIR/squashfs-root"

    # --appimage-extract-and-run so appimagetool itself doesn't need FUSE either.
    ARCH="$ARCH" "$APPIMAGETOOL" --appimage-extract-and-run --runtime-file "$RUNTIME" \
        "$EXTRACT_DIR/squashfs-root" "$APP.new" >/dev/null
    mv -f "$APP.new" "$APP"
    chmod +x "$APP"

    echo "    done — $(basename "$APP") now defers libwayland to the host"
done
