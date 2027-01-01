// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { Check, ChevronRight, Pencil, Plus, TriangleAlert } from 'lucide-react';
import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';
import { UI } from '../../config';
import { PROFILE_VALUE_ART } from '../../config/heroArt';
import { profileNeedsFix, profileValues, profileWarning } from '../../config/profileEditorModel';
import { useAnchoredPopover } from '../../hooks/useAnchoredPopover';
import { useListboxKeys } from '../../hooks/useListboxKeys';
import type { AutoconfigProfile, ImageTraits } from '../../types';
import { MarqueeText } from '../shared';

const { VISIBLE_ROWS } = UI.PROFILE_PICKER;

const profileIcons = (profile: AutoconfigProfile, t: TFunction) => [...new Set(profileValues(profile, t).map((fact) => fact.icon))];

interface ProfilePickerProps {
  open: boolean;
  profiles: readonly AutoconfigProfile[];
  selectedId: string;
  imageTraits: ImageTraits;
  /** The row the drawer comes out of */
  anchorRef: RefObject<HTMLButtonElement | null>;
  onSelect: (id: string) => void;
  onNewProfile: () => void;
  onEdit: (id: string) => void;
  onClose: () => void;
}

/** The saved profiles, in a drawer that rises from the row; it stays until its closing animation is over */
export function ProfilePicker({ open, ...props }: ProfilePickerProps) {
  const [shown, setShown] = useState(open);
  if (open && !shown) setShown(true);
  return shown ? <Drawer {...props} closing={!open} onClosed={() => setShown(false)} /> : null;
}

interface DrawerProps extends Omit<ProfilePickerProps, 'open'> {
  closing: boolean;
  onClosed: () => void;
}

function Drawer({ profiles, selectedId, imageTraits, anchorRef, onSelect, onNewProfile, onEdit, onClose, closing, onClosed }: DrawerProps) {
  const { t } = useTranslation();
  const listId = useId();
  const listRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const glideRef = useRef<HTMLSpanElement>(null);
  const editRef = useRef<HTMLButtonElement>(null);
  const ids = ['', ...profiles.map((p) => p.id)];
  const newIndex = ids.length;
  const widest = Math.max(1, ...profiles.map((p) => profileIcons(p, t).length));

  // Never lower than the card behind it, or its first row shows cut in half. Before the hook that measures the height.
  useLayoutEffect(() => {
    const row = anchorRef.current;
    const card = row?.closest('ul');
    if (!row || !card || !listRef.current) return;
    listRef.current.style.minHeight = `${Math.ceil(row.getBoundingClientRect().top - card.getBoundingClientRect().top)}px`;
  }, [anchorRef]);

  const { popRef, style, placement } = useAnchoredPopover<HTMLDivElement>(anchorRef, !closing, {
    width: null, prefer: 'up', align: 'start', gap: 0, onClose,
  });

  const pick = (index: number) => {
    if (closing) return;
    if (index === newIndex) {
      onNewProfile();
      return;
    }
    onSelect(ids[index]);
    const profile = profiles.find((p) => p.id === ids[index]);
    if (profile && profileNeedsFix(profile) !== null) onEdit(profile.id);
  };
  const selectedIndex = Math.max(0, ids.indexOf(selectedId));
  const { active, setActive, onKeyDown } = useListboxKeys(ids.length + 1, pick, onClose, selectedIndex);

  // Reopened while it was still going down: start again from the profile in use.
  const [wasClosing, setWasClosing] = useState(closing);
  if (closing !== wasClosing) {
    setWasClosing(closing);
    if (!closing) setActive(selectedIndex);
  }

  useEffect(() => {
    if (!closing) listRef.current?.focus({ preventScroll: true });
  }, [closing]);

  const placed = useRef(false);
  const glide = (animated: boolean) => {
    const row = listRef.current?.querySelector<HTMLElement>('.is-active');
    const mark = glideRef.current;
    const list = scrollRef.current;
    if (!row || !mark || !list) return;
    const scrolls = list.contains(row);
    const top = row.offsetTop - (scrolls ? list.scrollTop : 0);
    mark.classList.toggle('is-off', row.classList.contains('is-new'));
    const inView = !scrolls || (top >= list.offsetTop - 1 && top + row.offsetHeight <= list.offsetTop + list.offsetHeight + 1);
    list.classList.toggle('has-above', list.scrollTop > 0);
    list.classList.toggle('has-below', list.scrollTop + list.clientHeight < list.scrollHeight - 1);
    mark.style.transition = animated ? '' : 'none';
    mark.style.opacity = inView ? '' : '0';
    mark.style.height = `${row.offsetHeight}px`;
    mark.style.transform = `translateY(${top}px)`;
  };
  useLayoutEffect(() => {
    listRef.current?.querySelector('.is-active')?.scrollIntoView({ block: 'nearest' });
    glide(placed.current);
    placed.current = style.width !== undefined;
  }, [active, newIndex, style.width]);

  const onListKey = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === 'ArrowRight') editRef.current?.focus();
    else if (event.key === ' ') {
      event.preventDefault();
      pick(active);
    } else onKeyDown(event);
  };
  const leaveEdit = (event: KeyboardEvent<HTMLElement>) => {
    // The list would take Enter as choosing the profile.
    if (event.key === 'Enter' || event.key === ' ') event.stopPropagation();
    else if (event.key !== 'Tab') listRef.current?.focus();
  };

  const optionId = (index: number) => `${listId}-${index}`;
  const cell = (index: number, kind: string) => ({
    className: `profile-picker__row${kind}${index === active ? ' is-active' : ''}`,
    role: 'presentation',
    onPointerMove: () => setActive(index),
  });
  const check = (
    <span className="profile-picker__check">
      <Check size={9} strokeWidth={4} />
    </span>
  );

  return createPortal(
    <div ref={popRef} className={`profile-picker is-${placement}${closing ? ' is-closing' : ''}`} style={style}>
      <div
        ref={listRef}
        className="profile-picker__drawer"
        style={{ '--widest': widest } as CSSProperties}
        role="listbox"
        tabIndex={closing ? -1 : 0}
        aria-label={t('profiles:picker.label')}
        aria-activedescendant={active >= 0 ? optionId(active) : undefined}
        onKeyDown={onListKey}
        onAnimationEnd={(event) => {
          if (closing && event.target === event.currentTarget) onClosed();
        }}
      >
        <span ref={glideRef} className="profile-picker__glide" aria-hidden="true" />
        <div {...cell(0, ' is-none')}>
          <div id={optionId(0)} role="option" aria-selected={!selectedId} className="profile-picker__option" onClick={() => pick(0)}>
            <span className="profile-picker__art" aria-hidden="true">
              <span className="profile-picker__slot" />
              {!selectedId && check}
            </span>
            {t('profiles:picker.none')}
          </div>
        </div>
        <div
          ref={scrollRef}
          className={`profile-picker__scroll${profiles.length > VISIBLE_ROWS ? ' is-long' : ''}`}
          role="presentation"
          onScroll={() => glide(false)}
        >
          {profiles.map((profile, position) => {
            const index = position + 1;
            const facts = profileValues(profile, t);
            const icons = profileIcons(profile, t);
            const isSelected = profile.id === selectedId;
            const warning = profileWarning(profile, imageTraits);
            const notReady = warning === 'notReady';
            const caution = warning && !notReady ? t(`profiles:warning.${warning}`) : undefined;
            const values = notReady ? t('profiles:warning.notReady') : facts.map((fact) => fact.text).join(UI.LIST_SEPARATOR) || t('profiles:picker.empty');
            return (
              <div key={profile.id} {...cell(index, isSelected ? ' is-sel' : '')}>
                <div
                  id={optionId(index)}
                  role="option"
                  aria-selected={isSelected}
                  aria-keyshortcuts="ArrowRight"
                  className="profile-picker__option"
                  title={caution}
                  onClick={() => pick(index)}
                >
                  <span className="profile-picker__art" style={{ '--of': icons.length } as CSSProperties} aria-hidden="true">
                    {icons.length === 0 && <span className="profile-picker__slot" />}
                    {icons.map((icon, at) => (
                      <span key={icon} className="profile-picker__piece" style={{ '--at': at } as CSSProperties}>
                        <img src={PROFILE_VALUE_ART[icon]} alt="" />
                      </span>
                    ))}
                    {isSelected && check}
                  </span>
                  <span className="profile-picker__text">
                    <MarqueeText text={profile.name} className="profile-picker__name" />
                    <span className={`profile-picker__values${notReady ? ' is-warn' : ''}`} title={caution ? undefined : values}>
                      {values}
                    </span>
                  </span>
                  {caution && (
                    <span className="profile-picker__sign">
                      <TriangleAlert size={15} aria-hidden="true" />
                      <span className="visually-hidden">{caution}</span>
                    </span>
                  )}
                </div>
                <button
                  type="button"
                  ref={index === active ? editRef : undefined}
                  className="profile-picker__edit"
                  tabIndex={-1}
                  title={t('profiles:picker.actions.edit')}
                  aria-label={`${t('profiles:picker.actions.edit')}: ${profile.name}`}
                  onKeyDown={leaveEdit}
                  onClick={() => {
                    onClose();
                    onEdit(profile.id);
                  }}
                >
                  <Pencil size={14} aria-hidden="true" />
                </button>
              </div>
            );
          })}
        </div>
        <div {...cell(newIndex, ' is-new')}>
          <div id={optionId(newIndex)} role="option" aria-selected={false} className="profile-picker__option" onClick={() => pick(newIndex)}>
            <span className="profile-picker__plus" aria-hidden="true">
              <Plus size={18} strokeWidth={2.5} />
            </span>
            <span className="profile-picker__text">
              <span className="profile-picker__newname">{t('profiles:new.title')}</span>
              <span className="profile-picker__values">{t('profiles:new.hint')}</span>
            </span>
            <ChevronRight className="profile-picker__go" size={16} aria-hidden="true" />
          </div>
        </div>
      </div>
    </div>,
    document.body
  );
}
