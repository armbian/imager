// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import type { SelectionStep } from '../types';
import { isStepDone, type StepStatus } from './selectionSteps';

export type ReturnPlace = SelectionStep | 'edlDevice' | 'confirm' | 'home';

/** Where the home is waiting: the first step still to do. */
export function returnPlace(steps: StepStatus[], isEdl: boolean): ReturnPlace {
  if (steps.length === 0) return 'home';
  const next = steps.find(({ state }) => !isStepDone(state));
  if (!next) return 'confirm';
  return next.key === 'device' && isEdl ? 'edlDevice' : next.key;
}

/** Distances in px from the right end of the bar. */
export interface BarExtent {
  left: number;
  right: number;
}

/** The pill is two round caps and a square body stretched between their middles, so only transforms move. */
export function pillVariables(home: BarExtent, backWidth: number, height: number): Record<string, string> {
  const body = ({ left, right }: BarExtent) => String((left - right - height) / height);
  const back = { left: backWidth, right: 0 };
  return {
    '--home-left': `${height - home.left}px`,
    '--home-right': `${-home.right}px`,
    '--home-body': body(home),
    '--back-left': `${height - back.left}px`,
    '--back-body': body(back),
    '--steps-cut': `${Math.max(0, home.left - back.left)}px`,
  };
}
