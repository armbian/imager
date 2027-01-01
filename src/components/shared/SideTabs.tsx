// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect, useRef, useState } from 'react';
import { ChevronDown, ChevronUp } from 'lucide-react';
import { UI } from '../../config';
import { SIDE_TAB } from '../../config/sceneWindow';
import { useElementHeight } from '../../hooks/useElementHeight';
import { MarqueeText } from './MarqueeText';

export interface SideTab {
  key: string;
  label: string;
  value?: string;
}

interface SideTabsProps {
  tabs: SideTab[];
  current: number;
  onSelect: (index: number) => void;
  labelledBy: string;
}

const { HEIGHT, ROOM_FOR_CORNER } = SIDE_TAB;

/** The side list of a large window: one white tab slides to the chosen name and opens onto the page beside it */
export function SideTabs({ tabs, current, onSelect, labelledBy }: SideTabsProps) {
  const { ref, height } = useElementHeight<HTMLDivElement>();
  const navRef = useRef<HTMLElement>(null);
  const [scrolled, setScrolled] = useState(0);
  const inView = Math.min(tabs.length, Math.max(1, Math.floor((height - 2 * ROOM_FOR_CORNER) / HEIGHT)));
  const hasAbove = scrolled > 1;
  const hasBelow = scrolled < (tabs.length - inView) * HEIGHT - 1;

  // The current one can change by itself, as when the images of a board are all deleted
  useEffect(() => {
    navRef.current?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' });
  }, [current, inView]);

  return (
    <div ref={ref} className="side-tabs">
      <nav ref={navRef} aria-labelledby={labelledBy} style={{ height: inView * HEIGHT + 2 * ROOM_FOR_CORNER }} onScroll={(event) => setScrolled(event.currentTarget.scrollTop)}>
        <span className="side-tabs__tab" aria-hidden="true" style={{ transform: `translateY(${current * HEIGHT}px)` }} />
        {tabs.map(({ key, label, value }, i) => (
          <button key={key} type="button" aria-current={i === current ? 'true' : undefined} onClick={() => onSelect(i)}>
            <MarqueeText text={label} className="side-tabs__label" />
            {value && <small>{value}</small>}
          </button>
        ))}
      </nav>
      {hasAbove && <ChevronUp className="side-tabs__more is-above" size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />}
      {hasBelow && <ChevronDown className="side-tabs__more" size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />}
    </div>
  );
}
