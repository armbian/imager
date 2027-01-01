// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import type { ErrorPictureView } from '../../hooks/useErrorPicture';
import type { CancelledWrite } from '../../utils/flashRun';
import { ErrorLayout } from './ErrorLayout';
import { ErrorPicture } from '../shared/ErrorPicture';

interface FlashCancelledProps {
  text: CancelledWrite['text'];
  onBack: () => void;
  /** Absent when it cannot start again from here */
  onRetry?: () => void;
}

const HALF_COPY: ErrorPictureView = { name: 'copy', pose: 'rest' };
const EMPTY_COPY: ErrorPictureView = { name: 'copy', pose: 'first' };

export function FlashCancelled({ text, onBack, onRetry }: FlashCancelledProps) {
  const { t } = useTranslation();

  return (
    <ErrorLayout
      title={t('flash:stage.cancelled')}
      role="status"
      picture={<ErrorPicture view={text === 'beforeWrite' ? EMPTY_COPY : HALF_COPY} />}
      onBack={onBack}
      onRetry={onRetry}
    >
      {t(`flash:cancelled.${text}`)}
    </ErrorLayout>
  );
}
