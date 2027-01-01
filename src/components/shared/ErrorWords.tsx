// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { Fragment, useId, type ReactNode } from 'react';
import { Check, Copy } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { ERROR_GUIDE } from '../../config/errorGuide';
import { useCopyFeedback } from '../../hooks/useCopyFeedback';
import { useOverflow } from '../../hooks/useOverflow';
import { logWarn } from '../../hooks/useTauri';
import { useOwnToast } from '../../hooks/useToasts';
import { errorLabel, type AppError, type ErrorCode, type ErrorGuideText } from '../../utils/appError';

const { ICON_SIZE } = UI;

function ErrorReference({ error }: { error: AppError }) {
  const { t } = useTranslation();
  const toast = useOwnToast();
  const { copied, copy } = useCopyFeedback(errorLabel(error));

  async function handleCopy() {
    try {
      await copy();
      toast.showSuccess(t('errors:page.copied'));
    } catch (err) {
      logWarn('error-guide', `Failed to copy the error code: ${err}`);
      toast.showError(t('errors:page.notCopied'));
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

interface ErrorWordsProps {
  error: AppError;
  title: string;
  titleId: string;
  guide: ErrorGuideText;
  /** Beside the code, on the last line */
  aside?: ReactNode;
  /** Between the steps and the code */
  children?: ReactNode;
}

/** What went wrong, what to do and the code to quote: the side of the words, in the guide and in a window that could not open */
export function ErrorWords({ error, title, titleId, guide, aside, children }: ErrorWordsProps) {
  return (
    <div className="error-guide__words">
      <h2 id={titleId} className="error-guide__title">{title}</h2>
      <p className="error-guide__cause">{guide.cause}</p>
      <ErrorSteps code={error.code} steps={guide.steps} />
      {children}
      <footer className="error-guide__foot">
        <ErrorReference error={error} />
        {aside}
      </footer>
    </div>
  );
}
