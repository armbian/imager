// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

// Auto-dismissing success/error notification toast

import { useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { TIMING, UI } from '../../config';

export type ToastType = 'success' | 'error';

interface ToastProps {
  id: number;
  message: string;
  type: ToastType;
  isLeaving: boolean;
  onDismiss: (id: number) => void;
  onGone: (id: number) => void;
}

const ICONS: Record<ToastType, string> = { success: '✓', error: '✕' };

export function Toast({ id, message, type, isLeaving, onDismiss, onGone }: ToastProps) {
  const { t } = useTranslation();

  useEffect(() => {
    const timer = isLeaving
      ? setTimeout(() => onGone(id), UI.TOAST_EXIT_MS)
      : setTimeout(() => onDismiss(id), TIMING.TOAST_DURATION);
    return () => clearTimeout(timer);
  }, [id, isLeaving, onDismiss, onGone]);

  return (
    <div
      role="status"
      aria-live="polite"
      className={`toast toast-${type} ${isLeaving ? 'toast-exit' : 'toast-enter'}`}
    >
      <span className="toast-icon">{ICONS[type]}</span>
      <span className="toast-message">{message}</span>
      <button className="toast-close" onClick={() => onDismiss(id)} aria-label={t('common:actions.close')}>
        ✕
      </button>
    </div>
  );
}
