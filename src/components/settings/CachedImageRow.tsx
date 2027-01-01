// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { ArrowRight, Check, Clock, Cpu, Download, Package } from 'lucide-react';
import type { CSSProperties, MouseEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { getMonoLogo } from '../../config/mono-logos';
import { CACHED_ROWS } from '../../config/sceneWindow';
import type { CachedImageInfo } from '../../types';
import { formatBytes, formatRelativeTime } from '../../utils';
import type { CachedImageFacts } from '../../utils/cachedImages';

interface CachedImageRowProps {
  image: CachedImageInfo;
  facts: CachedImageFacts;
  index: number;
  /** Null while images are not being chosen for deletion */
  chosen: boolean | null;
  disabled: boolean;
  onPress: (event: MouseEvent) => void;
  onPoint: (isOver: boolean) => void;
}

const { FACT, GO, CHOSEN } = UI.ICON_SIZE.CACHED_IMAGE;

/** One image as a single large button: it opens the home with that image, or chooses it for deletion */
export function CachedImageRow({ image, facts, index, chosen, disabled, onPress, onPoint }: CachedImageRowProps) {
  const { t } = useTranslation();
  const { title, system, kernel, band, release, extras, block } = facts;
  const logo = getMonoLogo(release, extras);
  const isChoosing = chosen !== null;

  return (
    <li style={{ animationDelay: `${index * CACHED_ROWS.ENTER_STEP_MS}ms` }}>
      <button
        type="button"
        className={`cached-image${chosen ? ' is-chosen' : ''}`}
        role={isChoosing ? 'checkbox' : undefined}
        aria-checked={isChoosing ? chosen : undefined}
        disabled={disabled}
        onClick={onPress}
        onPointerEnter={() => onPoint(true)}
        onPointerLeave={() => onPoint(false)}
        onFocus={() => onPoint(true)}
        onBlur={() => onPoint(false)}
      >
        <span className="cached-image__tile" style={{ background: block } as CSSProperties}>
          {logo ? (
            <>
              <img className="cached-image__watermark" src={logo} alt="" />
              <img src={logo} alt="" />
            </>
          ) : (
            <Package size={CACHED_ROWS.LOGO_SIZE} strokeWidth={1.8} aria-hidden="true" />
          )}
          {band && <strong>{band}</strong>}
        </span>
        <span className="cached-image__text">
          <b title={image.filename}>{title}</b>
          {system && <small>{system}</small>}
          <span className="cached-image__facts">
            {kernel && (
              <span>
                <Cpu size={FACT} aria-hidden="true" />
                {kernel}
              </span>
            )}
            <span>
              <Download size={FACT} aria-hidden="true" />
              {formatBytes(image.size)}
            </span>
            <span>
              <Clock size={FACT} aria-hidden="true" />
              {formatRelativeTime(image.last_used, t)}
            </span>
          </span>
        </span>
        <span className="cached-image__go" aria-hidden={isChoosing}>
          <span>{t('settings:cachedImages.actions.flash')}</span>
          <ArrowRight size={GO} aria-hidden="true" />
        </span>
        <span className="cached-image__check" aria-hidden="true">
          <Check size={CHOSEN} strokeWidth={3.2} />
        </span>
      </button>
    </li>
  );
}
