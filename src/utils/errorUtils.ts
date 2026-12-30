// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

// Parse the backend's tagged error strings (e.g. [SHA_UNAVAILABLE]) and map them to i18n keys

import { SSH_KEY_LINK_ISSUE } from '../config/autoconfig';
import type { Translate, TranslateKey } from '../types/i18n';
import { formatBytes, getErrorMessage } from './index';

const WRITE_FAILED_PATTERN = /\[WRITE_FAILED:(\d+)\]/;
const DEVICE_TOO_SMALL_PATTERN = /\[DEVICE_TOO_SMALL:(\d+):(\d+)\]/;
const QDL_ERROR_TAG = '[QDL_ERROR]';
/** Twin of TAG_IMAGE_DAMAGED in src-tauri/src/utils/errors.rs */
const IMAGE_DAMAGED_TAG = '[IMAGE_DAMAGED]';
/** Twin of autoconfig::TAG_NOT_ARMBIAN in src-tauri/src/autoconfig.rs */
const AUTOCONFIG_NOT_ARMBIAN_TAG = '[AUTOCONFIG_NOT_ARMBIAN]';

const DEVICE_ERROR_KEYS = {
  '[DEVICE_INVALID_PATH]': 'error.deviceInvalidPath',
  '[DEVICE_NOT_FOUND]': 'error.deviceNotFound',
  '[DEVICE_CHANGED]': 'error.deviceChanged',
  '[DEVICE_READ_ONLY]': 'error.deviceReadOnly',
  '[DEVICE_IN_USE]': 'error.deviceInUse',
  '[DEVICE_SYSTEM_BLOCKED]': 'error.deviceSystemBlocked',
  // Twin of TAG_FLASH_BUSY in src-tauri/src/utils/errors.rs: the previous flash still holds the device
  '[FLASH_BUSY]': 'error.flashBusy',
  // Twins of the TAG_* consts in src-tauri/src/flash/linux/writer.rs: the password is asked when the device is opened
  '[AUTH_CANCELLED]': 'error.authCancelled',
  '[AUTH_FAILED]': 'error.authFailed',
  '[DEVICE_OPEN_FAILED]': 'error.flashFailed',
} as const;

/** Twins of TAG_SHA_MISMATCH and TAG_DOWNLOAD_FAILED (download.rs), TAG_VERIFY_* (flash/verify.rs), TAG_DECOMPRESS_FAILED (decompress.rs), the others in utils/errors.rs */
const IMAGE_ERROR_KEYS = {
  // Only an EDL flash keeps its screen after Cancel, so a cancelled download lands here
  '[CANCELLED]': 'error.qdlCancelled',
  '[SHA_MISMATCH]': 'error.shaMismatch',
  '[VERIFY_MISMATCH]': 'error.verifyMismatch',
  '[VERIFY_READ_FAILED]': 'error.verifyReadFailed',
  '[DECOMPRESS_FAILED]': 'error.imageDecompressFailed',
  '[IMAGE_DAMAGED]': 'error.imageDecompressFailed',
  '[IMAGE_INVALID]': 'error.imageInvalid',
  '[NO_SPACE]': 'error.noSpace',
  '[IMAGE_NOT_SAVED]': 'error.imageNotSaved',
  '[DOWNLOAD_FAILED]': 'error.downloadFailed',
} as const;

/** Twins of the TAG_* consts in autoconfig.rs and ssh_keys.rs: the flash refused the profile */
const PROFILE_ERROR_KEYS = {
  '[AUTOCONFIG_USER_NAME_INVALID]': 'error.autoconfigUserNameInvalid',
  '[AUTOCONFIG_USER_NAME_TAKEN]': 'error.autoconfigUserNameTaken',
  '[AUTOCONFIG_USERS_UNREADABLE]': 'error.autoconfigUsersUnreadable',
  '[AUTOCONFIG_EXISTING_USER]': 'error.autoconfigExistingUser',
  '[AUTOCONFIG_WIFI_KEY_INVALID]': 'error.autoconfigWifiKeyInvalid',
  '[AUTOCONFIG_USER_NAME_OLD_IMAGE]': 'error.autoconfigUserNameOldImage',
  '[AUTOCONFIG_WIFI_KEY_OLD_IMAGE]': 'error.autoconfigWifiKeyOldImage',
  '[AUTOCONFIG_NO_SPACE]': 'error.autoconfigNoSpace',
  '[AUTOCONFIG_WIFI_SSID_INVALID]': 'error.autoconfigWifiSsidInvalid',
  '[AUTOCONFIG_LOCALE_INVALID]': 'error.autoconfigLocaleInvalid',
  '[AUTOCONFIG_UNSAFE_TARGET]': 'error.autoconfigUnsafeTarget',
  '[SSH_KEYS_INVALID_KEY]': 'error.sshKeysInvalidKey',
  '[SSH_KEYS_NOT_FOUND]': 'error.sshKeysNotFound',
  '[SSH_KEYS_NONE]': 'error.sshKeysNone',
  '[SSH_KEYS_TOO_LARGE]': 'error.sshKeysTooLarge',
  '[SSH_KEYS_NETWORK]': 'error.sshKeysNetwork',
  '[SSH_KEYS_INVALID_INPUT]': 'error.sshKeysInvalidInput',
  // Last, so a specific reason in the same message wins
  '[AUTOCONFIG_FAILED]': 'error.autoconfigFailed',
  '[QDL_AUTOCONFIG_FAILED]': 'error.autoconfigFailed',
} as const;

const QDL_ERROR_KEYS = {
  '[QDL_DISCONNECTED]': 'error.qdlDisconnected',
  '[QDL_CANCELLED]': 'error.qdlCancelled',
  '[QDL_PERMISSION_DENIED]': 'error.qdlPermissionDenied',
  '[QDL_CONNECTION_FAILED]': 'error.qdlConnectionFailed',
  '[QDL_DEVICE_NOT_FOUND]': 'error.qdlDeviceNotFound',
  '[QDL_DRIVER_MISSING]': 'error.qdlDriverMissing',
  '[QDL_MULTIPLE_DEVICES]': 'error.qdlMultipleDevices',
  '[QDL_LOADER_UNAVAILABLE]': 'error.qdlLoaderUnavailable',
  '[QDL_UFS_BLANK]': 'error.qdlUfsBlank',
} as const;

function findTaggedKey(error: string, keys: Record<string, string>): string | undefined {
  return Object.entries(keys).find(([tag]) => error.includes(tag))?.[1];
}

/** Check if a SHA error indicates the SHA file was unavailable (not a mismatch) */
export function isShaUnavailableError(error: string): boolean {
  return error.includes('[SHA_UNAVAILABLE]');
}

/** True when nothing was written because of the device or its permission, so the image is not at fault */
export function isDeviceRefusalError(error: string): boolean {
  return DEVICE_TOO_SMALL_PATTERN.test(error) || findTaggedKey(error, DEVICE_ERROR_KEYS) !== undefined;
}

/** True when the flash refused the profile before writing, so the image itself is not at fault */
export function isProfileRefusalError(error: string): boolean {
  return error.includes(AUTOCONFIG_NOT_ARMBIAN_TAG) || findTaggedKey(error, PROFILE_ERROR_KEYS) !== undefined;
}

const PROFILE_RETRY_TAGS = ['[AUTOCONFIG_NO_SPACE]', '[SSH_KEYS_NETWORK]', '[SSH_KEYS_NOT_FOUND]', '[SSH_KEYS_NONE]'];

/** An EDL board is known only by its USB address, which a replug or the restart after a failed write can change or give to another board */
const RESELECT_BOARD_TAGS = ['[QDL_DISCONNECTED]', '[QDL_DEVICE_NOT_FOUND]', '[QDL_CONNECTION_FAILED]', '[QDL_DRIVER_MISSING]', '[QDL_PERMISSION_DENIED]', '[QDL_UFS_BLANK]', QDL_ERROR_TAG];

/** True when a file of the computer turned out damaged: nothing can fetch it again, so another one must be chosen */
export function isLocalImageLost(error: string, isLocal: boolean): boolean {
  return isLocal && error.includes(IMAGE_DAMAGED_TAG);
}

/** False when a second run would be refused again or the board must be selected again: the way out is back, not Retry */
export function canRetryFlash(error: string, isLocalImage: boolean): boolean {
  if (isLocalImageLost(error, isLocalImage)) return false;
  if (RESELECT_BOARD_TAGS.some((tag) => error.includes(tag))) return false;
  return !isProfileRefusalError(error) || PROFILE_RETRY_TAGS.some((tag) => error.includes(tag));
}

/** i18n key of a tagged image error, for callers that fall back to their own message instead of the raw string */
export function imageErrorKey(error: unknown): string | undefined {
  return findTaggedKey(getErrorMessage(error, ''), IMAGE_ERROR_KEYS);
}

export function translateFlashError(error: string, t: Translate): string {
  // Block and QDL flashes both refuse a profile this way; the UFS path wraps it in [QDL_AUTOCONFIG_FAILED].
  if (error.includes(AUTOCONFIG_NOT_ARMBIAN_TAG)) return t('error.autoconfigNotArmbian');
  const profileKey = findTaggedKey(error, PROFILE_ERROR_KEYS);
  if (profileKey) return t(profileKey);
  const tooSmall = error.match(DEVICE_TOO_SMALL_PATTERN);
  if (tooSmall) {
    return t('error.deviceTooSmall', {
      needed: formatBytes(Number(tooSmall[1])),
      available: formatBytes(Number(tooSmall[2])),
    });
  }
  const deviceKey = findTaggedKey(error, DEVICE_ERROR_KEYS);
  if (deviceKey) return t(deviceKey);
  const write = error.match(WRITE_FAILED_PATTERN);
  if (write) return t('error.writeFailed', { offset: formatBytes(Number(write[1])) });
  const imageKey = findTaggedKey(error, IMAGE_ERROR_KEYS);
  if (imageKey) return t(imageKey);
  return translateQdlError(error, t);
}

/** i18n key for a [QDL_*] tagged error, or undefined when the message carries no known tag */
export function qdlErrorKey(error: string): string | undefined {
  return findTaggedKey(error, QDL_ERROR_KEYS);
}

/** An EDL flash error with no text of its own gets the general one */
export function tagEdlError(error: string): string {
  return translateFlashError(error, (key) => key) === error ? `${QDL_ERROR_TAG} ${error}` : error;
}

/** Map QDL backend error tags to translated user-facing messages */
export function translateQdlError(error: string, t: TranslateKey): string {
  const key = qdlErrorKey(error);
  if (key) return t(key);
  // Not in QDL_ERROR_KEYS: the image may be at fault, so it still counts against the cached one.
  if (error.includes(QDL_ERROR_TAG)) return t('error.qdlFailed');
  return error;
}

/** Key lookup failures the person can act on, worded for a forge account or for a link */
const SSH_KEYS_ERROR_KEYS = {
  '[SSH_KEYS_NOT_FOUND]': { forge: 'settings.autoconfig.keys.notFoundForge', link: 'settings.autoconfig.keys.notFoundLink' },
  '[SSH_KEYS_NONE]': { forge: 'settings.autoconfig.keys.noneForge', link: 'settings.autoconfig.keys.noneLink' },
  '[SSH_KEYS_TOO_LARGE]': { forge: 'settings.autoconfig.keys.tooLarge', link: 'settings.autoconfig.keys.tooLarge' },
  '[SSH_KEYS_INVALID_INPUT]': { forge: 'settings.autoconfig.keys.invalidForge', link: SSH_KEY_LINK_ISSUE },
  '[SSH_KEYS_INVALID_KEY]': { forge: 'settings.autoconfig.keys.invalidKey', link: 'settings.autoconfig.keys.invalidKey' },
} as const;

function findSshKeysError(error: string) {
  return Object.entries(SSH_KEYS_ERROR_KEYS).find(([tag]) => error.includes(tag))?.[1];
}

/** True when the key source itself looks wrong; anything else ([SSH_KEYS_NETWORK] included) only means it could not be checked */
export function isSshKeysSourceError(error: string): boolean {
  return findSshKeysError(error) !== undefined;
}

/** Map an [SSH_KEYS_*] lookup error to a hint; `forge` is the brand label, or null for a link. Never shown verbatim. */
export function translateSshKeysError(error: string, t: Translate, forge: string | null): string {
  const keys = findSshKeysError(error);
  if (!keys) return t('settings.autoconfig.keys.unreachableAtFlash');
  return forge ? t(keys.forge, { forge }) : t(keys.link);
}

export type LoadErrorKind = 'server' | 'network' | 'other';

// Untagged texts: the cache fallback in images/mod.rs and reqwest 0.12 Display impls; a reworded one falls back to 'other'.
const NETWORK_ERROR_PATTERN = /error sending request|error decoding response body|No cached .* data available/;
const SERVER_ERROR_PATTERN = /HTTP status server error|Failed to parse \w+ response/;

/** Classify a catalog load failure so the panel can say whose side the problem is on */
export function classifyLoadError(error: string): LoadErrorKind {
  if (NETWORK_ERROR_PATTERN.test(error)) return 'network';
  if (SERVER_ERROR_PATTERN.test(error)) return 'server';
  return 'other';
}
