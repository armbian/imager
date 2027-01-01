// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import { CircleAlert, Loader2, RotateCcw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { errorNotice, type AppError } from '../../utils/appError';

interface ErrorDisplayProps {
  error: AppError;
  /** Says what is missing here, in place of the words of the error */
  title?: string;
  retrying: boolean;
  onRetry: (byPointer: boolean) => void;
}

/** One part of a page that could not load, in the place it would have: a row like the ones beside it */
export function ErrorDisplay({ error, title, retrying, onRetry }: ErrorDisplayProps) {
  const { t } = useTranslation();
  const notice = title ? { title } : errorNotice(error, t);
  return (
    <div className="error-row" role="alert">
      <CircleAlert size={UI.ICON_SIZE.MODAL} aria-hidden="true" />
      <p>
        <strong>{notice.title}</strong>
        {'text' in notice && <span>{notice.text}</span>}
      </p>
      <button
        type="button"
        className="btn btn-pill btn-secondary error-pill"
        onClick={(event) => !retrying && onRetry(event.detail > 0)}
        aria-disabled={retrying}
        aria-busy={retrying}
      >
        {retrying ? <Loader2 size={UI.ICON_SIZE.BUTTON} className="spinning" /> : <RotateCcw size={UI.ICON_SIZE.BUTTON} />}
        {t('common:actions.retry')}
      </button>
    </div>
  );
}
