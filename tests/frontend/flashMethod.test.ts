// SPDX-License-Identifier: GPL-2.0-or-later

import { strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { FLASH_METHOD, IMAGE_FORMAT, IMAGE_STORAGE, deriveFlashMethod } from '../../src/types';

test('an archive is never written raw, whatever its storage', () => {
  for (const storage of [null, IMAGE_STORAGE.UFS]) {
    strictEqual(deriveFlashMethod({ format: IMAGE_FORMAT.QDL, storage }), FLASH_METHOD.QDL);
  }
});

test('a disk image goes to UFS only when its storage says so', () => {
  strictEqual(deriveFlashMethod({ format: 'sd', storage: IMAGE_STORAGE.UFS }), FLASH_METHOD.QDL_UFS);
  strictEqual(deriveFlashMethod({ format: 'sd', storage: null }), FLASH_METHOD.BLOCK);
});
