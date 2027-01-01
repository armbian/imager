// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// What the page of a write says from the answers of the backend: the phase under way, how far it is and how long it still takes

import { QDL_STAGE } from '../config/constants';
import { isIdleFlashProgress, isQdlWriteDone, isQdlWriteStage, type DownloadProgress, type FlashPhase, type FlashProgress } from '../types';
import { percentOf } from './index';
import { NO_TIME, watchTime, type TimeWatch } from './timeLeft';

export interface PhaseLook {
  phase: FlashPhase;
  /** Null while nobody can know it */
  percent: number | null;
  time: TimeWatch;
}

export const beginPhase = (phase: FlashPhase): PhaseLook => ({ phase, percent: null, time: NO_TIME });

/** Within a phase the percentage never goes back */
function countBytes(look: PhaseLook, phase: FlashPhase, done: number, total: number, at: number): PhaseLook {
  const before = look.phase === phase ? look : beginPhase(phase);
  const percent = percentOf(done, total);
  return {
    phase,
    percent: percent === null ? null : Math.max(percent, before.percent ?? 0),
    time: watchTime(before.time, { at, done, total }),
  };
}

export interface DownloadLook extends PhaseLook {
  /** The checksum counts nothing, and its flag goes off before the file has its name: the bytes must not come back */
  isChecking: boolean;
}

export const NEW_DOWNLOAD: DownloadLook = { ...beginPhase('download'), isChecking: false };

/** The same object comes back while there is nothing to show: a cached image never downloads a byte */
export function watchDownload(look: DownloadLook, prog: DownloadProgress, at: number): DownloadLook {
  if (look.isChecking) return look;
  if (prog.is_verifying_sha) return { ...NEW_DOWNLOAD, isChecking: true };
  if (prog.downloaded_bytes === 0) return look;
  return { ...look, ...countBytes(look, 'download', prog.downloaded_bytes, prog.total_bytes, at) };
}

export interface RunLook extends PhaseLook {
  /** A Qualcomm board says by itself which step it is at */
  isBoard: boolean;
}

export const beginRun = (phase: 'prepare' | 'write', isBoard: boolean): RunLook => ({ ...beginPhase(phase), isBoard });

/** Setting up a blank module changes the board, but nothing of the image is written yet */
const writesImage = (qdlStage: string) => isQdlWriteStage(qdlStage) && qdlStage !== QDL_STAGE.PROVISIONING;

export function watchRun(look: RunLook, prog: FlashProgress, at: number): RunLook {
  const preparing = { ...look, ...beginPhase('prepare') };
  const counting = (phase: 'write' | 'verify', done: number) => ({ ...look, ...countBytes(look, phase, done, prog.total_bytes, at) });

  if (prog.prep_stage) return preparing;
  // Between the last step of the preparation and the first byte
  if (look.phase === 'prepare' && isIdleFlashProgress(prog)) return look;
  if (look.isBoard) {
    const stage = prog.qdl_stage;
    if (!stage || isQdlWriteDone(stage)) return look;
    return writesImage(stage) ? counting('write', prog.written_bytes) : preparing;
  }
  return prog.is_verifying ? counting('verify', prog.verified_bytes) : counting('write', prog.written_bytes);
}
