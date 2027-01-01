// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import { KeyRound, Link2, Loader2, Lock } from 'lucide-react';
import { AUTOCONFIG_PLACEHOLDERS, GITHUB_KEYS, type SshKeySource } from '../../../config/autoconfig';
import { createsUser, extraRootKeyError, keySourceError, rootPasswordCopy, type AccessMode } from '../../../config/profileEditorModel';
import type { SshKeyCheck } from '../../../hooks/useSshKeyCheck';
import { isSshKeysSourceError, sshKeysErrorText } from '../../../utils/appError';
import { GitHubLogo } from '../../shared/GitHubLogo';
import { PasswordInput } from '../../shared/PasswordInput';
import { SegmentedControl, SettingsRow } from '../controls';
import { EditorSection, FieldHint, MoreRow, TextField } from './EditorParts';
import { fieldId, type AccessGroupProps } from './types';

// Only a hint: Imager fetches the keys again when it flashes.
export function KeyCheckHint({ check, forge }: { check: SshKeyCheck; forge: string | null }) {
  const { t } = useTranslation();
  switch (check.status) {
    case 'idle':
      return null;
    case 'checking':
      return (
        <span className="pe-hint is-plain" role="status">
          <Loader2 size={12} className="spinning" aria-hidden="true" />
          <span className="pe-hint__text">{t('profiles:keyCheck.loading')}</span>
        </span>
      );
    case 'found':
      return <FieldHint tone="ok">{t('profiles:keyCheck.count', { count: check.lookup.total })}</FieldHint>;
    case 'failed':
      return (
        <FieldHint tone={isSshKeysSourceError(check.error) ? 'warn' : 'plain'}>
          {sshKeysErrorText(check.error, t, forge)}
        </FieldHint>
      );
  }
}

export function AccessGroup({ model, status, uid, patch, more, toggleMore, keyCheck }: AccessGroupProps) {
  const { t } = useTranslation();
  const a = model.access;
  const subId = fieldId(uid, 'access-more');
  const keyId = fieldId(uid, 'key');
  const rootKeyId = fieldId(uid, 'root-key');
  const forge = a.source === 'link' ? null : GITHUB_KEYS.label;
  const SourceIcon = forge ? GitHubLogo : Link2;
  const inputError = keySourceError(a);
  const rootKeyIssue = extraRootKeyError(model);
  const userNow = createsUser(model);
  const rootCopy = rootPasswordCopy(model);

  return (
    <EditorSection
      id="access"
      eyebrow={t('profiles:step.access.label')}
      description={t('profiles:step.access.hint')}
      attention={status === 'attn'}
    >
      <SettingsRow
        label={t('profiles:login.label')}
        tall
        description={
          <FieldHint>
            {t(a.mode === 'password' ? 'profiles:login.password.hint' : 'profiles:login.keys.hint')}
          </FieldHint>
        }
        control={
          <SegmentedControl<AccessMode>
            value={a.mode}
            ariaLabel={t('profiles:login.label')}
            options={[
              { value: 'keys', label: t('profiles:login.options.keys'), icon: <KeyRound aria-hidden="true" /> },
              { value: 'password', label: t('profiles:login.options.password'), icon: <Lock aria-hidden="true" /> },
            ]}
            onChange={(mode) => patch('access', { mode })}
          />
        }
      />
      {a.mode === 'keys' && (
        <>
          <SettingsRow
            label={t('profiles:keySource.label')}
            control={
              <SegmentedControl<SshKeySource>
                value={a.source}
                ariaLabel={t('profiles:keySource.label')}
                options={[
                  { value: 'github', label: GITHUB_KEYS.label, icon: <GitHubLogo /> },
                  { value: 'link', label: t('profiles:keySource.options.link'), icon: <Link2 aria-hidden="true" /> },
                ]}
                onChange={(source) => patch('access', { source })}
              />
            }
          />
          <SettingsRow
            label={forge ? t('profiles:keyAccount.label', { forge }) : t('profiles:keyLink.label')}
            controlId={keyId}
            tall
            description={
              inputError ? (
                <FieldHint id={`${keyId}-hint`} tone="warn">{t(inputError)}</FieldHint>
              ) : (
                <KeyCheckHint check={keyCheck} forge={forge} />
              )
            }
            control={
              <TextField
                id={keyId}
                mono={!forge}
                value={forge ? a.keyUser : a.keyLink}
                icon={<SourceIcon size={16} className="pe-input__icon" aria-hidden="true" />}
                placeholder={forge ? AUTOCONFIG_PLACEHOLDERS.USER_NAME : AUTOCONFIG_PLACEHOLDERS.SSH_KEYS_URL}
                invalid={!!inputError}
                describedBy={inputError ? `${keyId}-hint` : undefined}
                onChange={(value) => patch('access', forge ? { keyUser: value } : { keyLink: value })}
              />
            }
          />
        </>
      )}
      <MoreRow
        label={t('profiles:more.label')}
        value={t(
          a.rootPassword
            ? 'profiles:rootPassword.summary.set'
            : userNow
              ? 'profiles:rootPassword.summary.withUser'
              : 'profiles:rootPassword.summary.withoutUser'
        )}
        open={more}
        controls={subId}
        onToggle={() => toggleMore('access')}
      />
      <div id={subId} className="pe-sub" hidden={!more}>
        {a.mode === 'keys' && (userNow || a.extraRootKeyUrl) && (
          <SettingsRow
            label={t('profiles:rootKey.label')}
            controlId={rootKeyId}
            tall
            description={
              <FieldHint id={`${rootKeyId}-hint`} tone={rootKeyIssue ? 'warn' : 'plain'}>
                {t(rootKeyIssue ?? 'profiles:keyLink.hint')}
              </FieldHint>
            }
            control={
              <TextField
                id={rootKeyId}
                mono
                value={a.extraRootKeyUrl}
                placeholder={AUTOCONFIG_PLACEHOLDERS.SSH_KEYS_URL}
                invalid={!!rootKeyIssue}
                describedBy={`${rootKeyId}-hint`}
                onChange={(extraRootKeyUrl) => patch('access', { extraRootKeyUrl })}
              />
            }
          />
        )}
        <SettingsRow
          label={t('profiles:rootPassword.label')}
          controlId={fieldId(uid, 'root')}
          tall
          description={<FieldHint>{t(rootCopy.hint)}</FieldHint>}
          control={
            <PasswordInput
              id={fieldId(uid, 'root')}
              value={a.rootPassword}
              placeholder={t(rootCopy.placeholder)}
              onChange={(rootPassword) => patch('access', { rootPassword })}
            />
          }
        />
      </div>
    </EditorSection>
  );
}
