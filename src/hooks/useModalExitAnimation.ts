// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Consistent modal exit animation with double-trigger guard and pre/post-close callbacks

import { useState, useCallback, useRef } from 'react';
import { UI } from '../config';

interface UseModalExitAnimationOptions {
  onClose: () => void;
  duration?: number;
  onExiting?: () => void;
  /** An exit that says itself when it is over, in place of the fixed time */
  exit?: () => Promise<void>;
}

interface UseModalExitAnimationReturn {
  isExiting: boolean;
  handleClose: () => void;
  handleAction: (action: () => void) => void;
}

export function useModalExitAnimation({
  onClose,
  duration = UI.MODAL_EXIT_MS,
  onExiting,
  exit,
}: UseModalExitAnimationOptions): UseModalExitAnimationReturn {
  const [isExiting, setIsExiting] = useState(false);
  const isExitingRef = useRef(false);

  const triggerExit = useCallback(
    (callback?: () => void) => {
      if (isExitingRef.current) return;
      isExitingRef.current = true;
      setIsExiting(true);

      // Fires before the close, e.g. to disable settings or save state
      onExiting?.();

      const finish = () => {
        setIsExiting(false);
        isExitingRef.current = false;
        callback?.();
        onClose();
      };
      if (exit) void exit().then(finish);
      else setTimeout(finish, duration);
    },
    [onClose, duration, onExiting, exit]
  );

  const handleClose = useCallback(() => {
    triggerExit();
  }, [triggerExit]);

  const handleAction = useCallback((action: () => void) => {
    triggerExit(action);
  }, [triggerExit]);

  return {
    isExiting,
    handleClose,
    handleAction,
  };
}
