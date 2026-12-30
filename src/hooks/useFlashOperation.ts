// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

// Drives the full flash lifecycle: authorize, download, flash, verify, cleanup

import { useState, useEffect, useRef, useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import type { ImageInfo, BlockDevice, AutoconfigConfig, FlashPhase, FlashProgress } from '../types';
import { FLASH_METHOD, deriveFlashMethod, isEdlMethod, isIdleFlashProgress, isQdlWriteDone, isQdlWriteStage } from '../types';
import { PHASE_ORDER, prepScreenStage, type FlashStage } from '../components/flash/FlashStageIcon';
import {
  downloadImage,
  flashImage,
  flashQdlImage,
  flashQdlUfsImage,
  getDownloadProgress,
  getFlashProgress,
  cancelOperation,
  deleteDownloadedImage,
  forceDeleteCachedImage,
  requestWriteAuthorization,
  getTargetDevices,
  isTargetConnected,
  logWarn,
  continueDownloadWithoutSha,
  cleanupFailedDownload,
  listCachedImages,
} from './useTauri';
import { getAllowSystemDevices, getSkipVerify } from './useSettings';
import { POLLING, CACHE, STORAGE_KEYS, FLASH_PREP_STAGE, QDL_STAGE } from '../config';
import { getErrorMessage } from '../utils';
import { getDeviceSelectionError } from '../utils/deviceUtils';
import { cachedFileFor, flashPhases, needsPreparation, writeStarted } from '../utils/flashRun';
import { canRetryFlash, isDeviceRefusalError, isLocalImageLost, isProfileRefusalError, isShaUnavailableError, qdlErrorKey, tagEdlError, translateFlashError } from '../utils/errorUtils';

interface UseFlashOperationProps {
  image: ImageInfo;
  device: BlockDevice;
  /** Board SoC, used to select the firehose loader for UFS (QDL) flashing. */
  soc?: string;
  /** Board slug, the fallback loader key when the API leaves `soc` null. */
  boardSlug?: string;
  /** Opt-in autoconfig profile config written into the image on first boot; null when none. */
  autoconfig?: AutoconfigConfig | null;
  onBack: (imageLost: boolean) => void;
}

interface UseFlashOperationReturn {
  stage: FlashStage;
  phases: FlashPhase[];
  progress: number;
  error: string | null;
  /** False when Retry would only repeat the same refusal */
  retryHelps: boolean;
  showShaWarning: boolean;
  verifyAborted: boolean;
  /** An EDL flash cancelled after the board's storage started to change. */
  cancelledAfterWrite: boolean;
  handleCancel: () => Promise<void>;
  handleRetry: () => Promise<void>;
  handleBack: () => Promise<void>;
  handleShaWarningConfirm: () => Promise<void>;
  handleShaWarningCancel: () => Promise<void>;
}

/** Delete a downloaded image; the backend keeps it while the cache is enabled. A file of the user is never touched. */
async function cleanupImageSafely(path: string | null, isCustom?: boolean): Promise<void> {
  if (!path || isCustom) return;
  try {
    await deleteDownloadedImage(path);
  } catch {
    // The next start removes what is left
  }
}

// 'pending' until a poll shows an idle or live prep state that belongs to this run.
type PrepTracking = 'none' | 'pending' | 'idle' | 'active';

export function useFlashOperation({
  image,
  device,
  soc,
  boardSlug,
  autoconfig,
  onBack,
}: UseFlashOperationProps): UseFlashOperationReturn {
  const { t } = useTranslation();

  const flashMethod = deriveFlashMethod(image);
  const isQdlMode = flashMethod === FLASH_METHOD.QDL;
  const isUfsMode = flashMethod === FLASH_METHOD.QDL_UFS;
  const isEdlFlash = isEdlMethod(flashMethod);
  const hasProfile = !!autoconfig;
  const isLocalImage = !!image.is_custom;

  const [stage, setStage] = useState<FlashStage>(isEdlFlash ? 'preparing' : 'authorizing');
  const [phases, setPhases] = useState<FlashPhase[]>(() => [...PHASE_ORDER]);
  const [progress, setProgress] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [retryHelps, setRetryHelps] = useState(true);
  const [showShaWarning, setShowShaWarning] = useState(false);
  const [verifyAborted, setVerifyAborted] = useState(false);
  const [cancelledAfterWrite, setCancelledAfterWrite] = useState(false);

  // Refs for lifecycle management
  const intervalRef = useRef<number | null>(null);
  const deviceMonitorRef = useRef<number | null>(null);
  const maxProgressRef = useRef<number>(0);
  // True once this flash's write phase is observed; guards against a stale is_verifying from a
  // previous run latching the UI onto "verifying" with a full bar before this run writes.
  const flashWriteSeenRef = useRef<boolean>(false);
  const flashSentRef = useRef<boolean>(false);
  const flashSucceededRef = useRef<boolean>(false);
  // Never cleared: a Retry does not undo what an earlier attempt wrote.
  const boardTouchedRef = useRef<boolean>(false);
  const hasStartedRef = useRef<boolean>(false);
  const deviceDisconnectedRef = useRef<boolean>(false);
  const userCancelledRef = useRef<boolean>(false);
  const mountedRef = useRef<boolean>(false);
  const retryInFlightRef = useRef<boolean>(false);
  // Precedence latch: a specific error (real write failure) beats the generic
  // "device disconnected", never the reverse, regardless of which path fires first.
  const shownErrorRef = useRef<null | 'generic' | 'specific'>(null);
  const pendingCleanupRef = useRef<Promise<void> | null>(null);
  // The whole current run (auth -> download -> write); Retry awaits it so two runs never overlap.
  const runRef = useRef<Promise<void> | null>(null);
  const imageLostRef = useRef<boolean>(false);
  const imagePathRef = useRef<string | null>(null);
  const skipVerifyRef = useRef<boolean>(false);

  // Failure tracking via sessionStorage
  const failureStorageKey = `${STORAGE_KEYS.FLASH_FAILURE_PREFIX}${image.file_url}`;

  const getFlashFailureCount = (): number => {
    try {
      const stored = sessionStorage.getItem(failureStorageKey);
      return stored ? parseInt(stored, 10) : 0;
    } catch {
      return 0;
    }
  };

  const setFlashFailureCount = (count: number): void => {
    try {
      if (count === 0) {
        sessionStorage.removeItem(failureStorageKey);
      } else {
        sessionStorage.setItem(failureStorageKey, count.toString());
      }
    } catch {
      // Ignore storage errors
    }
  };

  /** Clear all active polling intervals */
  const clearIntervals = useCallback(() => {
    if (intervalRef.current) {
      clearInterval(intervalRef.current);
      intervalRef.current = null;
    }
    if (deviceMonitorRef.current) {
      clearInterval(deviceMonitorRef.current);
      deviceMonitorRef.current = null;
    }
  }, []);

  /** Single exit into the error screen: never empty, honors the precedence latch, never covers a cancel. */
  const failFlash = useCallback(
    (message: string, specific = true) => {
      if (userCancelledRef.current) return;
      if (shownErrorRef.current === 'specific') return;
      if (shownErrorRef.current === 'generic' && !specific) return;
      shownErrorRef.current = specific ? 'specific' : 'generic';
      setError(message.trim() || t('error.flashFailed'));
      setStage('error');
    },
    [t]
  );

  // Cancel or unmount during an await must not start the next step, above all the write.
  const isAborted = () => userCancelledRef.current || !mountedRef.current;

  /** Check the device is connected; trigger the disconnect handler and return false if not */
  const checkDeviceOrDisconnect = useCallback(async (): Promise<boolean> => {
    try {
      if (!(await isTargetConnected(device, isEdlFlash))) {
        await handleDeviceDisconnectedInternal();
        return false;
      }
    } catch {
      // If we can't check, assume still connected
    }
    return true;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [device.path, isEdlFlash]);

  /** Handle device disconnection during operations */
  const handleDeviceDisconnectedInternal = useCallback(async () => {
    if (deviceDisconnectedRef.current) return;
    deviceDisconnectedRef.current = true;
    setShowShaWarning(false);
    clearIntervals();
    // Error state first, synchronously: the UI must never wait on backend cleanup.
    failFlash(t(isEdlFlash ? 'error.qdlDeviceNotFound' : 'error.deviceDisconnected'), false);
    if (isEdlFlash) setRetryHelps(false);
    pendingCleanupRef.current = (async () => {
      try {
        await cancelOperation();
      } catch {
        // Ignore
      }
      try {
        await cleanupFailedDownload();
      } catch {
        // Ignore cleanup errors
      }
    })();
    await pendingCleanupRef.current;
  }, [t, isEdlFlash, clearIntervals, failFlash]);

  // Monitor device connection during active operations.
  // QDL flash stages are excluded: the USB device is busy/resets during Sahara/Firehose (expected).
  useEffect(() => {
    const activeStages: FlashStage[] = isEdlFlash
      ? ['downloading', 'verifying_sha']
      : ['downloading', 'verifying_sha', 'preparing', FLASH_PREP_STAGE.DECOMPRESSING,
         FLASH_PREP_STAGE.FETCHING_KEYS, FLASH_PREP_STAGE.APPLYING_PROFILE, 'flashing', 'verifying'];
    if (!activeStages.includes(stage)) {
      if (deviceMonitorRef.current) {
        clearInterval(deviceMonitorRef.current);
        deviceMonitorRef.current = null;
      }
      return;
    }

    checkDeviceOrDisconnect();
    deviceMonitorRef.current = window.setInterval(checkDeviceOrDisconnect, POLLING.DEVICE_CHECK);

    return () => {
      if (deviceMonitorRef.current) {
        clearInterval(deviceMonitorRef.current);
        deviceMonitorRef.current = null;
      }
    };
  }, [stage, device.path, isEdlFlash, handleDeviceDisconnectedInternal, checkDeviceOrDisconnect]);

  function stopProgressPolling(timer: number) {
    clearInterval(timer);
    if (intervalRef.current === timer) intervalRef.current = null;
  }

  /** Start download with progress polling */
  async function startDownload(cached: boolean) {
    if (isAborted()) return;
    // A cached image comes back at once: the screen would only blink.
    if (!cached) setStage('downloading');
    setProgress(0);
    setError(null);
    maxProgressRef.current = 0;

    const polling = window.setInterval(async () => {
      try {
        const prog = await getDownloadProgress();
        if (intervalRef.current !== polling || isAborted()) return;

        if (prog.is_verifying_sha && stage !== 'verifying_sha') {
          setStage('verifying_sha');
          maxProgressRef.current = 0;
          setProgress(0);
        }

        if (!prog.is_verifying_sha) {
          if (prog.downloaded_bytes > 0) setStage('downloading');
          const newProgress = prog.progress_percent;
          if (newProgress >= maxProgressRef.current) {
            maxProgressRef.current = newProgress;
            setProgress(newProgress);
          }
        }

        if (prog.error && !deviceDisconnectedRef.current) {
          failFlash(translateFlashError(prog.error, t));
          stopProgressPolling(polling);
        }
      } catch {
        // Ignore polling errors
      }
    }, POLLING.DOWNLOAD_PROGRESS);
    intervalRef.current = polling;

    try {
      // Use direct_url: it carries the full filename, unlike the extensionless mirror-selector file_url.
      const path = await downloadImage(image.direct_url, image.sha_url);
      stopProgressPolling(polling);
      if (isAborted()) return;
      imagePathRef.current = path;
      await startFlash(path);
    } catch (err) {
      stopProgressPolling(polling);

      const errorMsg = getErrorMessage(err, String(err));

      // SHA fetch failed: show modal; the file is downloaded and kept
      if (!deviceDisconnectedRef.current && isShaUnavailableError(errorMsg)) {
        setShowShaWarning(true);
        return;
      }

      if (deviceDisconnectedRef.current && /cancel/i.test(errorMsg)) return;
      failFlash(errorMsg.trim() ? translateFlashError(errorMsg, t) : t('error.downloadFailed'));
    }
  }

  /** Start flash with progress polling */
  async function startFlash(path: string) {
    if (isAborted() || (await refuseSwappedDevice())) return;
    // The device monitor runs during that scan, and its cancel only stops a flash already sent.
    if (isAborted() || deviceDisconnectedRef.current) return;
    const awaitPrep = needsPreparation({ file: path, hasProfile, isBoardArchive: isQdlMode });
    let prepTracking: PrepTracking = awaitPrep ? 'pending' : 'none';
    setStage(awaitPrep || isEdlFlash ? 'preparing' : 'flashing');
    setProgress(0);
    maxProgressRef.current = 0;
    flashWriteSeenRef.current = false;
    flashSucceededRef.current = false;

    let pollingInFlight = false;
    const polling = window.setInterval(async () => {
      if (pollingInFlight) return;
      pollingInFlight = true;
      try {
        const prog = await getFlashProgress();
        if (intervalRef.current !== polling || prog.is_waiting || isAborted()) return;

        if (prepTracking !== 'none') {
          const qdlStarted = prog.is_qdl_mode && prog.qdl_stage && !isQdlWriteDone(prog.qdl_stage);
          if (prog.prep_stage) {
            prepTracking = 'active';
            setStage(prepScreenStage(prog.prep_stage));
          } else if (isIdleFlashProgress(prog)) {
            prepTracking = 'idle';
            setStage('preparing');
          } else if (qdlStarted || prepTracking !== 'pending' || (!prog.is_verifying && prog.written_bytes > 0)) {
            prepTracking = 'none';
            if (!isEdlFlash) setStage('flashing');
          }
        }

        const preparing = prepTracking !== 'none';
        if (!preparing && prog.is_qdl_mode && prog.qdl_stage) {
          const qdlStage = prog.qdl_stage;
          if (isQdlWriteStage(qdlStage)) {
            boardTouchedRef.current = true;
          }
          if (qdlStage === QDL_STAGE.SAHARA || qdlStage === QDL_STAGE.CONNECTING || qdlStage === QDL_STAGE.CONFIGURING || qdlStage === QDL_STAGE.PROVISIONING) {
            setStage('qdl_sahara');
          } else if (qdlStage.startsWith(QDL_STAGE.PARTITION_PREFIX) || qdlStage === QDL_STAGE.FIREHOSE || qdlStage === QDL_STAGE.PATCHING) {
            setStage('qdl_firehose');
          } else if (isQdlWriteDone(qdlStage)) {
            // Done/resetting: don't trigger a device-disconnect error
            return;
          }

          if (prog.progress_percent >= maxProgressRef.current) {
            maxProgressRef.current = prog.progress_percent;
            setProgress(prog.progress_percent);
          }
        } else if (!preparing && !isEdlFlash) {
          // A non-verifying poll means this run is actually writing: open the latch.
          // An EDL run reports no block progress before QDL starts (extraction, loader fetch), so only its QDL stage counts.
          if (!prog.is_verifying) {
            flashWriteSeenRef.current = true;
          }
          // Only honor verify once the write phase of THIS run has been seen, so a
          // stale is_verifying from a previous flash can't jump straight to a full bar.
          const verifying = prog.is_verifying && flashWriteSeenRef.current;

          if (verifying) {
            setStage('verifying');
            if (maxProgressRef.current > 50) {
              maxProgressRef.current = 0;
            }
          }

          // Skip stale verify polls (is_verifying true before any write seen).
          if (verifying || !prog.is_verifying) {
            if (prog.progress_percent >= maxProgressRef.current) {
              maxProgressRef.current = prog.progress_percent;
              setProgress(prog.progress_percent);
            }
          }
        }
        if (prog.error && !deviceDisconnectedRef.current) {
          failFlash(translateFlashError(prog.error, t));
          setRetryHelps(canRetryFlash(prog.error, isLocalImage));
          stopProgressPolling(polling);
        }
      } catch {
        // Ignore polling errors
      } finally {
        pollingInFlight = false;
      }
    }, POLLING.FLASH_PROGRESS);
    intervalRef.current = polling;

    try {
      flashSentRef.current = true;
      if (isUfsMode) {
        await flashQdlUfsImage(path, soc ?? '', boardSlug ?? '', device.path, autoconfig ?? undefined);
      } else if (isQdlMode) {
        await flashQdlImage(path, device.path, autoconfig ?? undefined);
      } else {
        await flashImage(path, device.path, device.size, !skipVerifyRef.current, autoconfig ?? undefined);
      }
      stopProgressPolling(polling);
      flashSucceededRef.current = true;
      // A board can take the last data before the cancel reaches it: then it is written, not cancelled.
      if (isEdlFlash ? mountedRef.current : !isAborted()) {
        setStage('complete');
        setProgress(100);
      }
      setFlashFailureCount(0);
      await cleanupImageSafely(path, isLocalImage);
    } catch (err) {
      stopProgressPolling(polling);

      const message = getErrorMessage(err, String(err));
      const rawError = isEdlFlash ? tagEdlError(message) : message;
      // The screen no longer shows these words.
      if (rawError !== message) logWarn('flash', `Untagged board error: ${message}`);
      // User-initiated cancel: handleCancel owns navigation/messaging.
      if (userCancelledRef.current) return;
      // Cancel-shaped rejection triggered by the disconnect handler's own cancelOperation:
      // the generic disconnect message is already on screen and more truthful.
      const causedByDisconnectCancel = deviceDisconnectedRef.current && /cancel/i.test(rawError);
      if (!causedByDisconnectCancel) {
        failFlash(translateFlashError(rawError, t));
        setRetryHelps(canRetryFlash(rawError, isLocalImage));
        imageLostRef.current = isLocalImageLost(rawError, isLocalImage);
      }

      // A disconnect, a board that cannot be reached, a refused device or a refused profile says nothing about the cached image.
      if (!isLocalImage && !isQdlMode && !deviceDisconnectedRef.current && !isDeviceRefusalError(rawError) && !isProfileRefusalError(rawError) && !qdlErrorKey(rawError) && (await hasWriteStarted())) {
        const currentCount = getFlashFailureCount() + 1;
        setFlashFailureCount(currentCount);

        // Drop cached image after too many failures (possibly corrupted)
        if (currentCount >= CACHE.MAX_FLASH_FAILURES) {
          try {
            await forceDeleteCachedImage(path);
            setFlashFailureCount(0);
          } catch {
            // Ignore deletion errors
          }
        }
      }

      if (!deviceDisconnectedRef.current) await cleanupImageSafely(path, isLocalImage);
    }
  }

  /** The backend keeps the last numbers of a failed run until the next one starts */
  async function hasWriteStarted(): Promise<boolean> {
    try {
      return writeStarted(await getFlashProgress());
    } catch {
      return false;
    }
  }

  async function findCachedFile(): Promise<string | undefined> {
    try {
      return cachedFileFor(image.direct_url, (await listCachedImages()).map(({ filename }) => filename));
    } catch {
      return undefined;
    }
  }

  function showPhases(file: string, download: boolean) {
    setPhases(flashPhases({ file, download, hasProfile, isBoardArchive: isQdlMode, verify: !isEdlFlash && !skipVerifyRef.current }));
  }

  /** Refuse a device swapped since it was confirmed. Asked right before the write: the password and the download can take long */
  async function refuseSwappedDevice(): Promise<boolean> {
    try {
      const devices = await getTargetDevices(isEdlFlash);
      const current = devices.find((candidate) => candidate.path === device.path);
      // One scan can miss a disk: the backend scans again before it says the disk is gone.
      if (!current) return false;
      const refusal = await getDeviceSelectionError(device, current, getAllowSystemDevices, isEdlFlash);
      if (!refusal) return false;
      failFlash(t(refusal));
      setRetryHelps(false);
      return true;
    } catch {
      return false;
    }
  }

  /** Authorization flow - entry point for the operation */
  async function handleAuthorization() {
    setStage(isEdlFlash ? 'preparing' : 'authorizing');
    setProgress(0);
    setError(null);
    setRetryHelps(true);
    shownErrorRef.current = null;
    userCancelledRef.current = false;

    try {
      try {
        skipVerifyRef.current = await getSkipVerify();
      } catch {
        skipVerifyRef.current = false;
      }
      if (isAborted()) return;

      // EDL (QDL/UFS) skips block-device authorization (USB access handled by OS)
      if (!isEdlFlash) {
        const authorized = await requestWriteAuthorization(device.path, device.size);
        if (isAborted()) return;
        if (!authorized) {
          failFlash(t('error.authCancelled'));
          return;
        }
      }

      if (image.is_custom && image.custom_path) {
        showPhases(image.custom_path, false);
        await startFlash(image.custom_path);
      } else {
        const cached = await findCachedFile();
        if (isAborted()) return;
        showPhases(cached ?? image.direct_url, !cached);
        await startDownload(!!cached);
      }
    } catch (err) {
      failFlash(translateFlashError(getErrorMessage(err, t('error.authFailed')), t));
    }
  }

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  // Start operation on mount (once)
  useEffect(() => {
    if (hasStartedRef.current) return;
    hasStartedRef.current = true;

    runRef.current = handleAuthorization();

    return () => {
      if (intervalRef.current) {
        clearInterval(intervalRef.current);
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // === Public action handlers ===

  // The last poll can predate the current step, so ask once more. Null while the backend still describes the run before.
  const boardProgress = async (): Promise<FlashProgress | null> => {
    if (!flashSentRef.current) return null;
    try {
      const prog = await getFlashProgress();
      return prog.is_qdl_mode && !prog.is_waiting ? prog : null;
    } catch {
      return null;
    }
  };

  const handleCancel = async () => {
    userCancelledRef.current = true;
    try {
      await cancelOperation();
      if (intervalRef.current) clearInterval(intervalRef.current);
      // Verify only starts once the write is flushed and fsynced, so the device already
      // holds the full image; cancelling here drops the read-back check, not the flash.
      if (stage === 'verifying') {
        setVerifyAborted(true);
        setStage('complete');
        setProgress(100);
        setFlashFailureCount(0);
        await cleanupImageSafely(imagePathRef.current, isLocalImage);
        return;
      }
      // EDL: stay put so the blocking flash command can detect cancel and clean up
      if (isEdlFlash) {
        const prog = await boardProgress();
        // The board finishes what it is writing and restarts, and only its answer says whether it was already whole.
        if (prog && isQdlWriteStage(prog.qdl_stage)) {
          await runRef.current;
        }
        if (flashSucceededRef.current || !mountedRef.current) return;
        setCancelledAfterWrite(boardTouchedRef.current || isQdlWriteStage(prog?.qdl_stage ?? null));
        setProgress(0);
        setStage('cancelled');
      } else {
        await cleanupImageSafely(imagePathRef.current, isLocalImage);
        onBack(false);
      }
    } catch {
      // Ignore
    }
  };

  const handleRetry = async () => {
    // Held until the new run settles, so a double click starts one flash.
    if (retryInFlightRef.current) return;
    retryInFlightRef.current = true;
    try {
      // Let the disconnect handler's cancel/cleanup land before restarting,
      // so a stale is_cancelled can't race the new flash's reset.
      if (pendingCleanupRef.current) {
        try {
          await pendingCleanupRef.current;
        } catch {
          // Ignore
        }
        pendingCleanupRef.current = null;
      }
      // A cancelled or disconnected run may still be unwinding; its late catch must not land on this one.
      if (runRef.current) {
        try {
          await runRef.current;
        } catch {
          // Ignore
        }
      }
      if (!mountedRef.current) return;
      setError(null);
      setVerifyAborted(false);
      deviceDisconnectedRef.current = false;
      userCancelledRef.current = false;
      shownErrorRef.current = null;

      // From the start: the image may be gone, and what is in the cache is found at once.
      runRef.current = handleAuthorization();
      await runRef.current;
    } finally {
      retryInFlightRef.current = false;
    }
  };

  const handleBack = async () => {
    await cleanupImageSafely(imagePathRef.current, isLocalImage);
    onBack(imageLostRef.current);
  };

  const handleShaWarningConfirm = async () => {
    setShowShaWarning(false);

    if (!(await checkDeviceOrDisconnect()) || isAborted()) return;

    setStage('preparing');
    setProgress(0);

    try {
      const path = await continueDownloadWithoutSha();
      if (isAborted()) return;
      imagePathRef.current = path;
      runRef.current = startFlash(path);
    } catch (err) {
      const raw = getErrorMessage(err, '');
      if (deviceDisconnectedRef.current && /cancel/i.test(raw)) return;
      failFlash(raw && translateFlashError(raw, t));
    }
  };

  const handleShaWarningCancel = async () => {
    setShowShaWarning(false);
    await cleanupFailedDownload();
    onBack(false);
  };

  return {
    stage,
    phases,
    progress,
    error,
    retryHelps,
    showShaWarning,
    verifyAborted,
    cancelledAfterWrite,
    handleCancel,
    handleRetry,
    handleBack,
    handleShaWarningConfirm,
    handleShaWarningCancel,
  };
}
