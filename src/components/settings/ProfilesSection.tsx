// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useCallback, useEffect, useRef, useState, type CSSProperties } from 'react';
import { useTranslation } from 'react-i18next';
import { EVENTS, UI } from '../../config';
import { useAsyncData } from '../../hooks/useAsyncData';
import { useErrorRetry } from '../../hooks/useErrorRetry';
import { usePagedGrid, type GridFit } from '../../hooks/usePagedGrid';
import { getAutoconfigProfiles } from '../../hooks/useSettings';
import { useSkeletonLoading } from '../../hooks/useSkeletonLoading';
import type { AutoconfigProfile, LeaveGuard } from '../../types';
import { ProfileWizard } from '../autoconfig';
import { ErrorDisplay, GridPager } from '../shared';
import { NewProfileMenu } from './NewProfileMenu';
import { ProfileCard } from './ProfileCard';
import { ProfileEditor } from './ProfileEditor';
import { SettingsHero } from './SettingsHero';

interface ProfilesSectionProps {
  profileToFix: string | null;
  onFixed: () => void;
  registerLeaveGuard: (guard: LeaveGuard | null) => void;
  onEditorChange: (open: boolean) => void;
}

const { CARD_H, GAP, MIN_CARD_WIDTH, MIN_ROWS, MAX_PER_PAGE, SPEC_AREAS } = UI.PROFILES;
const LIST_FIT: GridFit = { colMin: MIN_CARD_WIDTH, gap: GAP, minRows: MIN_ROWS };
const LIST_STYLE = { '--profile-col-min': `${MIN_CARD_WIDTH}px` } as CSSProperties;
interface EditorState {
  /** null creates a new profile */
  profile: AutoconfigProfile | null;
}

export function ProfilesSection({ profileToFix, onFixed, registerLeaveGuard, onEditorChange }: ProfilesSectionProps) {
  const { t } = useTranslation();
  const [picked, setPicked] = useState<EditorState | null>(null);
  const [fixId, setFixId] = useState(profileToFix);
  const [wizardOpen, setWizardOpen] = useState(false);
  const newButtonRef = useRef<HTMLButtonElement>(null);

  const { data, loading, error: loadError, reload } = useAsyncData<AutoconfigProfile[]>(
    async () => [...(await getAutoconfigProfiles())].sort((a, b) => b.updatedAt - a.updatedAt),
    []
  );
  const { error, retrying, retry } = useErrorRetry(loadError, loading, reload);
  const { showSkeleton } = useSkeletonLoading(loading && data === null, data !== null);
  const profiles = data ?? [];
  const { setPage, pageCount, safePage, pagedItems, pageSize, measureGrid } = usePagedGrid(
    profiles,
    CARD_H + GAP,
    null,
    MAX_PER_PAGE,
    LIST_FIT
  );

  useEffect(() => {
    const onChanged = () => {
      reload();
    };
    window.addEventListener(EVENTS.PROFILES_CHANGED, onChanged);
    return () => window.removeEventListener(EVENTS.PROFILES_CHANGED, onChanged);
  }, [reload]);

  // The nav has its own reading, and it failed too
  const handleRetry = async (byPointer: boolean) => {
    await retry(byPointer);
    window.dispatchEvent(new Event(EVENTS.SETTINGS_CHANGED));
  };

  const toFix = fixId ? profiles.find((p) => p.id === fixId) : undefined;
  const editor = picked ?? (toFix ? { profile: toFix } : null);
  const editorOpen = editor !== null;
  useEffect(() => {
    onEditorChange(editorOpen);
    return () => onEditorChange(false);
  }, [editorOpen, onEditorChange]);

  const closeEditor = useCallback(() => {
    registerLeaveGuard(null);
    setPicked(null);
    setFixId(null);
  }, [registerLeaveGuard]);

  const handleSaved = () => {
    if (toFix) {
      onFixed();
      return;
    }
    closeEditor();
    setPage(1);
  };

  if (editor) {
    return (
      <ProfileEditor
        profile={editor.profile}
        onSaved={handleSaved}
        onDeleted={closeEditor}
        onCancel={closeEditor}
        registerLeaveGuard={registerLeaveGuard}
      />
    );
  }

  const newButton = (
    <NewProfileMenu triggerRef={newButtonRef} onForm={() => setPicked({ profile: null })} onGuided={() => setWizardOpen(true)} />
  );
  const wizard = wizardOpen && (
    <ProfileWizard
      board={null}
      boardImage={null}
      returnFocusRef={newButtonRef}
      onClose={() => setWizardOpen(false)}
      onCreated={() => setPage(1)}
    />
  );

  const isEmpty = data !== null && !error && profiles.length === 0;
  const pending = data === null && !error;

  if (isEmpty && !showSkeleton) {
    return (
      <div className="profiles-page">
        <SettingsHero
          hero="profilesEmpty"
          title={t('settings:profiles.title')}
          lead={t('profiles:list.empty.hint')}
          actions={newButton}
        />
        <p className="profiles-hint">{t('profiles:list.empty.text')}</p>
        {wizard}
      </div>
    );
  }

  return (
    <div className="profiles-page">
      <SettingsHero
        hero="profiles"
        title={t('settings:profiles.title')}
        lead={t('settings:profiles.hint')}
        actions={newButton}
        loading={pending || isEmpty}
      />

      {error ? (
        <ErrorDisplay error={error} retrying={retrying} onRetry={handleRetry} />
      ) : (
        <div ref={measureGrid} className="profiles-list" style={LIST_STYLE} aria-busy={showSkeleton || pending || undefined}>
          {showSkeleton || pending
            ? Array.from({ length: pageSize }).map((_, i) => (
                <div key={i} className="profile-card is-skeleton">
                  <span className="profile-tile sk-shim" />
                  <span className="profile-card__body">
                    <span className="profile-card__head">
                      <span className="sk-shim profile-sk-name" />
                      <span className="sk-shim profile-sk-scope" />
                    </span>
                    <span className="profile-card__spec">
                      {Array.from({ length: SPEC_AREAS }).map((_, j) => (
                        <span key={j} className="profile-card__fact">
                          <span className="profile-card__glyph sk-shim" />
                          <span className="sk-shim profile-sk-value" />
                        </span>
                      ))}
                    </span>
                  </span>
                </div>
              ))
            : pagedItems.map((profile, index) => (
                <ProfileCard
                  key={profile.id}
                  index={index}
                  profile={profile}
                  onEdit={(p) => setPicked({ profile: p })}
                />
              ))}
        </div>
      )}
      <GridPager compact pageCount={pageCount} page={safePage} onChange={setPage} ariaLabel={t('profiles:list.pages')} />

      {wizard}
    </div>
  );
}
