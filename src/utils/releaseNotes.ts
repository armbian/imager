// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { RELEASE_BOTS } from '../config/constants';

const GITHUB_ISSUE_URL = / https:\/\/github\.com\/[^/]+\/[^/]+\/(?:pull|issues)\/(\d+)/g;
const GITHUB_ISSUE_LINK = /\[[^\]]+\]\(https:\/\/github\.com\/[^/]+\/[^/]+\/(?:pull|issues)\/(\d+)\)/g;
const FULL_CHANGELOG = /\*{0,2}Full Changelog\*{0,2}: https:\/\/github\.com\/[^\s]+/gi;
const MARKS = /\*\*|`/g;
const LIST_ITEM = /^\s*[-*]\s+/;
// `- **SSH keys:** the app downloads them` reads as a small title with its text
const NAMED_ITEM = /^\*\*([^*:]+):\*\*\s+(\S)(.*)$/;
// GitHub writes these two lists by itself, after what a person wrote
const CHANGES_TITLE = "## What's Changed";
const NEWCOMERS_TITLE = '## New Contributors';
const CHANGE = /^\*\s+(?:\w+(?:\([^)]*\))?!?:\s*)?(\S.*?)\s+by @\S+\s+in\s+\S+\/(\d+)\s*$/;
// A library is written the same way, `@types/node`, and so is the end of an address.
const MENTION = /(?:^|[^\w`/.@-])@([a-z\d][a-z\d-]*)(?![\w/-]|\[bot\])/gi;

function escapeHtml(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
}

function formatInline(text: string): string {
  return (
    escapeHtml(
      text
        .replace(GITHUB_ISSUE_URL, ' #PR$1 ')
        .replace(GITHUB_ISSUE_LINK, '#PR$1')
    )
      .replace(/#PR(\d+)/g, '<span class="pr-number">#$1</span>')
      .replace(/\*\*(.*?)\*\*/g, '<strong>$1</strong>')
      .replace(/\*([^*]+)\*/g, '<em>$1</em>')
      .replace(/`([^`]+)`/g, '<code>$1</code>')
      .replace(/\[([^\]]+)\]\(https:\/\/github\.com\/[^)]+\)/g, '$1')
      .replace(/https:\/\/github\.com\/[^\s]+/g, '')
      .replace(/,\s*$/g, '')
      .replace(/\s+/g, ' ')
      .trim()
      // GitHub links collapse to their text; other external links stay clickable
      .replace(
        /\[([^\]]+)\]\((?!https?:\/\/github\.com)(https?:\/\/[^)]+)\)/g,
        '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>'
      )
  );
}

function formatListItem(text: string): string {
  const named = text.match(NAMED_ITEM);
  if (!named) return `<li>${formatInline(text)}</li>`;
  const [, name, first, rest] = named;
  return `<li class="is-named"><strong>${escapeHtml(name)}</strong>${formatInline(first.toUpperCase() + rest)}</li>`;
}

interface Chapter {
  title: string;
  html: string;
}

/** Renders a GitHub release body (markdown subset) to HTML, apart for each `##`; everything taken from the body is escaped. */
function readChapters(body: string): { lead: string; chapters: Chapter[] } {
  const chapters: Chapter[] = [];
  let lead = '';
  let html = '';
  let inList = false;
  let inCodeBlock = false;

  const closeChapter = () => {
    const chapter = chapters.at(-1);
    if (chapter) chapter.html = html;
    else lead = html;
    html = '';
  };

  const closeList = () => {
    if (inList) html += '</ul>';
    inList = false;
  };

  for (const line of body.split('\n')) {
    if (line.trim().startsWith('```')) {
      inCodeBlock = !inCodeBlock;
      continue;
    }
    if (inCodeBlock) {
      html += `<div class="code-block">${escapeHtml(line)}</div>`;
      continue;
    }
    if (LIST_ITEM.test(line)) {
      if (!inList) html += '<ul>';
      inList = true;
      html += formatListItem(line.replace(LIST_ITEM, ''));
      continue;
    }
    closeList();
    // Blocks carry their own spacing, so blank lines add nothing
    if (line.trim() === '') continue;
    if (line.startsWith('## ')) {
      closeChapter();
      chapters.push({ title: line.slice(3).replace(MARKS, '').trim(), html: '' });
    } else if (line.startsWith('### ')) {
      html += `<h3>${escapeHtml(line.slice(4))}</h3>`;
    } else {
      // A line that was only a GitHub link formats to nothing
      const text = formatInline(line);
      if (text) html += `<p>${text}</p>`;
    }
  }

  closeList();
  closeChapter();
  return { lead, chapters };
}

export interface ReleaseChange {
  text: string;
  number: string;
}

/** The titles of the template in .github/RELEASE_NOTES_TEMPLATE.md, which the app says in its own language */
const PAGE_OF_TITLE = {
  Highlights: 'highlights',
  'What changes when you update': 'update',
  Fixes: 'fixes',
} as const;

export type ReleasePageName = (typeof PAGE_OF_TITLE)[keyof typeof PAGE_OF_TITLE];

export interface ReleasePage {
  /** Null for a title that is not of the template, as in the older releases */
  name: ReleasePageName | null;
  title: string;
  /** What the release is about, on the first page only */
  lead: string;
  html: string;
  /** How many things it tells */
  count: number;
}

export interface ReleaseNotes {
  pages: ReleasePage[];
  /** The list GitHub generated, one entry for each pull request */
  changes: ReleaseChange[];
}

/** Null when an entry is written in another way: then the whole list belongs to the text */
function setListsApart(lines: string[]): { written: string[]; changes: ReleaseChange[] } | null {
  const written: string[] = [];
  const changes: ReleaseChange[] = [];
  let title = '';
  for (const line of lines) {
    if (line === CHANGES_TITLE || line === NEWCOMERS_TITLE) {
      title = line;
    } else if (title && line.trim() && !LIST_ITEM.test(line)) {
      // Somebody wrote on after the list
      title = '';
      written.push(line);
    } else if (!title) {
      written.push(line);
    } else if (title === CHANGES_TITLE && line.trim()) {
      const change = line.match(CHANGE);
      if (!change) return null;
      const [, text, number] = change;
      changes.push({ text: text[0].toUpperCase() + text.slice(1), number });
    }
  }
  return { written, changes };
}

const countOf = (tag: string, html: string): number => html.split(`<${tag}>`).length + html.split(`<${tag} `).length - 2;

function toPage({ title, html }: Chapter, lead: string): ReleasePage {
  const name = Object.entries(PAGE_OF_TITLE).find(([known]) => known.toLowerCase() === title.toLowerCase())?.[1] ?? null;
  // A highlight has a title of its own; elsewhere the titles only put the items in order
  const [first, second] = name === 'highlights' ? ['h3', 'li'] : ['li', 'h3'];
  return { name, title, lead, html, count: countOf(first, html) || countOf(second, html) };
}

/** What a person wrote, a page for each chapter, apart from the list GitHub adds */
export function readReleaseNotes(body: string): ReleaseNotes {
  const text = body.replace(/\r/g, '').replace(FULL_CHANGELOG, '');
  const apart = setListsApart(text.split('\n'));
  const { lead, chapters } = readChapters(apart ? apart.written.join('\n') : text);
  if (lead && chapters.length === 0) chapters.push({ title: 'Highlights', html: '' });
  return { pages: chapters.map((chapter, i) => toPage(chapter, i === 0 ? lead : '')), changes: apart?.changes ?? [] };
}

/** The people a release body mentions, each once, sorted */
export function releaseContributors(body: string | null): string[] {
  const names = [...(body ?? '').matchAll(MENTION)].map(([, name]) => name);
  return [...new Set(names)].filter((name) => !RELEASE_BOTS.includes(name.toLowerCase())).sort();
}
