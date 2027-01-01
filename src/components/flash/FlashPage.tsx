// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import { isEdlImage, type FlashJob, type FlashStage } from '../../types';
import { boardDisplayName, isDetectedBoard } from '../../utils';
import { NO_TIME, type TimeLeft } from '../../utils/timeLeft';
import { FlashActions, type FlashActionsProps } from './FlashActions';
import { FlashBadges } from './FlashBadges';
import { FlashBoard, FlashFile } from './FlashBoard';
import { FlashMeter } from './FlashMeter';

interface FlashPageProps extends Pick<FlashJob, 'board' | 'image' | 'device'>, Omit<FlashActionsProps, 'isComplete'> {
  /** Undefined while it loads, null when the board has none */
  photo: string | null | undefined;
  stage: Exclude<FlashStage, 'cancelled' | 'error'>;
  percent: number | null;
  timeLeft: TimeLeft;
  /** Cancel arrived during the check: the copy is whole, and nobody compared it */
  isUnchecked: boolean;
}

/** One page from the download to the end. Every sentence has its room from the start, so nothing moves when one takes the place of the bar */
export function FlashPage({ board, image, device, photo, stage, percent, timeLeft, isStopping, isUnchecked, ...actions }: FlashPageProps) {
  const { t } = useTranslation();
  const boardName = boardDisplayName(board);
  const isBoardKnown = isDetectedBoard(board);
  const isComplete = stage === 'complete';
  const isAsking = stage === 'permission';
  const phase = isAsking ? t('flash:permission.title') : t(`flash:stage.${stage}`);
  const title = isStopping ? t('flash:stage.stopping') : phase;

  function ending(): string {
    if (isEdlImage(image)) return t('flash:success.edl');
    // Without the name of the board both sentences fit in the room of one
    if (isUnchecked) return `${t('flash:success.customImage')} ${t('flash:success.unverified')}`;
    return isBoardKnown ? t('flash:success.device', { boardName }) : t('flash:success.customImage');
  }

  return (
    <div className="flash-page flash-run">
      {isBoardKnown ? <FlashBoard photo={photo} name={boardName} /> : <FlashFile />}

      <div className="flash-page__words">
        <div role="status">
          <h2 className="flash-page__title" key={title}>
            {title}
          </h2>
        </div>
        <FlashBadges image={image} device={device} />
        <div className="flash-run__state">
          <FlashMeter stage={stage} percent={percent} timeLeft={isStopping ? NO_TIME.shown : timeLeft} isShown={!isComplete && !isAsking} />
          <div role="status">
            <p className={`flash-page__text${isComplete ? '' : ' is-off'}`}>{ending()}</p>
          </div>
          {isAsking && <p className="flash-page__text">{t('flash:permission.text')}</p>}
        </div>
        <FlashActions isComplete={isComplete} isStopping={isStopping} {...actions} />
      </div>
    </div>
  );
}
