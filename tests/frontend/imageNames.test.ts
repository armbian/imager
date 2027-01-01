// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { lacksZsh, parseArmbianFilename } from '../../src/utils/index';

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
  ] as const) {
    strictEqual(lacksZsh(image), want, name);
  }
});
