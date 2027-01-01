// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, strictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import type { SelectionStep } from '../../src/types';
import { pillVariables, returnPlace } from '../../src/utils/headerBar';
import type { StepStatus } from '../../src/utils/selectionSteps';

const board = (...done: SelectionStep[]) => (['manufacturer', 'board', 'image', 'device'] as const).map((key): StepStatus => ({ key, state: done.includes(key) ? 'done' : 'active' }));

for (const [name, steps, isEdl, place] of [
  ['nothing chosen yet', board(), false, 'manufacturer'],
  ['a manufacturer', board('manufacturer'), false, 'board'],
  ['a board', board('manufacturer', 'board'), false, 'image'],
  ['an image', board('manufacturer', 'board', 'image'), false, 'device'],
  ['an image for a Qualcomm board', board('manufacturer', 'board', 'image'), true, 'edlDevice'],
  ['everything, only the confirmation is left', board('manufacturer', 'board', 'image', 'device'), false, 'confirm'],
  ['everything, on a Qualcomm board', board('manufacturer', 'board', 'image', 'device'), true, 'confirm'],
  ['a file of the user', [{ key: 'image', state: 'readonly' }, { key: 'device', state: 'active' }], false, 'device'],
  ['the page without steps', [], false, 'home'],
] as const) {
  test(`the way back from Settings after ${name} leads to ${place}`, () => strictEqual(returnPlace([...steps], isEdl), place));
}

test('the pill covers the steps, then the way back up to the end of the gear', () => {
  deepStrictEqual(pillVariables({ left: 588, right: 60 }, 288, 48), {
    '--home-left': '-540px',
    '--home-right': '-60px',
    '--home-body': '10',
    '--back-left': '-240px',
    '--back-body': '5',
    '--steps-cut': '300px',
  });
});

test('a way back longer than the steps hides none of them', () => {
  strictEqual(pillVariables({ left: 200, right: 60 }, 288, 48)['--steps-cut'], '0px');
});

test('without steps the pill rests on the gear as a circle', () => {
  const pill = pillVariables({ left: 48, right: 0 }, 288, 48);
  deepStrictEqual([pill['--home-left'], pill['--home-right'], pill['--home-body']], ['0px', '0px', '0']);
});
