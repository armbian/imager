// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useCallback, useMemo, useState } from 'react';
import type { CachedImageInfo } from '../types';
import { describeError } from '../utils/appError';
import { groupByBoard } from '../utils/cachedImages';
import { useAsyncData } from './useAsyncData';
import { useErrorRetry } from './useErrorRetry';
import { deleteCachedImage, listCachedImages, logWarn } from './useTauri';

/** The images in the cache by board, and their deletion. What could not be deleted stays in the list */
export function useCachedImages() {
  const { data, loading, error: loadError, reload } = useAsyncData(listCachedImages);
  const { error, hasFailed, retrying, retry } = useErrorRetry(loadError, loading, reload);
  const [deleted, setDeleted] = useState<ReadonlySet<string>>(new Set());

  const boards = useMemo(() => data && groupByBoard(data.filter(({ filename }) => !deleted.has(filename))), [data, deleted]);

  const refresh = useCallback(async () => {
    await reload();
    setDeleted(new Set());
  }, [reload]);

  /** Resolves with how many are still there */
  const remove = useCallback(async (images: CachedImageInfo[]): Promise<number> => {
    const results = await Promise.allSettled(images.map(({ filename }) => deleteCachedImage(filename)));
    results.forEach((result) => {
      if (result.status === 'rejected') logWarn('cache-manager', `Failed to delete a cached image: ${describeError(result.reason)}`);
    });
    // One that is missing is gone too: another copy of the app may have deleted it
    const hasFailures = results.some(({ status }) => status === 'rejected');
    const listed = hasFailures ? await listCachedImages().catch(() => images) : [];
    const gone = images.filter(({ filename }, i) => results[i].status === 'fulfilled' || !listed.some((image) => image.filename === filename));
    setDeleted((before) => new Set([...before, ...gone.map(({ filename }) => filename)]));
    return images.length - gone.length;
  }, []);

  return { boards, loading, error, hasFailed, retrying, retry, refresh, remove };
}
