// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import type { FlashStage } from '../../types';

interface FlashActionsProps {
  stage: FlashStage;
  onComplete: () => void;
  onAnother: () => void;
  onCancel: () => void;
}

export function FlashActions({
  stage,
  onComplete,
  onAnother,
  onCancel,
}: FlashActionsProps) {
  const { t } = useTranslation();

  if (stage === 'complete') {
    return (
      <div className="flash-actions-inline">
        <button className="btn btn-secondary" onClick={onAnother}>
          {t('flash:success.actions.repeat')}
        </button>
        <button className="btn btn-primary" onClick={onComplete}>
          {t('common:actions.done')}
        </button>
      </div>
    );
  }

  return (
    <div className="flash-actions-inline">
      <button className="btn btn-secondary" onClick={onCancel}>
        {t('common:actions.cancel')}
      </button>
    </div>
  );
}
