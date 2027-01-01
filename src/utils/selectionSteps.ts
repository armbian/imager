// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import type { BlockDevice, BoardInfo, ImageInfo, Manufacturer, SelectionStep } from '../types';
import { isDetectedBoard, isLocalBoard } from './index';

export const SELECTION_STEPS: readonly SelectionStep[] = ['manufacturer', 'board', 'image', 'device'];

/** `readonly` is chosen too, but it comes with the file of the user and cannot be changed by itself. */
export type StepState = 'done' | 'active' | 'locked' | 'readonly';

export interface StepStatus {
  key: SelectionStep;
  state: StepState;
}

export interface Selection {
  manufacturer?: Manufacturer | null;
  board?: BoardInfo | null;
  image?: ImageInfo | null;
  device?: BlockDevice | null;
}

export const isStepDone = (state: StepState): boolean => state === 'done' || state === 'readonly';

/** A file of the user that names no board we know. */
export function isGenericFile({ image, board }: Selection): boolean {
  return !!image?.is_custom && !isDetectedBoard(board);
}

/** Where a click on a step leads. A board known only from its file is in no list, so its panels would open empty. */
export function stepToReopen(step: SelectionStep, board: BoardInfo | null): SelectionStep {
  return step !== 'device' && board && isLocalBoard(board) ? 'manufacturer' : step;
}

/** The steps the user goes through and where each one stands. The header and the home both draw these. */
export function selectionSteps(selection: Selection): StepStatus[] {
  const shown = SELECTION_STEPS.filter((key) => !isGenericFile(selection) || key === 'image' || key === 'device');
  return shown.map((key) => {
    if (selection.image?.is_custom && key !== 'device') return { key, state: 'readonly' };
    if (selection[key]) return { key, state: 'done' };
    const before = SELECTION_STEPS[SELECTION_STEPS.indexOf(key) - 1];
    return { key, state: before && !selection[before] ? 'locked' : 'active' };
  });
}
