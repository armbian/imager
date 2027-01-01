// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2025-2027 Daniele Briguglio, superkali@armbian.com

import { useEffect, useId, useRef, useState, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowRight, Cable, Check, Globe, Info, KeyRound, Tag, User, Wifi, X } from 'lucide-react';
import { UI } from '../../config';
import { isWizardItem } from '../../config/profileWizard';
import { useDialogFocus } from '../../hooks/useDialogFocus';
import { useModalExitAnimation } from '../../hooks/useModalExitAnimation';
import { useProfileWizard, type ProfileWizardState } from '../../hooks/useProfileWizard';
import { FieldHint } from '../settings/editor/EditorParts';
import { ConfirmationDialog } from '../shared/ConfirmationDialog';
import type { AutoconfigProfile, ProfileBoard } from '../../types';
import { firstInvalidField } from '../../utils';
import { WizardAccessStep } from './WizardAccessStep';
import { WizardLocaleStep } from './WizardLocaleStep';
import { WizardNameStep } from './WizardNameStep';
import { WizardNetworkStep } from './WizardNetworkStep';
import { WizardReviewStep } from './WizardReviewStep';
import { WizardSide } from './WizardSide';
import { WizardUserStep } from './WizardUserStep';

const STEP_ICON = { name: Tag, network: Wifi, user: User, locale: Globe, access: KeyRound, review: Check } as const;

interface ProfileWizardProps {
  /** The board picked in the flash flow, offered as the profile's scope; null from Settings */
  board: ProfileBoard | null;
  boardImage: string | null;
  /** Opened from the flash summary, where the created profile gets picked */
  fromFlash?: boolean;
  returnFocusRef?: RefObject<HTMLElement | null>;
  onClose: () => void;
  onCreated: (profile: AutoconfigProfile) => void;
}

function WizardStepBody({ wizard, uid, board }: { wizard: ProfileWizardState; uid: string; board: ProfileBoard | null }) {
  switch (wizard.step) {
    case 'name':
      return <WizardNameStep wizard={wizard} uid={uid} board={board} />;
    case 'network':
      return <WizardNetworkStep wizard={wizard} uid={uid} />;
    case 'user':
      return <WizardUserStep wizard={wizard} uid={uid} />;
    case 'locale':
      return <WizardLocaleStep wizard={wizard} uid={uid} />;
    case 'access':
      return <WizardAccessStep wizard={wizard} uid={uid} />;
    case 'review':
      return <WizardReviewStep wizard={wizard} />;
  }
}

export function ProfileWizard({ board, boardImage, fromFlash = false, returnFocusRef, onClose, onCreated }: ProfileWizardProps) {
  const { t } = useTranslation();
  const uid = useId();
  const titleId = `${uid}-title`;
  const { isExiting, handleClose } = useModalExitAnimation({ onClose });
  const wizard = useProfileWizard(board, (profile) => {
    onCreated(profile);
    handleClose();
  });
  const { model, step, stepIndex, saving, blocked, empty, dirty, attempted, refusals, go, next, skip, create } = wizard;
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const leave = () => (dirty ? setConfirmDiscard(true) : handleClose());
  const dialogRef = useDialogFocus<HTMLDivElement>({ onEscape: saving ? undefined : leave, returnFocusRef });
  const bodyRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (refusals) firstInvalidField(bodyRef.current)?.focus();
  }, [refusals]);

  const reviewEmpty = step === 'review' && empty;
  const HeadIcon = reviewEmpty
    ? Info
    : step === 'network' && model.network.apply && model.network.mode === 'cable'
      ? Cable
      : STEP_ICON[step];
  const title = step === 'review'
    ? t(reviewEmpty ? 'profiles:review.empty.title' : 'profiles:step.review.title', { name: model.name.trim() })
    : t(`profiles:step.${step}.title`);
  const sub = reviewEmpty
    ? t('profiles:review.empty.hint')
    : step === 'review' && !fromFlash
      ? t('profiles:review.hint')
      : t(`profiles:step.${step}.hint`);

  return createPortal(
    <div className={`modal-overlay pw-overlay ${isExiting ? 'modal-exiting' : 'modal-entering'}`} data-tauri-drag-region>
      <div
        ref={dialogRef}
        className={`pw-card${isExiting ? ' is-exiting' : ''}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
      >
        <WizardSide wizard={wizard} boardImage={boardImage} />

        <div className="pw-main pe">
          <header className="pw-head">
            <span className="pw-head__tile" aria-hidden="true">
              <HeadIcon size={UI.ICON_SIZE.WIZARD_TILE} />
            </span>
            <div className="pw-head__text">
              <h2 id={titleId} className="pw-head__title">{title}</h2>
              <p className="pw-head__sub">{sub}</p>
            </div>
            <button type="button" className="pw-x" onClick={leave} disabled={saving} aria-label={t('common:actions.close')}>
              <X size={17} aria-hidden="true" />
            </button>
          </header>
          <div key={step} ref={bodyRef} className="pw-body">
            <WizardStepBody wizard={wizard} uid={uid} board={board} />
          </div>
          <footer className="pw-foot">
            <span className="pw-foot__sp" aria-live="polite">
              {reviewEmpty && <FieldHint tone="warn">{t('profiles:blocked.create.empty')}</FieldHint>}
            </span>
            {isWizardItem(step) && (
              <button type="button" className="pw-skip" onClick={skip}>
                {t('profiles:wizard.actions.skip')}
              </button>
            )}
            <button
              type="button"
              className="btn btn-secondary btn-pill pw-foot__btn"
              onClick={stepIndex === 0 ? leave : () => go(stepIndex - 1)}
            >
              {stepIndex === 0 ? t('common:actions.cancel') : t('common:actions.back')}
            </button>
            {step === 'review' ? (
              <button type="button" className="btn btn-primary btn-pill pw-foot__btn" onClick={create} disabled={saving} aria-disabled={empty || undefined}>
                {saving ? t('profiles:editor.actions.saving') : t('profiles:editor.actions.create')}
              </button>
            ) : (
              <button type="button" className="btn btn-primary btn-pill pw-foot__btn" onClick={next} aria-disabled={blocked && attempted}>
                {t('profiles:wizard.actions.next')}
                <ArrowRight size={15} aria-hidden="true" />
              </button>
            )}
          </footer>
        </div>
      </div>
      <ConfirmationDialog
        isOpen={confirmDiscard}
        title={t('profiles:discard.title')}
        message={t('profiles:discard.text')}
        confirmText={t('profiles:editor.actions.discard')}
        onCancel={() => setConfirmDiscard(false)}
        onConfirm={() => {
          setConfirmDiscard(false);
          handleClose();
        }}
      />
    </div>,
    document.body
  );
}
