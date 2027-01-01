# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# shellcheck shell=bash
# How install.sh installs things on macOS.

install_libraries() {
    xcode-select -p >/dev/null 2>&1 && return
    xcode-select --install
    fail "Finish the installation of the Xcode Command Line Tools in the window that opened, then run this again"
}

install_node() {
    if ! has brew; then
        info "Installing Homebrew"
        /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
        if [[ "$(uname -m)" == arm64 ]]; then
            # shellcheck disable=SC2016  # the shell that reads .zprofile expands it
            echo 'eval "$(/opt/homebrew/bin/brew shellenv)"' >> ~/.zprofile
            eval "$(/opt/homebrew/bin/brew shellenv)"
        fi
    fi
    brew install node
}
