// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { Cable, Network, Wifi } from 'lucide-react';
import { AUTOCONFIG_PLACEHOLDERS, WIFI_COUNTRY_CODES } from '../../../config/autoconfig';
import {
  PROFILE_EDITOR,
  countryName,
  editorIpErrors,
  editorIpMissing,
  hasWifi,
  wifiIssues,
  type IpMode,
  type NetMode,
} from '../../../config/profileEditorModel';
import type { StaticIpErrors } from '../../../utils';
import { PasswordInput } from '../../shared/PasswordInput';
import { SegmentedControl, SelectMenu, SettingsRow, type SelectOption } from '../controls';
import { CountryFlag, DefaultsAction, EditorSection, FieldHint, MoreRow, TextField, WifiKeyHint } from './EditorParts';
import { fieldId, type FoldingGroupProps } from './types';

const IP_FIELDS: { field: keyof StaticIpErrors; key: 'address' | 'mask' | 'gateway' | 'dns'; label: string; placeholder: string }[] = [
  { field: 'ip', key: 'address', label: 'address', placeholder: AUTOCONFIG_PLACEHOLDERS.STATIC_IP },
  { field: 'mask', key: 'mask', label: 'netmask', placeholder: AUTOCONFIG_PLACEHOLDERS.STATIC_MASK },
  { field: 'gateway', key: 'gateway', label: 'gateway', placeholder: AUTOCONFIG_PLACEHOLDERS.STATIC_GATEWAY },
  { field: 'dns', key: 'dns', label: 'dns', placeholder: AUTOCONFIG_PLACEHOLDERS.STATIC_DNS },
];

export function NetworkGroup({ model, status, uid, patch, keepDefaults, more, toggleMore }: FoldingGroupProps) {
  const { t, i18n } = useTranslation();
  const n = model.network;
  const wifi = n.apply && hasWifi(n.mode);
  const both = n.mode === 'both';
  const ipErrors = editorIpErrors(n);
  const ipMissing = editorIpMissing(n);
  const wifiProblems = wifiIssues(n);
  const subId = fieldId(uid, 'network-more');
  const keyId = fieldId(uid, 'wifi-key');
  const ssidId = fieldId(uid, 'ssid');

  const countries = useMemo<SelectOption<string>[]>(
    () => [
      { value: '', label: t('common:choice.placeholder') },
      ...WIFI_COUNTRY_CODES.map((c) => ({
        value: c.code,
        label: countryName(c.code, c.name, i18n.language),
        icon: <CountryFlag code={c.code} />,
        badge: c.code,
      })),
    ],
    [t, i18n.language]
  );

  const summary = [
    n.ip === 'fixed'
      ? n.address.trim()
        ? t('profiles:addressMode.summary.fixed', { ip: n.address.trim() })
        : t('profiles:addressMode.options.fixed')
      : t('profiles:addressMode.summary.auto'),
    wifi && n.country,
  ]
    .filter(Boolean)
    .join(PROFILE_EDITOR.SEPARATOR);

  const ipProblem = (field: keyof StaticIpErrors) => ipErrors[field] ?? (field === 'ip' || field === 'mask' ? ipMissing[field] : undefined);
  const ipHint = (field: keyof StaticIpErrors) => {
    const problem = ipProblem(field);
    if (problem) return <FieldHint tone="warn">{t(`profiles:${problem}`)}</FieldHint>;
    return field === 'ip' ? <FieldHint tone="ok">{t('profiles:address.valid')}</FieldHint> : undefined;
  };

  return (
    <EditorSection
      id="network"
      eyebrow={t('profiles:section.network.title')}
      description={t('profiles:section.network.hint')}
      attention={status === 'attn'}
      action={n.apply ? <DefaultsAction onClick={(byPointer) => keepDefaults('network', byPointer)} /> : undefined}
    >
      <SettingsRow
        label={t('profiles:connection.label')}
        tall
        description={
          <FieldHint>
            {t(
              !n.apply
                ? 'profiles:defaults.label'
                : wifi
                  ? 'profiles:connection.wifi.hint'
                  : 'profiles:connection.cable.hint'
            )}
          </FieldHint>
        }
        control={
          <SegmentedControl<NetMode>
            value={n.apply ? n.mode : null}
            ariaLabel={t('profiles:connection.label')}
            options={[
              { value: 'cable', label: t('profiles:connection.options.cable'), icon: <Cable aria-hidden="true" /> },
              { value: 'wifi', label: t('profiles:connection.options.wifi'), icon: <Wifi aria-hidden="true" /> },
              { value: 'both', label: t('profiles:connection.options.both'), icon: <Network aria-hidden="true" /> },
            ]}
            onChange={(mode) => patch('network', { mode })}
          />
        }
      />
      {wifi && (
        <>
          <SettingsRow
            label={t('profiles:wifiName.label')}
            controlId={ssidId}
            tall={!!wifiProblems.ssid}
            description={wifiProblems.ssid ? <FieldHint id={`${ssidId}-hint`} tone="warn">{t(wifiProblems.ssid)}</FieldHint> : undefined}
            control={
              <TextField
                id={ssidId}
                value={n.ssid}
                icon={<Wifi size={16} className="pe-input__icon" aria-hidden="true" />}
                placeholder={AUTOCONFIG_PLACEHOLDERS.WIFI_SSID}
                invalid={!!wifiProblems.ssid}
                describedBy={wifiProblems.ssid ? `${ssidId}-hint` : undefined}
                onChange={(ssid) => patch('network', { ssid })}
              />
            }
          />
          <SettingsRow
            label={t('common:password.label')}
            controlId={keyId}
            tall
            description={<WifiKeyHint id={`${keyId}-hint`} wifiKey={n.key} issue={wifiProblems.key} />}
            control={
              <PasswordInput
                id={keyId}
                value={n.key}
                invalid={!!wifiProblems.key}
                describedBy={`${keyId}-hint`}
                onChange={(key) => patch('network', { key })}
              />
            }
          />
        </>
      )}
      {n.apply && (
        <MoreRow
          label={t('profiles:more.label')}
          value={summary}
          open={more}
          controls={subId}
          onToggle={() => toggleMore('network')}
        />
      )}
      <div id={subId} className="pe-sub" hidden={!n.apply || !more}>
        {wifi && (
          <SettingsRow
            label={t('profiles:country.label')}
            tall
            description={<FieldHint>{t('profiles:country.hint')}</FieldHint>}
            control={
              <SelectMenu
                value={n.country}
                options={countries}
                onChange={(country) => patch('network', { country })}
                ariaLabel={t('profiles:country.label')}
                searchable
                searchPlaceholder={t('profiles:country.placeholder')}
              />
            }
          />
        )}
        <SettingsRow
          label={t(both ? 'profiles:addressMode.wifiLabel' : 'profiles:addressMode.label')}
          tall
          description={
            <FieldHint>
              {t(
                both
                  ? 'profiles:addressMode.hint.both'
                  : n.ip === 'fixed'
                    ? 'profiles:addressMode.hint.fixed'
                    : 'profiles:addressMode.hint.auto'
              )}
            </FieldHint>
          }
          control={
            <SegmentedControl<IpMode>
              value={n.ip}
              ariaLabel={t('profiles:addressMode.label')}
              options={[
                { value: 'auto', label: t('profiles:addressMode.options.auto') },
                { value: 'fixed', label: t('profiles:addressMode.options.fixed') },
              ]}
              onChange={(ip) => patch('network', { ip })}
            />
          }
        />
        {n.ip === 'fixed' &&
          IP_FIELDS.map(({ field, key, label, placeholder }) => {
            const id = fieldId(uid, `ip-${key}`);
            const hint = ipHint(field);
            return (
              <SettingsRow
                key={key}
                label={t(`profiles:${label}.label`)}
                controlId={id}
                tall={!!hint}
                description={hint}
                control={
                  <TextField
                    id={id}
                    mono
                    value={n[key]}
                    placeholder={placeholder}
                    invalid={!!ipProblem(field)}
                    onChange={(value) => patch('network', { [key]: value })}
                  />
                }
              />
            );
          })}
      </div>
    </EditorSection>
  );
}
