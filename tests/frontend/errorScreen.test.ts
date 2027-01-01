// SPDX-License-Identifier: GPL-2.0-or-later

import { deepStrictEqual, ok, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { UI } from '../../src/config/constants';
import { ERROR_GUIDE } from '../../src/config/errorGuide';
import { FIGURE_CLIPS, clipLength, figurePose, type FigureClips } from '../../src/config/errorMotion';
import catalog from '../../catalog/errors.json';
import errors from '../../src/locales/en/errors.json';
import type { Translate } from '../../src/types/i18n';
import { appError, errorLabel, errorWords } from '../../src/utils/appError';

const texts: Record<string, object> = errors;
const figures: [string, FigureClips][] = Object.entries(FIGURE_CLIPS);

test('every code of the catalog has a picture, and one icon for each step of its text', () => {
  deepStrictEqual(Object.keys(ERROR_GUIDE).sort(), Object.keys(catalog).sort());
  for (const [code, { steps }] of Object.entries(ERROR_GUIDE)) {
    ok(steps.length > 0 && steps.every(Boolean), code);
    const { steps: written }: { steps?: string[] } = texts[code] ?? {};
    strictEqual(steps.length, written?.length, code);
  }
});

test('a figure ends its movements where it rests, and starts the next ones from there', () => {
  for (const [name, clips] of figures) {
    for (const [clip, edge] of [['enter', -1], ['try', 0], ['try', -1], ['solve', 0]] as const) {
      for (const [move, { frames }] of Object.entries(clips[clip].tracks)) {
        const turns = frames.at(edge)?.transform?.replace('rotate(360deg)', 'none');
        strictEqual(turns, figurePose(clips, 'rest', move)?.transform ?? 'none', `${name} ${clip} ${move}`);
      }
    }
  }
});

test('a pressed Retry never waits longer than its limit', () => {
  for (const [name, { solve }] of figures) ok(clipLength(solve) <= UI.ERROR_SCREEN.SOLVE_MAX_MS, name);
});

const speak = (entry: unknown): Translate => (key: string, values: object = {}) => ('returnObjects' in values ? (entry as string) : key);

test('an error with only its text has the general title and no guide', () => {
  const words = errorWords(appError('UNKNOWN'), speak({ text: 'Something' }));
  deepStrictEqual(words, { title: 'flash:stage.error', text: 'errors:UNKNOWN.text', guide: null });
  strictEqual(errorWords(appError('UNKNOWN'), speak('errors:UNKNOWN')).guide, null, 'a code without any text');
});

test('an error with all its words has a guide', () => {
  const avoid = { order: 'Not yet', reason: 'It is incomplete' };
  const { title, guide } = errorWords(appError('WRITE_FAILED'), speak({ title: 'Stopped', text: '', cause: 'Why', steps: ['One'], avoid }));
  strictEqual(title, 'Stopped');
  deepStrictEqual(guide, { cause: 'Why', steps: ['One'], avoid });
});

test('the code to quote is written as in the log', () => {
  strictEqual(errorLabel({ ...appError('NO_SPACE'), params: { needed: 2, available: 1 }, reference: '7K3M2P' }), '[NO_SPACE:2:1] ref 7K3M2P');
});
