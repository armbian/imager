// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useId, useMemo, useRef, useState, type CSSProperties, type RefObject } from 'react';
import { Loader2, RefreshCw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { getMonoLogo } from '../../config/mono-logos';
import { useMotion } from '../../contexts/MotionContext';
import { useAsyncData } from '../../hooks/useAsyncData';
import { useBoardPhotos } from '../../hooks/useBoardPhotos';
import { useCachedImages } from '../../hooks/useCachedImages';
import { getCacheMaxSize } from '../../hooks/useSettings';
import { getBoards, getCacheBreakdown } from '../../hooks/useTauri';
import type { CachedImageInfo } from '../../types';
import { boardDisplayName, formatBytes } from '../../utils';
import { cacheLimitLabel, readCachedImage, totalSize, usageShares, type CachedBoard } from '../../utils/cachedImages';
import { cachedWindowHeight } from '../../utils/sceneWindow';
import { ErrorWindow } from '../shared/ErrorWindow';
import { SceneWindow } from '../shared/SceneWindow';
import { SideTabs } from '../shared/SideTabs';
import { CachedBoardImages } from './CachedBoardImages';
import { CacheFolder, type FolderContent } from './CacheFolder';

interface CacheManagerDialogProps {
  onClose: () => void;
  /** WebKit does not focus a clicked button, so the opener is named instead of read from activeElement */
  returnFocusRef?: RefObject<HTMLElement | null>;
}

const EMPTY_FOLDER: FolderContent = { owner: null, cards: [] };
const NO_BOARDS: CachedBoard[] = [];

/** The images of the board in orange, the rest of the cache in grey */
function CacheUsageBar({ images, board }: { images: number; board: number }) {
  const { t } = useTranslation();
  const { data } = useAsyncData(() => Promise.all([getCacheMaxSize(), getCacheBreakdown()]));
  if (!data) return null;
  const [limit, { assets }] = data;
  // Photos and lists are in the cache too, and the settings count them
  const used = images + assets;
  const shares = usageShares(limit, board, used - board);
  return (
    <div className="cached-images__usage">
      <p>{t('settings:cacheUsage.text', { used: formatBytes(used), limit: cacheLimitLabel(limit) })}</p>
      <span aria-hidden="true">
        {shares.map((share, i) => share > 0 && <i key={i} style={{ '--w': `${share}%` } as CSSProperties} />)}
      </span>
    </div>
  );
}

function EmptyCache({ titleId, busy, onRefresh }: { titleId: string; busy: boolean; onRefresh: () => void }) {
  const { t } = useTranslation();
  return (
    <div className="error-guide__card cached-images__empty">
      <div className="error-guide__figure">
        <div className="error-guide__slot">
          <CacheFolder content={EMPTY_FOLDER} />
        </div>
      </div>
      <div className="error-guide__words">
        <h2 id={titleId} className="error-guide__title">
          {t('settings:cachedImages.empty.title')}
        </h2>
        <p className="error-guide__cause">{t('settings:cachedImages.empty.hint')}</p>
        <button type="button" className="btn btn-pill btn-secondary error-pill" onClick={onRefresh} disabled={busy}>
          <RefreshCw size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />
          {t('common:actions.refresh')}
        </button>
      </div>
    </div>
  );
}

function CacheManagerDialog({ onClose, returnFocusRef }: CacheManagerDialogProps) {
  const { t } = useTranslation();
  const titleId = useId();
  const mainRef = useRef<HTMLDivElement>(null);
  const { reduced } = useMotion();
  const { boards, loading, error, hasFailed, retrying, retry, refresh, remove } = useCachedImages();
  // Offline the names come from the files
  const { data: known } = useAsyncData(() => getBoards().catch(() => []));
  const [selected, setSelected] = useState<string | null | undefined>(undefined);
  const [chosen, setChosen] = useState<ReadonlySet<string> | null>(null);
  const [pointed, setPointed] = useState<string | null>(null);

  const all = boards ?? NO_BOARDS;
  // A board whose images are all deleted leaves its place to the first
  const current = Math.max(0, all.findIndex(({ slug }) => slug === selected));
  const board = all.at(current);
  const slugs = useMemo(() => all.flatMap(({ slug }) => slug ?? []), [all]);
  const photos = useBoardPhotos(slugs);

  const facts = useMemo(() => new Map(board?.images.map(({ filename }) => [filename, readCachedImage(filename, t)])), [board, t]);
  const folder = useMemo<FolderContent>(
    () => ({ owner: board?.slug ?? null, cards: [...facts].map(([key, { release, extras, block }]) => ({ key, logo: getMonoLogo(release, extras), block })) }),
    [board, facts]
  );

  if (error) return <ErrorWindow error={error} retrying={retrying} onRetry={retry} onClose={onClose} returnFocusRef={returnFocusRef} />;

  const size = { '--cached-need': boards ? `${cachedWindowHeight(boards.map(({ images: own }) => own.length))}px` : undefined } as CSSProperties;
  const nameOf = ({ slug, name }: CachedBoard) => {
    const info = known?.find((candidate) => candidate.slug === slug);
    return info ? boardDisplayName(info) : (name ?? t('settings:cachedImages.unknownBoard'));
  };
  const images = all.flatMap(({ images: own }) => own);

  // The button that had the focus is gone, and maybe its board too. A question opened meanwhile keeps its own
  const removeAndFocus = async (chosenImages: CachedImageInfo[]) => {
    const left = await remove(chosenImages);
    const main = mainRef.current;
    const open = document.activeElement?.closest('[aria-modal="true"]');
    if (!open || open.contains(main)) main?.focus({ preventScroll: true });
    return left;
  };

  if (boards && !board) {
    return (
      <SceneWindow titleId={titleId} className="cached-images" onClose={onClose} returnFocusRef={returnFocusRef} replaces={hasFailed}>
        <EmptyCache titleId={titleId} busy={loading} onRefresh={refresh} />
      </SceneWindow>
    );
  }

  return (
    <SceneWindow
      titleId={titleId}
      className="cached-images scene-split"
      onClose={onClose}
      onEscape={chosen ? () => setChosen(null) : undefined}
      returnFocusRef={returnFocusRef}
      replaces={hasFailed}
      style={size}
    >
      <aside className="scene-split__side">
        <div className="scene-split__figure">
          <CacheFolder content={folder} lifted={chosen || reduced ? null : pointed} sunk={chosen ?? undefined} />
        </div>
        <h2 id={titleId} className="cached-images__title">
          {t('settings:cachedImages.title')}
        </h2>
        {board && (
          <>
            <p className="cached-images__sum">
              {[t('settings:cachedImages.count', { count: images.length }), t('settings:cachedImages.boardCount', { count: all.length })].join(UI.LIST_SEPARATOR)}
            </p>
            <SideTabs
              labelledBy={titleId}
              current={current}
              tabs={all.map((item) => ({ key: item.slug ?? '', label: nameOf(item), value: formatBytes(item.size) }))}
              onSelect={(index) => {
                setSelected(all[index].slug);
                setChosen(null);
                setPointed(null);
              }}
            />
            <CacheUsageBar images={totalSize(images)} board={board.size} />
          </>
        )}
      </aside>

      {board ? (
        <div ref={mainRef} className="cached-images__main" tabIndex={-1}>
          <CachedBoardImages
            key={board.slug}
            board={board}
            name={nameOf(board)}
            photo={board.slug ? photos[board.slug] : null}
            facts={facts}
            chosen={chosen}
            onChoose={setChosen}
            onPoint={setPointed}
            onDelete={removeAndFocus}
            onClose={onClose}
          />
        </div>
      ) : (
        <div className="scene-split__loading" role="status">
          <Loader2 size={UI.ICON_SIZE.FLASH_STAGE} className="spinning" aria-hidden="true" />
          {t('common:loading')}
        </div>
      )}
    </SceneWindow>
  );
}

/** What is in the cache, by board: flash an image again or delete some */
export function CacheManagerModal({ isOpen, ...dialog }: CacheManagerDialogProps & { isOpen: boolean }) {
  return isOpen ? <CacheManagerDialog {...dialog} /> : null;
}
