// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { ExternalLink, LockOpen, Usb } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { EdlObstacle } from '../../types';
import { EmptyState } from '../shared';

interface BoardObstacleProps {
  obstacle: EdlObstacle;
  asking: boolean;
  onResolve: () => void;
}

export function BoardObstacle({ obstacle, asking, onResolve }: BoardObstacleProps) {
  const { t } = useTranslation();

  if (obstacle === 'driver') {
    return (
      <EmptyState
        icon={Usb}
        title={t('device.qdlDriverTitle')}
        hint={t('device.qdlDriverHint')}
        action={{ label: t('device.qdlDriverGet'), icon: ExternalLink, onClick: onResolve }}
      />
    );
  }
  if (obstacle === 'permission') {
    return (
      <EmptyState
        icon={Usb}
        title={t('device.edlAccessTitle')}
        hint={t('device.edlAccessHint')}
        action={{
          label: t(asking ? 'device.edlAccessAsking' : 'device.edlAccessAllow'),
          icon: LockOpen,
          onClick: onResolve,
          disabled: asking,
        }}
      />
    );
  }
  return (
    <EmptyState
      icon={Usb}
      title={t('device.edlStuckTitle')}
      hint={t('device.edlStuckHint')}
      action={{ label: t('device.edlStuckSteps'), icon: ExternalLink, onClick: onResolve }}
    />
  );
}
