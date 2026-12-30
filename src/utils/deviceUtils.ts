// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import type { BlockDevice, QdlDevice } from '../types';
import type { DeviceType } from '../config/constants';

export function devicesChanged(prev: BlockDevice[] | null, next: BlockDevice[]): boolean {
  if (!prev || prev.length !== next.length) return true;
  const prevByPath = new Map(prev.map((device) => [device.path, device]));
  return next.some((device) => {
    const previous = prevByPath.get(device.path);
    return !previous || previous.size !== device.size || previous.model !== device.model ||
      Boolean(previous.is_read_only) !== Boolean(device.is_read_only) ||
      (previous.obstacle ?? null) !== (device.obstacle ?? null) ||
      previous.is_system !== device.is_system;
  });
}

export async function getDeviceSelectionError(
  selected: BlockDevice,
  current: BlockDevice | undefined,
  getAllowSystemDevices: () => Promise<boolean>,
  edl: boolean,
) {
  if (!current || current.path !== selected.path) {
    return edl ? 'error.qdlDeviceNotFound' : 'error.deviceNotFound';
  }
  if (current.obstacle === 'driver') return 'error.qdlDriverMissing';
  if (current.obstacle) return 'error.qdlPermissionDenied';
  if (current.size !== selected.size || current.model !== selected.model) return 'error.deviceChanged';
  if (current.is_read_only) return 'error.deviceReadOnly';
  if (current.is_system && !(await getAllowSystemDevices().catch(() => false))) {
    return 'error.deviceSystemBlocked';
  }
  if (current.is_system !== selected.is_system) return 'error.deviceChanged';
  return null;
}

export type DeviceSelectionError = NonNullable<Awaited<ReturnType<typeof getDeviceSelectionError>>>;

export function consumeDeviceSelection(selection: { current: BlockDevice | null }, device: BlockDevice): boolean {
  if (selection.current !== device) return false;
  selection.current = null;
  return true;
}

/** Sort devices: system first, then by size descending. */
export function sortDevices(devices: BlockDevice[]): BlockDevice[] {
  return [...devices].sort((a, b) => {
    if (a.is_system !== b.is_system) return a.is_system ? -1 : 1;
    return b.size - a.size;
  });
}

/** Map a QDL device onto BlockDevice so it flows through the same selection UI. */
export function qdlToBlockDevice(qdl: QdlDevice): BlockDevice {
  return {
    path: qdl.path,
    name: qdl.bus_id ? `Bus ${qdl.bus_id} Addr ${qdl.device_address}` : qdl.description,
    size: 0,
    size_formatted: '',
    model: 'Qualcomm Emergency Download',
    is_removable: true,
    is_system: false,
    bus_type: 'USB',
    is_read_only: false,
    obstacle: qdl.obstacle,
  };
}

/** Check if a device is still in the connected list */
export function isDeviceConnected(devicePath: string, devices: BlockDevice[]): boolean {
  return devices.some(d => d.path === devicePath);
}

/** Detect the device type from a BlockDevice's properties */
export function getDeviceType(device: BlockDevice): DeviceType {
  if (device.is_system) {
    return 'system';
  }

  const busType = device.bus_type?.toLowerCase() || '';
  const path = device.path.toLowerCase();
  const model = device.model.toLowerCase();

  if (busType !== 'usb' && model.includes('card reader')) return 'sd';

  // Bus type detection (most reliable)
  if (busType === 'nvme' || busType.includes('nvme')) return 'nvme';
  if (busType === 'sas') return 'sas';
  if (busType === 'sata' || busType === 'ata') return 'sata';
  if (busType === 'sd') return 'sd';

  // Path-based detection
  if (path.includes('nvme')) return 'nvme';
  if (path.includes('mmcblk') || path.includes('mmc')) return 'sd';

  // Model-based detection for SD cards (check before USB to prioritize SD detection)
  if (model.includes('sd card') || model.includes('sdcard') || model.includes('mmc') ||
      model.includes('sdxc') || model.includes('sdhc') || model.includes('sd reader')) return 'sd';
  if (model.includes('ssd') || model.includes('nvme')) return 'nvme';
  if (busType === 'usb') return 'usb';
  if (model.includes('usb') || model.includes('flash')) return 'usb';

  // Fallback based on removability
  return device.is_removable ? 'usb' : 'hdd';
}
