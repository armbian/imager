// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// What the error screen and its guide show beside the words of each code

import {
  AppWindowX, ArrowLeft, Cable, Download, FileImage, Hourglass, KeyRound, Languages, Link, LockOpen, MemoryStick, Pencil, Plug, Power, RotateCcw,
  Settings, ShieldCheck, Trash2, Unplug, Upload, UserRound, Wifi, type LucideIcon,
} from 'lucide-react';
import type { ErrorCode } from '../utils/appError';
import type { FigureName } from './errorMotion';

/** `network` is the scene of the panel error, `board` the photo of the board */
export type ErrorPictureName = FigureName | 'network' | 'board';

interface ErrorGuideEntry {
  picture: ErrorPictureName;
  /** One icon for each step of the text, in its order */
  steps: readonly LucideIcon[];
}

const RETRY = RotateCcw;
const RECONNECT = Plug;
const OTHER_PORT = Cable;
const OTHER_DRIVE = MemoryStick;
const CLOSE_PROGRAMS = AppWindowX;
const FREE_SPACE = Trash2;
const GO_BACK = ArrowLeft;
const EDIT_PROFILE = UserRound;
const DOWNLOAD = Download;
const UNLOCK = LockOpen;
const OTHER_IMAGE = FileImage;
const CHECK_NETWORK = Wifi;
const WAIT = Hourglass;
const TYPE_AGAIN = Pencil;
const KEY = KeyRound;
const PERMISSION = ShieldCheck;
const APP_SETTINGS = Settings;
const RESTART = Power;
const UNPLUG = Unplug;
const LINK = Link;
const LANGUAGE = Languages;
const UPLOAD = Upload;

export const ERROR_GUIDE: Record<ErrorCode, ErrorGuideEntry> = {
  UNKNOWN: { picture: 'copy', steps: [GO_BACK, CLOSE_PROGRAMS] },
  DEVICE_INVALID_PATH: { picture: 'plug', steps: [GO_BACK, RECONNECT, OTHER_DRIVE] },
  DEVICE_NOT_FOUND: { picture: 'plug', steps: [RECONNECT, RETRY, GO_BACK] },
  DEVICE_CHANGED: { picture: 'plug', steps: [OTHER_DRIVE, GO_BACK] },
  DEVICE_READ_ONLY: { picture: 'lock', steps: [UNLOCK, RETRY, OTHER_DRIVE] },
  DEVICE_IN_USE: { picture: 'busy', steps: [CLOSE_PROGRAMS, RETRY, RECONNECT] },
  DEVICE_SYSTEM_BLOCKED: { picture: 'lock', steps: [GO_BACK, APP_SETTINGS] },
  DEVICE_TOO_SMALL: { picture: 'full', steps: [OTHER_DRIVE, OTHER_IMAGE] },
  DEVICE_OPEN_FAILED: { picture: 'busy', steps: [CLOSE_PROGRAMS, RECONNECT, OTHER_PORT] },
  DEVICE_NOT_WRITABLE: { picture: 'lock', steps: [RECONNECT, OTHER_PORT, OTHER_DRIVE] },
  DEVICE_DISCONNECTED: { picture: 'plug', steps: [RECONNECT, RETRY, OTHER_DRIVE] },
  FLASH_BUSY: { picture: 'busy', steps: [WAIT, RETRY] },
  AUTH_CANCELLED: { picture: 'lock', steps: [RETRY, PERMISSION] },
  AUTH_FAILED: { picture: 'lock', steps: [RETRY, PERMISSION] },
  WRITE_FAILED: { picture: 'copy', steps: [RECONNECT, OTHER_PORT, OTHER_DRIVE] },
  VERIFY_MISMATCH: { picture: 'verify', steps: [RETRY, OTHER_PORT, OTHER_DRIVE] },
  VERIFY_READ_FAILED: { picture: 'verify', steps: [RECONNECT, RETRY, OTHER_PORT] },
  CANCELLED: { picture: 'copy', steps: [RETRY] },
  DOWNLOAD_FAILED: { picture: 'network', steps: [CHECK_NETWORK, RETRY, WAIT] },
  SHA_MISMATCH: { picture: 'damaged', steps: [DOWNLOAD, WAIT] },
  SHA_UNAVAILABLE: { picture: 'verify', steps: [CHECK_NETWORK, RETRY] },
  DECOMPRESS_FAILED: { picture: 'damaged', steps: [CLOSE_PROGRAMS, RESTART, OTHER_IMAGE] },
  IMAGE_DAMAGED: { picture: 'damaged', steps: [DOWNLOAD, OTHER_IMAGE] },
  IMAGE_INVALID: { picture: 'damaged', steps: [OTHER_IMAGE, FREE_SPACE, DOWNLOAD] },
  IMAGE_MISSING: { picture: 'damaged', steps: [OTHER_IMAGE, DOWNLOAD] },
  IMAGE_READ_FAILED: { picture: 'damaged', steps: [RECONNECT, RETRY, OTHER_IMAGE] },
  IMAGE_NOT_SAVED: { picture: 'copy', steps: [RETRY, PERMISSION] },
  NO_SPACE: { picture: 'full', steps: [FREE_SPACE, APP_SETTINGS, RETRY] },
  INVALID_FILE_NAME: { picture: 'damaged', steps: [OTHER_IMAGE, TYPE_AGAIN] },
  AUTOCONFIG_NOT_ARMBIAN: { picture: 'profile', steps: [EDIT_PROFILE, OTHER_IMAGE] },
  AUTOCONFIG_USER_NAME_INVALID: { picture: 'profile', steps: [EDIT_PROFILE, TYPE_AGAIN, TYPE_AGAIN] },
  AUTOCONFIG_USER_NAME_TAKEN: { picture: 'profile', steps: [EDIT_PROFILE, TYPE_AGAIN] },
  AUTOCONFIG_USERS_UNREADABLE: { picture: 'profile', steps: [EDIT_PROFILE, OTHER_IMAGE] },
  AUTOCONFIG_EXISTING_USER: { picture: 'profile', steps: [EDIT_PROFILE, OTHER_IMAGE] },
  AUTOCONFIG_WIFI_KEY_INVALID: { picture: 'profile', steps: [EDIT_PROFILE, TYPE_AGAIN, KEY] },
  AUTOCONFIG_USER_NAME_OLD_IMAGE: { picture: 'profile', steps: [EDIT_PROFILE, OTHER_IMAGE] },
  AUTOCONFIG_WIFI_KEY_OLD_IMAGE: { picture: 'profile', steps: [OTHER_IMAGE, KEY] },
  AUTOCONFIG_WIFI_SSID_INVALID: { picture: 'profile', steps: [EDIT_PROFILE, TYPE_AGAIN, CHECK_NETWORK] },
  AUTOCONFIG_LOCALE_INVALID: { picture: 'profile', steps: [EDIT_PROFILE, LANGUAGE] },
  AUTOCONFIG_UNSAFE_TARGET: { picture: 'profile', steps: [EDIT_PROFILE, OTHER_IMAGE] },
  AUTOCONFIG_FAILED: { picture: 'profile', steps: [EDIT_PROFILE, OTHER_IMAGE] },
  QDL_AUTOCONFIG_FAILED: { picture: 'profile', steps: [EDIT_PROFILE, OTHER_IMAGE] },
  AUTOCONFIG_NO_SPACE: { picture: 'full', steps: [FREE_SPACE, RETRY] },
  SSH_KEYS_NETWORK: { picture: 'network', steps: [CHECK_NETWORK, RETRY, WAIT] },
  SSH_KEYS_NOT_FOUND: { picture: 'profile', steps: [EDIT_PROFILE, TYPE_AGAIN, RETRY] },
  SSH_KEYS_NONE: { picture: 'profile', steps: [KEY, RETRY, EDIT_PROFILE] },
  SSH_KEYS_INVALID_KEY: { picture: 'profile', steps: [EDIT_PROFILE, LINK] },
  SSH_KEYS_TOO_LARGE: { picture: 'profile', steps: [EDIT_PROFILE, LINK] },
  SSH_KEYS_INVALID_INPUT: { picture: 'profile', steps: [EDIT_PROFILE, TYPE_AGAIN] },
  QDL_DISCONNECTED: { picture: 'board', steps: [UNPLUG, RECONNECT, OTHER_PORT] },
  QDL_DEVICE_NOT_FOUND: { picture: 'board', steps: [RECONNECT, GO_BACK] },
  QDL_CONNECTION_FAILED: { picture: 'board', steps: [UNPLUG, RECONNECT, OTHER_PORT] },
  QDL_DRIVER_MISSING: { picture: 'board', steps: [DOWNLOAD, GO_BACK, DOWNLOAD] },
  QDL_PERMISSION_DENIED: { picture: 'board', steps: [UNLOCK, CLOSE_PROGRAMS, GO_BACK] },
  QDL_UFS_BLANK: { picture: 'board', steps: [UNPLUG, CHECK_NETWORK, RECONNECT] },
  QDL_ERROR: { picture: 'board', steps: [UNPLUG, RECONNECT, OTHER_PORT] },
  QDL_MULTIPLE_DEVICES: { picture: 'board', steps: [UNPLUG, RETRY] },
  QDL_LOADER_UNAVAILABLE: { picture: 'network', steps: [CHECK_NETWORK, RETRY] },
  QDL_CANCELLED: { picture: 'board', steps: [RETRY, RECONNECT] },
  CATALOG_UNAVAILABLE: { picture: 'network', steps: [CHECK_NETWORK, RETRY] },
  CATALOG_SERVER_ERROR: { picture: 'server', steps: [WAIT, RETRY] },
  LOGS_UPLOAD_FAILED: { picture: 'copy', steps: [CHECK_NETWORK, UPLOAD] },
  LOGS_UNREADABLE: { picture: 'damaged', steps: [RETRY, RESTART] },
  CACHE_UNREADABLE: { picture: 'cache', steps: [RETRY, RESTART] },
  RELEASE_NOTES_UNAVAILABLE: { picture: 'megaphone', steps: [CHECK_NETWORK, RETRY] },
};
