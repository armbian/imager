// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { releaseContributors } from '../../src/utils/releaseNotes';

test('a library in the title of an update is not a contributor', () => {
  const body = [
    '* chore(deps-dev): bump @types/node from 24.10.3 to 26.6.12 by @dependabot[bot] in https://github.com/armbian/imager/pull/333',
    '* chore(deps-dev): bump @humanfs/node from 0.16.7 to 0.16.8 by @dependabot[bot] in https://github.com/armbian/imager/pull/187',
  ].join('\n');
  deepStrictEqual(releaseContributors(body), ['dependabot']);
});

test('people are found wherever they are named, each once', () => {
  const body = ['Thanks to @some-user.', '* fix(ui): close a gap by @maintainer in https://example.com/1', '@maintainer, (@third)'].join('\n');
  deepStrictEqual(releaseContributors(body), ['maintainer', 'some-user', 'third']);
});

test('an address and a word of code are not people', () => {
  deepStrictEqual(releaseContributors('Write to team@example.com about `@media` and @scope/pkg.'), []);
  deepStrictEqual(releaseContributors(null), []);
});
