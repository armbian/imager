// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { changedFiles, checksFor } from '../changes.mjs';

const CASES = [
  ['a guide needs no check', ['README.md', 'DEVELOPMENT.md'], ''],
  ['the template of the release notes is read by a test', ['.github/RELEASE_NOTES_TEMPLATE.md'], 'interface'],
  ['another workflow needs no check', ['.github/workflows/maintenance-release.yml'], ''],
  ['a screen needs only the interface', ['src/components/flash/FlashStage.tsx', 'src/locales/it/common.json'], 'interface'],
  ['a backend test does not need a package', ['tests/backend/cache.rs'], 'rust'],
  ['backend code needs Rust and the packages', ['src-tauri/src/main.rs'], 'rust packages'],
  ['Rust libraries are searched for vulnerabilities', ['src-tauri/Cargo.lock'], 'rust packages audit'],
  ['npm libraries are searched for vulnerabilities', ['package-lock.json'], 'interface packages audit'],
  ['a script that only people run needs no check', ['scripts/build/build-linux.sh', 'scripts/lib/common.sh'], ''],
  ['the list of licenses goes in every package', ['scripts/build/licenses/collect.mjs'], 'packages'],
  ['the permissions of the window need the tests of the interface', ['src-tauri/tauri.conf.json', 'src-tauri/capabilities/default.json'], 'interface rust packages'],
  ['the error catalog is read by both sides', ['catalog/errors.json'], 'interface rust packages'],
  ['two areas add up', ['src/App.tsx', 'tests/backend/cache.rs'], 'interface rust'],
  ['a guide does not hide the code changed with it', ['README.md', 'src-tauri/src/main.rs'], 'rust packages'],
  ['npm test and the checks in scripts need the interface', ['scripts/test.mjs', 'scripts/check/check-test-layout.mjs'], 'interface'],
  ['the checks check themselves', ['.github/scripts/report.mjs'], 'interface rust packages audit'],
  ['a file nobody thought of needs everything', ['new-folder/file.xyz'], 'interface rust packages audit'],
];

for (const [name, files, expected] of CASES) {
  test(name, () => {
    const needed = Object.entries(checksFor(files)).filter(([, yes]) => yes).map(([check]) => check);
    assert.equal(needed.join(' '), expected);
  });
}

const ALREADY_CHECKED = [
  ['code a pull request checked is not checked again', ['src-tauri/src/main.rs', 'src/App.tsx', '.github/scripts/report.mjs', 'new-folder/file.xyz'], ''],
  ['new Rust libraries fill the caches again', ['src-tauri/Cargo.lock'], 'rust packages'],
  ['new npm libraries fill the caches again', ['package-lock.json'], 'interface packages'],
];

for (const [name, files, expected] of ALREADY_CHECKED) {
  test(name, () => {
    const needed = Object.entries(checksFor(files, true)).filter(([, yes]) => yes).map(([check]) => check);
    assert.equal(needed.join(' '), expected);
  });
}

test('a push of many commits counts all of them, and a base that is gone counts as everything', () => {
  const folder = mkdtempSync(path.join(tmpdir(), 'changes-'));
  const git = (...args) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args], { cwd: folder, encoding: 'utf8' }).trim();
  const commit = (file) => {
    writeFileSync(path.join(folder, file), file);
    git('add', '.');
    git('commit', '-qm', file);
    return git('rev-parse', 'HEAD');
  };
  try {
    git('init', '-q');
    const before = commit('first');
    commit('second');
    commit('third');
    assert.deepEqual(changedFiles(before, folder), ['second', 'third']);
    assert.deepEqual(changedFiles('0'.repeat(40), folder), ['everything']);
    assert.deepEqual(changedFiles('', folder), ['everything']);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});
