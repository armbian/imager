// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import { usePressGuard } from '../../hooks/usePressGuard';
import type { FlashStage } from '../../types';

interface FlashActionsProps {
  stage: FlashStage;
  /** Cancel was pressed, and the write has not stopped yet */
  isStopping: boolean;
  onComplete: () => void;
  onAnother: () => void;
  onCancel: () => void;
}

export function FlashActions({ stage, isStopping, onComplete, onAnother, onCancel }: FlashActionsProps) {
  const { t } = useTranslation();
  const isComplete = stage === 'complete';
  const guarded = usePressGuard(isComplete);

  return (
    <div className="flash-actions-inline">
      {/* One element from Cancel to the end, so the keyboard keeps its place */}
      <button className="btn btn-secondary" onClick={isComplete ? guarded(onAnother) : onCancel} aria-disabled={isStopping} aria-busy={isStopping}>
        {t(isComplete ? 'flash:success.actions.repeat' : 'common:actions.cancel')}
      </button>
      {isComplete && (
        <button className="btn btn-primary" onClick={guarded(onComplete)}>
          {t('common:actions.done')}
        </button>
      )}
    </div>
  );
}
