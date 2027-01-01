// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Global toast system via React Context: one shared container, accessed through useToasts()

import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Toast, type ToastMessage, type ToastType } from '../components/shared/Toast';

interface ToastItem {
  /** Changes when another message takes the place of this one, so its time starts again */
  id: number;
  /** Stays with the place, so a replaced toast does not come in twice */
  place: number;
  message: ToastMessage;
  type: ToastType;
  isLeaving: boolean;
}

/** Shows a message in place of the toast `replaces` while it is still there, and returns the id of the new one */
type ShowToast = (message: ToastMessage, replaces?: number) => number;

interface ToastContextValue {
  showSuccess: ShowToast;
  showError: ShowToast;
  /** Sends one toast away with its own exit */
  dismiss: (id: number) => void;
}

const ToastContext = createContext<ToastContextValue | null>(null);

// Provider that manages and renders all toasts; wrap the app so children can use useToasts()
export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const lastIdRef = useRef(0);

  const show = useCallback((type: ToastType, message: ToastMessage, replaces?: number) => {
    const id = ++lastIdRef.current;
    setToasts((shown) => {
      const taken = shown.find((toast) => toast.id === replaces && !toast.isLeaving);
      if (!taken) return [...shown, { id, place: id, message, type, isLeaving: false }];
      return shown.map((toast) => (toast === taken ? { ...taken, id, message, type } : toast));
    });
    return id;
  }, []);

  const dismiss = useCallback((id: number) => {
    setToasts((shown) => shown.map((toast) => (toast.id === id ? { ...toast, isLeaving: true } : toast)));
  }, []);

  const remove = useCallback((id: number) => {
    setToasts((shown) => shown.filter((toast) => toast.id !== id));
  }, []);

  const value = useMemo<ToastContextValue>(
    () => ({
      showSuccess: (message, replaces) => show('success', message, replaces),
      showError: (message, replaces) => show('error', message, replaces),
      dismiss,
    }),
    [show, dismiss]
  );

  return (
    <ToastContext.Provider value={value}>
      {children}
      <div className="toast-container">
        {toasts.map(({ id, place, message, type, isLeaving }) => (
          <Toast key={place} id={id} message={message} type={type} isLeaving={isLeaving} onDismiss={dismiss} onGone={remove} />
        ))}
      </div>
    </ToastContext.Provider>
  );
}

/** Access the toast functions; must be inside a ToastProvider */
// eslint-disable-next-line react-refresh/only-export-components
export function useToasts(): ToastContextValue {
  const context = useContext(ToastContext);
  if (!context) {
    console.warn('useToasts must be used within a ToastProvider');
    return { showSuccess: () => 0, showError: () => 0, dismiss: () => {} };
  }
  return context;
}

/** One toast that belongs to a surface: a new message replaces it, and it leaves with the surface */
// eslint-disable-next-line react-refresh/only-export-components
export function useOwnToast() {
  const { showSuccess, showError, dismiss: dismissToast } = useToasts();
  const idRef = useRef(0);

  const dismiss = useCallback(() => dismissToast(idRef.current), [dismissToast]);
  useEffect(() => dismiss, [dismiss]);

  return useMemo(
    () => ({
      showSuccess: (message: ToastMessage) => {
        idRef.current = showSuccess(message, idRef.current);
      },
      showError: (message: ToastMessage) => {
        idRef.current = showError(message, idRef.current);
      },
      dismiss,
    }),
    [showSuccess, showError, dismiss]
  );
}
