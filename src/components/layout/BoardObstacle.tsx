// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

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
        title={t('select:edlDriver.title')}
        hint={t('select:edlDriver.hint')}
        action={{ label: t('select:edlDriver.actions.download'), icon: ExternalLink, onClick: onResolve }}
      />
    );
  }
  if (obstacle === 'permission') {
    return (
      <EmptyState
        icon={Usb}
        title={t('select:edlPermission.title')}
        hint={t('select:edlPermission.hint')}
        action={{
          label: t(asking ? 'select:edlPermission.actions.allowing' : 'select:edlPermission.actions.allow'),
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
      title={t('select:edlStuck.title')}
      hint={t('select:edlStuck.hint')}
      action={{ label: t('select:edlStuck.actions.showSteps'), icon: ExternalLink, onClick: onResolve }}
    />
  );
}
