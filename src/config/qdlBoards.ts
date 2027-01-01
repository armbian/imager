// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

/** i18n key for the EDL-entry hint, from the backend-resolved method (defaults to jumper). */
export function qdlInstructionsKey(edlEntry?: string | null): string {
  return edlEntry === 'button' ? 'select:edlDevice.hint.button' : 'select:edlDevice.hint.jumper';
}
