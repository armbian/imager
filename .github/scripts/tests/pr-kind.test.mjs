// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { kindOf, labelKind } from '../pr-kind.mjs';

async function labelsGiven({ title = 'fix: a', permission = 'write', labels = [], type = 'User' }) {
  const given = [];
  const github = { rest: {
    pulls: { get: async () => ({ data: { title, user: { login: 'somebody', type }, labels: labels.map((name) => ({ name })) } }) },
    repos: { getCollaboratorPermissionLevel: async () => ({ data: { permission } }) },
    issues: { addLabels: async ({ labels: added }) => given.push(...added) },
  } };
  await labelKind({ github, context: { repo: { owner: 'o', repo: 'r' } }, pull: 1 });
  return given;
}

for (const [title, kind] of [
  ['fix(flash): stop at the end of the card', 'bug'],
  ['fix(security): open only web links', 'security'],
  ['feat: choose the server', 'enhancement'],
  ['perf(ui): draw fewer boards', 'enhancement'],
  ['docs: rewrite the README', 'documentation'],
  ['fix!: drop the old format', 'bug'],
  ['chore: bump the version', undefined],
  ['Fixed some things', undefined],
  ['fixes: a', undefined],
]) {
  test(`"${title}" is ${kind ?? 'none of them'}`, () => assert.equal(kindOf(title), kind));
}

test('the title counts from who can write in the repository', async () => {
  assert.deepEqual(await labelsGiven({ permission: 'admin' }), ['bug']);
});

test('the title of anybody else does not count: somebody has to look', async () => {
  assert.deepEqual(await labelsGiven({ title: 'feat: a', permission: 'read' }), ['triage']);
});

test('a kind chosen by hand is not changed', async () => {
  assert.deepEqual(await labelsGiven({ labels: ['enhancement'] }), []);
});

test('a label of the area does not count as a kind', async () => {
  assert.deepEqual(await labelsGiven({ labels: ['area: flash'] }), ['bug']);
});

test('a bot labels its own pull requests', async () => {
  assert.deepEqual(await labelsGiven({ type: 'Bot' }), []);
});

test('every kind is in the list of labels', () => {
  const list = readFileSync(new URL('../../labels.yml', import.meta.url), 'utf8');
  for (const kind of ['bug', 'enhancement', 'documentation', 'security', 'triage']) assert.match(list, new RegExp(`name: ${kind},`));
});
