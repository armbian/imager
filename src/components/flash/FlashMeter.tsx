// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import type { FlashStage } from '../../types';
import type { TimeLeft } from '../../utils/timeLeft';
import { ProgressTrack } from '../shared';

interface FlashMeterProps {
  /** Each has its own bar: the one before would run back to zero */
  stage: FlashStage;
  percent: number | null;
  timeLeft: TimeLeft;
  isShown: boolean;
}

/** How long the phase still takes and how far it is. Not in a live region: a screen reader would never stop */
export function FlashMeter({ stage, percent, timeLeft, isShown }: FlashMeterProps) {
  const { t } = useTranslation();

  return (
    <div className={`flash-meter${isShown ? '' : ' is-off'}`}>
      <p>
        <span>{t(`flash:timeLeft.${timeLeft.kind}`, timeLeft)}</span>
        {percent !== null && <b>{percent}%</b>}
      </p>
      <ProgressTrack key={stage} percent={percent} aria-hidden="true" />
    </div>
  );
}
