// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// The table of the checks, the same in the summary of the run and in the comment on the pull request.

export const MARKER = '<!-- imager-test-builds -->';
export const PACKAGES_LABEL = 'test build';

export const CHECKS = [
  { job: 'What changed', onlyWhenBad: true },
  { job: 'Project rules' },
  { job: 'Interface', skipped: 'the interface did not change' },
  { job: 'Rust on Linux', skipped: 'no Rust code changed' },
  { job: 'Rust on Windows', skipped: 'no Rust code changed' },
  { job: 'Package for Linux', artifact: 'linux-x64', files: '.deb and .AppImage', skipped: `a maintainer can add the \`${PACKAGES_LABEL}\` label and re-run all jobs` },
  { job: 'Package for Windows', artifact: 'windows-x64', files: '.exe', skipped: `a maintainer can add the \`${PACKAGES_LABEL}\` label and re-run all jobs` },
  { job: 'Known vulnerabilities', skipped: 'no library changed' },
];
const FINE = ['success', 'skipped', 'cancelled'];
const isFailed = (job) => Boolean(job.conclusion) && !FINE.includes(job.conclusion);
const TESTS = /^\d+ tests passed$/;
const ICONS = { success: '✅', cancelled: '⚪', skipped: '➖' };
// A job that never started keeps the name as written in the workflow.
const NOT_STARTED = 'Package for ${{ matrix.system }}';

// Names of steps come from the workflow of the pull request, which anybody can write.
const MOST_WARNINGS = 20;
const MOST_CHARACTERS = 160;
const plain = (text) => text.replace(/[^\w .,:()-]/g, '').slice(0, 60);
const time = (job) => {
  const seconds = Math.round((Date.parse(job.completed_at) - Date.parse(job.started_at)) / 1000);
  return seconds < 60 ? `${seconds} s` : `${Math.floor(seconds / 60)} min ${seconds % 60} s`;
};

export async function readJobs(github, { owner, repo }, runId) {
  const jobs = await github.paginate(github.rest.actions.listJobsForWorkflowRun, { owner, repo, run_id: runId, per_page: 100 });
  return Promise.all(jobs.map(async (job) => {
    const known = CHECKS.some((check) => check.job === job.name);
    if (!known || !job.conclusion || job.conclusion === 'skipped') return job;
    const { data } = await github.rest.checks.listAnnotations({ owner, repo, check_run_id: job.id, per_page: 100 });
    return {
      ...job,
      tests: data.map((note) => note.message).filter((text) => TESTS.test(text)),
      // The same line is built more than once, and says the same every time.
      warnings: [...new Set(data.filter((note) => note.annotation_level === 'warning').map((note) => `${note.path}:${note.start_line} ${note.message}`))],
    };
  }));
}

export function table(jobs, downloads = {}) {
  const rows = CHECKS.flatMap((check) => {
    const job = jobs.find((one) => one.name === check.job || (check.artifact && one.name === NOT_STARTED));
    if (!job || (check.onlyWhenBad && job.conclusion === 'success')) return [];
    const failed = isFailed(job);
    const step = job.steps?.find((one) => one.conclusion === 'failure');
    const count = job.warnings?.length ?? 0;
    const passed = [
      downloads[check.artifact] && `[${check.files}](${downloads[check.artifact]})`,
      ...(job.tests ?? []),
      count && `⚠️ ${count === 1 ? 'one warning' : `${count} warnings`}`,
    ];
    const details = {
      success: passed.filter(Boolean).join(', '),
      cancelled: 'canceled',
      skipped: `not needed: ${check.skipped}`,
    };
    const detail = failed ? `[${step ? `stopped at "${plain(step.name)}"` : 'did not finish'}](${job.html_url})` : (details[job.conclusion] ?? '');
    const took = (failed || job.conclusion === 'success') ? time(job) : '';
    return [`| ${failed ? '❌' : (ICONS[job.conclusion] ?? '⏳')} | ${check.job} | ${detail} | ${took} |`];
  });
  return ['| | Check | Result | Time |', '| --- | --- | --- | --- |', ...rows].join('\n');
}

// A warning quotes the code of the pull request: in a code span it cannot become a link, a picture or a mention.
export function warnings(jobs) {
  const found = [...new Set(jobs.flatMap((job) => job.warnings ?? []))];
  if (!found.length) return '';
  const lines = found.slice(0, MOST_WARNINGS).map((text) => `- \`${text.replace(/[`\s]+/g, ' ').trim().slice(0, MOST_CHARACTERS)}\``);
  if (found.length > MOST_WARNINGS) lines.push(`- and ${found.length - MOST_WARNINGS} more`);
  return `### ⚠️ Warnings\n\nThey don't stop the merge.\n\n${lines.join('\n')}`;
}

export function title(jobs, passed) {
  const known = jobs.filter((job) => CHECKS.some((check) => check.job === job.name));
  const failed = known.filter(isFailed).length;
  if (failed) return `## ❌ ${failed === 1 ? 'One check' : `${failed} checks`} failed`;
  // Only GitHub knows about a job that is not in the table.
  if (passed && known.length) return '## ✅ All the checks this change needs passed';
  return '## ⚪ The checks did not pass';
}
