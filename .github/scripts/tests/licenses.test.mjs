// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { reportArguments, reportOf, targetOf } from '../../../scripts/build/licenses/cargo-about.mjs';
import { holderIn, listOf, mitText, projectsOf, repositoryPage, rustLibraries, signed } from '../../../scripts/build/licenses/collect.mjs';

const library = (name, more = {}) => ({ name, version: '1.0.0', license: 'MIT', text: 'MIT License', author: 'Ada', url: `https://github.com/ada/${name}`, ...more });
const collect = (libraries, direct = []) => projectsOf(libraries, new Set(direct));

for (const [line, holder] of [
  ['Copyright (c) Meta Platforms, Inc. and affiliates.', 'Meta Platforms, Inc. and affiliates'],
  ['Copyright (c) 2017-2024 Jane Doe <jane@example.org>', 'Jane Doe'],
  ['Copyright (c) 2021 1Password', '1Password'],
  ['Copyright 2015 - present, The Project Developers. All rights reserved.', 'The Project Developers'],
  ['Copyright (c) 2016--2017', ''],
  ['Copyright (c) <year> <copyright holders>', ''],
  ['copyright notice, this list of conditions and the following disclaimer.', ''],
]) {
  test(`"${line}" names ${holder || 'nobody'}`, () => assert.equal(holderIn(line), holder));
}

for (const [repository, page] of [
  ['https://github.com/ada/engine.git', 'https://github.com/ada/engine'],
  ['git+https://github.com/ada/engine.git', 'https://github.com/ada/engine'],
  ['git@github.com:ada/engine.git', 'https://github.com/ada/engine'],
  ['https://github.com/ada/engine/tree/main/part', 'https://github.com/ada/engine'],
  [{ url: 'https://codeberg.org/ada/engine' }, 'https://codeberg.org/ada/engine'],
  ['ada/engine', 'https://github.com/ada/engine'],
  [undefined, ''],
]) {
  test(`the page of ${JSON.stringify(repository)}`, () => assert.equal(repositoryPage(repository), page));
}

test('a standard text gets the name of who wrote the library', () => {
  assert.equal(signed('Copyright (c) <year> <copyright holders>\n\nPermission is granted', 'Ada'), 'Copyright (c) Ada\n\nPermission is granted');
});

test('our own crates are not listed, a copied one is', () => {
  const crate = (name) => ({ crate: { name, version: '1.0.0', authors: ['Ada <ada@example.org>'], repository: null } });
  const report = { licenses: [{ id: 'MIT', text: 'MIT License', used_by: [crate('ours'), crate('copied')] }] };
  assert.deepEqual(rustLibraries(report, new Set(['ours'])).map(({ name, author, url }) => [name, author, url]), [['copied', 'Ada', 'https://crates.io/crates/copied']]);
});

test('libraries of one repository are one project, named after the one the app uses', () => {
  const url = 'https://github.com/ada/engine';
  const { projects } = collect([library('eng', { url }), library('engine', { url })], ['engine']);
  assert.deepEqual(projects.map(({ name, main, licenses }) => [name, main, licenses[0].libraries]), [['engine', true, ['eng 1.0.0', 'engine 1.0.0']]]);
});

test('a library that moved to another repository stays one project, at the new address', () => {
  const { projects } = collect([library('dirs', { version: '10.0.0', url: 'https://codeberg.org/ada/dirs' }), library('dirs', { version: '9.0.0' })]);
  assert.deepEqual(projects.map(({ name, url }) => [name, url]), [['dirs', 'https://codeberg.org/ada/dirs']]);
});

test('every license of a project is kept, and equal texts are written once', () => {
  const url = 'https://github.com/ada/engine';
  const { projects, texts } = collect([library('a', { url }), library('b', { url, license: 'ISC', text: 'ISC License' }), library('other')]);
  assert.deepEqual(projects[0].licenses, [{ name: 'MIT', libraries: ['a 1.0.0'], text: 0 }, { name: 'ISC', libraries: ['b 1.0.0'], text: 1 }]);
  assert.deepEqual(texts, ['MIT License', 'ISC License']);
});

test('a project whose files name many holders is not given to one of them', () => {
  const files = ['Ada', 'Grace', 'Edsger'].map((author) => library('engine', { author, text: `Copyright ${author}` }));
  assert.equal(collect(files).projects[0].author, 'engine contributors');
});

test('a library without a license text stops the build', () => {
  assert.throws(() => collect([library('bare', { text: '' })]), /No license text for: bare/);
});

for (const [half, halves] of [
  ['rust', { rust: [], page: [library('react')] }],
  ['page', { rust: [library('qdl')], page: [] }],
]) {
  test(`a list without the ${half} libraries stops the build`, () => {
    assert.throws(() => listOf(halves, new Set()), new RegExp(`No licenses for the ${half} libraries`));
  });
}

test('both halves of the list are kept', () => {
  assert.deepEqual(listOf({ rust: [library('qdl')], page: [library('react')] }, new Set()).projects.map(({ name }) => name), ['qdl', 'react']);
});

test('a library under MIT never shows the text of its other license, or a list of facts', () => {
  const mit = 'Copyright Ada\n\nPermission is hereby granted, free of charge, to any person';
  assert.equal(mitText('Apache License\nVersion 2.0', mit), mit);
  assert.equal(mitText('SPDXVersion: SPDX-2.1\nPackageLicenseDeclared: MIT', ''), '');
});

test('the list is made for the system of the package, and by hand for this computer', () => {
  const rustc = 'rustc 1.90.0\nhost: aarch64-apple-darwin\nrelease: 1.90.0';
  assert.equal(targetOf({ TAURI_ENV_TARGET_TRIPLE: 'x86_64-pc-windows-msvc' }, rustc), 'x86_64-pc-windows-msvc');
  assert.equal(targetOf({}, rustc), 'aarch64-apple-darwin');
  assert.throws(() => targetOf({}, undefined), /is rustc installed/);
  assert.match(reportArguments({ manifest: 'm', config: 'c', target: 'x86_64-pc-windows-msvc', output: 'o' }).join(' '), /--target x86_64-pc-windows-msvc\b/);
});

test('a release can write its version in Cargo.toml before the list is made', () => {
  assert.ok(!reportArguments({ manifest: 'm', config: 'c', target: 't' }).includes('--locked'));
});

test('the report goes to a file, because cargo-about prints nothing when PowerShell started the build', () => {
  assert.match(reportArguments({ manifest: 'm', config: 'c', target: 't', output: 'report.json' }).join(' '), /--output-file report\.json$/);
});

test('the report is made also where the cache folder does not exist yet', () => {
  const folder = mkdtempSync(join(tmpdir(), 'licenses-'));
  try {
    const cargoAbout = join(folder, 'cargo-about');
    writeFileSync(cargoAbout, '#!/bin/sh\nfor output; do :; done\necho \'{"crates":[]}\' > "$output"\n', { mode: 0o755 });
    assert.deepEqual(reportOf(cargoAbout, { cache: join(folder, 'missing', 'cache'), manifest: 'm', config: 'c', target: 't' }), { crates: [] });
  } finally {
    rmSync(folder, { recursive: true });
  }
});

test('no package is built without making the list first', () => {
  for (const file of ['tauri.conf.json', 'tauri.debug.conf.json']) {
    const { build } = JSON.parse(readFileSync(new URL(`../../../src-tauri/${file}`, import.meta.url), 'utf8'));
    assert.match(build.beforeBuildCommand, /^npm run licenses && /, file);
  }
});
