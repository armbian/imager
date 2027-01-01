// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import type { UpdateProgress } from '../../contexts/UpdateContext';
import { formatTransfer, percentOf } from '../../utils';
import { ProgressTrack } from './ProgressTrack';

interface UpdateProgressBarProps {
  progress: UpdateProgress;
  variant: 'detail' | 'rail';
  label?: string;
}

export function UpdateProgressBar({ progress, variant, label }: UpdateProgressBarProps) {
  const { t } = useTranslation();
  const percent = percentOf(progress.downloaded, progress.total);
  const transfer = formatTransfer(progress.downloaded, progress.total, t);

  return (
    <div className={`update-progress update-progress--${variant}`}>
      {variant === 'detail' && (
        <div className="update-progress__text">
          <span className="update-progress__label">{label}</span>
          <span className="update-progress__figures">
            {percent === null ? transfer : `${transfer} · ${percent}%`}
          </span>
        </div>
      )}
      <ProgressTrack
        percent={percent}
        role="progressbar"
        aria-label={label ?? t('updates:downloading.title')}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent ?? undefined}
        aria-valuetext={transfer}
      />
    </div>
  );
}
