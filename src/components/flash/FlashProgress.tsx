// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useState, useEffect, useEffectEvent } from 'react';
import { Usb, Disc, FileImage, ShieldOff } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { FlashExit, FlashJob } from '../../types';
import { isEdlImage } from '../../types';
import { getMonoLogo } from '../../config/mono-logos';
import { distroBlock } from '../../utils/distroTheme';
import { boardDisplayName, formatImageIdentity } from '../../utils';
import { SLUGS, getOsName } from '../../config';
import { getCachedBoardImage } from '../../hooks/useTauri';
import { useFlashOperation } from '../../hooks/useFlashOperation';
import { getDeviceType } from '../../utils/deviceUtils';
import { flashScreen, hasEnded } from '../../utils/flashRun';
import { FlashStageIcon, isIndeterminateStage } from './FlashStageIcon';
import { FlashActions } from './FlashActions';
import { FlashPhaseDots } from './FlashPhaseDots';
import { FlashCancelled } from './FlashCancelled';
import { FlashError } from './FlashError';
import { MarqueeText, ConfirmationDialog, BoardImage, DeviceIcon } from '../shared';

interface FlashProgressProps extends FlashJob {
  onComplete: () => void;
  /** The written card took the profile: the next one chooses its own */
  onDropProfile: () => void;
  /** `imageLost` when the chosen file cannot be used again */
  onBack: (imageLost: boolean) => void;
  onSettledChange?: (exit: FlashExit | null) => void;
}

export function FlashProgress({
  board,
  image,
  device,
  autoconfig,
  onComplete,
  onDropProfile,
  onBack,
  onSettledChange,
}: FlashProgressProps) {
  const { t } = useTranslation();
  const [boardImageUrl, setBoardImageUrl] = useState<string | null>(null);

  const {
    stage,
    phases,
    progress,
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

  useEffect(() => {
    getCachedBoardImage(board.slug)
      .then(setBoardImageUrl)
      .catch(() => {
        /* fall back to placeholder image */
      });
  }, [board.slug]);

  function handleAnother() {
    onDropProfile();
    void handleBack();
  }

  /** Branded OS identity, matching the sidebar/OS card (e.g. "Armbian 26.2.0 GNOME"). */
  function getImageDisplayText(): string {
    return formatImageIdentity(image, t).title;
  }

  // Stages with a breathing bar instead of a percentage.
  const isIndeterminate = isIndeterminateStage(stage);

  const screen = flashScreen(stage);
  const isError = screen === 'error';
  const isCancelled = screen === 'cancelled';
  const isComplete = stage === 'complete';
  const showHeader = screen === 'board';
  const settled = hasEnded(stage);
  const settledExit = useEffectEvent(() => (isComplete ? onComplete : handleBack));

  useEffect(() => {
    if (!settled || !onSettledChange) return;
    onSettledChange(settledExit());
    return () => onSettledChange(null);
  }, [settled, onSettledChange]);

  const isCustomIcon = image.is_custom && board.slug === SLUGS.CUSTOM;
  const isEdl = isEdlImage(image);
  const boardName = boardDisplayName(board);

  // A system disk only reaches this screen once unlocked, so the Lock glyph would mislead.
  const iconType = getDeviceType({ ...device, is_system: false });

  // Glow brightness tracks progress; indeterminate stages sit at mid-glow.
  const glowProgress = isComplete ? 100 : isIndeterminate ? 50 : progress;

  return (
    <div className={`flash-container ${!showHeader ? 'centered' : ''}`}>
      {showHeader ? (
        <div className="flash-stage">
          <div
            className="flash-stage__board"
            style={{ '--flash-progress': `${glowProgress}` } as React.CSSProperties}
          >
            {isCustomIcon ? (
              // No board photo: a dedicated custom-image glyph floating over the glow,
              // framed by breathing rings — always the same, regardless of the file.
              <div className="flash-custom-glyph" aria-hidden="true">
                <span className="flash-custom-glyph__ring" />
                <span className="flash-custom-glyph__ring" />
                <FileImage className="flash-custom-glyph__icon" strokeWidth={1.5} />
              </div>
            ) : (
              <BoardImage src={boardImageUrl} alt={boardName} className="flash-board-image" />
            )}
          </div>

          <div className="flash-stage__main">
            <div className="flash-info">
              <h2>{boardName}</h2>
              <div className="flash-info-badges">
                <div
                  className="os-badge"
                  title={image.is_custom ? image.distro_release : undefined}
                >
                  {(() => {
                    // White vector mark on a distro-tinted chip (Ubuntu/Debian), matching the OS gallery.
                    const logo = getMonoLogo(
                      image.distro_release,
                      image.preinstalled_application
                    );
                    return logo ? (
                      <span
                        className="os-badge-chip"
                        style={{ background: distroBlock(getOsName(image.distro_release)) }}
                      >
                        <img
                          src={logo}
                          alt={getOsName(image.distro_release)}
                          className="os-badge-chip__logo"
                        />
                      </span>
                    ) : (
                      <Disc size={20} className="os-badge-icon" />
                    );
                  })()}
                  <MarqueeText text={getImageDisplayText()} className="os-badge-text" />
                </div>
                <div className="flash-device-row">
                  {isEdl ? <Usb size={16} /> : <DeviceIcon type={iconType} size={16} />}
                  <MarqueeText text={device.model || device.name} className="flash-device-name" />
                  {device.size_formatted && <span className="flash-device-size">{device.size_formatted}</span>}
                </div>
              </div>
            </div>

            <div className="flash-progress" role="status">
              <div className={`flash-progress__head${isComplete ? ' is-done' : ''}`} key={stage}>
                <FlashStageIcon stage={stage} />
                <span className={`flash-progress__label${isComplete ? ' is-done' : ''}`}>
                  {isStopping ? t('flash:stage.stopping') : t(`flash:stage.${stage}`)}
                </span>
              </div>

              {!isComplete && (
                <div className="flash-progress__bar">
                  <div className="flash-track" role="presentation" aria-hidden="true">
                    <div
                      className={`flash-track__fill${isIndeterminate ? ' is-indeterminate' : ''}`}
                      style={isIndeterminate ? undefined : { width: `${progress}%` }}
                    />
                  </div>
                  <FlashPhaseDots stage={stage} phases={phases} />
                </div>
              )}

              {isComplete && (
                <>
                  <p className="flash-success-hint">
                    {isEdl
                      ? t('flash:success.edl')
                      : image.is_custom
                        ? t('flash:success.customImage')
                        : t('flash:success.device', { boardName })}
                  </p>
                  {verifyAborted && (
                    <p className="flash-success-caveat">
                      <ShieldOff size={15} aria-hidden="true" />
                      {t('flash:success.unverified')}
                    </p>
                  )}
                </>
              )}
            </div>

            <FlashActions
              stage={stage}
              isStopping={isStopping}
              onComplete={onComplete}
              onAnother={handleAnother}
              onCancel={handleCancel}
            />
          </div>
        </div>
      ) : isError && error ? (
        <FlashError
          key={error.reference}
          error={error}
          written={written}
          boardImageUrl={boardImageUrl}
          onRetry={retryHelps ? handleRetry : undefined}
          onBack={handleBack}
        />
      ) : isCancelled && cancelled ? (
        <FlashCancelled text={cancelled.text} onRetry={cancelled.canRetry ? handleRetry : undefined} onBack={handleBack} />
      ) : (
        <div className="flash-fallback">
          <div className="flash-status__head" key={stage}>
            <FlashStageIcon stage={stage} />
            <h3>{t(`flash:stage.${stage}`)}</h3>
          </div>

          <FlashActions
            stage={stage}
            isStopping={isStopping}
            onComplete={onComplete}
            onAnother={handleAnother}
            onCancel={handleCancel}
          />
        </div>
      )}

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
