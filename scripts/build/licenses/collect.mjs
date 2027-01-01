// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Turns what cargo-about and Vite report into the list the app shows: one project for each repository.

const LICENSE_NAMES = {
  'Apache-2.0': 'Apache 2.0',
  'Apache-2.0 WITH LLVM-exception': 'Apache 2.0',
  'BSD-2-Clause': 'BSD',
  'BSD-3-Clause': 'BSD',
  'BSL-1.0': 'Boost 1.0',
  'CC-BY-4.0': 'CC BY 4.0',
  'CC0-1.0': 'CC0 1.0',
  'CDLA-Permissive-2.0': 'CDLA Permissive 2.0',
  'LGPL-2.0-or-later': 'LGPL 2.0',
  'MPL-2.0': 'MPL 2.0',
  'Unicode-3.0': 'Unicode 3.0',
};
const NOTICE = /^\W*(?:copyright|©)\s*(?:\(c\)|©)?\s*(?:\d{4}(?:[\d,\s\u2013-]*(?:present)?,?\s+|\W*$))?(?:\(c\)|©)?\s*(?:by\s+)?(.+)$/i;
const NOT_A_HOLDER = /[<[{]|\b(?:holders?|notices?|licen[sc]es?|own(?:er|ed|ership)|statements?|law|interest)\b/i;
const PLACEHOLDER = /^(.*copyright.*?)<year>\s+(?:<copyright holders>|<owner>|<name of author>)\.?/im;
const HOLDER_MAX = 70;
const HOLDERS_MAX = 2;

const withoutMail = (name) => name.replace(/\s*[(<][^)>]*@[^)>]*[)>]/g, '');

export function holderIn(text) {
  for (const line of text.split('\n')) {
    const name = NOTICE.exec(line.trim())?.[1];
    if (!name) continue;
    const holder = withoutMail(name).replace(/\s*all rights reserved\.?/i, '').replace(/^[\s,.*]+|[\s,*]+$/g, '').replace(/(?<!Inc|Ltd|Co)\.$/, '');
    if (/\p{L}{2}/u.test(holder) && holder.length <= HOLDER_MAX && !NOT_A_HOLDER.test(holder)) return holder;
  }
  return '';
}

export function repositoryPage(repository) {
  const address = typeof repository === 'string' ? repository : (repository?.url ?? '');
  const short = /^(?:github:)?([\w.-]+\/[\w.-]+)$/.exec(address);
  const [, host, path] = short ? [null, 'github.com', short[1]] : (/([\w.-]+\.\w+)[/:]([\w.-]+\/[\w.-]+)/.exec(address) ?? []);
  return host ? `https://${host}/${path.replace(/\.git$/, '')}` : '';
}

/** A standard text names nobody: put who wrote the library where the template leaves room. */
export function signed(text, author) {
  return text.replace(PLACEHOLDER, (_, before) => `${before}${author}`);
}

/** A package under two licenses can bring the file of the other one, or a list of facts in place of the text. */
export const mitText = (...texts) => texts.find((text) => /permission is hereby granted, free of charge/i.test(text ?? '')) ?? '';

export function rustLibraries({ licenses }, ours) {
  return licenses.flatMap(({ id, text, used_by: users }) =>
    users.filter(({ crate }) => !ours.has(crate.name)).map(({ crate }) => ({
      name: crate.name,
      version: crate.version,
      license: id,
      text,
      author: (crate.authors ?? []).slice(0, 2).map((name) => withoutMail(name).trim()).join(', ') || holderIn(text),
      url: repositoryPage(crate.repository) || `https://crates.io/crates/${crate.name}`,
    })),
  );
}

const byName = (a, b) => a.name.replace(/^@/, '').localeCompare(b.name.replace(/^@/, ''), 'en') || a.version.localeCompare(b.version, 'en', { numeric: true });

/** The name people know: a library the app asks for by itself, without a scope, the shortest. */
function face(libraries, direct) {
  const rank = ({ name }) => [direct.has(name) ? 0 : 1, name.startsWith('@') ? 1 : 0, name.length];
  return [...libraries].sort((a, b) => {
    const [x, y] = [rank(a), rank(b)];
    return x[0] - y[0] || x[1] - y[1] || x[2] - y[2] || byName(a, b);
  })[0];
}

export function projectsOf(libraries, direct) {
  const missing = libraries.filter(({ text }) => !text?.trim()).map(({ name }) => name);
  if (missing.length) throw new Error(`No license text for: ${missing.join(', ')}`);

  const texts = [];
  const indexOf = (text) => (texts.includes(text) ? texts.indexOf(text) : texts.push(text) - 1);
  const sorted = [...libraries].sort(byName);
  // Two versions of one library can name two repositories, when it has moved: the newest wins.
  const home = new Map(sorted.map(({ name, url }) => [name, url]));
  const repositories = Map.groupBy(sorted, ({ name }) => home.get(name).toLowerCase());

  const projects = [...repositories.values()].map((members) => {
    const { name } = face(members, direct);
    const url = home.get(name);
    const known = members.filter(({ author }) => author);
    const named = known.filter((member) => member.name === name);
    const holders = new Set((named.length ? named : known).map(({ author }) => author));
    // Files taken from many projects name many holders, and none of them wrote the library.
    const author = holders.size > 0 && holders.size <= HOLDERS_MAX ? [...holders][0] : `${name} contributors`;
    const licenses = new Map();
    for (const { license, text, name: library, version } of members) {
      const shown = signed(text.trim(), author);
      const key = `${license}\n${shown}`;
      const entry = licenses.get(key) ?? { name: LICENSE_NAMES[license] ?? license, libraries: [], text: indexOf(shown) };
      const label = `${library} ${version}`;
      if (!entry.libraries.includes(label)) entry.libraries.push(label);
      licenses.set(key, entry);
    }
    return { name, author, url, main: members.some((member) => direct.has(member.name)), licenses: [...licenses.values()] };
  });
  return { projects: projects.sort((a, b) => a.name.replace(/^@/, '').localeCompare(b.name.replace(/^@/, ''), 'en')), texts };
}

/** The page and the backend always have libraries: half a list is a mistake of the build, never something to ship. */
export function listOf(halves, direct) {
  for (const [half, libraries] of Object.entries(halves)) if (!libraries.length) throw new Error(`No licenses for the ${half} libraries`);
  return projectsOf(Object.values(halves).flat(), direct);
}
