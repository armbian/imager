// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import type { CSSProperties } from 'react';
import { ERROR_FIGURES, type FigurePiece } from '../../config/errorFigures';
import { FIGURE_CLIPS, figurePose, type FigureClips, type FigureName, type FigurePose } from '../../config/errorMotion';

interface PieceProps {
  piece: FigurePiece;
  clips: FigureClips;
  pose: FigurePose;
}

function Piece({ piece: { src, mask, move, origin, pieces = [] }, clips, pose }: PieceProps) {
  const maskImage = mask && `url("${mask}")`;
  const style: CSSProperties = { transformOrigin: origin, WebkitMaskImage: maskImage, maskImage, ...(move && figurePose(clips, pose, move)) };

  if (src) return <img className="error-figure__piece" src={src} alt="" data-move={move} style={style} draggable={false} decoding="sync" />;
  return (
    <div className={`error-figure__piece${mask ? ' is-masked' : ''}`} data-move={move} style={style}>
      {pieces.map((inside, i) => (
        <Piece key={i} piece={inside} clips={clips} pose={pose} />
      ))}
    </div>
  );
}

interface ErrorFigureProps {
  name: FigureName;
  pose: FigurePose;
}

/** One clay figure at rest. What it plays belongs to its player */
export function ErrorFigure({ name, pose }: ErrorFigureProps) {
  const pieces: readonly FigurePiece[] = ERROR_FIGURES[name];
  return pieces.map((piece, i) => <Piece key={i} piece={piece} clips={FIGURE_CLIPS[name]} pose={pose} />);
}
