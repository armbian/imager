// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, ok, strictEqual } from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { LINKS } from '../../src/config/constants';

// Compiled tests run four folders below the repository.
const read = (path: string): string => readFileSync(resolve(__dirname, '../../../..', path), 'utf8');

const { security } = JSON.parse(read('src-tauri/tauri.conf.json')).app;
const allowed = (directive: string): string[] => security.csp[directive].split(' ');

test('scripts come only from the app', () => {
  deepStrictEqual(allowed('script-src'), ["'self'"]);
  for (const directive of ['object-src', 'frame-src', 'base-uri', 'form-action']) deepStrictEqual(allowed(directive), ["'none'"]);
  for (const directive of Object.keys(security.csp)) ok(!security.csp[directive].includes('*'), directive);
});

test('every address the interface loads is allowed', () => {
  ok(allowed('connect-src').includes(new URL(LINKS.MOTD).origin));
  // The pictures of contributors are redirected from the first to the second.
  for (const host of [LINKS.GITHUB, 'https://avatars.githubusercontent.com']) ok(allowed('img-src').includes(host), host);

  const styles = read('src/styles/theme.css');
  const remote = [...styles.matchAll(/@import url\('(https:[^']+)'\)/g)].map(([, address]) => new URL(address).origin);
  strictEqual(remote.length, 1);
  for (const origin of remote) ok(allowed('style-src').includes(origin), origin);
});

test('colored log lines keep their inline styles', () => {
  ok(allowed('style-src').includes("'unsafe-inline'"));
  // The nonce Tauri adds would make every browser ignore 'unsafe-inline'.
  deepStrictEqual(security.dangerousDisableAssetCspModification, ['style-src']);
});
