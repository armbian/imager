// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useCallback, useState } from 'react';
import { useTranslation } from 'react-i18next';
import QRCode from 'qrcode';
import { COLORS, QR_CODE } from '../config';
import { describeError, errorNotice, toAppError } from '../utils/appError';
import { logWarn, openExternal, uploadLogs } from './useTauri';
import { useOwnToast } from './useToasts';

interface LogUpload {
  /** Resolves to the paste URL, or null when the upload failed: a toast has said why */
  upload: () => Promise<string | null>;
  uploading: boolean;
  url: string | null;
  /** QR code of the paste URL as a data URL */
  qr: string | null;
  open: () => Promise<void>;
}

/** Uploads the session log to the paste service and keeps the resulting link. */
export function useLogUpload(): LogUpload {
  const { t } = useTranslation();
  const [uploading, setUploading] = useState(false);
  const [url, setUrl] = useState<string | null>(null);
  const [qr, setQr] = useState<string | null>(null);
  const toast = useOwnToast();

  const upload = useCallback(async () => {
    setUploading(true);
    toast.dismiss();
    const fail = (err: unknown) => {
      const failure = toAppError(err);
      logWarn('log-share', `Log sharing failed: ${describeError(failure)}`);
      toast.showError(errorNotice(failure, t));
    };
    let pasteUrl: string;
    try {
      pasteUrl = (await uploadLogs()).url;
      setUrl(pasteUrl);
    } catch (err) {
      fail(err);
      setUploading(false);
      return null;
    }
    try {
      setQr(await QRCode.toDataURL(pasteUrl, {
        width: QR_CODE.WIDTH,
        margin: QR_CODE.MARGIN,
        color: { dark: COLORS.QR_DARK, light: COLORS.QR_LIGHT },
      }));
    } catch (err) {
      fail(err);
    }
    setUploading(false);
    return pasteUrl;
  }, [t, toast]);

  const open = useCallback(async () => {
    if (url) await openExternal(url);
  }, [url]);

  return { upload, uploading, url, qr, open };
}
