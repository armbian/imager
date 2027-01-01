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

/** True once the run has written something: before that, a failure says nothing about the image */
export function writeStarted(prog: FlashProgress): boolean {
  if (prog.is_waiting) return false;
  return prog.written_bytes > 0 || prog.verified_bytes > 0 || prog.is_verifying || isQdlWriteStage(prog.qdl_stage);
}

// What one attempt left on the device, from the least to the most. `sent` has every byte and no word that they were kept.
const OUTCOMES = ['none', 'unknown', 'part', 'sent', 'whole'] as const;

export type WriteOutcome = (typeof OUTCOMES)[number];

export interface DeviceWrites {
  /** Left by the attempts before this one */
  before: WriteOutcome;
  current: WriteOutcome;
  /** The backend has spoken of this attempt */
  isReported: boolean;
}

export type Written = 'untouched' | 'partly' | null;

export const NO_WRITES: DeviceWrites = { before: 'none', current: 'none', isReported: false };

/** Codes given only by the checks that come before the first byte */
const BEFORE_WRITE: ErrorCode[] = [
  'DEVICE_INVALID_PATH', 'DEVICE_NOT_FOUND', 'DEVICE_CHANGED', 'DEVICE_READ_ONLY', 'DEVICE_IN_USE', 'DEVICE_SYSTEM_BLOCKED', 'DEVICE_TOO_SMALL',
  'DEVICE_OPEN_FAILED', 'AUTH_CANCELLED', 'AUTH_FAILED', 'QDL_DEVICE_NOT_FOUND', 'QDL_MULTIPLE_DEVICES', 'QDL_DRIVER_MISSING',
  'QDL_PERMISSION_DENIED', 'QDL_CONNECTION_FAILED', 'QDL_LOADER_UNAVAILABLE', 'QDL_UFS_BLANK',
];

/** A run can end with these before it clears the numbers of the flash before it */
const BEFORE_ITS_NUMBERS: ErrorCode[] = ['FLASH_BUSY', 'CANCELLED', 'QDL_CANCELLED', 'UNKNOWN'];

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

export function beginWrite(writes: DeviceWrites): DeviceWrites {
  return { before: leftBy(writes), current: 'unknown', isReported: false };
}

/** A look at a run under way: it only ever adds. The same object comes back when nothing changed */
export function watchWrite(writes: DeviceWrites, prog: FlashProgress): DeviceWrites {
  if (prog.is_waiting) return writes;
  const seen = outcomeOf(prog);
  const current = OUTCOMES.indexOf(seen) > OUTCOMES.indexOf(writes.current) ? seen : writes.current;
  return writes.isReported && current === writes.current ? writes : { ...writes, current, isReported: true };
}

/** The attempt failed: `prog` is null when the backend did not answer */
export function endWrite(writes: DeviceWrites, code: ErrorCode, prog: FlashProgress | null): DeviceWrites {
  const numbers = writes.isReported || !BEFORE_ITS_NUMBERS.includes(code) ? prog : null;
  const seen = numbers ? watchWrite(writes, numbers) : writes;
  if (code === 'WRITE_FAILED') return { ...seen, current: 'part' };
  const isUntouched = seen.current === 'unknown' && (BEFORE_WRITE.includes(code) || (numbers !== null && outcomeOf(numbers) === 'none'));
  return isUntouched ? { ...seen, current: 'none' } : seen;
}

/** What can be said of the device beside this error. Null says nothing, because it is not known or would mislead */
export function writtenState(writes: DeviceWrites, code: ErrorCode): Written {
  if (NOTHING_TO_SAY.includes(code)) return null;
  const left = leftBy(writes);
  if (left === 'none') return 'untouched';
  return left === 'part' ? 'partly' : null;
}

/** What to avoid here is a choice still to make, whatever the device holds */
const WARNS_OF_A_CHOICE: ErrorCode[] = ['DEVICE_SYSTEM_BLOCKED', 'SHA_UNAVAILABLE'];

/** The other warnings are about a device that was written: beside "nothing was changed" they would only frighten */
export function needsWarning(code: ErrorCode, written: Written): boolean {
  return written !== 'untouched' || WARNS_OF_A_CHOICE.includes(code);
}

/** `board` is the photo of the board with what the app is doing, from the download to the end */
export type FlashScreen = 'board' | 'authorizing' | 'error' | 'cancelled';

export function flashScreen(stage: FlashStage): FlashScreen {
  return stage === 'authorizing' || stage === 'error' || stage === 'cancelled' ? stage : 'board';
}
