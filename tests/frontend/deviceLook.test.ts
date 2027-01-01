// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { ok, rejects, strictEqual } from 'node:assert/strict';
import { afterEach, beforeEach, mock, test } from 'node:test';
import { TARGET_RESCAN, TIMING } from '../../src/config/constants';
import type { BlockDevice } from '../../src/types';
import { findDevice, goneAfter } from '../../src/utils/deviceLook';

const PATH = 'test://sd-slot';
const card = { path: PATH } as BlockDevice;
const other = { path: 'test://usb' } as BlockDevice;
const ALL_MISSED = TARGET_RESCAN.RETRIES + 1;

beforeEach(() => mock.timers.enable({ apis: ['setTimeout', 'Date'] }));
afterEach(() => mock.timers.reset());

/** Lists what `seen` says for each scan, and its last answer from then on */
function scanner(...seen: (BlockDevice[] | 'fails' | 'hangs')[]) {
  const scan = async () => {
    const answer = seen[Math.min(scan.count++, seen.length - 1)];
    if (answer === 'fails') throw new Error('scan failed');
    return answer === 'hangs' ? new Promise<BlockDevice[]>(() => {}) : answer;
  };
  scan.count = 0;
  return scan;
}

/** Runs the clock until the work ends, and says how long it took */
async function timed<T>(work: Promise<T>): Promise<{ result: T; ms: number }> {
  let isDone = false;
  void work.catch(() => {}).finally(() => (isDone = true));
  let ms = 0;
  const settle = () => new Promise((resolve) => setImmediate(resolve));
  for (await settle(); !isDone; await settle()) {
    mock.timers.tick(TARGET_RESCAN.INTERVAL_MS);
    ms += TARGET_RESCAN.INTERVAL_MS;
  }
  return { result: await work, ms };
}

test('a device that is there is found with one scan', async () => {
  const scan = scanner([other, card]);
  strictEqual((await timed(findDevice(PATH, scan))).result, card);
  strictEqual(scan.count, 1);
});

test('a scan can miss a disk, several in a row cannot', async () => {
  const missedOnce = scanner([], [other, card]);
  strictEqual((await timed(findDevice(PATH, missedOnce))).result, card);

  const gone = scanner([other]);
  strictEqual((await timed(findDevice(PATH, gone))).result, undefined);
  strictEqual(gone.count, ALL_MISSED);
});

test('a scan that fails is not an answer', async () => {
  await rejects(timed(findDevice(PATH, scanner('fails'))));
});

test('a card that was pulled is told as gone, and how long it took', async () => {
  const { result, ms } = await timed(goneAfter(PATH, scanner([])));
  strictEqual(result, TARGET_RESCAN.RETRIES * TARGET_RESCAN.INTERVAL_MS);
  strictEqual(ms, result);
});

test('a reader that lists the card for a while after it was pulled', async () => {
  const late = Array.from({ length: 12 }, () => [card]);
  const { result } = await timed(goneAfter(PATH, scanner(...late, [])));
  ok(result !== null && result > 12 * TARGET_RESCAN.INTERVAL_MS && result < TIMING.UNPLUG_WAIT, `${result}`);
});

test('a card that stays keeps the first error after the wait, and is not looked for again', async () => {
  const scan = scanner([card]);
  const { result, ms } = await timed(goneAfter(PATH, scan));
  strictEqual(result, null);
  strictEqual(ms, TIMING.UNPLUG_WAIT);

  const asked = scan.count;
  await timed(new Promise((done) => setTimeout(done, ALL_MISSED * TARGET_RESCAN.INTERVAL_MS)));
  strictEqual(scan.count, asked);
});

test('a scan missed now and then does not make a card gone', async () => {
  const blinking = Array.from({ length: 60 }, (_, i) => (i % ALL_MISSED === 0 ? [card] : []));
  strictEqual((await timed(goneAfter(PATH, scanner(...blinking, [card])))).result, null);
});

test('a scan that fails or hangs says nothing of the card', async () => {
  strictEqual((await timed(goneAfter(PATH, scanner('fails')))).result, null);
  const hung = await timed(goneAfter(PATH, scanner('hangs')));
  strictEqual(hung.result, null);
  strictEqual(hung.ms, TIMING.UNPLUG_WAIT);
});
