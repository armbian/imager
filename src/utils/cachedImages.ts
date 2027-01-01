// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { CACHE, UI } from '../config';
import { getKernelType, IMAGE_BAND, KERNEL_BADGES } from '../config/badges';
import { getAppInfo, getOsInfo } from '../config/os-info';
import type { CachedImageInfo } from '../types';
import type { Translate } from '../types/i18n';
import { appBlock, distroBlock } from './distroTheme';
import { formatBytes, isCompressedImage, localImageLabel, parseArmbianFilename, splitArmbianVersion } from './index';

export interface CachedImageFacts {
  title: string;
  /** The operating system, and the build of a trunk version: two images can differ only by that */
  system: string;
  kernel: string | null;
  band: string | null;
  /** The words the logo is found with: the release of the system, and what the image adds to it */
  release: string;
  extras: string;
  /** The colours behind the logo */
  block: string;
}

const KERNEL_VERSION = /^\d+(?:\.\d+)*(?:-rc\d+)?/;
/** Twin of UFS_MARKERS in src-tauri/src/qdl/mod.rs */
const UFS_MARK = /[-_]ufs(?=[_.-]|$)/i;

/** An archive holds the partitions of a Qualcomm board, and the app writes it to the eMMC */
function bandOf(filename: string): string | null {
  const name = isCompressedImage(filename) ? filename.slice(0, filename.lastIndexOf('.')) : filename;
  if (/\.iso$/i.test(name)) return IMAGE_BAND.ISO;
  if (/\.tar$/i.test(name)) return IMAGE_BAND.EMMC;
  return UFS_MARK.test(name) ? IMAGE_BAND.UFS : null;
}

/** All that the name of a cached file says. A name that is not of Armbian stays as it is */
export function readCachedImage(filename: string, t: Translate): CachedImageFacts {
  const band = bandOf(filename);
  const parsed = parseArmbianFilename(filename);
  if (!parsed?.version) return { title: filename, system: '', kernel: null, band, release: '', extras: '', block: distroBlock('') };

  const { base, build } = splitArmbianVersion(parsed.version);
  const system = getOsInfo(parsed.distro ?? '')?.name ?? parsed.distro ?? '';
  const branch = getKernelType(parsed.branch ?? '');
  const extras = `${parsed.kernel}_${parsed.desktop}`;
  const app = getAppInfo(extras);
  const kernel = [branch ? KERNEL_BADGES[branch].label : parsed.branch, parsed.kernel?.match(KERNEL_VERSION)?.[0]];
  return {
    title: `Armbian ${base} ${localImageLabel(parsed, t)}`,
    system: [system, build].filter(Boolean).join(UI.SUMMARY_SEPARATOR),
    kernel: kernel.filter(Boolean).join(' ') || null,
    band,
    release: parsed.distro ?? '',
    extras,
    block: app ? appBlock(app.badgeColor) : distroBlock(system),
  };
}

export interface CachedBoard {
  /** Null for the files whose name does not say a board */
  slug: string | null;
  name: string | null;
  images: CachedImageInfo[];
  size: number;
}

export const totalSize = (images: readonly CachedImageInfo[]): number => images.reduce((sum, { size }) => sum + size, 0);

/** The boards in the order of the cache, each with its images */
export function groupByBoard(images: readonly CachedImageInfo[]): CachedBoard[] {
  const groups = new Map<string | null, CachedImageInfo[]>();
  for (const image of images) groups.set(image.board_slug, [...(groups.get(image.board_slug) ?? []), image]);
  return [...groups].map(([slug, own]) => ({ slug, name: own[0].board_name, images: own, size: totalSize(own) }));
}

/** Widths of two parts of the cache in percent of its limit: a part that is not empty stays visible, and both stay inside */
export function usageShares(limit: number, main: number, rest: number): [number, number] {
  if (limit <= 0) return [0, 0];
  const share = (bytes: number) => (bytes > 0 ? Math.max((bytes / limit) * 100, UI.STORAGE_BAR_MIN_PERCENT) : 0);
  const restShare = Math.min(share(rest), 100);
  return [Math.min(share(main), 100 - restShare), restShare];
}

/** The limit of the cache as the settings write it */
export function cacheLimitLabel(limit: number): string {
  return CACHE.SIZE_OPTIONS.find(({ value }) => value === limit)?.label ?? formatBytes(limit);
}
