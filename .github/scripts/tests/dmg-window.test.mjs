// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// The window is saved in a file, so after a change to tauri.conf.json run node scripts/build/save-dmg-window.mjs on a Mac.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { recordsOf, withoutTraces } from '../../../scripts/build/save-dmg-window.mjs';

const read = (file) => readFileSync(new URL(`../../../src-tauri/${file}`, import.meta.url));
const { productName, bundle } = JSON.parse(read('tauri.conf.json'));
const { background, windowSize, appPosition, applicationFolderPosition } = bundle.macOS.dmg;
const saved = read('dmg-window.DS_Store');
const dataOf = (what) => recordsOf(saved).find((record) => record.what === what).data;

test('the saved window is the one of tauri.conf.json', () => {
  const icons = recordsOf(saved).filter(({ what }) => what === 'Iloc');
  const places = icons.map(({ name, data }) => [name, { x: data.readUInt32BE(0), y: data.readUInt32BE(4) }]);
  assert.deepEqual(Object.fromEntries(places), { [`${productName}.app`]: appPosition, Applications: applicationFolderPosition });
  assert.ok(dataOf('bwsp').includes(`}, {${windowSize.width}, ${windowSize.height}}}`), 'another size');
  assert.ok(dataOf('icvp').includes(`/.background/${path.basename(background)}\0`), 'another background');
});

test('the saved window holds nothing of the Mac it was made on', () => {
  assert.deepEqual(withoutTraces(saved), saved);
  // The name of the disk closes the alias. Made on a disk image, the path of the image would come after it.
  const disk = Buffer.from(`/Volumes/${productName}`);
  const end = Buffer.concat([disk, Buffer.alloc(disk.length % 2), Buffer.from('ffff0000', 'hex')]);
  assert.ok(dataOf('icvp').includes(end));
});

test('the background is drawn at half its size, so it is sharp on a Retina screen', () => {
  const PIXELS_PER_METER_AT_144_DPI = 5669;
  const size = Buffer.alloc(9, 1);
  size.writeUInt32BE(PIXELS_PER_METER_AT_144_DPI, 0);
  size.writeUInt32BE(PIXELS_PER_METER_AT_144_DPI, 4);
  assert.ok(read(background).includes(Buffer.concat([Buffer.from('pHYs'), size])));
});
