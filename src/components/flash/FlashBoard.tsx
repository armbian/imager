// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useState, type CSSProperties } from 'react';
import { FileImage } from 'lucide-react';
import { UI } from '../../config';
import { photoFit, type PhotoFit } from '../../utils/imageFit';
import { BoardImage } from '../shared';

interface FlashBoardProps {
  /** Undefined while it loads, null when the board has none */
  photo: string | null | undefined;
  name: string;
}

/** The board floats alone beside the words, as large as the frame and its photo allow, whatever empty space it has around */
export function FlashBoard({ photo, name }: FlashBoardProps) {
  const [fit, setFit] = useState<PhotoFit | null>(null);
  const isLoading = photo !== null && !fit;
  const style = fit && ({ '--board-fit': fit.transform, '--board-width': `${fit.width}px`, '--board-height': `${fit.height}px` } as CSSProperties);

  return (
    <div className={`flash-board${isLoading ? ' is-loading' : ''}`} style={style ?? undefined}>
      {photo !== undefined && (
        <div className="flash-board__float">
          <BoardImage src={photo} alt={name} className="flash-board__photo" onLoad={(event) => setFit(photoFit(event.currentTarget, UI.IMAGE_FIT.FLASH_MAX_ZOOM))} />
        </div>
      )}
      <span className="flash-board__floor" />
    </div>
  );
}

/** What stands for the board when the image is a file the app knows nothing of */
export function FlashFile() {
  return (
    <div className="flash-board" aria-hidden="true">
      <span className="flash-board__ring" />
      <span className="flash-board__ring" />
      <FileImage className="flash-board__file" strokeWidth={1.5} />
    </div>
  );
}
