// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { Fragment, useId, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { Check, Copy, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { ERROR_GUIDE } from '../../config/errorGuide';
import { useCopyFeedback } from '../../hooks/useCopyFeedback';
import { useDialogFocus } from '../../hooks/useDialogFocus';
import type { ErrorPictureView } from '../../hooks/useErrorPicture';
import type { GuideFlight } from '../../hooks/useGuideFlight';
import { logWarn } from '../../hooks/useTauri';
import { useOverflow } from '../../hooks/useOverflow';
import { useOwnToast } from '../../hooks/useToasts';
import { canOfferLogs, errorLabel, type AppError, type ErrorCode, type ErrorGuideText, type ErrorWarning } from '../../utils/appError';
import { needsWarning, type Written } from '../../utils/flashRun';
import { ErrorPicture } from './ErrorPicture';
import { UploadLogsButton } from './UploadLogsButton';

const { ICON_SIZE } = UI;

function ErrorReference({ error, onCopied, onError }: { error: AppError; onCopied: (message: string) => void; onError: (message: string) => void }) {
  const { t } = useTranslation();
  const { copied, copy } = useCopyFeedback(errorLabel(error));

  async function handleCopy() {
    try {
      await copy();
      onCopied(t('errors:page.copied'));
    } catch (err) {
      logWarn('error-guide', `Failed to copy the error code: ${err}`);
      onError(t('errors:page.notCopied'));
    }
  }

  return (
    <div className="error-guide__reference">
      <div>
        <strong>
          {error.code.split('_').map((word, i) => (
            <Fragment key={i}>
              {i > 0 && <>_<wbr /></>}
              {word}
            </Fragment>
          ))}
        </strong>
        <span>{`${t('errors:page.reference')} ${error.reference}`}</span>
      </div>
      <button type="button" className="error-guide__icon-btn" onClick={handleCopy} aria-label={t('errors:page.copy')}>
        {copied ? <Check size={ICON_SIZE.ERROR_COPY} /> : <Copy size={ICON_SIZE.ERROR_COPY} />}
      </button>
    </div>
  );
}

/** The only part that scrolls, and only when it does not fit: then the keyboard reaches it too */
function ErrorSteps({ code, steps }: { code: ErrorCode; steps: string[] }) {
  const { t } = useTranslation();
  const headingId = useId();
  const icons = ERROR_GUIDE[code].steps;
  const { ref, overflows } = useOverflow<HTMLElement>();
  return (
    <section ref={ref} className="error-guide__steps" aria-labelledby={headingId} tabIndex={overflows ? 0 : undefined}>
      <h3 id={headingId} className="set-group__eyebrow">{t('errors:page.steps')}</h3>
      <ol>
        {steps.map((step, i) => {
          const Icon = icons[i];
          return (
            <li key={i}>
              <span className="error-guide__disc" aria-hidden="true">
                {Icon && <Icon size={ICON_SIZE.ERROR_STEP} />}
              </span>
              <span>{step}</span>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

function ErrorWarningCard({ id, warning: { order, reason } }: { id: string; warning: ErrorWarning }) {
  return (
    <div id={id} className="error-guide__warning">
      <span className="error-guide__mark" aria-hidden="true">
        <svg width={ICON_SIZE.ERROR_WARNING} height={ICON_SIZE.ERROR_WARNING} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={3} strokeLinecap="round">
          <path d="M12 6v7M12 17.6v.1" />
        </svg>
      </span>
      <p>
        <strong>{order}</strong> <span>{reason}</span>
      </p>
    </div>
  );
}

interface ErrorGuideProps {
  error: AppError;
  title: string;
  guide: ErrorGuideText;
  written: Written;
  picture: ErrorPictureView;
  flight: GuideFlight;
  returnFocusRef: RefObject<HTMLElement | null>;
  onTry: () => void;
}

/** Why the flash failed and what to do. Its picture lies over the card and not in it, so it never fades or scales with it */
export function ErrorGuide({ error, title, guide, written, picture, flight, returnFocusRef, onTry }: ErrorGuideProps) {
  const { t } = useTranslation();
  const titleId = useId();
  const warningId = useId();
  const toast = useOwnToast();
  const { cardRef, dimRef, slotRef, pictureRef } = flight;

  const close = () => {
    toast.dismiss();
    flight.close();
  };
  const dialogRef = useDialogFocus<HTMLDivElement>({ onEscape: close, returnFocusRef });

  const warning = needsWarning(guide.avoid, written) ? guide.avoid : undefined;

  return createPortal(
    <div className={`error-guide${flight.isArriving ? ' is-arriving' : ''}`}>
      <div ref={dimRef} className="error-guide__dim" onClick={close} />
      <div
        ref={dialogRef}
        className="error-guide__box"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={warning && warningId}
        tabIndex={-1}
      >
        <div ref={cardRef} className={`error-guide__card${warning ? ' has-warning' : ''}`}>
          <button type="button" className="error-guide__icon-btn error-guide__close" onClick={close} aria-label={t('common:actions.close')}>
            <X size={ICON_SIZE.ERROR_CLOSE} />
          </button>

          <div className="error-guide__figure">
            <div ref={slotRef} className="error-guide__slot" />
            {warning && <ErrorWarningCard id={warningId} warning={warning} />}
          </div>

          <div className="error-guide__words">
            <h2 id={titleId} className="error-guide__title">{title}</h2>
            <p className="error-guide__cause">{guide.cause}</p>
            <ErrorSteps code={error.code} steps={guide.steps} />
            <footer className="error-guide__foot">
              <ErrorReference error={error} onCopied={toast.showSuccess} onError={toast.showError} />
              {canOfferLogs(error) && <UploadLogsButton onError={toast.showError} />}
            </footer>
          </div>
        </div>
        <div ref={pictureRef} className="error-guide__picture" onPointerEnter={onTry}>
          <ErrorPicture view={picture} onReady={flight.onPictureReady} />
        </div>
      </div>
    </div>,
    document.body
  );
}
