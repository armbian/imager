#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# Puts in a .dmg the window save-dmg-window.mjs saved: Tauri asks the Finder for one, and skips that when CI=true.
set -euo pipefail
IFS=$'\n\t'

# shellcheck source=scripts/lib/common.sh
source "$(dirname "${BASH_SOURCE[0]}")/../lib/common.sh"

usage() { echo "Usage: $0 <file.dmg>"; }
setting() { plutil -extract "$1" raw -o - "$ROOT/src-tauri/tauri.conf.json"; }

case "${1:-}" in
    -h|--help) usage; exit 0 ;;
esac
[[ $# -eq 1 ]] || { usage >&2; exit 2; }
[[ -f "$1" && "$1" == *.dmg ]] || fail "$1 is not a .dmg"

DMG="$1"
# Beside the .dmg, so that the last step only changes a name: the old file stays until the new one is whole.
WORK="$(mktemp -d "$(dirname "$DMG")/window.XXXXXX")"
NEW="$WORK/new/$(basename "$DMG")"

# The disk is found by its file: a detach that was stopped can leave it attached without its volume.
cleanup() {
    local disk
    disk="$(hdiutil info 2>/dev/null | awk -v file="/$(basename "$WORK")/open.dmg" 'index($0, file) { ours = 1 } ours && /^\/dev/ { print $1; ours = 0 }')" || true
    [[ -z "$disk" ]] || hdiutil detach "$disk" -force >/dev/null 2>&1 || true
    rm -rf "$WORK"
}
trap cleanup EXIT
# macOS finishes an attach that was stopped, and a volume whose folder is gone stays until a restart.
trap 'sleep 1; exit 1' HUP INT TERM

# Newer macOS warns at every call, so its words are shown only when it fails.
image() {
    local words
    words="$(hdiutil "$@" 2>&1)" || fail "hdiutil $1: $words"
}

NAME="$(setting productName)"
BACKGROUND=".background/$(basename "$(setting bundle.macOS.dmg.background)")"
VOLUME="$WORK/volumes/$NAME"

mkdir "$WORK/volumes" "$WORK/new"
image convert "$DMG" -format UDRW -o "$WORK/open.dmg"
image attach "$WORK/open.dmg" -nobrowse -noautoopen -mountroot "$WORK/volumes"
# The saved window finds its background by these names, and opens white without it.
[[ -f "$VOLUME/$BACKGROUND" ]] || fail "$DMG has no $BACKGROUND on a disk named $NAME"
cp "$ROOT/src-tauri/dmg-window.DS_Store" "$VOLUME/.DS_Store"

# macOS can hold a new volume for a few seconds, and in the first one it writes a folder of its own there.
for pause in 1 2 4 8; do
    sleep "$pause"
    rm -rf "$VOLUME/.fseventsd"
    if hdiutil detach "$VOLUME" >/dev/null 2>&1; then break; fi
done
[[ ! -e "$VOLUME/$BACKGROUND" ]] || fail "$VOLUME is still in use"
image convert "$WORK/open.dmg" -format UDZO -imagekey zlib-level=9 -o "$NEW"

if codesign --display "$DMG" >/dev/null 2>&1; then
    [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]] || fail "$DMG was signed: set APPLE_SIGNING_IDENTITY to sign it again"
    codesign --force --sign "$APPLE_SIGNING_IDENTITY" "$NEW"
fi
mv "$NEW" "$DMG"

success "$(basename "$DMG") has its window"
