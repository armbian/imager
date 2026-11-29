// SPDX-License-Identifier: GPL-2.0-or-later

import { strictEqual, deepStrictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { hasRemoteLocalConflict, isValidProfileLocale, isValidSshKeyLink, isValidWifiKey, isWifiRawPsk } from '../src/config/autoconfig';
import {
  extraRootKeyError, firstBlockingGroup, firstBootVerdict, fromEditorModel, profileNeedsFix, toEditorModel, wifiIssues,
} from '../src/config/profileEditorModel';
import { wizardStepError } from '../src/config/profileWizard';
import type { AutoconfigConfig, AutoconfigProfile } from '../src/types';
import type { Translate } from '../src/types/i18n';
import { isProfileRefusalError, translateFlashError } from '../src/utils/errorUtils';

const profile = (config: AutoconfigConfig): AutoconfigProfile => ({ id: 'test', updatedAt: 0, name: 'Test profile', config });
const editor = (config: AutoconfigConfig) => toEditorModel(profile(config), { timezone: '', locale: '' });
const translate: Translate = (key: string) => key;

test('Wi-Fi accepts open networks and counts UTF-8 bytes, not characters', () => {
  for (const key of ['', '12345678', '7 bytes ', 'é'.repeat(4), '界'.repeat(21), '😀'.repeat(15)]) {
    strictEqual(isValidWifiKey(key), true, JSON.stringify(key));
  }
  for (const key of ['1234567', 'é'.repeat(3), '界'.repeat(22), '😀'.repeat(16), 'é'.repeat(32)]) {
    strictEqual(isValidWifiKey(key), false, JSON.stringify(key));
  }
});

test('at 64 bytes a Wi-Fi key must contain exactly 64 ASCII hex digits', () => {
  const raw = '0aBf'.repeat(16);
  strictEqual(raw.length, 64);
  strictEqual(isWifiRawPsk(raw), true);
  strictEqual(isValidWifiKey(raw), true);
  strictEqual(isWifiRawPsk('f'.repeat(63) + '\n'), false);
  for (const key of [raw + '0', 'g'.repeat(64), 'f'.repeat(63) + '\n', 'ｆ'.repeat(64)]) {
    strictEqual(isValidWifiKey(key), false, JSON.stringify(key));
  }
});

test('the Wi-Fi key rule is shared by the saved-profile gate, editor and wizard only when Wi-Fi applies', () => {
  const config = { applyNetwork: true, wifiEnabled: true, wifiSsid: 'Home', wifiKey: 'é'.repeat(32) };
  const active = editor(config);
  const issue = 'settings.autoconfig.editor.wifiKeyBytes';
  strictEqual(wifiIssues(active.network).key, issue);
  strictEqual(wizardStepError('network', active), issue);
  strictEqual(firstBlockingGroup(active)?.group, 'network');
  strictEqual(profileNeedsFix(profile(config)), 'network');
  strictEqual(profileNeedsFix(profile({ ...config, wifiKey: '' })), null);
  strictEqual(profileNeedsFix(profile({ ...config, wifiEnabled: false, ethernetEnabled: true })), null);
  strictEqual(profileNeedsFix(profile({ ...config, applyNetwork: false, rootPassword: 'example' })), null);
});

test('public SSH key links require an explicit credential-free HTTPS authority', () => {
  for (const link of [
    '  HTTPS://example.invalid/authorized_keys  ',
    'https://example.invalid:8443/key%20list?account=@example',
    'https://example.invalid/keys',
    'https://[2001:db8::1]/keys',
  ]) strictEqual(isValidSshKeyLink(link), true, JSON.stringify(link));

  for (const link of [
    '', 'http://example.invalid/keys', 'file:///keys', 'https:example.invalid', 'https:///example.invalid',
    'https://\\example.invalid', 'https://?host=example.invalid', 'https://example.invalid/path with spaces',
    'https://user@example.invalid', 'https://user:pass@example.invalid', 'https://@example.invalid',
    'https://:@example.invalid', 'https://example.invalid:65536',
    `https://example.invalid/${String.fromCharCode(0x0085)}keys`,
    `https://example.invalid/${String.fromCharCode(0x009f)}keys`,
    `https://example.invalid/${String.fromCharCode(0x202e)}keys`,
  ]) strictEqual(isValidSshKeyLink(link), false, JSON.stringify(link));
});

test('the public SSH key link length limit is measured in UTF-8 bytes after trimming', () => {
  const prefix = 'https://example.invalid/';
  const max = `${prefix}${'é'.repeat(Math.floor((2048 - prefix.length) / 2))}${'x'.repeat((2048 - prefix.length) % 2)}`;
  strictEqual(new TextEncoder().encode(max).length, 2048);
  strictEqual(isValidSshKeyLink(` ${max} `), true);
  strictEqual(isValidSshKeyLink(`${max}x`), false);
});

test('invalid primary links are visible and blocked rather than normalized into forge accounts', () => {
  const config = { rootKeyUrl: 'https://github.com/ account.keys' };
  const model = editor(config);
  strictEqual(model.access.source, 'link');
  strictEqual(model.access.keyLink, config.rootKeyUrl);
  strictEqual(wizardStepError('access', model), 'settings.autoconfig.keys.publicHttpsLinkRequired');
  strictEqual(profileNeedsFix(profile(config)), 'access');
});

test('a saved extra root key can be repaired without losing or reassigning either source', () => {
  const userKeyUrl = 'https://example.invalid/user.keys';
  const config = { userName: 'example', userPassword: 'example', userKeyUrl, rootKeyUrl: 'http://example.invalid/root.keys' };
  const model = editor(config);
  strictEqual(profileNeedsFix(profile(config)), 'access');
  deepStrictEqual(firstBlockingGroup(model), { group: 'access', more: 'access' });
  strictEqual(extraRootKeyError(model), 'settings.autoconfig.keys.publicHttpsLinkRequired');

  const rootKeyUrl = 'https://example.invalid/root.keys';
  model.access.extraRootKeyUrl = ` ${rootKeyUrl} `;
  strictEqual(firstBlockingGroup(model), null);
  strictEqual(fromEditorModel(model).config.rootKeyUrl, rootKeyUrl);
  strictEqual(fromEditorModel(model).config.userKeyUrl, userKeyUrl);

  const rootOnly = { ...config, userKeyUrl: undefined, rootKeyUrl };
  strictEqual(profileNeedsFix(profile(rootOnly)), null);
  strictEqual(fromEditorModel(editor(rootOnly)).config.rootKeyUrl, rootKeyUrl);
  strictEqual(fromEditorModel(editor(rootOnly)).config.userKeyUrl, undefined);
});

test('remote presets keep their URL policy but cannot override any explicit local account fields', () => {
  const remoteConfigUrl = 'http://example.invalid/preset';
  const remoteOnly = { remoteConfigUrl, applyNetwork: true, ethernetEnabled: true };
  strictEqual(hasRemoteLocalConflict(remoteOnly), false);
  strictEqual(profileNeedsFix(profile(remoteOnly)), null);
  for (const local of [
    { userName: 'example' }, { userPassword: ' ' }, { userRealName: 'Name' }, { userShell: 'zsh' } as const,
    { userKeyUrl: 'https://example.invalid/keys' }, { rootPassword: ' ' }, { rootKeyUrl: 'https://example.invalid/root.keys' },
  ]) {
    const config = { ...remoteOnly, ...local };
    strictEqual(hasRemoteLocalConflict(config), true);
    strictEqual(profileNeedsFix(profile(config)), 'advanced');
  }
  const model = editor({ ...remoteOnly, userName: 'example', userPassword: 'example' });
  strictEqual(firstBlockingGroup(model)?.group, 'advanced');
  model.remote = '';
  strictEqual(firstBlockingGroup(model), null);
  strictEqual(firstBootVerdict(model, translate).title, 'settings.autoconfig.editor.verdictAccountConfigured');
});

test('locale validation checks UTF-8 syntax, not whether an image ships the locale', () => {
  for (const locale of ['', 'C.UTF-8', ' en_US.UTF-8 ', 'fil_PH.UTF-8', 'de.UTF-8', 'zz_ZZ.UTF-8']) {
    strictEqual(isValidProfileLocale(locale), true, locale);
  }
  for (const locale of ['c.UTF-8', 'en-us.UTF-8', 'en_US.utf8', 'en_US.UTF-8@euro', 'éé.UTF-8', 'x.UTF-8']) {
    strictEqual(isValidProfileLocale(locale), false, locale);
  }
  const invalid = { locale: 'en_US.utf8', timezone: 'Etc/UTC' };
  strictEqual(profileNeedsFix(profile(invalid)), 'region');
  strictEqual(wizardStepError('locale', editor(invalid)), 'settings.autoconfig.editor.localeFormat');
  const blank = { ...invalid, locale: String.fromCharCode(0x0085) };
  strictEqual(wizardStepError('locale', editor(blank)), 'settings.autoconfig.editor.regionNeedsBoth');
});

test('legacy empty profiles cannot be selected as if they apply settings', () => {
  strictEqual(profileNeedsFix(profile({})), 'network');
});

test('wrapped QDL profiles report the specific refusal instead of the generic QDL error', () => {
  for (const [tag, key] of Object.entries({
    AUTOCONFIG_USER_NAME_TAKEN: 'error.autoconfigUserNameTaken',
    AUTOCONFIG_USERS_UNREADABLE: 'error.autoconfigUsersUnreadable',
    AUTOCONFIG_EXISTING_USER: 'error.autoconfigExistingUser',
    AUTOCONFIG_REMOTE_LOCAL_CONFLICT: 'error.autoconfigRemoteLocalConflict',
    AUTOCONFIG_WIFI_KEY_INVALID: 'error.autoconfigWifiKeyInvalid',
    AUTOCONFIG_LOCALE_INVALID: 'error.autoconfigLocaleInvalid',
  })) {
    const error = `[QDL_AUTOCONFIG_FAILED] [${tag}] Profile refused`;
    strictEqual(isProfileRefusalError(error), true);
    strictEqual(translateFlashError(error, translate), key);
  }
});
