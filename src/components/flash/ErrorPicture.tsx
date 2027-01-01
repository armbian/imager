// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { useEffectEvent, useLayoutEffect, useMemo, useRef } from 'react';
import { ERROR_FIGURES, masksOf } from '../../config/errorFigures';
import { PANEL_ERROR_HERO } from '../../config/heroArt';
import { useDecodedImages } from '../../hooks/useDecodedImages';
import { isFigure, type ErrorPictureView } from '../../hooks/useErrorPicture';
import { HeroArt } from '../settings/HeroArt';
import { BoardImage } from '../shared';
import { ErrorFigure } from './ErrorFigure';

interface ErrorPictureProps {
  view: ErrorPictureView;
  /** Every piece can be painted, and the picture shows */
  onReady?: () => void;
}

const NETWORK = PANEL_ERROR_HERO.catalog;

function DecodedPicture({ view: { name, photo, pose, attach }, onReady }: ErrorPictureProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  const masks = useMemo(() => (isFigure(name) ? masksOf(ERROR_FIGURES[name]) : []), [name]);
  const isReady = useDecodedImages(rootRef, masks) && name !== null;

  const show = useEffectEvent(() => onReady?.());
  useLayoutEffect(() => {
    if (!isReady || !rootRef.current) return;
    const detach = attach?.(rootRef.current);
    show();
    return detach;
  }, [isReady, attach]);

  return (
    <div ref={rootRef} className={`error-picture${isReady ? ' is-ready' : ''}`} aria-hidden="true">
      {isFigure(name) && <ErrorFigure name={name} pose={pose} />}
      {name === 'network' && <HeroArt hero={NETWORK.id} playing={isReady} state={pose === 'solved' ? NETWORK.trying : NETWORK.failed} />}
      {name === 'board' && <BoardImage src={photo} alt="" className="error-picture__board" />}
    </div>
  );
}

/** The picture of an error, shown only when all of it can be painted at once */
export function ErrorPicture(props: ErrorPictureProps) {
  return <DecodedPicture key={props.view.name} {...props} />;
}
