#!/usr/bin/env node
// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Usage: count-tests.mjs <log>   leaves the number of tests as a notice, where report.mjs finds it.

import { readFileSync } from 'node:fs';

const log = readFileSync(process.argv[2], 'utf8').replace(/\x1b\[[0-9;]*m/g, '');
const sum = (pattern) => [...log.matchAll(pattern)].reduce((total, [, a, b]) => total + Number(a ?? b), 0);
const passed = sum(/^test result: \w+\. (\d+) passed|^ℹ pass (\d+)/gm);

if (!passed) {
  console.error('No test ran');
  process.exit(1);
}
console.log(`::notice title=Tests::${passed} tests passed`);
