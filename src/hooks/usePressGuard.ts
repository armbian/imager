// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// For buttons that come up where another one was: the second click of a double one must not press them

import { useLayoutEffect, useRef } from 'react';
import { TIMING } from '../config';

/** `shown` changes when a button on the page becomes another one */
export function usePressGuard(shown?: boolean) {
  const shownAtRef = useRef(0);

  useLayoutEffect(() => {
    shownAtRef.current = performance.now();
  }, [shown]);

  return (press: () => void) => () => {
    if (performance.now() - shownAtRef.current >= TIMING.DOUBLE_PRESS) press();
  };
}
