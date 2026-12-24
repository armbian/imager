// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import { useState, useEffect, useEffectEvent, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import type { ImageInfo, BlockDevice, AutoconfigConfig, BlockFlashResult } from '../types';
import { FLASH_METHOD, deriveFlashMethod, isEdlMethod, isIdleFlashProgress, isQdlWriteStage } from '../types';
import { PHASE_ORDER, type FlashStage, type FlashPhase } from '../components/flash/FlashStageIcon';
import {
  downloadImage,
  flashImage,
  flashQdlImage,
  flashQdlUfsImage,
  getDownloadProgress,
  getFlashProgress,
  cancelOperation,
  deleteDownloadedImage,
  deleteDecompressedCustomImage,
  forceDeleteCachedImage,
  requestWriteAuthorization,
  checkNeedsDecompression,
  decompressCustomImage,
  isTargetConnected,
  continueDownloadWithoutSha,
  cleanupFailedDownload,
  listCachedImages,
} from './useTauri';
import { getCacheEnabled, getSkipVerify } from './useSettings';
import { POLLING, CACHE, STORAGE_KEYS, FLASH_PREP_STAGE, QDL_STAGE } from '../config';
import { getErrorMessage, armbianIdentityKey, isCompressedImage } from '../utils';
import {
  isCancelledError,
  isDeviceRefusalError,
  isGptRelocateFailedError,
  isShaUnavailableError,
  isVerifyCancelledError,
  translateFlashError,
  translateFlashWarning,
} from '../utils/errorUtils';

interface UseFlashOperationProps {
  image: ImageInfo;
  device: BlockDevice;
  soc?: string;
  boardSlug?: string;
  autoconfig?: AutoconfigConfig | null;
  onBack: () => void;
  onComplete: () => void;
}

interface FlashRun {
  stage: FlashStage;
  path: string | null;
  skipVerify: boolean;
  operationId?: string;
  qdlWriteSeen: boolean;
  awaitingSha: boolean;
  stop: 'cancelled' | 'disconnected' | null;
  action: 'retry' | 'leave' | null;
  stopProgress?: () => void;
  task: Promise<void>;
  cancel?: Promise<boolean>;
  downloadCleanup?: Promise<void>;
}

function buildPhases({ download, prepare, verify }: { download: boolean; prepare: boolean; verify: boolean }): FlashPhase[] {
  const phases: FlashPhase[] = [];
  if (download) phases.push('download');
  if (prepare) phases.push('prepare');
  phases.push('write');
  if (verify) phases.push('verify');
  return phases;
}

function isRetryable(stage: FlashStage): boolean {
  return stage === 'error' || stage === 'cancelled';
}

function isTerminal(stage: FlashStage): boolean {
  return stage === 'complete' || isRetryable(stage);
}

function shouldMonitor(stage: FlashStage, edl: boolean): boolean {
  return stage === 'downloading' || stage === 'verifying_sha' || stage === 'decompressing'
    || (!edl && (stage === FLASH_PREP_STAGE.APPLYING_PROFILE || stage === 'flashing' || stage === 'verifying' || stage === 'finalizing'));
}

function poll(interval: number, read: (isPolling: () => boolean) => Promise<void>): () => void {
  let active = true;
  let pending = false;
  const timer = window.setInterval(async () => {
    if (!active || pending) return;
    pending = true;
    try {
      await read(() => active);
    } catch {
      // The invoke, not its progress, reports the outcome.
    } finally {
      pending = false;
    }
  }, interval);
  return () => {
    active = false;
    window.clearInterval(timer);
  };
}

export function useFlashOperation({ image, device, soc, boardSlug, autoconfig, onBack, onComplete }: UseFlashOperationProps) {
  const { t } = useTranslation();
  const [stage, setStage] = useState<FlashStage>('authorizing');
  const [phases, setPhases] = useState<FlashPhase[]>(() => [...PHASE_ORDER]);
  const [progress, setProgress] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [showShaWarning, setShowShaWarning] = useState(false);
  const [verifyAborted, setVerifyAborted] = useState(false);
  const [warning, setWarning] = useState<string | null>(null);
  const [cancelPending, setCancelPending] = useState(false);
  const [actionPending, setActionPending] = useState(false);
  const [cancelledAfterWrite, setCancelledAfterWrite] = useState(false);

  const runRef = useRef<FlashRun | null>(null);
  const autoconfigRef = useRef(autoconfig);
  useEffect(() => {
    autoconfigRef.current = autoconfig;
  }, [autoconfig]);

  const flashMethod = deriveFlashMethod(image);
  const isQdlMode = flashMethod === FLASH_METHOD.QDL;
  const isUfsMode = flashMethod === FLASH_METHOD.QDL_UFS;
  const isEdlFlash = isEdlMethod(flashMethod);
  const failureStorageKey = `${STORAGE_KEYS.FLASH_FAILURE_PREFIX}${image.file_url}`;

  const isCurrent = (run: FlashRun) => runRef.current === run;
  const isActive = (run: FlashRun) => isCurrent(run) && !run.stop && !run.action && !isTerminal(run.stage);

  function showStage(run: FlashRun, next: FlashStage) {
    run.stage = next;
    setStage(next);
  }

  function storeFlashFailureCount(count: number) {
    try {
      if (count === 0) sessionStorage.removeItem(failureStorageKey);
      else sessionStorage.setItem(failureStorageKey, count.toString());
    } catch {
      // Storage can be unavailable in the WebView.
    }
  }

  function incrementFlashFailureCount(): number {
    try {
      const count = Number(sessionStorage.getItem(failureStorageKey)) + 1;
      storeFlashFailureCount(count);
      return count;
    } catch {
      return 0;
    }
  }

  function failFlash(run: FlashRun, raw: string, fallback = 'error.flashFailed') {
    if (!isCurrent(run) || run.stop === 'cancelled' || run.action === 'leave') return;
    if (run.stop === 'disconnected' && (!raw || isCancelledError(raw))) return;
    const message = raw && translateFlashError(raw, t);
    setError(message.trim() || t(fallback));
    showStage(run, 'error');
  }

  async function cleanupImage(run: FlashRun): Promise<void> {
    const path = run.path;
    if (!path) return;
    try {
      if (image.is_custom) {
        // The backend refuses to delete files outside the decompression directory.
        await deleteDecompressedCustomImage(path);
      } else {
        await deleteDownloadedImage(path);
        if (await getCacheEnabled()) return;
      }
      run.path = null;
    } catch {
      // Keep the path for Retry if it could not be deleted.
    }
  }

  function requestCancel(run: FlashRun): Promise<boolean> {
    return run.cancel ??= cancelOperation(run.operationId).then(() => true, () => false);
  }

  function disconnect(run: FlashRun) {
    if (!isActive(run)) return;
    run.stop = 'disconnected';
    run.awaitingSha = false;
    setShowShaWarning(false);
    run.stopProgress?.();
    setError(t('error.deviceDisconnected'));
    showStage(run, 'error');
    void requestCancel(run);
    if (!run.operationId) cleanupDownloadAfterRun(run);
  }

  function cleanupDownloadAfterRun(run: FlashRun) {
    run.downloadCleanup ??= Promise.all([run.task, run.cancel])
      .then(() => cleanupFailedDownload())
      .catch(() => undefined);
  }

  async function drain(run: FlashRun) {
    await Promise.all([run.task, run.cancel, run.downloadCleanup]);
  }

  async function leave(run: FlashRun, exit: () => void) {
    if (!isCurrent(run) || run.action) return;
    run.action = 'leave';
    setActionPending(true);
    await drain(run);
    if (!isCurrent(run)) return;
    await cleanupImage(run);
    if (isCurrent(run)) exit();
  }

  const checkDevice = useEffectEvent(async (run: FlashRun, isWatching: () => boolean) => {
    try {
      const connected = await isTargetConnected(device, isEdlFlash);
      if (!connected && isWatching() && shouldMonitor(run.stage, isEdlFlash)) disconnect(run);
    } catch {
      // A failed probe does not mean a device was removed.
    }
  });

  const monitorDevice = shouldMonitor(stage, isEdlFlash);
  useEffect(() => {
    const run = runRef.current;
    if (!monitorDevice || !run) return;
    let watching = true;
    void checkDevice(run, () => watching);
    const stop = poll(POLLING.DEVICE_CHECK, (isPolling) => checkDevice(run, isPolling));
    return () => {
      watching = false;
      stop();
    };
  }, [monitorDevice, device, isEdlFlash]);

  async function prepareCustomImage(run: FlashRun, path: string) {
    try {
      const decompress = !isQdlMode && await checkNeedsDecompression(path);
      if (!isActive(run)) return;
      setPhases(buildPhases({
        download: false,
        prepare: isQdlMode || decompress || Boolean(autoconfigRef.current),
        verify: !isEdlFlash && !run.skipVerify,
      }));
      if (decompress) showStage(run, 'decompressing');
      run.path = decompress ? await decompressCustomImage(path) : path;
      if (isActive(run)) await startFlash(run, run.path);
    } catch (err) {
      failFlash(run, getErrorMessage(err, ''), 'error.decompressionFailed');
    }
  }

  async function startDownload(run: FlashRun) {
    showStage(run, 'downloading');
    let maxProgress = 0;
    const stop = poll(POLLING.DOWNLOAD_PROGRESS, async (isPolling) => {
      const prog = await getDownloadProgress();
      if (!isPolling() || !isActive(run)) return;
      if (prog.is_decompressing || prog.is_verifying_sha) {
        const next = prog.is_decompressing ? 'decompressing' : 'verifying_sha';
        if (run.stage !== next) {
          showStage(run, next);
          setProgress(0);
        }
      } else if (run.stage === 'downloading' && prog.progress_percent >= maxProgress) {
        maxProgress = prog.progress_percent;
        setProgress(maxProgress);
      }
    });
    run.stopProgress = stop;

    try {
      // direct_url carries the full filename used by the cache.
      run.path = await downloadImage(image.direct_url, image.sha_url);
    } catch (err) {
      const raw = getErrorMessage(err, '');
      if (isActive(run) && isShaUnavailableError(raw)) {
        run.awaitingSha = true;
        setShowShaWarning(true);
      } else {
        failFlash(run, raw, 'error.downloadFailed');
      }
      return;
    } finally {
      stop();
    }
    if (isActive(run)) await startFlash(run, run.path);
  }

  function pollFlash(run: FlashRun, operationId: string, writeStage: FlashStage, awaitPrep: boolean) {
    let preparing = awaitPrep;
    let maxProgress = 0;
    return poll(POLLING.FLASH_PROGRESS, async (isPolling) => {
      const prog = await getFlashProgress(operationId);
      if (!isPolling() || !isActive(run) || prog.is_waiting || run.stage === 'finalizing') return;
      if (prog.is_finalizing) {
        showStage(run, 'finalizing');
        return;
      }
      if (preparing) {
        if (prog.prep_stage || isIdleFlashProgress(prog)) return;
        preparing = false;
        showStage(run, writeStage);
      }
      if (isEdlFlash) {
        const qdlStage = prog.is_qdl_mode ? prog.qdl_stage : null;
        if (!qdlStage) return;
        run.qdlWriteSeen ||= isQdlWriteStage(qdlStage);
        if (qdlStage === QDL_STAGE.SAHARA || qdlStage === QDL_STAGE.CONNECTING || qdlStage === QDL_STAGE.CONFIGURING || qdlStage === QDL_STAGE.PROVISIONING) {
          showStage(run, 'qdl_sahara');
        } else if (qdlStage.startsWith(QDL_STAGE.PARTITION_PREFIX) || qdlStage === QDL_STAGE.FIREHOSE || qdlStage === QDL_STAGE.PATCHING) {
          showStage(run, 'qdl_firehose');
        }
      } else if (prog.is_verifying && run.stage !== 'verifying') {
        showStage(run, 'verifying');
        maxProgress = 0;
      }
      if (prog.progress_percent >= maxProgress) {
        maxProgress = prog.progress_percent;
        setProgress(maxProgress);
      }
    });
  }

  async function startFlash(run: FlashRun, path: string) {
    if (!isActive(run)) return;
    const writeStage: FlashStage = isQdlMode ? 'extracting' : 'flashing';
    const profile = autoconfigRef.current ?? undefined;
    const awaitPrep = !isQdlMode && Boolean(profile);
    if (awaitPrep) {
      setPhases((previous) => PHASE_ORDER.filter((phase) => phase === 'prepare' || previous.includes(phase)));
    }
    const operationId = crypto.randomUUID();
    run.operationId = operationId;
    showStage(run, awaitPrep ? FLASH_PREP_STAGE.APPLYING_PROFILE : writeStage);
    setProgress(0);
    const stop = pollFlash(run, operationId, writeStage, awaitPrep);
    run.stopProgress = stop;

    let result: BlockFlashResult | undefined;
    try {
      if (isUfsMode) {
        await flashQdlUfsImage(path, soc ?? '', boardSlug ?? '', device.path, profile, operationId);
      } else if (isQdlMode) {
        await flashQdlImage(path, device.path, profile, operationId);
      } else {
        result = await flashImage(path, device.path, device.size, !run.skipVerify, profile, operationId);
      }
    } catch (err) {
      stop();
      if (!isCurrent(run)) return;
      const raw = getErrorMessage(err, '').trim();
      if (!run.stop && !isEdlFlash && isVerifyCancelledError(raw)) {
        await completeFlash(run, null, true);
        return;
      }
      if (!run.stop && isCancelledError(raw)) {
        if (isEdlFlash) await showQdlCancellation(run, operationId);
        else {
          run.stop = 'cancelled';
          // The exit drains this task, so don't await it here.
          void leave(run, onBack);
        }
        return;
      }
      failFlash(run, raw);
      if (run.stop === 'disconnected' || isQdlMode) return;
      if (!image.is_custom && !isDeviceRefusalError(raw) && !isGptRelocateFailedError(raw)) {
        if (incrementFlashFailureCount() >= CACHE.MAX_FLASH_FAILURES) {
          try {
            await forceDeleteCachedImage(path);
            run.path = null;
            storeFlashFailureCount(0);
          } catch {
            // Keep normal cleanup and retry if eviction failed.
          }
        }
      }
      if (isCurrent(run)) await cleanupImage(run);
      return;
    }
    stop();
    // Once the write is invoked, a presence probe cannot override its success.
    if (isCurrent(run) && run.action !== 'leave') await completeFlash(run, result?.warning ?? null, false);
  }

  async function showQdlCancellation(run: FlashRun, operationId: string) {
    let partlyWritten = run.qdlWriteSeen;
    if (!partlyWritten) {
      try {
        const prog = await getFlashProgress(operationId);
        partlyWritten = prog.is_qdl_mode && isQdlWriteStage(prog.qdl_stage);
      } catch {
        partlyWritten = true;
      }
    }
    if (!isActive(run)) return;
    setCancelledAfterWrite(partlyWritten);
    setProgress(0);
    showStage(run, 'cancelled');
  }

  async function completeFlash(run: FlashRun, caveat: BlockFlashResult['warning'], verifyStopped: boolean) {
    setError(null);
    setWarning(caveat ? translateFlashWarning(caveat, t) : null);
    setVerifyAborted(verifyStopped);
    setProgress(100);
    showStage(run, 'complete');
    storeFlashFailureCount(0);
    if (!isQdlMode) await cleanupImage(run);
  }

  async function authorizeAndStart(run: FlashRun) {
    try {
      if (!run.path) {
        run.skipVerify = await getSkipVerify().catch(() => false);
        if (!isActive(run)) return;
      }
      if (!isEdlFlash) {
        const authorized = await requestWriteAuthorization(device.path, device.size);
        if (!isActive(run)) return;
        if (!authorized) {
          failFlash(run, '', 'error.authCancelled');
          return;
        }
      }
      if (run.path) {
        setPhases(buildPhases({ download: false, prepare: isQdlMode || Boolean(autoconfigRef.current), verify: !isEdlFlash && !run.skipVerify }));
        await startFlash(run, run.path);
      } else if (image.is_custom && image.custom_path) {
        await prepareCustomImage(run, image.custom_path);
      } else {
        const key = isQdlMode ? null : armbianIdentityKey(image.direct_url);
        const cached = key && (await listCachedImages().catch(() => [])).some((c) => armbianIdentityKey(c.filename) === key);
        if (!isActive(run)) return;
        setPhases(buildPhases({
          download: !cached,
          prepare: isQdlMode || Boolean(autoconfigRef.current) || (!cached && isCompressedImage(image.direct_url)),
          verify: !isEdlFlash && !run.skipVerify,
        }));
        await startDownload(run);
      }
    } catch (err) {
      failFlash(run, getErrorMessage(err, ''), 'error.authFailed');
    }
  }

  function startRun(previous?: FlashRun) {
    const run: FlashRun = {
      stage: 'authorizing',
      path: previous?.path ?? null,
      skipVerify: previous?.skipVerify ?? false,
      qdlWriteSeen: false,
      awaitingSha: false,
      stop: null,
      action: null,
      // Strict Mode's first setup is cleaned up before it can start IPC.
      task: Promise.resolve().then(() => {
        if (isActive(run)) return authorizeAndStart(run);
      }),
    };
    runRef.current = run;
    return run.task;
  }

  const startOnMount = useEffectEvent(() => startRun());
  useEffect(() => {
    void startOnMount();
    return () => {
      runRef.current?.stopProgress?.();
      runRef.current = null;
    };
  }, []);

  async function cancelBeforeFlash(run: FlashRun) {
    run.stop = 'cancelled';
    run.stopProgress?.();
    run.awaitingSha = false;
    setShowShaWarning(false);
    cleanupDownloadAfterRun(run);
    if (isEdlFlash) {
      await drain(run);
      if (isCurrent(run)) showStage(run, 'cancelled');
    } else {
      await leave(run, onBack);
    }
  }

  async function handleCancel() {
    const run = runRef.current;
    if (!run || !isActive(run) || run.cancel || run.stage === 'finalizing') return;
    setCancelPending(true);
    const ack = requestCancel(run);
    if (!run.operationId) {
      await cancelBeforeFlash(run);
    } else if (!(await ack) && isActive(run)) {
      run.cancel = undefined;
      setCancelPending(false);
    }
  }

  async function handleRetry() {
    const run = runRef.current;
    if (!run || run.action || !isRetryable(run.stage)) return;
    run.action = 'retry';
    setActionPending(true);
    await drain(run);
    if (!isCurrent(run)) return;
    if (!isRetryable(run.stage)) {
      run.action = null;
      setActionPending(false);
      return;
    }
    setError(null);
    setWarning(null);
    setVerifyAborted(false);
    setCancelledAfterWrite(false);
    setCancelPending(false);
    setActionPending(false);
    setProgress(0);
    setStage('authorizing');
    await startRun(run);
  }

  async function handleBack() {
    const run = runRef.current;
    if (run && isTerminal(run.stage)) await leave(run, onBack);
  }

  async function handleComplete() {
    const run = runRef.current;
    if (run?.stage === 'complete') await leave(run, onComplete);
  }

  function handleShaWarningConfirm() {
    const run = runRef.current;
    if (!run || !run.awaitingSha || !isActive(run)) return;
    run.awaitingSha = false;
    setShowShaWarning(false);
    run.task = continueWithoutSha(run);
    return run.task;
  }

  async function continueWithoutSha(run: FlashRun) {
    try {
      const connected = await isTargetConnected(device, isEdlFlash).catch(() => true);
      if (!isActive(run)) return;
      if (!connected) {
        disconnect(run);
        return;
      }
      showStage(run, 'decompressing');
      setProgress(0);
      run.path = await continueDownloadWithoutSha();
      if (isActive(run)) await startFlash(run, run.path);
    } catch (err) {
      failFlash(run, getErrorMessage(err, ''), 'error.decompressionFailed');
    }
  }

  async function handleShaWarningCancel() {
    const run = runRef.current;
    if (!run || !run.awaitingSha || !isActive(run)) return;
    run.stop = 'cancelled';
    run.awaitingSha = false;
    setShowShaWarning(false);
    cleanupDownloadAfterRun(run);
    await leave(run, onBack);
  }

  return {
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
  };
}
