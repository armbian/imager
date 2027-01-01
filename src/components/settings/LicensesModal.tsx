// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useCallback, useEffect, useId, useRef, useState, type KeyboardEvent, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ExternalLink, Loader2, SearchX, X } from 'lucide-react';
import { openExternal } from '../../hooks/useTauri';
import { useAsyncData } from '../../hooks/useAsyncData';
import { useErrorRetry } from '../../hooks/useErrorRetry';
import { useDialogFocus } from '../../hooks/useDialogFocus';
import { useModalExitAnimation } from '../../hooks/useModalExitAnimation';
import { EmptyState, ErrorDisplay, SearchBox } from '../shared';
import { UI } from '../../config';
import { filterProjects, getLicenses, licenseParagraphs } from '../../utils/licenses';
import type { LicensedProject, LicenseList } from '../../types';

interface LicensesModalProps {
  isOpen: boolean;
  onClose: () => void;
  /** WebKit does not focus a clicked button, so the opener is named instead of read from activeElement */
  returnFocusRef?: RefObject<HTMLElement | null>;
}

interface ProjectListProps {
  projects: LicensedProject[];
  selected: LicensedProject;
  onSelect: (project: LicensedProject) => void;
}

function ProjectList({ projects, selected, onSelect }: ProjectListProps) {
  const { t } = useTranslation();
  const uid = useId();
  const listRef = useRef<HTMLDivElement>(null);
  const groups = [
    { key: 'main', items: projects.filter(({ main }) => main) },
    { key: 'others', items: projects.filter(({ main }) => !main) },
  ].filter(({ items }) => items.length > 0);
  const ordered = groups.flatMap(({ items }) => items);

  const handleKeyDown = (event: KeyboardEvent) => {
    const at = ordered.indexOf(selected);
    const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: ordered.length - 1 }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    const project = ordered[Math.min(Math.max(next, 0), ordered.length - 1)];
    onSelect(project);
    listRef.current?.querySelector<HTMLElement>(`[data-project="${CSS.escape(project.name)}"]`)?.focus();
  };

  return (
    <div ref={listRef} className="licenses-modal__boards" role="listbox" aria-label={t('settings:licenses.title')} onKeyDown={handleKeyDown}>
      {groups.map(({ key, items }) => (
        <div key={key} role="group" aria-labelledby={`${uid}-${key}`} className="licenses-modal__group">
          <h3 id={`${uid}-${key}`} className="set-group__eyebrow">
            {t(`settings:licenses.group.${key}`)}
          </h3>
          {items.map((project) => {
            const active = project === selected;
            return (
              <button
                key={project.name}
                type="button"
                role="option"
                aria-selected={active}
                tabIndex={active ? 0 : -1}
                data-project={project.name}
                className={`licenses-modal__board${active ? ' is-active' : ''}`}
                onClick={() => onSelect(project)}
              >
                <span className="licenses-modal__board-text">
                  <span className="licenses-modal__board-name">{project.name}</span>
                  <small>{project.author}</small>
                </span>
              </button>
            );
          })}
        </div>
      ))}
    </div>
  );
}

function ProjectDetail({ project, texts }: { project: LicensedProject; texts: string[] }) {
  const { t } = useTranslation();
  return (
    <div className="licenses-modal__detail">
      <div className="licenses-modal__head">
        <div className="licenses-modal__head-text">
          <h3 className="licenses-modal__name">{project.name}</h3>
          <span className="licenses-modal__author">{project.author}</span>
        </div>
        <button type="button" className="btn btn-secondary btn-pill" onClick={() => openExternal(project.url)}>
          {t('settings:licenses.actions.openSource')}
          <ExternalLink size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
        </button>
      </div>
      <div className="licenses-modal__scroll" tabIndex={0} role="region" aria-label={project.name}>
        {project.licenses.map(({ name, libraries, text }, index, all) => (
          <section key={`${name}-${text}`} className="licenses-modal__license">
            {name !== all[index - 1]?.name && <h4>{t('settings:licenses.name', { name })}</h4>}
            {libraries.join() !== all[index - 1]?.libraries.join() && (
              <small>{t('settings:licenses.libraries', { libraries: libraries.join(', ') })}</small>
            )}
            {licenseParagraphs(texts[text]).map((paragraph, at) => (
              <p key={at}>{paragraph}</p>
            ))}
          </section>
        ))}
      </div>
    </div>
  );
}

function LicensesDialog({ onClose, returnFocusRef }: Omit<LicensesModalProps, 'isOpen'>) {
  const { t } = useTranslation();
  const titleId = useId();
  const { isExiting, handleClose } = useModalExitAnimation({ onClose });
  const dialogRef = useDialogFocus<HTMLDivElement>({ onEscape: handleClose, returnFocusRef });
  const { data, loading, error: loadError, reload } = useAsyncData<LicenseList>(getLicenses);
  const { error, retrying, retry } = useErrorRetry(loadError, loading, reload);
  const [query, setQuery] = useState('');
  const [chosen, setChosen] = useState<LicensedProject | null>(null);
  const motion = isExiting ? 'modal-exiting' : 'modal-entering';

  const found = data ? filterProjects(data.projects, query) : [];
  // The first of the list is the first of the main ones, whatever its place in the file.
  const selected = chosen && found.includes(chosen) ? chosen : (found.find(({ main }) => main) ?? found[0]);

  const focusSearch = useCallback(() => dialogRef.current?.querySelector<HTMLInputElement>('.search-input')?.focus(), [dialogRef]);
  const search = (value: string) => {
    setQuery(value);
    // The button that clears goes with the words, and would take the focus with it.
    if (!value) focusSearch();
  };

  // The field takes the place of the spinner after the dialog has already placed the focus.
  useEffect(() => {
    if (data) focusSearch();
  }, [data, focusSearch]);

  useEffect(() => {
    dialogRef.current?.querySelector('.licenses-modal__board.is-active')?.scrollIntoView({ block: 'nearest' });
  }, [query, dialogRef]);

  const renderBody = () => {
    if (error) {
      return (
        <div className="licenses-modal__state">
          <ErrorDisplay error={error} title={t('settings:licenses.failed')} retrying={retrying} onRetry={retry} />
        </div>
      );
    }
    if (loading || !data) {
      return (
        <div className="licenses-modal__state" role="status">
          <Loader2 size={UI.ICON_SIZE.MODAL} className="spinning" aria-hidden="true" />
          {t('common:loading')}
        </div>
      );
    }
    return (
      <div className="licenses-modal__split">
        <div className="licenses-modal__side">
          <SearchBox value={query} onChange={search} placeholder={t('settings:licenses.placeholder')} clearLabel={t('common:search.actions.clear')} />
          {selected && <ProjectList projects={found} selected={selected} onSelect={setChosen} />}
        </div>
        {selected ? (
          <ProjectDetail key={selected.name} project={selected} texts={data.texts} />
        ) : (
          <div className="licenses-modal__state">
            <EmptyState
              icon={SearchX}
              title={t('settings:licenses.empty')}
              hint={t('common:search.empty.hint')}
              action={{ label: t('common:search.actions.clear'), icon: X, onClick: () => search('') }}
            />
          </div>
        )}
      </div>
    );
  };

  // Portal to <body> so the fixed overlay escapes the transformed settings page.
  return createPortal(
    <div className={`modal-overlay is-blurred ${motion}`} onClick={handleClose}>
      <div
        ref={dialogRef}
        className={`modal licenses-modal ${motion}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}
      >
        <header className="licenses-modal__header">
          <h2 id={titleId}>{t('settings:licenses.title')}</h2>
          {data && <span className="licenses-modal__summary">{t('settings:licenses.count', { count: found.length })}</span>}
          <button type="button" className="modal-close licenses-modal__close" onClick={handleClose} aria-label={t('common:actions.close')}>
            <X size={UI.ICON_SIZE.MODAL} aria-hidden="true" />
          </button>
        </header>
        <div className="licenses-modal__body">{renderBody()}</div>
      </div>
    </div>,
    document.body,
  );
}

export function LicensesModal({ isOpen, ...dialog }: LicensesModalProps) {
  return isOpen ? <LicensesDialog {...dialog} /> : null;
}
