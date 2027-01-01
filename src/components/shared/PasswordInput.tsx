// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useState, type ReactNode } from 'react';
import { Eye, EyeOff, Lock } from 'lucide-react';
import { useTranslation } from 'react-i18next';

interface PasswordInputProps {
  value: string | undefined;
  onChange: (value: string) => void;
  placeholder?: string;
  id?: string;
  trailing?: ReactNode;
  invalid?: boolean;
  describedBy?: string;
}

/** Password field: never autofilled, autocorrected or sent to a cloud spellchecker. */
export function PasswordInput({ value, onChange, placeholder, id, trailing, invalid = false, describedBy }: PasswordInputProps) {
  const { t } = useTranslation();
  const [show, setShow] = useState(false);
  return (
    <div className={`ac-input${invalid ? ' is-invalid' : ''}`}>
      <Lock size={15} className="ac-input__icon" aria-hidden="true" />
      <input
        id={id}
        type={show ? 'text' : 'password'}
        value={value ?? ''}
        placeholder={placeholder}
        aria-invalid={invalid || undefined}
        aria-describedby={describedBy}
        autoComplete="new-password"
        autoCapitalize="off"
        autoCorrect="off"
        spellCheck={false}
        onChange={(e) => onChange(e.target.value)}
      />
      {trailing}
      <button
        type="button"
        className="ac-input__btn"
        onClick={() => setShow((s) => !s)}
        aria-label={show ? t('common:password.actions.hide') : t('common:password.actions.show')}
        aria-pressed={show}
      >
        {show ? <EyeOff size={15} /> : <Eye size={15} />}
      </button>
    </div>
  );
}
