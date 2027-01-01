// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { Check, Minus, Trash2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { formatBytes } from '../../utils';

interface CacheDeleteBarProps {
  isOpen: boolean;
  chosen: number;
  total: number;
  /** Space the chosen images free */
  size: number;
  busy: boolean;
  onToggleAll: () => void;
  onDelete: () => void;
}

/** Floats over the end of the list while images are chosen for deletion. Shut, its buttons are off, so the keyboard skips them */
export function CacheDeleteBar({ isOpen, chosen, total, size, busy, onToggleAll, onDelete }: CacheDeleteBarProps) {
  const { t } = useTranslation();
  const hasAll = chosen === total;
  return (
    <div className="cache-bar" aria-hidden={!isOpen}>
      <button
        type="button"
        className="cache-bar__all"
        role="checkbox"
        aria-checked={hasAll || (chosen > 0 && 'mixed')}
        disabled={!isOpen || busy}
        onClick={onToggleAll}
      >
        <span className={chosen > 0 ? 'is-on' : undefined}>
          {hasAll ? <Check strokeWidth={3.6} /> : chosen > 0 && <Minus strokeWidth={3.6} />}
        </span>
        {t('settings:cachedImages.actions.selectAll')}
      </button>
      <button type="button" className="cache-bar__delete" disabled={!isOpen || busy || chosen === 0} aria-busy={busy} onClick={onDelete}>
        <Trash2 size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
        {t(hasAll ? 'settings:deleteImages.label' : 'common:actions.delete')}
        {chosen > 0 && <small>{formatBytes(size)}</small>}
      </button>
    </div>
  );
}
