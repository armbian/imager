#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# Installs what is missing to build the app on Linux or macOS. On Windows use install.ps1.
set -euo pipefail
IFS=$'\n\t'

# shellcheck source=scripts/lib/common.sh
source "$(dirname "${BASH_SOURCE[0]}")/../lib/common.sh"

if [[ $# -gt 0 ]]; then
    echo "Usage: $0   asks first, then installs what is missing"
    [[ "$1" == -h || "$1" == --help ]] && exit 0 || exit 2
fi

case "$(uname -s)" in
    Linux) system=linux ;;
    Darwin) system=macos ;;
    *) fail "On Windows, run this from PowerShell as Administrator:
  powershell -ExecutionPolicy Bypass -File scripts\\setup\\install.ps1" ;;
esac
# Both have install_libraries and install_node, each for its system.
# shellcheck source=/dev/null
source "$ROOT/scripts/lib/$system.sh"

# Rust goes in the home of who runs this, so it must not be root's.
[[ -z "${SUDO_USER:-}" ]] || fail "Run it without sudo. It asks for your password when it needs it"

read -rp "Install the tools and libraries that Armbian Imager needs? [y/N] " answer
[[ "$answer" == [Yy]* ]] || { info "Nothing installed"; exit 0; }

install_libraries
success "Libraries"

if ! has node; then
    info "Installing Node.js"
    install_node
fi
node "$ROOT/scripts/lib/check-node.mjs"
success "Node.js $(node --version)"

export PATH="$HOME/.cargo/bin:$PATH"
if ! has cargo; then
    info "Installing Rust"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
fi
# On its own line: inside the message a failure would go unseen.
rust="$(rustc --version)"
success "Rust: $rust"

info "Next, in a new terminal: npm install, then npm run tauri:dev"
