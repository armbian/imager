// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com
// Copyright (c) 2026 Igor Pecovnik, igor@armbian.com

/** Badge configuration for desktop environments and kernel types */

import { PALETTE } from './constants';

export interface BadgeConfig {
  label: string;
  color: string;
}

/** Desktop environment badges */
export const DESKTOP_BADGES: Record<string, BadgeConfig> = {
  'gnome': { label: 'GNOME', color: '#4a86cf' },
  'kde-neon': { label: 'KDE Neon', color: '#2eb398' },
  'kde': { label: 'KDE', color: '#1d99f3' },
  'xfce': { label: 'XFCE', color: '#2284f2' },
  'cinnamon': { label: 'Cinnamon', color: '#dc682e' },
  'cosmic': { label: 'COSMIC', color: PALETTE.VIOLET },
  'budgie': { label: 'Budgie', color: '#6a9fb5' },
  'mate': { label: 'MATE', color: '#9bda5a' },
  'lxde': { label: 'LXDE', color: '#a4a4a4' },
  'lxqt': { label: 'LXQt', color: '#0192d3' },
  'i3': { label: 'i3WM', color: '#1a8cff' },
  'hyprland': { label: 'Hyprland', color: PALETTE.CYAN },
  'sway': { label: 'Sway', color: '#68b0d8' },
  'labwc': { label: 'Labwc', color: PALETTE.TEAL },
  'phosh': { label: 'Phosh', color: PALETTE.BLUE },
  'cage': { label: 'Cage', color: PALETTE.SLATE },
  'bianbu': { label: 'Bianbu', color: PALETTE.CYAN },
  'cutefish': { label: 'Cutefish', color: PALETTE.SKY },
};

/** Variants that are not desktop environments; kept apart so they stay out of the desktop filter. */
export const VARIANT_BADGES: Record<string, BadgeConfig> = {
  'server': { label: 'Server', color: PALETTE.SLATE },
};

/** Kernel type badges */
export const KERNEL_BADGES: Record<string, BadgeConfig> = {
  'current': { label: 'Current', color: PALETTE.GREEN },
  'edge': { label: 'Edge', color: PALETTE.RED },
  'legacy': { label: 'Legacy', color: PALETTE.GRAY },
  'vendor': { label: 'Vendor', color: PALETTE.VIOLET },
  'collabora': { label: 'Collabora', color: PALETTE.AMBER },
  'sc8280xp': { label: 'SC8280XP', color: PALETTE.CYAN },
  'cloud': { label: 'Cloud', color: PALETTE.SKY },
};

/** Storage target badges */
export const STORAGE_BADGES: Record<string, BadgeConfig> = {
  'ufs': { label: 'UFS', color: PALETTE.AMBER },
};

/** Where an image goes when it is not for any card or drive, or that a computer starts from it */
export const IMAGE_BAND = { ISO: 'ISO', UFS: 'UFS', EMMC: 'eMMC' } as const;

/** Desktop environment keys, used for filtering */
export const DESKTOP_ENVIRONMENTS = Object.keys(DESKTOP_BADGES);

// Longest key first, so 'kde-neon' wins over the 'kde' substring it contains.
const BY_SPECIFICITY = (keys: string[]) => [...keys].sort((a, b) => b.length - a.length);
const DESKTOP_MATCH = BY_SPECIFICITY(DESKTOP_ENVIRONMENTS);
const VARIANT_MATCH = BY_SPECIFICITY(Object.keys(VARIANT_BADGES));

/** Get the desktop environment from a variant string */
export function getDesktopEnv(variant: string): string | null {
  const v = variant.toLowerCase();
  for (const key of DESKTOP_MATCH) {
    if (v.includes(key)) return key;
  }
  return null;
}

/** Badge for an image variant: a desktop environment first, then the non-desktop variants. */
export function getVariantBadge(variant: string | null | undefined): BadgeConfig | null {
  if (!variant) return null;
  const desktop = getDesktopEnv(variant);
  if (desktop) return DESKTOP_BADGES[desktop];
  const v = variant.toLowerCase();
  for (const key of VARIANT_MATCH) {
    if (v.includes(key)) return VARIANT_BADGES[key];
  }
  return null;
}

/** Get the kernel type from a branch string */
export function getKernelType(branch: string): string | null {
  const b = branch.toLowerCase();
  for (const key of Object.keys(KERNEL_BADGES)) {
    if (b.includes(key)) return key;
  }
  return null;
}
