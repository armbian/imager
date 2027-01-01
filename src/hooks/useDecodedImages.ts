// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect, useState, type RefObject } from 'react';
import { UI } from '../config';

function pictureFrom(src: string): HTMLImageElement {
  const image = new Image();
  image.src = src;
  return image;
}

const pause = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/** False when the picture is broken or does not come in time */
export function canShow(src: string): Promise<boolean> {
  const shown = pictureFrom(src).decode().then(() => true, () => false);
  return Promise.race([shown, pause(UI.ERROR_SCREEN.DECODE_MAX_MS).then(() => false)]);
}

/** True once every picture inside the element, and every mask, can be painted at once. A broken one does not hold back the others */
export function useDecodedImages(rootRef: RefObject<HTMLElement | null>, masks: readonly string[]): boolean {
  const [decoded, setDecoded] = useState(false);

  useEffect(() => {
    let left = false;
    const images = [...(rootRef.current?.querySelectorAll('img') ?? []), ...masks.map(pictureFrom)];
    void Promise.race([Promise.allSettled(images.map((image) => image.decode())), pause(UI.ERROR_SCREEN.DECODE_MAX_MS)]).then(() => {
      if (!left) setDecoded(true);
    });
    return () => {
      left = true;
    };
  }, [rootRef, masks]);

  return decoded;
}
