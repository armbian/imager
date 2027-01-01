// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { NO_TIME, watchTime, type TimeLeft, type TimeWatch } from '../../src/utils/timeLeft';

const MB = 1_000_000;
const MIB = 1024 * 1024;
const CARD = 3036 * MB;
const TICK_MS = 50;

/** Null is unknown, 0 less than a minute and Infinity more than an hour */
const inMinutes = (words: TimeLeft) =>
  words.kind === 'minutes' ? words.count : { unknown: null, underMinute: 0, oneMinute: 1, overHour: Infinity }[words.kind];

/** What is said when the time left becomes each of these, in seconds, one second after the other */
function saidFor(...lefts: number[]) {
  const beforeItSpeaks = [99, 99, 99, 99, 99];
  let watch = NO_TIME;
  const said = [...beforeItSpeaks, ...lefts].map((left, second) => {
    const done = (second + 1) * MB;
    watch = watchTime(watch, { at: second * 1000, done, total: done + left * MB + 1 });
    return inMinutes(watch.shown);
  });
  return said.slice(beforeItSpeaks.length);
}

test('the words are the whole minutes left, with words of their own under two and from an hour', () => {
  for (const [seconds, said] of [[0, 0], [59, 0], [60, 1], [89, 1], [90, 2], [149, 2], [150, 3], [3599, 60], [3600, Infinity], [90_000, Infinity]]) {
    deepStrictEqual(saidFor(seconds), [said], `${seconds} seconds`);
  }
});

test('longer words wait for the estimate to be well past the edge, shorter ones come within ten seconds', () => {
  for (const [before, after, said] of [
    [50, 74, 0], [50, 75, 1],
    [80, 104, 1], [80, 106, 2],
    [600, 692, 10], [600, 694, 12],
    [3540, 3926, 59], [3540, 3928, Infinity],
    [70, 51, 1], [70, 49, 0],
    [100, 81, 2], [100, 79, 1],
    [4000, 3591, Infinity], [4000, 3589, 60],
  ]) {
    strictEqual(saidFor(before, after)[1], said, `from ${before} to ${after} seconds`);
  }
});

test('an estimate that trembles at an edge keeps its words', () => {
  deepStrictEqual(saidFor(95, 84, 96, 82, 103, 88, 99), [2, 2, 2, 2, 2, 2, 2]);
  deepStrictEqual(saidFor(85, 96, 84, 103, 88, 99), [1, 1, 1, 1, 1, 1]);
});

interface Phase {
  total: number;
  /** MB a second, at this second and with these MB done */
  speed: (second: number, done: number) => number;
  /** How many bytes the count moves by */
  step?: number;
}

const every = (ms: number) => (at: number) => at % ms === 0;

/** Plays a phase to its end: the second and the words of every change, how many were for longer, and the error in percent at 10, 50 and 90 percent */
function play({ total, speed, step = 1 }: Phase, isLook = every(250)) {
  const looks: { at: number; done: number; said: number | null; endsAt: number | null }[] = [];
  let watch = NO_TIME;
  let at = 0;
  for (let bytes = 0; bytes < total; at += TICK_MS) {
    if (isLook(at)) {
      const done = Math.floor(bytes / step) * step;
      watch = watchTime(watch, { at, done, total });
      looks.push({ at, done, said: inMinutes(watch.shown), endsAt: watch.endsAt });
    }
    bytes += (speed(at / 1000, bytes / MB) * MB * TICK_MS) / 1000;
  }
  const changes = looks.filter(({ said }, i) => i > 0 && said !== looks[i - 1].said).map(({ at, said }) => [at / 1000, said]);
  const known = changes.flatMap(([, said]) => said ?? []);
  const errors = [10, 50, 90].map((percent) => {
    const look = looks.find(({ done }) => done >= (total * percent) / 100);
    return look && look.endsAt !== null ? (100 * (look.endsAt - at)) / (at - look.at) : null;
  });
  return { looks, changes, ups: known.filter((said, i) => i > 0 && said > known[i - 1]).length, errors };
}

test('nothing is said before three changes and five seconds of data', () => {
  for (const [gap, second] of [[0.25, 5.25], [2, 8], [3, 9], [16, 48]]) {
    strictEqual(play({ total: 100 * MB, speed: () => 1, step: gap * MB }).changes[0][0], second, `a change every ${gap} seconds`);
  }
});

test('the wait for a password, before the first byte, is not counted', () => {
  const asked = play({ total: CARD, step: 32 * MIB, speed: (second) => (second < 90 ? 0 : 8) });
  const plain = play({ total: CARD, step: 32 * MIB, speed: () => 8 });
  deepStrictEqual(asked.changes, plain.changes.map(([second, said]) => [Number(second) + 90, said]));
});

test('the speed is that of the last 20 seconds', () => {
  const { looks } = play({ total: 2000 * MB, speed: (second) => (second < 30 ? 10 : 20) });
  const endsAt = (second: number) => looks.find(({ at }) => at === second * 1000)?.endsAt;
  strictEqual(endsAt(45), 125_000, 'five of them were slower');
  strictEqual(endsAt(50), 115_000);
});

test('between two changes of the count, here at 60 and 80 seconds, the time keeps going down', () => {
  deepStrictEqual(play({ total: 125 * MB, speed: () => 1, step: 20 * MB }).changes, [[60, 1], [75.25, 0]]);
});

test('a count that stops is unknown after five seconds, and then only the new data counts', () => {
  const run = play({ total: 3100 * MB, speed: (second) => (second < 40 ? 10 : second < 60 ? 0 : 30) });
  deepStrictEqual(run.changes, [[5.25, 5], [45, null], [65.25, 1], [100.25, 0]]);
});

test('slow steps are not a silence until the count is three steps late', () => {
  const run = play({ total: 390 * MB, step: 10 * MB, speed: (second) => (second >= 45 && second < 100 ? 0 : 1) });
  deepStrictEqual(run.changes.slice(0, 3), [[30, 6], [70, null], [125, 5]]);
});

test('a long wait after the first bytes is not taken for a slow step', () => {
  const run = play({ total: CARD, speed: (second) => (second >= 0.25 && second < 10 ? 0 : 30) });
  deepStrictEqual(run.changes, [[15.25, 2], [31, 1], [61, 0]]);
});

test('a wait after the first bytes, short or long, does not make the first words wrong', () => {
  deepStrictEqual(play({ total: CARD, speed: (second) => (second >= 0.5 && second < 10 ? 0 : 30) }).changes, [[15.25, 2], [30.75, 1], [60.75, 0]]);
  const short = play({ total: CARD, speed: (second) => (second >= 0.5 && second < 4.5 ? 0 : 10) });
  deepStrictEqual(short.changes.slice(0, 2), [[9.75, 5], [47.75, 4]]);
  strictEqual(short.ups, 0);
});

test('a wait is measured against the longest gap, not against the last one', () => {
  const run = play({ total: 390 * MB, step: 10 * MB, speed: (second) => (second < 20 ? 2.5 : second < 24 ? 10 : second < 31 ? 0 : 5) });
  deepStrictEqual(run.changes, [[12, 2], [24, 1], [45, 0]]);
});

const unseen = (at: number) => every(250)(at) && (at <= 30_000 || at >= 60_000);

test('bytes that kept coming while nobody was looking are not a silence', () => {
  const run = play({ total: CARD, speed: () => 10 }, unseen);
  deepStrictEqual(run.changes, [[5.25, 5], [60, 4], [103.75, 3], [163.75, 2], [223.75, 1], [253.75, 0]]);
  const saidAfter = (speed: number) => play({ total: CARD, speed: (second) => (second >= 30 && second < 60 ? speed : 10) }, unseen).looks.find(({ at }) => at === 60_000)?.said;
  ok(saidAfter(4) !== null, 'slower, and still writing');
  strictEqual(saidAfter(2), null, 'as good as stopped');
});

test('a computer that slept says nothing until it has new data', () => {
  const run = play({ total: CARD, speed: (second) => (second >= 22 && second < 77 ? 0 : 30) }, (at) => every(250)(at) && (at <= 20_000 || at >= 80_000));
  deepStrictEqual(run.changes, [[5.25, 2], [80, null], [85, 1], [106.25, 0]]);
});

const look = (watch: TimeWatch, second: number, mb: number) => watchTime(watch, { at: second * 1000, done: mb * MB, total: 401 * MB });

/** Ten seconds at 10 MB a second, with 30 seconds to go */
const speaking = Array.from({ length: 11 }, (_, second) => second).reduce((watch, second) => look(watch, second, 1 + second * 10), NO_TIME);

test('nothing is known without a total, or once every byte is done', () => {
  strictEqual(inMinutes(speaking.shown), 0);
  strictEqual(watchTime(NO_TIME, { at: 0, done: MB, total: 0 }), NO_TIME);
  strictEqual(watchTime(speaking, { at: 11_000, done: 111 * MB, total: 0 }), NO_TIME);
  strictEqual(look(speaking, 11, 401), NO_TIME);
});

test('a count that goes back starts again', () => {
  let watch = speaking;
  const said = [1, 3, 5, 7, 9, 11].map((mb, i) => {
    watch = look(watch, 11 + i, mb);
    return inMinutes(watch.shown);
  });
  deepStrictEqual(said, [null, null, null, null, null, 3]);
  strictEqual(look(speaking, 11, 0), NO_TIME);
});

test('the same object comes back when nothing it remembers changed, and the one given is left as it was', () => {
  const before = structuredClone(speaking);
  strictEqual(look(speaking, 10.25, 101), speaking);
  strictEqual(look(NO_TIME, 10.25, 0), NO_TIME);
  strictEqual(look(speaking, 11, 111).shown, speaking.shown, 'new bytes, the same words');
  const silent = look(speaking, 15, 101);
  strictEqual(inMinutes(silent.shown), null);
  strictEqual(look(silent, 15.25, 101), silent);
  deepStrictEqual(speaking, before);
});

/** A speed that changes every second, in the same way at every run */
function wandering(speed: number, amount: number) {
  let seed = 1;
  const speeds = Array.from({ length: 1200 }, () => {
    seed = (seed * 16807) % 2147483647;
    return speed * (1 + amount * ((2 * seed) / 2147483647 - 1));
  });
  return (second: number) => speeds[Math.floor(second)];
}

const card = (speed: Phase['speed'], step?: number): Phase => ({ total: CARD, speed, step });
const linux = (speed: number) => card(() => speed, 32 * MIB);

/** A card on Linux that takes these seconds for its pieces, one after the other and then again */
const pieces = (...seconds: number[]) => card((_, done) => (32 * MIB) / MB / seconds[Math.floor((done * MB) / (32 * MIB)) % seconds.length], 32 * MIB);

test('a card that stops now and then to clean up still gets a time, and keeps it', () => {
  const seldom = [...Array.from({ length: 30 }, () => 1), 10];
  for (const [seconds, lost] of [[[2, 7], 0], [[4, 13.5], 0], [[1.5, 1.5, 6.5], 0], [[0.5, 4], 0], [seldom, 1]] as const) {
    const { looks, changes } = play(pieces(...seconds));
    const silent = looks.filter(({ said }) => said === null).length / looks.length;
    ok(silent < 0.2, `${seconds}: silent for ${Math.round(silent * 100)} percent`);
    strictEqual(changes.filter(([, said]) => said === null).length, lost, `${seconds}: how often the words are taken back`);
  }
});

test('after a pause of ten seconds a stop is told only when it lasts five seconds longer', () => {
  const run = play(card((second) => ((second >= 30 && second < 40) || (second >= 60 && second < 120) ? 0 : 30)));
  deepStrictEqual(run.changes.filter(([, said]) => said === null), [[35, null], [75.25, null]]);
});

// The errors allowed at 10, 50 and 90 percent, null where it must be silent, then the changes of the words and those for longer
const PHASES: [name: string, phase: Phase, errors: (number | null)[], changes: number, ups: number][] = [
  ['a steady card', card(() => 30), [1, 1, 1], 3, 0],
  ['a card that wanders by 40 percent', card(wandering(30, 0.4)), [10, 10, 10], 3, 0],
  ['a fast cache before a slow card', card((_, done) => (done < 800 ? 90 : 12)), [null, 1, 1], 5, 2],
  ['a card with a pause of 8 seconds', card((second) => (second >= 40 && second < 48 ? 0 : 30)), [10, 1, 1], 4, 0],
  ['a card with stalls of 2 seconds', card((second) => (second % 12 >= 10 ? 0 : 30)), [5, 5, 5], 3, 0],
  ['Linux at 2 MB/s', linux(2), [5, 5, 5], 26, 0],
  ['Linux at 4 MB/s', linux(4), [5, 5, 5], 13, 0],
  ['Linux at 6 MB/s', linux(6), [5, 5, 5], 9, 0],
  ['Linux at 8 MB/s', linux(8), [5, 5, 5], 7, 0],
  ['Linux at 30 MB/s', linux(30), [5, 5, 5], 3, 0],
  ['Linux at 4 MB/s, with pieces that vary by a third', pieces(...Array.from({ length: 90 }, (_, piece) => wandering(8.4, 0.35)(piece))), [5, 5, 15], 13, 0],
  ['a download of 18 minutes that wanders by 50 percent', { total: 1620 * MB, speed: wandering(1.5, 0.5) }, [10, 10, 10], 21, 0],
  ['a download at 10, then 2, then 6 MB/s', { total: 600 * MB, speed: (_, done) => (done < 200 ? 10 : done < 400 ? 2 : 6) }, [65, 85, 1], 7, 3],
  ['a Qualcomm board', card((second) => (second % 1.25 < 0.8 ? 42 : 0), MIB), [5, 5, 5], 3, 0],
];

for (const [name, phase, limits, changes, ups] of PHASES) {
  for (const ms of [250, 1000]) {
    test(`${name} keeps within its limits, looked at every ${ms} ms`, () => {
      const run = play(phase, every(ms));
      run.errors.forEach((error, i) => {
        const limit = limits[i];
        ok(limit === null ? error === null : error !== null && Math.abs(error) <= limit, `${[10, 50, 90][i]} percent: ${error}, the limit is ${limit}`);
      });
      ok(run.changes.length <= changes, `${run.changes.length} changes`);
      ok(run.ups <= ups, `${run.ups} for longer`);
    });
  }
}
