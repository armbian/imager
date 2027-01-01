// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { Globe, Laptop } from 'lucide-react';
import { COMMON_LOCALES, getTimezones, localeLabel, timezoneOffset } from '../../../config/autoconfig';
import { localeCountry, regionIssue, type RegionMode } from '../../../config/profileEditorModel';
import { SegmentedControl, SelectMenu, SettingsRow, type SelectOption } from '../controls';
import { CountryFlag, DefaultsAction, EditorSection, FieldHint } from './EditorParts';
import type { EditorGroupProps } from './types';

export function RegionGroup({ model, uid, status, patch, keepDefaults }: EditorGroupProps) {
  const { t, i18n } = useTranslation();
  const r = model.region;
  const choose = r.apply && r.mode === 'choose';
  const localeIssue = regionIssue(r);
  const localeHintId = `${uid}-locale-hint`;
  const timezoneHintId = `${uid}-timezone-hint`;
  const placeholder = t('common:choice.placeholder');

  const locales = useMemo<SelectOption<string>[]>(
    () => [
      { value: '', label: placeholder },
      ...COMMON_LOCALES.map((l) => {
        const country = localeCountry(l);
        return {
          value: l,
          label: localeLabel(l, i18n.language),
          icon: country ? <CountryFlag code={country} /> : <Globe aria-hidden="true" />,
          badge: l.split('.')[0],
        };
      }),
    ],
    [placeholder, i18n.language]
  );
  const timezones = useMemo<SelectOption<string>[]>(() => {
    const now = new Date();
    return [
      { value: '', label: placeholder },
      ...getTimezones().map((tz) => ({ value: tz, label: tz, badge: timezoneOffset(tz, now) || undefined })),
    ];
  }, [placeholder]);

  return (
    <EditorSection
      id="region"
      eyebrow={t('profiles:step.locale.label')}
      description={t('profiles:step.locale.hint')}
      attention={status === 'attn'}
      action={r.apply ? <DefaultsAction onClick={(byPointer) => keepDefaults('region', byPointer)} /> : undefined}
    >
      <SettingsRow
        label={t('profiles:step.locale.label')}
        tall={!choose}
        description={
          choose ? undefined : (
            <FieldHint>{t(r.apply ? 'profiles:region.hint' : 'profiles:region.unset')}</FieldHint>
          )
        }
        control={
          <SegmentedControl<RegionMode>
            value={r.apply ? r.mode : null}
            ariaLabel={t('profiles:step.locale.label')}
            options={[
              { value: 'location', label: t('profiles:region.options.location'), icon: <Laptop aria-hidden="true" /> },
              { value: 'choose', label: t('profiles:region.options.choose'), icon: <Globe aria-hidden="true" /> },
            ]}
            onChange={(mode) => patch('region', { mode })}
          />
        }
      />
      {choose && (
        <>
          <SettingsRow
            label={t('profiles:language.label')}
            tall={!!localeIssue || !r.locale}
            description={
              localeIssue ? (
                <FieldHint id={localeHintId} tone="warn">{t(localeIssue)}</FieldHint>
              ) : !r.locale ? (
                <FieldHint id={localeHintId}>{t('profiles:language.hint')}</FieldHint>
              ) : undefined
            }
            control={
              <SelectMenu
                value={r.locale}
                invalid={!!localeIssue}
                describedBy={localeIssue || !r.locale ? localeHintId : undefined}
                options={locales}
                onChange={(locale) => patch('region', { locale })}
                ariaLabel={t('profiles:language.label')}
                searchable
                searchPlaceholder={t('settings:language.placeholder')}
              />
            }
          />
          <SettingsRow
            label={t('profiles:timezone.label')}
            tall={!r.timezone}
            description={r.timezone ? undefined : <FieldHint id={timezoneHintId}>{t('profiles:timezone.hint')}</FieldHint>}
            control={
              <SelectMenu
                value={r.timezone}
                describedBy={r.timezone ? undefined : timezoneHintId}
                options={timezones}
                onChange={(timezone) => patch('region', { timezone })}
                ariaLabel={t('profiles:timezone.label')}
                searchable
                searchPlaceholder={t('profiles:timezone.placeholder')}
              />
            }
          />
        </>
      )}
    </EditorSection>
  );
}
