// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { BlockDevice, BoardInfo, ImageInfo, Manufacturer } from '../../src/types';
import { selectionSteps, stepToReopen, type Selection } from '../../src/utils/selectionSteps';

const manufacturer = { id: 'radxa' } as Manufacturer;
const board = { slug: 'rock-5b' } as BoardInfo;
const unknownBoard = { slug: 'custom' } as BoardInfo;
const image = { is_custom: false } as ImageInfo;
const file = { is_custom: true } as ImageInfo;
const device = { path: '/dev/disk4' } as BlockDevice;

const rows: [string, Selection, string][] = [
  ['nothing chosen', {}, 'manufacturer active, board locked, image locked, device locked'],
  ['a manufacturer', { manufacturer }, 'manufacturer done, board active, image locked, device locked'],
  ['a board', { manufacturer, board }, 'manufacturer done, board done, image active, device locked'],
  ['an image', { manufacturer, board, image }, 'manufacturer done, board done, image done, device active'],
  ['everything', { manufacturer, board, image, device }, 'manufacturer done, board done, image done, device done'],
  ['a file of a known board', { manufacturer, board, image: file }, 'manufacturer readonly, board readonly, image readonly, device active'],
  ['a file of a known board and a device', { manufacturer, board, image: file, device }, 'manufacturer readonly, board readonly, image readonly, device done'],
  ['a file of no known board', { manufacturer, board: unknownBoard, image: file }, 'image readonly, device active'],
  ['a file of no known board and a device', { manufacturer, board: unknownBoard, image: file, device }, 'image readonly, device done'],
];

for (const [name, selection, expected] of rows) {
  test(`the steps with ${name}`, () => strictEqual(selectionSteps(selection).map(({ key, state }) => `${key} ${state}`).join(', '), expected));
}

test('going back to a board known only from its file starts over, because no list holds it', () => {
  for (const vendor of ['custom', 'cached', 'detected']) {
    for (const step of ['manufacturer', 'board', 'image'] as const) {
      strictEqual(stepToReopen(step, { ...board, vendor }), 'manufacturer', `${vendor}, ${step}`);
    }
    strictEqual(stepToReopen('device', { ...board, vendor }), 'device', vendor);
  }
});

test('going back to any step of a board of the catalog opens that step', () => {
  for (const step of ['manufacturer', 'board', 'image', 'device'] as const) {
    strictEqual(stepToReopen(step, { ...board, vendor: 'radxa' }), step);
  }
});
