// SPDX-License-Identifier: GPL-2.0-or-later

import assert from 'node:assert/strict';
import test from 'node:test';
import { checksFor } from '../changes.mjs';

const CASES = [
  ['a guide needs no check', ['README.md', 'DEVELOPMENT.md'], ''],
  ['another workflow needs no check', ['.github/workflows/maintenance-release.yml'], ''],
  ['a screen needs only the interface', ['src/components/flash/FlashStage.tsx', 'src/locales/it.json'], 'interface'],
  ['a backend test does not need a package', ['tests/backend/cache.rs'], 'rust'],
  ['backend code needs Rust and the packages', ['src-tauri/src/main.rs'], 'rust packages'],
  ['Rust libraries are searched for vulnerabilities', ['src-tauri/Cargo.lock'], 'rust packages audit'],
  ['npm libraries are searched for vulnerabilities', ['package-lock.json'], 'interface packages audit'],
  ['a script that only people run needs no check', ['scripts/build/build-linux.sh', 'scripts/lib/common.sh'], ''],
  ['the permissions of the window need the tests of the interface', ['src-tauri/tauri.conf.json', 'src-tauri/capabilities/default.json'], 'interface rust packages'],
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
