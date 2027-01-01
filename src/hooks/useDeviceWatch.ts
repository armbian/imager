// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Watches that the chosen device stays connected while a flash needs it

import { useCallback, useEffect, useLayoutEffect, useRef } from 'react';
import { POLLING } from '../config';
import type { BlockDevice, FlashStage } from '../types';
import { findDevice } from '../utils/deviceLook';

interface DeviceWatchOptions {
  path: string;
  scan: () => Promise<BlockDevice[]>;
  /** The stage that needs the device, null when none does. A new one starts with a look */
  stage: FlashStage | null;
  onGone: () => void;
}

export function useDeviceWatch({ path, scan, stage, onGone }: DeviceWatchOptions) {
  const timerRef = useRef<number | undefined>(undefined);
  // Changes whenever the watch stops: a look that was under way no longer counts.
  const watchRef = useRef(0);
  const onGoneRef = useRef(onGone);

  useLayoutEffect(() => {
    onGoneRef.current = onGone;
  }, [onGone]);

  const stop = useCallback(() => {
    watchRef.current += 1;
    clearInterval(timerRef.current);
  }, []);

  /** False when the device is gone. A scan that fails says nothing */
  const look = useCallback(async (): Promise<boolean> => {
    const watch = watchRef.current;
    try {
      if (await findDevice(path, scan)) return true;
    } catch {
      return true;
    }
    if (watch === watchRef.current) onGoneRef.current();
    return false;
  }, [path, scan]);

  useEffect(() => {
    if (!stage) return;
    void look();
    timerRef.current = window.setInterval(look, POLLING.DEVICE_CHECK);
    return stop;
  }, [stage, look, stop]);

  return { look, stop };
}
