// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type RefObject } from 'react';
import { Package } from 'lucide-react';
import folderBack from '../../assets/cache/folder-back.webp';
import folderFront from '../../assets/cache/folder-front.webp';
import { FOLDER_CARDS } from '../../config/sceneWindow';
import { useMotion } from '../../contexts/MotionContext';
import { cardPlace } from '../../utils/sceneWindow';

export interface FolderCard {
  key: string;
  logo: string | null;
  block: string;
}

export interface FolderContent {
  /** Whose cards they are: with another board these go down and the new ones come up */
  owner: string | null;
  cards: FolderCard[];
}

interface CacheFolderProps {
  /** Kept between renders while nothing changes */
  content: FolderContent;
  /** The card of the image under the pointer */
  lifted?: string | null;
  /** The cards of the images about to be deleted */
  sunk?: ReadonlySet<string>;
}

const { MAX, ONE_ROW_MAX, SINK_MS, RISE_STEP_MS } = FOLDER_CARDS;
const NONE: ReadonlySet<string> = new Set();

/** The content in the folder now, which stays until its cards are down, and whether they are up */
function useFolderTurn(content: FolderContent, boxRef: RefObject<HTMLElement | null>) {
  const { reduced } = useMotion();
  const [shown, setShown] = useState(content);
  const [isUp, setIsUp] = useState(false);
  const isCurrent = shown.owner === content.owner;
  if (isCurrent && shown !== content) setShown(content);

  useEffect(() => {
    if (isCurrent) return;
    const timer = setTimeout(
      () => {
        setIsUp(false);
        setShown(content);
      },
      reduced ? 0 : SINK_MS
    );
    return () => clearTimeout(timer);
  }, [isCurrent, content, reduced]);

  useLayoutEffect(() => {
    // Read once below the edge, or the browser joins the two places and nothing moves
    void boxRef.current?.offsetWidth;
    // eslint-disable-next-line react-hooks/set-state-in-effect -- the cards must be painted down before they go up
    setIsUp(true);
  }, [shown.owner, boxRef]);

  return { cards: shown.cards, isUp: isUp && isCurrent };
}

interface CardProps {
  card: FolderCard;
  /** Below zero when it is not among the ones that stand */
  index: number;
  count: number;
  isLifted: boolean;
}

function Card({ card: { logo, block }, index, count, isLifted }: CardProps) {
  // One that goes down does it from where it was
  const [spot, setSpot] = useState({ index: Math.max(0, index), count: Math.max(1, count) });
  if (index >= 0 && (spot.index !== index || spot.count !== count)) setSpot({ index, count });

  const { x, y, width, rotation, logo: logoSize } = cardPlace(spot.index, spot.count);
  const riseStep = spot.count > ONE_ROW_MAX ? RISE_STEP_MS.MANY : RISE_STEP_MS.FEW;
  const style = {
    left: x,
    top: y,
    width,
    background: block,
    '--turn': `${rotation}deg`,
    '--logo': `${logoSize}px`,
    '--rise-delay': `${spot.index * riseStep}ms`,
  } as CSSProperties;
  return (
    <span className={index < 0 ? 'is-sunk' : isLifted ? 'is-lifted' : undefined} style={style}>
      {logo ? <img src={logo} alt="" draggable={false} /> : <Package strokeWidth={2.4} />}
    </span>
  );
}

/** The clay folder with one little card for each image. The place of a card is told by how many stand with it */
export function CacheFolder({ content, lifted = null, sunk = NONE }: CacheFolderProps) {
  const boxRef = useRef<HTMLDivElement>(null);
  const { cards, isUp } = useFolderTurn(content, boxRef);
  const standing = cards.filter(({ key }) => !sunk.has(key)).slice(0, MAX);
  const isLifting = standing.some(({ key }) => key === lifted);

  const state = [isUp && 'is-up', standing.length > ONE_ROW_MAX && 'has-two-rows', isLifting && 'is-lifting', sunk.size > 0 && 'is-settling'];
  return (
    <div className="cache-folder" aria-hidden="true">
      <img src={folderBack} alt="" draggable={false} />
      <div ref={boxRef} className={['cache-folder__cards', ...state].filter(Boolean).join(' ')}>
        {cards.map((card) => (
          <Card
            key={card.key}
            card={card}
            index={standing.indexOf(card)}
            count={standing.length}
            isLifted={card.key === lifted}
          />
        ))}
      </div>
      <img className="cache-folder__front" src={folderFront} alt="" draggable={false} />
    </div>
  );
}
