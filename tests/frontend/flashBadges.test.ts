// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, strictEqual } from 'node:assert/strict';
import { registerHooks } from 'node:module';
import { basename } from 'node:path';
import { test } from 'node:test';
import { IMAGE_VARIANT } from '../../src/config/constants';
import { IMAGE_FORMAT, IMAGE_STORAGE, type BlockDevice, type ImageInfo } from '../../src/types';
import { qdlToBlockDevice } from '../../src/utils/deviceUtils';
import { buildLocalImage } from '../../src/utils/index';

// Node cannot load a picture: its file name takes its place, and only for what is imported after this
registerHooks({
  resolve: (specifier, context, next) =>
    specifier.endsWith('.svg') ? { url: new URL(specifier, context.parentURL).href, shortCircuit: true } : next(specifier, context),
  load: (url, context, next) =>
    url.endsWith('.svg') ? { format: 'commonjs', source: `module.exports = '${basename(url)}'`, shortCircuit: true } : next(url, context),
});

import { imageBadge, targetBadge } from '../../src/utils/flashBadges';

const t = (key: string) => key;

const file = (name: string, target: { format: string; storage?: string } = { format: IMAGE_FORMAT.BLOCK }) =>
  buildLocalImage({ variant: IMAGE_VARIANT.CUSTOM, name, size: 2_254_857_830, path: `/images/${name}`, ...target });

const published: ImageInfo = {
  release: '26.11.11',
  distro_release: 'trixie',
  kernel_branch: 'current',
  kernel_version: '6.18.71',
  image_variant: 'minimal',
  preinstalled_application: '',
  promoted: false,
  file_url: '',
  direct_url: '',
  sha_url: null,
  file_size: 2_254_857_830,
  stability: 'stable',
  format: 'sd',
  storage: null,
  companions: [],
  display_variants: [],
};

test('a file with a name of Armbian is called by it, with the mark and the colour of its application or else of its system', () => {
  for (const [name, text, logo, tint] of [
    ['Armbian_26.11.10_Bananapim2s_trixie_current_6.18.70-homeassistant.img.xz', 'Armbian 26.11.10 Home Assistant', 'homeassistant.svg', '#18bcf2'],
    ['Armbian_26.11.10_Bananapim4berry_sid_current_6.18.70-kali.img.xz', 'Armbian 26.11.10 Kali Linux', 'kali.svg', '#367bf0'],
    ['Armbian_26.11.11_Uefi-x86_trixie_cloud_6.18.71-sdk_minimal.iso', 'Armbian 26.11.11 SDK', 'vscode.svg', '#1e88e5'],
    ['Armbian_26.11.11_Helios64_trixie_current_6.18.71-openmediavault_minimal.img.xz', 'Armbian 26.11.11 OpenMediaVault', 'openmediavault.svg', '#5dacdf'],
    ['Armbian_26.11.11_Helios64_trixie_current_6.18.71-omv_minimal.img.xz', 'Armbian 26.11.11 OpenMediaVault', 'openmediavault.svg', '#5dacdf'],
    ['Armbian_26.11.11_Odroidc4_trixie_current_6.18.71-openhab_minimal.img.xz', 'Armbian 26.11.11 openHAB', 'openhab.svg', '#e64a19'],
    ['Armbian_26.11.11_Uefi-arm64_resolute_current_7.3.11_gnome-gb10_desktop.iso', 'Armbian 26.11.11 GNOME', 'ubuntu.svg', '#e95420'],
    ['Armbian_community_27.2.0-trunk.8_9tripod-x3568-v4_resolute_current_7.3.11_gnome_desktop.img.xz', 'Armbian 27.2.0 GNOME', 'ubuntu.svg', '#e95420'],
    ['Armbian-unofficial_27.02.0-trunk_Rock-5b_trixie_vendor_6.1.172_xfce_desktop.img', 'Armbian 27.02.0 XFCE', 'debian.svg', '#d70a53'],
    ['Armbian_26.11.11_Arduino-uno-q_resolute_current_7.3.11_gnome_desktop.tar.xz', 'Armbian 26.11.11 GNOME', 'ubuntu.svg', '#e95420'],
    ['Armbian_26.11.11_Radxa-dragon-q6a_trixie_vendor_7.0.11-ufs_minimal.img.xz', 'Armbian 26.11.11 select:image.kind.barebone', 'debian.svg', '#d70a53'],
    ['Armbian_26.11.11_Uefi-x86_forky_current_7.3.11_hyprland_desktop.iso', 'Armbian 26.11.11 Hyprland', 'debian.svg', '#d70a53'],
    ['Armbian_26.11.11_Sidewinder_noble_current_6.18.71_xfce_desktop.img.xz', 'Armbian 26.11.11 XFCE', 'ubuntu.svg', '#e95420'],
    ['Armbian_26.11.0_amlogic_s905d_trixie_6.12.120_server_2026.12.01.img.gz', 'Armbian 26.11.0 Server', 'debian.svg', '#d70a53'],
    ['Armbian_5.38_Orangepizero_Ubuntu_xenial_default_3.4.113.img', 'Armbian 5.38 select:image.kind.barebone', 'ubuntu.svg', '#e95420'],
    ['Armbian_26.11.11_Odroidxu4_questing_current_6.18.71_minimal.img.xz', 'Armbian 26.11.11 select:image.kind.barebone', null, '#e9601f'],
  ] as const) {
    deepStrictEqual(imageBadge(file(name), t), { text, size: null, full: name, logo, tint }, name);
  }
});

test('any other file is a custom image with its size, and its name is not taken for a system or an application', () => {
  for (const name of [
    'ubuntu-24.04-server.img.xz',
    'jammy-kali.img',
    'Armbian_foo_bar_baz.img',
    'Armbian_my_own_board_trixie_current_6.18.71-kali.img',
    'Armbian_2_board_trixie_current_6.18.71-kali.img',
    'Armbian_2026.12.31_board_trixie_current_6.18.71-kali.img',
    'Armbian_rock5b_31.12.2026_backup.img',
    'Armbian_26.11.11.1_board_trixie_current_6.18.71-kali.img',
  ]) {
    deepStrictEqual(imageBadge(file(name), t), { text: 'select:customImage.label', size: '2.1 GB', full: name, logo: null, tint: '#e9601f' }, name);
  }
});

test('a small custom image still has a size', () => {
  strictEqual(imageBadge({ ...file('bootloader.img'), file_size: 307_200 }, t).size, '300 KB');
});

test('an image of the catalog is called by its title, with the colour of its application too', () => {
  for (const [name, fields, text, logo, tint] of [
    ['Minimal', {}, 'Armbian 26.11.11 select:image.kind.barebone', 'debian.svg', '#d70a53'],
    ['a desktop on Ubuntu', { distro_release: 'noble', image_variant: 'gnome' }, 'Armbian 26.11.11 GNOME', 'ubuntu.svg', '#e95420'],
    ['a trunk build', { release: '27.2.0-trunk.8', image_variant: 'server' }, 'Armbian 27.2.0 Server', 'debian.svg', '#d70a53'],
    ['an application', { image_variant: 'server', preinstalled_application: 'homeassistant' }, 'Armbian 26.11.11 Home Assistant', 'homeassistant.svg', '#18bcf2'],
    ['an application the app does not know', { distro_release: 'resolute', preinstalled_application: 'gb10' }, 'Armbian 26.11.11 select:image.kind.barebone', 'ubuntu.svg', '#e95420'],
  ] as const) {
    deepStrictEqual(imageBadge({ ...published, ...fields }, t), { text, size: null, full: text, logo, tint }, name);
  }
});

const disk: BlockDevice = {
  path: '/dev/sdb',
  name: 'sdb',
  size: 31_247_000_000,
  size_formatted: '29.1 GB',
  model: 'Ultra Fit',
  is_removable: false,
  is_system: false,
  bus_type: 'USB',
  is_read_only: false,
};

test('a disk is called by its kind and its size, also a system disk', () => {
  for (const [name, fields, text, icon] of [
    ['a card', { bus_type: 'SD' }, 'select:storage.kind.sd', 'sd'],
    ['a stick', {}, 'select:storage.kind.usb', 'usb'],
    ['an SSD in a USB case', { model: 'Portable SSD T7' }, 'select:storage.kind.usb', 'usb'],
    ['an NVMe', { bus_type: 'NVMe' }, 'select:storage.kind.nvme', 'nvme'],
    ['a SATA disk', { bus_type: 'SATA' }, 'select:storage.kind.sata', 'sata'],
    ['a SAS disk', { bus_type: 'SAS' }, 'select:storage.kind.sas', 'sas'],
    ['a disk of unknown kind', { bus_type: 'SCSI', model: 'Virtual Disk' }, 'flash:target.disk', 'hdd'],
    ['a system disk', { bus_type: 'SATA', is_system: true }, 'select:storage.kind.sata', 'sata'],
    ['a system disk of unknown kind', { bus_type: 'SCSI', model: 'Virtual Disk', is_system: true }, 'flash:target.disk', 'hdd'],
    ['the eMMC of a Windows computer', { bus_type: 'MMC', model: 'DF4064', is_system: true }, 'eMMC', 'emmc'],
    ['an eMMC whose model reads as a card', { bus_type: 'MMC', model: 'MMC64G', is_system: true }, 'eMMC', 'emmc'],
  ] as const) {
    const target = { ...disk, ...fields };
    deepStrictEqual(targetBadge(target, published, t), { text, detail: '29.1 GB', full: target.model, icon }, name);
  }
});

test('a disk that says neither its size nor its model has no size, and its name under the pointer', () => {
  deepStrictEqual(targetBadge({ ...disk, size_formatted: '', model: '' }, published, t), { text: 'select:storage.kind.usb', detail: null, full: 'sdb', icon: 'usb' });
});

test('a board written by cable is called by the memory the image goes to', () => {
  const board = qdlToBlockDevice({ path: 'qdl://1/5', serial: '', bus_id: '1', device_address: 5, description: 'EDL', obstacle: null });
  for (const [name, image, text] of [
    ['an archive of the catalog', { ...published, format: 'qdl' }, 'eMMC'],
    ['a UFS image of the catalog', { ...published, storage: 'ufs' }, 'UFS'],
    ['an archive of the person', file('board.tar.xz', { format: IMAGE_FORMAT.QDL }), 'eMMC'],
    ['a UFS image of the person', file('board-ufs.img.xz', { format: IMAGE_FORMAT.BLOCK, storage: IMAGE_STORAGE.UFS }), 'UFS'],
  ] as const) {
    deepStrictEqual(targetBadge(board, image, t), { text, detail: 'flash:target.overUsb', full: 'Qualcomm Emergency Download', icon: 'usb' }, name);
  }
});
