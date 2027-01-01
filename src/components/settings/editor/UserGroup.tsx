// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import { Monitor, User } from 'lucide-react';
import { AUTOCONFIG_PLACEHOLDERS, USER_SHELLS } from '../../../config/autoconfig';
import {
  PROFILE_EDITOR,
  defaultRealName,
  realNameIssue,
  realNamePlaceholder,
  shellNote,
  userNameIssue,
  type UserMode,
} from '../../../config/profileEditorModel';
import type { UserShell } from '../../../types';
import { PasswordInput } from '../../shared/PasswordInput';
import { SegmentedControl, SelectMenu, SettingsRow } from '../controls';
import { EditorSection, FieldHint, MoreRow, TextField, UserNameHint } from './EditorParts';
import { fieldId, type FoldingGroupProps } from './types';

export function UserGroup({ model, status, uid, patch, more, toggleMore }: FoldingGroupProps) {
  const { t } = useTranslation();
  const u = model.user;
  const subId = fieldId(uid, 'user-more');
  const realNameError = realNameIssue(u.realName);
  const defaultName = defaultRealName(u.name);
  const shellHint = shellNote(u.shell);
  const summary = [u.realName.trim() || t('profiles:fullName.empty'), u.shell]
    .filter(Boolean)
    .join(PROFILE_EDITOR.SEPARATOR);
  const realNameHint = realNameError ? (
    <FieldHint tone="warn">{t(realNameError)}</FieldHint>
  ) : !u.realName.trim() && defaultName ? (
    <FieldHint>{t('profiles:fullName.hint', { name: defaultName })}</FieldHint>
  ) : undefined;

  return (
    <EditorSection
      id="user"
      eyebrow={t('profiles:step.user.label')}
      description={t('profiles:step.user.hint')}
      attention={status === 'attn'}
    >
      <SettingsRow
        label={t('profiles:account.label')}
        tall={u.mode === 'later'}
        description={u.mode === 'later' ? <FieldHint>{t('profiles:account.hint')}</FieldHint> : undefined}
        control={
          <SegmentedControl<UserMode>
            value={u.mode}
            ariaLabel={t('profiles:account.label')}
            options={[
              { value: 'now', label: t('profiles:account.options.now'), icon: <User aria-hidden="true" /> },
              { value: 'later', label: t('profiles:account.options.later'), icon: <Monitor aria-hidden="true" /> },
            ]}
            onChange={(mode) => patch('user', { mode })}
          />
        }
      />
      {u.mode === 'now' && (
        <>
          <SettingsRow
            label={t('profiles:username.label')}
            controlId={fieldId(uid, 'user')}
            tall
            description={<UserNameHint name={u.name} />}
            control={
              <TextField
                id={fieldId(uid, 'user')}
                value={u.name}
                placeholder={AUTOCONFIG_PLACEHOLDERS.USER_NAME}
                invalid={!!userNameIssue(u.name)}
                onChange={(name) => patch('user', { name })}
              />
            }
          />
          <SettingsRow
            label={t('common:password.label')}
            controlId={fieldId(uid, 'user-password')}
            tall={!u.password}
            description={u.password ? undefined : <FieldHint tone="warn">{t('profiles:password.required')}</FieldHint>}
            control={
              <PasswordInput
                id={fieldId(uid, 'user-password')}
                value={u.password}
                invalid={!u.password}
                onChange={(password) => patch('user', { password })}
              />
            }
          />
          <MoreRow
            label={t('profiles:more.label')}
            value={summary}
            open={more}
            controls={subId}
            onToggle={() => toggleMore('user')}
          />
          <div id={subId} className="pe-sub" hidden={!more}>
            <SettingsRow
              label={t('profiles:fullName.label')}
              controlId={fieldId(uid, 'full-name')}
              tall={!!realNameHint}
              description={realNameHint}
              control={
                <TextField
                  id={fieldId(uid, 'full-name')}
                  value={u.realName}
                  placeholder={realNamePlaceholder(u.name)}
                  invalid={!!realNameError}
                  onChange={(realName) => patch('user', { realName })}
                />
              }
            />
            <SettingsRow
              label={t('profiles:shell.label')}
              tall={!!shellHint}
              description={shellHint ? <FieldHint>{t(shellHint)}</FieldHint> : undefined}
              control={
                <SelectMenu<UserShell | ''>
                  value={u.shell}
                  options={[
                    { value: '', label: t('profiles:shell.options.default') },
                    ...USER_SHELLS.map((s) => ({ value: s, label: s })),
                  ]}
                  onChange={(shell) => patch('user', { shell })}
                  ariaLabel={t('profiles:shell.label')}
                />
              }
            />
          </div>
        </>
      )}
    </EditorSection>
  );
}
