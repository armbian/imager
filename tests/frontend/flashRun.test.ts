// SPDX-License-Identifier: GPL-2.0-or-later

import { deepStrictEqual, ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { FlashProgress } from '../../src/types';
import { cachedFileFor, flashPhases, needsPreparation, writeStarted } from '../../src/utils/flashRun';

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
  total_bytes: 0,
  written_bytes: 0,
  verified_bytes: 0,
  is_verifying: false,
  progress_percent: 0,
  error: null,
  is_qdl_mode: false,
  qdl_stage: null,
  partitions_total: 0,
  partitions_written: 0,
  prep_stage: null,
  is_waiting: false,
};

test('a failure counts against the image only once something was written', () => {
  ok(!writeStarted(idle));
  ok(!writeStarted({ ...idle, prep_stage: 'decompressing' }));
  ok(!writeStarted({ ...idle, is_qdl_mode: true, qdl_stage: 'sahara' }));
  ok(!writeStarted({ ...idle, written_bytes: 1, is_waiting: true }), 'those numbers are of the flash before');
  ok(writeStarted({ ...idle, written_bytes: 1 }));
  ok(writeStarted({ ...idle, is_verifying: true }));
  ok(writeStarted({ ...idle, is_qdl_mode: true, qdl_stage: 'firehose' }));
});
