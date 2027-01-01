// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { BlockDevice } from '../../src/types';
import { consumeDeviceSelection, devicesChanged, getDeviceSelectionError, getDeviceType, qdlToBlockDevice } from '../../src/utils/deviceUtils';

const card: BlockDevice = {
  path: 'test://sd-slot',
  name: 'SD card',
  size: 32_000_000_000,
  size_formatted: '32 GB',
  model: 'SD reader',
  bus_type: 'SD',
  is_removable: true,
  is_system: false,
  is_read_only: false,
};
const locked = { ...card, is_read_only: true };
const allowSystem = async () => true;
const denySystem = async () => false;
const unavailableSetting = async () => { throw new Error('Store unavailable'); };

test('detects locking the same SD card in the same slot', () => {
  strictEqual(devicesChanged([card], [locked]), true);
});

test('detects unlocking the same SD card in the same slot', () => {
  strictEqual(devicesChanged([locked], [card]), true);
});

test('detects an insertion, removal, or same-slot size change', () => {
  strictEqual(devicesChanged(null, []), true);
  strictEqual(devicesChanged([], [card]), true);
  strictEqual(devicesChanged([card], []), true);
  strictEqual(devicesChanged([card], [{ ...card, size: 16_000_000_000 }]), true);
  strictEqual(devicesChanged([card], [{ ...card, model: 'Another stick' }]), true);
});

test('ignores reordering and equivalent writable flags', () => {
  const other = { ...card, path: 'test://other-slot' };
  strictEqual(devicesChanged([card, other], [other, { ...card, is_read_only: undefined }]), false);
});

test('what a board still needs arrives in the list', () => {
  const board = { path: 'qdl://1/5', serial: '', bus_id: '1', device_address: 5, description: 'EDL' };
  strictEqual(qdlToBlockDevice({ ...board, obstacle: 'permission' }).obstacle, 'permission');
  strictEqual(qdlToBlockDevice({ ...board, obstacle: null }).obstacle, null);
});

test('detects a board that got its driver or its permission while it stayed connected', () => {
  strictEqual(devicesChanged([{ ...card, obstacle: 'driver' }], [{ ...card, obstacle: null }]), true);
  strictEqual(devicesChanged([{ ...card, obstacle: 'permission' }], [{ ...card, obstacle: 'permission_stuck' }]), true);
  strictEqual(devicesChanged([{ ...card, obstacle: null }], [card]), false);
});

test('detects a change in system drive classification', () => {
  strictEqual(devicesChanged([card], [{ ...card, is_system: true }]), true);
});

test('invalidates confirmation for known media changes without reading system policy', async () => {
  const lockedSystem = { ...locked, is_system: true };
  const smallerSystem = { ...card, size: card.size / 2, is_system: true };
  const unexpectedRead = () => { throw new Error('System policy was read unnecessarily'); };
  strictEqual(await getDeviceSelectionError(card, lockedSystem, unexpectedRead, false), 'DEVICE_READ_ONLY');
  strictEqual(await getDeviceSelectionError(card, undefined, unexpectedRead, false), 'DEVICE_NOT_FOUND');
  strictEqual(await getDeviceSelectionError(card, smallerSystem, unexpectedRead, false), 'DEVICE_CHANGED');
  strictEqual(await getDeviceSelectionError(card, card, unexpectedRead, false), null);
  strictEqual(await getDeviceSelectionError(card, { ...card, model: 'Another stick' }, unexpectedRead, false), 'DEVICE_CHANGED');
  strictEqual(await getDeviceSelectionError(card, { ...card, obstacle: 'permission' }, unexpectedRead, true), 'QDL_PERMISSION_DENIED');
  strictEqual(await getDeviceSelectionError(card, { ...card, obstacle: 'driver' }, unexpectedRead, true), 'QDL_DRIVER_MISSING');
});

test('requires an allowed system drive and a confirmation that names it as such', async () => {
  const system = { ...card, is_system: true };
  strictEqual(await getDeviceSelectionError(system, system, denySystem, false), 'DEVICE_SYSTEM_BLOCKED');
  strictEqual(await getDeviceSelectionError(system, system, unavailableSetting, false), 'DEVICE_SYSTEM_BLOCKED');
  strictEqual(await getDeviceSelectionError(system, system, allowSystem, false), null);
  strictEqual(await getDeviceSelectionError(card, system, allowSystem, false), 'DEVICE_CHANGED');
});

test('keeps a connected EDL target with no block capacity and uses EDL-specific disconnect copy', async () => {
  const edl = { ...card, path: 'test://edl', size: 0 };
  strictEqual(await getDeviceSelectionError(edl, edl, denySystem, true), null);
  strictEqual(await getDeviceSelectionError(edl, undefined, denySystem, true), 'QDL_DEVICE_NOT_FOUND');
});

test('blocks a confirm click even before React paints the poll invalidation', () => {
  const pending = { current: { ...card } };
  const selected = pending.current;
  const invalidate = () => consumeDeviceSelection(pending, selected);
  const confirm = () => consumeDeviceSelection(pending, selected);

  strictEqual(invalidate(), true);
  strictEqual(confirm(), false);
});

test('blocks an in-flight poll from clearing a selection after confirmation wins', () => {
  const pending = { current: { ...card } };
  const selected = pending.current;
  const confirm = () => consumeDeviceSelection(pending, selected);
  const invalidate = () => consumeDeviceSelection(pending, selected);

  strictEqual(confirm(), true);
  strictEqual(invalidate(), false);
});

test('ignores a stale callback after cancelling and picking the same device again', () => {
  const first = { ...card };
  const next = { ...card };
  const pending = { current: next };

  strictEqual(consumeDeviceSelection(pending, first), false);
  strictEqual(consumeDeviceSelection(pending, next), true);
});

test('a disk on the USB bus is USB, an SSD too, unless its model names a card', () => {
  for (const [model, want] of [
    ['Portable SSD T7', 'usb'],
    ['NVMe Enclosure', 'usb'],
    ['Ultra Fit', 'usb'],
    ['Card Reader', 'usb'],
    ['SD Card Reader', 'sd'],
    ['SD/MMC CRW', 'sd'],
  ]) {
    strictEqual(getDeviceType({ ...card, bus_type: 'USB', model }), want, model);
  }
});

test('off the USB bus the kind comes from the bus, then from the path and the model', () => {
  const disk: BlockDevice = { ...card, path: '/dev/sda', model: '', bus_type: undefined, is_removable: false };
  for (const [name, fields, want] of [
    ['a card', { bus_type: 'SD' }, 'sd'],
    ['an NVMe', { bus_type: 'NVMe' }, 'nvme'],
    ['a SATA SSD', { bus_type: 'SATA', model: 'Samsung SSD 870' }, 'sata'],
    ['a SAS disk', { bus_type: 'SAS' }, 'sas'],
    ['the path of an NVMe', { path: '/dev/nvme0n1' }, 'nvme'],
    ['the path of a card', { path: '/dev/mmcblk0' }, 'sd'],
    ['the SSD of a Mac', { bus_type: 'Apple Fabric', model: 'APPLE SSD AP0512Z' }, 'nvme'],
    ['an unknown bus', { bus_type: 'SCSI' }, 'hdd'],
    ['an unknown bus, removable', { bus_type: 'SCSI', is_removable: true }, 'usb'],
    ['the eMMC of a Windows computer, without a name of its own in the picker', { bus_type: 'MMC', model: 'DF4064' }, 'hdd'],
    ['a system disk', { bus_type: 'USB', is_system: true }, 'system'],
  ] as const) {
    strictEqual(getDeviceType({ ...disk, ...fields }), want, name);
  }
});
