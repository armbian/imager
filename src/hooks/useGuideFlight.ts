// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { UI } from '../config';
import { GUIDE_CARD, GUIDE_FLIGHT } from '../config/errorMotion';
import { useMotion } from '../contexts/MotionContext';
import { placeOf, whenDone } from './figurePlayer';
import { useModalExitAnimation } from './useModalExitAnimation';

const isNamed = (animation: Animation): animation is CSSAnimation => 'animationName' in animation;

/** The scene of the panel error moves by style: its copy goes on from the same moment */
function catchUp(from: HTMLElement, to: HTMLElement) {
  const originals = [...from.querySelectorAll('*')];
  const copies = [...to.querySelectorAll('*')];
  for (const animation of from.getAnimations({ subtree: true }).filter(isNamed)) {
    const target = animation.effect instanceof KeyframeEffect ? animation.effect.target : null;
    const copy = target && copies[originals.indexOf(target)];
    const twin = copy?.getAnimations().filter(isNamed).find(({ animationName }) => animationName === animation.animationName);
    if (twin) twin.currentTime = animation.currentTime;
  }
}

/** Left, top and width of `target` inside the window. The card may be half way through its own scale */
function placeIn(card: HTMLElement, target: HTMLElement): number[] {
  const place = target.getBoundingClientRect();
  const origin = card.getBoundingClientRect();
  const scale = card.contains(target) ? origin.width / card.offsetWidth : 1;
  return [place.left - origin.left, place.top - origin.top, place.width].map((length) => length / scale);
}

function layAt([x, y, width]: number[], picture: HTMLElement): string {
  return `translate(${x}px, ${y}px) scale(${width / picture.offsetWidth})`;
}

/** Opens and closes the guide: one picture flies between the screen and the window, and the window dissolves around it */
export function useGuideFlight(homeRef: RefObject<HTMLElement | null>) {
  const { reduced } = useMotion();
  // 'arriving' while the window is there and its picture cannot be painted yet: the one of the screen still shows
  const [stage, setStage] = useState<'closed' | 'arriving' | 'open'>('closed');
  const isMounted = stage !== 'closed';
  const cardRef = useRef<HTMLDivElement>(null);
  const dimRef = useRef<HTMLDivElement>(null);
  const slotRef = useRef<HTMLDivElement>(null);
  const pictureRef = useRef<HTMLDivElement>(null);
  const movesRef = useRef<Animation[]>([]);

  /** Resolves on landing, or when another flight takes over */
  const fly = async (way: 'open' | 'close') => {
    const [home, picture, card, dim] = [homeRef.current, pictureRef.current, cardRef.current, dimRef.current];
    if (reduced || stage !== 'open' || !home || !picture || !card || !dim) return;
    const inFlight = movesRef.current.length > 0;
    const now = { picture: placeOf(picture), card: placeOf(card), dim: placeOf(dim).opacity };
    movesRef.current.forEach((move) => move.cancel());

    const atHome = { transform: layAt(placeIn(card, home), picture), opacity: placeOf(home).opacity };
    const inWindow = { transform: placeOf(picture).transform, opacity: 1 };
    const time = GUIDE_FLIGHT[way];
    const [start, end] =
      way === 'open'
        ? [{ picture: atHome, card: GUIDE_CARD.arriving, dim: 0 }, { picture: inWindow, card: GUIDE_CARD.shown, dim: 1 }]
        : [{ picture: inWindow, card: GUIDE_CARD.shown, dim: 1 }, { picture: atHome, card: GUIDE_CARD.leaving, dim: 0 }];
    const from = inFlight ? now : start;
    const moves = [
      picture.animate([from.picture, end.picture], { ...time.picture, fill: 'both' }),
      card.animate([{ ...from.card }, end.card], { ...time.card, fill: 'both' }),
      dim.animate([{ opacity: from.dim }, { opacity: end.dim }], { ...time.dim, fill: 'both' }),
    ];
    movesRef.current = moves;
    await whenDone(moves, time.picture.duration);
    // Closed, the last frame holds until the window is gone.
    if (movesRef.current !== moves || way === 'close') return;
    movesRef.current = [];
    moves.forEach((move) => move.cancel());
  };

  const { isExiting, handleClose } = useModalExitAnimation({
    onClose: () => {
      movesRef.current = [];
      setStage('closed');
    },
    exit: () => fly('close'),
  });

  useLayoutEffect(() => {
    const [slot, picture, card] = [slotRef.current, pictureRef.current, cardRef.current];
    if (!isMounted || !slot || !picture || !card) return;
    const land = () => movesRef.current.forEach((move) => move.finish());
    let rest: number[] = [];
    const settle = () => {
      const place = placeIn(card, slot);
      // Measured in a card that still scales, the same place differs by a hair: that must not end the flight.
      if (rest.length > 0 && place.every((length, i) => Math.abs(length - rest[i]) < UI.ERROR_SCREEN.SAME_PLACE_PX)) return;
      rest = place;
      picture.style.transform = layAt(place, picture);
      land();
    };
    settle();
    const observer = new ResizeObserver(settle);
    observer.observe(slot);
    // The place on the screen moves with the window, also when the one in the guide does not.
    window.addEventListener('resize', land);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', land);
    };
  }, [isMounted]);

  const takeOff = useEffectEvent(() => {
    if (homeRef.current && pictureRef.current) catchUp(homeRef.current, pictureRef.current);
    void fly('open');
  });
  useLayoutEffect(() => {
    if (stage === 'open') takeOff();
  }, [stage]);

  useEffect(() => {
    if (reduced) movesRef.current.forEach((move) => move.finish());
  }, [reduced]);

  useEffect(() => () => {
    movesRef.current.forEach((move) => move.cancel());
    movesRef.current = [];
  }, []);

  return {
    isMounted,
    isArriving: stage === 'arriving',
    isLeaving: isExiting,
    /** The picture of the screen is away: it is the one in the window */
    isLent: stage === 'open',
    cardRef,
    dimRef,
    slotRef,
    pictureRef,
    open: () => setStage((now) => (now === 'closed' ? 'arriving' : now)),
    close: handleClose,
    onPictureReady: () => setStage((now) => (now === 'arriving' ? 'open' : now)),
  };
}

export type GuideFlight = ReturnType<typeof useGuideFlight>;
