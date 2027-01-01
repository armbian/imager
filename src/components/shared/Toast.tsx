// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Auto-dismissing success/error notification toast

import { useEffect } from 'react';
import { Check, CircleAlert, X, type LucideIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { TIMING, UI } from '../../config';

export type ToastType = 'success' | 'error';

/** One line, or a title with a line under it */
export type ToastMessage = string | { title: string; text: string };

interface ToastProps {
  id: number;
  message: ToastMessage;
  type: ToastType;
  isLeaving: boolean;
  onDismiss: (id: number) => void;
  onGone: (id: number) => void;
}

const MARKS: Record<ToastType, { Icon: LucideIcon; className: string }> = {
  success: { Icon: Check, className: 'toast-mark--success' },
  error: { Icon: CircleAlert, className: 'toast-mark--error' },
};

export function Toast({ id, message, type, isLeaving, onDismiss, onGone }: ToastProps) {
  const { t } = useTranslation();
  const { Icon, className } = MARKS[type];

  useEffect(() => {
    const timer = isLeaving
      ? setTimeout(() => onGone(id), UI.TOAST_EXIT_MS)
      : setTimeout(() => onDismiss(id), TIMING.TOAST_DURATION[type]);
    return () => clearTimeout(timer);
  }, [id, type, isLeaving, onDismiss, onGone]);

  return (
    <div
      role="status"
      aria-live="polite"
      className={`toast ${isLeaving ? 'toast-exit' : 'toast-enter'}`}
    >
      <span className={`toast-mark ${className}`} aria-hidden="true">
        <Icon size={UI.ICON_SIZE.MODAL} strokeWidth={2.2} />
      </span>
      <div className="toast-message">
        {typeof message === 'string' ? (
          message
        ) : (
          <>
            <strong>{message.title}</strong>
            <span>{message.text}</span>
          </>
        )}
      </div>
      <button type="button" className="toast-close" onClick={() => onDismiss(id)} aria-label={t('common:actions.close')}>
        <X size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
      </button>
    </div>
  );
}
