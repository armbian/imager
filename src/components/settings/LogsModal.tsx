// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import { useId, useMemo, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { X, Copy, Check } from 'lucide-react';
import Ansi from 'ansi-to-html';
import { getLogs, logWarn } from '../../hooks/useTauri';
import { useAsyncData } from '../../hooks/useAsyncData';
import { useCopyFeedback } from '../../hooks/useCopyFeedback';
import { useDialogFocus } from '../../hooks/useDialogFocus';
import { useErrorRetry } from '../../hooks/useErrorRetry';
import { stripAnsiCodes } from '../../utils';
import { ErrorWindow } from '../shared/ErrorWindow';
import { COLORS, UI } from '../../config';

interface LogsDialogProps {
  onClose: () => void;
  returnFocusRef?: RefObject<HTMLElement | null>;
}

const ANSI = new Ansi({
  fg: COLORS.TERMINAL_FG,
  bg: COLORS.TERMINAL_BG,
  newline: true,
  // The log goes in the page as HTML
  escapeXML: true,
  stream: false,
});

function LogsWindow({ logs, onClose, returnFocusRef }: LogsDialogProps & { logs: string | null }) {
  const { t } = useTranslation();
  const titleId = useId();
  const dialogRef = useDialogFocus<HTMLDivElement>({ onEscape: onClose, returnFocusRef });
  const plainLogs = useMemo(() => (logs ? stripAnsiCodes(logs) : null), [logs]);
  const html = useMemo(() => (logs ? ANSI.toHtml(logs) : null), [logs]);
  const { copied, copy } = useCopyFeedback(plainLogs);

  const handleCopyLogs = async () => {
    try {
      await copy();
    } catch (err) {
      logWarn('logs', `Failed to copy the logs: ${err}`);
    }
  };

  return createPortal(
    <div className="modal-overlay is-blurred" onClick={onClose}>
      <div
        ref={dialogRef}
        className="modal modal-content logs-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <h2 id={titleId}>{t('settings:logViewer.title')}</h2>
          <button type="button" className="modal-close" onClick={onClose} aria-label={t('common:actions.close')}>
            <X size={UI.ICON_SIZE.MODAL} />
          </button>
        </div>

        <div className="modal-body">
          {logs === null ? (
            <div className="logs-loading">{t('common:loading')}</div>
          ) : (
            <pre className="logs-content" dangerouslySetInnerHTML={{ __html: html ?? t('settings:logViewer.empty') }} />
          )}
        </div>

        {logs && (
          <div className="logs-modal__footer">
            <button type="button" className="logs-copy-button" onClick={handleCopyLogs}>
              {copied ? <Check size={UI.ICON_SIZE.BUTTON} /> : <Copy size={UI.ICON_SIZE.BUTTON} />}
              <span>{t(copied ? 'settings:logViewer.copied' : 'settings:logViewer.actions.copy')}</span>
            </button>
          </div>
        )}
      </div>
    </div>,
    document.body
  );
}

function LogsDialog(props: LogsDialogProps) {
  const { data: logs, loading, error: loadError, reload } = useAsyncData(getLogs);
  const { error, retrying, retry } = useErrorRetry(loadError, loading, reload);

  if (error) return <ErrorWindow error={error} retrying={retrying} onRetry={retry} {...props} />;
  return <LogsWindow logs={logs} {...props} />;
}

/** The log of this session, read again at every opening */
export function LogsModal({ isOpen, ...dialog }: LogsDialogProps & { isOpen: boolean }) {
  return isOpen ? <LogsDialog {...dialog} /> : null;
}
