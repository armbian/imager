// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import type { TOptionsBase } from 'i18next';

type TranslationValues = TOptionsBase & Record<string, string | number> & { defaultValue?: never };

export type TranslateKey = (key: string) => string;

export interface Translate {
  (key: string): string;
  (key: string, values: TranslationValues): string;
}
