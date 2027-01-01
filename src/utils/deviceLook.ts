// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Whether the chosen device is still in the list of the system

import { TARGET_RESCAN, TIMING } from '../config/constants';
import type { BlockDevice } from '../types';
import { sleep } from './index';

type Scan = () => Promise<BlockDevice[]>;

/** Undefined when no scan in a row lists it: one scan can miss a disk that is there */
export async function findDevice(path: string, scan: Scan): Promise<BlockDevice | undefined> {
  for (let rescans = 0; ; rescans++) {
    const found = (await scan()).find((device) => device.path === path);
    if (found || rescans === TARGET_RESCAN.RETRIES) return found;
    await sleep(TARGET_RESCAN.INTERVAL_MS);
  }
}

/** For a write that has just failed: how long until the list loses the device, null when it keeps it. A reader can list a card for seconds after it was pulled, and a scan that fails or hangs says nothing */
export async function goneAfter(path: string, scan: Scan): Promise<number | null> {
  const asked = Date.now();
  let isOver = false;
  const look = async () => {
    while (!isOver) {
      if (!(await findDevice(path, scan))) return Date.now() - asked;
      await sleep(TARGET_RESCAN.INTERVAL_MS);
    }
    return null;
  };
  const limit = sleep(TIMING.UNPLUG_WAIT).then(() => {
    isOver = true;
    return null;
  });
  return Promise.race([look().catch(() => null), limit]);
}
