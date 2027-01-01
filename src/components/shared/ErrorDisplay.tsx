// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import { Upload, CircleAlert, Loader2, QrCode } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useLogShare } from '../../hooks/useLogShare';
import { UI } from '../../config';
import { appError, errorText } from '../../utils/appError';
import { LogShareModal } from './LogShareModal';

interface ErrorDisplayProps {
  error: string;
  onRetry?: () => void;
}

export function ErrorDisplay({ error, onRetry }: ErrorDisplayProps) {
  const { t } = useTranslation();
  // Never without words, whatever race left the error empty.
  const message = error.trim() || errorText(appError('UNKNOWN'), t);
  const { share, uploading, uploaded, error: uploadError, triggerRef, modalProps } = useLogShare();

  const shareLabel = uploading
    ? t('common:logs.actions.uploading')
    : uploaded
      ? t('common:logs.actions.showLink')
      : t('common:logs.actions.upload');

  return (
    <div className="error-display-compact">
      <div className="error-display-message">
        <CircleAlert size={UI.ICON_SIZE.BUTTON} />
        <span>{message}</span>
      </div>
      <div className="error-display-actions">
        {onRetry && (
          <button type="button" onClick={onRetry} className="btn btn-primary btn-sm">
            {t('common:actions.retry')}
          </button>
        )}
        <button
          type="button"
          ref={triggerRef}
          className="btn btn-secondary btn-sm"
          onClick={share}
          disabled={uploading}
          aria-busy={uploading}
        >
          {uploading ? (
            <Loader2 size={UI.ICON_SIZE.UPLOAD_ERROR} className="spinning" />
          ) : uploaded ? (
            <QrCode size={UI.ICON_SIZE.UPLOAD_ERROR} />
          ) : (
            <Upload size={UI.ICON_SIZE.UPLOAD_ERROR} />
          )}
          {shareLabel}
        </button>
      </div>
      {uploadError && (
        <div className="error-display-upload-error" role="alert">
          <CircleAlert size={UI.ICON_SIZE.UPLOAD_ERROR} />
          <span>{uploadError}</span>
        </div>
      )}

      <LogShareModal {...modalProps} />
    </div>
  );
}
