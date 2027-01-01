// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { IMAGE_BAND } from '../config/badges';
import type { DeviceType } from '../config/constants';
import { getMonoLogo } from '../config/mono-logos';
import { getAppInfo, getOsName } from '../config/os-info';
import { isEdlImage, isUfsImage, type BlockDevice, type ImageInfo } from '../types';
import type { Translate } from '../types/i18n';
import { getDeviceType } from './deviceUtils';
import { distroAccent } from './distroTheme';
import { formatBytes, formatImageIdentity, trustedArmbianName } from './index';

/** Twin of EMMC_BUS in src-tauri/src/devices/windows/mod.rs. Linux and macOS call an eMMC an SD card */
const EMMC_BUS = 'MMC';

export interface ImageBadge {
  text: string;
  size: string | null;
  /** What the pointer shows */
  full: string;
  logo: string | null;
  /** The colour the logo is painted with */
  tint: string;
}

export type TargetIcon = DeviceType | 'emmc';

export interface TargetBadge {
  text: string;
  detail: string | null;
  /** What the pointer shows */
  full: string;
  icon: TargetIcon;
}

const markOf = (release: string, app: string) => ({
  logo: getMonoLogo(release, app),
  tint: getAppInfo(app)?.badgeColor ?? distroAccent(getOsName(release)),
});

/** "Custom image" belongs to this badge and not to formatImageIdentity: the confirmation must show the name of the file */
export function imageBadge(image: ImageInfo, t: Translate): ImageBadge {
  const { title } = formatImageIdentity(image, t);
  const app = image.preinstalled_application;
  if (!image.is_custom) return { text: title, size: null, full: title, ...markOf(image.distro_release, app) };

  // For a local image this is the name of its file
  const full = image.distro_release;
  const parsed = trustedArmbianName(full);
  // Builds by others write the chip before the system
  const release = [parsed?.distro, parsed?.branch].find((field) => field && getMonoLogo(field)) ?? '';
  return {
    text: parsed ? title : t('select:customImage.label'),
    size: parsed ? null : formatBytes(image.file_size),
    full,
    ...markOf(release, app),
  };
}

export function targetBadge(device: BlockDevice, image: ImageInfo, t: Translate): TargetBadge {
  const full = device.model || device.name;
  if (isEdlImage(image)) {
    return { text: isUfsImage(image) ? IMAGE_BAND.UFS : IMAGE_BAND.EMMC, detail: t('flash:target.overUsb'), full, icon: 'usb' };
  }

  const detail = device.size_formatted || null;
  // Not a kind of getDeviceType: the cards of the picker would change with it
  if (device.bus_type === EMMC_BUS) return { text: IMAGE_BAND.EMMC, detail, full, icon: 'emmc' };

  // A system disk gets here only once unlocked, so it shows what it is
  const icon = getDeviceType({ ...device, is_system: false });
  return { text: icon === 'hdd' ? t('flash:target.disk') : t(`select:storage.kind.${icon}`), detail, full, icon };
}
