// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { FOLDER_CARDS } from '../../src/config/sceneWindow';
import { cachedWindowHeight, cardPlace, snapPadding } from '../../src/utils/sceneWindow';

test('the window of the cached images is as tall as what it holds', () => {
  strictEqual(cachedWindowHeight([1]), 390);
  strictEqual(cachedWindowHeight([1, 1, 1, 1, 1]), 582);
  strictEqual(cachedWindowHeight([3]), 534);
  strictEqual(cachedWindowHeight([4]), 646);
  strictEqual(cachedWindowHeight([20]), 660);
});

const LIST = { row: 104, gap: 8, top: 14, bottom: 12 };

test('the last stop of a list starts at the top of a row', () => {
  for (const covered of [0, 62]) {
    for (let height = 200; height < 900; height += 7) {
      for (let count = 1; count < 14; count++) {
        const padding = snapPadding(height, count, { ...LIST, covered });
        const end = LIST.top + count * 112 - 8 + padding - height;
        ok(end <= 0 || end % 112 === 0, `${height} ${count} ${covered}: ${end}`);
        ok(padding >= covered + LIST.bottom);
      }
    }
  }
});

test('the cards stay inside the folder and in order, whatever their number', () => {
  for (let count = 1; count <= FOLDER_CARDS.MAX; count++) {
    const places = Array.from({ length: count }, (_, i) => cardPlace(i, count));
    const back = count > FOLDER_CARDS.ONE_ROW_MAX ? Math.floor(count / 2) : 0;
    for (const { x, width, logo } of places) {
      ok(x >= 36 && x + width <= 162, `${count}: ${x} ${width}`);
      ok(logo >= FOLDER_CARDS.LOGO.MIN);
    }
    for (const row of [places.slice(0, back), places.slice(back)]) {
      row.slice(1).forEach(({ x, y }, i) => ok(x > row[i].x && y > 0));
    }
  }
  strictEqual(cardPlace(0, 1).rotation, FOLDER_CARDS.LEAN_DEG);
});
