// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useLayoutEffect } from 'react';
import { getTargetDevices } from './useTauri';
import { getAllowSystemDevices } from './useSettings';
import { POLLING } from '../config/constants';
import type { BlockDevice } from '../types';
import type { ErrorCode } from '../utils/appError';
import { getDeviceSelectionError } from '../utils/deviceUtils';

export function useDeviceMonitor(
  selectedDevice: BlockDevice | null,
  edl: boolean,
  onDeviceInvalidated: (device: BlockDevice, code: ErrorCode) => void,
  enabled: boolean,
) {
  // Retire the poll at commit, before a late reply can clear a new selection or an active flash.
  useLayoutEffect(() => {
    if (!enabled || !selectedDevice) return;

    let cancelled = false;
    let timeout: ReturnType<typeof setTimeout> | undefined;
    const checkDevice = async () => {
      try {
        const devices = await getTargetDevices(edl);
        if (cancelled) return;
        const current = devices.find((device) => device.path === selectedDevice.path);
        const error = await getDeviceSelectionError(selectedDevice, current, getAllowSystemDevices, edl);
        if (cancelled) return;
        if (error) {
          onDeviceInvalidated(selectedDevice, error);
          return;
        }
      } catch {
        // A failed scan is not evidence that the device changed.
      }
      if (!cancelled) timeout = setTimeout(checkDevice, POLLING.DEVICE_CHECK);
    };

    void checkDevice();
    return () => {
      cancelled = true;
      clearTimeout(timeout);
    };
  }, [enabled, selectedDevice, edl, onDeviceInvalidated]);
}
