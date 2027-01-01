// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { readFileSync } from 'fs';

const packageFile = new URL('../../package.json', import.meta.url);
const { engines } = JSON.parse(readFileSync(packageFile, 'utf8'));
const range = engines && engines.node;
const floor = typeof range === 'string' && /^>=(\d+)\.(\d+)\.(\d+)$/.exec(range);
if (!floor) {
    console.error('Expected engines.node in package.json to be a minimum version (>=x.y.z).');
    process.exit(1);
}

const version = process.versions.node;
const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(version);
const actual = match && match.slice(1).map(Number);
const minimum = floor.slice(1).map(Number);
const difference = actual && actual.findIndex((part, index) => part !== minimum[index]);
if (!actual || (difference !== -1 && actual[difference] < minimum[difference])) {
    console.error(`Node.js ${range} is required (found ${version}). Install or switch to a supported Node.js version, then rerun setup. With nvm, run "nvm install" and "nvm use" from the checkout.`);
    process.exit(1);
}
