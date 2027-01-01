// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Every movement of the error screen: what each figure does when it arrives, tries again and is solved, and the flight into the guide

const EASE = {
  OUT: 'cubic-bezier(.16,1,.3,1)',
  IN: 'cubic-bezier(.55,0,.9,.45)',
  IN_OUT: 'cubic-bezier(.65,0,.35,1)',
  SOFT: 'ease-in-out',
  DROP: 'cubic-bezier(.6,0,.9,.5)',
  FALL: 'cubic-bezier(.5,0,.9,.6)',
  SNAP: 'cubic-bezier(.3,0,.2,1)',
  SPIN: 'cubic-bezier(.5,0,.25,1)',
  POP: 'cubic-bezier(.2,.9,.3,1)',
  GLIDE: 'cubic-bezier(.32,.72,0,1)',
} as const;

export interface FigureFrame {
  transform?: string;
  opacity?: number;
  offset?: number;
  easing?: string;
}

export interface FigureTrack {
  frames: readonly FigureFrame[];
  ms?: number;
  delay?: number;
}

export interface FigureClip {
  ms: number;
  delay?: number;
  easing: string;
  tracks: Record<string, FigureTrack>;
}

export interface FigureClips {
  /** Where a piece rests, when that is not where it was drawn. Enter and try end there, try and solve start there */
  rest?: Record<string, Pick<FigureFrame, 'transform' | 'opacity'>>;
  enter: FigureClip;
  try: FigureClip;
  solve: FigureClip;
}

const at = (offset: number, transform: string, easing?: string): FigureFrame => ({ offset, transform, ...(easing && { easing }) });
const track = (...frames: FigureFrame[]): FigureTrack => ({ frames });

const ENTER = { ms: 1300, delay: 260, easing: EASE.SOFT } as const;

// A movement that starts from half of another one cannot run down to scale(0): it would jump there at its middle.
const GONE = 'scale(.001)';
const SHEET_REST = 'rotate(6.5deg)';
const BAR_AWAY = 'translate(-34%,-38%)';
const HORN_HEARD = 'translate(-11.5%,0) scale(.78)';
const HEARD = { transform: 'none', opacity: 1 } as const;
const UNHEARD = { transform: 'scale(.6)', opacity: 0 } as const;
const HOURGLASS_ENTER = track(
  at(0, 'none'), at(0.16, 'rotate(-12deg)', EASE.SPIN), at(0.74, 'rotate(370deg)'), at(0.88, 'rotate(357deg)'), at(1, 'rotate(360deg)'),
);
const HOURGLASS_TRY = track(at(0, 'none'), at(0.16, 'rotate(-10deg)'), at(0.78, 'rotate(368deg)'), at(1, 'rotate(360deg)'));

/** The figures by name; the pieces each one moves are in errorFigures.ts */
export const FIGURE_CLIPS = {
  lock: {
    enter: {
      ...ENTER,
      tracks: {
        shackle: track(at(0, 'translateY(-9.5%)'), at(0.3, 'translateY(-9.5%)'), at(0.42, 'translateY(-11%)', EASE.DROP), at(0.58, 'none'), at(1, 'none')),
        body: track(at(0, 'none'), at(0.57, 'none', 'ease-out'), at(0.66, 'translateY(1.8%)'), at(0.8, 'translateY(-.6%)'), at(1, 'none')),
      },
    },
    try: {
      ms: 760,
      easing: EASE.OUT,
      tracks: {
        shackle: track(at(0, 'none'), at(0.2, 'translateY(-2.6%)'), at(0.36, 'none'), at(0.54, 'translateY(-2.6%)'), at(0.7, 'none'), at(1, 'none')),
        body: track(
          at(0, 'none'), at(0.2, 'translateY(-.7%) rotate(-1deg)'), at(0.38, 'translateY(.4%)'),
          at(0.54, 'translateY(-.7%) rotate(1deg)'), at(0.72, 'translateY(.3%)'), at(1, 'none'),
        ),
      },
    },
    solve: { ms: 500, easing: EASE.OUT, tracks: { shackle: track(at(0, 'none'), at(0.25, 'translateY(.8%)'), at(1, 'translateY(-9.5%)')) } },
  },
  copy: {
    enter: {
      ...ENTER,
      tracks: {
        original: track(
          at(0, 'none'), at(0.1, 'none'), at(0.55, 'translate(-1%,-1%)'), at(0.62, 'translate(-1.6%,-1.2%) rotate(-1.2deg)'), at(0.8, 'none'), at(1, 'none'),
        ),
        page: track(
          at(0, 'translate(5.52%,-33.01%)'), at(0.14, 'translate(3.65%,-21.79%)'), at(0.18, 'translate(3.65%,-21.79%)'),
          at(0.31, 'translate(2.10%,-12.54%)'), at(0.35, 'translate(2.10%,-12.54%)'), at(0.5, 'translate(-.25%,1.49%)', EASE.SNAP),
          at(0.57, 'translate(.55%,-3.30%)'), at(0.64, 'translate(-.25%,1.49%)'), at(0.72, 'translate(.17%,-.99%)'), at(0.8, 'none'), at(1, 'none'),
        ),
        copy: track(
          at(0, 'none'), at(0.48, 'none'), at(0.52, 'translate(.7%,1%) rotate(.9deg)'), at(0.58, 'translate(-.6%,-.3%) rotate(-.9deg)'),
          at(0.65, 'translate(.5%,.7%) rotate(.6deg)'), at(0.73, 'rotate(-.3deg)'), at(0.82, 'none'), at(1, 'none'),
        ),
        cross: track(
          at(0, 'scale(0) rotate(-60deg)'), at(0.62, 'scale(0) rotate(-60deg)', EASE.POP), at(0.8, 'scale(1.17) rotate(7deg)'),
          at(0.91, 'scale(.95) rotate(-2deg)'), at(1, 'none'),
        ),
      },
    },
    try: {
      ms: 900,
      easing: EASE.OUT,
      tracks: {
        page: track(
          at(0, 'none'), at(0.3, 'translate(-.25%,1.49%)', EASE.IN), at(0.48, 'translate(.55%,-3.30%)'), at(0.68, 'translate(-.25%,1.49%)'), at(1, 'none'),
        ),
        copy: track(
          at(0, 'none'), at(0.3, 'translateY(.8%) rotate(.8deg)'), at(0.48, 'translateY(-.4%) rotate(-.7deg)'), at(0.68, 'rotate(.4deg)'), at(1, 'none'),
        ),
        cross: track(at(0, 'none'), at(0.3, 'scale(.93)'), at(0.52, 'scale(1.07)'), at(1, 'none')),
      },
    },
    solve: {
      ms: 380,
      easing: EASE.IN_OUT,
      tracks: {
        cross: { ms: 165, frames: [at(0, 'none', EASE.IN), at(1, `${GONE} rotate(50deg)`)] },
        page: { delay: 120, frames: [at(0, 'none'), at(1, 'translate(-4.76%,28.45%)')] },
      },
    },
  },
  plug: {
    enter: {
      ...ENTER,
      tracks: {
        plug: track(
          at(0, 'translate(9.81%,-9.05%)'), at(0.25, 'translate(9.81%,-9.05%)'), at(0.34, 'translate(9.96%,-9.19%)', EASE.SNAP),
          at(0.64, 'translate(-1.58%,1.46%)'), at(0.83, 'translate(.50%,-.46%)'), at(1, 'none'),
        ),
        socket: track(
          at(0, 'translate(-9.81%,9.05%)'), at(0.25, 'translate(-9.81%,9.05%)'), at(0.34, 'translate(-9.96%,9.19%)', EASE.SNAP),
          at(0.64, 'translate(1.58%,-1.46%)'), at(0.83, 'translate(-.50%,.46%)'), at(1, 'none'),
        ),
        prongs: track(
          at(0, 'translate(19.63%,-18.11%)'), at(0.25, 'translate(19.63%,-18.11%)'), at(0.34, 'translate(19.91%,-18.37%)', EASE.SNAP),
          at(0.64, 'translate(-3.16%,2.91%)'), at(0.83, 'translate(1.00%,-.93%)'), at(1, 'none'),
        ),
      },
    },
    try: {
      ms: 900,
      easing: EASE.IN_OUT,
      tracks: {
        plug: track(at(0, 'none'), at(0.4, 'translate(5.30%,-4.89%)'), at(0.5, 'translate(5.30%,-4.89%)'), at(1, 'none')),
        socket: track(at(0, 'none'), at(0.4, 'translate(-5.30%,4.89%)'), at(0.5, 'translate(-5.30%,4.89%)'), at(1, 'none')),
        prongs: track(at(0, 'none'), at(0.4, 'translate(10.60%,-9.78%)'), at(0.5, 'translate(10.60%,-9.78%)'), at(1, 'none')),
      },
    },
    solve: {
      ms: 500,
      easing: EASE.IN_OUT,
      tracks: {
        plug: track(at(0, 'none'), at(1, 'translate(9.81%,-9.05%)')),
        socket: track(at(0, 'none'), at(1, 'translate(-9.81%,9.05%)')),
        prongs: track(at(0, 'none'), at(1, 'translate(19.63%,-18.11%)')),
      },
    },
  },
  busy: {
    enter: { ...ENTER, tracks: { hourglass: HOURGLASS_ENTER, shadow: HOURGLASS_ENTER } },
    try: { ms: 1150, easing: EASE.IN_OUT, tracks: { hourglass: HOURGLASS_TRY, shadow: HOURGLASS_TRY } },
    solve: {
      ms: 380,
      easing: EASE.IN,
      tracks: {
        hourglass: track({ ...at(0, 'none'), opacity: 1 }, { ...at(1, 'scale(.2) rotate(60deg)'), opacity: 0 }),
        shadow: { ms: 320, frames: [{ ...at(0, 'none'), opacity: 1 }, { ...at(1, 'scale(.2)'), opacity: 0 }] },
      },
    },
  },
  damaged: {
    enter: {
      ...ENTER,
      tracks: {
        top: track(
          at(0, 'translate(1%,5.6%) rotate(-.5deg)'), at(0.28, 'translate(1%,5.6%) rotate(-.5deg)', EASE.SNAP),
          at(0.58, 'translateY(-1.6%) rotate(1.4deg)'), at(0.8, 'translateY(.4%)'), at(1, 'none'),
        ),
        bottom: track(
          at(0, 'translate(1.6%,-3%)'), at(0.28, 'translate(1.6%,-3%)', EASE.SNAP),
          at(0.58, 'translate(-1%,2.4%) rotate(-3deg)'), at(0.8, 'translate(.2%,-.6%) rotate(.8deg)'), at(1, 'none'),
        ),
      },
    },
    try: {
      ms: 950,
      easing: EASE.IN_OUT,
      tracks: {
        top: track(at(0, 'none'), at(0.42, 'translate(.8%,4.4%) rotate(-.4deg)'), at(0.74, 'translateY(-1.2%) rotate(1deg)'), at(1, 'none')),
        bottom: track(at(0, 'none'), at(0.42, 'translate(1.2%,-2.4%)'), at(0.74, 'translate(-.6%,1.6%) rotate(-2deg)'), at(1, 'none')),
      },
    },
    solve: {
      ms: 420,
      easing: EASE.IN_OUT,
      tracks: {
        top: track(at(0, 'none'), at(1, 'translate(1%,5.6%) rotate(-.5deg)')),
        bottom: track(at(0, 'none'), at(1, 'translate(1.6%,-3%)')),
      },
    },
  },
  full: {
    rest: { sheet: { transform: SHEET_REST } },
    enter: {
      ...ENTER,
      tracks: {
        sheet: track(
          { ...at(0, 'translateY(-17%) rotate(-9deg)', EASE.FALL), opacity: 0 }, { offset: 0.07, opacity: 1 }, at(0.3, 'translateY(11%) rotate(0deg)'),
          at(0.38, 'translateY(9%)'), at(0.5, 'translateY(12.5%)', EASE.POP), at(0.72, 'translateY(-6%) rotate(10deg)'),
          at(0.87, 'translateY(1.6%) rotate(5deg)'), { ...at(1, SHEET_REST), opacity: 1 },
        ),
        pocket: track(
          at(0, 'none'), at(0.27, 'none'), at(0.33, 'translateY(1%) scale(1.012,.98)'), at(0.4, 'translateY(.3%)'),
          at(0.5, 'translateY(1.2%) scale(1.015,.976)'), at(0.66, 'translateY(-.6%) scale(.995,1.01)'), at(0.8, 'none'), at(1, 'none'),
        ),
        folder: track(
          at(0, 'none'), at(0.27, 'none'), at(0.33, 'translateY(.8%)'), at(0.42, 'none'),
          at(0.5, 'translateY(.9%)'), at(0.68, 'translateY(-.6%)'), at(0.85, 'none'), at(1, 'none'),
        ),
      },
    },
    try: {
      ms: 1000,
      easing: EASE.OUT,
      tracks: {
        sheet: track(
          at(0, SHEET_REST), at(0.36, 'translateY(11%) rotate(0deg)', EASE.IN), at(0.48, 'translateY(12.4%)'), at(0.74, 'translateY(-4%) rotate(9deg)'), at(1, SHEET_REST),
        ),
        pocket: track(at(0, 'none'), at(0.32, 'none'), at(0.48, 'translateY(1.2%) scale(1.015,.976)'), at(0.66, 'translateY(-.5%)'), at(1, 'none')),
      },
    },
    solve: { ms: 500, easing: EASE.IN_OUT, tracks: { sheet: track(at(0, SHEET_REST), at(1, 'translateY(24%) rotate(0deg)')) } },
  },
  verify: {
    enter: {
      ...ENTER,
      tracks: {
        lens: track(at(0, 'translate(-13%,-8%)'), at(0.28, 'translate(9%,-9%)'), at(0.5, 'translate(7%,7%)'), at(0.68, 'none'), at(1, 'none')),
        cross: track(
          at(0, 'scale(0) rotate(-70deg)'), at(0.62, 'scale(0) rotate(-70deg)', EASE.POP), at(0.8, 'scale(1.16) rotate(7deg)'),
          at(0.9, 'scale(.96) rotate(-2deg)'), at(1, 'none'),
        ),
      },
    },
    try: {
      ms: 1200,
      easing: EASE.OUT,
      tracks: {
        lens: {
          ms: 1050,
          frames: [at(0, 'none', EASE.IN_OUT), at(0.36, 'translate(-9%,-7%)', EASE.IN_OUT), at(0.62, 'translate(5%,-4%)', EASE.IN_OUT), at(1, 'none')],
        },
        cross: track(at(0, 'none'), at(0.16, 'scale(0) rotate(-50deg)'), at(0.72, 'scale(0) rotate(-50deg)'), at(0.88, 'scale(1.14)'), at(1, 'none')),
      },
    },
    solve: {
      ms: 395,
      easing: EASE.IN_OUT,
      tracks: {
        cross: { ms: 195, frames: [at(0, 'none', EASE.IN), at(1, `${GONE} rotate(50deg)`)] },
        lens: { delay: 105, frames: [at(0, 'none'), at(1, 'translate(-6%,-6%)')] },
      },
    },
  },
  profile: {
    enter: {
      ...ENTER,
      tracks: {
        badge: track(
          at(0, 'rotate(-9deg)'), at(0.2, 'rotate(6deg)'), at(0.38, 'rotate(-3deg)'), at(0.52, 'rotate(1deg)'), at(0.68, 'rotate(-1.6deg)'), at(0.85, 'none'), at(1, 'none'),
        ),
        mark: track(at(0, 'scale(0)'), at(0.46, 'scale(0)', EASE.POP), at(0.66, 'scale(1.15)'), at(0.8, 'scale(.95)'), at(0.92, 'none'), at(1, 'none')),
      },
    },
    try: {
      ms: 1000,
      easing: EASE.SOFT,
      tracks: {
        badge: track(at(0, 'none'), at(0.3, 'rotate(-5deg)'), at(0.62, 'rotate(3deg)'), at(1, 'none')),
        mark: { delay: 40, frames: [at(0, 'none'), at(0.3, 'scale(.9)'), at(0.62, 'scale(1.1)'), at(1, 'none')] },
      },
    },
    solve: { ms: 320, easing: EASE.IN, tracks: { mark: track(at(0, 'none'), at(1, GONE)) } },
  },
  server: {
    enter: {
      ...ENTER,
      tracks: {
        drawer: track(
          at(0, 'translate(-5.3%,-2.3%)'), at(0.3, 'translate(-5.3%,-2.3%)', EASE.SNAP), at(0.52, 'none'),
          at(0.66, 'translate(-1.4%,-.6%)'), at(0.82, 'none'), at(1, 'none'),
        ),
      },
    },
    try: {
      ms: 900,
      easing: EASE.IN_OUT,
      tracks: { drawer: track(at(0, 'none'), at(0.42, 'translate(-4%,-1.75%)'), at(0.52, 'translate(-4%,-1.75%)'), at(0.76, 'none'), at(0.86, 'translate(-.6%,-.3%)'), at(1, 'none')) },
    },
    solve: { ms: 420, easing: EASE.IN_OUT, tracks: { drawer: track(at(0, 'none'), at(1, 'translate(-5.3%,-2.3%)')) } },
  },
  cache: {
    enter: {
      ...ENTER,
      tracks: {
        shackle: track(at(0, 'translateY(-5.3%)'), at(0.3, 'translateY(-5.3%)'), at(0.42, 'translateY(-6.1%)', EASE.DROP), at(0.58, 'none'), at(1, 'none')),
        body: track(at(0, 'none'), at(0.57, 'none', 'ease-out'), at(0.66, 'translateY(1%)'), at(0.8, 'translateY(-.35%)'), at(1, 'none')),
      },
    },
    try: {
      ms: 760,
      easing: EASE.OUT,
      tracks: {
        shackle: track(at(0, 'none'), at(0.2, 'translateY(-1.5%)'), at(0.36, 'none'), at(0.54, 'translateY(-1.5%)'), at(0.7, 'none'), at(1, 'none')),
        body: track(
          at(0, 'none'), at(0.2, 'translateY(-.5%) rotate(-1.4deg)'), at(0.38, 'translateY(.25%)'),
          at(0.54, 'translateY(-.5%) rotate(1.4deg)'), at(0.72, 'translateY(.2%)'), at(1, 'none'),
        ),
      },
    },
    solve: { ms: 500, easing: EASE.OUT, tracks: { shackle: track(at(0, 'none'), at(0.25, 'translateY(.45%)'), at(1, 'translateY(-5.3%)')) } },
  },
  megaphone: {
    rest: { near: UNHEARD, far: UNHEARD },
    enter: {
      ...ENTER,
      tracks: {
        horn: track(at(0, HORN_HEARD), at(0.3, HORN_HEARD, EASE.SNAP), at(0.52, 'none'), at(0.62, 'none'), at(0.7, 'translate(.6%,.8%) rotate(.8deg)'), at(0.84, 'none'), at(1, 'none')),
        near: track({ offset: 0, ...HEARD }, { offset: 0.28, ...HEARD, easing: EASE.IN }, { offset: 0.4, ...UNHEARD }, { offset: 1, ...UNHEARD }),
        far: track({ offset: 0, ...HEARD }, { offset: 0.22, ...HEARD, easing: EASE.IN }, { offset: 0.36, ...UNHEARD }, { offset: 1, ...UNHEARD }),
        bar: track({ ...at(0, BAR_AWAY), opacity: 0 }, { ...at(0.44, BAR_AWAY, EASE.SNAP), opacity: 0 }, { offset: 0.52, opacity: 1 }, at(0.66, 'translate(1.4%,1.6%)'), { ...at(0.84, 'none'), opacity: 1 }, at(1, 'none')),
      },
    },
    try: {
      ms: 900,
      easing: EASE.OUT,
      tracks: {
        horn: track(at(0, 'none'), at(0.24, 'rotate(-2deg)'), at(0.46, 'rotate(1.4deg)'), at(0.68, 'rotate(-.6deg)'), at(1, 'none')),
        bar: track(at(0, 'none'), at(0.24, 'translate(-1.6%,-1.8%)'), at(0.46, 'translate(.8%,.9%)'), at(0.7, 'none'), at(1, 'none')),
      },
    },
    solve: {
      ms: 480,
      easing: EASE.IN_OUT,
      tracks: {
        bar: { ms: 240, frames: [{ ...at(0, 'none', EASE.IN), opacity: 1 }, { ...at(1, BAR_AWAY), opacity: 0 }] },
        horn: { delay: 90, ms: 390, frames: [at(0, 'none'), at(1, HORN_HEARD)] },
        near: { delay: 160, ms: 280, frames: [{ offset: 0, ...UNHEARD }, { offset: 1, ...HEARD }] },
        far: { delay: 210, ms: 280, frames: [{ offset: 0, ...UNHEARD }, { offset: 1, ...HEARD }] },
      },
    },
  },
} satisfies Record<string, FigureClips>;

export type FigureName = keyof typeof FIGURE_CLIPS;

/** Every piece moves on arrival, so these are all the pieces a figure can move */
export type FigureMove<Name extends FigureName> = Extract<keyof (typeof FIGURE_CLIPS)[Name]['enter']['tracks'], string>;

export type FigurePose = 'first' | 'rest' | 'solved';

/** Where a piece stands while nothing plays */
export function figurePose(clips: FigureClips, pose: FigurePose, move: string): Pick<FigureFrame, 'transform' | 'opacity'> | undefined {
  const frame = pose === 'first' ? clips.enter.tracks[move]?.frames[0] : pose === 'solved' ? clips.solve.tracks[move]?.frames.at(-1) : undefined;
  if (frame) return { transform: frame.transform, opacity: frame.opacity };
  return clips.rest?.[move];
}

export function clipLength({ ms, delay = 0, tracks }: FigureClip): number {
  return Math.max(...Object.values(tracks).map((part) => (part.ms ?? ms) + (part.delay ?? delay)));
}

interface FlightMove {
  duration: number;
  delay?: number;
  easing: string;
}

/** The picture flies from the screen into the guide and back while the card dissolves around it; the words of the screen are timed in error-screen.css */
export const GUIDE_FLIGHT: Record<'open' | 'close', { picture: FlightMove; card: FlightMove; dim: FlightMove }> = {
  open: {
    picture: { duration: 460, easing: EASE.GLIDE },
    card: { duration: 300, delay: 80, easing: EASE.OUT },
    dim: { duration: 300, easing: 'ease-out' },
  },
  close: {
    picture: { duration: 400, easing: EASE.GLIDE },
    card: { duration: 130, easing: 'ease-out' },
    dim: { duration: 240, easing: 'ease-out' },
  },
};

export const GUIDE_CARD = {
  arriving: { opacity: 0, transform: 'scale(.965)' },
  shown: { opacity: 1, transform: 'none' },
  leaving: { opacity: 0, transform: 'scale(.985)' },
} as const;
