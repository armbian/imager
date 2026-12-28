// SPDX-License-Identifier: GPL-2.0-or-later

import { ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { Translate } from '../../src/types/i18n';
import { canRetryFlash, isDeviceRefusalError, translateFlashError } from '../../src/utils/errorUtils';

const translate: Translate = (key: string) => key;

test('a refused password is told as such, allows Retry and does not blame the image', () => {
  for (const [tag, key] of [
    ['[AUTH_CANCELLED]', 'error.authCancelled'],
    ['[AUTH_FAILED]', 'error.authFailed'],
    ['[DEVICE_OPEN_FAILED]', 'error.flashFailed'],
  ]) {
    const error = `${tag} UDisks2 did not open the device: The operation was cancelled.`;
    strictEqual(translateFlashError(error, translate), key);
    ok(isDeviceRefusalError(error), tag);
    ok(canRetryFlash(error), tag);
  }
});

test('a failed write still counts against the image', () => {
  ok(!isDeviceRefusalError('[WRITE_FAILED:1048576] Input/output error'));
});
