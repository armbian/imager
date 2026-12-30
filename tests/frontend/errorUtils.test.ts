// SPDX-License-Identifier: GPL-2.0-or-later

import { ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { Translate } from '../../src/types/i18n';
import { canRetryFlash, imageErrorKey, isDeviceRefusalError, translateFlashError } from '../../src/utils/errorUtils';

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

test('a board Windows has no driver for blames the driver, not EDL mode', () => {
  strictEqual(translateFlashError('[QDL_DRIVER_MISSING] "qdl://1/5" has no WinUSB driver', translate), 'error.qdlDriverMissing');
});

test('a failed write still counts against the image', () => {
  ok(!isDeviceRefusalError('[WRITE_FAILED:1048576] Input/output error'));
});

test('an image that could not be prepared says why, and Retry is offered', () => {
  for (const [error, key] of [
    ['[NO_SPACE] Failed to write decompressed data: No space left on device (os error 28)', 'error.noSpace'],
    ['[IMAGE_NOT_SAVED] Failed to move file: The process cannot access the file (os error 32)', 'error.imageNotSaved'],
    ['[DOWNLOAD_FAILED] Download failed with status: 404 Not Found', 'error.downloadFailed'],
  ]) {
    strictEqual(translateFlashError(error, translate), key);
    strictEqual(imageErrorKey(error), key);
    ok(canRetryFlash(error), key);
  }
});
