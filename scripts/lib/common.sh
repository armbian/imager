# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# shellcheck shell=bash
# What every script for people uses. Source it, don't run it.

# shellcheck disable=SC2034  # used by the scripts that source this file
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

if [[ -t 1 && -z "${NO_COLOR:-}" ]]; then
    RED=$'\033[0;31m' GREEN=$'\033[0;32m' YELLOW=$'\033[1;33m' BLUE=$'\033[0;34m' RESET=$'\033[0m'
else
    RED='' GREEN='' YELLOW='' BLUE='' RESET=''
fi

info() { printf '%s\n' "${BLUE}ℹ${RESET} $*"; }
success() { printf '%s\n' "${GREEN}✓${RESET} $*"; }
warning() { printf '%s\n' "${YELLOW}⚠${RESET} $*"; }
fail() {
    printf '%s\n' "${RED}✗${RESET} $*" >&2
    exit 1
}

has() { command -v "$1" >/dev/null 2>&1; }
