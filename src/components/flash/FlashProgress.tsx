// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect, useEffectEvent } from 'react';
import { useTranslation } from 'react-i18next';
import type { FlashExit, FlashJob } from '../../types';
import { useBoardPhotos } from '../../hooks/useBoardPhotos';
import { useFlashOperation } from '../../hooks/useFlashOperation';
import { hasEnded } from '../../utils/flashRun';
import { ConfirmationDialog } from '../shared';
import { FlashCancelled } from './FlashCancelled';
import { FlashError } from './FlashError';
import { FlashPage } from './FlashPage';

interface FlashProgressProps extends FlashJob {
  onComplete: () => void;
  /** The written card took the profile: the next one chooses its own */
  onDropProfile: () => void;
  /** `imageLost` when the chosen file cannot be used again */
  onBack: (imageLost: boolean) => void;
  onSettledChange?: (exit: FlashExit | null) => void;
}

/** Runs the write, and shows the page of the moment: the run itself, its error or its cancel */
export function FlashProgress({ board, image, device, autoconfig, onComplete, onDropProfile, onBack, onSettledChange }: FlashProgressProps) {
  const { t } = useTranslation();
  const photo = useBoardPhotos([board.slug])[board.slug];
  const {
    stage,
    percent,
    timeLeft,
    error,
    retryHelps,
    written,
    showShaWarning,
    verifyAborted,
    isStopping,
    cancelled,
    handleCancel,
    handleRetry,
    handleBack,
    handleShaWarningConfirm,
    handleShaWarningCancel,
  } = useFlashOperation({ image, device, soc: board.soc, boardSlug: board.slug, autoconfig, onBack });

  const settled = hasEnded(stage);
  const settledExit = useEffectEvent(() => (stage === 'complete' ? onComplete : handleBack));

  useEffect(() => {
    if (!settled || !onSettledChange) return;
    onSettledChange(settledExit());
    return () => onSettledChange(null);
  }, [settled, onSettledChange]);

  function handleAnother() {
    onDropProfile();
    void handleBack();
  }

  function page() {
    if (stage === 'error') {
      return (
        error && (
          <FlashError
            key={error.reference}
            error={error}
            written={written}
            boardImageUrl={photo ?? null}
            onRetry={retryHelps ? handleRetry : undefined}
            onBack={handleBack}
          />
        )
      );
    }
    if (stage === 'cancelled') {
      return cancelled && <FlashCancelled text={cancelled.text} onRetry={cancelled.canRetry ? handleRetry : undefined} onBack={handleBack} />;
    }
    return (
      <FlashPage
        board={board}
        image={image}
        device={device}
        photo={photo}
        stage={stage}
        percent={percent}
        timeLeft={timeLeft}
        isStopping={isStopping}
        isUnchecked={verifyAborted}
        onComplete={onComplete}
        onAnother={handleAnother}
        onCancel={handleCancel}
      />
    );
  }

  return (
    <div className="flash-container">
      {page()}

      {showShaWarning && (
        <ConfirmationDialog
          isOpen={showShaWarning}
          title={t('flash:noChecksum.title')}
          message={t('flash:noChecksum.text')}
          confirmText={t('common:actions.confirm')}
          isDanger={false}
          onCancel={handleShaWarningCancel}
          onConfirm={handleShaWarningConfirm}
        />
      )}
    </div>
  );
}
