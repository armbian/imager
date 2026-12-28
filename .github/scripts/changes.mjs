#!/usr/bin/env node
// SPDX-License-Identifier: GPL-2.0-or-later
// Usage: changes.mjs [base commit]   says which checks a change needs. Without a base, all of them.

import { execFileSync } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

export const CHECKS = ['interface', 'rust', 'packages', 'audit'];

// The first rule that matches decides. A path without a rule needs every check.
const RULES = [
  [/^\.github\/workflows\/maintenance-pr-check\.yml$|^\.github\/(actions|matchers|scripts)\//, CHECKS],
  [/\.md$|^(LICENSE|\.gitignore|\.env\.example)$|^\.github\/|^scripts\/(build|lib|setup)\//, []],
  [/(^|\/)Cargo\.lock$|\/audit\.toml$/, ['rust', 'packages', 'audit']],
  [/^package-lock\.json$/, ['interface', 'packages', 'audit']],
  [/^(package\.json|\.nvmrc|vite\.config\.ts|index\.html)$/, ['interface', 'packages']],
  [/^(src|public|tests\/frontend|scripts\/check)\/|^(scripts\/test\.mjs|tsconfig[\w.]*\.json|eslint\.config\.js)$/, ['interface']],
  [/^tests\/backend\/|^crates\/[^/]+\/tests\//, ['rust']],
  // Tests of the interface read these two.
  [/^src-tauri\/(tauri\.conf\.json$|capabilities\/)/, ['interface', 'rust', 'packages']],
  [/^(src-tauri|crates)\//, ['rust', 'packages']],
];

export function checksFor(files) {
  const needed = new Set(files.flatMap((file) => (RULES.find(([path]) => path.test(file)) ?? [null, CHECKS])[1]));
  return Object.fromEntries(CHECKS.map((check) => [check, needed.has(check)]));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const base = process.argv[2];
  // --no-renames: a file moved out of a folder still counts as a change to that folder.
  const files = base ? execFileSync('git', ['diff', '--name-only', '--no-renames', '-z', base, 'HEAD'], { encoding: 'utf8' }).split('\0').filter(Boolean) : ['everything'];
  const needed = checksFor(files);
  if (process.env.PACKAGES_WANTED === 'true') needed.packages = true;
  const lines = CHECKS.map((check) => `${check}=${needed[check]}`).join('\n');
  console.log(`${files.length} files changed\n${lines}`);
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT, `${lines}\n`);
}
