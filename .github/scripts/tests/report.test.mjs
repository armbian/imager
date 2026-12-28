// SPDX-License-Identifier: GPL-2.0-or-later

import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { CHECKS, PACKAGES_LABEL, table, title } from '../report.mjs';

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8');

const job = (name, conclusion, more = {}) => ({ name, conclusion, started_at: '2026-01-01T10:00:00Z', completed_at: '2026-01-01T10:01:05Z', html_url: 'https://job', ...more });

test('a passed check shows its tests and its time', () => {
  assert.match(table([job('Interface', 'success', { tests: ['43 tests passed'] })]), /\| ✅ \| Interface \| 43 tests passed \| 1 min 5 s \|/);
});

test('a skipped check says why', () => {
  assert.match(table([job('Rust on Linux', 'skipped')]), /not needed: no Rust code changed \|  \|/);
});

test('a failed check names the step and links to it', () => {
  const steps = [{ name: 'Setup Rust', conclusion: 'success' }, { name: 'Clippy', conclusion: 'failure' }];
  const jobs = [job('Rust on Linux', 'failure', { steps })];
  assert.match(table(jobs), /\[stopped at "Clippy"\]\(https:\/\/job\)/);
  assert.equal(title(jobs, false), '## ❌ One check failed');
});

test('a package links to its download', () => {
  assert.match(table([job('Package for Windows', 'success')], { 'windows-x64': 'https://zip' }), /\[\.exe\]\(https:\/\/zip\)/);
});

test('when the first job fails the title does not say that all passed', () => {
  const jobs = [job('What changed', 'failure'), job('Interface', 'skipped')];
  assert.equal(title(jobs, false), '## ❌ One check failed');
  assert.match(table(jobs), /What changed/);
});

test('a step name cannot write markup into the comment', () => {
  const steps = [{ name: '](https://evil) <img src=x> | @everyone', conclusion: 'failure' }];
  assert.match(table([job('Interface', 'failure', { steps })]), /\| \[stopped at "\(https:evil\) img srcx  everyone"\]\(https:\/\/job\) \|/);
});

test('jobs with an unknown name are left out', () => {
  assert.doesNotMatch(table([job('Click here', 'success')]), /Click here/);
});

for (const [name, jobs] of [
  ['nothing ran', []],
  ['a job that is not in the table failed', [job('Interface', 'success'), job('Something new', 'failure')]],
  ['the run was canceled', [job('Interface', 'cancelled')]],
]) {
  test(`the title does not say that all passed when ${name}`, () => {
    assert.equal(title(jobs, false), '## ⚪ The checks did not pass');
  });
}

test('a check that ran out of time counts as failed', () => {
  const jobs = [job('Interface', 'timed_out')];
  assert.equal(title(jobs, false), '## ❌ One check failed');
  assert.match(table(jobs), /❌ \| Interface \| \[did not finish\]/);
});

test('packages that were not needed keep their rows', () => {
  const rows = table([job('Package for ${{ matrix.system }}', 'skipped')]);
  assert.match(rows, /Package for Linux \| not needed/);
  assert.match(rows, /Package for Windows \| not needed/);
});

test('the table knows every job, package and label of the workflow', () => {
  const workflow = read('workflows/maintenance-pr-check.yml');
  const systems = [...workflow.matchAll(/- system: (\w+)\n\s+name: (\S+)/g)];
  const jobs = [...workflow.matchAll(/^ {4}name: (.+)$/gm)].map(([, name]) => name).filter((name) => name !== 'Result');
  const expanded = jobs.flatMap((name) => (name.includes('${{') ? systems.map(([, system]) => `Package for ${system}`) : name));
  assert.deepEqual(CHECKS.map((check) => check.job).sort(), expanded.sort());
  assert.deepEqual(CHECKS.flatMap((check) => check.artifact ?? []), systems.map(([, , artifact]) => artifact));
  assert.ok(workflow.includes(`"${PACKAGES_LABEL}"`) && read('labels.yml').includes(`"${PACKAGES_LABEL}"`));
});
