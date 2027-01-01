// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import type { CSSProperties } from 'react';
import { createLucideIcon, FileImage, Microchip } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import type { FlashJob } from '../../types';
import { imageBadge, targetBadge, type TargetIcon } from '../../utils/flashBadges';
import { DeviceIcon } from '../shared';

const SIZE = UI.ICON_SIZE.FLASH_BADGE;

// Lucide has none
const SdCard = createLucideIcon('sd-card', [
  ['path', { d: 'M7 2.5h7.2a2 2 0 0 1 1.4.6l3.3 3.3a2 2 0 0 1 .6 1.4V19.5a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-15a2 2 0 0 1 2-2Z', key: 'card' }],
  ['path', { d: 'M9 6.5v3M12 6.5v3M15 8v1.5', key: 'contacts' }],
]);

function Target({ icon }: { icon: TargetIcon }) {
  if (icon === 'sd') return <SdCard size={SIZE} />;
  if (icon === 'emmc') return <Microchip size={SIZE} />;
  return <DeviceIcon type={icon} size={SIZE} />;
}

function Logo({ src, tint }: { src: string; tint: string }) {
  const maskImage = `url("${src}")`;
  const style: CSSProperties = { backgroundColor: tint, WebkitMaskImage: maskImage, maskImage };
  return <span className="flash-badge__logo" style={style} />;
}

/** What is written, and on what */
export function FlashBadges({ image, device }: Pick<FlashJob, 'image' | 'device'>) {
  const { t } = useTranslation();
  const what = imageBadge(image, t);
  const where = targetBadge(device, image, t);

  return (
    <div className="flash-badges">
      <span className="flash-badge" title={what.full}>
        {what.logo ? <Logo src={what.logo} tint={what.tint} /> : <FileImage size={SIZE} />}
        <b>{what.text}</b>
        {what.size && <small>{what.size}</small>}
      </span>
      <span className="flash-badge flash-badge--target" title={where.full}>
        <Target icon={where.icon} />
        <b>{where.text}</b>
        {where.detail && <small>{where.detail}</small>}
      </span>
    </div>
  );
}
