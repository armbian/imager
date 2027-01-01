// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import { usePressGuard } from '../../hooks/usePressGuard';
import { Button } from '../shared';

export interface FlashActionsProps {
  isComplete: boolean;
  /** Cancel was pressed, and the write has not stopped yet */
  isStopping: boolean;
  onComplete: () => void;
  onAnother: () => void;
  onCancel: () => void;
}

export function FlashActions({ isComplete, isStopping, onComplete, onAnother, onCancel }: FlashActionsProps) {
  const { t } = useTranslation();
  const guarded = usePressGuard(isComplete);

  return (
    <div className="flash-page__buttons">
      {/* One element from Cancel to the end, so the keyboard keeps its place */}
      <Button kind="secondary" isBusy={isStopping} onClick={isComplete ? guarded(onAnother) : onCancel}>
        {t(isComplete ? 'flash:success.actions.repeat' : 'common:actions.cancel')}
      </Button>
      {isComplete && (
        <Button kind="primary" onClick={guarded(onComplete)}>
          {t('common:actions.done')}
        </Button>
      )}
    </div>
  );
}
