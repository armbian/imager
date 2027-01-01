// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Says what a pull request is, fix or feature. Files cannot tell, so the title counts, but only from who can write here.

const KINDS = { fix: 'bug', feat: 'enhancement', perf: 'enhancement', docs: 'documentation' };
const TO_READ = 'triage';
const DECIDED = [...Object.values(KINDS), 'security', 'dependencies', TO_READ];
const TRUSTED = ['admin', 'write'];

export function kindOf(title) {
  const [, type, scope] = title.match(/^(\w+)(?:\(([^)]*)\))?!?: /) ?? [];
  return type === 'fix' && scope === 'security' ? 'security' : KINDS[type];
}

export async function labelKind({ github, context, pull }) {
  const { owner, repo } = context.repo;
  const { data } = await github.rest.pulls.get({ owner, repo, pull_number: pull });
  // What a person chose, or took away to choose another, stays.
  if (data.user.type === 'Bot' || data.labels.some(({ name }) => DECIDED.includes(name))) return;
  const { data: access } = await github.rest.repos.getCollaboratorPermissionLevel({ owner, repo, username: data.user.login });
  const label = TRUSTED.includes(access.permission) ? kindOf(data.title) : TO_READ;
  if (label) await github.rest.issues.addLabels({ owner, repo, issue_number: pull, labels: [label] });
}
