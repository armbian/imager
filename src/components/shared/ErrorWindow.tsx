// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useId, type RefObject } from 'react';
import { ExternalLink, Loader2, RotateCcw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { useRetriedPicture } from '../../hooks/useErrorPicture';
import { openExternal } from '../../hooks/useTauri';
import { canOfferLogs, errorWords, type AppError } from '../../utils/appError';
import { ErrorPicture } from './ErrorPicture';
import { ErrorWords } from './ErrorWords';
import { SceneWindow } from './SceneWindow';
import { UploadLogsButton } from './UploadLogsButton';

interface ErrorWindowProps {
  error: AppError;
  retrying: boolean;
  onRetry: (byPointer: boolean) => void;
  onClose: () => void;
  /** Where to read on the web what could not be loaded here */
  webUrl?: string;
  returnFocusRef?: RefObject<HTMLElement | null>;
}

/** Stands in for a window that could not load what it shows. While it retries only the icon changes: a longer label would push the steps */
export function ErrorWindow({ error, retrying, onRetry, onClose, webUrl, returnFocusRef }: ErrorWindowProps) {
  const { t } = useTranslation();
  const titleId = useId();
  const { view, tryAgain } = useRetriedPicture(error.code, retrying);
  const { title, guide } = errorWords(error, t);

  return (
    <SceneWindow titleId={titleId} className="error-window" onClose={onClose} returnFocusRef={returnFocusRef} replaces>
      <div className="error-guide__card">
        <div className="error-guide__figure" onPointerEnter={tryAgain}>
          <div className="error-guide__slot">
            <ErrorPicture view={view} />
          </div>
        </div>
        <ErrorWords error={error} title={title} titleId={titleId} guide={guide}>
          <div className="error-window__buttons">
            <button
              type="button"
              className="btn btn-pill btn-primary error-pill"
              onClick={(event) => !retrying && onRetry(event.detail > 0)}
              aria-disabled={retrying}
              aria-busy={retrying}
            >
              {retrying ? <Loader2 size={UI.ICON_SIZE.BUTTON} className="spinning" /> : <RotateCcw size={UI.ICON_SIZE.BUTTON} />}
              {t('common:actions.retry')}
            </button>
            {webUrl ? (
              <button type="button" className="btn btn-pill btn-secondary error-pill" onClick={() => openExternal(webUrl)}>
                {t('updates:notes.actions.open')}
                <ExternalLink size={UI.ICON_SIZE.BUTTON} />
              </button>
            ) : (
              canOfferLogs(error) && <UploadLogsButton />
            )}
          </div>
        </ErrorWords>
      </div>
    </SceneWindow>
  );
}
