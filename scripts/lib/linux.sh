# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# shellcheck shell=bash
# How install.sh installs things on Debian, Fedora, Arch and the systems based on them.

as_root() {
    if [[ "$EUID" -eq 0 ]]; then "$@"; else sudo "$@"; fi
}

# ID_LIKE names the parent, so Mint, Pop!_OS, Manjaro and others need no list here.
linux_family() {
    local ids
    # shellcheck source=/dev/null
    ids="$(. /etc/os-release && echo " $ID ${ID_LIKE:-} ")"
    case "$ids" in
        *" debian "*|*" ubuntu "*) echo debian ;;
        *" fedora "*) echo fedora ;;
        *" arch "*) echo arch ;;
        *) fail "This Linux isn't supported by the script. Install GTK 3, WebKitGTK 4.1, librsvg, libappindicator, OpenSSL, a C compiler, Node.js and Rust by hand" ;;
    esac
}
FAMILY="$(linux_family)"

install_libraries() {
    info "Installing the libraries ($FAMILY)"
    case "$FAMILY" in
        debian)
            as_root apt-get update
            as_root apt-get install -y build-essential curl wget file libglib2.0-dev libgtk-3-dev \
                libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev libxcb-render0-dev \
                libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libxkbcommon-x11-dev
            ;;
        fedora)
            as_root dnf install -y gcc gcc-c++ curl wget glib2-devel gtk3-devel webkit2gtk4.1-devel \
                libappindicator-gtk3-devel librsvg2-devel openssl-devel libxcb-devel libxkbcommon-devel
            ;;
        arch)
            as_root pacman -S --needed --noconfirm base-devel curl wget glib2 gtk3 webkit2gtk-4.1 \
                libappindicator-gtk3 librsvg openssl libxcb libxkbcommon
            ;;
    esac
}

install_node() {
    case "$FAMILY" in
        debian)
            curl -fsSL "https://deb.nodesource.com/setup_$(<"$ROOT/.nvmrc").x" | as_root bash -
            as_root apt-get install -y nodejs
            ;;
        fedora) as_root dnf install -y nodejs ;;
        arch) as_root pacman -S --needed --noconfirm nodejs npm ;;
    esac
}
