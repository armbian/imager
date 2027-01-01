# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

rule=$1
folder=/etc/udev/rules.d
file=$folder/70-armbian-imager-edl.rules
marker='# Installed by Armbian Imager:'

if [ -L "$file" ] || [ -e "$file" ]; then
  # The exit codes have their twins in config::edl_access. 1 belongs to systemd-run, 20 and above to pkcheck.
  [ ! -L "$file" ] && [ -f "$file" ] && [ "$(head -c ${#marker} "$file")" = "$marker" ] || exit 3
fi

mkdir -p "$folder" || exit 4
part=$(mktemp "$folder/.armbian-imager.XXXXXX") || exit 4
trap 'rm -f "$part"' EXIT
printf '%s' "$rule" >"$part" && chmod 0644 "$part" && mv -fT "$part" "$file" || exit 4

udevadm control --reload-rules || exit 5
udevadm trigger --subsystem-match=usb --attr-match=idVendor=05c6 --attr-match=idProduct=9008 || exit 5
