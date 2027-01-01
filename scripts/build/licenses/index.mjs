// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Writes public/licenses.json for the system being built. Tauri runs it before a build, by hand it is: npm run licenses

import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import { holderIn, listOf, mitText, repositoryPage, rustLibraries } from './collect.mjs';
import { rustReport, targetOf } from './cargo-about.mjs';

const ROOT = fileURLToPath(new URL('../../../', import.meta.url));
const MANIFEST = join(ROOT, 'src-tauri/Cargo.toml');
const OURS = new Set(['armbian-imager', 'armbian-write-conf']);
const VITE_REPORT = 'licenses.json';
// The package says MIT, which is its code. What the app shows are the drawings.
const DRAWINGS = {
  '@twemoji/svg': {
    license: 'CC-BY-4.0',
    author: 'Twitter, Inc and other contributors',
    url: 'https://github.com/jdecked/twemoji',
    text: 'Flag graphics by Twemoji, copyright Twitter, Inc and other contributors.\n\nLicensed under the Creative Commons Attribution 4.0 International License:\nhttps://creativecommons.org/licenses/by/4.0/',
  },
};

// Drawings copied into our own files: no package names them.
const COPIED = [{ name: 'octicons', version: '19.44.0', license: 'MIT', author: 'GitHub Inc.', url: 'https://github.com/primer/octicons' }];

const json = (path) => JSON.parse(readFileSync(join(ROOT, path), 'utf8'));

async function pageLibraries() {
  const { output } = await build({ root: ROOT, logLevel: 'error', build: { write: false, license: { fileName: VITE_REPORT } } });
  const report = output.find(({ fileName }) => fileName === VITE_REPORT);
  if (!report) throw new Error('Vite gave no list of licenses');
  return JSON.parse(report.source).map(({ name, version, identifier, text }) => {
    const { repository, author } = json(`node_modules/${name}/package.json`);
    const isMit = /\bMIT\b/.test(identifier);
    const other = join(ROOT, 'node_modules', name, 'LICENSE-MIT');
    return {
      name,
      version,
      license: isMit ? 'MIT' : identifier,
      text: isMit ? mitText(text, existsSync(other) ? readFileSync(other, 'utf8') : '') : text,
      author: holderIn(text ?? '') || (typeof author === 'string' ? author.replace(/\s*[<(].*$/, '') : (author?.name ?? '')),
      url: repositoryPage(repository) || `https://www.npmjs.com/package/${name}`,
      ...DRAWINGS[name],
    };
  });
}

function directNames() {
  const { status, stdout, stderr } = spawnSync('cargo', ['metadata', '--no-deps', '--format-version', '1', '--manifest-path', MANIFEST], { encoding: 'utf8' });
  if (status !== 0) throw new Error(stderr);
  const crates = JSON.parse(stdout).packages.flatMap(({ dependencies }) => dependencies.filter(({ kind }) => kind === null));
  return new Set([...crates.map(({ name }) => name), ...Object.keys(json('package.json').dependencies), ...COPIED.map(({ name }) => name)]);
}

const [report, page] = await Promise.all([
  rustReport({
    manifest: MANIFEST,
    config: join(ROOT, 'src-tauri/about.toml'),
    target: targetOf(process.env, spawnSync('rustc', ['-vV'], { encoding: 'utf8' }).stdout),
    cache: join(ROOT, 'node_modules/.cache'),
  }),
  pageLibraries(),
]);
const rust = rustLibraries(report, OURS);
const standard = report.licenses.find(({ id, source_path: source }) => id === 'MIT' && !source)?.text;
page.push(...COPIED.map((drawing) => ({ ...drawing, text: standard.replace(/^.*copyright.*$/im, `Copyright (c) 2026 ${drawing.author}`) })));
for (const library of page) if (!library.text && library.license === 'MIT') library.text = standard;

const list = listOf({ rust, page }, directNames());
writeFileSync(join(ROOT, 'public/licenses.json'), JSON.stringify(list));
console.log(`licenses: ${list.projects.length} projects, ${rust.length} Rust and ${page.length} page libraries`);
