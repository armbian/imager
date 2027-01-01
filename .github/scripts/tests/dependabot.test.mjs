// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

// GitHub refuses the whole file for one wrong value, and says so only on the Dependabot page of the repository.
const ACCEPTED = {
  npm: ['auto', 'increase', 'increase-if-necessary', 'lockfile-only', 'widen'],
  cargo: ['auto', 'lockfile-only'],
  'github-actions': [],
};

const file = readFileSync(new URL('../../dependabot.yml', import.meta.url), 'utf8');
const entries = file.split(/^ {2}- package-ecosystem: /m).slice(1).map((text) => ({
  ecosystem: text.match(/^"([\w-]+)"/)?.[1],
  strategy: text.match(/^ {4}versioning-strategy: "([\w-]+)"/m)?.[1],
}));

test('npm, Rust and the actions are all kept up to date', () => {
  assert.deepEqual(entries.map(({ ecosystem }) => ecosystem), ['npm', 'cargo', 'github-actions']);
});

for (const { ecosystem, strategy } of entries) {
  test(`GitHub accepts how ${ecosystem} versions are raised`, () => {
    assert.ok(!strategy || ACCEPTED[ecosystem].includes(strategy), `"${strategy}" is not accepted for ${ecosystem}`);
  });
}
