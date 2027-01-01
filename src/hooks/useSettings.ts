// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// Persistent settings access via the Tauri Store plugin (no backend commands)

import { getStore as getOpenStore, type Store } from '@tauri-apps/plugin-store';
import { CACHE, EVENTS, SETTINGS } from '../config';
import type { AutoconfigProfile } from '../types';
let storeInstance: Store | null = null;
let storePromise: Promise<Store> | null = null;

// `load` is refused by capabilities/default.json: it opens any JSON file. The backend opens this one at startup.
async function getStore(): Promise<Store> {
  if (storeInstance) {
    return storeInstance;
  }

  if (!storePromise) {
    storePromise = getOpenStore(SETTINGS.FILE)
      .then(store => {
        if (!store) throw new Error(`${SETTINGS.FILE} is not open`);
        storeInstance = store;
        storePromise = null;
        return store;
      })
      .catch(error => {
        storePromise = null;
        throw new Error(`Failed to initialize settings store: ${error}`, { cause: error });
      });
  }

  return storePromise;
}

async function read<T>(key: string, what: string): Promise<T | undefined> {
  try {
    const store = await getStore();
    return await store.get<T>(key);
  } catch (error) {
    throw new Error(`Failed to get ${what}: ${error}`, { cause: error });
  }
}

async function write(key: string, value: unknown, what: string): Promise<void> {
  try {
    const store = await getStore();
    await store.set(key, value);
    await store.save();
  } catch (error) {
    throw new Error(`Failed to set ${what}: ${error}`, { cause: error });
  }
}

/** Get the theme preference ('auto', 'light', or 'dark') */
export async function getTheme(): Promise<string> {
  return (await read<string>(SETTINGS.KEYS.THEME, 'theme')) || SETTINGS.DEFAULTS.THEME;
}

/** Set the theme preference ('auto', 'light', or 'dark') */
export async function setTheme(theme: string): Promise<void> {
  await write(SETTINGS.KEYS.THEME, theme, 'theme');
}

/** Open the settings store, rejecting when it is unavailable. */
export async function loadSettingsStore(): Promise<void> {
  await getStore();
}

/** Get the explicitly saved UI language; null when the user follows the system locale */
export async function getLanguage(): Promise<string | null> {
  const store = await getStore();
  return (await store.get<string>(SETTINGS.KEYS.LANGUAGE)) ?? null;
}

export async function setLanguage(lang: string): Promise<void> {
  const store = await getStore();
  await store.set(SETTINGS.KEYS.LANGUAGE, lang);
  await store.save();
}

export async function clearLanguage(): Promise<void> {
  const store = await getStore();
  await store.delete(SETTINGS.KEYS.LANGUAGE);
  await store.save();
}

/** Get the motion preference ('auto', 'reduce' or 'full') */
export async function getReducedMotion(): Promise<string> {
  return (await read<string>(SETTINGS.KEYS.REDUCED_MOTION, 'motion preference')) || SETTINGS.DEFAULTS.REDUCED_MOTION;
}

/** Set the motion preference ('auto', 'reduce' or 'full') */
export async function setReducedMotion(mode: string): Promise<void> {
  await write(SETTINGS.KEYS.REDUCED_MOTION, mode, 'motion preference');
}

/** Get the MOTD visibility preference */
export async function getShowMotd(): Promise<boolean> {
  return (await read<boolean>(SETTINGS.KEYS.SHOW_MOTD, 'MOTD preference')) ?? SETTINGS.DEFAULTS.SHOW_MOTD;
}

/** Set the MOTD visibility preference */
export async function setShowMotd(show: boolean): Promise<void> {
  await write(SETTINGS.KEYS.SHOW_MOTD, show, 'MOTD preference');
}

/** Get the welcome screen visibility preference */
export async function getShowWelcome(): Promise<boolean> {
  return (await read<boolean>(SETTINGS.KEYS.SHOW_WELCOME, 'welcome screen preference')) ?? SETTINGS.DEFAULTS.SHOW_WELCOME;
}

/** Set the welcome screen visibility preference */
export async function setShowWelcome(show: boolean): Promise<void> {
  await write(SETTINGS.KEYS.SHOW_WELCOME, show, 'welcome screen preference');
}

/** Get the updater modal visibility preference */
export async function getShowUpdaterModal(): Promise<boolean> {
  return (await read<boolean>(SETTINGS.KEYS.SHOW_UPDATER_MODAL, 'updater modal preference')) ?? SETTINGS.DEFAULTS.SHOW_UPDATER_MODAL;
}

/** Set the updater modal visibility preference */
export async function setShowUpdaterModal(show: boolean): Promise<void> {
  await write(SETTINGS.KEYS.SHOW_UPDATER_MODAL, show, 'updater modal preference');
}

/** Get the developer mode preference */
export async function getDeveloperMode(): Promise<boolean> {
  return (await read<boolean>(SETTINGS.KEYS.DEVELOPER_MODE, 'developer mode preference')) ?? SETTINGS.DEFAULTS.DEVELOPER_MODE;
}

/** Set developer mode, which controls debug logging verbosity */
export async function setDeveloperMode(enabled: boolean): Promise<void> {
  await write(SETTINGS.KEYS.DEVELOPER_MODE, enabled, 'developer mode preference');
}

/** Get the skip-verification preference */
export async function getSkipVerify(): Promise<boolean> {
  return (await read<boolean>(SETTINGS.KEYS.SKIP_VERIFY, 'skip verify preference')) ?? SETTINGS.DEFAULTS.SKIP_VERIFY;
}

/** Set the skip-verification preference (skips the post-flash check for speed) */
export async function setSkipVerify(skip: boolean): Promise<void> {
  await write(SETTINGS.KEYS.SKIP_VERIFY, skip, 'skip verify preference');
}

/** Get the force-offline preference: behave as if there's no connectivity */
export async function getForceOffline(): Promise<boolean> {
  return (await read<boolean>(SETTINGS.KEYS.FORCE_OFFLINE, 'force offline preference')) ?? SETTINGS.DEFAULTS.FORCE_OFFLINE;
}

/** Set the force-offline preference: behave as if there's no connectivity */
export async function setForceOffline(value: boolean): Promise<void> {
  await write(SETTINGS.KEYS.FORCE_OFFLINE, value, 'force offline preference');
}

/** Get the allow-system-devices preference: show and allow flashing internal/system disks */
export async function getAllowSystemDevices(): Promise<boolean> {
  return (await read<boolean>(SETTINGS.KEYS.ALLOW_SYSTEM_DEVICES, 'allow system devices preference')) ?? SETTINGS.DEFAULTS.ALLOW_SYSTEM_DEVICES;
}

/** Set the allow-system-devices preference: show and allow flashing internal/system disks */
export async function setAllowSystemDevices(value: boolean): Promise<void> {
  await write(SETTINGS.KEYS.ALLOW_SYSTEM_DEVICES, value, 'allow system devices preference');
}

// Cache settings: backend owns the canonical defaults; values here are fallbacks when it's unreachable.

/** Get the cache enabled preference */
export async function getCacheEnabled(): Promise<boolean> {
  return (await read<boolean>(SETTINGS.KEYS.CACHE_ENABLED, 'cache enabled preference')) ?? SETTINGS.DEFAULTS.CACHE_ENABLED;
}

/** Set cache enabled; when on, downloaded images are kept for faster retry instead of deleted after flash */
export async function setCacheEnabled(enabled: boolean): Promise<void> {
  await write(SETTINGS.KEYS.CACHE_ENABLED, enabled, 'cache enabled preference');
}

/** Get the maximum cache size in bytes, falling back to the backend default when unset */
export async function getCacheMaxSize(): Promise<number> {
  return (await read<number>(SETTINGS.KEYS.CACHE_MAX_SIZE, 'cache max size')) ?? CACHE.DEFAULT_SIZE;
}

/** Set the max cache size in bytes; older images are evicted past this limit */
export async function setCacheMaxSize(size: number): Promise<void> {
  await write(SETTINGS.KEYS.CACHE_MAX_SIZE, size, 'cache max size');
}

/** Get the Armbian board detection mode: "disabled", "modal" (confirm before auto-select), or "auto" (no confirmation) */
export async function getArmbianBoardDetection(): Promise<string> {
  return (
    (await read<string>(SETTINGS.KEYS.ARMBIAN_BOARD_DETECTION, 'Armbian board detection preference')) ||
    SETTINGS.DEFAULTS.ARMBIAN_BOARD_DETECTION
  );
}

/** Set the Armbian board detection mode ('disabled', 'modal', or 'auto') */
export async function setArmbianBoardDetection(mode: string): Promise<void> {
  const modes: string[] = Object.values(SETTINGS.ARMBIAN_DETECTION_MODES);
  if (!modes.includes(mode)) {
    const quoted = modes.map((m) => `'${m}'`);
    throw new Error(
      `Invalid Armbian board detection mode: ${mode}. Must be ${quoted.slice(0, -1).join(', ')}, or ${quoted[quoted.length - 1]}`
    );
  }

  await write(SETTINGS.KEYS.ARMBIAN_BOARD_DETECTION, mode, 'Armbian board detection preference');
}

// Autoconfig profiles: named first-boot presets stored client-side and applied only on explicit selection.

function emitProfilesChanged(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new Event(EVENTS.PROFILES_CHANGED));
  }
}

/** Get all stored autoconfig profiles, or an empty list when none exist */
export async function getAutoconfigProfiles(): Promise<AutoconfigProfile[]> {
  return (await read<AutoconfigProfile[]>(SETTINGS.KEYS.AUTOCONFIG_PROFILES, 'autoconfig profiles')) ?? [...SETTINGS.DEFAULTS.AUTOCONFIG_PROFILES];
}

/** Persist the full profile list (callers broadcast the specific change) */
export async function saveAutoconfigProfiles(list: AutoconfigProfile[]): Promise<void> {
  await write(SETTINGS.KEYS.AUTOCONFIG_PROFILES, list, 'autoconfig profiles');
}

/** Insert or update a profile by id, returning the updated list */
export async function upsertAutoconfigProfile(p: AutoconfigProfile): Promise<AutoconfigProfile[]> {
  const list = await getAutoconfigProfiles();
  const index = list.findIndex(existing => existing.id === p.id);
  if (index >= 0) {
    list[index] = p;
  } else {
    list.push(p);
  }
  await saveAutoconfigProfiles(list);
  emitProfilesChanged();
  return list;
}

/** Remove a profile by id, returning the updated list */
export async function deleteAutoconfigProfile(id: string): Promise<AutoconfigProfile[]> {
  const list = await getAutoconfigProfiles();
  const next = list.filter(existing => existing.id !== id);
  await saveAutoconfigProfiles(next);
  emitProfilesChanged();
  return next;
}
