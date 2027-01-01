// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

import { useId, useRef, useState, type ComponentType } from 'react';
import { useTranslation } from 'react-i18next';
import { getVersion } from '@tauri-apps/api/app';
import {
  Bug,
  ChevronRight,
  CircleCheck,
  Download,
  ExternalLink,
  FileText,
  Globe,
  Heart,
  Loader2,
  QrCode,
  RefreshCw,
  ScrollText,
  TriangleAlert,
  Upload,
  Users,
} from 'lucide-react';
import { getSystemInfo, openExternal } from '../../hooks/useTauri';
import { getDeveloperMode, setDeveloperMode } from '../../hooks/useSettings';
import { useAsyncData } from '../../hooks/useAsyncData';
import { useErrorRetry } from '../../hooks/useErrorRetry';
import { useLogShare } from '../../hooks/useLogShare';
import { useSettingToggle } from '../../hooks/useSettingToggle';
import { useUpdate } from '../../contexts/UpdateContext';
import { ErrorDisplay, ReleaseNotesModal, UpdateProgressBar } from '../shared';
import { SettingsGroup, SettingsRow, ToggleRow } from './controls';
import { LicensesModal } from './LicensesModal';
import { LogsModal } from './LogsModal';
import { GitHubLogo } from '../shared/GitHubLogo';
import { LogShareModal } from '../shared/LogShareModal';
import { LINKS, PLATFORM_LABEL, SETTINGS, UI } from '../../config/constants';
import { displayUrl } from '../../utils';
import armbianLogo from '../../../src-tauri/icons/icon.png';

interface AboutLink {
  icon: ComponentType<{ size?: number }>;
  labelKey: string;
  url: string;
  subKey?: string;
}

const ABOUT_LINKS: readonly AboutLink[] = [
  { icon: Globe, labelKey: 'settings:links.website', url: LINKS.WEBSITE },
  { icon: ScrollText, labelKey: 'settings:links.documentation', url: LINKS.DOCS },
  { icon: Users, labelKey: 'settings:links.forum', url: LINKS.FORUM },
  { icon: GitHubLogo, labelKey: 'settings:links.repository', url: LINKS.GITHUB_REPO },
  { icon: Bug, labelKey: 'settings:links.issues', url: LINKS.ISSUES, subKey: 'settings:links.issuesHint' },
  { icon: Heart, labelKey: 'settings:links.donate', url: LINKS.DONATE },
];

function UpdateStatus() {
  const { t } = useTranslation();
  const { recheck, checking, checkState } = useUpdate();

  if (checking) {
    return (
      <div className="about-page__status" role="status">
        <span className="about-page__status-text">
          <Loader2 size={16} className="spinning" aria-hidden="true" />
          {t('updates:check.loading')}
        </span>
      </div>
    );
  }

  const status =
    checkState === 'failed' ? (
      <span className="about-page__status-text is-warn">
        <TriangleAlert size={16} aria-hidden="true" />
        {t('updates:check.failed')}
      </span>
    ) : checkState === 'done' ? (
      <span className="about-page__status-text is-ok">
        <CircleCheck size={16} aria-hidden="true" />
        {t('updates:check.current')}
      </span>
    ) : (
      <span className="about-page__status-text">{t('updates:check.never')}</span>
    );

  return (
    <div className="about-page__status" role="status">
      {status}
      <button type="button" className="btn btn-secondary btn-pill" onClick={() => recheck()}>
        <RefreshCw size={16} aria-hidden="true" />
        {t(checkState === 'unchecked' ? 'updates:check.actions.start' : 'updates:check.actions.repeat')}
      </button>
    </div>
  );
}

function UpdateStrip({ version }: { version: string }) {
  const { t } = useTranslation();
  const { status, progress, errorMessage, failedAt, restartBlocked, offerKey, download, restart, retry } = useUpdate();
  const [notesOpen, setNotesOpen] = useState(false);
  const notesRef = useRef<HTMLButtonElement>(null);

  const notesLink = (
    <button ref={notesRef} type="button" className="about-page__notes-link" onClick={() => setNotesOpen(true)}>
      {t('updates:actions.showNotes')}
      <ChevronRight size={UI.ICON_SIZE.CHEVRON} aria-hidden="true" />
    </button>
  );

  let tone = '';
  let content;
  if (status === 'downloading') {
    content = (
      <div className="about-update__progress">
        <UpdateProgressBar progress={progress} variant="detail" label={t('updates:downloading.text', { version })} />
      </div>
    );
  } else if (status === 'ready' || status === 'installing') {
    const installing = status === 'installing';
    const note = restartBlocked ? t('updates:ready.blocked') : t('updates:ready.text', { version });
    tone = ' is-ready';
    content = (
      <>
        <span className="about-update__text" role="status" title={note}>
          {note}
        </span>
        {notesLink}
        <button type="button" className="btn btn-primary btn-pill" onClick={restart} disabled={installing || restartBlocked}>
          <RefreshCw size={UI.ICON_SIZE.BUTTON} className={installing ? 'spinning' : undefined} aria-hidden="true" />
          {t(installing ? 'updates:actions.restarting' : 'updates:actions.restart')}
        </button>
      </>
    );
  } else if (status === 'error') {
    const retryBlocked = restartBlocked && failedAt !== 'download';
    const message = retryBlocked ? t('updates:ready.blocked') : errorMessage || t('updates:failed.download');
    tone = ' is-error';
    content = (
      <>
        <span className="about-update__text" role="alert" title={message}>
          {message}
        </span>
        <button type="button" className="btn btn-secondary btn-pill" onClick={retry} disabled={retryBlocked}>
          <RefreshCw size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
          {t('updates:actions.retry')}
        </button>
      </>
    );
  } else {
    const text = t('updates:available.text', { version });
    content = (
      <>
        <span className="about-update__text" role="status" title={text}>
          {text}
        </span>
        {notesLink}
        <button type="button" className="btn btn-primary btn-pill" onClick={download}>
          <Download size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
          {t(offerKey)}
        </button>
      </>
    );
  }

  return (
    <div className={`about-update${tone}`}>
      {content}
      <ReleaseNotesModal isOpen={notesOpen} onClose={() => setNotesOpen(false)} version={version} returnFocusRef={notesRef} />
    </div>
  );
}

export function AboutSection() {
  const { t } = useTranslation();
  const [logsOpen, setLogsOpen] = useState(false);
  const [licensesOpen, setLicensesOpen] = useState(false);
  const licensesRef = useRef<HTMLButtonElement>(null);
  const logsRef = useRef<HTMLButtonElement>(null);
  const { share, uploading, uploaded, triggerRef, modalProps } = useLogShare();
  const developerMode = useSettingToggle(getDeveloperMode, setDeveloperMode, { fallback: SETTINGS.DEFAULTS.DEVELOPER_MODE });
  const titleId = useId();
  const linksId = useId();
  const { update } = useUpdate();
  const shareLabel = uploading
    ? t('settings:log.actions.uploading')
    : uploaded
      ? t('common:logs.actions.showLink')
      : t('settings:log.actions.upload');

  const { data: appInfo, loading, error: loadError, reload } = useAsyncData(async () => {
    const [appVersion, systemInfo] = await Promise.all([getVersion(), getSystemInfo()]);
    return {
      appVersion,
      platform: PLATFORM_LABEL[systemInfo.platform] || systemInfo.platform,
      arch: systemInfo.arch,
    };
  }, []);
  const { error, retrying, retry } = useErrorRetry(loadError, loading, reload);

  return (
    <div className="about-page">
      <div className={`about-page__head${update ? ' has-update' : ''}`}>
        <section className="about-page__hero" aria-labelledby={titleId}>
          <span className="about-page__icon">
            <img src={armbianLogo} alt="" />
          </span>
          <div className="about-page__hero-text">
            <h1 id={titleId} className="about-page__title">Armbian Imager</h1>
            {appInfo && (
              <p className="about-page__meta">
                <span className="about-page__version">v{appInfo.appVersion}</span>
                <span>
                  {appInfo.platform} · {appInfo.arch}
                </span>
              </p>
            )}
            {!update && <UpdateStatus />}
          </div>
        </section>
        {update && <UpdateStrip version={update.version} />}
      </div>

      {error && (
        <div className="about-page__error">
          <ErrorDisplay error={error} retrying={retrying} onRetry={retry} />
        </div>
      )}

      <section className="set-group" aria-labelledby={linksId}>
        <h3 id={linksId} className="set-group__eyebrow">
          {t('settings:links.title')}
        </h3>
        <div className="about-page__links">
          {ABOUT_LINKS.map(({ icon: Icon, labelKey, url, subKey }) => (
            <button key={url} type="button" className="about-link" onClick={() => openExternal(url)}>
              <span className="about-link__icon" aria-hidden="true">
                <Icon size={18} />
              </span>
              <span className="about-link__text">
                <b>{t(labelKey)}</b>
                <small>{subKey ? t(subKey) : displayUrl(url)}</small>
              </span>
              <ExternalLink className="about-link__arrow" size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
            </button>
          ))}
        </div>
      </section>

      <SettingsGroup eyebrow={t('settings:log.title')}>
        <SettingsRow
          label={t('settings:log.label')}
          description={t('settings:log.hint')}
          control={
            <span className="about-page__actions">
              <button ref={logsRef} type="button" className="btn btn-secondary btn-pill" onClick={() => setLogsOpen(true)}>
                <FileText size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
                {t('settings:log.actions.open')}
              </button>
              <button
                ref={triggerRef}
                type="button"
                className="btn btn-secondary btn-pill"
                onClick={share}
                disabled={uploading}
                aria-busy={uploading}
              >
                {uploading ? (
                  <Loader2 size={UI.ICON_SIZE.BUTTON} className="spinning" aria-hidden="true" />
                ) : uploaded ? (
                  <QrCode size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
                ) : (
                  <Upload size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
                )}
                {shareLabel}
              </button>
            </span>
          }
        />
      </SettingsGroup>

      {developerMode.value !== undefined && (
        <SettingsGroup eyebrow={t('settings:developer.title')}>
          <ToggleRow
            label={t('settings:developer.label')}
            description={t('settings:developer.hint')}
            checked={developerMode.value}
            onChange={(next) => developerMode.set(next)}
            busy={developerMode.busy}
          />
        </SettingsGroup>
      )}

      <footer className="about-page__credits">
        <p>{t('settings:about.text')}</p>
        <button ref={licensesRef} type="button" className="about-page__notes-link" onClick={() => setLicensesOpen(true)}>
          {t('settings:licenses.title')}
          <ChevronRight size={UI.ICON_SIZE.CHEVRON} aria-hidden="true" />
        </button>
      </footer>

      <LicensesModal isOpen={licensesOpen} onClose={() => setLicensesOpen(false)} returnFocusRef={licensesRef} />
      <LogsModal isOpen={logsOpen} onClose={() => setLogsOpen(false)} returnFocusRef={logsRef} />
      <LogShareModal {...modalProps} />
    </div>
  );
}
