// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { IMAGE_VARIANT } from '../../src/config/constants';
import { IMAGE_FORMAT } from '../../src/types';
import { buildLocalImage, formatImageIdentity, lacksZsh, parseArmbianFilename } from '../../src/utils/index';

const HOME_ASSISTANT = 'Armbian_26.11.10_Bananapim2s_trixie_current_6.18.70-homeassistant.img.xz';
const KALI = 'Armbian_26.11.10_Bananapim4berry_sid_current_6.18.70-kali.img.xz';
const SDK = 'Armbian_26.11.11_Uefi-x86_trixie_cloud_6.18.71-sdk_minimal.iso';

const file = (name: string) => buildLocalImage({ variant: IMAGE_VARIANT.CACHED, name, size: 1, path: `/images/${name}`, format: IMAGE_FORMAT.BLOCK });

test('an Armbian image gives the same fields as .img, .img.xz and .iso', () => {
  const name = 'Armbian_27.02.0-trunk_Uefi-x86_resolute_edge_7.3.8_gnome-crypt_desktop';
  const parsed = parseArmbianFilename(`${name}.img`);
  strictEqual(parsed?.boardSlug, 'uefi-x86');
  strictEqual(parsed?.desktop, 'gnome-crypt_desktop');
  deepStrictEqual(parseArmbianFilename(`${name}.img.xz`), parsed);
  deepStrictEqual(parseArmbianFilename(`${name}.iso`), parsed);
});

test('only the Minimal images are said to lack zsh', () => {
  const catalog = (variant: string) => ({ distro_release: 'trixie', image_variant: variant });
  const local = (name: string) => ({ is_custom: true, distro_release: name, image_variant: 'custom' });
  for (const [name, image, want] of [
    ['catalog minimal', catalog('minimal'), true],
    ['catalog server', catalog('server'), false],
    ['catalog desktop', catalog('gnome'), false],
    ['local minimal', local('Armbian_26.11.7_Orangepi5_trixie_current_6.18.2_minimal.img.xz'), true],
    ['local minimal archive of a Qualcomm board', local('Armbian_26.11.7_Arduino-uno-q_trixie_edge_7.3.8_minimal.tar'), true],
    ['local desktop', local('Armbian_26.11.7_Orangepi5_trixie_current_6.18.2_gnome_desktop.img.xz'), false],
    ['local server', local('Armbian_26.11.7_Orangepi5_trixie_current_6.18.2.img.xz'), false],
    ['a renamed file', local('minimal.img'), false],
    ['local application', file(HOME_ASSISTANT), false],
    ['local application on a minimal image', file(SDK), true],
  ] as const) {
    strictEqual(lacksZsh(image), want, name);
  }
});

test('a local image has the application its name says, by the word of the catalog', () => {
  for (const [name, want] of [
    [HOME_ASSISTANT, 'homeassistant'],
    [KALI, 'kali'],
    [SDK, 'sdk'],
    ['Armbian_26.11.11_Helios64_trixie_current_6.18.71-openmediavault_minimal.img.xz', 'openmediavault'],
    ['Armbian_26.11.11_Helios64_trixie_current_6.18.71-omv_minimal.img.xz', 'omv'],
    ['Armbian_26.11.11_Odroidc4_trixie_current_6.18.71_openhab.img.xz', 'openhab'],
    ['Armbian_26.11.11_Uefi-arm64_resolute_current_7.3.11-gb10_minimal.iso', ''],
    ['Armbian_26.11.11_Uefi-x86_resolute_cloud_7.3.11_minimal.iso', ''],
    ['Armbian_26.11.11_Kali-pi_kali-rolling_vendor-sdk_6.18.71_minimal.img.xz', ''],
    ['Armbian_my_own_board_trixie_current_6.18.71-kali.img', ''],
    ['jammy-kali.img', ''],
  ]) {
    strictEqual(file(name).preinstalled_application, want, name);
  }
});

test('the title of a local image comes from the name of its file, or is that name when its version does not look like one', () => {
  for (const [name, title, meta] of [
    [HOME_ASSISTANT, 'Armbian 26.11.10 Home Assistant', 'Debian 13 · current'],
    [KALI, 'Armbian 26.11.10 Kali Linux', 'Debian Sid · current'],
    [SDK, 'Armbian 26.11.11 SDK', 'Debian 13 · cloud'],
    ['Armbian_foo_bar_baz.img', 'Armbian_foo_bar_baz.img', null],
    ['jammy-kali.img', 'jammy-kali.img', null],
  ] as const) {
    deepStrictEqual(formatImageIdentity(file(name), (key) => key), { title, meta }, name);
  }
});
