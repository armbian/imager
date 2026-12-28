// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { useState, useEffect, useRef, useCallback, useMemo, type MouseEvent } from 'react';
import {
  RefreshCw, TriangleAlert, Shield, Usb, Lock, ArrowRight, ChevronUp, Plus, ExternalLink,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { PanelError, DeviceIcon, getDeviceBadge, BoardImage, ErrorDisplay, IconTip, MarqueeText, EmptyState } from '../shared';
import type { BlockDevice, AutoconfigConfig, FlashMethod } from '../../types';
import { isEdlMethod } from '../../types';
import { getTargetDevices, openExternal } from '../../hooks/useTauri';
import { getAutoconfigProfiles, getAllowSystemDevices } from '../../hooks/useSettings';
import { useAsyncData } from '../../hooks/useAsyncData';
import { useErrorRetry } from '../../hooks/useErrorRetry';
import { useSkeletonLoading } from '../../hooks/useSkeletonLoading';
import { POLLING, UI, EVENTS, LINKS, qdlInstructionsKey } from '../../config';
import { isProfileOfferedFor } from '../../config/autoconfig';
import { profileWarning } from '../../config/profileEditorModel';
import { DriverMissing } from './DriverMissing';
import { ProfilePicker, ProfileWizard } from '../autoconfig';
import { getDeviceColors } from '../../config/deviceColors';
import { getDeviceType, devicesChanged, sortDevices } from '../../utils/deviceUtils';

function openDriverPage() {
  openExternal(LINKS.QUALCOMM_WINDOWS_DRIVER);
}

interface DevicePanelProps {
  /** Pick a device, revealing the confirm summary (does not flash yet). */
  onSelect: (device: BlockDevice) => void;
  /** Confirm the summary and start flashing. */
  onConfirm: (autoconfig: AutoconfigConfig | null) => void;
  /** Cancel the summary, back to the device list. */
  onCancel: () => void;
  /** The picked device; when set, the panel shows the confirm summary. */
  selectedDevice: BlockDevice | null;
  /** Flash method for the selected image ("block", "qdl", or "qdl-ufs"). */
  flashMethod?: FlashMethod;
  /** EDL-entry hint ("button"/"jumper") for the selected board, drives the QDL instructions. */
  edlEntry?: string | null;
  /** Upstream selections (manufacturer/board/OS) shown in the confirm summary. */
  summary?: { label: string; value: string; sub?: string | null }[];
  /** Cached board photo shown at the top of the confirm summary. */
  boardImage?: string | null;
  /** Selected board slug; profiles scoped to other boards are not offered */
  boardSlug?: string | null;
  boardName?: string | null;
  /** Open the editor on a saved profile */
  onEditProfile: (id: string) => void;
  /** Whether autoconfig profiles apply (Armbian images only; hidden for generic custom images). */
  supportsAutoconfig?: boolean;
  /** The image never removes the profile from the drive */
  keepsProfile?: boolean;
}

/** Inline storage browser: device list while picking, confirm summary once `selectedDevice` is set. */
export function DevicePanel({
  onSelect,
  onConfirm,
  onCancel,
  onEditProfile,
  selectedDevice,
  flashMethod,
  edlEntry,
  summary = [],
  boardImage,
  boardSlug = null,
  boardName = null,
  supportsAutoconfig = true,
  keepsProfile = false,
}: DevicePanelProps) {
  const { t } = useTranslation();
  const [showSystemDevices, setShowSystemDevices] = useState(false);
  // Persistent opt-in to show and flash internal/system disks at the user's own risk.
  const [allowSystemDevices, setAllowSystemDevices] = useState(false);

  useEffect(() => {
    const load = () => {
      getAllowSystemDevices().then(setAllowSystemDevices).catch(() => {});
    };
    load();
    window.addEventListener(EVENTS.SETTINGS_CHANGED, load);
    return () => window.removeEventListener(EVENTS.SETTINGS_CHANGED, load);
  }, []);

  const prevDevicesRef = useRef<BlockDevice[] | null>(null);
  const [devices, setDevices] = useState<BlockDevice[]>([]);

  // Both QDL (TAR) and UFS images flash over EDL, so they share device detection (getQdlDevices).
  const isQdlMode = isEdlMethod(flashMethod);

  // Autoconfig profiles apply to Armbian images (both sd/.img.xz and QDL); hidden for generic custom images.
  const showAutoconfig = supportsAutoconfig;

  // Opt-in autoconfig profile picker (flash-time only, Armbian images).
  const [menuOpen, setMenuOpen] = useState(false);
  const [selectedProfileId, setSelectedProfileId] = useState('');
  const [wizardOpen, setWizardOpen] = useState(false);
  const profileRowRef = useRef<HTMLButtonElement>(null);
  const wizardBoard = useMemo(
    () => (boardSlug && boardName ? { slug: boardSlug, name: boardName } : null),
    [boardSlug, boardName]
  );

  const { data: profilesData, loading: profilesLoading, error: profilesError, reload: reloadProfiles } = useAsyncData(
    getAutoconfigProfiles,
    [],
    { immediate: showAutoconfig }
  );
  const { showSkeleton: showProfileSkeleton } = useSkeletonLoading(profilesLoading, !profilesLoading);
  const showProfileLoading = !profilesError && (profilesLoading || showProfileSkeleton);
  const profiles = useMemo(
    () => (profilesError ? [] : (profilesData ?? []).filter((p) => isProfileOfferedFor(p, boardSlug))),
    [profilesData, profilesError, boardSlug]
  );
  const selectedProfile = selectedProfileId ? profiles.find((p) => p.id === selectedProfileId) : undefined;
  const warning = selectedProfile ? profileWarning(selectedProfile, keepsProfile) : null;
  const profileBlocked = !!selectedProfileId && (showProfileLoading || !!profilesError || !selectedProfile || warning === 'notReady');
  const offersOnlyNew = !showProfileLoading && !profilesError && !selectedProfileId && profiles.length === 0;
  const missingProfile = !!selectedProfileId && !selectedProfile && !showProfileLoading && !profilesError;

  const blockedReason = missingProfile ? 'flash.profile.chooseAnother' : warning === 'notReady' ? 'flash.profile.notReady' : null;
  const confirmBlocked = wizardOpen || (showAutoconfig && (menuOpen || profileBlocked));

  const closePicker = () => {
    setMenuOpen(false);
    profileRowRef.current?.focus({ preventScroll: true });
  };
  const handleProfileChange = (id: string) => {
    setSelectedProfileId(id);
    closePicker();
  };

  useEffect(() => {
    if (!showAutoconfig) return;
    const onProfilesChanged = () => { void reloadProfiles(); };
    window.addEventListener(EVENTS.PROFILES_CHANGED, onProfilesChanged);
    return () => window.removeEventListener(EVENTS.PROFILES_CHANGED, onProfilesChanged);
  }, [showAutoconfig, reloadProfiles]);

  const openWizard = useCallback(() => {
    setMenuOpen(false);
    setWizardOpen(true);
  }, []);

  const { data: rawDevices, loading, error: loadError, reload } = useAsyncData<BlockDevice[]>(
    () => getTargetDevices(isQdlMode),
    [isQdlMode]
  );
  const { error, retrying, retry, panelRef } = useErrorRetry(loadError, loading, reload);

  // Also "ready" when loading finished with no devices found.
  const devicesReady = useMemo(() => {
    return (devices && devices.length > 0) || !loading;
  }, [devices, loading]);

  // System disks are shown when unlocked via settings, or peeked via the local toggle.
  const showSystem = allowSystemDevices || showSystemDevices;
  const filteredDevices = useMemo(() => {
    const filtered = showSystem ? devices : devices.filter((d) => !d.is_system);
    return sortDevices(filtered);
  }, [devices, showSystem]);

  const boardsNeedDriver = filteredDevices.length > 0 && filteredDevices.every((d) => d.needs_driver);

  const { showSkeleton } = useSkeletonLoading(loading, devicesReady);
  // useSkeletonLoading starts false, so the first load needs its own guard; polling never sets `loading`.
  const showDeviceSkeleton = showSkeleton || (loading && rawDevices === null);

  // Sync external device data into local state only when it actually changes.
  useEffect(() => {
    if (!rawDevices) return;
    if (devicesChanged(prevDevicesRef.current, rawDevices)) {
      prevDevicesRef.current = rawDevices;
      setDevices(sortDevices(rawDevices));
    }
  }, [rawDevices]);

  // Poll for device changes (detect new USB/SD insertions) while browsing.
  const pollDevices = useCallback(async () => {
    try {
      const newDevices = await getTargetDevices(isQdlMode);
      if (devicesChanged(prevDevicesRef.current, newDevices)) {
        prevDevicesRef.current = newDevices;
        setDevices(sortDevices(newDevices));
      }
    } catch {
      // Ignore transient polling errors
    }
  }, [isQdlMode]);

  useEffect(() => {
    if (selectedDevice) return;
    const interval = setInterval(pollDevices, POLLING.DEVICE_CHECK);
    return () => clearInterval(interval);
  }, [selectedDevice, pollDevices]);

  function isBlocked(device: BlockDevice) {
    return device.is_read_only || (device.is_system && !allowSystemDevices);
  }

  function handleDeviceClick(device: BlockDevice) {
    if (isBlocked(device) || device.needs_driver) return;
    setSelectedProfileId('');
    setWizardOpen(false);
    setMenuOpen(false);
    onSelect(device);
  }

  function handleConfirm(event: MouseEvent) {
    // A double click whose first press closed the profile picker must not start the write.
    if (confirmBlocked || event.detail > 1) return;
    onConfirm(showAutoconfig ? selectedProfile?.config ?? null : null);
  }

  const refreshButton = (
    <button className="device-refresh-btn" onClick={reload} disabled={loading}>
      <RefreshCw size={15} className={loading ? 'spin' : ''} />
      {t('device.refresh')}
    </button>
  );

  // Confirm view: build + target summary, erase warning, and a flash action.
  if (selectedDevice) {
    return (
      <div className="mfr-panel device-panel">
        <div className="device-panel__body device-confirm">
          <div className="device-confirm__inner">
            {boardImage && (
              <div className="device-confirm__board">
                {/* BoardImage owns the logo watermark fallback when no photo exists. */}
                <BoardImage src={boardImage} alt="" />
              </div>
            )}

            <div className={`device-confirm__main${showAutoconfig && menuOpen ? ' is-picking' : ''}`}>
              <h2 className="device-confirm__title">{t('flash.confirmTitle')}</h2>
              <p className="device-confirm__subtitle">{t('flash.confirmText')}</p>

              <ul className="device-summary">
                {summary.map((row) => (
                  <li key={row.label} className="device-summary__row">
                    <span className="device-summary__label">{row.label}</span>
                    <span className="device-summary__valueinfo">
                      {/* Long values (e.g. custom image filenames) auto-scroll instead of truncating. */}
                      <MarqueeText text={row.value} className="device-summary__value" maxWidth={UI.MARQUEE.SUMMARY_VALUE_WIDTH} />
                      {row.sub && <span className="device-summary__sub">{row.sub}</span>}
                    </span>
                  </li>
                ))}
                {/* Target device as a label/value row, consistent with the rows above. */}
                <li className="device-summary__target">
                  <span className="device-summary__label">{t(isQdlMode ? 'home.device' : 'home.storage')}</span>
                  <span className="device-summary__targetinfo">
                    <MarqueeText
                      text={selectedDevice.model || selectedDevice.name}
                      className="device-summary__targetname"
                      maxWidth={UI.MARQUEE.SUMMARY_TARGET_WIDTH}
                    />
                    <span className="device-summary__targetsub">
                      {selectedDevice.name}
                      {selectedDevice.size_formatted ? `${UI.SUMMARY_SEPARATOR}${selectedDevice.size_formatted}` : ''}
                    </span>
                  </span>
                </li>
                {/* System/internal target: contextual danger row tied to the storage above. */}
                {selectedDevice.is_system && (
                  <li className="device-summary__syswarn">
                    <TriangleAlert size={15} />
                    <span>{t('flash.systemDeviceWarning')}</span>
                  </li>
                )}
                {/* Opt-in autoconfig profile, integrated as the final summary row (Armbian images only). */}
                {showAutoconfig && (
                  <li className="device-summary__profile">
                    <button
                      ref={profileRowRef}
                      type="button"
                      className={`device-summary__profilerow${menuOpen ? ' is-open' : ''}`}
                      onClick={offersOnlyNew ? openWizard : () => setMenuOpen((v) => !v)}
                      aria-haspopup={offersOnlyNew ? 'dialog' : 'listbox'}
                      aria-expanded={menuOpen}
                      aria-busy={showProfileLoading || undefined}
                      disabled={showProfileLoading && !profilesData && !selectedProfileId}
                    >
                      <span className="device-summary__label">{t('flash.profile.rowLabel')}</span>
                      <span className="device-summary__profileval">
                        {showProfileLoading ? (
                          <>
                            <span className="sk-shim device-summary__profileskeleton" aria-hidden="true" />
                            <span className="visually-hidden">{t('modal.loading')}</span>
                          </>
                        ) : selectedProfile ? (
                          <>
                            {warning && <IconTip tone="warn" size={15} label={t(`flash.profile.${warning}`)} />}
                            <span className="device-summary__profilename">{selectedProfile.name}</span>
                          </>
                        ) : offersOnlyNew ? (
                          <span className="device-summary__profilenew">
                            <Plus size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
                            {t('flash.profile.newProfile')}
                          </span>
                        ) : (
                          <>
                            {missingProfile && <IconTip tone="warn" size={15} label={t('flash.profile.chooseAnother')} />}
                            <span className="device-summary__profilenone">
                              {t(selectedProfileId ? 'flash.profile.unavailable' : 'flash.profile.none')}
                            </span>
                          </>
                        )}
                        {!offersOnlyNew && <ChevronUp size={15} className="device-summary__profilechevron" aria-hidden="true" />}
                      </span>
                    </button>

                    {profilesError ? (
                      <div className="device-summary__profile-note" role="alert">
                        <ErrorDisplay error={t('flash.profile.loadFailed')} onRetry={reloadProfiles} compact />
                      </div>
                    ) : null}
                  </li>
                )}
              </ul>

              <div className="device-confirm__warn">
                <TriangleAlert size={15} />
                {t('flash.confirmWarning')}
              </div>

              <div className="device-confirm__actions">
                <button type="button" className="device-confirm__cancel" onClick={onCancel}>
                  {t('common.cancel')}
                </button>
                <button
                  type="button"
                  className="device-confirm__go"
                  onClick={handleConfirm}
                  disabled={confirmBlocked}
                  title={blockedReason ? t(blockedReason) : undefined}
                >
                  {t('flash.eraseAndFlash')}
                </button>
              </div>

              {showAutoconfig && (
                <ProfilePicker
                  open={menuOpen}
                  profiles={profiles}
                  selectedId={selectedProfileId}
                  keepsProfile={keepsProfile}
                  anchorRef={profileRowRef}
                  onSelect={handleProfileChange}
                  onNewProfile={openWizard}
                  onEdit={onEditProfile}
                  onClose={closePicker}
                />
              )}
              {wizardOpen && (
                <ProfileWizard
                  board={wizardBoard}
                  boardImage={boardImage ?? null}
                  fromFlash
                  returnFocusRef={profileRowRef}
                  onClose={() => setWizardOpen(false)}
                  onCreated={(profile) => {
                    if (isProfileOfferedFor(profile, boardSlug)) setSelectedProfileId(profile.id);
                  }}
                />
              )}
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="mfr-panel device-panel" ref={panelRef}>
      <div className="device-panel__head">
        <div className="device-alert">
          <span className="device-alert__icon">
            <TriangleAlert size={16} />
          </span>
          <span className="device-alert__text">{t('flash.dataWarning')}</span>

          {!isQdlMode && !allowSystemDevices && (
            <button
              type="button"
              onClick={() => setShowSystemDevices(!showSystemDevices)}
              className={`device-toggle ${showSystemDevices ? 'is-active' : ''}`}
            >
              <Shield size={14} />
              <span>{showSystemDevices ? t('device.hideSystemDevices') : t('device.showSystemDevices')}</span>
            </button>
          )}
        </div>
      </div>

      {error ? (
        <PanelError
          error={error}
          onRetry={retry}
          retrying={retrying}
          source={isQdlMode ? 'edl' : 'devices'}
        />
      ) : (
        <div className="device-panel__body">
          {showDeviceSkeleton && (
            <div className="device-grid">
              {Array.from({ length: UI.SKELETON.DEVICE_PANEL }).map((_, i) => (
                <div key={i} className="device-card is-skeleton">
                  <span className="sk-shim dev-sk-icon" />
                  <span className="device-card__info">
                    <span className="sk-shim dev-sk-name" />
                    <span className="sk-shim dev-sk-sub" />
                  </span>
                </div>
              ))}
            </div>
          )}

          {filteredDevices.length === 0 && !showSkeleton && !loading && (
            <EmptyState
              icon={Usb}
              title={isQdlMode ? t('device.qdlNotFound') : t('modal.noDevices')}
              hint={isQdlMode ? t(qdlInstructionsKey(edlEntry)) : t('modal.insertDevice')}
              action={{ label: t('device.refresh'), icon: RefreshCw, onClick: reload }}
            />
          )}

          {!showDeviceSkeleton && boardsNeedDriver && <DriverMissing onGetDriver={openDriverPage} />}

          {!showDeviceSkeleton && filteredDevices.length > 0 && !boardsNeedDriver && (
            <>
              <div className="device-grid">
                {filteredDevices.map((device) => {
                  const deviceType = getDeviceType(device);
                  const badge = getDeviceBadge(deviceType, t);
                  const colors = getDeviceColors(deviceType);
                  const isDisabled = isBlocked(device);
                  // Unlocked system disk: show its real drive glyph, not the lock (it is selectable).
                  const iconType =
                    device.is_system && allowSystemDevices
                      ? getDeviceType({ ...device, is_system: false })
                      : deviceType;

                  return (
                    <button
                      key={device.path}
                      type="button"
                      className={`device-card ${isDisabled ? 'is-disabled' : ''}`}
                      onClick={() => (device.needs_driver ? openDriverPage() : handleDeviceClick(device))}
                      disabled={isDisabled}
                    >
                      <span
                        className="device-card__icon"
                        style={{ backgroundColor: colors.background, color: colors.text }}
                      >
                        <DeviceIcon type={iconType} size={22} />
                      </span>
                      <span className="device-card__info">
                        <span className="device-card__name">
                          {device.model || device.name}
                          {badge && <span className={`${deviceType}-badge`}>{badge}</span>}
                        </span>
                        <span className="device-card__sub">
                          {device.name}
                          {device.size_formatted ? ` • ${device.size_formatted}` : ''}
                        </span>
                      </span>
                      {device.needs_driver ? (
                        <span className="device-card__lock">
                          <ExternalLink size={11} />
                          {t('device.qdlDriverGet')}
                        </span>
                      ) : device.is_read_only ? (
                        <span className="device-card__lock">
                          <Lock size={11} />
                          {t('device.locked')}
                        </span>
                      ) : (
                        !isDisabled && <ArrowRight className="device-card__arrow" size={18} />
                      )}
                    </button>
                  );
                })}
              </div>
              <div className="device-refresh">{refreshButton}</div>
            </>
          )}
        </div>
      )}
    </div>
  );
}
