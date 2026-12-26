// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import {
  Download,
  HardDrive,
  CircleCheck,
  CircleX,
  CircleStop,
  Check,
  Archive,
  Shield,
  ShieldCheck,
  Cpu,
  Layers,
  FolderOpen,
  FileCog,
  KeyRound,
} from 'lucide-react';
import { UI, FLASH_PREP_STAGE } from '../../config';
import type { FlashPrepStage } from '../../types';

export type FlashStage =
  | 'authorizing'
  | 'downloading'
  | 'verifying_sha'
  | 'decompressing'
  | 'preparing'
  | typeof FLASH_PREP_STAGE.EXTRACTING
  | typeof FLASH_PREP_STAGE.FETCHING_KEYS
  | typeof FLASH_PREP_STAGE.APPLYING_PROFILE
  | 'qdl_sahara'
  | 'qdl_firehose'
  | 'flashing'
  | 'verifying'
  | 'complete'
  | 'cancelled'
  | 'error';

interface FlashStageIconProps {
  stage: FlashStage;
  size?: number;
}

export function FlashStageIcon({ stage, size = UI.ICON_SIZE.FLASH_STAGE }: FlashStageIconProps) {
  switch (stage) {
    case 'authorizing':
      return <Shield size={size} className="stage-icon authorizing" />;
    case 'downloading':
      return <Download size={size} className="stage-icon downloading" />;
    case 'verifying_sha':
      return <ShieldCheck size={size} className="stage-icon verifying-sha" />;
    case 'decompressing':
      return <Archive size={size} className="stage-icon decompressing" />;
    case 'preparing':
      return <FileCog size={size} className="stage-icon decompressing" />;
    case FLASH_PREP_STAGE.EXTRACTING:
      return <FolderOpen size={size} className="stage-icon decompressing" />;
    case FLASH_PREP_STAGE.FETCHING_KEYS:
      return <KeyRound size={size} className="stage-icon decompressing" />;
    case FLASH_PREP_STAGE.APPLYING_PROFILE:
      return <FileCog size={size} className="stage-icon decompressing" />;
    case 'qdl_sahara':
      return <Cpu size={size} className="stage-icon flashing" />;
    case 'qdl_firehose':
      return <Layers size={size} className="stage-icon flashing" />;
    case 'flashing':
      return <HardDrive size={size} className="stage-icon flashing" />;
    case 'verifying':
      return <Check size={size} className="stage-icon verifying" />;
    case 'complete':
      return <CircleCheck size={size} className="stage-icon complete" />;
    case 'cancelled':
      return <CircleStop size={size} className="stage-icon cancelled" />;
    case 'error':
      return <CircleX size={size} className="stage-icon error" />;
  }
}

// eslint-disable-next-line react-refresh/only-export-components
export function getStageKey(stage: FlashStage): string {
  switch (stage) {
    case 'authorizing':
      return 'flash.authorizing';
    case 'downloading':
      return 'flash.downloading';
    case 'verifying_sha':
      return 'flash.verifyingSha';
    case 'decompressing':
      return 'flash.decompressing';
    case 'preparing':
      return 'flash.preparingImage';
    case FLASH_PREP_STAGE.EXTRACTING:
      return 'flash.extracting';
    case FLASH_PREP_STAGE.FETCHING_KEYS:
      return 'flash.fetchingKeys';
    case FLASH_PREP_STAGE.APPLYING_PROFILE:
      return 'flash.applyingProfile';
    case 'qdl_sahara':
      return 'flash.qdlSahara';
    case 'qdl_firehose':
      return 'flash.qdlFirehose';
    case 'flashing':
      return 'flash.writing';
    case 'verifying':
      return 'flash.verifying';
    case 'complete':
      return 'flash.complete';
    case 'cancelled':
      return 'flash.cancelledTitle';
    case 'error':
      return 'flash.failed';
  }
}

// eslint-disable-next-line react-refresh/only-export-components
export function prepScreenStage(prep: FlashPrepStage): FlashStage {
  return prep === FLASH_PREP_STAGE.COPYING ? 'preparing' : prep;
}

/** Macro phases shown as progress dots: Download · Prepare · Write · Verify. */
export type FlashPhase = 'download' | 'prepare' | 'write' | 'verify';

/** Canonical phase order. */
// eslint-disable-next-line react-refresh/only-export-components
export const PHASE_ORDER: FlashPhase[] = ['download', 'prepare', 'write', 'verify'];

/** Maps a stage to its macro phase, or null for stages without a dot (authorizing/complete/cancelled/error). */
// eslint-disable-next-line react-refresh/only-export-components
export function stagePhase(stage: FlashStage): FlashPhase | null {
  switch (stage) {
    case 'downloading':
    case 'verifying_sha':
      return 'download';
    case 'decompressing':
    case 'preparing':
    case FLASH_PREP_STAGE.EXTRACTING:
    case FLASH_PREP_STAGE.FETCHING_KEYS:
    case FLASH_PREP_STAGE.APPLYING_PROFILE:
      return 'prepare';
    case 'qdl_sahara':
    case 'qdl_firehose':
    case 'flashing':
      return 'write';
    case 'verifying':
      return 'verify';
    case 'authorizing':
    case 'complete':
    case 'cancelled':
    case 'error':
      return null;
  }
}

/** Stages shown with an indeterminate (breathing) bar instead of a percentage. */
const INDETERMINATE_STAGES: FlashStage[] = [
  'decompressing', 'verifying_sha', 'preparing', FLASH_PREP_STAGE.EXTRACTING,
  FLASH_PREP_STAGE.FETCHING_KEYS, FLASH_PREP_STAGE.APPLYING_PROFILE, 'qdl_sahara',
];

/** True when a stage has no meaningful percentage and uses the indeterminate bar. */
// eslint-disable-next-line react-refresh/only-export-components
export function isIndeterminateStage(stage: FlashStage): boolean {
  return INDETERMINATE_STAGES.includes(stage);
}
