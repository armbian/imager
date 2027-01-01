#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# Builds the .deb for x64 and ARM64 into releases/, with Docker.
set -euo pipefail
IFS=$'\n\t'

# shellcheck source=scripts/lib/common.sh
source "$(dirname "${BASH_SOURCE[0]}")/../lib/common.sh"

usage() {
    echo "Usage: $0 [--x64 | --arm64] [--dev] [--clean]"
    echo "  --x64, --arm64  Build only this one. The one that isn't yours is slow"
    echo "  --dev           Debug build, with the panel that simulates devices"
    echo "  --clean         Delete earlier builds first"
}

PROFILE=release
# Only releases update themselves: that needs a key nobody else has.
FLAGS=(--config '{"bundle":{"createUpdaterArtifacts":false}}')
ARCHS=(x64 arm64)
CLEAN=false

while [[ $# -gt 0 ]]; do
    case "$1" in
        --x64) ARCHS=(x64) ;;
        --arm64) ARCHS=(arm64) ;;
        --dev) PROFILE=debug; FLAGS+=(--debug --config src-tauri/tauri.debug.conf.json) ;;
        --clean) CLEAN=true ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
    shift
done

has docker || fail "Docker not found: https://docs.docker.com/get-docker/"

cd "$ROOT"
if $CLEAN; then rm -rf src-tauri/target dist releases; fi
mkdir -p releases

build() {
    local arch="$1" platform deb
    local target="src-tauri/target/linux-$arch"
    local bundles="$target/$PROFILE/bundle/deb"
    case "$arch" in
        x64) platform=linux/amd64 ;;
        arm64) platform=linux/arm64 ;;
    esac

    info "Building for $arch ($PROFILE)"
    rm -rf "$bundles"
    # node_modules gets a volume of its own: npm ci must not replace yours with the ones for Linux.
    docker run --rm --platform "$platform" \
        -v "$ROOT:/app" -v /app/node_modules -w /app \
        -e CARGO_TARGET_DIR="/app/$target" \
        "node:$(<.nvmrc)-bookworm-slim" \
        bash -euo pipefail -c '
            apt-get update
            apt-get install -y build-essential curl libayatana-appindicator3-dev libgtk-3-dev \
                librsvg2-dev libssl-dev libwebkit2gtk-4.1-dev patchelf pkg-config
            curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
            . "$HOME/.cargo/env"
            npm ci
            npx tauri build --bundles deb "$@"
        ' build "${FLAGS[@]}"
    for deb in "$bundles"/*.deb; do
        cp "$deb" "releases/$(basename "$deb" .deb)_linux_$arch.deb"
    done
}

for arch in "${ARCHS[@]}"; do build "$arch"; done

success "Done, in $ROOT/releases"
