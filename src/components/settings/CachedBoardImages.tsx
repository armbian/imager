// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useState, type Dispatch, type SetStateAction, type SyntheticEvent } from 'react';
import { Trash2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { EVENTS, UI } from '../../config';
import { CACHED_ROWS } from '../../config/sceneWindow';
import { useElementHeight } from '../../hooks/useElementHeight';
import { useToasts } from '../../hooks/useToasts';
import type { CachedImageInfo } from '../../types';
import { formatBytes } from '../../utils';
import { totalSize, type CachedBoard, type CachedImageFacts } from '../../utils/cachedImages';
import { opaqueFitTransform } from '../../utils/imageFit';
import { snapPadding } from '../../utils/sceneWindow';
import { BoardImage } from '../shared/BoardImage';
import { ConfirmationDialog } from '../shared/ConfirmationDialog';
import { MarqueeText } from '../shared/MarqueeText';
import { CacheDeleteBar } from './CacheDeleteBar';
import { CachedImageRow } from './CachedImageRow';

interface CachedBoardImagesProps {
  board: CachedBoard;
  name: string;
  /** Undefined while it loads, null when the board has none */
  photo: string | null | undefined;
  facts: ReadonlyMap<string, CachedImageFacts>;
  /** The images chosen for deletion, or null when nothing is being deleted */
  chosen: ReadonlySet<string> | null;
  onChoose: Dispatch<SetStateAction<ReadonlySet<string> | null>>;
  onPoint: (filename: string | null) => void;
  /** Resolves with how many could not be deleted */
  onDelete: (images: CachedImageInfo[]) => Promise<number>;
  onClose: () => void;
}

const { ROW, GAP, TOP, BOTTOM, BAR } = CACHED_ROWS;

// On the element itself: the transform must land before the photo is painted
function fitPhoto(event: SyntheticEvent<HTMLImageElement>) {
  const img = event.currentTarget;
  img.style.transform = opaqueFitTransform(img, 1) ?? '';
  img.dataset.fit = 'true';
}

function flashFromCache(image: CachedImageInfo) {
  const { path, filename, size, board_slug: boardSlug, board_name: boardName } = image;
  window.dispatchEvent(new CustomEvent(EVENTS.CACHE_IMAGE_REUSE, { detail: { path, filename, size, boardSlug, boardName } }));
}

/** The images of one board: press one to flash it, or choose the ones to delete */
export function CachedBoardImages({ board, name, photo, facts, chosen, onChoose, onPoint, onDelete, onClose }: CachedBoardImagesProps) {
  const { t } = useTranslation();
  const { showSuccess, showError } = useToasts();
  const [isAsking, setIsAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const { images } = board;
  const isChoosing = chosen !== null;
  const chosenImages = images.filter(({ filename }) => chosen?.has(filename));
  const hasAll = chosenImages.length === images.length;
  const { ref: listRef, height } = useElementHeight<HTMLUListElement>();
  const padding = snapPadding(height, images.length, { row: ROW, gap: GAP, top: TOP, bottom: BOTTOM, covered: isChoosing ? BAR : 0 });

  const countAndSize = (count: number, size: number) =>
    [t('settings:cachedImages.count', { count }), t('settings:cachedImages.size', { size: formatBytes(size) })].join(UI.LIST_SEPARATOR);

  const toggle = (filename: string) => {
    const next = new Set(chosen);
    if (!next.delete(filename)) next.add(filename);
    onChoose(next);
  };

  const handleDelete = async () => {
    setIsAsking(false);
    setBusy(true);
    const left = await onDelete(chosenImages);
    setBusy(false);
    if (left > 0) {
      showError(t('settings:deleteImages.failed', { count: left }));
      return;
    }
    // Another board may have been opened meanwhile, with a choice of its own
    onChoose((now) => (now === chosen ? null : now));
    showSuccess(t('settings:deleteImages.done', { count: chosenImages.length }));
  };

  return (
    <div className={`cached-images__board${isChoosing ? ' is-choosing' : ''}`}>
      <header className="cached-images__head">
        <div>
          <h3>
            <MarqueeText text={name} />
          </h3>
          <p>
            {countAndSize(images.length, board.size)}
          </p>
          <button type="button" className="btn btn-pill btn-secondary" disabled={busy} onClick={() => onChoose(isChoosing ? null : new Set())}>
            {!isChoosing && <Trash2 size={UI.ICON_SIZE.BUTTON} aria-hidden="true" />}
            {t(isChoosing ? 'common:actions.cancel' : 'settings:cachedImages.actions.delete')}
          </button>
        </div>
        {photo !== undefined && <BoardImage src={photo} alt="" className="cached-images__photo" onLoad={fitPhoto} />}
      </header>

      <ul ref={listRef} className="cached-images__list" style={{ paddingBottom: padding }}>
        {images.map((image, index) => {
          const { filename } = image;
          const read = facts.get(filename);
          return (
            read && (
              <CachedImageRow
                key={filename}
                image={image}
                facts={read}
                index={index}
                chosen={chosen && chosen.has(filename)}
                disabled={busy}
                onPoint={(isOver) => onPoint(isOver ? filename : null)}
                onPress={(event) => {
                  // The second press of a double click on the question must not flash the row under it
                  if (event.detail > 1) return;
                  if (isChoosing) return toggle(filename);
                  flashFromCache(image);
                  onClose();
                }}
              />
            )
          );
        })}
      </ul>

      <CacheDeleteBar
        isOpen={isChoosing}
        chosen={chosenImages.length}
        total={images.length}
        size={totalSize(chosenImages)}
        busy={busy}
        onToggleAll={() => onChoose(new Set(hasAll ? [] : images.map(({ filename }) => filename)))}
        onDelete={() => setIsAsking(true)}
      />

      <ConfirmationDialog
        isOpen={isAsking}
        title={t(hasAll ? 'settings:deleteImages.label' : 'common:actions.delete')}
        message={t('settings:deleteImages.text', { count: chosenImages.length })}
        confirmText={t(hasAll ? 'settings:deleteImages.label' : 'common:actions.delete')}
        isDanger
        onCancel={() => setIsAsking(false)}
        onConfirm={handleDelete}
      >
        <div className="confirm-device">
          <strong>{name}</strong>
          <span>{countAndSize(chosenImages.length, totalSize(chosenImages))}</span>
        </div>
      </ConfirmationDialog>
    </div>
  );
}
