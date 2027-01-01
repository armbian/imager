// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useState, useMemo, useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { Factory, RefreshCw, SearchX, X } from 'lucide-react';
import { getBoards, getVendors } from '../../hooks/useTauri';
import { useAsyncData } from '../../hooks/useAsyncData';
import { useErrorRetry } from '../../hooks/useErrorRetry';
import { useManufacturerList, type ManufacturerData } from '../../hooks/useVendorLogos';
import { useSkeletonLoading } from '../../hooks/useSkeletonLoading';
import { usePagedGrid } from '../../hooks/usePagedGrid';
import { PanelError, SearchBox, GridPager, EmptyState } from '../shared';
import { DEFAULT_COLOR, staggerDelay } from '../../utils';
import { VENDOR, UI, PARTNER_TIER_RANK, PARTNER_TIER_UNRANKED } from '../../config';
import type { BoardInfo, VendorInfo, Manufacturer } from '../../types';

function MfrLogo({ manufacturer }: { manufacturer: ManufacturerData }) {
  if (!manufacturer.logo || manufacturer.id === VENDOR.FALLBACK_ID) {
    return <div className="mfr-card__initials">{manufacturer.name.substring(0, 2).toUpperCase()}</div>;
  }
  return <img className="mfr-card__logo" src={manufacturer.logo} alt={manufacturer.name} />;
}

interface ManufacturerPanelProps {
  onSelect: (manufacturer: Manufacturer) => void;
}

/** Inline manufacturer browser: grid of vendor logos with board counts and partner-tier badges. */
export function ManufacturerPanel({ onSelect }: ManufacturerPanelProps) {
  const { t } = useTranslation();
  const [search, setSearch] = useState('');

  const { data: boards, loading, error: loadError, reload } = useAsyncData<BoardInfo[]>(() => getBoards(), []);
  const { data: vendors, reload: reloadVendors } = useAsyncData<VendorInfo[]>(() => getVendors(), []);
  // Vendors fail with the boards, so a retry refetches both or tier badges and order stay missing.
  const reloadAll = useCallback(() => Promise.all([reload(), reloadVendors()]), [reload, reloadVendors]);
  const { error, retrying, retry, panelRef } = useErrorRetry(loadError, loading, reloadAll);
  const { manufacturers, isLoaded } = useManufacturerList(boards, search);

  // Logos never load for an empty board list, so that case is ready as soon as the fetch ends.
  const ready = isLoaded || (!loading && !boards?.length);
  const { showSkeleton } = useSkeletonLoading(loading, ready);

  // Map vendor slug -> partner tier (platinum/gold/silver) for badges.
  const tierMap = useMemo(() => {
    const map = new Map<string, string>();
    vendors?.forEach((v) => {
      const tier = v.partner_tier?.toLowerCase();
      if (tier && tier in PARTNER_TIER_RANK) map.set(v.slug, tier);
    });
    return map;
  }, [vendors]);

  // Partner-tier vendors first (platinum > gold > silver), keeping board-count order within each.
  const sorted = useMemo(() => {
    const rank = (id: string) => {
      const tier = tierMap.get(id);
      return tier !== undefined ? PARTNER_TIER_RANK[tier] : PARTNER_TIER_UNRANKED;
    };
    return manufacturers
      .map((m, i) => ({ m, i }))
      .sort((a, b) => rank(a.m.id) - rank(b.m.id) || a.i - b.i)
      .map((x) => x.m);
  }, [manufacturers, tierMap]);

  // Window-adaptive pagination (resets on search change).
  const { setPage, pageCount, safePage, pagedItems: pagedMfrs, measureGrid } = usePagedGrid(
    sorted,
    UI.GRID.CARD_ROW.MANUFACTURER,
    search,
    UI.GRID.MANUFACTURER_MAX_PER_PAGE
  );

  return (
    <div className="mfr-panel" ref={panelRef}>
      {!error && (
        <div className="mfr-panel__head">
          <SearchBox value={search} onChange={setSearch} placeholder={t('select:manufacturer.placeholder')} autoFocus={false} />
        </div>
      )}

      {error ? (
        <PanelError error={error} onRetry={retry} retrying={retrying} />
      ) : showSkeleton || loading ? (
        <div className="mfr-grid">
          {Array.from({ length: UI.SKELETON.MANUFACTURER_PANEL }).map((_, i) => (
            <div key={i} className="mfr-card is-skeleton">
              <div className="mfr-card__head">
                <span className="sk-shim mfr-sk-logo" />
              </div>
              <div className="mfr-card__body">
                <span className="sk-shim mfr-sk-name" />
                <span className="sk-shim mfr-sk-count" />
              </div>
            </div>
          ))}
        </div>
      ) : manufacturers.length === 0 ? (
        search ? (
          <EmptyState
            icon={SearchX}
            title={t('select:manufacturer.empty')}
            hint={t('common:search.empty.hint')}
            action={{ label: t('common:search.actions.clear'), icon: X, onClick: () => setSearch('') }}
          />
        ) : (
          <EmptyState
            icon={Factory}
            title={t('select:manufacturer.empty')}
            hint={t('common:list.empty')}
            action={{ label: t('common:actions.refresh'), icon: RefreshCw, onClick: reloadAll }}
          />
        )
      ) : (
        <>
          <div ref={measureGrid} className={`mfr-grid${pageCount > 1 ? ' mfr-grid--paged' : ''}`}>
            {pagedMfrs.map((mfr, index) => {
              const tier = tierMap.get(mfr.id);
              return (
                <button
                  key={mfr.id}
                  type="button"
                  className="mfr-card mfr-card--enter"
                  style={{ animationDelay: staggerDelay(index) }}
                  onClick={() => onSelect({ id: mfr.id, name: mfr.name, color: DEFAULT_COLOR, boardCount: mfr.boardCount })}
                >
                  <div className="mfr-card__head">
                    <MfrLogo manufacturer={mfr} />
                    {tier && <span className={`mfr-tier is-${tier}`}>{tier}</span>}
                  </div>
                  <div className="mfr-card__body">
                    <span className="mfr-card__name">{mfr.name}</span>
                    <span className="mfr-card__count">{t('select:board.count', { count: mfr.boardCount })}</span>
                  </div>
                </button>
              );
            })}
          </div>

          <GridPager compact pageCount={pageCount} page={safePage} onChange={setPage} />
        </>
      )}
    </div>
  );
}
