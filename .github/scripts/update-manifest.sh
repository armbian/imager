#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# Writes latest.json, which the installed apps read to update. Usage: update-manifest.sh <tag> <owner/repository> > latest.json
set -euo pipefail
IFS=$'\n\t'

readonly TAG="${1:?tag}" REPOSITORY="${2:?owner/repository}"
readonly VERSION="${TAG#v}"
readonly ATTEMPTS=3 PAUSE="${MANIFEST_PAUSE:-10}"
readonly SYSTEMS=(
    "darwin-x86_64=Armbian.Imager.app-x64.tar.gz"
    "darwin-aarch64=Armbian.Imager.app-aarch64.tar.gz"
    "linux-x86_64=Armbian.Imager_${VERSION}_amd64.AppImage"
    "linux-aarch64=Armbian.Imager_${VERSION}_aarch64.AppImage"
    "windows-x86_64=Armbian.Imager_${VERSION}_x64-setup.exe"
    "windows-aarch64=Armbian.Imager_${VERSION}_arm64-setup.exe"
)

signature_of() {
    local attempt signature
    for ((attempt = 1; attempt <= ATTEMPTS; attempt++)); do
        # A file just uploaded can take a moment to be served.
        if signature="$(gh release download "$TAG" --repo "$REPOSITORY" --pattern "$1.sig" --output -)" && [[ -n "$signature" ]]; then
            printf '%s' "$signature"
            return
        fi
        ((attempt == ATTEMPTS)) || sleep "$PAUSE"
    done
    echo "::error::$1.sig cannot be read: that system would get no update, so nothing is published" >&2
    return 1
}

platforms='{}'
for system in "${SYSTEMS[@]}"; do
    file="${system#*=}"
    signature="$(signature_of "$file")"
    platforms="$(jq --arg system "${system%%=*}" --arg signature "$signature" \
        --arg url "https://github.com/${REPOSITORY}/releases/download/${TAG}/${file}" \
        '. + {($system): {signature: $signature, url: $url}}' <<<"$platforms")"
done

jq --null-input --arg version "$VERSION" --arg date "$(date -u +"%Y-%m-%dT%H:%M:%SZ")" --argjson platforms "$platforms" \
    '{version: $version, pub_date: $date, platforms: $platforms}'
