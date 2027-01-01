// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { useEffect, useId, useRef, type CSSProperties } from 'react';
import { RotateCcw, Loader2, QrCode, Upload } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { HERO_ART, PANEL_ERROR_HERO } from '../../config/heroArt';
import { useEntrancePlayback } from '../../hooks/useEntrancePlayback';
import { logWarn } from '../../hooks/useTauri';
import { useLogShare } from '../../hooks/useLogShare';
import { useToasts } from '../../hooks/useToasts';
import { errorText, explainsBoard, loadErrorKind, type AppError } from '../../utils/appError';
import { HeroArt } from '../settings/HeroArt';
import { LogShareModal } from './LogShareModal';

type PanelErrorSource = 'catalog' | 'devices' | 'edl';

interface PanelErrorProps {
  error: AppError;
  onRetry: (byPointer: boolean) => void;
  retrying: boolean;
  source?: PanelErrorSource;
}

/** Load failure of a selection panel; the scene lights up while a retry runs. */
export function PanelError({ error, onRetry, retrying, source = 'catalog' }: PanelErrorProps) {
  const { t } = useTranslation();
  const { showError } = useToasts();
  const { share, uploading, uploaded, error: uploadError, triggerRef, modalProps } = useLogShare();
  const { ref: artRef, playing } = useEntrancePlayback(UI.SETTINGS_HERO.PLAY_THRESHOLD);
  const loggedRef = useRef(false);
  const pointerRef = useRef(false);
  const titleId = useId();

  const kind = source === 'catalog' ? loadErrorKind(error) : source;
  const hero = PANEL_ERROR_HERO[source === 'catalog' ? 'catalog' : 'devices'];
  const hint = source === 'edl' && explainsBoard(error) ? errorText(error, t) : t(`errors:panel.${kind}.hint`);
  const shareLabel = uploading
    ? t('common:logs.actions.uploading')
    : uploaded
      ? t('common:logs.actions.showLink')
      : t('common:logs.actions.uploadForSupport');

  useEffect(() => {
    if (uploadError) showError(uploadError);
  }, [uploadError, showError]);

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
        <div
          ref={artRef}
          className="panel-fail__art"
          style={{ '--hero-ratio': HERO_ART[hero.id].canvas.w / HERO_ART[hero.id].canvas.h } as CSSProperties}
        >
          <HeroArt hero={hero.id} playing={playing} state={retrying ? hero.trying : hero.failed} />
        </div>
        <div className="panel-fail__message" role="alert">
          <h2 id={titleId} className="panel-fail__title">
            {t(`errors:panel.${kind}.title`)}
          </h2>
          <p className="panel-fail__hint">{hint}</p>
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
          <button
            type="button"
            ref={triggerRef}
            className="btn btn-secondary btn-pill"
            onClick={share}
            disabled={uploading}
            aria-busy={uploading}
          >
            {uploading ? (
              <Loader2 size={UI.ICON_SIZE.BUTTON} className="spinning" />
            ) : uploaded ? (
              <QrCode size={UI.ICON_SIZE.BUTTON} />
            ) : (
              <Upload size={UI.ICON_SIZE.BUTTON} />
            )}
            {shareLabel}
          </button>
        </div>
      </div>

      <LogShareModal {...modalProps} />
    </section>
  );
}
