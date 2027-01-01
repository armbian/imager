// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import { useState, useEffect, type ReactNode, type ComponentType } from 'react';
import { Factory, Cpu, Database, HardDrive, Usb, FolderOpen, Archive, Check, ArrowRight, Lock, WifiOff } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { getCachedBoardImage } from '../../hooks/useTauri';
import { IMAGE_VARIANT } from '../../config';
import { boardDisplayName, isDetectedBoard, formatImageIdentity, formatKernelLabel, imageTraits } from '../../utils';
import type { AutoconfigConfig, BoardInfo, ImageInfo, BlockDevice, Manufacturer, SelectionStep } from '../../types';
import { deriveFlashMethod, isEdlImage } from '../../types';
import { isGenericFile, isStepDone, selectionSteps, type StepStatus } from '../../utils/selectionSteps';
import { MarqueeText, MotdTip, UpdateEntry } from '../shared';
import { ManufacturerPanel } from './ManufacturerPanel';
import { BoardPanel } from './BoardPanel';
import { OsPanel } from './OsPanel';
import { DevicePanel } from './DevicePanel';

interface HomePageProps {
  selectedManufacturer: Manufacturer | null;
  selectedBoard: BoardInfo | null;
  selectedImage: ImageInfo | null;
  selectedDevice: BlockDevice | null;
  selectedProfileId: string;
  onChooseManufacturer: () => void;
  onChooseBoard: () => void;
  onChooseImage: () => void;
  onChooseDevice: () => void;
  onChooseCustomImage: () => void;
  onOpenCacheManager: () => void;
  /** Select a manufacturer directly from the inline browser. */
  onSelectManufacturer: (manufacturer: Manufacturer) => void;
  /** Select a board directly from the inline browser. */
  onSelectBoard: (board: BoardInfo) => void;
  /** Select an OS image directly from the inline browser. */
  onSelectImage: (image: ImageInfo) => void;
  /** Pick a storage device (populates the steps, shows the confirm summary). */
  onSelectDevice: (device: BlockDevice) => void;
  /** Pick the first-boot profile of the image, '' for none. */
  onSelectProfile: (id: string) => void;
  /** Confirm the inline storage summary and start flashing. */
  onConfirmDevice: (autoconfig: AutoconfigConfig | null) => void;
  /** Open Settings on a saved profile to fix it, then come back here. */
  onEditProfile: (id: string) => void;
  /** Cancel the inline storage summary (back to the device list). */
  onClearDevice: () => void;
  /** Opens Settings > About, where the update is detailed */
  onOpenUpdate: () => void;
  isOnline?: boolean;
  /** One-shot entrance animation flag while leaving the welcome screen. */
  entering?: boolean;
}

/** What the sidebar shows of a step, and the panel that opens beside it. */
interface Step extends StepStatus {
  index: number;
  icon: ComponentType<{ size?: number }>;
  label: string;
  cta: string;
  /** Selected value (already-localized node), absent when nothing chosen yet. */
  value?: ReactNode;
  onClick?: () => void;
  panel: ReactNode;
}

/** Sidebar navigation item. */
function SideStep({ step }: { step: Step }) {
  const { index, icon: Icon, label, value, state, onClick } = step;
  const clickable = (state === 'active' || state === 'done') && !!onClick;

  return (
    <button
      type="button"
      className={`side-step is-${state}`}
      onClick={clickable ? onClick : undefined}
      disabled={!clickable}
      aria-current={state === 'active'}
    >
      <span className="side-step__badge">{isStepDone(state) ? <Check size={13} strokeWidth={3} /> : index}</span>
      <span className="side-step__icon"><Icon size={18} /></span>
      <span className="side-step__text">
        <span className="side-step__label">{label}</span>
        {value ? (
          <span className="side-step__value">{value}</span>
        ) : (
          <span className="side-step__value is-empty">{step.cta}</span>
        )}
      </span>
      {state === 'locked' && <Lock size={14} className="side-step__lock" />}
    </button>
  );
}

/** Branded OS identity string (e.g. "Armbian 26.5.1 GNOME"); shared with the flash header. */
function osLabelText(image: ImageInfo, t: (key: string) => string): string {
  return formatImageIdentity(image, t).title;
}

/** Last step is a USB "device" (icon + wording) for EDL/QDL images, a "storage" drive otherwise. */
function deviceStepMeta(
  image: ImageInfo | null,
  t: (key: string) => string
): { icon: ComponentType<{ size?: number }>; label: string; cta: string } {
  return image && isEdlImage(image)
    ? { icon: Usb, label: t('select:edlDevice.label'), cta: t('select:edlDevice.actions.choose') }
    : { icon: HardDrive, label: t('select:storage.label'), cta: t('select:storage.actions.choose') };
}

function SplitLayout({
  steps,
  footer,
  fullBleed = false,
  entering = false,
  showMotd = true,
  onOpenUpdate,
}: {
  steps: Step[];
  footer?: ReactNode;
  /** Collapse the sidebar and expand the panel full-width (e.g. confirm view). */
  fullBleed?: boolean;
  /** One-shot entrance animation flag while leaving the welcome screen. */
  entering?: boolean;
  /** Hide the rotating MOTD tip (e.g. while offline, where it's irrelevant). */
  showMotd?: boolean;
  onOpenUpdate: () => void;
}) {
  // With every step done the last one stays open: it holds the confirmation.
  const active = steps.find((s) => s.state === 'active') ?? steps[steps.length - 1];

  return (
    <div className="home-page home-split">
      <div className={`split${fullBleed ? ' is-full' : ''}${entering ? ' is-entering' : ''}`}>
        <aside className="split-nav">
          <nav className="split-nav__list">
            {steps.map((step) => (
              <SideStep key={step.key} step={step} />
            ))}
          </nav>
          {/* Custom-image link + rotating tip, pinned to the bottom together */}
          <div className="split-nav__bottom">
            {footer && <div className="split-nav__foot">{footer}</div>}
            {showMotd && <MotdTip />}
            <UpdateEntry onOpenDetails={onOpenUpdate} />
          </div>
        </aside>

        <section className="split-main">{active.panel}</section>
      </div>
    </div>
  );
}

/** Main selection page, with its offline variant. */
export function HomePage({
  selectedManufacturer,
  selectedBoard,
  selectedImage,
  selectedDevice,
  selectedProfileId,
  onChooseManufacturer,
  onChooseBoard,
  onChooseImage,
  onChooseDevice,
  onChooseCustomImage,
  onOpenCacheManager,
  onSelectManufacturer,
  onSelectBoard,
  onSelectImage,
  onSelectDevice,
  onSelectProfile,
  onConfirmDevice,
  onEditProfile,
  onClearDevice,
  onOpenUpdate,
  isOnline = true,
  entering = false,
}: HomePageProps) {
  const { t } = useTranslation();
  const selection = { manufacturer: selectedManufacturer, board: selectedBoard, image: selectedImage, device: selectedDevice };
  const isGeneric = isGenericFile(selection);
  const showOfflineLayout = !isOnline && !selectedManufacturer;

  // Preview the selected board's photo (real API slug only), with fallback.
  const previewSlug = isDetectedBoard(selectedBoard) ? selectedBoard?.slug ?? null : null;
  const [boardImage, setBoardImage] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    if (!previewSlug) {
      // eslint-disable-next-line react-hooks/set-state-in-effect -- clear preview when no real board slug
      setBoardImage(null);
      return;
    }
    getCachedBoardImage(previewSlug)
      .then((uri) => alive && setBoardImage(uri))
      .catch(() => alive && setBoardImage(null));
    return () => {
      alive = false;
    };
  }, [previewSlug]);

  // Upstream selections shown in the inline storage confirm summary.
  const deviceSummary = [
    selectedManufacturer && { label: t('select:manufacturer.label'), value: selectedManufacturer.name },
    selectedBoard && { label: t('select:board.label'), value: selectedBoard.name },
    selectedImage && {
      label: t('select:image.label'),
      value: osLabelText(selectedImage, t),
      sub: formatKernelLabel(selectedImage),
    },
  ].filter(Boolean) as { label: string; value: string; sub?: string | null }[];

  // Inline storage panel; it picks list vs. confirm view from `selectedDevice`.
  const renderDevicePanel = () => (
    <DevicePanel
      flashMethod={selectedImage ? deriveFlashMethod(selectedImage) : undefined}
      edlEntry={selectedBoard?.qdl?.edl_entry ?? null}
      summary={deviceSummary}
      boardImage={boardImage}
      boardSlug={selectedBoard && isDetectedBoard(selectedBoard) ? selectedBoard.slug : null}
      boardName={selectedBoard && isDetectedBoard(selectedBoard) ? boardDisplayName(selectedBoard) : null}
      selectedDevice={selectedDevice}
      onSelect={onSelectDevice}
      selectedProfileId={selectedProfileId}
      onSelectProfile={onSelectProfile}
      onConfirm={onConfirmDevice}
      onEditProfile={onEditProfile}
      onCancel={onClearDevice}
      imageTraits={imageTraits(selectedImage)}
      supportsAutoconfig={selectedImage?.supports_autoconfig ?? !isGeneric}
    />
  );

  // Offline entry point: pick a local source (no split, focused choice).
  if (showOfflineLayout) {
    return (
      <div className="home-page">
        {/* Two-column like the flash stage: animated hero left, choices right. */}
        <div className="offline">
          {/* Big animated glyph: ripple rings + warm glow + gentle float. */}
          <div className="offline__hero" aria-hidden="true">
            <span className="offline__ring" />
            <span className="offline__ring" />
            <WifiOff className="offline__glyph" size={72} strokeWidth={1.5} />
          </div>

          <div className="offline__main">
            <h2 className="offline__title">{t('select:offline.title')}</h2>
            <p className="offline__hint">{t('select:offline.hint')}</p>

            {/* Two quiet rows on one translucent surface, hairline between. */}
            <div className="offline__actions">
              <button type="button" className="offline__row" onClick={onChooseCustomImage}>
                <span className="offline__chip"><FolderOpen size={18} /></span>
                <span className="offline__label">{t('select:customImage.actions.choose')}</span>
                <ArrowRight className="offline__arrow" size={16} />
              </button>
              <button type="button" className="offline__row" onClick={onOpenCacheManager}>
                <span className="offline__chip"><Archive size={18} /></span>
                <span className="offline__label">{t('select:offline.actions.openCache')}</span>
                <ArrowRight className="offline__arrow" size={16} />
              </button>
            </div>
          </div>
        </div>
      </div>
    );
  }

  const content: Record<SelectionStep, Omit<Step, 'key' | 'state' | 'index'>> = {
    manufacturer: {
      icon: Factory,
      label: t('select:manufacturer.label'),
      cta: t('select:manufacturer.actions.choose'),
      value: selectedManufacturer && <MarqueeText text={selectedManufacturer.name} className="val-text" />,
      onClick: onChooseManufacturer,
      panel: <ManufacturerPanel onSelect={onSelectManufacturer} />,
    },
    board: {
      icon: Cpu,
      label: t('select:board.label'),
      cta: t('select:board.actions.choose'),
      value: selectedBoard && <MarqueeText text={selectedBoard.name} className="val-text" />,
      onClick: onChooseBoard,
      panel: selectedManufacturer && <BoardPanel manufacturer={selectedManufacturer} onSelect={onSelectBoard} />,
    },
    image: {
      icon: Database,
      label: t('select:image.label'),
      cta: t('select:image.actions.choose'),
      value: selectedImage && <MarqueeText text={osLabelText(selectedImage, t)} className="val-text" />,
      onClick: onChooseImage,
      panel: selectedBoard && <OsPanel board={selectedBoard} onSelect={onSelectImage} />,
    },
    device: {
      ...deviceStepMeta(selectedImage, t),
      value: selectedDevice && <MarqueeText text={selectedDevice.model || selectedDevice.name} className="val-text" />,
      onClick: onChooseDevice,
      panel: selectedImage && renderDevicePanel(),
    },
  };
  const isKnownCached = selectedImage?.image_variant === IMAGE_VARIANT.CACHED && !isGeneric;
  const sourceLabel = selectedImage?.is_custom
    ? t(isKnownCached ? 'select:customImage.actions.changeCached' : 'select:customImage.actions.change')
    : !selectedManufacturer && t('select:customImage.actions.choose');

  const steps = selectionSteps(selection).map((status, i) => ({ ...status, ...content[status.key], index: i + 1 }));

  return (
    <SplitLayout
      steps={steps}
      fullBleed={!!selectedDevice}
      entering={entering}
      showMotd={isOnline}
      onOpenUpdate={onOpenUpdate}
      footer={
        sourceLabel && (
          <div className="split-nav__actions">
            <button type="button" className="split-link" onClick={isKnownCached ? onOpenCacheManager : onChooseCustomImage}>
              <FolderOpen size={15} />
              {sourceLabel}
            </button>
          </div>
        )
      }
    />
  );
}
