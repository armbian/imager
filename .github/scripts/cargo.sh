#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# Usage: cargo.sh <folder of the crate> <cargo arguments...>
# Runs cargo and writes its paths from the root of the repository, so GitHub marks the right line.
set -euo pipefail

crate="$1"
shift
cd "$crate"
CARGO_TERM_COLOR=never cargo "$@" 2>&1 |
    sed -E -e "/^ *--> |panicked at /s#\\\\#/#g" -e "s#^( *--> )([^/:]+[/:][^/])#\1$crate/\2#" -e "s#(panicked at )([^/:]+/)#\1$crate/\2#"
