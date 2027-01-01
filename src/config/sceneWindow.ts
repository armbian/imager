// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

/** On the root while one is open, read by styles/components.css */
export const SCENE_WINDOW_CLASS = 'has-scene-window';

/** What stands around the two lists of the cached images: the figure, the title and the use of the cache; the card of the board */
export const CACHED_WINDOW = {
  AROUND_TABS: 342,
  AROUND_ROWS: 198,
  MOST_ROWS: 4,
  /** Enough of the next row to see that the list goes on */
  NEXT_ROW: 14,
} as const;

/** One tab of the side list; its height is in styles/scene-window.css */
export const SIDE_TAB = { HEIGHT: 48, ROOM_FOR_CORNER: 16 } as const;

/** The list of cached images; twins of the sizes in styles/cached-images.css */
export const CACHED_ROWS = {
  ROW: 104,
  GAP: 8,
  TOP: 14,
  BOTTOM: 12,
  /** What the bar of a deletion covers */
  BAR: 62,
  ENTER_STEP_MS: 50,
  /** The logo behind the logo of a row */
  LOGO_SIZE: 38,
} as const;

/** The little cards that stand in the folder, in px of a figure of 192 by 192 */
export const FOLDER_CARDS = {
  MAX: 12,
  /** More than these stand in two rows */
  ONE_ROW_MAX: 4,
  CENTER_X: 99,
  ROW_WIDTH: 114,
  MAX_STEP: 23,
  /** A card is narrower when its row holds more */
  WIDTHS: [
    { cards: 3, width: 52 },
    { cards: 4, width: 46 },
  ],
  NARROW_WIDTH: 42,
  Y: { ONE_ROW: 25, FRONT: 37, BACK: 13 },
  BACK_SHIFT_X: -3,
  /** The cards at the sides of a row stand lower than the ones in the middle */
  ARCH: { FEW: 2, MANY: 4 },
  FAN_DEG: 7,
  LEAN_DEG: -1,
  LOGO: { MIN: 9, ONE_ROW: 17, TWO_ROWS: 15, MARGIN: 5 },
  /** Twin of the fall in styles/cached-images.css */
  SINK_MS: 240,
  RISE_STEP_MS: { FEW: 55, MANY: 32 },
} as const;
