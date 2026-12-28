// SPDX-License-Identifier: GPL-2.0-or-later

import { strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { BlockDevice } from '../../src/types';
import { consumeDeviceSelection, devicesChanged, getDeviceSelectionError, isDeviceConnected, qdlToBlockDevice } from '../../src/utils/deviceUtils';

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

test('an SD lock does not change physical connectivity', () => {
  strictEqual(isDeviceConnected(card.path, [locked]), true);
  strictEqual(isDeviceConnected(card.path, []), false);
});

test('detects an insertion, removal, or same-slot size change', () => {
  strictEqual(devicesChanged(null, []), true);
  strictEqual(devicesChanged([], [card]), true);
  strictEqual(devicesChanged([card], []), true);
  strictEqual(devicesChanged([card], [{ ...card, size: 16_000_000_000 }]), true);
});

test('ignores reordering and equivalent writable flags', () => {
  const other = { ...card, path: 'test://other-slot' };
  strictEqual(devicesChanged([card, other], [other, { ...card, is_read_only: undefined }]), false);
});

test('a board Windows has no driver for arrives in the list as such', () => {
  const board = { path: 'qdl://1/5', serial: '', bus_id: '1', device_address: 5, description: 'EDL' };
  strictEqual(qdlToBlockDevice({ ...board, needs_driver: true }).needs_driver, true);
  strictEqual(qdlToBlockDevice({ ...board, needs_driver: false }).needs_driver, false);
});

test('detects a board that got its driver while it stayed connected', () => {
  strictEqual(devicesChanged([{ ...card, needs_driver: true }], [{ ...card, needs_driver: false }]), true);
});

test('detects a change in system drive classification', () => {
  strictEqual(devicesChanged([card], [{ ...card, is_system: true }]), true);
});

test('invalidates confirmation for known media changes without reading system policy', async () => {
  const lockedSystem = { ...locked, is_system: true };
  const smallerSystem = { ...card, size: card.size / 2, is_system: true };
  const unexpectedRead = () => { throw new Error('System policy was read unnecessarily'); };
  strictEqual(await getDeviceSelectionError(card, lockedSystem, unexpectedRead, false), 'error.deviceReadOnly');
  strictEqual(await getDeviceSelectionError(card, undefined, unexpectedRead, false), 'error.deviceNotFound');
  strictEqual(await getDeviceSelectionError(card, smallerSystem, unexpectedRead, false), 'error.deviceChanged');
  strictEqual(await getDeviceSelectionError(card, card, unexpectedRead, false), null);
});

test('requires an allowed system drive and a confirmation that names it as such', async () => {
  const system = { ...card, is_system: true };
  strictEqual(await getDeviceSelectionError(system, system, denySystem, false), 'error.deviceSystemBlocked');
  strictEqual(await getDeviceSelectionError(system, system, unavailableSetting, false), 'error.deviceSystemBlocked');
  strictEqual(await getDeviceSelectionError(system, system, allowSystem, false), null);
  strictEqual(await getDeviceSelectionError(card, system, allowSystem, false), 'error.deviceChanged');
});

test('keeps a connected EDL target with no block capacity and uses EDL-specific disconnect copy', async () => {
  const edl = { ...card, path: 'test://edl', size: 0 };
  strictEqual(await getDeviceSelectionError(edl, edl, denySystem, true), null);
  strictEqual(await getDeviceSelectionError(edl, undefined, denySystem, true), 'error.qdlDeviceNotFound');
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
