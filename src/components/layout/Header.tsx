// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import type { Ref } from 'react';
import { ArrowLeft, Check } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import armbianLogoWhite from '../../assets/armbian-logo-white.png';
import armbianLogoBlack from '../../assets/armbian-logo-black.png';
import type { BoardInfo, ImageInfo, BlockDevice, SelectionStep, Manufacturer } from '../../types';
import { isEdlImage } from '../../types';
import { returnPlace, type ReturnPlace } from '../../utils/headerBar';
import { isGenericFile, isStepDone, selectionSteps } from '../../utils/selectionSteps';
import { useHeaderPill } from '../../hooks/useHeaderPill';
import { SettingsButton } from '../settings';

interface HeaderProps {
  selectedManufacturer?: Manufacturer | null;
  selectedBoard?: BoardInfo | null;
  selectedImage?: ImageInfo | null;
  selectedDevice?: BlockDevice | null;
  onReset?: () => void;
  onNavigateToStep?: (step: SelectionStep) => void;
  isFlashing?: boolean;
  isOnline?: boolean;
  /** Hide the step progress pill (e.g. on the welcome landing). */
  hideSteps?: boolean;
  /** Hide the settings gear (e.g. on the welcome landing). */
  hideSettings?: boolean;
  /** Hide the wordmark (e.g. on the welcome landing, where the hero already brands it). */
  hideLogo?: boolean;
  /** True briefly after leaving the welcome screen to drive the one-shot entrance animation. */
  entering?: boolean;
  /** The settings page shows: the pill of the steps takes in the gear and becomes the way back. */
  settingsOpen?: boolean;
  onOpenSettings?: () => void;
  onCloseSettings?: () => void;
  settingsButtonRef?: Ref<HTMLButtonElement>;
}

interface HeaderStepProps {
  index: number;
  label: string;
  completed: boolean;
  /** Absent while the step leads nowhere. */
  onSelect?: () => void;
}

function HeaderStep({ index, label, completed, onSelect }: HeaderStepProps) {
  const { t } = useTranslation();

  return (
    <div
      className={`header-step ${completed ? 'completed' : ''} ${onSelect ? 'clickable' : ''}`}
      onClick={onSelect}
      title={onSelect ? t('common:step.actions.change', { step: label }) : undefined}
    >
      <span className="header-step-indicator">{completed ? <Check size={14} /> : index + 1}</span>
      <span className="header-step-label">{label}</span>
    </div>
  );
}

interface BackButtonProps {
  place: ReturnPlace;
  shown: boolean;
  onClick?: () => void;
  ref?: Ref<HTMLButtonElement>;
}

function BackButton({ place, shown, onClick, ref }: BackButtonProps) {
  const { t } = useTranslation();

  return (
    <button ref={ref} type="button" className="header-back" onClick={onClick} aria-hidden={!shown || undefined} inert={!shown || undefined}>
      <ArrowLeft size={16} aria-hidden="true" />
      {t(`settings:back.${place}`)}
    </button>
  );
}

export function Header({
  selectedManufacturer,
  selectedBoard,
  selectedImage,
  selectedDevice,
  onReset,
  onNavigateToStep,
  isFlashing,
  isOnline = true,
  hideSteps = false,
  hideSettings = false,
  hideLogo = false,
  entering = false,
  settingsOpen = false,
  onOpenSettings,
  onCloseSettings,
  settingsButtonRef,
}: HeaderProps) {
  const { t } = useTranslation();
  const { barRef, pillRef, stepsRef, backRef } = useHeaderPill();
  const selection = { manufacturer: selectedManufacturer, board: selectedBoard, image: selectedImage, device: selectedDevice };
  const steps = selectionSteps(selection);
  // EDL targets are USB devices in download mode, not storage drives.
  const isEdl = !!selectedImage && isEdlImage(selectedImage);
  const labels: Record<SelectionStep, string> = {
    manufacturer: t('common:step.manufacturer'),
    board: t('common:step.board'),
    image: t(isGenericFile(selection) ? 'common:step.image' : 'common:step.operatingSystem'),
    device: t(isEdl ? 'common:step.device' : 'common:step.storage'),
  };

  const canReset = !isFlashing && !settingsOpen && !!onReset;

  function handleLogoClick() {
    if (canReset) onReset?.();
  }

  // Back-navigation reopens API-driven panels (manufacturer/board/OS), so it's disabled offline:
  // there the only entry is a custom/cached image and those panels can't load without the network.
  const canNavigateSteps = !isFlashing && !settingsOpen && !!onNavigateToStep && isOnline;
  const showSteps = !hideSteps && (isOnline || !!selectedManufacturer);

  return (
    <header className={`header ${entering ? 'is-entering' : ''}`} data-tauri-drag-region>
      {/* Wordmark hidden on the welcome landing, where the hero already brands the app. */}
      {hideLogo ? (
        <div className="header-left" />
      ) : (
        <div
          className={`header-left ${canReset ? 'clickable' : ''}`}
          onClick={handleLogoClick}
          title={canReset ? t('common:step.actions.reset') : undefined}
        >
          {/* Black wordmark on light theme, white on dark; toggled via CSS to also cover 'auto'. */}
          <img src={armbianLogoBlack} alt="Armbian" className="logo-main logo-main--light" />
          <img src={armbianLogoWhite} alt="" aria-hidden="true" className="logo-main logo-main--dark" />
        </div>
      )}
      <div ref={barRef} className={`header-right${settingsOpen ? ' is-settings' : ''}`}>
        {(showSteps || !hideSettings) && (
          <span ref={pillRef} className="header-pill" aria-hidden="true">
            <span className="header-pill__body" />
          </span>
        )}
        {/* Steps hidden on the welcome landing and the offline entry (banner already says it) */}
        {showSteps && (
          <div ref={stepsRef} className="header-controls">
            <div className="header-steps" aria-hidden={settingsOpen || undefined} inert={settingsOpen || undefined}>
              {steps.map(({ key, state }, index) => (
                <HeaderStep
                  key={key}
                  index={index}
                  label={labels[key]}
                  completed={isStepDone(state)}
                  onSelect={canNavigateSteps && isStepDone(state) ? () => onNavigateToStep(key) : undefined}
                />
              ))}
            </div>
          </div>
        )}
        {!hideSettings && (
          <>
            <SettingsButton ref={settingsButtonRef} covered={settingsOpen} onClick={onOpenSettings} />
            <BackButton ref={backRef} place={returnPlace(showSteps ? steps : [], isEdl)} shown={settingsOpen} onClick={onCloseSettings} />
          </>
        )}
      </div>
    </header>
  );
}
