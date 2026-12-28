// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { useCallback, useRef, useState } from 'react';
import { LINKS } from '../config';
import type { EdlObstacle } from '../types';
import { getErrorMessage } from '../utils';
import { allowEdlAccess, openExternal } from './useTauri';

export function useEdlAccess(onAllowed: () => Promise<void>) {
  const [asking, setAsking] = useState(false);
  const [failed, setFailed] = useState(false);
  const askingRef = useRef(false);

  /** After a failed try the button would fail again, so the board counts as stuck. */
  const shownObstacle = (obstacle: EdlObstacle): EdlObstacle =>
    failed && obstacle === 'permission' ? 'permission_stuck' : obstacle;

  const resolve = useCallback(async (obstacle: EdlObstacle) => {
    if (obstacle === 'driver') return openExternal(LINKS.QUALCOMM_WINDOWS_DRIVER);
    if (obstacle === 'permission_stuck') return openExternal(LINKS.QUALCOMM_LINUX_ACCESS);
    if (askingRef.current) return;
    askingRef.current = true;
    setAsking(true);
    try {
      if (await allowEdlAccess()) await onAllowed();
    } catch (error) {
      if (getErrorMessage(error, '').includes('[QDL_PERMISSION_DENIED]')) setFailed(true);
    } finally {
      askingRef.current = false;
      setAsking(false);
    }
  }, [onAllowed]);

  return { asking, shownObstacle, resolve };
}
