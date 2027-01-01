#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# Runs after the package is installed or removed. A system without udev must not stop either.
if command -v udevadm >/dev/null 2>&1; then
  udevadm control --reload-rules || true
  udevadm trigger --subsystem-match=usb --attr-match=idVendor=05c6 --attr-match=idProduct=9008 || true
fi
exit 0
