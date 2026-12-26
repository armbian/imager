// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import type {
  AutoconfigConfig,
  AutoconfigProfile,
  ProfileBoard,
  SshKeySource as KeyLookupSource,
  UserShell,
} from '../types';
import { staticIpErrors, trimmedOrUndefined, type StaticIpErrors } from '../utils';
import { AUTOCONFIG } from './constants';

/** Example values shown as input placeholders in the profile editor */
export const AUTOCONFIG_PLACEHOLDERS = {
  WIFI_SSID: 'MyHomeWiFi',
  STATIC_IP: '192.168.1.50',
  STATIC_MASK: '255.255.255.0',
  STATIC_GATEWAY: '192.168.1.1',
  STATIC_DNS: '8.8.8.8, 1.1.1.1',
  SSH_KEYS_URL: 'https://github.com/username.keys',
  USER_NAME: 'armbian',
  USER_REAL_NAME: 'Armbian User',
  REMOTE_CONFIG_URL: 'https://example.com/config.txt',
} as const;

/** Login shells offered for the first user. */
export const USER_SHELLS: readonly UserShell[] = ['bash', 'zsh'];

/** Convenience shortlist of common UTF-8 locales; the editor also allows free text. */
export const COMMON_LOCALES: readonly string[] = [
  'en_US.UTF-8',
  'en_GB.UTF-8',
  'de_DE.UTF-8',
  'es_ES.UTF-8',
  'fr_FR.UTF-8',
  'it_IT.UTF-8',
  'nl_NL.UTF-8',
  'pl_PL.UTF-8',
  'pt_PT.UTF-8',
  'pt_BR.UTF-8',
  'ru_RU.UTF-8',
  'sv_SE.UTF-8',
  'tr_TR.UTF-8',
  'uk_UA.UTF-8',
  'ja_JP.UTF-8',
  'ko_KR.UTF-8',
  'zh_CN.UTF-8',
  'zh_TW.UTF-8',
  'hr_HR.UTF-8',
  'sl_SI.UTF-8',
  'cs_CZ.UTF-8',
  'fi_FI.UTF-8',
  'da_DK.UTF-8',
  'nb_NO.UTF-8',
  'el_GR.UTF-8',
  'hu_HU.UTF-8',
  'ro_RO.UTF-8',
  'C.UTF-8',
];

/** Returns all IANA timezone names; falls back to a small set on older WebViews lacking Intl.supportedValuesOf. */
export function getTimezones(): string[] {
  const intl = Intl as typeof Intl & {
    supportedValuesOf?: (key: string) => string[];
  };
  if (typeof intl.supportedValuesOf === 'function') {
    try {
      return intl.supportedValuesOf('timeZone');
    } catch {
      // Fall through to the static fallback.
    }
  }
  return ['UTC', 'Europe/London', 'Europe/Berlin', 'America/New_York', 'Asia/Tokyo'];
}

type StaticIpConfig = Pick<AutoconfigConfig, 'staticIp' | 'staticMask' | 'staticGateway' | 'staticDns'>;

/** The static IP fields as they are saved and checked: trimmed, blank ones dropped. */
export function trimStaticIp<T extends StaticIpConfig>(c: T): T {
  return {
    ...c,
    staticIp: trimmedOrUndefined(c.staticIp),
    staticMask: trimmedOrUndefined(c.staticMask),
    staticGateway: trimmedOrUndefined(c.staticGateway),
    staticDns: trimmedOrUndefined(c.staticDns),
  };
}

export function staticIpConfigErrors(c: StaticIpConfig): StaticIpErrors {
  const s = trimStaticIp(c);
  return staticIpErrors(s.staticIp, s.staticMask, s.staticGateway, s.staticDns);
}

/** Offset of an IANA time zone right now, as "UTC+2"; empty when the WebView cannot tell. */
export function timezoneOffset(timeZone: string, at: Date = new Date()): string {
  try {
    const part = new Intl.DateTimeFormat('en-US', { timeZone, timeZoneName: 'shortOffset' })
      .formatToParts(at)
      .find((p) => p.type === 'timeZoneName')?.value;
    return part ? part.replace('GMT', 'UTC') : '';
  } catch {
    return '';
  }
}

/** A glibc locale ("it_IT.UTF-8") named in the UI language ("Italian (Italy)"); the raw value otherwise. */
export function localeLabel(locale: string, uiLanguage: string): string {
  const tag = locale.split('.')[0].replace('_', '-');
  try {
    return new Intl.DisplayNames([uiLanguage], { type: 'language' }).of(tag) ?? locale;
  } catch {
    return locale;
  }
}

/** The common locale that matches an app language ("pt-BR" gives pt_BR.UTF-8, "it" gives it_IT.UTF-8). */
export function localeForLanguage(language: string): string {
  const [lang, region] = language.split('-');
  const exact = region && COMMON_LOCALES.find((l) => l.startsWith(`${lang}_${region.toUpperCase()}.`));
  return exact || COMMON_LOCALES.find((l) => l.startsWith(`${lang}_`)) || '';
}

const utf8 = new TextEncoder();

export function isWifiRawPsk(key: string): boolean {
  return key.length === AUTOCONFIG.WIFI_PSK_HEX_LENGTH && !/[^0-9a-fA-F]/.test(key);
}

export function isWifiNameTooLong(name: string): boolean {
  return utf8.encode(name).length > AUTOCONFIG.WIFI_NAME_MAX;
}

export function isValidWifiKey(key: string): boolean {
  const bytes = utf8.encode(key).length;
  return bytes === 0 || (bytes >= AUTOCONFIG.WIFI_KEY_MIN && bytes <= AUTOCONFIG.WIFI_KEY_MAX) || isWifiRawPsk(key);
}

export function trimProfileValue(value: string): string {
  return value.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '');
}

// Twin of is_valid_locale in src-tauri/src/autoconfig.rs; @euro locales are not UTF-8.
const LOCALE_PATTERN = /^(?:(?:C|[A-Za-z]{2,3}(?:_[A-Za-z]{2})?)\.UTF-8|[A-Za-z]{2,3}_[A-Za-z]{2}(?:\.UTF-8)?@(?!euro$)[a-z]+)$/;

export function isValidProfileLocale(value: string): boolean {
  const locale = trimProfileValue(value);
  return !locale || LOCALE_PATTERN.test(locale);
}

export const SSH_KEY_LINK_ISSUE = 'settings.autoconfig.keys.publicHttpsLinkRequired';

// Twin of parse_key_url in src-tauri/src/ssh_keys.rs.
export function isValidSshKeyLink(raw: string): boolean {
  const value = trimProfileValue(raw);
  const prefix = AUTOCONFIG.SSH_KEY_URL_PREFIX;
  if (!value.toLowerCase().startsWith(prefix) || utf8.encode(value).length > AUTOCONFIG.SSH_KEY_URL_MAX_BYTES ||
      /[\\\p{White_Space}\p{Cc}\u200e\u200f\u202a-\u202e\u2066-\u2069]/u.test(value)) return false;
  const [authority] = value.slice(prefix.length).split(/[/?#]/, 1);
  if (!authority || authority.includes('@')) return false;
  try {
    const url = new URL(value);
    return !!url.hostname && !url.username && !url.password;
  } catch {
    return false;
  }
}

const isSetProfileValue = (value?: string | null): boolean => !!value && !!trimProfileValue(value);

export function hasLocalUserSettings(c: AutoconfigConfig): boolean {
  return isSetProfileValue(c.userName) || isSetProfileValue(c.userRealName) || isSetProfileValue(c.userKeyUrl) ||
    !!c.userPassword || !!c.userShell;
}

export function remoteOverridesLocal(c: AutoconfigConfig): boolean {
  return isSetProfileValue(c.remoteConfigUrl) &&
    (hasLocalUserSettings(c) || !!c.rootPassword || isSetProfileValue(c.rootKeyUrl));
}

// armbian-firstlogin writes the name in double quotes and the password as a YAML block, both through echo -e.
export const hasUnsafeSsidChar = (ssid: string): boolean => /["\\]/.test(ssid);
export const hasUnsafeWifiKeyChar = (key: string): boolean => key.includes('\\');

/** System users and groups of a stock Armbian image; the backend also refuses any name already in the image. */
export const RESERVED_USER_NAMES: ReadonlySet<string> = new Set([
  'root', 'daemon', 'bin', 'sys', 'sync', 'games', 'man', 'lp', 'mail', 'news', 'uucp', 'proxy', 'backup', 'list',
  'irc', 'gnats', 'nobody', 'sshd', 'messagebus', 'avahi', 'polkitd', 'ntp', 'chrony',
  'adm', 'tty', 'disk', 'kmem', 'dialout', 'cdrom', 'floppy', 'sudo', 'audio', 'dip', 'video', 'plugdev', 'users',
  'staff', 'input', 'render', 'kvm', 'netdev', 'lpadmin', 'sgx',
]);

export type ProfileGlyph = 'wifi' | 'cable' | 'user' | 'timezone' | 'keys';

export function profileGlyphs(c: AutoconfigConfig): ProfileGlyph[] {
  const glyphs: ProfileGlyph[] = [];
  if (c.applyNetwork) {
    if (c.wifiEnabled) glyphs.push('wifi');
    else if (c.ethernetEnabled) glyphs.push('cable');
  }
  if (c.userName?.trim()) glyphs.push('user');
  if (c.timezone || c.langBasedOnLocation) glyphs.push('timezone');
  if (c.userKeyUrl || c.rootKeyUrl) glyphs.push('keys');
  return glyphs;
}

// Twin of has_content in src-tauri/src/autoconfig.rs; render_preset appends its defaults only after that check.
export function presetIsEmpty(c: AutoconfigConfig): boolean {
  const verbatim = (v?: string | null) => !!v;
  const trimmed = (v?: string | null) => !!v?.trim();
  return !(
    c.applyNetwork === true ||
    trimmed(c.locale) ||
    trimmed(c.timezone) ||
    typeof c.langBasedOnLocation === 'boolean' ||
    verbatim(c.rootPassword) ||
    trimmed(c.rootKeyUrl) ||
    trimmed(c.userName) ||
    verbatim(c.userPassword) ||
    trimmed(c.userKeyUrl) ||
    !!c.userShell ||
    trimmed(c.userRealName) ||
    trimmed(c.remoteConfigUrl) ||
    typeof c.installClone === 'boolean'
  );
}

/** Where public SSH keys come from: a forge account the app turns into a URL, or any link. */
export type SshKeySource = 'github' | 'gitlab' | 'link';

/** Forge key endpoints. Labels are brand names, never translated. */
export const SSH_KEY_FORGES = {
  github: { label: 'GitHub', prefix: 'https://github.com/', display: 'github.com/' },
  gitlab: { label: 'GitLab', prefix: 'https://gitlab.com/', display: 'gitlab.com/' },
} as const;

const SSH_KEYS_SUFFIX = '.keys';

const KEY_USER_PATTERN: Record<keyof typeof SSH_KEY_FORGES, RegExp> = {
  github: /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/,
  gitlab: /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,254}$/,
};

export function isValidKeyUser(forge: keyof typeof SSH_KEY_FORGES, user: string): boolean {
  return KEY_USER_PATTERN[forge].test(user.trim());
}

export function forgeKeysUrl(forge: keyof typeof SSH_KEY_FORGES, user: string): string {
  return `${SSH_KEY_FORGES[forge].prefix}${user.trim()}${SSH_KEYS_SUFFIX}`;
}

/** Inverse of forgeKeysUrl: the forge and a valid user, or null for any other link. */
export function parseForgeKeysUrl(url: string): { forge: keyof typeof SSH_KEY_FORGES; user: string } | null {
  for (const forge of Object.keys(SSH_KEY_FORGES) as (keyof typeof SSH_KEY_FORGES)[]) {
    const prefix = SSH_KEY_FORGES[forge].prefix;
    if (!url.startsWith(prefix) || !url.endsWith(SSH_KEYS_SUFFIX)) continue;
    const user = url.slice(prefix.length, url.length - SSH_KEYS_SUFFIX.length);
    if (isValidKeyUser(forge, user)) return { forge, user };
  }
  return null;
}

export function keyLookupSource(source: SshKeySource): KeyLookupSource {
  return source === 'link' ? 'url' : source;
}

/** ISO 3166-1 alpha-2 country code paired with an English display name. */
export interface CountryOption {
  code: string;
  name: string;
}

/** ISO 3166-1 alpha-2 country codes for the Wi-Fi regulatory domain selector. */
export const WIFI_COUNTRY_CODES: readonly CountryOption[] = [
  { code: 'AD', name: 'Andorra' },
  { code: 'AE', name: 'United Arab Emirates' },
  { code: 'AF', name: 'Afghanistan' },
  { code: 'AG', name: 'Antigua and Barbuda' },
  { code: 'AI', name: 'Anguilla' },
  { code: 'AL', name: 'Albania' },
  { code: 'AM', name: 'Armenia' },
  { code: 'AN', name: 'Netherlands Antilles' },
  { code: 'AO', name: 'Angola' },
  { code: 'AR', name: 'Argentina' },
  { code: 'AS', name: 'American Samoa' },
  { code: 'AT', name: 'Austria' },
  { code: 'AU', name: 'Australia' },
  { code: 'AW', name: 'Aruba' },
  { code: 'AZ', name: 'Azerbaijan' },
  { code: 'BA', name: 'Bosnia and Herzegovina' },
  { code: 'BB', name: 'Barbados' },
  { code: 'BD', name: 'Bangladesh' },
  { code: 'BE', name: 'Belgium' },
  { code: 'BF', name: 'Burkina Faso' },
  { code: 'BG', name: 'Bulgaria' },
  { code: 'BH', name: 'Bahrain' },
  { code: 'BI', name: 'Burundi' },
  { code: 'BJ', name: 'Benin' },
  { code: 'BL', name: 'Saint Barthelemy' },
  { code: 'BM', name: 'Bermuda' },
  { code: 'BN', name: 'Brunei Darussalam' },
  { code: 'BO', name: 'Bolivia' },
  { code: 'BR', name: 'Brazil' },
  { code: 'BS', name: 'Bahamas' },
  { code: 'BT', name: 'Bhutan' },
  { code: 'BW', name: 'Botswana' },
  { code: 'BY', name: 'Belarus' },
  { code: 'BZ', name: 'Belize' },
  { code: 'CA', name: 'Canada' },
  { code: 'CD', name: 'Congo (Kinshasa)' },
  { code: 'CF', name: 'Central African Republic' },
  { code: 'CG', name: 'Congo (Brazzaville)' },
  { code: 'CH', name: 'Switzerland' },
  { code: 'CI', name: "Cote d'Ivoire" },
  { code: 'CL', name: 'Chile' },
  { code: 'CM', name: 'Cameroon' },
  { code: 'CN', name: 'China' },
  { code: 'CO', name: 'Colombia' },
  { code: 'CR', name: 'Costa Rica' },
  { code: 'CU', name: 'Cuba' },
  { code: 'CV', name: 'Cabo Verde' },
  { code: 'CX', name: 'Christmas Island' },
  { code: 'CY', name: 'Cyprus' },
  { code: 'CZ', name: 'Czechia' },
  { code: 'DE', name: 'Germany' },
  { code: 'DJ', name: 'Djibouti' },
  { code: 'DK', name: 'Denmark' },
  { code: 'DM', name: 'Dominica' },
  { code: 'DO', name: 'Dominican Republic' },
  { code: 'DZ', name: 'Algeria' },
  { code: 'EC', name: 'Ecuador' },
  { code: 'EE', name: 'Estonia' },
  { code: 'EG', name: 'Egypt' },
  { code: 'ER', name: 'Eritrea' },
  { code: 'ES', name: 'Spain' },
  { code: 'ET', name: 'Ethiopia' },
  { code: 'FI', name: 'Finland' },
  { code: 'FJ', name: 'Fiji' },
  { code: 'FM', name: 'Micronesia' },
  { code: 'FR', name: 'France' },
  { code: 'GA', name: 'Gabon' },
  { code: 'GB', name: 'United Kingdom' },
  { code: 'GD', name: 'Grenada' },
  { code: 'GE', name: 'Georgia' },
  { code: 'GF', name: 'French Guiana' },
  { code: 'GH', name: 'Ghana' },
  { code: 'GL', name: 'Greenland' },
  { code: 'GM', name: 'Gambia' },
  { code: 'GN', name: 'Guinea' },
  { code: 'GP', name: 'Guadeloupe' },
  { code: 'GQ', name: 'Equatorial Guinea' },
  { code: 'GR', name: 'Greece' },
  { code: 'GT', name: 'Guatemala' },
  { code: 'GU', name: 'Guam' },
  { code: 'GW', name: 'Guinea-Bissau' },
  { code: 'GY', name: 'Guyana' },
  { code: 'HK', name: 'Hong Kong' },
  { code: 'HN', name: 'Honduras' },
  { code: 'HR', name: 'Croatia' },
  { code: 'HT', name: 'Haiti' },
  { code: 'HU', name: 'Hungary' },
  { code: 'ID', name: 'Indonesia' },
  { code: 'IE', name: 'Ireland' },
  { code: 'IL', name: 'Israel' },
  { code: 'IN', name: 'India' },
  { code: 'IQ', name: 'Iraq' },
  { code: 'IR', name: 'Iran' },
  { code: 'IS', name: 'Iceland' },
  { code: 'IT', name: 'Italy' },
  { code: 'JM', name: 'Jamaica' },
  { code: 'JO', name: 'Jordan' },
  { code: 'JP', name: 'Japan' },
  { code: 'KE', name: 'Kenya' },
  { code: 'KG', name: 'Kyrgyzstan' },
  { code: 'KH', name: 'Cambodia' },
  { code: 'KI', name: 'Kiribati' },
  { code: 'KM', name: 'Comoros' },
  { code: 'KN', name: 'Saint Kitts and Nevis' },
  { code: 'KP', name: 'North Korea' },
  { code: 'KR', name: 'South Korea' },
  { code: 'KW', name: 'Kuwait' },
  { code: 'KY', name: 'Cayman Islands' },
  { code: 'KZ', name: 'Kazakhstan' },
  { code: 'LA', name: 'Laos' },
  { code: 'LB', name: 'Lebanon' },
  { code: 'LC', name: 'Saint Lucia' },
  { code: 'LI', name: 'Liechtenstein' },
  { code: 'LK', name: 'Sri Lanka' },
  { code: 'LR', name: 'Liberia' },
  { code: 'LS', name: 'Lesotho' },
  { code: 'LT', name: 'Lithuania' },
  { code: 'LU', name: 'Luxembourg' },
  { code: 'LV', name: 'Latvia' },
  { code: 'LY', name: 'Libya' },
  { code: 'MA', name: 'Morocco' },
  { code: 'MC', name: 'Monaco' },
  { code: 'MD', name: 'Moldova' },
  { code: 'ME', name: 'Montenegro' },
  { code: 'MF', name: 'Saint Martin' },
  { code: 'MG', name: 'Madagascar' },
  { code: 'MH', name: 'Marshall Islands' },
  { code: 'MK', name: 'North Macedonia' },
  { code: 'ML', name: 'Mali' },
  { code: 'MM', name: 'Myanmar' },
  { code: 'MN', name: 'Mongolia' },
  { code: 'MO', name: 'Macao' },
  { code: 'MP', name: 'Northern Mariana Islands' },
  { code: 'MQ', name: 'Martinique' },
  { code: 'MR', name: 'Mauritania' },
  { code: 'MT', name: 'Malta' },
  { code: 'MU', name: 'Mauritius' },
  { code: 'MV', name: 'Maldives' },
  { code: 'MW', name: 'Malawi' },
  { code: 'MX', name: 'Mexico' },
  { code: 'MY', name: 'Malaysia' },
  { code: 'MZ', name: 'Mozambique' },
  { code: 'NA', name: 'Namibia' },
  { code: 'NE', name: 'Niger' },
  { code: 'NG', name: 'Nigeria' },
  { code: 'NI', name: 'Nicaragua' },
  { code: 'NL', name: 'Netherlands' },
  { code: 'NO', name: 'Norway' },
  { code: 'NP', name: 'Nepal' },
  { code: 'NR', name: 'Nauru' },
  { code: 'NZ', name: 'New Zealand' },
  { code: 'OM', name: 'Oman' },
  { code: 'PA', name: 'Panama' },
  { code: 'PE', name: 'Peru' },
  { code: 'PF', name: 'French Polynesia' },
  { code: 'PG', name: 'Papua New Guinea' },
  { code: 'PH', name: 'Philippines' },
  { code: 'PK', name: 'Pakistan' },
  { code: 'PL', name: 'Poland' },
  { code: 'PM', name: 'Saint Pierre and Miquelon' },
  { code: 'PR', name: 'Puerto Rico' },
  { code: 'PT', name: 'Portugal' },
  { code: 'PW', name: 'Palau' },
  { code: 'PY', name: 'Paraguay' },
  { code: 'QA', name: 'Qatar' },
  { code: 'RE', name: 'Reunion' },
  { code: 'RO', name: 'Romania' },
  { code: 'RS', name: 'Serbia' },
  { code: 'RU', name: 'Russia' },
  { code: 'RW', name: 'Rwanda' },
  { code: 'SA', name: 'Saudi Arabia' },
  { code: 'SB', name: 'Solomon Islands' },
  { code: 'SC', name: 'Seychelles' },
  { code: 'SD', name: 'Sudan' },
  { code: 'SE', name: 'Sweden' },
  { code: 'SG', name: 'Singapore' },
  { code: 'SI', name: 'Slovenia' },
  { code: 'SK', name: 'Slovakia' },
  { code: 'SL', name: 'Sierra Leone' },
  { code: 'SM', name: 'San Marino' },
  { code: 'SN', name: 'Senegal' },
  { code: 'SO', name: 'Somalia' },
  { code: 'SR', name: 'Suriname' },
  { code: 'SS', name: 'South Sudan' },
  { code: 'ST', name: 'Sao Tome and Principe' },
  { code: 'SV', name: 'El Salvador' },
  { code: 'SY', name: 'Syria' },
  { code: 'SZ', name: 'Eswatini' },
  { code: 'TC', name: 'Turks and Caicos Islands' },
  { code: 'TD', name: 'Chad' },
  { code: 'TG', name: 'Togo' },
  { code: 'TH', name: 'Thailand' },
  { code: 'TJ', name: 'Tajikistan' },
  { code: 'TL', name: 'Timor-Leste' },
  { code: 'TM', name: 'Turkmenistan' },
  { code: 'TN', name: 'Tunisia' },
  { code: 'TO', name: 'Tonga' },
  { code: 'TR', name: 'Turkiye' },
  { code: 'TT', name: 'Trinidad and Tobago' },
  { code: 'TV', name: 'Tuvalu' },
  { code: 'TW', name: 'Taiwan' },
  { code: 'TZ', name: 'Tanzania' },
  { code: 'UA', name: 'Ukraine' },
  { code: 'UG', name: 'Uganda' },
  { code: 'US', name: 'United States' },
  { code: 'UY', name: 'Uruguay' },
  { code: 'UZ', name: 'Uzbekistan' },
  { code: 'VC', name: 'Saint Vincent and the Grenadines' },
  { code: 'VE', name: 'Venezuela' },
  { code: 'VI', name: 'Virgin Islands (U.S.)' },
  { code: 'VN', name: 'Vietnam' },
  { code: 'VU', name: 'Vanuatu' },
  { code: 'WF', name: 'Wallis and Futuna' },
  { code: 'WS', name: 'Samoa' },
  { code: 'YE', name: 'Yemen' },
  { code: 'YT', name: 'Mayotte' },
  { code: 'ZA', name: 'South Africa' },
  { code: 'ZM', name: 'Zambia' },
  { code: 'ZW', name: 'Zimbabwe' },
];

/** An empty list means the profile is offered for every board */
export function profileBoards(p: AutoconfigProfile): ProfileBoard[] {
  return p.boards ?? [];
}

/** A null board (custom image with no known board) only gets the all-board profiles */
export function isProfileOfferedFor(p: AutoconfigProfile, boardSlug: string | null): boolean {
  const boards = profileBoards(p);
  if (boards.length === 0) return true;
  return boardSlug !== null && boards.some((b) => b.slug === boardSlug);
}
