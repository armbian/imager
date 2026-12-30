// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

// What a flash run does with an image: which file it opens, the steps it shows and what a failure says about the file

import type { FlashPhase, FlashProgress } from '../types';
import { isQdlWriteStage } from '../types';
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
