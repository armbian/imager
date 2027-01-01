// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import type { CSSProperties, ReactNode, RefObject } from 'react';
import { createPortal } from 'react-dom';
import { X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { useDialogFocus } from '../../hooks/useDialogFocus';
import { useModalExitAnimation } from '../../hooks/useModalExitAnimation';
import { useSceneWindowClass } from '../../hooks/useSceneWindowClass';

interface SceneWindowProps {
  titleId: string;
  className: string;
  onClose: () => void;
  /** In place of closing, while the window has something of its own to leave */
  onEscape?: () => void;
  returnFocusRef?: RefObject<HTMLElement | null>;
  /** It takes the place of a window that already darkens what is behind */
  replaces?: boolean;
  style?: CSSProperties;
  children: ReactNode;
}

/** A large window with a clay figure on one side: the shape of the error guide, without the flight */
export function SceneWindow({ titleId, className, onClose, onEscape, returnFocusRef, replaces, style, children }: SceneWindowProps) {
  const { t } = useTranslation();
  const { isExiting, handleClose } = useModalExitAnimation({ onClose });
  const dialogRef = useDialogFocus<HTMLDivElement>({ onEscape: onEscape ?? handleClose, returnFocusRef });
  useSceneWindowClass();

  return createPortal(
    <div className={`error-guide scene-window${replaces ? ' is-replacing' : ''}${isExiting ? ' is-leaving' : ''}`}>
      <div className="error-guide__dim" onClick={handleClose} />
      <div ref={dialogRef} className={`error-guide__box ${className}`} role="dialog" aria-modal="true" aria-labelledby={titleId} tabIndex={-1} style={style}>
        <button type="button" className="error-guide__icon-btn error-guide__close" onClick={handleClose} aria-label={t('common:actions.close')}>
          <X size={UI.ICON_SIZE.ERROR_CLOSE} />
        </button>
        {children}
      </div>
    </div>,
    document.body
  );
}
