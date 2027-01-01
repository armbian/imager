// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect, useId, useRef, type CSSProperties } from 'react';
import { RotateCcw, Loader2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { HERO_ART, PANEL_ERROR_HERO } from '../../config/heroArt';
import { useEntrancePlayback } from '../../hooks/useEntrancePlayback';
import { useRetriedPicture } from '../../hooks/useErrorPicture';
import { useGuideFlight } from '../../hooks/useGuideFlight';
import { logWarn } from '../../hooks/useTauri';
import { errorText, errorWords, explainsBoard, loadErrorKind, type AppError } from '../../utils/appError';
import { ErrorGuide } from './ErrorGuide';
import { ErrorPicture } from './ErrorPicture';
import { HeroArt } from './HeroArt';
import { UploadLogsButton } from './UploadLogsButton';

type PanelErrorSource = 'catalog' | 'devices' | 'edl';

interface PanelErrorProps {
  error: AppError;
  onRetry: (byPointer: boolean) => void;
  retrying: boolean;
  source?: PanelErrorSource;
}

/** The scene of a failure without a guide of its own */
function PanelScene({ source, retrying }: { source: PanelErrorSource; retrying: boolean }) {
  const { ref, playing } = useEntrancePlayback(UI.SETTINGS_HERO.PLAY_THRESHOLD);
  const { id, failed, trying } = PANEL_ERROR_HERO[source === 'catalog' ? 'catalog' : 'devices'];
  const { w, h } = HERO_ART[id].canvas;
  return (
    <div ref={ref} className="panel-fail__art" style={{ '--hero-ratio': w / h } as CSSProperties}>
      <HeroArt hero={id} playing={playing} state={retrying ? trying : failed} />
    </div>
  );
}

/** Load failure of a selection panel; the picture is solved while a retry runs */
export function PanelError({ error, onRetry, retrying, source = 'catalog' }: PanelErrorProps) {
  const { t } = useTranslation();
  const { view, tryAgain } = useRetriedPicture(error.code, retrying);
  const pictureRef = useRef<HTMLDivElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  const flight = useGuideFlight(pictureRef);
  const loggedRef = useRef(false);
  const pointerRef = useRef(false);
  const titleId = useId();

  const kind = source === 'catalog' ? loadErrorKind(error) : source;
  const { title, guide } = errorWords(error, t);
  const ownGuide = kind === 'server' || kind === 'network' ? guide : null;
  const hint = source === 'edl' && explainsBoard(error) ? errorText(error, t) : t(`errors:panel.${kind}.hint`);

  useEffect(() => {
    if (retrying) {
      loggedRef.current = false;
      return;
    }
    if (loggedRef.current) return;
    loggedRef.current = true;
    logWarn('panel-error', `Panel load failed (${kind})`);
  }, [retrying, kind]);

  return (
    <section
      className={UI.PANEL_ERROR_CLASS}
      aria-labelledby={titleId}
      onPointerDownCapture={() => (pointerRef.current = true)}
      onKeyDownCapture={() => (pointerRef.current = false)}
    >
      <div className="panel-fail__column">
        {ownGuide ? (
          <div className={`panel-fail__figure${flight.isLent ? ' is-lent' : ''}`} onPointerEnter={tryAgain}>
            <div ref={pictureRef}>
              <ErrorPicture view={view} />
            </div>
          </div>
        ) : (
          <PanelScene source={source} retrying={retrying} />
        )}
        <div className="panel-fail__message" role="alert">
          <h2 id={titleId} className="panel-fail__title">
            {t(`errors:panel.${kind}.title`)}
          </h2>
          <p className="panel-fail__hint">
            {hint}
            {ownGuide && (
              <>
                {' '}
                <button type="button" ref={moreRef} className="error-screen__more" onClick={flight.open} disabled={retrying} aria-haspopup="dialog">
                  {t('errors:page.learnMore')}
                </button>
              </>
            )}
          </p>
        </div>
        <div className="panel-fail__actions">
          <button
            type="button"
            className="btn btn-primary btn-pill"
            onClick={() => !retrying && onRetry(pointerRef.current)}
            aria-disabled={retrying}
            aria-busy={retrying}
          >
            {retrying ? (
              <Loader2 size={UI.ICON_SIZE.BUTTON} className="spinning" />
            ) : (
              <RotateCcw size={UI.ICON_SIZE.BUTTON} />
            )}
            {retrying ? t('common:actions.retrying') : t('common:actions.retry')}
          </button>
          <UploadLogsButton />
        </div>
      </div>

      {ownGuide && flight.isMounted && (
        <ErrorGuide error={error} title={title} guide={ownGuide} written={null} picture={view} flight={flight} returnFocusRef={moreRef} onTry={tryAgain} />
      )}
    </section>
  );
}
