// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// The one owner of what a figure of the error screen plays, on the screen and on its twin in the guide at the same moment

import { UI } from '../config/constants';
import { clipLength, type FigureClip, type FigureFrame } from '../config/errorMotion';

type Place = Required<Pick<FigureFrame, 'transform' | 'opacity'>>;

/** Where an element is now, half way through a movement too */
export function placeOf(element: Element): Place {
  const { transform, opacity } = getComputedStyle(element);
  return { transform, opacity: Number(opacity) };
}

/** Resolves when the animations end or are cancelled, and never waits much longer than they last */
export function whenDone(animations: readonly Animation[], length: number): Promise<void> {
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, length + UI.ERROR_SCREEN.END_GRACE_MS);
    void Promise.allSettled(animations.map(({ finished }) => finished)).then(() => {
      clearTimeout(timer);
      resolve();
    });
  });
}

const movingPieces = (root: HTMLElement) => [...root.querySelectorAll<HTMLElement>('[data-move]')];

/** With `places` every piece starts from where it was, and the pieces the clip leaves alone go back to rest */
function start(root: HTMLElement, clip: FigureClip, places?: Map<HTMLElement, Place>): Animation[] {
  return movingPieces(root).flatMap((piece) => {
    const place = places?.get(piece);
    const track = clip.tracks[piece.dataset.move ?? ''];
    if (!track) return place ? [piece.animate([place, placeOf(piece)] as Keyframe[], { duration: clip.ms, easing: clip.easing })] : [];
    const frames: FigureFrame[] = track.frames.map((frame) => ({ easing: clip.easing, ...frame }));
    if (place) {
      frames[0] = { ...frames[0], ...place };
      frames[frames.length - 1] = { opacity: 1, ...frames[frames.length - 1] };
    }
    // What a piece shows after its last frame is its own style, so nothing has to be held.
    return [piece.animate(frames as Keyframe[], { duration: track.ms ?? clip.ms, delay: track.delay ?? clip.delay ?? 0, fill: 'backwards' })];
  });
}

export class FigurePlayer {
  private readonly roots = new Map<HTMLElement, Animation[]>();
  private clip: FigureClip | null = null;
  private end: (() => void) | null = null;

  get playing(): boolean {
    return this.clip !== null;
  }

  get attached(): boolean {
    return this.roots.size > 0;
  }

  /** A second copy of the figure joins what already plays at the same moment */
  attach(root: HTMLElement): () => void {
    const lead = [...this.roots.values()].flat()[0];
    const animations = this.clip ? start(root, this.clip) : [];
    if (lead) {
      for (const animation of animations) {
        if (lead.startTime === null) animation.currentTime = lead.currentTime;
        else animation.startTime = lead.startTime;
      }
    }
    this.roots.set(root, animations);
    return () => {
      this.roots.get(root)?.forEach((animation) => animation.cancel());
      this.roots.delete(root);
      if (!this.attached) this.stop();
    };
  }

  /** Takes the place of what plays, from where the pieces are. Resolves at its end, or when it is stopped or replaced */
  play(clip: FigureClip): Promise<void> {
    const places = this.playing
      ? new Map([...this.roots.keys()].map((root) => [root, new Map(movingPieces(root).map((piece) => [piece, placeOf(piece)]))]))
      : undefined;
    this.stop();
    if (!this.attached) return Promise.resolve();
    this.clip = clip;
    for (const root of this.roots.keys()) this.roots.set(root, start(root, clip, places?.get(root)));
    return new Promise((resolve) => {
      this.end = resolve;
      void whenDone([...this.roots.values()].flat(), clipLength(clip)).then(() => {
        if (this.end === resolve) this.stop();
      });
    });
  }

  /** Every piece stands at once where its style puts it */
  stop(): void {
    for (const [root, animations] of this.roots) {
      animations.forEach((animation) => animation.cancel());
      this.roots.set(root, []);
    }
    this.clip = null;
    const { end } = this;
    this.end = null;
    end?.();
  }
}
