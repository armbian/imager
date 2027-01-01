// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// How long the phase under way still takes, in words that change only when the estimate really moves

import { TIME_LEFT } from '../config/constants';

const { MINUTE_MS, HOUR_MS, WINDOW_MS, WINDOW_SHARE, MIN_CHANGES, MIN_DATA_MS, START_MS, SILENCE_MS, SILENCE_RATIO, UP_MS, UP_SHARE, DOWN_MS } = TIME_LEFT;

export type TimeLeft = { kind: 'unknown' } | { kind: 'underMinute' } | { kind: 'oneMinute' } | { kind: 'minutes'; count: number } | { kind: 'overHour' };

export interface TimeSample {
  /** Milliseconds of a clock that never goes back */
  at: number;
  done: number;
  total: number;
}

/** A moment when the count moved: a look that finds the same number says nothing of the speed */
type Change = Pick<TimeSample, 'at' | 'done'>;

export interface TimeWatch {
  shown: TimeLeft;
  /** When the phase should end, null while nobody can know */
  endsAt: number | null;
  /** The longest wait the count came back from: one like it is a habit of the device, not a stop */
  pause: number;
  changes: readonly Change[];
}

/** The start of every phase */
export const NO_TIME: TimeWatch = { shown: { kind: 'unknown' }, endsAt: null, pause: 0, changes: [] };

const lastOf = (changes: readonly Change[]) => changes[changes.length - 1];
const countOf = (changes: readonly Change[]) => (changes.length > 0 ? lastOf(changes).done : 0);
const spanOf = (changes: readonly Change[]) => lastOf(changes).at - changes[0].at;
const speedOf = (changes: readonly Change[]) => (lastOf(changes).done - changes[0].done) / spanOf(changes);
const isEnough = (changes: readonly Change[]) => changes.length >= MIN_CHANGES && spanOf(changes) >= MIN_DATA_MS;

/** A wait out of proportion with the other changes. One that brought its bytes is not: nobody was looking */
function isSilence(from: Change, to: Change, others: readonly Change[], least: number): boolean {
  const wait = to.at - from.at;
  const longest = Math.max(...others.slice(1).map(({ at }, index) => at - others[index].at));
  return wait >= Math.max(least, longest * SILENCE_RATIO) && to.done - from.done < (wait * speedOf(others)) / SILENCE_RATIO;
}

/** The last seconds, more of them while there is long to go, or as far back as it takes to know the speed */
function recent(changes: readonly Change[], total: number): readonly Change[] {
  const rest = changes.slice(1);
  if (!isEnough(rest)) return changes;
  const left = (total - lastOf(changes).done) / speedOf(changes);
  const window = Math.max(WINDOW_MS, Math.min(left, HOUR_MS) * WINDOW_SHARE);
  return spanOf(changes) > window ? recent(rest, total) : changes;
}

function withChange(changes: readonly Change[], pause: number, now: Change, total: number): Pick<TimeWatch, 'changes' | 'pause'> {
  const all = [...changes, now];
  // Until it speaks, a slow step and a silence look the same: only the change after them tells them apart
  if (all.length >= MIN_CHANGES && !isEnough(changes)) {
    const [from, to] = all.slice(-MIN_CHANGES);
    const rest = all.slice(1 - MIN_CHANGES);
    if (isSilence(from, to, rest, START_MS + pause)) return { changes: rest, pause: to.at - from.at };
  }
  return { changes: recent(all, total), pause };
}

/** Rounded, 0 when less than one and Infinity from an hour */
const minutesIn = (ms: number) => (ms < MINUTE_MS ? 0 : ms < HOUR_MS ? Math.round(ms / MINUTE_MS) : Infinity);

function wordsFor(ms: number): TimeLeft {
  const count = minutesIn(ms);
  if (count === 0) return { kind: 'underMinute' };
  if (count === 1) return { kind: 'oneMinute' };
  return count === Infinity ? { kind: 'overHour' } : { kind: 'minutes', count };
}

const MINUTES_SAID = { underMinute: 0, oneMinute: 1, overHour: Infinity } as const;

/** The words on screen stay as long as they are right within the margins */
function nextWords(shown: TimeLeft, left: number): TimeLeft {
  if (shown.kind === 'unknown') return wordsFor(left);
  const said = shown.kind === 'minutes' ? shown.count : MINUTES_SAID[shown.kind];
  const least = minutesIn(Math.min(left - UP_MS, left / (1 + UP_SHARE)));
  const most = minutesIn(left + DOWN_MS);
  return least <= said && said <= most ? shown : wordsFor(left);
}

/** A look at the phase under way. The same object comes back when nothing it remembers changed */
export function watchTime(watch: TimeWatch, { at, done, total }: TimeSample): TimeWatch {
  // A total of 0 is one the server did not say, and a full count has only a flush to wait for
  if (done >= total) return NO_TIME;
  const known = done < countOf(watch.changes) ? NO_TIME : watch;
  const now = { at, done };
  const wentSilent = known.changes.length > 1 && isSilence(lastOf(known.changes), now, known.changes, SILENCE_MS + known.pause);
  const kept = wentSilent ? known.changes.slice(-1) : known.changes;
  const { changes, pause } = done > countOf(kept) ? withChange(kept, known.pause, now, total) : { changes: kept, pause: known.pause };
  const endsAt = isEnough(changes) ? lastOf(changes).at + (total - lastOf(changes).done) / speedOf(changes) : null;
  const shown = endsAt === null ? NO_TIME.shown : nextWords(known.shown, endsAt - at);
  return changes === known.changes && shown === known.shown ? known : { shown, endsAt, pause, changes };
}
