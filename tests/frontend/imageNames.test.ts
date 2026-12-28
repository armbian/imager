// SPDX-License-Identifier: GPL-2.0-or-later

import { deepStrictEqual, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { parseArmbianFilename } from '../../src/utils/index';

test('an Armbian image gives the same fields as .img, .img.xz and .iso', () => {
  const name = 'Armbian_27.02.0-trunk_Uefi-x86_resolute_edge_7.3.8_gnome-crypt_desktop';
  const parsed = parseArmbianFilename(`${name}.img`);
  strictEqual(parsed?.boardSlug, 'uefi-x86');
  strictEqual(parsed?.desktop, 'gnome-crypt_desktop');
  deepStrictEqual(parseArmbianFilename(`${name}.img.xz`), parsed);
  deepStrictEqual(parseArmbianFilename(`${name}.iso`), parsed);
});
