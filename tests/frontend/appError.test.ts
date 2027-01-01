// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, match, notStrictEqual, ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import catalog from '../../catalog/errors.json';
import errors from '../../src/locales/en/errors.json';
import { FLASH_METHOD } from '../../src/types';
import type { Translate } from '../../src/types/i18n';
import {
  appError,
  asUnplugged,
  blamesCachedImage,
  canRetryFlash,
  describeError,
  errorText,
  explainsBoard,
  maybeUnplugged,
  saysLessThanUnplugged,
  isImageError,
  isLocalImageLost,
  isSshKeysSourceError,
  loadErrorKind,
  sshKeysErrorText,
  toAppError,
  type ErrorCode,
  type FailedRun,
} from '../../src/utils/appError';

type Run = 'card' | 'archive' | 'ufs' | 'local';
type Params = Record<string, number>;

interface Decision {
  text: string;
  retry: boolean;
  blames: boolean;
  lost: boolean;
}

const FAILED_RUNS: Record<Run, FailedRun> = {
  card: { method: FLASH_METHOD.BLOCK, isLocalImage: false },
  archive: { method: FLASH_METHOD.QDL, isLocalImage: false },
  ufs: { method: FLASH_METHOD.QDL_UFS, isLocalImage: false },
  local: { method: FLASH_METHOD.BLOCK, isLocalImage: true },
};

const english: Translate = (key: string, values: object = {}) => {
  const text = key.replace('errors:', '').split('.').reduce<unknown>((node, part) => (node as Record<string, unknown>)[part], errors);
  return Object.entries(values).reduce((shown, [name, value]) => shown.replace(`{{${name}}}`, String(value)), String(text));
};

function wire(code: string, params: Params = {}): unknown {
  return { code, params, detail: 'details for the log' };
}

function decide(failure: unknown, run: Run): Decision {
  const error = toAppError(failure);
  return {
    text: errorText(error, english),
    retry: canRetryFlash(error, FAILED_RUNS[run]),
    blames: blamesCachedImage(error, FAILED_RUNS[run]),
    lost: isLocalImageLost(error, FAILED_RUNS[run]),
  };
}

function downloadText(failure: unknown): string {
  return errorText(toAppError(failure), english);
}

const RUNS: readonly Run[] = ['card', 'archive', 'ufs', 'local'];
const ALL = RUNS;
const NONE: readonly Run[] = [];
const DOWNLOADED: readonly Run[] = ['card', 'archive', 'ufs'];
// An archive for a board is unpacked and checked before the write, and a file of the person is never deleted.
const CACHED: readonly Run[] = ['card', 'ufs'];
// The write command never gives this code, so it has nothing to count.
const NEVER = null;

interface Row {
  code: ErrorCode;
  says: string;
  retry: readonly Run[];
  blames: readonly Run[] | null;
  lost?: readonly Run[];
  params?: Params;
  runs?: readonly Run[];
}

const TABLE: readonly Row[] = [
  { code: 'DEVICE_INVALID_PATH', says: "can't write to the selected device", retry: NONE, blames: NONE },
  { code: 'DEVICE_NOT_FOUND', says: 'The selected device is no longer connected', retry: ALL, blames: NONE },
  { code: 'DEVICE_CHANGED', says: 'is now where yours was', retry: NONE, blames: NONE },
  { code: 'DEVICE_READ_ONLY', says: 'refuses any writing', retry: ALL, blames: NONE },
  { code: 'DEVICE_IN_USE', says: 'Another program is using it', retry: ALL, blames: NONE },
  { code: 'DEVICE_SYSTEM_BLOCKED', says: 'This is a system drive', retry: NONE, blames: NONE },
  { code: 'DEVICE_TOO_SMALL', params: { needed: 4_294_967_296, available: 2_147_483_648 }, says: 'needs at least 4\u00a0GB, the device holds 2\u00a0GB', retry: NONE, blames: NONE },
  { code: 'DEVICE_OPEN_FAILED', says: "didn't let the app open it", retry: ALL, blames: NONE },
  { code: 'DEVICE_NOT_WRITABLE', says: 'refused the data right from the start', retry: ALL, blames: NONE },
  { code: 'FLASH_BUSY', says: "hasn't released the device", retry: ALL, blames: NONE },
  { code: 'AUTH_CANCELLED', says: 'closed or refused', retry: ALL, blames: NONE },
  { code: 'AUTH_FAILED', says: "didn't allow writing", retry: ALL, blames: NONE },
  { code: 'WRITE_FAILED', params: { offset: 1_048_576 }, says: 'stopped taking data at 1\u00a0MB', retry: ALL, blames: CACHED },
  { code: 'VERIFY_MISMATCH', says: "doesn't match the image", retry: ALL, blames: CACHED },
  { code: 'VERIFY_READ_FAILED', says: "couldn't be checked", retry: ALL, blames: CACHED },
  { code: 'CANCELLED', says: 'stopped before the end', retry: ALL, blames: NONE },
  { code: 'DOWNLOAD_FAILED', says: "didn't finish downloading", retry: ALL, blames: NEVER },
  { code: 'SHA_MISMATCH', says: 'differs from the original', retry: ALL, blames: NEVER },
  { code: 'DECOMPRESS_FAILED', says: 'Unpacking the image stopped', retry: ALL, blames: CACHED },
  { code: 'IMAGE_DAMAGED', says: 'damaged or incomplete', retry: DOWNLOADED, blames: CACHED, lost: ['local'] },
  { code: 'IMAGE_INVALID', says: "can't be written as an image", retry: ALL, blames: CACHED },
  { code: 'IMAGE_MISSING', says: "isn't there anymore", retry: DOWNLOADED, blames: NONE, lost: ['local'] },
  // Only the three writers of cards and drives give it.
  { code: 'IMAGE_READ_FAILED', says: 'could no longer be read', retry: ALL, blames: CACHED, runs: ['card', 'local'] },
  { code: 'IMAGE_NOT_SAVED', says: "couldn't be saved on this computer", retry: ALL, blames: NONE },
  { code: 'NO_SPACE', says: 'enough room to prepare the image', retry: ALL, blames: NONE },
  { code: 'AUTOCONFIG_NOT_ARMBIAN', says: "can't take a first-boot profile", retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_USER_NAME_INVALID', says: "username isn't accepted", retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_USER_NAME_TAKEN', says: 'already exists in this image', retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_USERS_UNREADABLE', says: 'the accounts in the image', retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_EXISTING_USER', says: 'already has its own user', retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_WIFI_KEY_INVALID', says: "Wi-Fi password isn't accepted", retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_USER_NAME_OLD_IMAGE', says: 'only letters and digits in the username', retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_WIFI_KEY_OLD_IMAGE', says: "can't take a double quote", retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_WIFI_SSID_INVALID', says: 'The network name in the profile', retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_LOCALE_INVALID', says: 'The language in the profile', retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_UNSAFE_TARGET', says: 'something unexpected', retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_FAILED', says: "The profile couldn't be added", retry: NONE, blames: NONE },
  { code: 'QDL_AUTOCONFIG_FAILED', says: "The profile couldn't be added", retry: NONE, blames: NONE },
  { code: 'AUTOCONFIG_NO_SPACE', says: 'enough room to add the profile', retry: ALL, blames: NONE },
  { code: 'SSH_KEYS_NETWORK', says: 'The site with your SSH keys', retry: ALL, blames: NONE },
  { code: 'SSH_KEYS_NOT_FOUND', says: 'no keys at the address', retry: ALL, blames: NONE },
  { code: 'SSH_KEYS_NONE', says: 'has no public keys', retry: ALL, blames: NONE },
  { code: 'SSH_KEYS_INVALID_KEY', says: "doesn't return public SSH keys", retry: NONE, blames: NONE },
  { code: 'SSH_KEYS_TOO_LARGE', says: 'returns too much', retry: NONE, blames: NONE },
  { code: 'SSH_KEYS_INVALID_INPUT', says: "key source in the profile isn't valid", retry: NONE, blames: NONE },
  { code: 'QDL_DISCONNECTED', says: 'connection to the board was lost', retry: NONE, blames: NONE },
  { code: 'QDL_DEVICE_NOT_FOUND', says: 'The selected board is no longer connected', retry: NONE, blames: NONE },
  { code: 'QDL_CONNECTION_FAILED', says: "didn't respond as expected", retry: NONE, blames: NONE },
  { code: 'QDL_DRIVER_MISSING', says: 'lacks the driver', retry: NONE, blames: NONE },
  { code: 'QDL_PERMISSION_DENIED', says: "won't let the app use this board", retry: NONE, blames: NONE },
  { code: 'QDL_UFS_BLANK', says: "UFS module couldn't be set up", retry: NONE, blames: NONE },
  { code: 'QDL_ERROR', says: "Writing to the board didn't finish", retry: NONE, blames: CACHED },
  { code: 'QDL_MULTIPLE_DEVICES', says: "can't tell which board is yours", retry: ALL, blames: NONE },
  { code: 'QDL_LOADER_UNAVAILABLE', says: 'A file this board needs', retry: ALL, blames: NONE },
  { code: 'QDL_CANCELLED', says: 'Writing to the board was stopped', retry: ALL, blames: NONE },
];

const NO_CODE = 'Something nobody named broke';

const NO_CODE_TABLE: readonly { run: Run; says: string; retry: boolean; blames: boolean }[] = [
  { run: 'card', says: "doesn't recognize", retry: true, blames: false },
  { run: 'archive', says: "doesn't recognize", retry: false, blames: false },
  { run: 'ufs', says: "doesn't recognize", retry: false, blames: false },
];

for (const { code, params, says, retry, blames, lost = NONE, runs = RUNS } of TABLE) {
  test(`a write that fails with ${code} says why and offers the right way out`, () => {
    for (const run of runs) {
      const found = decide(wire(code, params), run);
      ok(found.text.includes(says), `${run}: ${found.text}`);
      strictEqual(found.retry, retry.includes(run), `${run}: Retry`);
      if (blames) strictEqual(found.blames, blames.includes(run), `${run}: counts against the cached image`);
      strictEqual(found.lost, lost.includes(run), `${run}: local image lost`);
    }
  });
}

for (const { run, says, retry, blames } of NO_CODE_TABLE) {
  test(`a write that fails without a code: ${run}`, () => {
    const found = decide(NO_CODE, run);
    ok(found.text.includes(says), found.text);
    strictEqual(found.retry, retry);
    strictEqual(found.blames, blames);
    strictEqual(found.lost, false);
  });
}

test('a download that fails without a code', () => {
  ok(downloadText(NO_CODE).includes("doesn't recognize"));
});

test('every code a write can fail with has a row above', () => {
  const rows = new Set<string>(TABLE.map(({ code }) => code));
  deepStrictEqual(Object.keys(catalog).filter((code) => !rows.has(code)), [
    'UNKNOWN',
    'DEVICE_DISCONNECTED',
    'SHA_UNAVAILABLE',
    'INVALID_FILE_NAME',
    'CATALOG_UNAVAILABLE',
    'CATALOG_SERVER_ERROR',
    'LOGS_UPLOAD_FAILED',
    'LOGS_UNREADABLE',
    'CACHE_UNREADABLE',
    'RELEASE_NOTES_UNAVAILABLE',
  ]);
});

test('a card pulled out during the write can be tried again', () => {
  strictEqual(canRetryFlash(appError('DEVICE_DISCONNECTED'), FAILED_RUNS.card), true);
});

test('a failure with a known code keeps its code, its numbers and its words', () => {
  const failure = { code: 'WRITE_FAILED', params: { offset: 512 }, detail: 'Input/output error' };
  const { reference, ...taken } = toAppError(failure);
  deepStrictEqual(taken, failure);
  ok(reference);
  const bare = toAppError({ code: 'FLASH_BUSY' });
  deepStrictEqual(bare, { code: 'FLASH_BUSY', params: {}, detail: '', reference: bare.reference });
});

test('an error keeps one reference wherever it goes, and two errors never share it', () => {
  const failure = toAppError(wire('WRITE_FAILED', { offset: 512 }));
  match(failure.reference, /^[2-9A-HJKMNP-TV-Z]{6}$/);
  strictEqual(toAppError(failure).reference, failure.reference);
  strictEqual(describeError(failure), `[WRITE_FAILED:512] ref ${failure.reference}: details for the log`);
  notStrictEqual(toAppError(wire('WRITE_FAILED')).reference, failure.reference);
});

test('anything else is unknown and keeps its original words for the log', () => {
  for (const [name, failure, detail] of [
    ['a refusal of Tauri', 'invalid args `path` for command `flash_image`', 'invalid args `path` for command `flash_image`'],
    ['words that hold a tag', '[WRITE_FAILED:1] cancelled', '[WRITE_FAILED:1] cancelled'],
    ['an exception', new Error('Store unavailable'), 'Store unavailable'],
    ['a code nobody wrote down', { code: 'NEW_ONE', detail: 'x' }, '{"code":"NEW_ONE","detail":"x"}'],
    ['a name every object has', { code: 'toString' }, '{"code":"toString"}'],
    ['a code that is not a word', { code: 7 }, '{"code":7}'],
    ['nothing', null, 'null'],
    ['nothing at all', undefined, 'undefined'],
  ] as const) {
    const { reference, ...taken } = toAppError(failure);
    ok(reference, name);
    deepStrictEqual(taken, { code: 'UNKNOWN', params: {}, detail }, name);
  }
});

test('a value refused by Tauri never reaches the log', () => {
  const refusal = 'invalid args `autoconfig` for command `flash_image`: invalid type: integer `12345678`, expected a string';
  match(describeError(refusal), /^\[UNKNOWN\] ref \w{6}: invalid args `autoconfig` for command `flash_image$/);
});

test('the log gets the code and the words, and never an empty line', () => {
  match(describeError(wire('NO_SPACE')), /^\[NO_SPACE\] ref \w{6}: details for the log$/);
  match(describeError('Virtual disk refused'), /^\[UNKNOWN\] ref \w{6}: Virtual disk refused$/);
  match(describeError(appError('DEVICE_CHANGED')), /^\[DEVICE_CHANGED\] ref \w{6}$/);
  match(describeError(''), /^\[UNKNOWN\] ref \w{6}$/);
});

test('after an unplug only some codes say less, never a word in the text', () => {
  ok(saysLessThanUnplugged(toAppError(wire('CANCELLED'))));
  ok(saysLessThanUnplugged(toAppError(wire('QDL_CANCELLED'))));
  ok(saysLessThanUnplugged(toAppError(wire('AUTH_CANCELLED'))));
  ok(saysLessThanUnplugged(toAppError(wire('QDL_ERROR'))));
  ok(!saysLessThanUnplugged(toAppError(wire('QDL_DISCONNECTED'))));
  ok(!saysLessThanUnplugged(toAppError(wire('AUTH_FAILED'))));
  ok(saysLessThanUnplugged(toAppError('Failed to read device size')));
  ok(!saysLessThanUnplugged(toAppError(wire('IMAGE_READ_FAILED'))));
});

const CARD_FAILED = ['WRITE_FAILED', 'DEVICE_NOT_WRITABLE', 'VERIFY_READ_FAILED', 'DEVICE_OPEN_FAILED'];

test('only the errors of a card that stopped answering can hide an unplug', () => {
  for (const code of CARD_FAILED) {
    const error = toAppError(wire(code));
    ok(maybeUnplugged(error), code);
    ok(saysLessThanUnplugged(error), `${code} covers the unplug`);
  }
  for (const code of ['VERIFY_MISMATCH', 'IMAGE_DAMAGED', 'CANCELLED', 'DEVICE_IN_USE']) ok(!maybeUnplugged(toAppError(wire(code))), code);
  ok(!saysLessThanUnplugged(toAppError(wire('VERIFY_MISMATCH'))), 'bytes that were read and differ prove a failing card');
});

test('a write that failed because the card was pulled out keeps its words for the log, and does not count against the image', () => {
  const failed = toAppError(wire('WRITE_FAILED', { offset: 4096 }));
  const unplugged = asUnplugged(failed, 300);
  strictEqual(unplugged.code, 'DEVICE_DISCONNECTED');
  strictEqual(unplugged.reference, failed.reference);
  strictEqual(
    describeError(unplugged),
    `[DEVICE_DISCONNECTED] ref ${failed.reference}: [WRITE_FAILED:4096] ref ${failed.reference}: details for the log, gone after 300 ms`
  );
  ok(blamesCachedImage(failed, FAILED_RUNS.card));
  ok(!blamesCachedImage(unplugged, FAILED_RUNS.card));
  ok(canRetryFlash(unplugged, FAILED_RUNS.card));
});

test('a picked file says what is wrong with the image, and anything else gets the text of the picker', () => {
  ok(isImageError(appError('NO_SPACE')));
  ok(isImageError(appError('IMAGE_INVALID')));
  ok(!isImageError(appError('UNKNOWN')));
});

test('a failed list of boards explains itself only where the text fits a screen before the flash', () => {
  ok(explainsBoard(appError('QDL_PERMISSION_DENIED')));
  ok(explainsBoard(appError('QDL_DRIVER_MISSING')));
  ok(!explainsBoard(appError('QDL_ERROR')));
  ok(!explainsBoard(appError('UNKNOWN')));
});

test('a catalog that does not load says whose side the problem is on', () => {
  strictEqual(loadErrorKind(appError('CATALOG_UNAVAILABLE')), 'network');
  strictEqual(loadErrorKind(appError('CATALOG_SERVER_ERROR')), 'server');
  strictEqual(loadErrorKind(appError('UNKNOWN')), 'other');
});

test('a failed key lookup is worded for the account or for the link, and blames the source only when it is wrong', () => {
  const key: Translate = (name: string) => name;
  const missing = appError('SSH_KEYS_NOT_FOUND');
  strictEqual(sshKeysErrorText(missing, key, 'GitHub'), 'profiles:keyCheck.notFound.account');
  strictEqual(sshKeysErrorText(missing, key, null), 'profiles:keyCheck.notFound.link');
  ok(isSshKeysSourceError(missing));
  for (const code of ['SSH_KEYS_NETWORK', 'UNKNOWN'] as const) {
    strictEqual(sshKeysErrorText(appError(code), key, null), 'profiles:keyCheck.failed');
    ok(!isSshKeysSourceError(appError(code)), code);
  }
});
