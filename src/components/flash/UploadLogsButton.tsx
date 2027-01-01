// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

import { useEffect, useEffectEvent } from 'react';
import { Loader2, QrCode, Upload } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { useLogShare } from '../../hooks/useLogShare';
import { LogShareModal } from '../shared/LogShareModal';

interface UploadLogsButtonProps {
  onError: (message: string) => void;
}

/** Uploads the logs, then opens the same link again. While it uploads only the icon changes: a longer label would move what is beside it */
export function UploadLogsButton({ onError }: UploadLogsButtonProps) {
  const { t } = useTranslation();
  const { share, uploading, uploaded, error, triggerRef, modalProps } = useLogShare();
  const Icon = uploading ? Loader2 : uploaded ? QrCode : Upload;

  const tell = useEffectEvent(onError);
  useEffect(() => {
    if (error) tell(error);
  }, [error]);

  return (
    <>
      <button
        type="button"
        ref={triggerRef}
        className="btn btn-pill btn-secondary error-pill error-pill--logs"
        onClick={share}
        disabled={uploading}
        aria-busy={uploading}
      >
        <Icon size={UI.ICON_SIZE.BUTTON} className={uploading ? 'spinning' : undefined} />
        {t(uploaded ? 'common:help.actions.showLink' : 'common:help.actions.upload')}
      </button>
      <LogShareModal {...modalProps} />
    </>
  );
}
