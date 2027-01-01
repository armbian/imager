// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { useLayoutEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useErrorPicture } from '../../hooks/useErrorPicture';
import { useGuideFlight } from '../../hooks/useGuideFlight';
import { useOwnToast } from '../../hooks/useToasts';
import { canOfferLogs, errorWords, type AppError } from '../../utils/appError';
import type { Written } from '../../utils/flashRun';
import { ErrorGuide } from './ErrorGuide';
import { ErrorLayout } from './ErrorLayout';
import { ErrorPicture } from './ErrorPicture';
import { UploadLogsButton } from './UploadLogsButton';

interface FlashErrorProps {
  error: AppError;
  written: Written;
  boardImageUrl: string | null;
  onBack: () => void;
  /** Absent when trying again cannot help */
  onRetry?: () => void;
}

const STATE_KEYS: Record<NonNullable<Written>, string> = { untouched: 'errors:screen.untouched', partly: 'errors:screen.incomplete' };

export function FlashError({ error, written, boardImageUrl, onBack, onRetry }: FlashErrorProps) {
  const { t } = useTranslation();
  const toast = useOwnToast();
  const { view, tryAgain, solve } = useErrorPicture(error.code, boardImageUrl);
  const pictureRef = useRef<HTMLDivElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  const flight = useGuideFlight(pictureRef);
  // One press decides. Back wins over a Retry that still waits for its picture.
  const chosenRef = useRef<'back' | 'retry' | null>(null);
  const { title, text, guide } = errorWords(error, t);

  // Before the picture is taken from its player: that ends a solve, and a Retry must not follow the screen away.
  useLayoutEffect(() => {
    chosenRef.current = null;
    return () => {
      chosenRef.current = 'back';
    };
  }, []);

  const handleBack = () => {
    chosenRef.current = 'back';
    onBack();
  };

  const handleRetry = async (retry: () => void) => {
    if (chosenRef.current) return;
    chosenRef.current = 'retry';
    await solve();
    if (chosenRef.current !== 'retry') return;
    chosenRef.current = null;
    retry();
  };

  const handleMore = () => {
    if (!chosenRef.current) flight.open();
  };

  return (
    <>
      <ErrorLayout
        title={title}
        role="alert"
        picture={<ErrorPicture view={view} />}
        pictureRef={pictureRef}
        foot={!guide && canOfferLogs(error) && <UploadLogsButton onError={toast.showError} />}
        isLent={flight.isLent}
        isAway={flight.isLent && !flight.isLeaving}
        onBack={handleBack}
        onRetry={onRetry && (() => void handleRetry(onRetry))}
        onTry={tryAgain}
      >
        {text}
        {guide && (
          <>
            {written && ` ${t(STATE_KEYS[written])}`}{' '}
            <button type="button" ref={moreRef} className="error-screen__more" onClick={handleMore} aria-haspopup="dialog">
              {t('errors:page.learnMore')}
            </button>
          </>
        )}
      </ErrorLayout>

      {guide && flight.isMounted && (
        <ErrorGuide
          error={error}
          title={title}
          guide={guide}
          written={written}
          picture={view}
          flight={flight}
          returnFocusRef={moreRef}
          onTry={tryAgain}
        />
      )}
    </>
  );
}
