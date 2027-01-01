// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';

const SCRIPT = fileURLToPath(new URL('../update-manifest.sh', import.meta.url));
const SYSTEMS = {
  'darwin-x86_64': 'Armbian.Imager.app-x64.tar.gz',
  'darwin-aarch64': 'Armbian.Imager.app-aarch64.tar.gz',
  'linux-x86_64': 'Armbian.Imager_9.8.7_amd64.AppImage',
  'linux-aarch64': 'Armbian.Imager_9.8.7_aarch64.AppImage',
  'windows-x86_64': 'Armbian.Imager_9.8.7_x64-setup.exe',
  'windows-aarch64': 'Armbian.Imager_9.8.7_arm64-setup.exe',
};

// A stand-in for gh: it answers each download with the name of the file, or does what `answer` says.
function manifest(answer = '') {
  const folder = mkdtempSync(join(tmpdir(), 'manifest-'));
  try {
    writeFileSync(join(folder, 'gh'), `#!/usr/bin/env bash\nwhile [[ "$1" != --pattern ]]; do shift; done\necho "$2" >> "${folder}/calls"\n${answer}\necho "signature of $2"\n`, { mode: 0o755 });
    const { status, stdout, stderr } = spawnSync('bash', [SCRIPT, 'v9.8.7', 'armbian/imager'], {
      encoding: 'utf8',
      env: { ...process.env, PATH: `${folder}${delimiter}${process.env.PATH}`, MANIFEST_PAUSE: '0' },
    });
    return { status, stdout, stderr, calls: readFileSync(join(folder, 'calls'), 'utf8').trim().split('\n') };
  } finally {
    rmSync(folder, { recursive: true });
  }
}

test('the six systems are all in the update file, each with its own signature and address', () => {
  const { status, stdout, stderr } = manifest();
  assert.equal(status, 0, stderr);
  const { version, pub_date: date, platforms } = JSON.parse(stdout);
  assert.equal(version, '9.8.7');
  assert.match(date, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/);
  assert.deepEqual(platforms, Object.fromEntries(Object.entries(SYSTEMS).map(([system, file]) => [
    system,
    { signature: `signature of ${file}.sig`, url: `https://github.com/armbian/imager/releases/download/v9.8.7/${file}` },
  ])));
});

for (const [name, answer] of [['cannot be read', 'exit 1'], ['is empty', 'exit 0']]) {
  for (const file of Object.values(SYSTEMS)) {
    test(`the release stops when the signature of ${file} ${name}`, () => {
      const { status, stdout, stderr } = manifest(`[[ "$2" != "${file}.sig" ]] || ${answer}`);
      assert.notEqual(status, 0);
      assert.equal(stdout, '');
      assert.ok(stderr.includes(`::error::${file}.sig cannot be read`), stderr);
    });
  }
}

test('a signature that is late is asked for again', () => {
  const { status, calls } = manifest('[[ "$(grep -c "$2" "$(dirname "$0")/calls")" -ge 3 ]] || exit 1');
  assert.equal(status, 0);
  assert.equal(calls.length, 3 * Object.keys(SYSTEMS).length);
});

const workflow = readFileSync(new URL('../../workflows/maintenance-release.yml', import.meta.url), 'utf8');

// Without either line the action publishes the release, and the installed apps find no update file.
test('only the last job publishes the release', () => {
  const uploads = workflow.slice(0, workflow.indexOf('\n  finalize-release:')).split('uses: ncipollo/release-action@').slice(1);
  assert.equal(uploads.length, 7);
  for (const upload of uploads) {
    assert.match(upload.split('\n      - ')[0], /^ {10}(draft|omitDraftDuringUpdate): true$/m);
  }
});

test('the release writes the update file with this script', () => {
  assert.match(workflow, /run: \.\/\.github\/scripts\/update-manifest\.sh "\$TAG" "\$GITHUB_REPOSITORY" > latest\.json\n/);
});
