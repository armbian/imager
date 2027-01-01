// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { UI } from '../config';
import { ERROR_GUIDE, type ErrorPictureName } from '../config/errorGuide';
import { FIGURE_CLIPS, type FigureClips, type FigureName, type FigurePose } from '../config/errorMotion';
import { useMotion } from '../contexts/MotionContext';
import type { ErrorCode } from '../utils/appError';
import { FigurePlayer } from './figurePlayer';
import { canShow } from './useDecodedImages';

export interface ErrorPictureView {
  /** Null while the photo of the board is being read */
  name: ErrorPictureName | null;
  photo?: string | null;
  pose: FigurePose;
  /** Hands a drawn figure to its player, and returns how to take it back */
  attach?: (root: HTMLElement) => () => void;
}

export const isFigure = (name: ErrorPictureName | null): name is FigureName => name !== null && name in FIGURE_CLIPS;

/** A board without a photo that can be shown gets the connector apart */
function usePictureName(code: ErrorCode, photo: string | null): ErrorPictureName | null {
  const wanted = ERROR_GUIDE[code].picture;
  const [canUsePhoto, setCanUsePhoto] = useState<boolean | null>(null);

  useEffect(() => {
    if (wanted !== 'board' || !photo) return;
    let left = false;
    void canShow(photo).then((shown) => {
      if (!left) setCanUsePhoto(shown);
    });
    return () => {
      left = true;
    };
  }, [wanted, photo]);

  if (wanted !== 'board') return wanted;
  if (!photo || canUsePhoto === false) return 'plug';
  return canUsePhoto ? 'board' : null;
}

/** The picture of an error and what it plays: it tries once on arrival, again under the pointer, and is solved by Retry */
export function useErrorPicture(code: ErrorCode, boardImageUrl: string | null) {
  const { reduced } = useMotion();
  // A photo that comes after the screen would change the picture under the eyes.
  const [photo] = useState(boardImageUrl);
  const name = usePictureName(code, photo);
  const [player] = useState(() => new FigurePlayer());
  const [solved, setSolved] = useState<ErrorPictureName | null>(null);
  const reducedRef = useRef(reduced);
  const clips: FigureClips | null = isFigure(name) ? FIGURE_CLIPS[name] : null;

  useLayoutEffect(() => {
    reducedRef.current = reduced;
    if (reduced) player.stop();
  }, [reduced, player]);

  const attach = useCallback(
    (root: HTMLElement) => {
      const isFirst = !player.attached;
      const detach = player.attach(root);
      if (isFirst && clips && !reducedRef.current) void player.play(clips.enter);
      return detach;
    },
    [player, clips]
  );

  const tryAgain = () => {
    if (clips && !reduced && solved !== name && !player.playing) void player.play(clips.try);
  };

  /** Resolves when the picture is solved, at once when it cannot move */
  const solve = async () => {
    const played = clips && !reduced ? player.play(clips.solve) : undefined;
    setSolved(name);
    await played;
    if (name === 'network' && !reduced) await new Promise((resolve) => setTimeout(resolve, UI.ERROR_SCREEN.SOLVE_MAX_MS));
  };

  const play = useCallback(
    (moment: 'enter' | 'solve') => {
      if (clips && !reducedRef.current) void player.play(clips[moment]);
    },
    [player, clips]
  );

  const view: ErrorPictureView = { name, photo, pose: name !== null && solved === name ? 'solved' : 'rest', attach: clips ? attach : undefined };
  return { view, tryAgain, solve, play };
}

/** The picture of something that is loaded again in place: solved while it tries, and back to the problem when that fails too */
export function useRetriedPicture(code: ErrorCode, retrying: boolean) {
  const { view, tryAgain, play } = useErrorPicture(code, null);
  const wasRetryingRef = useRef(retrying);

  useLayoutEffect(() => {
    if (wasRetryingRef.current === retrying) return;
    wasRetryingRef.current = retrying;
    play(retrying ? 'solve' : 'enter');
  }, [retrying, play]);

  const pose: FigurePose = retrying ? 'solved' : 'rest';
  return { view: { ...view, pose }, tryAgain: () => !retrying && tryAgain() };
}
