// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { getVersion } from '@tauri-apps/api/app';
import { CACHE, EVENTS, SETTINGS, SETTINGS_VIEW, UI } from '../config/constants';
import { AUTO_LANGUAGE_CODE, SUPPORTED_LANGUAGES } from '../config/i18n';
import { getSystemLanguage } from '../i18n';
import { useTheme } from '../contexts/ThemeContext';
import { formatBytes } from '../utils';
import { cacheLimitLabel } from '../utils/cachedImages';
import type { SettingsView } from '../types';
import { getAutoconfigProfiles, getCacheMaxSize, getLanguage, getSkipVerify } from './useSettings';
import { getCacheBreakdown, logWarn } from './useTauri';
import { describeError, errorNotice, toAppError, type AppError } from '../utils/appError';

interface SummarySnapshot {
  language: string | null;
  systemLanguage: string;
  skipVerify: boolean;
  profileCount: number | AppError;
  cacheUsed: number | AppError;
  cacheLimit: number;
  version: string;
}

function unreadable(reason: unknown): AppError {
  const error = toAppError(reason);
  logWarn('settings', describeError(error));
  return error;
}

async function readSnapshot(): Promise<SummarySnapshot> {
  // One failing source must not blank the whole nav
  const [language, systemLanguage, skipVerify, profileCount, cacheUsed, cacheLimit, version] = await Promise.all([
    getLanguage().catch(() => null),
    getSystemLanguage(),
    getSkipVerify().catch(() => SETTINGS.DEFAULTS.SKIP_VERIFY),
    getAutoconfigProfiles().then(({ length }) => length, unreadable),
    getCacheBreakdown().then(({ total }) => total, unreadable),
    getCacheMaxSize().catch(() => CACHE.DEFAULT_SIZE),
    getVersion().catch(() => ''),
  ]);
  return {
    language,
    systemLanguage,
    skipVerify,
    profileCount,
    cacheUsed,
    cacheLimit,
    version,
  };
}

/** One-line state of every settings view for the nav, kept fresh as settings and profiles change. */
export function useSettingsSummary(): Record<SettingsView, string> {
  const { t, i18n } = useTranslation();
  const { theme } = useTheme();
  const [snapshot, setSnapshot] = useState<SummarySnapshot | null>(null);

  useEffect(() => {
    let cancelled = false;
    const refresh = () => {
      readSnapshot()
        .then((next) => {
          if (!cancelled) setSnapshot(next);
        })
        .catch((error) => {
          logWarn('settings', `Failed to read the settings summary: ${describeError(error)}`);
        });
    };

    refresh();
    window.addEventListener(EVENTS.SETTINGS_CHANGED, refresh);
    window.addEventListener(EVENTS.PROFILES_CHANGED, refresh);
    return () => {
      cancelled = true;
      window.removeEventListener(EVENTS.SETTINGS_CHANGED, refresh);
      window.removeEventListener(EVENTS.PROFILES_CHANGED, refresh);
    };
  }, [i18n.language]);

  const languageCode = snapshot ? (snapshot.language && snapshot.language !== AUTO_LANGUAGE_CODE ? snapshot.language : snapshot.systemLanguage) : null;
  const languageName = languageCode
    ? (SUPPORTED_LANGUAGES.find((l) => l.code === languageCode)?.name ?? languageCode)
    : t('settings:language.auto.label');

  // The same title as the error inside the page
  const count = (value: number | AppError | undefined, text: (value: number) => string) => {
    if (value === undefined) return '';
    return typeof value === 'number' ? text(value) : errorNotice(value, t).title;
  };

  return {
    [SETTINGS_VIEW.GENERAL]: [t(`settings:theme.options.${theme}`), languageName].join(UI.SUMMARY_SEPARATOR),
    [SETTINGS_VIEW.WRITING]: snapshot
      ? t(snapshot.skipVerify ? 'settings:verify.off' : 'settings:verify.on')
      : '',
    [SETTINGS_VIEW.PROFILES]: count(snapshot?.profileCount, (profiles) => t('settings:profiles.count', { count: profiles })),
    [SETTINGS_VIEW.DOWNLOADS]: count(snapshot?.cacheUsed, (used) =>
      t('settings:cacheUsage.text', { used: formatBytes(used), limit: cacheLimitLabel(snapshot?.cacheLimit ?? CACHE.DEFAULT_SIZE) })
    ),
    [SETTINGS_VIEW.ABOUT]: snapshot?.version ? t('settings:about.version', { version: snapshot.version }) : '',
  };
}
