// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com
// Copyright (c) 2025 Igor Pecovnik, igor@armbian.com

import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { getLanguageFromLocale, getDefaultLanguage, AUTO_LANGUAGE_CODE } from './config/i18n';
import { getLanguage, setLanguage, clearLanguage, loadSettingsStore } from './hooks/useSettings';

type LocaleFile = Record<string, unknown>;

const localeFiles = import.meta.glob<LocaleFile>('./locales/*/*.json', { eager: true, import: 'default' });

// './locales/en/errors.json' becomes resources.en.errors: the folder is the language, the file is the namespace
const resources: Record<string, Record<string, LocaleFile>> = {};
for (const [path, texts] of Object.entries(localeFiles)) {
  const [language, file] = path.split('/').slice(-2);
  (resources[language] ??= {})[file.replace('.json', '')] = texts;
}

const syncDocumentLang = (lng: string) => {
  document.documentElement.lang = lng;
};

/** The supported language the system locale resolves to, or the default when it cannot be read */
export async function getSystemLanguage(): Promise<string> {
  try {
    return getLanguageFromLocale(await invoke<string>('get_system_locale'));
  } catch (localeError) {
    console.warn('Failed to get system locale, using default:', localeError);
    return getDefaultLanguage();
  }
}

/** Initialize i18n using the saved language, falling back to system locale detection */
export async function initI18n(): Promise<void> {
  let language: string;

  try {
    language = (await getLanguage()) ?? (await getSystemLanguage());
  } catch {
    language = await getSystemLanguage();
  }

  i18n.on('languageChanged', syncDocumentLang);

  await i18n
    .use(initReactI18next)
    .init({
      resources,
      lng: language,
      fallbackLng: getDefaultLanguage(),
      ns: Object.keys(resources[getDefaultLanguage()]),
      defaultNS: false, // A key without its file must show up as a raw key, not be looked up in one of them
      returnEmptyString: true, // Preserve the pre-v27 behavior for empty translations
      interpolation: {
        escapeValue: false, // React already escapes values
      },
      react: {
        useSuspense: false, // Disable suspense for sync initialization
      },
    });

  syncDocumentLang(i18n.language);
}

/** Change the active language (e.g. 'en', 'it', 'auto') and persist it */
export async function changeLanguage(lang: string): Promise<void> {
  // An unavailable store rejects before the language switches, so the caller can report it
  await loadSettingsStore();

  if (lang === AUTO_LANGUAGE_CODE) {
    // Remove saved language to enable auto-detection
    try {
      await clearLanguage();
    } catch (error) {
      console.error('Failed to delete language from storage:', error);
    }

    await i18n.changeLanguage(await getSystemLanguage());
  } else {
    // Change language in i18next
    await i18n.changeLanguage(lang);

    try {
      await setLanguage(lang);
    } catch (error) {
      console.error('Failed to save language to storage:', error);
    }
  }
}

export default i18n;
