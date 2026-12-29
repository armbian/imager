// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2026 Daniele Briguglio, superkali@armbian.com

// Reusable search input for modal dialogs

import { Search, X } from 'lucide-react';
import { UI } from '../../config';

interface SearchBoxProps {
  /** Current search value */
  value: string;
  /** Change handler */
  onChange: (value: string) => void;
  /** Placeholder text */
  placeholder: string;
  /** Icon size */
  iconSize?: number;
  /** Auto focus the input */
  autoFocus?: boolean;
  /** Shows the clear button, with this name, and lets Escape clear */
  clearLabel?: string;
}

/** Search input with icon for filtering lists. */
export function SearchBox({
  value,
  onChange,
  placeholder,
  iconSize = UI.ICON_SIZE.SEARCH,
  autoFocus = true,
  clearLabel,
}: SearchBoxProps) {
  return (
    <div className="modal-search">
      <div className="search-box" style={{ marginBottom: 0 }}>
        <Search className="search-icon" size={iconSize} />
        <input
          type="text"
          placeholder={placeholder}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          className="search-input"
          autoFocus={autoFocus}
          aria-label={placeholder}
          onKeyDown={(e) => {
            if (!clearLabel || e.key !== 'Escape' || !value) return;
            e.preventDefault();
            onChange('');
          }}
        />
        {clearLabel && value && (
          <button type="button" className="search-clear" aria-label={clearLabel} onClick={() => onChange('')}>
            <X size={UI.ICON_SIZE.CHEVRON} aria-hidden="true" />
          </button>
        )}
      </div>
    </div>
  );
}
