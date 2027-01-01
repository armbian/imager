// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useId, useMemo, useState, type RefObject } from 'react';
import { ExternalLink, Loader2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { LINKS, UI } from '../../config';
import { useAsyncData } from '../../hooks/useAsyncData';
import type { ErrorPictureView } from '../../hooks/useErrorPicture';
import { useErrorRetry } from '../../hooks/useErrorRetry';
import { getGithubRelease, getReleaseCover, openExternal, type GitHubRelease } from '../../hooks/useTauri';
import { formatDate } from '../../utils';
import { readReleaseNotes, releaseContributors, type ReleaseChange, type ReleasePage } from '../../utils/releaseNotes';
import { ErrorPicture } from './ErrorPicture';
import { ErrorWindow } from './ErrorWindow';
import { GitHubLogo } from './GitHubLogo';
import { SceneWindow } from './SceneWindow';
import { SideTabs } from './SideTabs';

interface ReleaseNotesDialogProps {
  version: string;
  onClose: () => void;
  returnFocusRef?: RefObject<HTMLElement | null>;
}

const SPEAKING: ErrorPictureView = { name: 'megaphone', pose: 'solved' };

/** Keeps its place while the picture comes, so the text under it does not move */
function ReleaseCover({ picture, version }: { picture: string | null; version: string }) {
  return <div className="release-notes__cover">{picture && <img src={picture} alt={version} />}</div>;
}

function ReleaseText({ page: { lead, html }, title }: { page: ReleasePage; title: string }) {
  return (
    <div className="release-notes__text">
      {lead && <div className="release-notes__lead" dangerouslySetInnerHTML={{ __html: lead }} />}
      {html && <h2>{title}</h2>}
      {html && <div dangerouslySetInnerHTML={{ __html: html }} />}
    </div>
  );
}

function ReleaseChanges({ changes, title }: { changes: ReleaseChange[]; title: string }) {
  return (
    <div className="release-notes__text">
      <h2>{title}</h2>
      <ul className="release-notes__changes">
        {changes.map(({ text, number }) => (
          <li key={number}>
            <span>{text}</span>
            <small>#{number}</small>
          </li>
        ))}
      </ul>
    </div>
  );
}

function ReleasePeople({ names }: { names: string[] }) {
  const { t } = useTranslation();
  return (
    <section className="release-notes__people">
      <h3>{t('updates:notes.contributors')}</h3>
      <div>
        {names.map((name) => (
          <button key={name} type="button" onClick={() => openExternal(`${LINKS.GITHUB}/${name}`)}>
            <img src={`${LINKS.GITHUB}/${name}.png`} alt="" loading="lazy" />
            {name}
          </button>
        ))}
      </div>
    </section>
  );
}

function ReleaseNotesWindow({ release, version, onClose, returnFocusRef, replaces }: ReleaseNotesDialogProps & { release: GitHubRelease | null; replaces: boolean }) {
  const { t, i18n } = useTranslation();
  const titleId = useId();
  const [current, setCurrent] = useState(0);
  // Here and not in its page, which is made again at every change of tab
  const { data: cover, error: coverError } = useAsyncData(async () => (release?.has_cover ? getReleaseCover(release.tag_name) : null), [release]);
  const body = release?.body ?? '';
  const { pages, changes } = useMemo(() => readReleaseNotes(body), [body]);
  const people = useMemo(() => releaseContributors(body), [body]);

  const tabs = pages.map(({ name, title, count }) => ({ label: name ? t(`updates:notes.pages.${name}`) : title, count }));
  if (changes.length > 0) tabs.push({ label: t('updates:notes.changes'), count: changes.length });
  const page = pages.at(current);

  return (
    <SceneWindow titleId={titleId} className="release-notes scene-split" onClose={onClose} returnFocusRef={returnFocusRef} replaces={replaces}>
      <aside className="scene-split__side">
        <div className="scene-split__figure">
          <ErrorPicture view={SPEAKING} />
        </div>
        <h2 id={titleId} className="release-notes__title">
          <span>{t('updates:notes.title')}</span> <strong>{version.replace(/^v/, '')}</strong>
        </h2>
        {release && <p className="release-notes__date">{formatDate(release.published_at, i18n.language, 'long')}</p>}
        {tabs.length > 1 && (
          <SideTabs
            labelledBy={titleId}
            current={current}
            onSelect={setCurrent}
            tabs={tabs.map(({ label, count }, i) => ({ key: String(i), label, value: count ? String(count) : undefined }))}
          />
        )}
        {release && (
          <button type="button" className="release-notes__web" onClick={() => openExternal(release.html_url)}>
            <GitHubLogo size={UI.ICON_SIZE.BUTTON} />
            <span>{t('updates:notes.actions.open')}</span>
            <ExternalLink size={UI.ICON_SIZE.CHEVRON} aria-hidden="true" />
          </button>
        )}
      </aside>

      {release ? (
        <div key={current} className="release-notes__page" tabIndex={0} role="region" aria-label={tabs.at(current)?.label ?? version}>
          {current === 0 && release.has_cover && !coverError && <ReleaseCover picture={cover} version={release.tag_name} />}
          {page && <ReleaseText page={page} title={tabs[current].label} />}
          {!page && changes.length > 0 && <ReleaseChanges changes={changes} title={tabs[current].label} />}
          {tabs.length === 0 && <p className="release-notes__text">{t('updates:notes.empty')}</p>}
          {current >= tabs.length - 1 && people.length > 0 && <ReleasePeople names={people} />}
        </div>
      ) : (
        <div className="scene-split__loading" role="status">
          <Loader2 size={UI.ICON_SIZE.FLASH_STAGE} className="spinning" aria-hidden="true" />
          {t('updates:notes.loading')}
        </div>
      )}
    </SceneWindow>
  );
}

function ReleaseNotesDialog(props: ReleaseNotesDialogProps) {
  const { data: release, loading, error: loadError, reload } = useAsyncData<GitHubRelease>(() => getGithubRelease(props.version), [props.version]);
  const { error, hasFailed, retrying, retry } = useErrorRetry(loadError, loading, reload);

  if (error) {
    const { onClose, returnFocusRef } = props;
    return <ErrorWindow error={error} retrying={retrying} onRetry={retry} onClose={onClose} returnFocusRef={returnFocusRef} webUrl={LINKS.RELEASES} />;
  }
  return <ReleaseNotesWindow release={release} replaces={hasFailed} {...props} />;
}

export function ReleaseNotesModal({ isOpen, ...dialog }: ReleaseNotesDialogProps & { isOpen: boolean }) {
  return isOpen ? <ReleaseNotesDialog {...dialog} /> : null;
}
