// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { mkdtempSync, rmSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const require = createRequire(import.meta.url);
const output = mkdtempSync(join(root, 'node_modules', '.frontend-tests-'));

function run(args, cwd) {
  const { status, error } = spawnSync(process.execPath, args, { cwd, stdio: 'inherit' });
  if (error) throw error;
  process.exitCode = status ?? 1;
  return status === 0;
}

try {
  const compiler = require.resolve('typescript/bin/tsc');
  if (run([compiler, '-p', 'tsconfig.test.json', '--outDir', output], root)) {
    run(['--test'], join(output, 'tests'));
  }
} finally {
  rmSync(output, { recursive: true, force: true });
}
