// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { groupByBoard, readCachedImage, usageShares } from '../../src/utils/cachedImages';

const t = (key: string) => key;
const read = (filename: string) => {
  const { title, system, kernel, band } = readCachedImage(filename, t);
  return [title, system, kernel, band];
};

test('a file name says the image, the system, the kernel and where it goes', () => {
  deepStrictEqual(read('Armbian_26.11.11_Radxa-rock-4d_resolute_vendor_6.1.172_gnome_desktop.img.xz'), ['Armbian 26.11.11 GNOME', 'Ubuntu 26.04', 'Vendor 6.1.172', null]);
  deepStrictEqual(read('Armbian_26.11.11_Uefi-x86_trixie_current_7.3.11_minimal.iso'), ['Armbian 26.11.11 select:image.kind.barebone', 'Debian 13', 'Current 7.3.11', 'ISO']);
  strictEqual(read('Armbian_27.2.0-trunk.6_Uefi-x86_resolute_cloud_7.3.11_minimal.iso')[1], 'Ubuntu 26.04 · trunk.6');
});

test('a UFS image is known wherever its name says so, and an archive goes to the eMMC', () => {
  deepStrictEqual(read('Armbian_26.11.11_Radxa-rock-4d_resolute_edge_7.4.0-ufs_minimal.img.xz').slice(2), ['Edge 7.4.0', 'UFS']);
  deepStrictEqual(read('Armbian_26.11.11_Radxa-rock-4d_resolute_edge_7.4.0_cinnamon-ufs_desktop.img.xz'), ['Armbian 26.11.11 Cinnamon', 'Ubuntu 26.04', 'Edge 7.4.0', 'UFS']);
  strictEqual(read('Armbian_26.11.11_Radxa-rock-4d_resolute_edge_7.4.0_ufs.img.xz').at(-1), 'UFS');
  strictEqual(read('Armbian_26.11.11_Arduino-uno-q_resolute_current_7.3.11_gnome_desktop.tar.xz')[3], 'eMMC');
});

test('an app gives the image its name and its colour', () => {
  const plain = readCachedImage('Armbian_26.11.10_Radxa-rock-4d_trixie_vendor_6.1.172_minimal.img.xz', t);
  const app = readCachedImage('Armbian_26.11.10_Radxa-rock-4d_trixie_vendor_6.1.172-homeassistant.img.xz', t);
  strictEqual(app.title, 'Armbian 26.11.10 Home Assistant');
  strictEqual(app.kernel, 'Vendor 6.1.172');
  ok(app.block !== plain.block);
});

test('a file of somebody else keeps its name', () => {
  deepStrictEqual(read('my-image.img.xz'), ['my-image.img.xz', '', null, null]);
});

test('the images are put together by board, with their size', () => {
  const image = (filename: string, board_slug: string | null, size: number) => ({ filename, path: filename, size, last_used: 0, board_slug, board_name: board_slug });
  const boards = groupByBoard([image('a', 'one', 3), image('b', 'two', 5), image('c', 'one', 4), image('d', null, 1)]);
  deepStrictEqual(boards.map(({ slug, size, images }) => [slug, size, images.length]), [['one', 7, 2], ['two', 5, 1], [null, 1, 1]]);
});

test('the parts of the bar show when they are small and never overflow', () => {
  deepStrictEqual(usageShares(100, 0, 0), [0, 0]);
  deepStrictEqual(usageShares(100, 1, 40), [4, 40]);
  deepStrictEqual(usageShares(100, 90, 90), [10, 90]);
  deepStrictEqual(usageShares(0, 5, 5), [0, 0]);
});
