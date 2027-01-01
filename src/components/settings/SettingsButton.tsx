// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import type { Ref } from 'react';
import { useTranslation } from 'react-i18next';
import { Settings } from 'lucide-react';

interface SettingsButtonProps {
  /** The settings page is open and the way back lies over the gear. */
  covered: boolean;
  onClick?: () => void;
  ref?: Ref<HTMLButtonElement>;
}

export function SettingsButton({ covered, onClick, ref }: SettingsButtonProps) {
  const { t } = useTranslation();

  return (
    <button
      ref={ref}
      type="button"
      className="header-gear"
      onClick={onClick}
      aria-label={t('settings:title')}
      aria-hidden={covered || undefined}
      inert={covered || undefined}
    >
      <Settings size={20} strokeWidth={2} aria-hidden="true" />
    </button>
  );
}
