// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { ExternalLink, Usb } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { EmptyState } from '../shared';

interface DriverMissingProps {
  onGetDriver: () => void;
}

export function DriverMissing({ onGetDriver }: DriverMissingProps) {
  const { t } = useTranslation();
  return (
    <EmptyState
      icon={Usb}
      title={t('device.qdlDriverTitle')}
      hint={t('device.qdlDriverHint')}
      action={{ label: t('device.qdlDriverGet'), icon: ExternalLink, onClick: onGetDriver }}
    />
  );
}
