// SPDX-License-Identifier: GPL-2.0-or-later

import { strictEqual, deepStrictEqual } from 'node:assert/strict';
import { test } from 'node:test';
import { hasSecrets, isValidProfileLocale, isValidSshKeyLink, isValidWifiKey, isWifiRawPsk, remoteOverridesLocal } from '../../src/config/autoconfig';
import {
  extraRootKeyError, firstBlockingGroup, fromEditorModel, profileFacts, profileNeedsFix, profileProgress, profileValues, profileWarning,
  remoteConfigIssue, remoteNeedsCable, remoteReplacesAccount, rootPasswordCopy, toEditorModel, userNameIssue, wifiIssues,
} from '../../src/config/profileEditorModel';
import { IMAGE_VARIANT } from '../../src/config/constants';
import { wizardStepError } from '../../src/config/profileWizard';
import { IMAGE_FORMAT, type AutoconfigConfig, type AutoconfigProfile } from '../../src/types';
import type { Translate } from '../../src/types/i18n';
import { buildLocalImage } from '../../src/utils';
import { canRetryFlash, isProfileRefusalError, translateFlashError } from '../../src/utils/errorUtils';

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
    'https://\\example.invalid', 'https://example.invalid\\@127.0.0.1/keys', 'https://?host=example.invalid', 'https://example.invalid/path with spaces',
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

test('a profile with keys from a service no longer offered opens as a link and saves the same address', () => {
  const config = { userName: 'example', userPassword: 'example', userKeyUrl: 'https://gitlab.com/j.doe.keys' };
  const model = editor(config);
  strictEqual(model.access.source, 'link');
  strictEqual(model.access.keyLink, config.userKeyUrl);
  strictEqual(profileNeedsFix(profile(config)), null);
  strictEqual(fromEditorModel(model).config.userKeyUrl, config.userKeyUrl);
});

test('a GitHub account is read back from its address, and nothing else is', () => {
  const github = editor({ userName: 'example', userPassword: 'example', userKeyUrl: 'https://github.com/octo-cat.keys' });
  deepStrictEqual([github.access.source, github.access.keyUser], ['github', 'octo-cat']);
  strictEqual(fromEditorModel(github).config.userKeyUrl, 'https://github.com/octo-cat.keys');
  for (const url of ['https://github.com/octocat', 'https://github.com/a/b.keys', 'https://github.com/.keys']) {
    strictEqual(editor({ userName: 'example', userPassword: 'example', userKeyUrl: url }).access.source, 'link', url);
  }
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

// The groups of base-passwd, cron and bluez: a user of the same name cannot be created at the first boot.
test('no group every image already has is accepted as a user name', () => {
  for (const name of [
    'adm', 'audio', 'backup', 'bin', 'cdrom', 'daemon', 'dialout', 'dip', 'disk', 'fax', 'floppy', 'games', 'irc', 'kmem', 'list', 'lp', 'mail',
    'man', 'news', 'nogroup', 'operator', 'plugdev', 'proxy', 'root', 'sasl', 'shadow', 'src', 'staff', 'sudo', 'sys', 'tape', 'tty', 'users',
    'utmp', 'uucp', 'video', 'voice', 'www-data', 'crontab', 'bluetooth',
  ]) {
    strictEqual(userNameIssue(name), 'reserved', name);
  }
});

// Read inside real images: minimal, Xfce, GNOME and KDE, on Debian 13, Ubuntu 24.04 and 26.04.
test('no account a real Armbian image brings along is accepted as a user name', () => {
  for (const name of [
    'avahi-autoipd', 'clock', 'colord', 'cups-pk-helper', 'dhcpcd', 'docker', 'fwupd-refresh', 'gdm', 'geoclue', 'gnome-remote-desktop', 'gpio',
    'i2c', 'iperf3', 'lightdm', 'nm-openvpn', 'nopasswdlogin', 'pipewire', 'pulse', 'pulse-access', 'rdma', 'scanner', 'sddm', 'spi', 'ssl-cert',
    'statd', 'syslog', 'systemd-journal', 'systemd-network', 'systemd-resolve', 'systemd-timesync', 'tss', 'vnstat',
  ]) {
    strictEqual(userNameIssue(name), 'reserved', name);
  }
});

test('the user name follows the first-boot script', () => {
  for (const name of ['my_user', 'my-user', 'MyUser', 'a', 'pi4', 'user_', ' my_user ', 'a'.repeat(32)]) {
    strictEqual(userNameIssue(name), null, JSON.stringify(name));
    strictEqual(profileNeedsFix(profile({ userName: name, userPassword: 'example' })), null, JSON.stringify(name));
  }
  for (const name of ['john.doe', '_user', '-user', '4pi', 'my user', 'józef', 'user$']) {
    strictEqual(userNameIssue(name), 'pattern', JSON.stringify(name));
    strictEqual(profileNeedsFix(profile({ userName: name, userPassword: 'example' })), 'user', JSON.stringify(name));
  }
  strictEqual(userNameIssue(''), 'required');
  strictEqual(userNameIssue('a'.repeat(33)), 'tooLong');
  strictEqual(userNameIssue('Root'), 'reserved');
});

test('the Wi-Fi name and password each refuse only what breaks the first-boot network file', () => {
  const wifi = (wifiSsid: string, wifiKey?: string) => {
    const config = { applyNetwork: true, wifiEnabled: true, wifiSsid, wifiKey };
    return { issues: wifiIssues(editor(config).network), needsFix: profileNeedsFix(profile(config)) };
  };
  for (const key of ['pass"word', '"quoted"', 'ends with ', "it's $HOME", undefined]) {
    deepStrictEqual(wifi('Home', key), { issues: { ssid: undefined, key: undefined }, needsFix: null }, JSON.stringify(key));
  }
  strictEqual(wifi('Home', 'pass\\word').issues.key, 'settings.autoconfig.editor.wifiKeyBackslash');
  strictEqual(wifi('Home', ' password').issues.key, 'settings.autoconfig.editor.wifiKeyLeadingSpace');
  strictEqual(wifi('Home', 'pass\\word').needsFix, 'network');
  strictEqual(wifi('Home', ' password').needsFix, 'network');
  for (const ssid of ['My "Home"', 'Home\\5G']) {
    strictEqual(wifi(ssid).issues.ssid, 'settings.autoconfig.editor.wifiNameBadChars', ssid);
    strictEqual(wifi(ssid).needsFix, 'network', ssid);
  }
  for (const ssid of ["Dan's café 5G", 'x'.repeat(32), 'é'.repeat(16)]) strictEqual(wifi(ssid).needsFix, null, ssid);
  for (const ssid of ['x'.repeat(33), 'é'.repeat(17)]) {
    strictEqual(wifi(ssid).issues.ssid, 'settings.autoconfig.editor.wifiNameTooLong', ssid);
    strictEqual(wifi(ssid).needsFix, 'network', ssid);
  }
});

test('a remote config next to local account settings is a note, never a block', () => {
  const remoteConfigUrl = 'http://example.invalid/preset';
  const remoteOnly = { remoteConfigUrl, applyNetwork: true, ethernetEnabled: true };
  strictEqual(remoteOverridesLocal(remoteOnly), false);
  strictEqual(remoteReplacesAccount(editor(remoteOnly)), false);
  strictEqual(profileNeedsFix(profile(remoteOnly)), null);
  for (const local of [
    { userName: 'my_user', userPassword: 'example' },
    { userName: 'example', userPassword: 'example', userKeyUrl: 'https://example.invalid/keys', userShell: 'zsh' } as const,
    { rootPassword: 'example' },
    { rootKeyUrl: 'https://example.invalid/root.keys' },
  ]) {
    const config = { ...remoteOnly, ...local };
    const model = editor(config);
    strictEqual(profileNeedsFix(profile(config)), null, JSON.stringify(local));
    strictEqual(remoteConfigIssue(model), null);
    strictEqual(remoteReplacesAccount(model), true, JSON.stringify(local));
    strictEqual(profileProgress(model).status.advanced, 'set');
    strictEqual(fromEditorModel(model).config.remoteConfigUrl, remoteConfigUrl);
  }
  const broken = { ...remoteOnly, remoteConfigUrl: 'ftp://example.invalid/preset' };
  strictEqual(profileNeedsFix(profile(broken)), 'advanced');
});

test('locale validation checks UTF-8 syntax, not whether an image ships the locale', () => {
  for (const locale of ['', 'C.UTF-8', ' en_US.UTF-8 ', 'fil_PH.UTF-8', 'de.UTF-8', 'zz_ZZ.UTF-8', 'sr_RS@latin', 'ca_ES@valencia']) {
    strictEqual(isValidProfileLocale(locale), true, locale);
  }
  for (const locale of ['c.UTF-8', 'en-us.UTF-8', 'en_US.utf8', 'de_DE@euro', 'en_US.UTF-8@euro', 'sr_RS@', 'sr@latin', 'éé.UTF-8', 'x.UTF-8']) {
    strictEqual(isValidProfileLocale(locale), false, locale);
  }
  const invalid = { locale: 'en_US.utf8', timezone: 'Etc/UTC' };
  strictEqual(profileNeedsFix(profile(invalid)), 'region');
  strictEqual(wizardStepError('locale', editor(invalid)), 'settings.autoconfig.editor.localeFormat');
});

test('a region with only a language or only a time zone is valid and is saved as it is', () => {
  for (const config of [
    { langBasedOnLocation: false, locale: 'it_IT.UTF-8' },
    { langBasedOnLocation: false, locale: 'sr_RS@latin' },
    { langBasedOnLocation: false, timezone: 'Europe/Rome' },
    { locale: 'it_IT.UTF-8' },
    { timezone: 'Europe/Rome' },
  ]) {
    const model = editor(config);
    strictEqual(profileNeedsFix(profile(config)), null, JSON.stringify(config));
    strictEqual(wizardStepError('locale', model), null, JSON.stringify(config));
    strictEqual(profileProgress(model).status.region, 'set');
    deepStrictEqual(fromEditorModel(model).config, { ...config, langBasedOnLocation: false });
  }
  const languageOnly = profileFacts(editor({ locale: 'it_IT.UTF-8' }), null, false, translate);
  strictEqual(languageOnly[3].text, 'it_IT.UTF-8');
});

test('an empty root password reads as the user one only when the profile creates a user', () => {
  strictEqual(rootPasswordCopy(editor({ userName: 'my-user', userPassword: 'example' })).hint, 'settings.autoconfig.editor.rootHintUser');
  strictEqual(rootPasswordCopy(editor({ rootKeyUrl: 'https://example.invalid/keys' })).hint, 'settings.autoconfig.editor.rootHint');
});

test('a remote config asks for a cable only when Wi-Fi is the one network the profile sets', () => {
  const remote = (config: AutoconfigConfig) => remoteNeedsCable(editor({ remoteConfigUrl: 'https://example.invalid/preset', ...config }));
  const wifi = { applyNetwork: true, wifiEnabled: true, wifiSsid: 'Home' };
  strictEqual(remote(wifi), true);
  strictEqual(remote({ ...wifi, ethernetEnabled: true }), false);
  strictEqual(remote({ applyNetwork: true, ethernetEnabled: true }), false);
  strictEqual(remote({}), false);
  strictEqual(remoteNeedsCable(editor(wifi)), false);
});

test('legacy empty profiles cannot be selected as if they apply settings', () => {
  strictEqual(profileNeedsFix(profile({})), 'network');
});

test('Retry is offered only where a second try can end differently', () => {
  for (const error of ['write failed', '[AUTOCONFIG_NO_SPACE] x', '[QDL_AUTOCONFIG_FAILED] [SSH_KEYS_NETWORK] x', '[NO_SPACE] x', '[QDL_MULTIPLE_DEVICES] x']) strictEqual(canRetryFlash(error, false), true, error);
  for (const error of ['[AUTOCONFIG_USER_NAME_OLD_IMAGE] x', '[AUTOCONFIG_FAILED] x', '[QDL_DISCONNECTED] x', '[QDL_DEVICE_NOT_FOUND] x', '[QDL_CONNECTION_FAILED] x', '[QDL_DRIVER_MISSING] x', '[QDL_PERMISSION_DENIED] x', '[QDL_ERROR] x', '[QDL_UFS_BLANK] x']) strictEqual(canRetryFlash(error, false), false, error);
});

test('a board silent before the write asks to be selected again, whatever step it stopped at', () => {
  const error = '[QDL_CONNECTION_FAILED] Failed to read firehose welcome: [QDL_DISCONNECTED] timed out';
  strictEqual(translateFlashError(error, (key) => key), 'error.qdlDisconnected');
  strictEqual(canRetryFlash(error, false), false);
});

test('wrapped QDL profiles report the specific refusal instead of the generic QDL error', () => {
  for (const [tag, key] of Object.entries({
    AUTOCONFIG_USER_NAME_TAKEN: 'error.autoconfigUserNameTaken',
    AUTOCONFIG_USERS_UNREADABLE: 'error.autoconfigUsersUnreadable',
    AUTOCONFIG_EXISTING_USER: 'error.autoconfigExistingUser',
    AUTOCONFIG_WIFI_KEY_INVALID: 'error.autoconfigWifiKeyInvalid',
    AUTOCONFIG_LOCALE_INVALID: 'error.autoconfigLocaleInvalid',
  })) {
    const error = `[QDL_AUTOCONFIG_FAILED] [${tag}] Profile refused`;
    strictEqual(isProfileRefusalError(error), true);
    strictEqual(translateFlashError(error, translate), key);
  }
});

test('a profile that could not be added never counts against the image', () => {
  for (const error of [
    '[AUTOCONFIG_FAILED] Could not add the profile',
    '[QDL_AUTOCONFIG_FAILED] Unsupported system layout',
    '[QDL_AUTOCONFIG_FAILED] [AUTOCONFIG_FAILED] Could not add the profile',
  ]) {
    strictEqual(isProfileRefusalError(error), true, error);
    strictEqual(translateFlashError(error, translate), 'error.autoconfigFailed', error);
  }
  strictEqual(translateFlashError('[AUTOCONFIG_FAILED] [AUTOCONFIG_LOCALE_INVALID] x', translate), 'error.autoconfigLocaleInvalid');
  for (const error of ['[WRITE_FAILED:1024] x', '[VERIFY_MISMATCH] x', '[QDL_ERROR] x']) {
    strictEqual(isProfileRefusalError(error), false, error);
  }
});

test('the password warning needs a live image and a profile with something to hide', () => {
  const image = (name: string, keepsProfile: boolean) =>
    buildLocalImage({ variant: IMAGE_VARIANT.CUSTOM, name, size: 1, path: `/images/${name}`, format: IMAGE_FORMAT.BLOCK, keepsProfile });
  strictEqual(image('renamed.img', true).keeps_profile, true);
  strictEqual(image('disk.iso', false).keeps_profile, false);

  strictEqual(hasSecrets({ userPassword: 'secret' }), true);
  strictEqual(hasSecrets({ rootPassword: 'secret' }), true);
  strictEqual(hasSecrets({ applyNetwork: true, wifiEnabled: true, wifiKey: 'secret-key' }), true);
  strictEqual(hasSecrets({ applyNetwork: false, wifiEnabled: true, wifiKey: 'secret-key' }), false);
  strictEqual(hasSecrets({ userName: 'mario', timezone: 'Europe/Rome' }), false);
});

test('a profile gives one warning, the most serious first', () => {
  const broken = { applyNetwork: true, wifiEnabled: true, wifiSsid: '', wifiKey: 'secret-key' };
  const user = { userName: 'mario', userPassword: 'secret' };
  for (const [name, config, keepsProfile, lacksZsh, want] of [
    ['not ready wins over all', { ...broken, ...user, userShell: 'zsh' }, true, true, 'notReady'],
    ['passwords win over the shell', { ...user, userShell: 'zsh' }, true, true, 'passwordsStay'],
    ['zsh on an image without it', { ...user, userShell: 'zsh' }, false, true, 'noZsh'],
    ['zsh on an image that has it', { ...user, userShell: 'zsh' }, false, false, null],
    ['bash on an image without zsh', { ...user, userShell: 'bash' }, false, true, null],
    ['no shell chosen', user, false, true, null],
  ] satisfies [string, AutoconfigConfig, boolean, boolean, string | null][]) {
    strictEqual(profileWarning(profile(config), { keepsProfile, lacksZsh }), want, name);
  }
});

test('the values of a profile name everything it sets, and the network without its kind', () => {
  const texts = (config: AutoconfigConfig) => profileValues(profile(config), translate).map((value) => value.text);
  const icons = (config: AutoconfigConfig) => profileValues(profile(config), translate).map((value) => value.icon);
  deepStrictEqual(texts({ applyNetwork: true, wifiEnabled: true, wifiSsid: 'Lab · 5', timezone: 'Europe/Rome' }), ['Lab · 5', 'Europe/Rome']);
  deepStrictEqual(texts({ applyNetwork: true, wifiEnabled: true, wifiSsid: '' }), ['settings.autoconfig.wizard.network.wifi']);
  deepStrictEqual(icons({ locale: 'it_IT.UTF-8' }), ['globe']);
  deepStrictEqual(icons({ rootPassword: 'secret' }), ['lock']);
  deepStrictEqual(icons({ userName: 'mario', userPassword: 'secret', rootPassword: 'secret' }), ['user']);
  deepStrictEqual(texts({ remoteConfigUrl: 'https://example.com/preset' }), ['settings.autoconfig.remoteConfigUrl']);
  deepStrictEqual(texts({}), []);
});
