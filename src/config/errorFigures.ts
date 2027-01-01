// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// The clay figures of the error screen, piece by piece from back to front. How they move is in errorMotion.ts

import type { FigureMove, FigureName } from './errorMotion';
import busyHourglass from '../assets/errors/busy/hourglass.webp';
import busyHourglassShadow from '../assets/errors/busy/hourglass-shadow.webp';
import busyWindow from '../assets/errors/busy/window.webp';
import copyBack from '../assets/errors/copy/copy-back.webp';
import copyFrame from '../assets/errors/copy/copy-frame.webp';
import copyInner from '../assets/errors/copy/copy-inner.webp';
import copyShadow from '../assets/errors/copy/copy-shadow.webp';
import copyCross from '../assets/errors/copy/cross.webp';
import copyCrossShadow from '../assets/errors/copy/cross-shadow.webp';
import copyMaskCopy from '../assets/errors/copy/mask-copy.webp';
import copyMaskWindow from '../assets/errors/copy/mask-window.webp';
import copyOriginal from '../assets/errors/copy/original.webp';
import copyPage from '../assets/errors/copy/page.webp';
import copyPageShadow from '../assets/errors/copy/page-shadow.webp';
import damagedBottom from '../assets/errors/damaged/bottom.webp';
import damagedTop from '../assets/errors/damaged/top.webp';
import fullFolderBack from '../assets/errors/full/folder-back.webp';
import fullPocket from '../assets/errors/full/pocket.webp';
import fullPocketShadow from '../assets/errors/full/pocket-shadow.webp';
import fullSheet from '../assets/errors/full/sheet.webp';
import fullSheetShadow from '../assets/errors/full/sheet-shadow.webp';
import fullStack from '../assets/errors/full/stack.webp';
import lockBody from '../assets/errors/lock/body.webp';
import lockMaskShackle from '../assets/errors/lock/mask-shackle.webp';
import lockShackle from '../assets/errors/lock/shackle.webp';
import plugMaskHoles from '../assets/errors/plug/mask-holes.webp';
import plugPlug from '../assets/errors/plug/plug.webp';
import plugProngs from '../assets/errors/plug/prongs.webp';
import plugSocket from '../assets/errors/plug/socket.webp';
import profileBadge from '../assets/errors/profile/badge.webp';
import profileMark from '../assets/errors/profile/mark.webp';
import profileMarkShadow from '../assets/errors/profile/mark-shadow.webp';
import verifyCross from '../assets/errors/verify/cross.webp';
import verifyCrossShadow from '../assets/errors/verify/cross-shadow.webp';
import verifyLens from '../assets/errors/verify/lens.webp';
import cacheBody from '../assets/errors/cache/body.webp';
import cacheFolder from '../assets/errors/cache/folder.webp';
import cacheMaskShackle from '../assets/errors/cache/mask-shackle.webp';
import cacheShackle from '../assets/errors/cache/shackle.webp';
import megaphoneBar from '../assets/errors/megaphone/bar.webp';
import megaphoneBarShadow from '../assets/errors/megaphone/bar-shadow.webp';
import megaphoneHorn from '../assets/errors/megaphone/horn.webp';
import megaphoneWaveFar from '../assets/errors/megaphone/wave-far.webp';
import megaphoneWaveNear from '../assets/errors/megaphone/wave-near.webp';
import serverBack from '../assets/errors/server/back.webp';
import serverDrawer from '../assets/errors/server/drawer.webp';
import serverFront from '../assets/errors/server/front.webp';

/** A picture, or a group of them. All of them fill the same square */
export interface FigurePiece<Move extends string = string> {
  src?: string;
  /** The group shows only through this picture, which stays still while what is inside moves */
  mask?: string;
  move?: Move;
  origin?: string;
  pieces?: readonly FigurePiece<Move>[];
}

const HOURGLASS_ORIGIN = '67.15% 68.89%';
const COPY_CROSS_ORIGIN = '84.92% 84.58%';
const SHEET_ORIGIN = '55.9% 50%';
const VERIFY_CROSS_ORIGIN = '43.4% 41.67%';
const MARK_ORIGIN = '75.7% 70.1%';
const CACHE_LOCK_ORIGIN = '69.7% 69%';
const WAVE_ORIGIN = '54% 41%';

export const ERROR_FIGURES: { [Name in FigureName]: readonly FigurePiece<FigureMove<Name>>[] } = {
  lock: [{ move: 'body', pieces: [{ src: lockBody }, { mask: lockMaskShackle, pieces: [{ src: lockShackle, move: 'shackle' }] }] }],
  copy: [
    { move: 'original', pieces: [{ src: copyOriginal }, { mask: copyOriginal, pieces: [{ src: copyShadow }] }] },
    {
      move: 'copy',
      origin: '60.04% 57.23%',
      pieces: [
        { src: copyBack },
        { mask: copyMaskWindow, pieces: [{ src: copyPageShadow, move: 'page' }, { src: copyPage, move: 'page' }] },
        { src: copyInner },
        { src: copyFrame },
        { mask: copyMaskCopy, pieces: [{ src: copyCrossShadow, move: 'cross', origin: COPY_CROSS_ORIGIN }] },
        { src: copyCross, move: 'cross', origin: COPY_CROSS_ORIGIN },
      ],
    },
  ],
  plug: [
    { move: 'socket', pieces: [{ src: plugSocket }, { mask: plugMaskHoles, pieces: [{ src: plugProngs, move: 'prongs' }] }] },
    { src: plugPlug, move: 'plug' },
  ],
  busy: [
    { src: busyWindow },
    { mask: busyWindow, pieces: [{ src: busyHourglassShadow, move: 'shadow', origin: HOURGLASS_ORIGIN }] },
    { src: busyHourglass, move: 'hourglass', origin: HOURGLASS_ORIGIN },
  ],
  damaged: [
    { src: damagedBottom, move: 'bottom' },
    { src: damagedTop, move: 'top' },
  ],
  full: [
    {
      move: 'folder',
      pieces: [
        { src: fullFolderBack },
        { src: fullStack },
        { mask: fullStack, pieces: [{ src: fullSheetShadow, move: 'sheet', origin: SHEET_ORIGIN }] },
        { src: fullSheet, move: 'sheet', origin: SHEET_ORIGIN },
        { mask: fullStack, pieces: [{ src: fullPocketShadow }] },
        { src: fullPocket, move: 'pocket' },
      ],
    },
  ],
  verify: [
    {
      move: 'lens',
      pieces: [
        { src: verifyLens },
        { src: verifyCrossShadow, move: 'cross', origin: VERIFY_CROSS_ORIGIN },
        { src: verifyCross, move: 'cross', origin: VERIFY_CROSS_ORIGIN },
      ],
    },
  ],
  profile: [
    {
      move: 'badge',
      origin: '50.6% 21.5%',
      pieces: [
        { src: profileBadge },
        { mask: profileBadge, pieces: [{ src: profileMarkShadow, move: 'mark', origin: MARK_ORIGIN }] },
        { src: profileMark, move: 'mark', origin: MARK_ORIGIN },
      ],
    },
  ],
  server: [{ src: serverBack }, { src: serverDrawer, move: 'drawer' }, { src: serverFront }],
  cache: [
    { src: cacheFolder },
    {
      move: 'body',
      origin: CACHE_LOCK_ORIGIN,
      pieces: [{ src: cacheBody }, { mask: cacheMaskShackle, pieces: [{ src: cacheShackle, move: 'shackle' }] }],
    },
  ],
  megaphone: [
    { src: megaphoneWaveNear, move: 'near', origin: WAVE_ORIGIN },
    { src: megaphoneWaveFar, move: 'far', origin: WAVE_ORIGIN },
    {
      move: 'horn',
      pieces: [{ src: megaphoneHorn }, { mask: megaphoneHorn, pieces: [{ src: megaphoneBarShadow, move: 'bar' }] }],
    },
    { src: megaphoneBar, move: 'bar' },
  ],
};

export function masksOf(pieces: readonly FigurePiece[]): string[] {
  return pieces.flatMap(({ mask, pieces: inside = [] }) => [...(mask ? [mask] : []), ...masksOf(inside)]);
}
