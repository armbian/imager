// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { boardDisplayName } from '../../src/utils/index';

test('the full name of a board says its vendor once', () => {
  for (const [vendor, name, want] of [
    ['Radxa', 'Dragon Q6A', 'Radxa Dragon Q6A'],
    ['Orange Pi', 'Orange Pi 5', 'Orange Pi 5'],
    ['Hardkernel / Odroid', 'Odroid M1', 'Hardkernel Odroid M1'],
    ['Hardkernel / Odroid', 'ODROID M1S', 'Hardkernel ODROID M1S'],
    ['Recore', 'Iagent Recore', 'Iagent Recore'],
    // Only a whole word counts: the vendor is still missing here.
    ['Pine64', 'RockPro 64', 'Pine64 RockPro 64'],
  ]) {
    strictEqual(boardDisplayName({ name, vendor: 'catalog', vendor_name: vendor }), want);
  }
});
