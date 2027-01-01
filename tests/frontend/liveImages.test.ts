// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { equal } from 'node:assert/strict';
import { test } from 'node:test';

import { keepsProfileOnDrive } from '../../src/config/imageFilters';

test('an ISO of the catalog keeps the profile on the drive, other images remove it', () => {
  equal(keepsProfileOnDrive({ format: 'iso' }), true);
  equal(keepsProfileOnDrive({ format: 'sd' }), false);
  equal(keepsProfileOnDrive({ format: 'block' }), false);
});

test('a custom file is judged by its content, not by its format', () => {
  equal(keepsProfileOnDrive({ format: 'block', keeps_profile: true }), true);
  equal(keepsProfileOnDrive({ format: 'iso', keeps_profile: false }), false);
});
