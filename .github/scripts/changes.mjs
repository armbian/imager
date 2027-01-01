#!/usr/bin/env node
// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Usage: changes.mjs [base commit]   says which checks a change needs. Without a base, or with one that is gone, all of them.

import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

export const CHECKS = ['interface', 'rust', 'packages', 'audit'];

// The first rule that matches decides. A path without a rule needs every check.
const RULES = [
  [/^\.github\/workflows\/maintenance-pr-check\.yml$|^\.github\/(actions|matchers|scripts)\//, CHECKS],
  // A test of the interface reads its titles.
  [/^\.github\/RELEASE_NOTES_TEMPLATE\.md$/, ['interface']],
  // Every package holds what it makes.
  [/^scripts\/build\/licenses\//, ['packages']],
  [/\.md$|^(LICENSE|\.gitignore|\.env\.example)$|^\.github\/|^scripts\/(build|lib|setup)\//, []],
  [/(^|\/)Cargo\.lock$|\/audit\.toml$/, ['rust', 'packages', 'audit']],
  [/^package-lock\.json$/, ['interface', 'packages', 'audit']],
  [/^(package\.json|\.nvmrc|vite\.config\.ts|index\.html)$/, ['interface', 'packages']],
  [/^(src|public|tests\/frontend|scripts\/check)\/|^(scripts\/test\.mjs|tsconfig[\w.]*\.json|eslint\.config\.js)$/, ['interface']],
  // Both sides read the error catalog.
  [/^catalog\//, ['interface', 'rust', 'packages']],
  [/^tests\/backend\/|^crates\/[^/]+\/tests\//, ['rust']],
  // Tests of the interface read these two.
  [/^src-tauri\/(tauri\.conf\.json$|capabilities\/)/, ['interface', 'rust', 'packages']],
  [/^(src-tauri|crates)\//, ['rust', 'packages']],
];

// New libraries need a new cache, and only a run on main can save one that every pull request can read.
const CACHES = [
  [/(^|\/)Cargo\.(lock|toml)$/, ['rust', 'packages']],
  [/^package-lock\.json$/, ['interface', 'packages']],
];

export function checksFor(files, alreadyChecked = false) {
  const [rules, unknown] = alreadyChecked ? [CACHES, []] : [RULES, CHECKS];
  const needed = new Set(files.flatMap((file) => rules.find(([path]) => path.test(file))?.[1] ?? unknown));
  return Object.fromEntries(CHECKS.map((check) => [check, needed.has(check)]));
}

export function changedFiles(base, cwd) {
  try {
    // --no-renames: a file moved out of a folder still counts as a change to that folder.
    return execFileSync('git', ['diff', '--name-only', '--no-renames', '-z', base, 'HEAD'], { encoding: 'utf8', cwd }).split('\0').filter(Boolean);
  } catch {
    return ['everything'];
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const files = changedFiles(process.argv[2] ?? '');
  const needed = checksFor(files, process.env.ALREADY_CHECKED === 'true');
  if (process.env.PACKAGES_WANTED === 'true') needed.packages = true;
  const lines = CHECKS.map((check) => `${check}=${needed[check]}`).join('\n');
  console.log(`${files.length} files changed\n${lines}`);
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `${lines}\n`);
}
