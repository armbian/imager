// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useId, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { useDialogFocus } from '../../hooks/useDialogFocus';
import type { ErrorPictureView } from '../../hooks/useErrorPicture';
import type { GuideFlight } from '../../hooks/useGuideFlight';
import { useSceneWindowClass } from '../../hooks/useSceneWindowClass';
import { canOfferLogs, type AppError, type ErrorGuideText, type ErrorWarning } from '../../utils/appError';
import { needsWarning, type Written } from '../../utils/flashRun';
import { ErrorPicture } from './ErrorPicture';
import { ErrorWords } from './ErrorWords';
import { UploadLogsButton } from './UploadLogsButton';

const { ICON_SIZE } = UI;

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
  const { cardRef, dimRef, slotRef, pictureRef } = flight;

  const dialogRef = useDialogFocus<HTMLDivElement>({ onEscape: flight.close, returnFocusRef });
  useSceneWindowClass();

  const warning = needsWarning(error.code, written) ? guide.avoid : undefined;

  return createPortal(
    <div className={`error-guide${flight.isArriving ? ' is-arriving' : ''}`}>
      <div ref={dimRef} className="error-guide__dim" onClick={flight.close} />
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
          <button type="button" className="error-guide__icon-btn error-guide__close" onClick={flight.close} aria-label={t('common:actions.close')}>
            <X size={ICON_SIZE.ERROR_CLOSE} />
          </button>

          <div className="error-guide__figure">
            <div ref={slotRef} className="error-guide__slot" />
            {warning && <ErrorWarningCard id={warningId} warning={warning} />}
          </div>

          <ErrorWords error={error} title={title} titleId={titleId} guide={guide} aside={canOfferLogs(error) && <UploadLogsButton />} />
        </div>
        <div ref={pictureRef} className="error-guide__picture" onPointerEnter={onTry}>
          <ErrorPicture view={picture} onReady={flight.onPictureReady} />
        </div>
      </div>
    </div>,
    document.body
  );
}
