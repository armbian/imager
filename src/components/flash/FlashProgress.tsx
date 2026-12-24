// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import { useState, useEffect, useEffectEvent } from 'react';
import { Usb, Disc, FileImage, ShieldOff, TriangleAlert } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { BoardInfo, ImageInfo, BlockDevice, AutoconfigConfig, FlashExit } from '../../types';
import { isEdlImage } from '../../types';
import { getMonoLogo } from '../../config/mono-logos';
import { distroBlock } from '../../utils/distroTheme';
import { boardDisplayName, formatImageIdentity } from '../../utils';
import { SLUGS, UI, getOsName } from '../../config';
import { getCachedBoardImage } from '../../hooks/useTauri';
import { useFlashOperation } from '../../hooks/useFlashOperation';
import { getDeviceType } from '../../utils/deviceUtils';
import { FlashStageIcon, getStageKey, isIndeterminateStage } from './FlashStageIcon';
import { FlashActions } from './FlashActions';
import { FlashPhaseDots } from './FlashPhaseDots';
import { FlashCancelled } from './FlashCancelled';
import { ErrorDisplay, MarqueeText, ConfirmationDialog, BoardImage, DeviceIcon } from '../shared';

interface FlashProgressProps {
  board: BoardInfo;
  image: ImageInfo;
  device: BlockDevice;
  /** Opt-in autoconfig profile config to write on first boot; null when none selected. */
  autoconfig?: AutoconfigConfig | null;
  onComplete: () => void;
  onBack: () => void;
  onSettledChange?: (exit: FlashExit | null) => void;
}

export function FlashProgress({
  board,
  image,
  device,
  autoconfig,
  onComplete,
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
    showShaWarning,
    verifyAborted,
    warning,
    cancelPending,
    actionPending,
    cancelledAfterWrite,
    handleCancel,
    handleRetry,
    handleBack,
    handleComplete,
    handleShaWarningConfirm,
    handleShaWarningCancel,
  } = useFlashOperation({ image, device, soc: board.soc, boardSlug: board.slug, autoconfig, onBack, onComplete });

  useEffect(() => {
    getCachedBoardImage(board.slug)
      .then(setBoardImageUrl)
      .catch(() => {
        /* fall back to placeholder image */
      });
  }, [board.slug]);

  /** Branded OS identity, matching the sidebar/OS card (e.g. "Armbian 26.2.0 GNOME"). */
  function getImageDisplayText(): string {
    return formatImageIdentity(image, t).title;
  }

  // Stages with a breathing bar instead of a percentage.
  const isIndeterminate = isIndeterminateStage(stage);

  const isError = stage === 'error';
  const isCancelled = stage === 'cancelled';
  const isComplete = stage === 'complete';
  const showHeader = stage !== 'authorizing' && !isError && !isCancelled;
  const settled = (isError || isCancelled || isComplete) && !actionPending;
  const settledExit = useEffectEvent(() => (isComplete ? handleComplete : handleBack));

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

            <div className="flash-progress">
              <div
                className={`flash-progress__head${isComplete ? ' is-done' : ''}`}
                key={stage}
              >
                <FlashStageIcon stage={stage} />
                <span className={`flash-progress__label${isComplete ? ' is-done' : ''}`}>
                  {t(getStageKey(stage))}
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
                      ? t('flash.successHintQdlReady')
                      : image.is_custom
                        ? t('flash.successHintDeviceCustom')
                        : t('flash.successHintDevice', { boardName })}
                  </p>
                  {verifyAborted && (
                    <p className="flash-success-caveat">
                      <ShieldOff size={15} aria-hidden="true" />
                      {t('flash.successHintVerifySkipped')}
                    </p>
                  )}
                  {warning && (
                    <p className="flash-success-caveat is-attention" role="status">
                      <TriangleAlert size={UI.ICON_SIZE.CAVEAT} aria-hidden="true" />
                      {warning}
                    </p>
                  )}
                </>
              )}
            </div>

            <FlashActions
              stage={stage}
              onComplete={handleComplete}
              onBack={handleBack}
              onRetry={handleRetry}
              onCancel={handleCancel}
              cancelPending={cancelPending}
              actionPending={actionPending}
            />
          </div>
        </div>
      ) : isError ? (
        // Failure: full-screen two-column error layout (hero + diagnosis + remedy).
        <ErrorDisplay
          error={error || ''}
          onRetry={handleRetry}
          onCancel={handleBack}
          actionsDisabled={actionPending}
        />
      ) : isCancelled ? (
        <FlashCancelled
          partlyWritten={cancelledAfterWrite}
          onRetry={handleRetry}
          onBack={handleBack}
          actionsDisabled={actionPending}
        />
      ) : (
        // Authorizing (pkexec): narrow centered status column.
        <div className="flash-fallback">
          <div className="flash-status__head" key={stage}>
            <FlashStageIcon stage={stage} />
            <h3>{t(getStageKey(stage))}</h3>
          </div>

          <FlashActions
            stage={stage}
            onComplete={handleComplete}
            onBack={handleBack}
            onRetry={handleRetry}
            onCancel={handleCancel}
            cancelPending={cancelPending}
            actionPending={actionPending}
          />
        </div>
      )}

      {showShaWarning && (
        <ConfirmationDialog
          isOpen={showShaWarning}
          title={t('flash.noShaTitle')}
          message={t('flash.noShaMessage')}
          confirmText={t('common.confirm')}
          isDanger={false}
          onCancel={handleShaWarningCancel}
          onConfirm={handleShaWarningConfirm}
        />
      )}
    </div>
  );
}
