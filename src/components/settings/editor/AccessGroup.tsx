// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import { Github, Gitlab, KeyRound, Link2, Loader2, Lock } from 'lucide-react';
import { AUTOCONFIG_PLACEHOLDERS, SSH_KEY_FORGES, type SshKeySource } from '../../../config/autoconfig';
import { createsUser, extraRootKeyError, keySourceError, rootPasswordCopy, type AccessMode } from '../../../config/profileEditorModel';
import type { SshKeyCheck } from '../../../hooks/useSshKeyCheck';
import { isSshKeysSourceError, translateSshKeysError } from '../../../utils/errorUtils';
import { PasswordInput } from '../../shared/PasswordInput';
import { SegmentedControl, SettingsRow } from '../controls';
import { EditorSection, FieldHint, MoreRow, TextField } from './EditorParts';
import { fieldId, type AccessGroupProps } from './types';

const FORGE_ICON = { github: Github, gitlab: Gitlab } as const;

// Only a hint: Imager fetches the keys again when it flashes and refuses to write without them.
export function KeyCheckHint({ check, forge }: { check: SshKeyCheck; forge: string | null }) {
  const { t } = useTranslation();
  switch (check.status) {
    case 'idle':
      return null;
    case 'checking':
      return (
        <span className="pe-hint is-plain" role="status">
          <Loader2 size={12} className="spinning" aria-hidden="true" />
          <span className="pe-hint__text">{t('settings.autoconfig.keys.checking')}</span>
        </span>
      );
    case 'found':
      return <FieldHint tone="ok">{t('settings.autoconfig.keys.foundAtFlash', { count: check.lookup.total })}</FieldHint>;
    case 'failed':
      return (
        <FieldHint tone={isSshKeysSourceError(check.error) ? 'warn' : 'plain'}>
          {translateSshKeysError(check.error, t, forge)}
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
  const forge = a.source === 'link' ? null : SSH_KEY_FORGES[a.source];
  const ForgeIcon = a.source === 'link' ? Link2 : FORGE_ICON[a.source];
  const inputError = keySourceError(a);
  const rootKeyIssue = extraRootKeyError(model);
  const userNow = createsUser(model);
  const rootCopy = rootPasswordCopy(model);

  return (
    <EditorSection
      id="access"
      eyebrow={t('settings.autoconfig.wizard.steps.access')}
      description={t('settings.autoconfig.wizard.access.sub')}
      attention={status === 'attn'}
    >
      <SettingsRow
        label={t('settings.autoconfig.editor.howYouGetIn')}
        tall
        description={
          <FieldHint>
            {t(a.mode === 'password' ? 'settings.autoconfig.editor.passwordLoginHint' : 'settings.autoconfig.editor.keysNeedInternet')}
          </FieldHint>
        }
        control={
          <SegmentedControl<AccessMode>
            value={a.mode}
            ariaLabel={t('settings.autoconfig.editor.howYouGetIn')}
            options={[
              { value: 'keys', label: t('settings.autoconfig.wizard.access.keys'), icon: <KeyRound aria-hidden="true" /> },
              { value: 'password', label: t('settings.autoconfig.wizard.access.passwordOnly'), icon: <Lock aria-hidden="true" /> },
            ]}
            onChange={(mode) => patch('access', { mode })}
          />
        }
      />
      {a.mode === 'keys' && (
        <>
          <SettingsRow
            label={t('settings.autoconfig.editor.keysFrom')}
            control={
              <SegmentedControl<SshKeySource>
                value={a.source}
                ariaLabel={t('settings.autoconfig.editor.keysFrom')}
                options={[
                  { value: 'github', label: SSH_KEY_FORGES.github.label, icon: <Github aria-hidden="true" /> },
                  { value: 'gitlab', label: SSH_KEY_FORGES.gitlab.label, icon: <Gitlab aria-hidden="true" /> },
                  { value: 'link', label: t('settings.autoconfig.wizard.access.link'), icon: <Link2 aria-hidden="true" /> },
                ]}
                onChange={(source) => patch('access', { source })}
              />
            }
          />
          <SettingsRow
            label={forge ? t('settings.autoconfig.wizard.access.forgeUser', { forge: forge.label }) : t('settings.autoconfig.wizard.access.linkLabel')}
            controlId={keyId}
            tall
            description={
              inputError ? (
                <FieldHint id={`${keyId}-hint`} tone="warn">{t(inputError)}</FieldHint>
              ) : (
                <KeyCheckHint check={keyCheck} forge={forge?.label ?? null} />
              )
            }
            control={
              <TextField
                id={keyId}
                mono={!forge}
                value={forge ? a.keyUser : a.keyLink}
                icon={<ForgeIcon size={16} className="pe-input__icon" aria-hidden="true" />}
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
        label={t('settings.autoconfig.editor.moreOptions')}
        value={t(
          a.rootPassword
            ? 'settings.autoconfig.editor.rootSet'
            : userNow
              ? 'settings.autoconfig.editor.rootSameAsUser'
              : 'settings.autoconfig.editor.rootNotSet'
        )}
        open={more}
        controls={subId}
        onToggle={() => toggleMore('access')}
      />
      <div id={subId} className="pe-sub" hidden={!more}>
        {a.mode === 'keys' && (userNow || a.extraRootKeyUrl) && (
          <SettingsRow
            label={t('settings.autoconfig.editor.rootKeyLink')}
            controlId={rootKeyId}
            tall
            description={
              <FieldHint id={`${rootKeyId}-hint`} tone={rootKeyIssue ? 'warn' : 'plain'}>
                {t(rootKeyIssue ?? 'settings.autoconfig.wizard.access.linkHint')}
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
          label={t('settings.autoconfig.rootPassword')}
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
