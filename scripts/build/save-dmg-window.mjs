#!/usr/bin/env node
// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Saves the window of the .dmg in src-tauri/dmg-window.DS_Store: size, background, place of the icons.
// Usage: node scripts/build/save-dmg-window.mjs, on a Mac, after a change to bundle.macOS.dmg in tauri.conf.json. The Finder opens it for a moment.

import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const TAURI = fileURLToPath(new URL('../../src-tauri/', import.meta.url));
const SAVED = path.join(TAURI, 'dmg-window.DS_Store');

const ICON_SIZE = 128;
const TEXT_SIZE = 16;
// The Finder counts from the bottom left: near the middle of a laptop's screen, and whole on one 1024 points wide.
const WINDOW_LEFT = 360;
const WINDOW_BOTTOM = 340;
const MEMORY_BLOCKS = 65536; // of 512 bytes

// The format, as far as it is known: https://metacpan.org/dist/Mac-Finder-DSStore/view/DSStoreFormat.pod
const FILE_HEADER = 36;
const ADDRESSES = 256;
const FREE_LISTS = 32;
const PAGE_HEADER = 8;
const BOOKMARK = 'pBBk';

function partsOf(store) {
  const tables = store.readUInt32BE(8) + 4;
  const blockAt = (number) => (store.readUInt32BE(tables + 8 + 4 * number) & ~31) + 4;
  // It has one entry: how many there are, the length of the name, DSDB, the number of the block
  const directory = tables + 8 + 4 * ADDRESSES;
  const index = blockAt(store.readUInt32BE(directory + 9));
  if (store.readUInt32BE(index + 4) !== 0) throw new Error('The Finder wrote more than one page');
  let tablesEnd = directory + 13;
  for (let list = 0; list < FREE_LISTS; list += 1) tablesEnd += 4 + 4 * store.readUInt32BE(tablesEnd);
  return { tables, tablesEnd, index, page: blockAt(store.readUInt32BE(index)) };
}

export function recordsOf(store) {
  const { index, page } = partsOf(store);
  const records = [];
  let at = page + PAGE_HEADER;
  while (records.length < store.readUInt32BE(index + 8)) {
    const start = at;
    at += 4 + 2 * store.readUInt32BE(at);
    const name = Buffer.from(store.subarray(start + 4, at)).swap16().toString('utf16le');
    const [what, kind] = [store.toString('latin1', at, at + 4), store.toString('latin1', at + 4, at + 8)];
    if (kind !== 'blob' && kind !== 'long') throw new Error(`The Finder wrote a ${what} of an unknown kind, ${kind}`);
    const dataAt = at + (kind === 'blob' ? 12 : 8);
    at = dataAt + (kind === 'blob' ? store.readUInt32BE(at + 8) : 4);
    records.push({ name, what, data: store.subarray(dataAt, at), whole: store.subarray(start, at) });
  }
  return records;
}

// The alias is enough to find the background. The bookmark beside it names the disk of this Mac, and unused room can hold anything.
export function withoutTraces(store) {
  const { tables, tablesEnd, index, page } = partsOf(store);
  const kept = recordsOf(store).filter(({ what }) => what !== BOOKMARK);
  const clean = Buffer.alloc(store.length);
  for (const [start, end] of [[0, FILE_HEADER], [tables, tablesEnd], [index, index + 20]]) store.copy(clean, start, start, end);
  clean.writeUInt32BE(kept.length, index + 8);
  clean.writeUInt32BE(kept.length, page + 4);
  let at = page + PAGE_HEADER;
  for (const { whole } of kept) at += whole.copy(clean, at);
  return clean;
}

const run = (command, args, input) => execFileSync(command, args, { encoding: 'utf8', input, stdio: 'pipe' }).trim();

function layOut({ productName, bundle }) {
  const { background, windowSize, appPosition, applicationFolderPosition } = bundle.macOS.dmg;
  const volume = `/Volumes/${productName}`;
  if (existsSync(volume)) throw new Error(`${volume} is open, eject it first`);
  // On a disk image the alias would also hold the path of the image.
  const disk = run('hdiutil', ['attach', '-nomount', `ram://${MEMORY_BLOCKS}`]);
  try {
    run('diskutil', ['erasevolume', 'HFS+', productName, disk]);
    mkdirSync(path.join(volume, `${productName}.app`));
    mkdirSync(path.join(volume, '.background'));
    copyFileSync(path.join(TAURI, background), path.join(volume, '.background', path.basename(background)));
    symlinkSync('/Applications', path.join(volume, 'Applications'));
    const screen = Number(run('osascript', ['-l', 'JavaScript', '-e', 'ObjC.import("AppKit"); $.NSScreen.screens.js[0].frame.size.height']));
    const top = screen - WINDOW_BOTTOM - windowSize.height;
    run('osascript', ['-'], `
      tell application "Finder" to tell disk "${productName}"
        open
        tell container window
          set current view to icon view
          set toolbar visible to false
          set statusbar visible to false
          set bounds to {${WINDOW_LEFT}, ${top}, ${WINDOW_LEFT + windowSize.width}, ${top + windowSize.height}}
        end tell
        set options to icon view options of container window
        set arrangement of options to not arranged
        set icon size of options to ${ICON_SIZE}
        set text size of options to ${TEXT_SIZE}
        set background picture of options to file ".background:${path.basename(background)}"
        set position of item "${productName}.app" to {${appPosition.x}, ${appPosition.y}}
        set position of item "Applications" to {${applicationFolderPosition.x}, ${applicationFolderPosition.y}}
        close
      end tell`);
    // The Finder writes all of it only when the disk goes away.
    run('diskutil', ['unmount', disk]);
    run('diskutil', ['mount', 'readOnly', disk]);
    return readFileSync(path.join(volume, '.DS_Store'));
  } finally {
    run('hdiutil', ['detach', disk, '-force']);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  writeFileSync(SAVED, withoutTraces(layOut(JSON.parse(readFileSync(path.join(TAURI, 'tauri.conf.json'), 'utf8')))));
  console.log(`Saved in ${SAVED}`);
}
