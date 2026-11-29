// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import { RotateCcw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { FlashStage } from './FlashStageIcon';

interface FlashActionsProps {
  stage: FlashStage;
  onComplete: () => void;
  onBack: () => void;
  onRetry: () => void;
  onCancel: () => void;
  cancelPending: boolean;
  actionPending: boolean;
}

export function FlashActions({
  stage,
  onComplete,
  onBack,
  onRetry,
  onCancel,
  cancelPending,
  actionPending,
}: FlashActionsProps) {
  const { t } = useTranslation();

  if (stage === 'complete') {
    return (
      <div className="flash-actions-inline">
        <button className="btn btn-secondary" onClick={onBack} disabled={actionPending}>
          {t('flash.flashAnother')}
        </button>
        <button className="btn btn-primary" onClick={onComplete} disabled={actionPending}>
          {t('flash.done')}
        </button>
      </div>
    );
  }

  if (stage === 'error') {
    return (
      <div className="flash-actions-inline">
        <button className="btn btn-secondary" onClick={onBack} disabled={actionPending}>
          {t('flash.cancel')}
        </button>
        <button className="btn btn-primary" onClick={onRetry} disabled={actionPending}>
          <RotateCcw size={16} />
          {t('flash.retry')}
        </button>
      </div>
    );
  }

  return (
    <div className="flash-actions-inline">
      <button
        className="btn btn-secondary"
        onClick={onCancel}
        disabled={cancelPending || stage === 'finalizing'}
      >
        {cancelPending ? t('flash.cancelling') : t('flash.cancel')}
      </button>
    </div>
  );
}
