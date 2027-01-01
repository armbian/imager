// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual } from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';

// Compiled tests run four folders below the repository.
const file = resolve(__dirname, '../../../../src-tauri/capabilities/default.json');
const permissions: string[] = JSON.parse(readFileSync(file, 'utf8')).permissions;

test('the page uses the settings but opens no file', () => {
  const store = permissions.filter((name) => name.startsWith('store:'));
  // "default" and "allow-load" open any JSON file the user can read.
  deepStrictEqual(store.sort(), ['store:allow-delete', 'store:allow-get', 'store:allow-get-store', 'store:allow-save', 'store:allow-set']);
});
