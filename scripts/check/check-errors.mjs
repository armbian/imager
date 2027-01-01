#!/usr/bin/env node
// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = process.argv[2] ?? fileURLToPath(new URL('../../', import.meta.url));
const CATALOG = 'catalog/errors.json';
const LOCALES = 'src/locales';
const ENGLISH = 'en';
// Twin of CatalogEntry in src/utils/appError.ts
const RECOVERIES = ['retry', 'back', 'chooseImage'];
const FIELDS = {
  area: (value) => ['device', 'image', 'profile', 'board', 'app'].includes(value),
  recovery: (value) => RECOVERIES.includes(value),
  localRecovery: (value) => value === undefined || RECOVERIES.includes(value),
  blamesImage: (value) => typeof value === 'boolean',
  params: (value) => value === undefined || (Array.isArray(value) && value.length > 0 && value.every((name) => typeof name === 'string')),
  raisedBy: (value) => value === undefined || value === 'interface',
};
const PLACEHOLDER = /\{\{\s*([^}\s]+)\s*\}\}/g;

const isWritten = (value) => typeof value === 'string' && value.trim() !== '';
const readJson = (path) => JSON.parse(readFileSync(join(ROOT, path), 'utf8'));
const languages = () => readdirSync(join(ROOT, LOCALES)).filter((name) => !name.startsWith('.')).sort();

/** The words of one language by code: the only place that knows how the locale files are laid out */
function errorTexts(language) {
  const { panel, screen, page, ...codes } = readJson(`${LOCALES}/${language}/errors.json`);
  return codes;
}

const problems = [];
const catalog = readJson(CATALOG);

for (const [code, entry] of Object.entries(catalog)) {
  for (const [field, accepts] of Object.entries(FIELDS)) {
    if (!accepts(entry[field])) problems.push(`${CATALOG}: ${code} has a wrong ${field}: ${JSON.stringify(entry[field])}`);
  }
  for (const field of Object.keys(entry)) {
    if (!(field in FIELDS)) problems.push(`${CATALOG}: ${code} has an unknown field ${field}`);
  }
}

for (const language of languages()) {
  const texts = errorTexts(language);
  for (const code of Object.keys(catalog)) {
    const { title, text, cause, steps, avoid } = texts[code] ?? {};
    for (const [field, value] of Object.entries({ title, text, cause })) if (!isWritten(value)) problems.push(`${language}: ${code} has no ${field}`);
    if (!Array.isArray(steps) || !steps.length || !steps.every(isWritten)) problems.push(`${language}: ${code} has no steps, or an empty one`);
    if (avoid && !(isWritten(avoid.order) && isWritten(avoid.reason))) problems.push(`${language}: ${code} warns without its order or its reason`);
  }
  for (const code of Object.keys(texts)) {
    if (!Object.hasOwn(catalog, code)) problems.push(`${language}: a text for ${code}, which is not in ${CATALOG}`);
  }
}

// check-locales.mjs compares the placeholders of the other languages with the English ones.
for (const [code, { text }] of Object.entries(errorTexts(ENGLISH))) {
  const shown = [...new Set([...String(text).matchAll(PLACEHOLDER)].map((match) => match[1]))].sort().join(', ');
  const given = [...(catalog[code]?.params ?? [])].sort().join(', ');
  if (code in catalog && shown !== given) problems.push(`${ENGLISH}: ${code} shows [${shown}] but its params are [${given}]`);
}

if (problems.length) {
  console.error(problems.join('\n'));
  console.error(`\n${problems.length} problem(s) in the error catalog`);
  process.exit(1);
}
console.log(`Error catalog OK: ${Object.keys(catalog).length} codes in ${languages().length} languages`);
