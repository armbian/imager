# SPDX-License-Identifier: GPL-2.0-or-later
# Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

# systemd stops waiting for a password after 25 seconds, polkit never does. The permission belongs to this process, so exec keeps it.
/usr/bin/pkcheck --action-id org.freedesktop.systemd1.manage-units --process $$ --allow-user-interaction || exit $((20 + $?))
exec /usr/bin/systemd-run --quiet --collect --wait /bin/sh -c "$1" sh "$2"
