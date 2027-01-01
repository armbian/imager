// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useCallback } from 'react';
import { getVersion } from '@tauri-apps/api/app';
import { SimulatedUpdate } from './SimulatedUpdate';
import { useUpdate } from '../../contexts/UpdateContext';
import type { DevUpdateMode } from '../../config/devScenarios';

export function useSimulatedUpdate() {
  const { update, simulate } = useUpdate();
  const simulated = update instanceof SimulatedUpdate ? update : null;

  const offer = useCallback(
    async (mode: DevUpdateMode) => {
      if (!simulate) return;
      await simulated?.close();
      simulate(new SimulatedUpdate(await getVersion(), mode));
    },
    [simulate, simulated]
  );

  const clear = useCallback(async () => {
    try {
      await simulated?.close();
    } finally {
      simulate?.(null);
    }
  }, [simulate, simulated]);

  return { simulated, canSimulate: simulate !== undefined, offer, clear };
}
