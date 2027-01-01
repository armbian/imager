// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// The one comment of the checks on a pull request. Runs from main, never from the code of the pull request.

import { CHECKS, MARKER, readJobs, table, title, warnings } from './report.mjs';

const HOW_TO_RUN = `<details>
<summary>How to run these packages</summary>

**Windows:** SmartScreen may warn you. Click "More info", then "Run anyway".

**Linux:**
\`\`\`bash
chmod +x ./*.AppImage && ./*.AppImage
# or
sudo apt install ./*.deb
\`\`\`

They're built from the code of this pull request, so read the changes first. They don't update themselves, and the links expire in 14 days.

</details>`;

export async function findPull({ github, context }) {
  const run = context.payload.workflow_run;
  if (!run.head_repository) return undefined;
  // The run of a fork names no pull request, its branch does.
  const { data: pulls } = await github.rest.pulls.list({ ...context.repo, state: 'open', base: 'main', head: `${run.head_repository.owner.login}:${run.head_branch}` });
  return pulls.find((pull) => pull.head.sha === run.head_sha)?.number;
}

export async function comment({ github, context, pull }) {
  const run = context.payload.workflow_run;
  const { owner, repo } = context.repo;
  let body = `${MARKER}\n## ⏳ Checking \`${run.head_sha.slice(0, 7)}\`\n\nThe results will appear here. [See them run](${run.html_url})`;
  if (context.payload.action === 'completed') {
    const jobs = await readJobs(github, context.repo, run.id);
    const { data } = await github.rest.actions.listWorkflowRunArtifacts({ owner, repo, run_id: run.id });
    const downloads = Object.fromEntries(data.artifacts.map(({ name }) => [name, `https://nightly.link/${owner}/${repo}/actions/runs/${run.id}/${name}.zip`]));
    const hasPackages = CHECKS.some(({ artifact }) => downloads[artifact]);
    body = [MARKER, title(jobs, run.conclusion === 'success'), `Commit \`${run.head_sha.slice(0, 7)}\`, [full run](${run.html_url})`, table(jobs, downloads), warnings(jobs), hasPackages && HOW_TO_RUN].filter(Boolean).join('\n\n');
  }
  const comments = await github.paginate(github.rest.issues.listComments, { owner, repo, issue_number: pull, per_page: 100 });
  const mine = comments.find((one) => one.user.login === 'github-actions[bot]' && one.body?.includes(MARKER));
  if (mine) await github.rest.issues.updateComment({ owner, repo, comment_id: mine.id, body });
  else await github.rest.issues.createComment({ owner, repo, issue_number: pull, body });
}
