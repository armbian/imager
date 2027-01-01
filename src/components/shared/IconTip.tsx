// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { CircleCheck, TriangleAlert } from 'lucide-react';

const TIP_ICONS = { done: CircleCheck, warn: TriangleAlert } as const;

interface IconTipProps {
  tone: keyof typeof TIP_ICONS;
  /** Shown on hover, and on keyboard focus of the button that holds the icon */
  label: string;
  size?: number;
  /** For an icon over a coloured gradient card */
  light?: boolean;
}

/** Small status icon that explains itself in a tooltip */
export function IconTip({ tone, label, size = 14, light = false }: IconTipProps) {
  const Icon = TIP_ICONS[tone];
  return (
    <span className={`icon-tip is-${tone}${light ? ' is-light' : ''}`}>
      <Icon size={size} aria-hidden="true" />
      <span className="icon-tip__text" role="tooltip">{label}</span>
    </span>
  );
}
