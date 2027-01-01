#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# Builds the .dmg for Apple Silicon and Intel into releases/.
set -euo pipefail
IFS=$'\n\t'

# shellcheck source=scripts/lib/common.sh
source "$(dirname "${BASH_SOURCE[0]}")/../lib/common.sh"

usage() {
    echo "Usage: $0 [--dev] [--clean]"
    echo "  --dev    Debug build, with the panel that simulates devices"
    echo "  --clean  Delete earlier builds first"
}

PROFILE=release
# Only releases update themselves: that needs a key nobody else has.
FLAGS=(--config '{"bundle":{"createUpdaterArtifacts":false}}')
CLEAN=false

while [[ $# -gt 0 ]]; do
    case "$1" in
        --dev) PROFILE=debug; FLAGS+=(--debug --config src-tauri/tauri.debug.conf.json) ;;
        --clean) CLEAN=true ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
    shift
done

for tool in rustup npm; do
    has "$tool" || fail "$tool not found. Run scripts/setup/install.sh first."
done

cd "$ROOT"
if $CLEAN; then rm -rf src-tauri/target dist releases; fi
mkdir -p releases

# Without it the .dmg is laid out by driving Finder, which needs a logged-in desktop.
export CI=true

build() {
    local target="$1" suffix="$2" dmg
    local bundles="src-tauri/target/$target/$PROFILE/bundle/dmg"

    info "Building for $suffix ($PROFILE)"
    rustup target add "$target"
    rm -rf "$bundles"
    npx tauri build "${FLAGS[@]}" --target "$target" --bundles dmg
    for dmg in "$bundles"/*.dmg; do
        ./scripts/build/dmg-window.sh "$dmg"
        cp "$dmg" "releases/$(basename "$dmg" .dmg)_macos_$suffix.dmg"
    done
}

build aarch64-apple-darwin arm64
build x86_64-apple-darwin x64

success "Done, in $ROOT/releases"
