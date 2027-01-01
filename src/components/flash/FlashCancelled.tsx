// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useTranslation } from 'react-i18next';
import type { ErrorPictureView } from '../../hooks/useErrorPicture';
import { ErrorLayout } from './ErrorLayout';
import { ErrorPicture } from '../shared/ErrorPicture';

interface FlashCancelledProps {
  partlyWritten: boolean;
  onRetry: () => void;
  onBack: () => void;
}

const HALF_COPY: ErrorPictureView = { name: 'copy', pose: 'rest' };
const EMPTY_COPY: ErrorPictureView = { name: 'copy', pose: 'first' };

export function FlashCancelled({ partlyWritten, onRetry, onBack }: FlashCancelledProps) {
  const { t } = useTranslation();

  return (
    <ErrorLayout
      title={t('flash:stage.cancelled')}
      role="status"
      picture={<ErrorPicture view={partlyWritten ? HALF_COPY : EMPTY_COPY} />}
      onBack={onBack}
      onRetry={partlyWritten ? undefined : onRetry}
    >
      {partlyWritten ? t('flash:cancelled.duringWrite') : t('flash:cancelled.beforeWrite')}
    </ErrorLayout>
  );
}
