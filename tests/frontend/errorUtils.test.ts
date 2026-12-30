// SPDX-License-Identifier: GPL-2.0-or-later

import { ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { Translate } from '../../src/types/i18n';
import { canRetryFlash, imageErrorKey, isDeviceRefusalError, isLocalImageLost, qdlErrorKey, tagEdlError, translateFlashError } from '../../src/utils/errorUtils';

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
    ok(canRetryFlash(error, false), tag);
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
    ok(canRetryFlash(error, false), key);
  }
});

test('a board that refuses a command never shows its raw words, and a known reason inside them wins', () => {
  const refused = tagEdlError('Failed to program partition boot: firehose NAKed');
  strictEqual(translateFlashError(refused, translate), 'error.qdlFailed');
  strictEqual(tagEdlError(refused), refused);
  // It can still be the image: the failure must count against the cached one.
  strictEqual(qdlErrorKey(refused), undefined);
  // No loader: the board is untouched and the image is good, so Retry works and nothing is counted.
  strictEqual(qdlErrorKey('[QDL_LOADER_UNAVAILABLE] x'), 'error.qdlLoaderUnavailable');
  ok(canRetryFlash('[QDL_LOADER_UNAVAILABLE] x', false));
  for (const [error, key] of [
    ['Failed to program partition boot: [QDL_DISCONNECTED] gone', 'error.qdlDisconnected'],
    ['Failed to write UFS image: [IMAGE_INVALID] cut', 'error.imageInvalid'],
    ['[QDL_ERROR] x: [QDL_CANCELLED] y', 'error.qdlCancelled'],
    ['[QDL_LOADER_UNAVAILABLE] Failed to fetch https://example.invalid/loader.elf', 'error.qdlLoaderUnavailable'],
    ['Failed to read /home/anna/[ISO]/boot.img', 'error.qdlFailed'],
    ['[QDL_UFS_BLANK] Failed to write UFS image: [QDL_ERROR] refused', 'error.qdlUfsBlank'],
  ]) strictEqual(translateFlashError(tagEdlError(error), translate), key);
});

test('a damaged download can be fetched again, a damaged file of the computer cannot', () => {
  const error = '[IMAGE_DAMAGED] Failed to unpack the image: corrupt xz stream';
  strictEqual(translateFlashError(error, translate), 'error.imageDecompressFailed');
  ok(canRetryFlash(error, false));
  ok(!canRetryFlash(error, true));
  ok(isLocalImageLost(error, true));
  for (const other of ['[DECOMPRESS_FAILED] memory', '[NO_SPACE] disk full', '[WRITE_FAILED:4096] x']) {
    ok(canRetryFlash(other, true), other);
    ok(!isLocalImageLost(other, true), other);
  }
});
