// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import type { ComponentProps } from 'react';
import { Loader2, type LucideIcon } from 'lucide-react';
import { UI } from '../../config';

interface ButtonProps extends ComponentProps<'button'> {
  kind: 'primary' | 'secondary';
  icon?: LucideIcon;
  /** A press does nothing, as with disabled, but the focus stays */
  isBusy?: boolean;
}

export function Button({ kind, icon, isBusy, type = 'button', className, onClick, children, ...rest }: ButtonProps) {
  const Icon = isBusy ? Loader2 : icon;

  return (
    <button
      {...rest}
      type={type}
      className={`button button--${kind}${icon ? '' : ' button--no-icon'}${className ? ` ${className}` : ''}`}
      onClick={isBusy ? (event) => event.preventDefault() : onClick}
      aria-busy={isBusy}
      aria-disabled={isBusy || rest['aria-disabled']}
    >
      {Icon && <Icon size={UI.ICON_SIZE.BUTTON} className={isBusy ? 'spinning' : undefined} />}
      {children}
    </button>
  );
}
