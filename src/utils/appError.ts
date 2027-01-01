// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

// What went wrong, as catalog/errors.json names it: the text to show, the way out and what it says about the image

import catalog from '../../catalog/errors.json';
import { SSH_KEY_LINK_ISSUE } from '../config/autoconfig';
import { ERROR_REFERENCE, NBSP } from '../config/constants';
import { FLASH_METHOD, isEdlMethod, type FlashMethod } from '../types';
import type { Translate } from '../types/i18n';
import { formatBytes } from './index';

export type ErrorCode = keyof typeof catalog;

/** `detail` is English for the logs, never for the screen. */
export interface AppError {
  code: ErrorCode;
  params: Record<string, number>;
  detail: string;
  /** Random, the same on the screen and in the log: who asks for help quotes it and the line is found */
  reference: string;
}

type Recovery = 'retry' | 'back' | 'chooseImage';

interface CatalogEntry {
  area: 'device' | 'image' | 'profile' | 'board' | 'app';
  recovery: Recovery;
  /** Replaces `recovery` when the image is a file of the user */
  localRecovery?: Recovery;
  blamesImage: boolean;
}

// TypeScript reads every JSON value as a string: scripts/check/check-errors.mjs refuses the ones not listed above.
const CATALOG = catalog as Record<ErrorCode, CatalogEntry>;

function newReference(): string {
  const { ALPHABET, LENGTH } = ERROR_REFERENCE;
  return Array.from(crypto.getRandomValues(new Uint8Array(LENGTH)), (byte) => ALPHABET[byte % ALPHABET.length]).join('');
}

export function appError(code: ErrorCode): AppError {
  return { code, params: {}, detail: '', reference: newReference() };
}

function hasKnownCode(value: unknown): value is Partial<AppError> & Pick<AppError, 'code'> {
  return typeof value === 'object' && value !== null && 'code' in value && typeof value.code === 'string' &&
    Object.prototype.hasOwnProperty.call(CATALOG, value.code);
}

function originalWords(value: unknown): string {
  if (value instanceof Error) return value.message;
  // After the command name Tauri quotes the refused value, which can be a password, and logs get published.
  if (typeof value === 'string' && value.startsWith('invalid args ')) return value.split('`: ', 1)[0];
  return typeof value === 'object' ? JSON.stringify(value) : String(value);
}

/** The only way in for anything thrown or rejected. An error taken once keeps its reference. */
export function toAppError(value: unknown): AppError {
  if (!hasKnownCode(value)) return { ...appError('UNKNOWN'), detail: originalWords(value) };
  const { code, params = {}, detail = '', reference = newReference() } = value;
  return { code, params, detail, reference };
}

/** The only place that knows where the text of a code lives in the locale files */
function errorKey(code: ErrorCode): string {
  return `errors:${code}.text`;
}

/** Every value of the catalog is a size in bytes. The hard space keeps the number and its unit on one line */
function sizesOf({ params }: AppError): Record<string, string> {
  return Object.fromEntries(Object.entries(params).map(([name, bytes]) => [name, formatBytes(bytes).replace(' ', NBSP)]));
}

export function errorText(error: AppError, t: Translate): string {
  return t(errorKey(error.code), sizesOf(error));
}

/** An error in two short lines, for a toast or a row */
export function errorNotice(error: AppError, t: Translate): { title: string; text: string } {
  const { title, text } = errorWords(error, t);
  return { title, text };
}

export interface ErrorWarning {
  order: string;
  reason: string;
}

interface ErrorEntry {
  title: string;
  cause: string;
  steps: string[];
  avoid: ErrorWarning;
}

export interface ErrorGuideText {
  cause: string;
  steps: string[];
  avoid?: ErrorWarning;
}

export interface ErrorWords {
  title: string;
  text: string;
  guide: ErrorGuideText;
}

/** All the words of an error, read at once: a language never mixes with the English of the fields it does not have */
export function errorWords(error: AppError, t: Translate): ErrorWords {
  const found: unknown = t(`errors:${error.code}`, { ...sizesOf(error), returnObjects: true });
  const { title, cause = '', steps = [], avoid }: Partial<ErrorEntry> = typeof found === 'object' && found !== null ? found : {};
  return {
    title: title ?? t('flash:stage.error'),
    text: errorText(error, t),
    guide: { cause, steps, avoid },
  };
}

/** The code and the reference as the log writes them, so that whoever gets them finds the line */
export function errorLabel({ code, params, reference }: AppError): string {
  return `[${[code, ...Object.values(params)].join(':')}] ref ${reference}`;
}

/** The words for a log line or the developer panel. Give it the error the screen shows, or the two references differ. */
export function describeError(value: unknown): string {
  const error = toAppError(value);
  return error.detail ? `${errorLabel(error)}: ${error.detail}` : errorLabel(error);
}

export interface FailedRun {
  method: FlashMethod;
  isLocalImage: boolean;
}

function recoveryOf({ code }: AppError, run: FailedRun): Recovery {
  const { recovery, localRecovery } = CATALOG[code];
  return (run.isLocalImage && localRecovery) || recovery;
}

/** False when a second run would be refused again or the board must be selected again: the way out is back, not Retry */
export function canRetryFlash(error: AppError, run: FailedRun): boolean {
  // Nobody knows what state an unnamed failure leaves the board in, so it must be selected again.
  if (error.code === 'UNKNOWN' && isEdlMethod(run.method)) return false;
  return recoveryOf(error, run) === 'retry';
}

/** True when a file of the computer turned out damaged: nothing can fetch it again, so another one must be chosen */
export function isLocalImageLost(error: AppError, run: FailedRun): boolean {
  return recoveryOf(error, run) === 'chooseImage';
}

/** True when the failure may come from the cached image. A board archive is never blamed, and a file of the user is never deleted. */
export function blamesCachedImage({ code }: AppError, run: FailedRun): boolean {
  return CATALOG[code].blamesImage && !run.isLocalImage && run.method !== FLASH_METHOD.QDL;
}

/** What the system says of a card pulled out during the write, and of a failing one. VERIFY_MISMATCH is not here: bytes that were read and differ prove the second */
const MAYBE_UNPLUGGED: ErrorCode[] = ['WRITE_FAILED', 'DEVICE_NOT_WRITABLE', 'VERIFY_READ_FAILED', 'DEVICE_OPEN_FAILED'];

/** True when only the list of the devices tells whether the card failed or was pulled out */
export function maybeUnplugged({ code }: AppError): boolean {
  return MAYBE_UNPLUGGED.includes(code);
}

/** The same failure under its real cause. What the system said stays in the log, with the same reference */
export function asUnplugged(error: AppError, goneAfterMs: number): AppError {
  return { ...appError('DEVICE_DISCONNECTED'), reference: error.reference, detail: `${describeError(error)}, gone after ${goneAfterMs} ms` };
}

const LESS_THAN_UNPLUGGED: ErrorCode[] = ['CANCELLED', 'QDL_CANCELLED', 'AUTH_CANCELLED', 'QDL_ERROR', 'UNKNOWN', ...MAYBE_UNPLUGGED];

/** An unplug cancels what runs or makes it fail. That error must not cover the message of the lost device. */
export function saysLessThanUnplugged({ code }: AppError): boolean {
  return LESS_THAN_UNPLUGGED.includes(code);
}

const LOGS_ERRORS: ErrorCode[] = ['LOGS_UPLOAD_FAILED', 'LOGS_UNREADABLE'];

/** False when the logs themselves are what failed */
export function canOfferLogs({ code }: AppError): boolean {
  return !LOGS_ERRORS.includes(code);
}

export function isImageError({ code }: AppError): boolean {
  return CATALOG[code].area === 'image';
}

/** True when the text of the error helps before any flash. QDL_ERROR speaks of a flash that did not finish. */
export function explainsBoard({ code }: AppError): boolean {
  return CATALOG[code].area === 'board' && code !== 'QDL_ERROR';
}

export type LoadErrorKind = 'server' | 'network' | 'other';

/** Whose side a failed load of the catalog is on */
export function loadErrorKind({ code }: AppError): LoadErrorKind {
  if (code === 'CATALOG_UNAVAILABLE') return 'network';
  if (code === 'CATALOG_SERVER_ERROR') return 'server';
  return 'other';
}

/** Key lookup failures the person can act on while editing, worded for a forge account or for a link */
const SSH_KEYS_SOURCE_KEYS: Partial<Record<ErrorCode, { forge: string; link: string }>> = {
  SSH_KEYS_NOT_FOUND: { forge: 'profiles:keyCheck.notFound.account', link: 'profiles:keyCheck.notFound.link' },
  SSH_KEYS_NONE: { forge: 'profiles:keyCheck.empty.account', link: 'profiles:keyCheck.empty.link' },
  SSH_KEYS_TOO_LARGE: { forge: 'profiles:keyCheck.tooLarge', link: 'profiles:keyCheck.tooLarge' },
  SSH_KEYS_INVALID_INPUT: { forge: 'profiles:keyCheck.wrongAccount', link: SSH_KEY_LINK_ISSUE },
  SSH_KEYS_INVALID_KEY: { forge: 'profiles:keyCheck.wrongContent', link: 'profiles:keyCheck.wrongContent' },
};

/** True when the key source itself looks wrong; anything else (SSH_KEYS_NETWORK included) only means it could not be checked */
export function isSshKeysSourceError({ code }: AppError): boolean {
  return SSH_KEYS_SOURCE_KEYS[code] !== undefined;
}

/** Hint for a failed key lookup; `forge` is the brand label, or null for a link */
export function sshKeysErrorText({ code }: AppError, t: Translate, forge: string | null): string {
  const keys = SSH_KEYS_SOURCE_KEYS[code];
  if (!keys) return t('profiles:keyCheck.failed');
  return forge ? t(keys.forge, { forge }) : t(keys.link);
}
