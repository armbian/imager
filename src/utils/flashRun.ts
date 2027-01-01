// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// What a flash run does with an image: which file it opens, the steps it shows and what a failure says about the file

import type { FlashPhase, FlashProgress, FlashStage } from '../types';
import { isQdlWriteDone, isQdlWriteStage } from '../types';
import type { ErrorCode } from './appError';
import { isCompressedImage } from './index';

const ARCHIVE_EXT = '.xz';

/** The cached file a download will open: the archive, or what releases up to 2.6.0 unpacked from it. Twin of get_cached_image in src-tauri/src/cache.rs */
export function cachedFileFor(url: string, cachedNames: string[]): string | undefined {
  const archive = url.split(/[?#]/)[0].split('/').pop() ?? '';
  const unpacked = archive.endsWith(ARCHIVE_EXT) ? archive.slice(0, -ARCHIVE_EXT.length) : archive;
  return [archive, unpacked].find((name) => cachedNames.includes(name));
}

interface FlashRun {
  file: string;
  download: boolean;
  hasProfile: boolean;
  /** A board archive is always extracted first */
  isBoardArchive: boolean;
  verify: boolean;
}

export function needsPreparation({ file, hasProfile, isBoardArchive }: Pick<FlashRun, 'file' | 'hasProfile' | 'isBoardArchive'>): boolean {
  return isBoardArchive || hasProfile || isCompressedImage(file);
}

export function flashPhases(run: FlashRun): FlashPhase[] {
  const phases: FlashPhase[] = [];
  if (run.download) phases.push('download');
  if (needsPreparation(run)) phases.push('prepare');
  phases.push('write');
  if (run.verify) phases.push('verify');
  return phases;
}

/** What a flash has done before its turn */
const NOTHING_YET = { total_bytes: 0, written_bytes: 0, verified_bytes: 0, is_verifying: false, progress_percent: 0, is_qdl_mode: false, qdl_stage: null, prep_stage: null };

/** The numbers of the flash that comes after `session`: until it has its turn they are zeros, never those of the one before */
export function numbersAfter(session: number | null, prog: FlashProgress): FlashProgress {
  return prog.session === session ? { ...prog, ...NOTHING_YET } : prog;
}

/** True once the run has written something: before that, a failure says nothing about the image */
export function writeStarted(prog: FlashProgress): boolean {
  return prog.written_bytes > 0 || prog.verified_bytes > 0 || prog.is_verifying || isQdlWriteStage(prog.qdl_stage);
}

// What one attempt left on the device, from the least to the most. `sent` has every byte and no word that they were kept.
const OUTCOMES = ['none', 'unknown', 'part', 'sent', 'whole'] as const;

export type WriteOutcome = (typeof OUTCOMES)[number];

export interface DeviceWrites {
  /** Left by the attempts before this one */
  before: WriteOutcome;
  current: WriteOutcome;
}

export type Written = 'untouched' | 'partly' | 'whole' | null;

export const NO_WRITES: DeviceWrites = { before: 'none', current: 'none' };

/** Codes given only by the checks that come before the first byte */
const BEFORE_WRITE: ErrorCode[] = [
  'DEVICE_INVALID_PATH', 'DEVICE_NOT_FOUND', 'DEVICE_CHANGED', 'DEVICE_READ_ONLY', 'DEVICE_IN_USE', 'DEVICE_SYSTEM_BLOCKED', 'DEVICE_TOO_SMALL',
  'DEVICE_OPEN_FAILED', 'AUTH_CANCELLED', 'AUTH_FAILED', 'QDL_DEVICE_NOT_FOUND', 'QDL_MULTIPLE_DEVICES', 'QDL_DRIVER_MISSING',
  'QDL_PERMISSION_DENIED', 'QDL_CONNECTION_FAILED', 'QDL_LOADER_UNAVAILABLE', 'QDL_UFS_BLANK',
];

/** The first write may have erased something, a failed check follows a whole copy, and a busy device may still be written by the flash before */
const NOTHING_TO_SAY: ErrorCode[] = ['FLASH_BUSY', 'DEVICE_NOT_WRITABLE', 'VERIFY_MISMATCH', 'VERIFY_READ_FAILED'];

/** A writer erases the start of a card before it counts, so a zero after the image was opened proves nothing */
function outcomeOf(prog: FlashProgress): WriteOutcome {
  if (prog.is_verifying || prog.verified_bytes > 0 || isQdlWriteDone(prog.qdl_stage)) return 'whole';
  if (prog.written_bytes > 0) return prog.written_bytes < prog.total_bytes ? 'part' : 'sent';
  const isOpened = prog.is_qdl_mode ? isQdlWriteStage(prog.qdl_stage) : prog.total_bytes > 0;
  return isOpened ? 'unknown' : 'none';
}

function leftBy({ before, current }: DeviceWrites): WriteOutcome {
  if (current === 'none') return before;
  return current === 'unknown' && before === 'part' ? 'part' : current;
}

/** A new attempt has written nothing yet: what the ones before it left is kept apart */
export function nextAttempt(writes: DeviceWrites): DeviceWrites {
  return { before: leftBy(writes), current: 'none' };
}

export function beginWrite(writes: DeviceWrites): DeviceWrites {
  return { before: leftBy(writes), current: 'unknown' };
}

/** A look at a run under way: it only ever adds. The same object comes back when nothing changed */
export function watchWrite(writes: DeviceWrites, prog: FlashProgress): DeviceWrites {
  const seen = outcomeOf(prog);
  return OUTCOMES.indexOf(seen) > OUTCOMES.indexOf(writes.current) ? { ...writes, current: seen } : writes;
}

/** The attempt failed: `prog` is null when the backend did not answer */
export function endWrite(writes: DeviceWrites, code: ErrorCode, prog: FlashProgress | null): DeviceWrites {
  const seen = prog ? watchWrite(writes, prog) : writes;
  if (code === 'WRITE_FAILED') return { ...seen, current: 'part' };
  const isUntouched = seen.current === 'unknown' && (BEFORE_WRITE.includes(code) || (prog !== null && outcomeOf(prog) === 'none'));
  return isUntouched ? { ...seen, current: 'none' } : seen;
}

/** What can be said of the device beside this error. Null says nothing, because it is not known or would mislead */
export function writtenState(writes: DeviceWrites, code: ErrorCode): Written {
  if (NOTHING_TO_SAY.includes(code)) return null;
  if (code === 'DEVICE_DISCONNECTED' && writes.current === 'whole') return 'whole';
  const left = leftBy(writes);
  if (left === 'none') return 'untouched';
  return left === 'part' ? 'partly' : null;
}

/** What a cancelled write came to: it had failed by itself, every byte was written but not checked, nothing was ever written, or part of the system may be there */
type CancelEnd = 'failed' | 'unchecked' | 'untouched' | 'partly';

const CANCELS: ErrorCode[] = ['CANCELLED', 'QDL_CANCELLED'];

/** `code` is the answer of the command */
export function cancelEnd(writes: DeviceWrites, code: ErrorCode): CancelEnd {
  if (!CANCELS.includes(code) && !BEFORE_WRITE.includes(code)) return 'failed';
  if (writes.current === 'whole') return 'unchecked';
  return leftBy(writes) === 'none' ? 'untouched' : 'partly';
}

/** The page of a cancelled write: its sentence, the first two about a Qualcomm board, and whether it can start again from there */
export interface CancelledWrite {
  text: 'beforeWrite' | 'duringWrite' | 'device';
  canRetry: boolean;
}

/** What to avoid here is a choice still to make, whatever the device holds */
const WARNS_OF_A_CHOICE: ErrorCode[] = ['DEVICE_SYSTEM_BLOCKED', 'SHA_UNAVAILABLE'];

/** The other warnings are about a copy cut short: beside "nothing was changed" or a whole copy they would be false */
export function needsWarning(code: ErrorCode, written: Written): boolean {
  return (written !== 'untouched' && written !== 'whole') || WARNS_OF_A_CHOICE.includes(code);
}

/** `board` is the photo of the board with what the app is doing, from the download to the end */
export type FlashScreen = 'board' | 'authorizing' | 'error' | 'cancelled';

/** Nothing runs any more, and the page waits for the person */
export function hasEnded(stage: FlashStage): boolean {
  return stage === 'complete' || stage === 'cancelled' || stage === 'error';
}

export function flashScreen(stage: FlashStage): FlashScreen {
  return stage === 'authorizing' || stage === 'error' || stage === 'cancelled' ? stage : 'board';
}
