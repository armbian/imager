// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import { KeyRound, Link2, Lock } from 'lucide-react';
import { AUTOCONFIG_PLACEHOLDERS, GITHUB_KEYS, type SshKeySource } from '../../config/autoconfig';
import { keySourceError, rootPasswordCopy, type AccessMode } from '../../config/profileEditorModel';
import type { ProfileWizardState } from '../../hooks/useProfileWizard';
import { SegmentedControl } from '../settings/controls';
import { KeyCheckHint } from '../settings/editor/AccessGroup';
import { FieldHint } from '../settings/editor/EditorParts';
import { GitHubLogo } from '../shared/GitHubLogo';
import { PasswordInput } from '../shared/PasswordInput';
import { WizardField, WizardMore, WizardTextField } from './WizardFields';

export function WizardAccessStep({ wizard, uid }: { wizard: ProfileWizardState; uid: string }) {
  const { t } = useTranslation();
  const { model, more, attempted, keyCheck, patch, toggleMore } = wizard;
  const a = model.access;
  const forge = a.source === 'link' ? null : GITHUB_KEYS.label;
  const SourceIcon = forge ? GitHubLogo : Link2;
  const value = forge ? a.keyUser : a.keyLink;
  const inputError = keySourceError(a);
  // An empty field only complains once Next was pressed; a malformed one complains as you type, as in the editor.
  const showError = !!inputError && (attempted || !!value.trim());
  const rootCopy = rootPasswordCopy(model);

  return (
    <>
      <SegmentedControl<AccessMode>
        value={a.mode}
        ariaLabel={t('profiles:step.access.title')}
        options={[
          { value: 'keys', label: t('profiles:login.options.keys'), icon: <KeyRound aria-hidden="true" /> },
          { value: 'password', label: t('profiles:login.options.password'), icon: <Lock aria-hidden="true" /> },
        ]}
        onChange={(mode) => patch('access', { mode })}
      />
      {a.mode === 'keys' ? (
        <>
          <WizardField label={t('profiles:keySource.label')} hint={<FieldHint>{t('profiles:login.keys.hint')}</FieldHint>}>
            <SegmentedControl<SshKeySource>
              value={a.source}
              ariaLabel={t('profiles:keySource.label')}
              options={[
                { value: 'github', label: GITHUB_KEYS.label, icon: <GitHubLogo /> },
                { value: 'link', label: t('profiles:keySource.options.link'), icon: <Link2 aria-hidden="true" /> },
              ]}
              onChange={(source) => patch('access', { source })}
            />
          </WizardField>
          <WizardField
            label={forge ? t('profiles:keyAccount.label', { forge }) : t('profiles:keyLink.label')}
            htmlFor={`${uid}-keys`}
            hint={
              showError && inputError ? (
                <FieldHint id={`${uid}-key-error`} tone="warn">{t(inputError)}</FieldHint>
              ) : keyCheck.status !== 'idle' ? (
                <KeyCheckHint check={keyCheck} forge={forge} />
              ) : forge ? undefined : (
                <FieldHint>{t('profiles:keyLink.hint')}</FieldHint>
              )
            }
          >
            <WizardTextField
              id={`${uid}-keys`}
              mono={!forge}
              value={value}
              icon={<SourceIcon size={15} className="pe-input__icon" aria-hidden="true" />}
              placeholder={forge ? AUTOCONFIG_PLACEHOLDERS.USER_NAME : AUTOCONFIG_PLACEHOLDERS.SSH_KEYS_URL}
              invalid={showError}
              describedBy={showError ? `${uid}-key-error` : undefined}
              onChange={(next) => patch('access', forge ? { keyUser: next } : { keyLink: next })}
            />
          </WizardField>
        </>
      ) : (
        <p className="pw-line">{t('profiles:login.password.text')}</p>
      )}
      <WizardMore label={t('profiles:rootPassword.label')} open={!!more.access} onToggle={() => toggleMore('access')} />
      {more.access && (
        <WizardField
          label={t('profiles:rootPassword.label')}
          htmlFor={`${uid}-root`}
          hint={<FieldHint>{t(rootCopy.hint)}</FieldHint>}
        >
          <PasswordInput
            id={`${uid}-root`}
            value={a.rootPassword}
            placeholder={t(rootCopy.placeholder)}
            onChange={(rootPassword) => patch('access', { rootPassword })}
          />
        </WizardField>
      )}
    </>
  );
}
