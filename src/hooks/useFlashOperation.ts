// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Drives the full flash lifecycle: authorize, download, flash, verify, cleanup

import { useState, useEffect, useRef, useCallback } from 'react';
import type { ImageInfo, BlockDevice, AutoconfigConfig, FlashProgress, FlashStage } from '../types';
import { FLASH_METHOD, deriveFlashMethod, isQdlWriteStage } from '../types';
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
  logWarn,
  continueDownloadWithoutSha,
  cleanupFailedDownload,
  listCachedImages,
} from './useTauri';
import { useDeviceWatch } from './useDeviceWatch';
import { getAllowSystemDevices, getSkipVerify } from './useSettings';
import { POLLING, CACHE, PLATFORM, STORAGE_KEYS, TIMING } from '../config';
import {
  appError,
  asUnplugged,
  blamesCachedImage,
  canRetryFlash,
  describeError,
  isLocalImageLost,
  maybeUnplugged,
  saysLessThanUnplugged,
  toAppError,
  type AppError,
  type ErrorCode,
} from '../utils/appError';
import { sleep, uiPlatform } from '../utils';
import { findDevice, goneAfter } from '../utils/deviceLook';
import { getDeviceSelectionError } from '../utils/deviceUtils';
import { NEW_DOWNLOAD, beginPhase, beginRun, watchDownload, watchRun, type PhaseLook } from '../utils/flashPhase';
import {
  NO_WRITES,
  beginWrite,
  cachedFileFor,
  cancelEnd,
  endWrite,
  hasEnded,
  needsPreparation,
  nextAttempt,
  numbersAfter,
  watchWrite,
  writeStarted,
  writtenState,
  type CancelledWrite,
  type DeviceWrites,
  type Written,
} from '../utils/flashRun';
import { NO_TIME, type TimeLeft } from '../utils/timeLeft';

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
  /** Null while nobody can know how far the phase is */
  percent: number | null;
  timeLeft: TimeLeft;
  error: AppError | null;
  /** False when Retry would only repeat the same refusal */
  retryHelps: boolean;
  /** What the attempts since this screen opened left on the device; null when nothing true can be said */
  written: Written;
  showShaWarning: boolean;
  verifyAborted: boolean;
  /** Cancel was pressed, and what runs has not ended yet */
  isStopping: boolean;
  /** Set when the stage is 'cancelled' */
  cancelled: CancelledWrite | null;
  handleCancel: () => Promise<void>;
  handleRetry: () => Promise<void>;
  handleBack: () => Promise<void>;
  handleShaWarningConfirm: () => void;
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

// After its download a Qualcomm board is not watched: it leaves the USB and comes back while it is written.
const NEEDS_BOARD: FlashStage[] = ['download'];
const NEEDS_CARD: FlashStage[] = ['download', 'prepare', 'write', 'verify'];

export function useFlashOperation({
  image,
  device,
  soc,
  boardSlug,
  autoconfig,
  onBack,
}: UseFlashOperationProps): UseFlashOperationReturn {
  const flashMethod = deriveFlashMethod(image);
  const isQdlMode = flashMethod === FLASH_METHOD.QDL;
  const isUfsMode = flashMethod === FLASH_METHOD.QDL_UFS;
  const isEdlFlash = isQdlMode || isUfsMode;
  const hasProfile = !!autoconfig;
  const isLocalImage = !!image.is_custom;
  const run = { method: flashMethod, isLocalImage };
  // Only macOS asks before the download: Linux and Windows ask when they open the device.
  const firstStage: FlashStage = !isEdlFlash && uiPlatform() === PLATFORM.MACOS ? 'permission' : 'prepare';

  const [stage, setStage] = useState<FlashStage>(firstStage);
  const [percent, setPercent] = useState<number | null>(null);
  const [timeLeft, setTimeLeft] = useState(NO_TIME.shown);
  const [error, setError] = useState<AppError | null>(null);
  const [writes, setWrites] = useState(NO_WRITES);
  const [showShaWarning, setShowShaWarning] = useState(false);
  const [verifyAborted, setVerifyAborted] = useState(false);
  const [isStopping, setIsStopping] = useState(false);
  const [cancelled, setCancelled] = useState<CancelledWrite | null>(null);

  // Refs for lifecycle management
  const intervalRef = useRef<number | null>(null);
  const flashSentRef = useRef<boolean>(false);
  /** The flash the backend spoke of when this attempt began */
  const sessionBeforeRef = useRef<number | null>(null);
  const writesRef = useRef(NO_WRITES);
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

  /** The page draws them, a cancel decides on the last ones */
  const noteWrites = (change: (known: DeviceWrites) => DeviceWrites) => {
    writesRef.current = change(writesRef.current);
    setWrites(writesRef.current);
  };

  const showPhase = (look: PhaseLook) => {
    setStage(look.phase);
    setPercent(look.percent);
    setTimeLeft(look.time.shown);
  };

  const showComplete = () => {
    setStage('complete');
    setPercent(100);
    setFlashFailureCount(0);
  };

  const scanTargets = useCallback(() => getTargetDevices(isEdlFlash), [isEdlFlash]);

  /** Single exit into the error screen: honors the precedence latch, never covers a cancel. */
  const failFlash = (failure: AppError, specific = true) => {
    if (userCancelledRef.current) return;
    if (shownErrorRef.current === 'specific') return;
    if (shownErrorRef.current === 'generic' && !specific) return;
    shownErrorRef.current = specific ? 'specific' : 'generic';
    logWarn('flash', `Flash stopped: ${describeError(failure)}`);
    setError(failure);
    setStage('error');
  };

  // A cancel, an unplug or a closed page during an await must not start the next step, above all the write.
  const isAborted = () => userCancelledRef.current || deviceDisconnectedRef.current || !mountedRef.current;

  /** Handle device disconnection during operations */
  const handleDeviceGone = () => {
    if (stage === 'cancelled') {
      forbidRetry();
      return;
    }
    // A cancel under way ends with the answer of the write, which finds the device gone too.
    if (deviceDisconnectedRef.current || userCancelledRef.current) return;
    deviceDisconnectedRef.current = true;
    setShowShaWarning(false);
    if (intervalRef.current) stopProgressPolling(intervalRef.current);
    // Error state first, synchronously: the UI must never wait on backend cleanup.
    // For a Qualcomm board nothing may cover it: its address can belong to another board, and a later error could offer Retry.
    failFlash(appError(isEdlFlash ? 'QDL_DEVICE_NOT_FOUND' : 'DEVICE_DISCONNECTED'), isEdlFlash);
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
  };

  const needsDevice = isEdlFlash ? NEEDS_BOARD.includes(stage) : NEEDS_CARD.includes(stage) || (stage === 'cancelled' && cancelled?.canRetry);
  const deviceWatch = useDeviceWatch({
    path: device.path,
    scan: scanTargets,
    stage: needsDevice ? stage : null,
    onGone: handleDeviceGone,
  });

  function stopProgressPolling(timer: number) {
    clearInterval(timer);
    if (intervalRef.current === timer) intervalRef.current = null;
  }

  /** Start download with progress polling */
  async function startDownload(cached: boolean) {
    if (isAborted()) return;
    let look = NEW_DOWNLOAD;
    // A cached image comes back at once: the screen would only blink.
    if (!cached) showPhase(look);
    setError(null);

    const polling = window.setInterval(async () => {
      try {
        const prog = await getDownloadProgress();
        if (intervalRef.current !== polling || isAborted()) return;
        const next = watchDownload(look, prog, performance.now());
        if (next === look) return;
        look = next;
        showPhase(look);
      } catch {
        // Ignore polling errors
      }
    }, POLLING.DOWNLOAD_PROGRESS);
    intervalRef.current = polling;

    try {
      // Use direct_url: it carries the full filename, unlike the extensionless mirror-selector file_url.
      const path = await downloadImage(image.direct_url, image.sha_url);
      stopProgressPolling(polling);
      imagePathRef.current = path;
      await startFlash(path);
    } catch (err) {
      stopProgressPolling(polling);

      const failure = toAppError(err);

      // SHA fetch failed: show modal; the file is downloaded and kept
      if (!deviceDisconnectedRef.current && failure.code === 'SHA_UNAVAILABLE') {
        setShowShaWarning(true);
        return;
      }

      if (deviceDisconnectedRef.current && saysLessThanUnplugged(failure)) return;
      failFlash(failure);
    }
  }

  /** Start flash with progress polling */
  async function startFlash(path: string) {
    if (isAborted()) return;
    // Right before the write: the password and the download can take long enough to swap the device.
    const swapped = await deviceRefusal();
    if (isAborted()) return;
    if (swapped) {
      failFlash(appError(swapped));
      return;
    }
    const awaitPrep = needsPreparation({ file: path, hasProfile, isBoardArchive: isQdlMode });
    let look = beginRun(awaitPrep || isEdlFlash ? 'prepare' : 'write', isEdlFlash);
    showPhase(look);
    flashSucceededRef.current = false;

    let pollingInFlight = false;
    const polling = window.setInterval(async () => {
      if (pollingInFlight) return;
      pollingInFlight = true;
      try {
        // A cancel that arrived before the command did not stop it.
        if (userCancelledRef.current) await cancelOperation();
        const prog = await readProgress();
        if (!prog || intervalRef.current !== polling || !mountedRef.current) return;
        noteWrites((known) => watchWrite(known, prog));
        if (userCancelledRef.current) return;
        look = watchRun(look, prog, performance.now());
        if (isQdlWriteStage(prog.qdl_stage)) boardTouchedRef.current = true;
        showPhase(look);
      } catch {
        // Ignore polling errors
      } finally {
        pollingInFlight = false;
      }
    }, POLLING.FLASH_PROGRESS);
    intervalRef.current = polling;

    try {
      flashSentRef.current = true;
      noteWrites(beginWrite);
      if (isUfsMode) {
        await flashQdlUfsImage(path, soc ?? '', boardSlug ?? '', device.path, autoconfig ?? undefined);
      } else if (isQdlMode) {
        await flashQdlImage(path, device.path, autoconfig ?? undefined);
      } else {
        await flashImage(path, device.path, device.size, !skipVerifyRef.current, autoconfig ?? undefined);
      }
      stopProgressPolling(polling);
      deviceWatch.stop();
      flashSucceededRef.current = true;
      // A cancelled write can answer after its page was left: another one may use the same image by then.
      if (!mountedRef.current) return;
      // The last data can be taken before a cancel arrives: then it is written, not cancelled.
      showComplete();
      await cleanupImageSafely(path, isLocalImage);
    } catch (err) {
      stopProgressPolling(polling);
      deviceWatch.stop();
      // stopBoard says how the cancel of a board ended.
      if (!mountedRef.current || (isEdlFlash && userCancelledRef.current)) return;

      const refusal = toAppError(err);
      const prog = await readProgress();
      noteWrites((known) => endWrite(known, refusal.code, prog));
      if (userCancelledRef.current && (await endCancelled(refusal.code))) return;
      const failure = await findCause(refusal);
      if (!failure || !mountedRef.current) return;
      // It failed by itself, also when Cancel was pressed meanwhile.
      userCancelledRef.current = false;
      failFlash(failure);
      imageLostRef.current = isLocalImageLost(failure, run);
      // A disconnect says nothing about the cached image, and keeps it for Retry.
      if (deviceDisconnectedRef.current) return;
      if (blamesCachedImage(failure, run) && prog && writeStarted(prog)) await countFailure(path);
      await cleanupImageSafely(path, isLocalImage);
    }
  }

  /** A card pulled out ends the write like a failing one, so it is looked for. Null when the page already says it is unplugged */
  async function findCause(refusal: AppError): Promise<AppError | null> {
    if (deviceDisconnectedRef.current) {
      if (!saysLessThanUnplugged(refusal)) return refusal;
      logWarn('flash', `After the unplug: ${describeError(refusal)}`);
      return null;
    }
    if (isEdlFlash || !maybeUnplugged(refusal)) return refusal;
    const goneAfterMs = await goneAfter(device.path, scanTargets);
    if (goneAfterMs === null) return refusal;
    deviceDisconnectedRef.current = true;
    return asUnplugged(refusal, goneAfterMs);
  }

  async function countFailure(path: string) {
    const currentCount = getFlashFailureCount() + 1;
    setFlashFailureCount(currentCount);

    // Drop cached image after too many failures (possibly corrupted)
    if (currentCount < CACHE.MAX_FLASH_FAILURES) return;
    try {
      await forceDeleteCachedImage(path);
      setFlashFailureCount(0);
    } catch {
      // Ignore deletion errors
    }
  }

  /** The numbers of this attempt: the backend keeps them also after it failed. Null when it does not answer */
  async function readProgress(): Promise<FlashProgress | null> {
    try {
      return numbersAfter(sessionBeforeRef.current, await getFlashProgress());
    } catch {
      return null;
    }
  }

  async function isCached(): Promise<boolean> {
    try {
      return cachedFileFor(image.direct_url, (await listCachedImages()).map(({ filename }) => filename)) !== undefined;
    } catch {
      return false;
    }
  }

  /** Why the confirmed device cannot be written any more, null when it can or when the scan fails: the backend looks again */
  async function deviceRefusal(): Promise<ErrorCode | null> {
    try {
      return await getDeviceSelectionError(device, await findDevice(device.path, scanTargets), getAllowSystemDevices, isEdlFlash);
    } catch {
      return null;
    }
  }

  /** Authorization flow - entry point for the operation */
  async function handleAuthorization() {
    setStage(firstStage);
    setPercent(null);
    setTimeLeft(NO_TIME.shown);
    setError(null);
    noteWrites(nextAttempt);
    setIsStopping(false);
    flashSentRef.current = false;
    shownErrorRef.current = null;
    userCancelledRef.current = false;

    try {
      sessionBeforeRef.current = (await readProgress())?.session ?? null;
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
          failFlash(appError('AUTH_CANCELLED'));
          return;
        }
      }

      if (image.is_custom && image.custom_path) {
        await startFlash(image.custom_path);
      } else {
        const cached = await isCached();
        if (isAborted()) return;
        await startDownload(cached);
      }
    } catch (err) {
      failFlash(toAppError(err));
    }
  }

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      if (intervalRef.current) stopProgressPolling(intervalRef.current);
    };
  }, []);

  // Start operation on mount (once)
  useEffect(() => {
    if (hasStartedRef.current) return;
    hasStartedRef.current = true;

    runRef.current = handleAuthorization();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // === Public action handlers ===

  /** Without its device a cancelled write only goes back: another one at the same place must be confirmed again */
  const forbidRetry = () => setCancelled((shown) => shown && { ...shown, canRetry: false });

  const showCancelled = (page: CancelledWrite) => {
    setCancelled(page);
    setStage('cancelled');
  };

  /** Shows how a cancelled card ended, by what its command answered. False when the write had failed by itself: the page must say that */
  const endCancelled = async (answer: ErrorCode): Promise<boolean> => {
    switch (cancelEnd(writesRef.current, answer)) {
      case 'failed':
        return false;
      case 'untouched':
        await handleBack();
        return true;
      case 'partly': {
        const canRetry = (await deviceRefusal()) !== 'DEVICE_NOT_FOUND';
        if (mountedRef.current) showCancelled({ text: 'device', canRetry });
        return true;
      }
      case 'unchecked':
        // The check starts once the write is flushed: a cancel there drops the check, not the copy.
        setVerifyAborted(true);
        showComplete();
        await cleanupImageSafely(imagePathRef.current, isLocalImage);
        return true;
    }
  };

  const stopCard = async () => {
    if (!flashSentRef.current) {
      await endCancelled('CANCELLED');
      return;
    }
    // The run shows the end by itself. One that stays silent must not hold the page.
    const answer = runRef.current?.then(() => true, () => true);
    const hasAnswered = await Promise.race([answer, sleep(TIMING.CANCEL_WAIT).then(() => false)]);
    if (!hasAnswered && mountedRef.current) showCancelled({ text: 'device', canRetry: false });
  };

  const stopBoard = async () => {
    // The last poll can predate the current step, so ask once more.
    const qdlStage = (await readProgress())?.qdl_stage ?? null;
    // The board finishes what it is writing and restarts, and only its answer says whether it was already whole.
    if (isQdlWriteStage(qdlStage)) await runRef.current;
    if (flashSucceededRef.current || !mountedRef.current) return;
    const isTouched = boardTouchedRef.current || isQdlWriteStage(qdlStage);
    showCancelled({ text: isTouched ? 'duringWrite' : 'beforeWrite', canRetry: !isTouched });
  };

  const handleCancel = async () => {
    if (userCancelledRef.current) return;
    userCancelledRef.current = true;
    setIsStopping(true);
    try {
      await cancelOperation();
    } catch {
      // Every poll asks again
    }
    await (isEdlFlash ? stopBoard() : stopCard());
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
      // Looked for before anything changes on the page: nobody gives a password for a device that is not there.
      const refusal = isEdlFlash ? null : await deviceRefusal();
      if (!mountedRef.current) return;
      if (refusal === 'DEVICE_NOT_FOUND' && stage === 'cancelled') {
        forbidRetry();
        return;
      }
      userCancelledRef.current = false;
      shownErrorRef.current = null;
      if (refusal) {
        failFlash(appError(refusal));
        return;
      }
      setVerifyAborted(false);
      deviceDisconnectedRef.current = false;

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

  async function flashUnchecked() {
    if (!(await deviceWatch.look()) || isAborted()) return;

    showPhase(beginPhase('prepare'));

    try {
      const path = await continueDownloadWithoutSha();
      imagePathRef.current = path;
      await startFlash(path);
    } catch (err) {
      const failure = toAppError(err);
      if (deviceDisconnectedRef.current && saysLessThanUnplugged(failure)) return;
      failFlash(failure);
    }
  }

  const handleShaWarningConfirm = () => {
    setShowShaWarning(false);
    runRef.current = flashUnchecked();
  };

  const handleShaWarningCancel = async () => {
    setShowShaWarning(false);
    await cleanupFailedDownload();
    onBack(false);
  };

  const retryHelps = error !== null && canRetryFlash(error, { method: flashMethod, isLocalImage });

  return {
    stage,
    percent,
    timeLeft,
    error,
    retryHelps,
    written: error && writtenState(writes, error.code),
    showShaWarning,
    verifyAborted,
    isStopping: isStopping && !hasEnded(stage),
    cancelled,
    handleCancel,
    handleRetry,
    handleBack,
    handleShaWarningConfirm,
    handleShaWarningCancel,
  };
}
