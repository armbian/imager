// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('../cargo.sh', import.meta.url));

function run(printed, code) {
  const folder = mkdtempSync(join(tmpdir(), 'cargo-sh-'));
  try {
    mkdirSync(join(folder, 'app'));
    writeFileSync(join(folder, 'output'), `${printed}\n`);
    writeFileSync(join(folder, 'cargo'), `#!/bin/sh\ncat "${join(folder, 'output')}"\nexit ${code}\n`);
    chmodSync(join(folder, 'cargo'), 0o755);
    const { status, stdout } = spawnSync('bash', [script, 'app', 'test'], { cwd: folder, encoding: 'utf8', env: { ...process.env, PATH: `${folder}:${process.env.PATH}` } });
    return { status, text: stdout.trimEnd() };
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

for (const [name, printed, expected] of [
  ['a path of the crate starts at the root', '  --> src/main.rs:1:17', '  --> app/src/main.rs:1:17'],
  ['a file beside Cargo.toml too', ' --> build.rs:3:1', ' --> app/build.rs:3:1'],
  ['backslashes of Windows are turned', ' --> src\\flash\\mod.rs:3:1', ' --> app/src/flash/mod.rs:3:1'],
  ['a full path stays', ' --> /home/me/lib.rs:3:1', ' --> /home/me/lib.rs:3:1'],
  ['a full path of Windows stays', ' --> D:\\a\\lib.rs:3:1', ' --> D:/a/lib.rs:3:1'],
  ['a failed test too', "thread 'a' panicked at src/../t.rs:2:14:", "thread 'a' panicked at app/src/../t.rs:2:14:"],
]) {
  test(name, () => assert.equal(run(printed, 0).text, expected));
}

test('a failure of cargo is not lost', () => assert.equal(run('error', 101).status, 101));
