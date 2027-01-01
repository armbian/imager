#!/usr/bin/env node
// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, normalize, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = process.argv[2] ?? fileURLToPath(new URL('../../', import.meta.url));
const FRONTEND_TESTS = 'tests/frontend/';
const RUST = [
  { code: 'src-tauri/src/', tests: 'tests/backend/' },
  { code: 'crates/armbian-write-conf/src/', tests: 'crates/armbian-write-conf/tests/unit/' },
];
// Test helpers still inside the code. The list only gets shorter.
const LEFTOVERS = new Set([
  'src-tauri/src/autoconfig.rs: pub(crate) fn new(',
  'src-tauri/src/ssh_keys.rs: fn parse_key_line(line: &str) -> Option<SshKeyInfo> {',
  'src-tauri/src/utils/path.rs: pub fn test_scratch_dir(tag: &str) -> PathBuf {',
]);
const TEST_ATTRIBUTE = /^\s*#\[(?:\w+::)*test\b/;
const TEST_FILE = /\.(?:test|spec)\.[cm]?[jt]sx?$/;
const LINK = /^\s*#\[path = "([^"]+)"\]/;
const MODULE = /^\s*(?:pub(?:\([^)]*\))? )?mod (\w+);/;

const errors = [];
const isTestCfg = (line) => /^\s*#\[cfg\(/.test(line) && /\btest\b/.test(line.replace(/"[^"]*"|not\(test\)/g, ''));
const slashes = (path) => path.split(sep).join('/');
const read = (path) => readFileSync(join(ROOT, path), 'utf8').split(/\r?\n/);

function filesIn(folder, extension) {
  if (!existsSync(join(ROOT, folder))) return [];
  return readdirSync(join(ROOT, folder), { recursive: true })
    .map((name) => folder + slashes(name))
    .filter((path) => extension.test(path))
    .sort();
}

function follow(file, linked, reached) {
  if (reached.has(file)) return;
  reached.add(file);
  // A file reached through #[path], or named mod.rs, finds its modules beside itself.
  const beside = linked || file.endsWith('/mod.rs');
  const folder = beside ? dirname(file) : file.replace(/\.rs$/, '');
  let link;
  for (const line of read(file)) {
    const name = MODULE.exec(line)?.[1];
    const homes = link ? [slashes(normalize(join(dirname(file), link)))] : [`${folder}/${name}.rs`, `${folder}/${name}/mod.rs`];
    const child = name && homes.find((path) => existsSync(join(ROOT, path)));
    if (child) follow(child, Boolean(link), reached);
    link = LINK.exec(line)?.[1];
  }
}

for (const { code, tests } of RUST) {
  const reached = new Set();
  for (const file of filesIn(code, /\.rs$/)) {
    const home = tests + file.slice(code.length);
    const homes = [home, home.replace(/\.rs$/, '/mod.rs')];
    const lines = read(file).map((line) => line.replace(/^\s*\/\/.*/, ''));
    lines.forEach((line, i) => {
      if (TEST_ATTRIBUTE.test(line)) errors.push(`${file}:${i + 1}: write this test in ${home}`);
      if (!isTestCfg(line)) return;
      const [next = '', last = ''] = lines.slice(i + 1).filter((text) => text.trim());
      const link = LINK.exec(next)?.[1];
      const name = MODULE.exec(last)?.[1];
      if (!link || !name) {
        if (!LEFTOVERS.has(`${file}: ${next.trim()}`)) errors.push(`${file}:${i + 1}: test code belongs in ${home}, keep only its #[path] and mod lines here`);
        return;
      }
      const target = slashes(normalize(join(dirname(file), link)));
      if (!existsSync(join(ROOT, target))) errors.push(`${file}:${i + 2}: ${target} does not exist`);
      else if (name === 'tests' && !homes.includes(target)) errors.push(`${file}:${i + 2}: the tests of this file belong in ${home}, not in ${target}`);
      else follow(target, true, reached);
    });
  }
  for (const file of filesIn(tests, /\.rs$/)) {
    if (!reached.has(file)) errors.push(`${file}: nothing links this file, so its tests never run`);
  }
}

for (const file of [...filesIn('src/', TEST_FILE), ...filesIn('tests/', TEST_FILE)]) {
  if (!file.startsWith(FRONTEND_TESTS) || !file.endsWith('.test.ts')) errors.push(`${file}: npm test runs only ${FRONTEND_TESTS}**/*.test.ts`);
}

if (errors.length) {
  console.error(errors.join('\n'));
  process.exit(1);
}
console.log(`Test layout ok in ${relative(process.cwd(), ROOT) || '.'}`);
