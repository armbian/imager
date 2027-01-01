// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { LICENSES } from '../config/constants';
import type { LicensedProject, LicenseList } from '../types';

export async function getLicenses(): Promise<LicenseList> {
  const response = await fetch(LICENSES.FILE);
  if (!response.ok) throw new Error(`${LICENSES.FILE}: ${response.status}`);
  const list: Partial<LicenseList> | null = await response.json();
  if (!list?.projects?.length || !list.texts?.length) throw new Error(`${LICENSES.FILE}: empty`);
  return { projects: list.projects, texts: list.texts };
}

/** Matches the project, its author and every library inside it. Names that begin with the words come first. */
export function filterProjects(projects: LicensedProject[], query: string): LicensedProject[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return projects;
  const rank = ({ name }: LicensedProject) => (name.toLowerCase() === needle ? 0 : name.toLowerCase().startsWith(needle) ? 1 : 2);
  return projects
    .filter(({ name, author, licenses }) =>
      [name, author, ...licenses.flatMap(({ libraries }) => libraries)].some((text) => text.toLowerCase().includes(needle)),
    )
    .sort((a, b) => rank(a) - rank(b));
}

const STARTS_ITS_OWN_LINE = /^\s*(?:[*\-•#=/]|\(?[\da-z]{1,3}[.)]\s|copyright\b|©)/i;

const COMMENT_MARKS = /^[ \t]*(?:\/\*+|\*+\/|\/\/+|\*(?=\s|$))[ \t]?|[ \t]*\*+\/[ \t]*$/gm;
const TITLE = /^(?:the )?[\w.]+ licen[sc]e(?: \([\w ]+\))?$/i;

/** Joins the lines a license was wrapped at, and leaves lists and rows of names as they are. The window has the title already. */
export function licenseParagraphs(text: string): string[] {
  const plain = text.replace(/\r/g, '');
  // A notice copied from the top of a source file, not a list with stars.
  const inComment = /^\s*(?:\/\*|\/\/)/.test(plain);
  return (inComment ? plain.replace(COMMENT_MARKS, '') : plain)
    .trim()
    .split(/\n\s*\n/)
    .map((block) =>
      block
        .split('\n')
        .map((line) => line.trimEnd())
        .reduce((joined, line, index, lines) => {
          if (index === 0) return line.trimStart();
          const wrapped = lines[index - 1].length >= LICENSES.WRAPPED_LINE_MIN && !STARTS_ITS_OWN_LINE.test(line);
          return `${joined}${wrapped ? ' ' : '\n'}${line.trimStart()}`;
        }, ''),
    )
    .filter((paragraph, index) => paragraph && !(index === 0 && TITLE.test(paragraph)));
}
