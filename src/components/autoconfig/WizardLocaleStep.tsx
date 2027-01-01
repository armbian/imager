// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { Clock, Globe, Laptop } from 'lucide-react';
import { COMMON_LOCALES, getTimezones, localeLabel, timezoneOffset } from '../../config/autoconfig';
import { localeCountry, regionIssue, type RegionMode } from '../../config/profileEditorModel';
import type { ProfileWizardState } from '../../hooks/useProfileWizard';
import { SegmentedControl, SelectMenu, type SelectOption } from '../settings/controls';
import { CountryFlag, FieldHint } from '../settings/editor/EditorParts';
import { WizardField } from './WizardFields';

export function WizardLocaleStep({ wizard, uid }: { wizard: ProfileWizardState; uid: string }) {
  const { t, i18n } = useTranslation();
  const { model, patch } = wizard;
  const region = model.region;
  const localeIssue = regionIssue(region);
  const localeHintId = `${uid}-locale-hint`;
  const timezoneHintId = `${uid}-timezone-hint`;
  const placeholder = t('common:choice.placeholder');

  const timezones = useMemo<SelectOption<string>[]>(() => {
    const now = new Date();
    return [
      { value: '', label: placeholder, icon: <Clock aria-hidden="true" /> },
      ...getTimezones().map((tz) => ({ value: tz, label: tz, icon: <Clock aria-hidden="true" />, badge: timezoneOffset(tz, now) || undefined })),
    ];
  }, [placeholder]);
  const locales = useMemo<SelectOption<string>[]>(
    () => [
      { value: '', label: placeholder, icon: <Globe aria-hidden="true" /> },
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

  return (
    <>
      <SegmentedControl<RegionMode>
        value={region.apply ? region.mode : null}
        ariaLabel={t('profiles:step.locale.title')}
        options={[
          { value: 'location', label: t('profiles:region.options.location'), icon: <Laptop aria-hidden="true" /> },
          { value: 'choose', label: t('profiles:region.options.choose'), icon: <Globe aria-hidden="true" /> },
        ]}
        onChange={(mode) => patch('region', { mode, apply: true })}
      />
      {!region.apply ? (
        <p className="pw-line">{t('profiles:region.unset')}</p>
      ) : region.mode === 'choose' ? (
        <div className="pw-two">
          <WizardField
            label={t('profiles:language.label')}
            hint={
              localeIssue ? (
                <FieldHint id={localeHintId} tone="warn">{t(localeIssue)}</FieldHint>
              ) : !region.locale ? (
                <FieldHint id={localeHintId}>{t('profiles:language.hint')}</FieldHint>
              ) : undefined
            }
          >
            <SelectMenu
              value={region.locale}
              invalid={!!localeIssue}
              describedBy={localeIssue || !region.locale ? localeHintId : undefined}
              options={locales}
              onChange={(locale) => patch('region', { locale })}
              ariaLabel={t('profiles:language.label')}
              searchable
              searchPlaceholder={t('settings:language.placeholder')}
            />
          </WizardField>
          <WizardField
            label={t('profiles:timezone.label')}
            hint={region.timezone ? undefined : <FieldHint id={timezoneHintId}>{t('profiles:timezone.hint')}</FieldHint>}
          >
            <SelectMenu
              value={region.timezone}
              describedBy={region.timezone ? undefined : timezoneHintId}
              options={timezones}
              onChange={(timezone) => patch('region', { timezone })}
              ariaLabel={t('profiles:timezone.label')}
              searchable
              searchPlaceholder={t('profiles:timezone.placeholder')}
            />
          </WizardField>
        </div>
      ) : (
        <p className="pw-line">{t('profiles:region.text')}</p>
      )}
    </>
  );
}
