// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, strictEqual } from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { test } from 'node:test';
import { readReleaseNotes, releaseContributors } from '../../src/utils/releaseNotes';

test('a library in the title of an update is not a contributor', () => {
  const body = [
    '* chore(deps-dev): bump @types/node from 24.10.3 to 26.6.12 by @dependabot[bot] in https://github.com/armbian/imager/pull/333',
    '* chore(deps-dev): bump @humanfs/node from 0.16.7 to 0.16.8 by @dependabot[bot] in https://github.com/armbian/imager/pull/187',
  ].join('\n');
  deepStrictEqual(releaseContributors(body), []);
});

test('people are found wherever they are named, each once', () => {
  const body = ['Thanks to @some-user.', '* fix(ui): close a gap by @maintainer in https://example.com/1', '@maintainer, (@third)'].join('\n');
  deepStrictEqual(releaseContributors(body), ['maintainer', 'some-user', 'third']);
});

test('a program that opens pull requests is not a person', () => {
  deepStrictEqual(releaseContributors('by @Dependabot in x, by @some-app[bot] in y, by @maintainer in z'), ['maintainer']);
});

test('an address and a word of code are not people', () => {
  deepStrictEqual(releaseContributors('Write to team@example.com about `@media` and @scope/pkg.'), []);
  deepStrictEqual(releaseContributors(null), []);
});

const GENERATED = [
  "## What's Changed",
  '* fix(ui): show the vendor in board names by @SuperKali in https://github.com/armbian/imager/pull/240',
  '* Bump `quinn-udp` to 0.5.16 by @dependabot[bot] in https://github.com/armbian/imager/pull/249',
  '',
  '## New Contributors',
  '* @hlhc made their first contribution in https://github.com/armbian/imager/pull/90',
  '',
  '**Full Changelog**: https://github.com/armbian/imager/compare/v2.5.0...v2.6.0',
].join('\r\n');

const textOf = (body: string) => readReleaseNotes(body).pages.map(({ lead, title, html }) => [lead, title, html]);

test('the list GitHub adds is kept apart from what a person wrote', () => {
  const body = `Hello.\r\n\r\n## Fixes\r\n\r\n- One\r\n\r\n${GENERATED}`;
  deepStrictEqual(textOf(body), [['<p>Hello.</p>', 'Fixes', '<ul><li>One</li></ul>']]);
  deepStrictEqual(readReleaseNotes(body).changes, [
    { text: 'Show the vendor in board names', number: '240' },
    { text: 'Bump `quinn-udp` to 0.5.16', number: '249' },
  ]);
});

test('a list written in another way stays in the notes', () => {
  const body = "## What's Changed\n* Faster downloads\n";
  deepStrictEqual(textOf(body), [['', "What's Changed", '<ul><li>Faster downloads</li></ul>']]);
  deepStrictEqual(readReleaseNotes(body).changes, []);
});

test('an item with a name reads as a small title, and nothing in the notes becomes code of the page', () => {
  const [[, , html]] = textOf('## A\n- **SSH keys:** the app downloads them.\n- **<b>:** <img src=x>');
  strictEqual(
    html,
    '<ul><li class="is-named"><strong>SSH keys</strong>The app downloads them.</li>' +
      '<li class="is-named"><strong>&lt;b&gt;</strong>&lt;img src=x&gt;</li></ul>'
  );
});

test('a release without notes has nothing to show', () => {
  deepStrictEqual(readReleaseNotes(''), { pages: [], changes: [] });
});

test('what somebody writes after the lists of GitHub is kept', () => {
  const body = `${GENERATED}\n\n## Downloads\n- One file`;
  deepStrictEqual(textOf(body), [['', 'Downloads', '<ul><li>One file</li></ul>']]);
  strictEqual(readReleaseNotes(body).changes.length, 2);
  deepStrictEqual(textOf(GENERATED.replace('## New', 'Checksums\n\n## New')), [['<p>Checksums</p>', 'Highlights', '']]);
});

test('each chapter is a page with its title, without the marks', () => {
  deepStrictEqual(textOf('## The `new` **window**\n```\n## not a title\n```\n## Next\nText'), [
    ['', 'The new window', '<div class="code-block">## not a title</div>'],
    ['', 'Next', '<p>Text</p>'],
  ]);
});

test('a page counts the highlights by title and the rest by item', () => {
  const { pages } = readReleaseNotes('## highlights\n### One\n- a\n- b\n### Two\nText\n## Fixes\n### Boards\n- a\n- **B:** c\n## Other\nText');
  deepStrictEqual(pages.map(({ name, count }) => [name, count]), [['highlights', 2], ['fixes', 2], [null, 0]]);
});

test('the template of the release gives the three pages the app has a name for', () => {
  const template = readFileSync(resolve(__dirname, '../../../../.github/RELEASE_NOTES_TEMPLATE.md'), 'utf8').replace(/<!--[\s\S]*?-->/, '');
  const { pages, changes } = readReleaseNotes(`${template}\n${GENERATED}`);
  deepStrictEqual(pages.map(({ name }) => name), ['highlights', 'update', 'fixes']);
  strictEqual(pages.every(({ count }) => count > 0) && pages[0].lead.startsWith('<p>'), true);
  strictEqual(changes.length, 2);
});
