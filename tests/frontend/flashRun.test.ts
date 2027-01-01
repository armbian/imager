// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { FlashProgress, FlashStage } from '../../src/types';
import type { ErrorCode } from '../../src/utils/appError';
import {
  NO_WRITES,
  beginWrite,
  cachedFileFor,
  endWrite,
  flashPhases,
  flashScreen,
  needsPreparation,
  needsWarning,
  nextAttempt,
  numbersAfter,
  watchWrite,
  writeStarted,
  writtenState,
  type FlashScreen,
} from '../../src/utils/flashRun';

const URL = 'https://dl.example.test/board/Armbian_1.img.xz?mirror=1';

test('the compressed file in the cache wins over the one an older release unpacked', () => {
  strictEqual(cachedFileFor(URL, ['Armbian_1.img', 'Armbian_1.img.xz']), 'Armbian_1.img.xz');
  strictEqual(cachedFileFor(URL, ['Armbian_1.img']), 'Armbian_1.img');
  strictEqual(cachedFileFor(URL, ['Armbian_2.img.xz']), undefined);
  strictEqual(cachedFileFor('https://dl.example.test/live.iso', ['live.iso']), 'live.iso');
});

const run = { file: 'a.img.xz', download: false, hasProfile: false, isBoardArchive: false, verify: true };

test('a cached image that is still compressed is prepared, without a download', () => {
  deepStrictEqual(flashPhases(run), ['prepare', 'write', 'verify']);
  deepStrictEqual(flashPhases({ ...run, download: true }), ['download', 'prepare', 'write', 'verify']);
  deepStrictEqual(flashPhases({ ...run, file: '/images/a.img' }), ['write', 'verify']);
  deepStrictEqual(flashPhases({ ...run, file: 'a.img', hasProfile: true, verify: false }), ['prepare', 'write']);
});

test('a board archive is always prepared, whatever its name', () => {
  ok(needsPreparation({ file: 'board.tar', hasProfile: false, isBoardArchive: true }));
});

const idle: FlashProgress = {
  session: 2,
  total_bytes: 0,
  written_bytes: 0,
  verified_bytes: 0,
  is_verifying: false,
  progress_percent: 0,
  is_qdl_mode: false,
  qdl_stage: null,
  partitions_total: 0,
  partitions_written: 0,
  prep_stage: null,
};

test('a failure counts against the image only once something was written', () => {
  ok(!writeStarted(idle));
  ok(!writeStarted({ ...idle, prep_stage: 'decompressing' }));
  ok(!writeStarted({ ...idle, is_qdl_mode: true, qdl_stage: 'sahara' }));
  ok(writeStarted({ ...idle, written_bytes: 1 }));
  ok(writeStarted({ ...idle, is_verifying: true }));
  ok(writeStarted({ ...idle, is_qdl_mode: true, qdl_stage: 'firehose' }));
});

const writing: FlashProgress = { ...idle, total_bytes: 100 };
const board: FlashProgress = { ...idle, is_qdl_mode: true };

interface Attempt {
  seen?: FlashProgress[];
  end: FlashProgress | null;
  code: ErrorCode;
}

/** What the screen says after these attempts, each with what the polls saw, what was left at the end and its error */
function after(...attempts: Attempt[]) {
  const writes = attempts.reduce(
    (known, { seen = [], end, code }) => endWrite(seen.reduce(watchWrite, beginWrite(nextAttempt(known))), code, end),
    NO_WRITES
  );
  return writtenState(writes, attempts[attempts.length - 1].code);
}

test('nothing was changed only when no write can have started', () => {
  strictEqual(writtenState(NO_WRITES, 'DOWNLOAD_FAILED'), 'untouched');
  strictEqual(after({ end: null, code: 'DEVICE_IN_USE' }), 'untouched');
  strictEqual(after({ end: idle, code: 'IMAGE_DAMAGED' }), 'untouched', 'the writer never opened the image');
  strictEqual(after({ seen: [board], end: { ...board, qdl_stage: 'sahara' }, code: 'QDL_DISCONNECTED' }), 'untouched');
  strictEqual(after({ end: null, code: 'AUTH_CANCELLED' }, { end: null, code: 'AUTH_FAILED' }), 'untouched');
});

test('a zero after the writer opened the image is not proof: it erases before it counts', () => {
  strictEqual(after({ seen: [writing], end: writing, code: 'DEVICE_DISCONNECTED' }), null);
  strictEqual(after({ seen: [board], end: { ...board, qdl_stage: 'writing' }, code: 'QDL_ERROR' }), null);
  strictEqual(after({ end: null, code: 'UNKNOWN' }), null);
});

test('a copy that stopped half way is incomplete', () => {
  strictEqual(after({ seen: [{ ...writing, written_bytes: 40 }], end: null, code: 'DEVICE_DISCONNECTED' }), 'partly');
  strictEqual(after({ end: { ...writing, written_bytes: 40 }, code: 'IMAGE_DAMAGED' }), 'partly');
  strictEqual(after({ seen: [writing], end: writing, code: 'WRITE_FAILED' }), 'partly');
});

test('nothing is said once every byte was sent, or when it would mislead', () => {
  const sent = { ...writing, written_bytes: 100 };
  strictEqual(after({ seen: [sent], end: sent, code: 'DEVICE_OPEN_FAILED' }), null);
  for (const code of ['DEVICE_NOT_WRITABLE', 'VERIFY_MISMATCH', 'VERIFY_READ_FAILED'] as const) strictEqual(after({ end: idle, code }), null);
});

const checking = { ...writing, written_bytes: 100, is_verifying: true };

test('a card pulled out during the check holds the whole copy: no warning may call it cut short', () => {
  strictEqual(after({ seen: [checking], end: null, code: 'DEVICE_DISCONNECTED' }), 'whole');
  ok(!needsWarning('DEVICE_DISCONNECTED', 'whole'));
  strictEqual(after({ seen: [{ ...writing, written_bytes: 100 }], end: null, code: 'DEVICE_DISCONNECTED' }), null, 'no word yet that the bytes were kept');
  strictEqual(after({ seen: [checking], end: null, code: 'UNKNOWN' }), null);
});

test('a whole copy counts only for the attempt that made it', () => {
  const pulled: Attempt = { seen: [checking], end: null, code: 'DEVICE_DISCONNECTED' };
  strictEqual(after(pulled, { seen: [{ ...writing, written_bytes: 40 }], end: null, code: 'DEVICE_DISCONNECTED' }), 'partly');
  const first = endWrite(watchWrite(beginWrite(nextAttempt(NO_WRITES)), checking), 'DEVICE_DISCONNECTED', null);
  strictEqual(writtenState(nextAttempt(first), 'DEVICE_DISCONNECTED'), null, 'unplugged again before it writes');
});

test('a device once written never becomes unchanged again', () => {
  const partly: Attempt = { end: { ...writing, written_bytes: 40 }, code: 'WRITE_FAILED' };
  strictEqual(after(partly, { end: null, code: 'DEVICE_IN_USE' }), 'partly');
  strictEqual(after(partly, { end: null, code: 'UNKNOWN' }), 'partly');
  const first = endWrite(beginWrite(NO_WRITES), partly.code, partly.end);
  strictEqual(writtenState(nextAttempt(first), 'DOWNLOAD_FAILED'), 'partly');
  strictEqual(after({ end: null, code: 'UNKNOWN' }, { end: null, code: 'DEVICE_IN_USE' }), null);
});

test('until this flash has its turn the numbers of the one before count as zeros', () => {
  const BEFORE = idle.session - 1;
  const half = { ...writing, written_bytes: 40 };
  const numbers = [checking, half, { ...board, qdl_stage: 'complete', written_bytes: 100 }].map((prog) => numbersAfter(BEFORE, { ...prog, session: BEFORE }));
  for (const stale of numbers) {
    ok(!writeStarted(stale));
    strictEqual(after({ seen: [stale], end: stale, code: 'CANCELLED' }), 'untouched', 'it never had its turn');
    strictEqual(after({ seen: [stale, half], end: null, code: 'DEVICE_DISCONNECTED' }), 'partly');
    strictEqual(after({ seen: [stale], end: stale, code: 'FLASH_BUSY' }), null, 'the one before may still be writing');
  }
  strictEqual(numbersAfter(BEFORE, half), half);
  strictEqual(numbersAfter(null, half), half);
});

test('beside a device that was not changed only the warning about a choice stays', () => {
  for (const written of ['partly', null] as const) ok(needsWarning('WRITE_FAILED', written));
  ok(!needsWarning('DEVICE_DISCONNECTED', 'untouched'));
  ok(needsWarning('DEVICE_SYSTEM_BLOCKED', 'untouched'));
  ok(needsWarning('SHA_UNAVAILABLE', 'untouched'));
});

// A record, so a new stage does not compile until its screen is chosen here.
const SCREENS: Record<FlashStage, FlashScreen> = {
  authorizing: 'authorizing',
  downloading: 'board',
  verifying_sha: 'board',
  preparing: 'board',
  decompressing: 'board',
  extracting: 'board',
  fetching_keys: 'board',
  applying_profile: 'board',
  qdl_sahara: 'board',
  qdl_firehose: 'board',
  flashing: 'board',
  verifying: 'board',
  complete: 'board',
  cancelled: 'cancelled',
  error: 'error',
};

test('the board stays in front from the download to the end, and only an error shows the error screen', () => {
  for (const [stage, screen] of Object.entries(SCREENS)) strictEqual(flashScreen(stage as FlashStage), screen, stage);
});
