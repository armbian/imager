// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useCallback, useEffect, useLayoutEffect, useRef } from 'react';
import { pillVariables } from '../utils/headerBar';

/** Measures the two shapes of the header pill, steps and way back, and hands them to header.css. */
export function useHeaderPill() {
  const barRef = useRef<HTMLDivElement>(null);
  const pillRef = useRef<HTMLSpanElement>(null);
  const stepsRef = useRef<HTMLDivElement>(null);
  const backRef = useRef<HTMLButtonElement>(null);
  const appliedRef = useRef('');

  const measure = useCallback(() => {
    const [bar, steps, back] = [barRef.current, stepsRef.current, backRef.current];
    if (!bar) return;
    const { offsetWidth: end, offsetHeight: height } = bar;
    // Without steps the pill rests on the gear, which is round.
    const home = steps ? { left: end - steps.offsetLeft, right: end - steps.offsetLeft - steps.offsetWidth } : { left: height, right: 0 };
    const variables = pillVariables(home, back?.offsetWidth ?? height, height);
    const wanted = JSON.stringify(variables);
    if (wanted === appliedRef.current) return;
    appliedRef.current = wanted;
    // A new width applies without the movement, unless the pill is already on its way: then it bends towards it.
    const moving = !!pillRef.current?.getAnimations({ subtree: true }).length;
    bar.toggleAttribute('data-still', !moving);
    for (const [name, value] of Object.entries(variables)) bar.style.setProperty(name, value);
    void bar.offsetWidth;
    bar.removeAttribute('data-still');
  }, []);

  useLayoutEffect(measure);

  useEffect(() => {
    if (!barRef.current) return;
    const observer = new ResizeObserver(measure);
    observer.observe(barRef.current);
    return () => observer.disconnect();
  }, [measure]);

  return { barRef, pillRef, stepsRef, backRef };
}
