// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { deepStrictEqual, rejects } from 'node:assert/strict';
import { test } from 'node:test';
import type { LicensedProject } from '../../src/types';
import { filterProjects, getLicenses, licenseParagraphs } from '../../src/utils/licenses';

const react: LicensedProject = {
  name: 'react',
  author: 'Meta Platforms, Inc.',
  url: 'https://github.com/facebook/react',
  main: true,
  licenses: [{ name: 'MIT', libraries: ['react 19.2.2', 'scheduler 0.27.0'], text: 0 }],
};
const qdl: LicensedProject = { name: 'qdl', author: 'Konrad Dybcio', url: 'https://github.com/qualcomm/qdlrs', main: true, licenses: [{ name: 'BSD', libraries: ['qdl 0.1.1'], text: 1 }] };

for (const [query, found] of [
  ['', ['react', 'qdl']],
  ['  ', ['react', 'qdl']],
  ['REACT', ['react']],
  ['konrad', ['qdl']],
  ['scheduler', ['react']],
  ['nothing like this', []],
] as const) {
  test(`searching "${query}" finds ${found.join(' and ') || 'nothing'}`, () => {
    deepStrictEqual(filterProjects([react, qdl], query).map(({ name }) => name), found);
  });
}

test('the library with that very name comes first, then the names that begin with it', () => {
  const [parser, rings, ring] = ['parsering', 'rings', 'ring'].map((name) => ({ ...qdl, name }));
  deepStrictEqual(filterProjects([parser, rings, ring], 'ring').map(({ name }) => name), ['ring', 'rings', 'parsering']);
});

test('a title the window already shows is left out, a first line with more in it stays', () => {
  deepStrictEqual(licenseParagraphs('The MIT License (MIT)\n\nCopyright Ada'), ['Copyright Ada']);
  deepStrictEqual(licenseParagraphs('MIT License\nCopyright Ada\n\nPermission'), ['MIT License\nCopyright Ada', 'Permission']);
});

test('lines wrapped by the author of the text are joined', () => {
  deepStrictEqual(
    licenseParagraphs('Permission is hereby granted, free of charge, to any person obtaining a copy\r\nof this software.\n\n\nThe end.\n'),
    ['Permission is hereby granted, free of charge, to any person obtaining a copy of this software.', 'The end.'],
  );
});

test('a heading and rows of names stay on their own lines', () => {
  const names = 'The MIT License\nCopyright (c) 2014-2020 The first of many people who wrote this library\nCopyright (c) 2021 Another person';
  deepStrictEqual(licenseParagraphs(names), [names]);
});

for (const [kind, text] of [
  ['block', '/* Copyright (c) 2015, Ada\n *\n * Permission to use, copy, modify, and distribute this software for any\n * purpose is granted. */'],
  ['line', '// Copyright (c) 2015, Ada\n//\n// Permission to use, copy, modify, and distribute this software for any\n// purpose is granted.'],
] as const) {
  test(`a notice taken from a ${kind} comment is shown without its marks`, () => {
    deepStrictEqual(licenseParagraphs(text), ['Copyright (c) 2015, Ada', 'Permission to use, copy, modify, and distribute this software for any purpose is granted.']);
  });
}

test('a list written with stars keeps them', () => {
  deepStrictEqual(licenseParagraphs('Conditions:\n* keep the notice\n* keep the list'), ['Conditions:\n* keep the notice\n* keep the list']);
});

test('the points of a list stay on their own lines', () => {
  deepStrictEqual(
    licenseParagraphs('1. Redistributions of source code must retain the above copyright\n   notice.\n2. Redistributions in binary form must reproduce the above copyright notice'),
    ['1. Redistributions of source code must retain the above copyright notice.\n2. Redistributions in binary form must reproduce the above copyright notice'],
  );
});

for (const [kind, body] of [['an empty object', '{}'], ['nothing', 'null'], ['no projects', '{"projects":[],"texts":["MIT"]}'], ['no texts', '{"projects":[{}],"texts":[]}']]) {
  test(`a file with ${kind} is an error, not an empty window`, async (context) => {
    context.mock.method(globalThis, 'fetch', async () => new Response(body));
    await rejects(getLicenses(), /empty/);
  });
}
