// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import type { AutoconfigConfig, AutoconfigProfile, ImageTraits, ProfileBoard, UserShell } from '../types';
import type { Translate } from '../types/i18n';
import { isHttpUrl, trimmedOrUndefined, type StaticIpErrors } from '../utils';
import { AUTOCONFIG, UI } from './constants';
import {
  AUTOCONFIG_PLACEHOLDERS,
  RESERVED_USER_NAMES,
  GITHUB_KEYS,
  SSH_KEY_LINK_ISSUE,
  gitHubKeysUrl,
  hasLocalUserSettings,
  hasUnsafeSsidChar,
  hasUnsafeWifiKeyChar,
  isValidGitHubUser,
  isValidProfileLocale,
  isValidSshKeyLink,
  isValidWifiKey,
  isWifiNameTooLong,
  gitHubKeysUser,
  hasSecrets,
  isSetProfileValue,
  presetIsEmpty,
  profileBoards,
  remoteOverridesLocal,
  staticIpConfigErrors,
  trimProfileValue,
  trimStaticIp,
  type SshKeySource,
} from './autoconfig';

export type BoardScope = 'all' | 'some';
export type NetMode = 'cable' | 'wifi' | 'both';
export type IpMode = 'auto' | 'fixed';
export type UserMode = 'now' | 'later';
export type RegionMode = 'location' | 'choose';
export type AccessMode = 'keys' | 'password';

export const EDITOR_GROUPS = ['name', 'network', 'user', 'access', 'region', 'advanced'] as const;
export type EditorGroup = (typeof EDITOR_GROUPS)[number];
export type GroupStatus = 'set' | 'attn' | 'none';
export type MoreKey = 'network' | 'user' | 'access';

export const PROFILE_EDITOR = {
  /** Board tile in the editor header, px */
  TILE_SIZE: 96,
  SEPARATOR: UI.SUMMARY_SEPARATOR,
} as const;

const USER_NAME_PATTERN = /^[a-zA-Z][a-zA-Z0-9_-]*$/;

/** The account armbian-firstlogin creates from a valid name */
export function firstLoginUserName(name: string): string {
  return trimProfileValue(name).toLowerCase();
}

export type UserNameIssue = 'required' | 'pattern' | 'tooLong' | 'reserved';

export function userNameIssue(name: string): UserNameIssue | null {
  const raw = trimProfileValue(name);
  if (!raw) return 'required';
  if (!USER_NAME_PATTERN.test(raw)) return 'pattern';
  if (raw.length > AUTOCONFIG.USER_NAME_MAX) return 'tooLong';
  return RESERVED_USER_NAMES.has(raw.toLowerCase()) ? 'reserved' : null;
}

/** i18n key of what is wrong with the full name, or null; ':' would break the passwd entry */
export const realNameIssue = (realName: string): string | null =>
  realName.includes(':') ? 'profiles:fullName.invalid' : null;

/** i18n key of what to know about the chosen shell, or null: Armbian leaves zsh out of its Minimal images */
export const shellNote = (shell: UserShell | ''): string | null =>
  shell === 'zsh' ? 'profiles:shell.hint' : null;

/** The full name written when none is typed: the account with its first letter uppercased */
export function defaultRealName(name: string): string {
  const account = firstLoginUserName(name);
  return account ? account[0].toUpperCase() + account.slice(1) : '';
}

/** The empty full name field shows what the board writes when it stays empty */
export const realNamePlaceholder = (name: string): string => defaultRealName(name) || AUTOCONFIG_PLACEHOLDERS.USER_REAL_NAME;

export interface EditorModel {
  name: string;
  scope: BoardScope;
  boards: ProfileBoard[];
  /** `apply` false writes nothing, so Armbian keeps its own defaults; the values stay for when it is applied again */
  network: {
    apply: boolean;
    mode: NetMode;
    ssid: string;
    key: string;
    country: string;
    ip: IpMode;
    address: string;
    mask: string;
    gateway: string;
    dns: string;
  };
  user: { mode: UserMode; name: string; password: string; realName: string; shell: UserShell | '' };
  access: { mode: AccessMode; source: SshKeySource; keyUser: string; keyLink: string; rootPassword: string; extraRootKeyUrl: string };
  region: { apply: boolean; mode: RegionMode; locale: string; timezone: string };
  remote: string;
}

export const hasWifi = (mode: NetMode) => mode !== 'cable';

export const createsUser = (m: EditorModel): boolean => m.user.mode === 'now' && !!trimProfileValue(m.user.name);

/** i18n keys of the root password field: left empty, it takes the created user's password, else Armbian asks for it */
export function rootPasswordCopy(m: EditorModel): { hint: string; placeholder: string } {
  return createsUser(m)
    ? { hint: 'profiles:rootPassword.hint.withUser', placeholder: 'profiles:rootPassword.placeholder.withUser' }
    : { hint: 'profiles:rootPassword.hint.withoutUser', placeholder: 'profiles:rootPassword.placeholder.withoutUser' };
}
const hasCable = (mode: NetMode) => mode !== 'wifi';

function splitKeyUrl(value: string): Pick<EditorModel['access'], 'source' | 'keyUser' | 'keyLink'> {
  const url = trimProfileValue(value);
  const user = isValidSshKeyLink(url) ? gitHubKeysUser(url) : null;
  if (user) return { source: 'github', keyUser: user, keyLink: '' };
  return { source: url ? 'link' : 'github', keyUser: '', keyLink: url };
}

export function toEditorModel(profile: AutoconfigProfile | null, defaults: { timezone: string; locale: string }): EditorModel {
  const c: AutoconfigConfig = profile?.config ?? {};
  const boards = profile ? profileBoards(profile) : [];
  const net = !!c.applyNetwork;
  const userConfigured = hasLocalUserSettings(c);
  const keyUrl = trimProfileValue(c.userKeyUrl ?? '') || (!userConfigured ? trimProfileValue(c.rootKeyUrl ?? '') : '');
  const extraRootKeyUrl = userConfigured ? trimProfileValue(c.rootKeyUrl ?? '') : '';
  const regionSet = c.langBasedOnLocation !== undefined || !!c.locale || !!c.timezone;
  const chooses = c.langBasedOnLocation === false || !!(c.locale || c.timezone);
  return {
    name: profile?.name ?? '',
    scope: boards.length ? 'some' : 'all',
    boards,
    network: {
      apply: net,
      mode: net && c.wifiEnabled ? (c.ethernetEnabled ? 'both' : 'wifi') : 'cable',
      ssid: c.wifiSsid ?? '',
      key: c.wifiKey ?? '',
      country: c.wifiCountryCode ?? '',
      ip: net && c.useStaticIp ? 'fixed' : 'auto',
      address: c.staticIp ?? '',
      mask: c.staticMask ?? '',
      gateway: c.staticGateway ?? '',
      dns: c.staticDns ?? '',
    },
    user: {
      mode: userConfigured ? 'now' : 'later',
      name: c.userName ?? '',
      password: c.userPassword ?? '',
      realName: c.userRealName ?? '',
      shell: c.userShell ?? '',
    },
    access: {
      mode: keyUrl || extraRootKeyUrl ? 'keys' : 'password',
      ...splitKeyUrl(keyUrl),
      rootPassword: c.rootPassword ?? '',
      extraRootKeyUrl,
    },
    // Defaults must not fill what a saved region leaves empty: the board picks that part itself
    region: {
      apply: regionSet,
      mode: chooses ? 'choose' : 'location',
      locale: c.locale ?? (chooses ? '' : defaults.locale),
      timezone: c.timezone ?? (chooses ? '' : defaults.timezone),
    },
    remote: c.remoteConfigUrl ?? '',
  };
}

// Passwords, the Wi-Fi key and the SSID are kept as typed: a leading or trailing space can be part of one.
const asTyped = (value: string) => (value ? value : undefined);

function editorKeyUrl(access: EditorModel['access']): string | undefined {
  if (access.mode !== 'keys') return undefined;
  if (access.source === 'link') return trimProfileValue(access.keyLink) || undefined;
  return access.keyUser.trim() ? gitHubKeysUrl(access.keyUser) : undefined;
}

function editorRootKeyUrl(access: EditorModel['access']): string | undefined {
  return access.mode === 'keys' ? trimProfileValue(access.extraRootKeyUrl) || undefined : undefined;
}

function editorConfig(m: EditorModel): AutoconfigConfig {
  const config: AutoconfigConfig = {};
  const n = m.network;
  if (n.apply) {
    config.applyNetwork = true;
    config.ethernetEnabled = hasCable(n.mode);
    config.wifiEnabled = hasWifi(n.mode);
    if (hasWifi(n.mode)) {
      config.wifiSsid = asTyped(n.ssid);
      config.wifiKey = asTyped(n.key);
      config.wifiCountryCode = trimmedOrUndefined(n.country);
    }
    config.useStaticIp = n.ip === 'fixed';
    if (n.ip === 'fixed') {
      Object.assign(config, trimStaticIp({ staticIp: n.address, staticMask: n.mask, staticGateway: n.gateway, staticDns: n.dns }));
    }
  }
  if (m.user.mode === 'now') {
    config.userName = trimProfileValue(m.user.name) || undefined;
    config.userPassword = asTyped(m.user.password);
    config.userRealName = trimProfileValue(m.user.realName) || undefined;
    config.userShell = m.user.shell || undefined;
  }
  if (m.region.apply) {
    config.langBasedOnLocation = m.region.mode === 'location';
    if (m.region.mode === 'choose') {
      config.locale = trimProfileValue(m.region.locale) || undefined;
      config.timezone = trimmedOrUndefined(m.region.timezone);
    }
  }
  const keyUrl = editorKeyUrl(m.access);
  config.userKeyUrl = config.userName ? keyUrl : undefined;
  config.rootKeyUrl = editorRootKeyUrl(m.access) ?? (!config.userName ? keyUrl : undefined);
  config.rootPassword = asTyped(m.access.rootPassword);
  config.remoteConfigUrl = trimProfileValue(m.remote) || undefined;
  return Object.fromEntries(Object.entries(config).filter(([, v]) => v !== undefined)) as AutoconfigConfig;
}

export function fromEditorModel(m: EditorModel): Pick<AutoconfigProfile, 'name' | 'config' | 'boards'> {
  return {
    name: m.name.trim(),
    config: editorConfig(m),
    boards: m.scope === 'some' && m.boards.length ? m.boards : undefined,
  };
}

export function keySourceError(access: EditorModel['access']): string | null {
  if (access.mode !== 'keys') return null;
  const hasRootKey = !!editorRootKeyUrl(access);
  if (access.source === 'link') {
    if (!trimProfileValue(access.keyLink)) return hasRootKey ? null : 'profiles:keyLink.required';
    return isValidSshKeyLink(access.keyLink) ? null : SSH_KEY_LINK_ISSUE;
  }
  if (!access.keyUser.trim()) return hasRootKey ? null : 'profiles:keyAccount.required';
  return isValidGitHubUser(access.keyUser) ? null : 'profiles:keyAccount.invalid';
}

export function extraRootKeyError(m: EditorModel): string | null {
  const url = editorRootKeyUrl(m.access);
  if (!url) return null;
  if (!isValidSshKeyLink(url)) return SSH_KEY_LINK_ISSUE;
  return !createsUser(m) && editorKeyUrl(m.access) ? 'profiles:rootKey.conflict' : null;
}

export function remoteConfigIssue(m: EditorModel): string | null {
  const url = trimProfileValue(m.remote);
  if (!url) return null;
  return isHttpUrl(url) ? null : 'profiles:remoteConfig.invalid';
}

/** The board fetches the remote config before the profile's Wi-Fi is up, so only a cable reaches it */
export const remoteNeedsCable = (m: EditorModel): boolean =>
  !!trimProfileValue(m.remote) && m.network.apply && m.network.mode === 'wifi';

export const remoteReplacesAccount = (m: EditorModel): boolean => remoteOverridesLocal(editorConfig(m));

export function editorIpErrors(n: EditorModel['network']) {
  return n.ip === 'fixed' ? staticIpConfigErrors({ staticIp: n.address, staticMask: n.mask, staticGateway: n.gateway, staticDns: n.dns }) : {};
}

/** The static IP fields a fixed address cannot do without, keyed like editorIpErrors */
export function editorIpMissing(n: EditorModel['network']): Pick<StaticIpErrors, 'ip' | 'mask'> {
  if (n.ip !== 'fixed') return {};
  return {
    ip: n.address.trim() ? undefined : 'address.required',
    mask: n.mask.trim() ? undefined : 'netmask.required',
  };
}

/** i18n keys of what stops the Wi-Fi name and password from being written */
export function wifiIssues(n: EditorModel['network']): { ssid?: string; key?: string } {
  if (!n.apply || !hasWifi(n.mode)) return {};
  const ssid = !n.ssid.trim()
    ? 'profiles:wifiName.required'
    : hasUnsafeSsidChar(n.ssid)
      ? 'profiles:wifiName.invalid'
      : isWifiNameTooLong(n.ssid)
        ? 'profiles:wifiName.tooLong'
        : undefined;
  let key: string | undefined;
  // An empty key is an open network
  if (n.key) {
    if (/^\s/.test(n.key)) key = 'profiles:wifiPassword.leadingSpace';
    else if (hasUnsafeWifiKeyChar(n.key)) key = 'profiles:wifiPassword.invalid';
    else if (!isValidWifiKey(n.key)) key = 'profiles:wifiPassword.wrongLength';
  }
  return { ssid, key };
}

const hasIssue = (issues: object) => Object.values(issues).some(Boolean);

function wifiBlocked(n: EditorModel['network']): boolean {
  return hasIssue(wifiIssues(n));
}

function ipBlocked(n: EditorModel['network']): boolean {
  return n.ip === 'fixed' && (hasIssue(editorIpMissing(n)) || hasIssue(editorIpErrors(n)));
}

function networkBlocked(n: EditorModel['network']): boolean {
  return n.apply && (wifiBlocked(n) || ipBlocked(n));
}

function userBlocked(u: EditorModel['user']): boolean {
  return u.mode === 'now' && (!!userNameIssue(u.name) || !u.password || !!realNameIssue(u.realName));
}

/** i18n key of what is wrong with the chosen language, or null; the language and the time zone can both stay empty */
export function regionIssue(r: EditorModel['region']): string | null {
  return r.apply && r.mode === 'choose' && !isValidProfileLocale(r.locale) ? 'profiles:language.invalid' : null;
}

export interface ProfileProgress {
  status: Record<EditorGroup, GroupStatus>;
  done: number;
  total: number;
}

/** Per group: set, needs attention, or left at Armbian's defaults; `keyProblem` is a key source that serves no keys */
export function profileProgress(m: EditorModel, keyProblem = false): ProfileProgress {
  const n = m.network;
  const status: Record<EditorGroup, GroupStatus> = {
    name: m.name.trim() && (m.scope === 'all' || m.boards.length) ? 'set' : 'attn',
    network: !n.apply ? 'none' : networkBlocked(n) ? 'attn' : 'set',
    user: m.user.mode === 'later' ? 'none' : userBlocked(m.user) ? 'attn' : 'set',
    access: m.access.mode === 'password' ? 'none' : keySourceError(m.access) || extraRootKeyError(m) || keyProblem ? 'attn' : 'set',
    region: !m.region.apply ? 'none' : regionIssue(m.region) ? 'attn' : 'set',
    advanced: !trimProfileValue(m.remote) ? 'none' : remoteConfigIssue(m) ? 'attn' : 'set',
  };
  const done = EDITOR_GROUPS.filter((g) => status[g] === 'set').length;
  return { status, done, total: EDITOR_GROUPS.length };
}

export type BlockingGroup = { group: EditorGroup; more?: MoreKey; empty?: boolean };

/** The first group that stops a save, with the folded "More options" that holds the problem; null when it can save */
export function firstBlockingGroup(m: EditorModel): BlockingGroup | null {
  if (!m.name.trim() || (m.scope === 'some' && !m.boards.length)) return { group: 'name' };
  if (networkBlocked(m.network)) return { group: 'network', more: wifiBlocked(m.network) ? undefined : 'network' };
  if (userBlocked(m.user)) {
    const inMore = !userNameIssue(m.user.name) && !!m.user.password;
    return { group: 'user', more: inMore ? 'user' : undefined };
  }
  if (keySourceError(m.access)) return { group: 'access' };
  if (extraRootKeyError(m)) return { group: 'access', more: 'access' };
  if (regionIssue(m.region)) return { group: 'region' };
  if (remoteConfigIssue(m)) return { group: 'advanced' };
  // A profile that leaves every area at Armbian's defaults would write an empty preset
  return presetIsEmpty(editorConfig(m)) ? { group: 'network', empty: true } : null;
}

/** i18n key of why the profile cannot be saved (or created) yet, from the first blocking field; null when it can */
export function blockingReason(m: EditorModel, isNew: boolean): string | null {
  const blocking = firstBlockingGroup(m);
  if (!blocking) return null;
  const reason = !m.name.trim() ? 'name' : blocking.group === 'name' ? 'board' : blocking.empty ? 'empty' : 'fix';
  return `profiles:blocked.${isNew ? 'create' : 'save'}.${reason}`;
}

const NO_DEFAULTS = { timezone: '', locale: '' };

/** The group a saved profile must fix before it can be flashed under the current rules, or null */
export function profileNeedsFix(profile: AutoconfigProfile): EditorGroup | null {
  const { config } = profile;
  if ([config.rootKeyUrl, config.userKeyUrl].some((url) => url && trimProfileValue(url) && !isValidSshKeyLink(url))) return 'access';
  if (config.locale && !isValidProfileLocale(config.locale)) return 'region';
  return firstBlockingGroup(toEditorModel(profile, NO_DEFAULTS))?.group ?? null;
}

export function sameModel(a: EditorModel, b: EditorModel): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** A country named in the UI language; the English name where the WebView has no Intl.DisplayNames */
export function countryName(code: string, englishName: string, uiLanguage: string): string {
  try {
    return new Intl.DisplayNames([uiLanguage], { type: 'region' }).of(code) ?? englishName;
  } catch {
    return englishName;
  }
}

/** The country part of a glibc locale ("it_IT.UTF-8" gives IT), or '' for C.UTF-8 */
export function localeCountry(locale: string): string {
  return /^[a-z]+_([A-Z]{2})\b/.exec(locale)?.[1] ?? '';
}

export type FactIcon = 'cable' | 'wifi' | 'user' | 'keys' | 'lock' | 'globe';
/** ok: applied as shown; plain: Armbian asks or decides; off: set but not applied */
type FactTone = 'ok' | 'plain' | 'off';
export interface ProfileFact {
  icon: FactIcon;
  text: string;
  tone: FactTone;
}

/** What the board does at first boot with this profile, one line per area; `keyCount` is null until a check finds keys */
export function profileFacts(m: EditorModel, keyCount: number | null, keyProblem: boolean, t: Translate): ProfileFact[] {
  const sep = PROFILE_EDITOR.SEPARATOR;
  const n = m.network;
  const address = n.ip === 'fixed' ? n.address.trim() : '';
  const join = (parts: (string | false)[]) => parts.filter(Boolean).join(sep);
  const netText =
    n.mode === 'cable'
      ? join([t('profiles:connection.options.cable'), address || t('profiles:summary.automaticAddress')])
      : n.mode === 'wifi'
        ? join([t('profiles:connection.options.wifi'), n.ssid.trim(), address])
        : address
          ? t('profiles:summary.fixedWifi', { address })
          : t('profiles:summary.cableAndWifi');

  const userNow = createsUser(m);
  const a = m.access;
  const forge = a.source === 'link' || !editorKeyUrl(a) ? null : GITHUB_KEYS.label;
  let access: ProfileFact;
  if (a.mode === 'password') access = { icon: 'lock', text: t('profiles:login.options.password'), tone: 'plain' };
  else if (keySourceError(a) || extraRootKeyError(m) || keyProblem) access = { icon: 'keys', text: t('profiles:summary.keysMissing'), tone: 'off' };
  else if (keyCount !== null) {
    const source = forge ?? t('profiles:keySource.options.link');
    access = { icon: 'keys', text: t('profiles:summary.keys', { count: keyCount, source }), tone: 'ok' };
  } else {
    const text = forge ? t('profiles:summary.keysFromAccount', { forge }) : t('profiles:summary.keysFromLink');
    access = { icon: 'keys', text, tone: 'ok' };
  }

  const region: ProfileFact = !m.region.apply
    ? { icon: 'globe', text: t('profiles:defaults.label'), tone: 'plain' }
    : {
        icon: 'globe',
        text:
          m.region.mode === 'location'
            ? t('profiles:region.options.location')
            : m.region.timezone || m.region.locale || t('profiles:defaults.label'),
        tone: 'ok',
      };
  const network: ProfileFact = n.apply
    ? { icon: n.mode === 'cable' ? 'cable' : 'wifi', text: netText, tone: 'ok' }
    : { icon: 'wifi', text: t('profiles:defaults.label'), tone: 'plain' };

  return [
    network,
    {
      icon: 'user',
      text: userNow ? t('profiles:summary.user', { name: firstLoginUserName(m.user.name) }) : t('profiles:account.options.later'),
      tone: userNow ? 'ok' : 'plain',
    },
    access,
    region,
  ];
}

export interface ProfileSpec extends ProfileFact {
  /** i18n key of the area's label */
  label: string;
}

/** A saved profile's first-boot facts for the list card, in reading order; under its label the user is just the account */
export function profileSpec(profile: AutoconfigProfile, t: Translate): ProfileSpec[] {
  const model = toEditorModel(profile, { timezone: '', locale: '' });
  const [network, user, access, region] = profileFacts(model, null, false, t);
  const account = model.user.mode === 'now' ? firstLoginUserName(model.user.name) : '';
  return [
    { ...network, label: 'profiles:step.network.label' },
    { ...user, text: account || user.text, label: 'profiles:step.user.label' },
    { ...region, label: 'profiles:step.locale.label' },
    { ...access, label: 'profiles:step.access.label' },
  ];
}

export interface ProfileValue {
  icon: FactIcon;
  text: string;
}

/** What a saved profile sets. The network name stands without "Wi-Fi", which its icon already says */
export function profileValues(profile: AutoconfigProfile, t: Translate): ProfileValue[] {
  const { config } = profile;
  const wifi = `${t('profiles:connection.options.wifi')}${PROFILE_EDITOR.SEPARATOR}`;
  const values: ProfileValue[] = profileSpec(profile, t)
    .filter((fact) => fact.tone === 'ok')
    .map(({ icon, text }) => ({ icon, text: icon === 'wifi' && text.startsWith(wifi) ? text.slice(wifi.length) : text }));
  if (config.rootPassword && !values.some((value) => value.icon === 'user')) {
    values.push({ icon: 'lock', text: t('profiles:rootPassword.label') });
  }
  if (isSetProfileValue(config.remoteConfigUrl)) values.push({ icon: 'globe', text: t('profiles:remoteConfig.label') });
  return values;
}

export type ProfileWarning = 'notReady' | 'passwordsStay' | 'noZsh';

/** The one thing to know before writing this profile, the most serious first */
export function profileWarning(profile: AutoconfigProfile, image: ImageTraits): ProfileWarning | null {
  if (profileNeedsFix(profile) !== null) return 'notReady';
  if (image.keepsProfile && hasSecrets(profile.config)) return 'passwordsStay';
  return image.lacksZsh && profile.config.userShell === 'zsh' ? 'noZsh' : null;
}

export function profileScopeLabel(boards: readonly ProfileBoard[], t: Translate): string {
  if (boards.length === 0) return t('profiles:boards.options.all');
  if (boards.length === 1) return boards[0].name;
  return t('profiles:boards.count', { count: boards.length });
}
