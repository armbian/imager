// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Runs the official build of cargo-about, checked against the sum below. Without a build for this computer, the installed one.

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const VERSION = '0.9.3';
const RELEASES = 'https://github.com/EmbarkStudios/cargo-about/releases/download';
const BUILDS = {
  'darwin-arm64': ['aarch64-apple-darwin', '45520df8680978a6e7c4023ace0e3f311c73efc208cd68e5a7f4ed4822fa0349'],
  'linux-arm64': ['aarch64-unknown-linux-musl', 'eb4d9ff6ebd2518152a8308729431a04b3836e71d2bd5ead7aea69f91a71162e'],
  'linux-x64': ['x86_64-unknown-linux-musl', '3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4'],
  'win32-arm64': ['aarch64-pc-windows-msvc', 'f05a79c38eeffa45098091f6325682ef0801a1078b4e706e024585fa2bfb641b'],
  'win32-x64': ['x86_64-pc-windows-msvc', '9e2942533ef1c592c4a70bdb384cae1550a3f5fc9ae40379b6662e3d2f16fe02'],
};
const ARCHIVE = 'archive.tar.gz';
const REPORT = 'report.json';
const DOWNLOAD_TIMEOUT_MS = 120_000;

const isPinned = (program) => spawnSync(program, ['--version'], { encoding: 'utf8' }).stdout?.trim() === `cargo-about ${VERSION}`;

async function download(name) {
  const response = await fetch(`${RELEASES}/${VERSION}/${name}`, { signal: AbortSignal.timeout(DOWNLOAD_TIMEOUT_MS) });
  if (!response.ok) throw new Error(`cargo-about could not be downloaded: ${response.status}`);
  return Buffer.from(await response.arrayBuffer());
}

const matches = (archive, sum) => createHash('sha256').update(archive).digest('hex') === sum;

async function program(cache) {
  const [target, sum] = BUILDS[`${process.platform}-${process.arch}`] ?? [];
  if (!target) {
    if (isPinned('cargo-about')) return 'cargo-about';
    throw new Error(`cargo-about ${VERSION} has no build for this computer: cargo install --locked --features cli cargo-about@${VERSION}`);
  }
  const folder = join(cache, `cargo-about-${VERSION}`);
  const kept = join(folder, ARCHIVE);
  mkdirSync(folder, { recursive: true });
  if (!existsSync(kept) || !matches(readFileSync(kept), sum)) {
    const archive = await download(`cargo-about-${VERSION}-${target}.tar.gz`);
    if (!matches(archive, sum)) throw new Error('cargo-about does not match its checksum');
    writeFileSync(kept, archive);
  }
  // Unpacked every time, so what runs is always what was checked. A bare file name: GNU tar on Windows reads "C:" as a computer.
  const { status } = spawnSync('tar', ['-xzf', ARCHIVE, '--strip-components', '1'], { cwd: folder, stdio: 'inherit' });
  if (status !== 0) throw new Error('cargo-about could not be unpacked');
  return join(folder, process.platform === 'win32' ? 'cargo-about.exe' : 'cargo-about');
}

/**
 * Never --locked: a release writes its version in Cargo.toml just before the build, and Cargo.lock still holds the old one.
 * Always a file: started from PowerShell, however far up, cargo-about refuses to print the report.
 */
export const reportArguments = ({ manifest, config, target, output }) =>
  ['generate', '--format', 'json', '--fail', '--config', config, '--manifest-path', manifest, '--target', target, '--output-file', output];

/** Tauri names the system it builds for. By hand it is this computer. */
export function targetOf(environment, rustVersion) {
  const target = environment.TAURI_ENV_TARGET_TRIPLE || /^host: (.+)$/m.exec(rustVersion ?? '')?.[1].trim();
  if (!target) throw new Error('The system to list the licenses for is not known: is rustc installed?');
  return target;
}

export function reportOf(cargoAbout, { cache, ...options }) {
  mkdirSync(cache, { recursive: true });
  const output = join(cache, REPORT);
  const { status, stderr, error } = spawnSync(cargoAbout, reportArguments({ ...options, output }), { encoding: 'utf8' });
  if (error || status !== 0) throw new Error(`cargo-about failed\n${error?.message ?? stderr}`);
  return JSON.parse(readFileSync(output, 'utf8'));
}

export const rustReport = async (options) => reportOf(await program(options.cache), options);
