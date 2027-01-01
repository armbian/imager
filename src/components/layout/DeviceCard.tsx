// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { ArrowRight, ExternalLink, Lock, LockOpen } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { getDeviceColors } from '../../config/deviceColors';
import type { BlockDevice, EdlObstacle } from '../../types';
import { getDeviceType } from '../../utils/deviceUtils';
import { DeviceIcon, getDeviceBadge } from '../shared';

const OBSTACLE_ACTION: Record<EdlObstacle, string> = {
  driver: 'select:edlDriver.actions.download',
  permission: 'select:edlPermission.actions.allow',
  permission_stuck: 'select:edlStuck.actions.showSteps',
};

interface DeviceCardProps {
  device: BlockDevice;
  obstacle: EdlObstacle | null;
  disabled: boolean;
  isSystemUnlocked: boolean;
  onSelect: () => void;
  onResolve: (obstacle: EdlObstacle) => void;
}

export function DeviceCard({ device, obstacle, disabled, isSystemUnlocked, onSelect, onResolve }: DeviceCardProps) {
  const { t } = useTranslation();
  const deviceType = getDeviceType(device);
  const badge = getDeviceBadge(deviceType, t);
  const colors = getDeviceColors(deviceType);
  // Unlocked system disk: show its real drive glyph, not the lock (it is selectable).
  const iconType = device.is_system && isSystemUnlocked ? getDeviceType({ ...device, is_system: false }) : deviceType;

  return (
    <button
      type="button"
      className={`device-card ${disabled ? 'is-disabled' : ''}`}
      onClick={() => (obstacle ? onResolve(obstacle) : onSelect())}
      disabled={disabled}
    >
      <span className="device-card__icon" style={{ backgroundColor: colors.background, color: colors.text }}>
        <DeviceIcon type={iconType} size={22} />
      </span>
      <span className="device-card__info">
        <span className="device-card__name">
          {device.model || device.name}
          {badge && <span className={`${deviceType}-badge`}>{badge}</span>}
        </span>
        <span className="device-card__sub">
          {device.name}
          {device.size_formatted ? ` • ${device.size_formatted}` : ''}
        </span>
      </span>
      {obstacle ? (
        <span className="device-card__lock">
          {obstacle === 'permission' ? <LockOpen size={11} /> : <ExternalLink size={11} />}
          {t(OBSTACLE_ACTION[obstacle])}
        </span>
      ) : device.is_read_only ? (
        <span className="device-card__lock">
          <Lock size={11} />
          {t('select:storage.locked')}
        </span>
      ) : (
        !disabled && <ArrowRight className="device-card__arrow" size={18} />
      )}
    </button>
  );
}
