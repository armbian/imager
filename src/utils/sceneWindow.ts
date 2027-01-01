// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { CACHED_ROWS, CACHED_WINDOW, FOLDER_CARDS, SIDE_TAB } from '../config/sceneWindow';

/** The height the cached images need: every board in the side list, and the images of the fullest one up to a few */
export function cachedWindowHeight(imagesOfBoards: number[]): number {
  const { AROUND_TABS, AROUND_ROWS, MOST_ROWS, NEXT_ROW } = CACHED_WINDOW;
  const most = Math.max(1, ...imagesOfBoards);
  const list = Math.min(MOST_ROWS, most) * (CACHED_ROWS.ROW + CACHED_ROWS.GAP) + (most > MOST_ROWS ? NEXT_ROW : 0);
  return Math.max(AROUND_TABS + imagesOfBoards.length * SIDE_TAB.HEIGHT, AROUND_ROWS + list);
}

export interface SnapList {
  row: number;
  gap: number;
  top: number;
  bottom: number;
  /** Height at the end of the list that something else covers */
  covered?: number;
}

/** The padding under a list that scrolls by whole rows: with it the last stop too starts at the top of a row */
export function snapPadding(height: number, count: number, { row, gap, top, bottom, covered = 0 }: SnapList): number {
  const step = row + gap;
  const room = height - top + gap;
  const whole = Math.max(1, Math.floor((room - covered - bottom) / step));
  return count > whole ? Math.max(bottom + covered, room - step * whole) : bottom + covered;
}

export interface CardPlace {
  x: number;
  y: number;
  width: number;
  rotation: number;
  logo: number;
}

/** Where a card stands in the folder: a fan in one row, or a lower back row and a front one */
export function cardPlace(index: number, count: number): CardPlace {
  const { WIDTHS, NARROW_WIDTH, ROW_WIDTH, MAX_STEP, CENTER_X, BACK_SHIFT_X, Y, ARCH, FAN_DEG, LEAN_DEG, LOGO } = FOLDER_CARDS;
  const isTwoRows = count > FOLDER_CARDS.ONE_ROW_MAX;
  const inBack = isTwoRows ? Math.floor(count / 2) : 0;
  const isFront = index >= inBack;
  const inFront = count - inBack;
  const inRow = isFront ? inFront : inBack;
  const place = isFront ? index - inBack : index;

  // Both rows take the measure of the fuller one, which is the front
  const width = WIDTHS.find(({ cards }) => inFront <= cards)?.width ?? NARROW_WIDTH;
  const step = inFront < 2 ? 0 : Math.min(MAX_STEP, (ROW_WIDTH - width) / (inFront - 1));
  const lean = inRow < 2 ? 0 : (place / (inRow - 1)) * 2 - 1;
  const rowY = isTwoRows ? (isFront ? Y.FRONT : Y.BACK) : Y.ONE_ROW;
  return {
    x: CENTER_X - (width + step * (inRow - 1)) / 2 + place * step + (isFront ? 0 : BACK_SHIFT_X),
    y: rowY + Math.abs(lean) * (inRow > 2 ? ARCH.MANY : ARCH.FEW),
    width,
    rotation: lean * FAN_DEG + LEAN_DEG,
    logo: Math.min(isTwoRows ? LOGO.TWO_ROWS : LOGO.ONE_ROW, Math.max(LOGO.MIN, step ? step - LOGO.MARGIN : LOGO.ONE_ROW)),
  };
}
