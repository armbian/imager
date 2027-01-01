// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import type { ReactNode, RefObject } from 'react';
import { RotateCcw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { usePressGuard } from '../../hooks/usePressGuard';
import { UI } from '../../config';

interface ErrorLayoutProps {
  title: string;
  /** What a screen reader says at once: a failure interrupts, a cancelled write does not */
  role: 'alert' | 'status';
  picture: ReactNode;
  pictureRef?: RefObject<HTMLDivElement | null>;
  /** The sentences under the title */
  children: ReactNode;
  /** The picture is in the guide, and the words make room for it */
  isLent?: boolean;
  isAway?: boolean;
  onBack: () => void;
  onRetry?: () => void;
  /** The pointer is on the picture or on Retry */
  onTry?: () => void;
}

/** A flash that ended without a system: the picture on the left, the words and what to press on the right */
export function ErrorLayout({
  title,
  role,
  picture,
  pictureRef,
  children,
  isLent = false,
  isAway = false,
  onBack,
  onRetry,
  onTry,
}: ErrorLayoutProps) {
  const { t } = useTranslation();
  const guarded = usePressGuard();

  return (
    <div className={`error-screen${isLent ? ' is-lent' : ''}${isAway ? ' is-away' : ''}`}>
      <div className="error-screen__art" onPointerEnter={onTry}>
        <div ref={pictureRef} className="error-screen__picture">
          {picture}
        </div>
      </div>

      <div className="error-screen__words">
        <div role={role}>
          <h2 className="error-screen__title">{title}</h2>
          <p className="error-screen__text">{children}</p>
        </div>
        <div className="error-screen__buttons">
          <button type="button" className={`btn btn-pill error-pill ${onRetry ? 'btn-secondary' : 'btn-primary'}`} onClick={guarded(onBack)}>
            {t('common:actions.back')}
          </button>
          {onRetry && (
            <button type="button" className="btn btn-pill btn-primary error-pill error-screen__retry" onClick={guarded(onRetry)} onPointerEnter={onTry}>
              <RotateCcw size={UI.ICON_SIZE.BUTTON} />
              {t('common:actions.retry')}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
