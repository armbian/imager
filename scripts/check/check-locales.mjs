#!/usr/bin/env node
// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = process.argv[2] ?? fileURLToPath(new URL('../../', import.meta.url));
const LOCALES = join(ROOT, 'src', 'locales');
const BASE = 'en';
const PLACEHOLDER = /\{\{\s*([^}\s]+)\s*\}\}/g;
const PLURAL = /_(zero|one|two|few|many|other)$/;
// Counts the app can show. French and Spanish have one more form, for a million.
const HIGHEST_COUNT = 200;

const sources = readdirSync(join(ROOT, 'src'), { recursive: true }).map(String).filter((name) => /\.tsx?$/.test(name)).sort()
  .map((name) => ({ path: `src/${name.replaceAll('\\', '/')}`, text: withoutComments(readFileSync(join(ROOT, 'src', name), 'utf8')) }));
const code = sources.map(({ text }) => text).join('\n');

const CODES = Object.keys(JSON.parse(readFileSync(join(ROOT, 'catalog', 'errors.json'), 'utf8')));
const STEPS = ['name', 'network', 'user', 'locale', 'access', 'review'];
const PREP_STAGE = code.match(/const FLASH_PREP_STAGE = \{([^}]*)\}/)?.[1] ?? '';
const STAGES = quoted((code.match(/type FlashStage =([^;]*);/)?.[1] ?? '')
  .replace(/typeof FLASH_PREP_STAGE\.(\w+)/g, (_, name) => PREP_STAGE.match(new RegExp(`\\b${name}: ('\\w+')`))?.[1] ?? name));
const SETTINGS = [...new Set([...code.matchAll(/\btextGroup: '(\w+)'/g)].map((match) => match[1]))];
const PANELS = ['server', 'network', 'other', 'devices', 'edl'];

// Keys the code composes at run time: for each star, what can stand in its place.
const COMPOSED = {
  'updates:notes.pages.*': [['highlights', 'update', 'fixes']],
  'errors:*': [CODES],
  'errors:*.text': [CODES],
  'errors:panel.*.title': [PANELS],
  'errors:panel.*.hint': [PANELS],
  'flash:cancelled.*': [['beforeWrite', 'duringWrite', 'device']],
  'flash:stage.*': [STAGES],
  'profiles:*': [[
    'address.required', 'address.invalid', 'address.reserved', 'netmask.required', 'netmask.invalid',
    'gateway.invalid', 'gateway.unreachable', 'gateway.sameAsAddress', 'dns.invalid',
  ]],
  'profiles:*.label': [['address', 'netmask', 'gateway', 'dns']],
  'profiles:blocked.*.*': [['create', 'save'], ['name', 'board', 'empty', 'fix']],
  'profiles:step.*.label': [STEPS],
  'profiles:step.*.title': [STEPS],
  'profiles:step.*.hint': [STEPS],
  'profiles:username.*': [['required', 'pattern', 'tooLong', 'reserved']],
  'profiles:warning.*': [['notReady', 'passwordsStay', 'noZsh']],
  'select:image.group.*': [['desktop', 'minimal', 'apps', 'rolling']],
  'select:image.kind.*': [['recommended', 'stable', 'rolling', 'apps', 'barebone']],
  'settings:*.title': [['general', 'writing', 'profiles', 'downloads', 'about']],
  'settings:*.saved': [SETTINGS],
  'settings:*.failed': [[...SETTINGS, 'setting']],
  'settings:back.*': [['manufacturer', 'board', 'image', 'device', 'edlDevice', 'confirm', 'home']],
  'settings:licenses.group.*': [['main', 'others']],
  'settings:motion.options.*': [['full', 'reduce', 'auto']],
  'settings:theme.options.*': [['light', 'dark', 'auto']],
};

const errors = [];

/** A key named in a comment is not a use. The lines stay, so a problem keeps its line number. */
function withoutComments(text) {
  return text.replace(/\/\*[\s\S]*?\*\//g, (comment) => comment.replace(/[^\n]/g, '')).replace(/(^|\s)\/\/.*$/gm, '$1');
}

function quoted(text) {
  return [...text.matchAll(/'([^']*)'/g)].map((match) => match[1]);
}

function flatten(node, prefix = '') {
  return Object.entries(node).flatMap(([key, value]) =>
    value !== null && typeof value === 'object' ? flatten(value, `${prefix}${key}.`) : [[prefix + key, String(value)]]);
}

const placeholders = (text) => [...text.matchAll(PLACEHOLDER)].map((match) => match[1]).sort().join(', ');

function load(language, file) {
  try {
    return new Map(flatten(JSON.parse(readFileSync(join(LOCALES, language, `${file}.json`), 'utf8'))));
  } catch (error) {
    errors.push(`${language}/${file}.json: ${error.code === 'ENOENT' ? 'the file is missing' : `invalid JSON (${error.message})`}`);
    return null;
  }
}

function filesOf(language) {
  return readdirSync(join(LOCALES, language)).filter((name) => name.endsWith('.json')).map((name) => name.slice(0, -'.json'.length)).sort();
}

/** The plural forms a language needs for the counts the app shows */
function pluralForms(language) {
  const rules = new Intl.PluralRules(language);
  const counts = Array.from({ length: HIGHEST_COUNT + 1 }, (_, count) => rules.select(count));
  return [...new Set([...counts, 'other'])];
}

const entries = readdirSync(LOCALES, { withFileTypes: true });
for (const { name } of entries.filter((entry) => entry.isFile() && entry.name.endsWith('.json'))) {
  errors.push(`${name}: texts live in a folder for each language, such as ${BASE}/common.json`);
}
const languages = entries.filter((entry) => entry.isDirectory()).map((entry) => entry.name).sort();
const files = filesOf(BASE);

// For each file, the name the code writes and its English forms: '' for a plain text, one and other for a count
const english = new Map(files.map((file) => {
  const names = new Map();
  for (const [key, text] of load(BASE, file) ?? []) {
    const name = key.replace(PLURAL, '');
    names.set(name, { ...names.get(name), [key.match(PLURAL)?.[1] ?? '']: text });
  }
  return [file, names];
}));

for (const language of languages) {
  const forms = pluralForms(language);
  for (const file of filesOf(language)) if (!english.has(file)) errors.push(`${language}/${file}.json: ${BASE} has no such file`);
  for (const [file, names] of english) {
    const texts = load(language, file);
    if (!texts) continue;
    const at = `${language}/${file}.json`;
    const expected = new Set();
    for (const [name, inEnglish] of names) {
      const isPlural = !('' in inEnglish);
      const missing = [];
      for (const form of isPlural ? forms : ['']) {
        const key = form ? `${name}_${form}` : name;
        const model = placeholders(inEnglish[form] ?? inEnglish.other ?? '');
        expected.add(key);
        if (!texts.has(key)) missing.push(form);
        else if (placeholders(texts.get(key)) !== model) errors.push(`${at}: ${key} has the values [${placeholders(texts.get(key))}], ${BASE} has [${model}]`);
      }
      if (missing.length) errors.push(`${at}: ${name} ${isPlural ? `needs the plural ${missing.map((form) => `_${form}`).join(', ')}` : 'is missing'}`);
    }
    for (const key of texts.keys()) {
      if (expected.has(key)) continue;
      const inEnglish = PLURAL.test(key) ? names.get(key.replace(PLURAL, '')) : undefined;
      const reason = !inEnglish ? `not in ${BASE}` : '' in inEnglish ? `a plural, ${BASE} has one text only` : 'a plural this language never shows, remove it';
      errors.push(`${at}: ${key} is ${reason}`);
    }
  }
}

const known = new Set([...english].flatMap(([file, names]) => [...names.keys()].map((name) => `${file}:${name}`)));
const used = new Set();
function use(name, where) {
  // The code of an error is read whole: its title, its steps and the rest are all used.
  const inside = [...known].filter((key) => key.startsWith(`${name}.`));
  if (known.has(name) || inside.length) for (const key of [name, ...inside]) used.add(key);
  else errors.push(`${where}: ${name} is in no file of ${BASE}/`);
}

const FILE = `(?:${files.join('|')})`;
const LITERAL = new RegExp(`(['"\`])(${FILE}:[\\w.]*)\\1`, 'g');
const TEMPLATE = new RegExp(`\`(${FILE}:(?:[^\`$]|\\$\\{[^}]*\\})*\\$\\{[^}]*\\}[^\`]*)\``, 'g');
const WITH_A_DOT = new RegExp(`(['"\`])(${FILE})\\.([\\w.]+)\\1`, 'g');
const WITHOUT_A_FILE = /(?:\bt\(\s*|\bi18nKey=)(['"`])([^'"`:$]*)\1/g;

const composed = new Set();
for (const { path, text } of sources) {
  const at = (match) => `${path}:${text.slice(0, match.index).split('\n').length}`;
  for (const match of text.matchAll(LITERAL)) use(match[2], at(match));
  for (const match of text.matchAll(TEMPLATE)) {
    const pattern = match[1].replace(/\$\{[^}]*\}/g, '*');
    if (pattern in COMPOSED) composed.add(pattern);
    else errors.push(`${at(match)}: ${pattern} is composed at run time, say in COMPOSED of check-locales.mjs what it can be`);
  }
  for (const match of text.matchAll(WITHOUT_A_FILE)) errors.push(`${at(match)}: '${match[2]}' does not name its file, as in 'common:loading'`);
  for (const match of text.matchAll(/\bt\(\s*`\$\{/g)) errors.push(`${at(match)}: a composed key starts with its file, as in \`settings:back.\${place}\``);
  for (const match of text.matchAll(/\bt\([^()?]*\?([^()]*)\)/g)) {
    for (const key of quoted(match[1])) if (/^\w+\.[\w.]+$/.test(key)) errors.push(`${at(match)}: '${key}' does not name its file, as in 'common:loading'`);
  }
  for (const match of text.matchAll(WITH_A_DOT)) {
    if (known.has(`${match[2]}:${match[3]}`)) errors.push(`${at(match)}: write ${match[2]}:${match[3]}, with a colon after the file`);
  }
}

for (const [pattern, choices] of Object.entries(COMPOSED)) {
  if (!composed.has(pattern)) errors.push(`check-locales.mjs: no code composes ${pattern} any more, take it out of COMPOSED`);
  for (const value of choices.flat()) {
    if (choices[0] !== CODES && !code.includes(`'${value}'`)) errors.push(`check-locales.mjs: no code writes '${value}' any more, take it out of ${pattern}`);
  }
  const names = choices.reduce((all, values) => all.flatMap((name) => values.map((value) => name.replace('*', value))), [pattern]);
  for (const name of names) use(name, `check-locales.mjs, ${pattern}`);
}
for (const name of known) if (!used.has(name)) errors.push(`${BASE}/${name.replace(':', '.json: ')} is used by no code, remove it from every language`);

if (errors.length > 0) {
  console.error(errors.join('\n'));
  console.error(`\n${errors.length} problem(s) in the texts`);
  process.exit(1);
}
console.log(`Texts OK: ${languages.length} languages, ${files.length} files, ${known.size} texts, each used and each there in every form`);
