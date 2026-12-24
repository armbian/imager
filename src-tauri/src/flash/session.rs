// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (c) 2026 Daniele Briguglio, superkali@armbian.com

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

use crate::config::flash::{
    BUSY_ERROR, BUSY_POLL_MS, BUSY_WAIT_SECS, FLASH_OPERATION_ID_MAX_LEN, FLASH_OPERATION_LIMIT,
    FLASH_PENDING_CANCEL_LIMIT, FLASH_PENDING_CANCEL_SECS,
};
use crate::utils::{tagged, TAG_FLASH_BUSY};

use super::{cancelled_err, FlashState};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SessionRefusal {
    Cancelled,
    Busy,
    InvalidId,
}

impl SessionRefusal {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::Cancelled => cancelled_err(),
            Self::Busy => tagged(TAG_FLASH_BUSY, BUSY_ERROR),
            Self::InvalidId => "Invalid flash operation ID".into(),
        }
    }
}

#[derive(Default)]
struct Owners {
    entries: HashMap<Option<String>, Arc<FlashState>>,
    completed: Option<(Option<String>, Arc<FlashState>)>,
    early_cancels: HashMap<String, Instant>,
}

impl Owners {
    fn prune_cancels(&mut self, now: Instant) {
        self.early_cancels.retain(|_, expiry| *expiry > now);
    }
}

#[derive(Default)]
pub(crate) struct FlashSessions {
    owners: Mutex<Owners>,
    slot: Arc<AsyncMutex<()>>,
}

impl FlashSessions {
    fn owners(&self) -> MutexGuard<'_, Owners> {
        self.owners.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn progress(&self, id: &Option<String>) -> Option<Arc<FlashState>> {
        let owners = self.owners();
        owners.entries.get(id).cloned().or_else(|| {
            owners
                .completed
                .as_ref()
                .filter(|(owner, _)| owner == id)
                .map(|(_, state)| state.clone())
        })
    }

    pub(crate) fn cancel(&self, id: Option<String>) -> Result<(), SessionRefusal> {
        validate_id(&id)?;
        let mut owners = self.owners();
        if let Some(state) = owners.entries.get(&id) {
            state.request_cancel();
        } else if !owners
            .completed
            .as_ref()
            .is_some_and(|(owner, _)| owner == &id)
        {
            if let Some(id) = id {
                let now = Instant::now();
                owners.prune_cancels(now);
                if !owners.early_cancels.contains_key(&id)
                    && owners.early_cancels.len() >= FLASH_PENDING_CANCEL_LIMIT
                {
                    return Err(SessionRefusal::Busy);
                }
                owners
                    .early_cancels
                    .insert(id, now + Duration::from_secs(FLASH_PENDING_CANCEL_SECS));
            }
        }
        Ok(())
    }

    pub(crate) fn register(
        self: &Arc<Self>,
        id: Option<String>,
    ) -> Result<FlashRegistration, SessionRefusal> {
        validate_id(&id)?;
        let mut owners = self.owners();
        if owners.entries.len() >= FLASH_OPERATION_LIMIT
            || owners.entries.contains_key(&id)
            || (id.is_some()
                && owners
                    .completed
                    .as_ref()
                    .is_some_and(|(owner, _)| owner == &id))
        {
            return Err(SessionRefusal::Busy);
        }
        owners.prune_cancels(Instant::now());
        if id
            .as_ref()
            .is_some_and(|id| owners.early_cancels.contains_key(id))
        {
            return Err(SessionRefusal::Cancelled);
        }
        let state = Arc::new(FlashState::new());
        state.is_waiting.store(true, Ordering::SeqCst);
        owners.entries.insert(id.clone(), state.clone());
        Ok(FlashRegistration {
            id,
            state,
            sessions: self.clone(),
        })
    }
}

fn validate_id(id: &Option<String>) -> Result<(), SessionRefusal> {
    if id.as_ref().is_some_and(|id| {
        id.is_empty()
            || id.len() > FLASH_OPERATION_ID_MAX_LEN
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    }) {
        Err(SessionRefusal::InvalidId)
    } else {
        Ok(())
    }
}

pub(crate) struct FlashRegistration {
    id: Option<String>,
    state: Arc<FlashState>,
    sessions: Arc<FlashSessions>,
}

impl FlashRegistration {
    pub(crate) async fn acquire(self) -> Result<FlashSession, SessionRefusal> {
        self.acquire_within(Duration::from_secs(BUSY_WAIT_SECS))
            .await
    }

    async fn acquire_within(self, wait: Duration) -> Result<FlashSession, SessionRefusal> {
        let deadline = Instant::now() + wait;
        loop {
            if self.state.is_cancelled.load(Ordering::SeqCst) {
                return Err(SessionRefusal::Cancelled);
            }
            if let Ok(slot) = self.sessions.slot.clone().try_lock_owned() {
                self.sessions.owners().completed = None;
                self.state.is_waiting.store(false, Ordering::SeqCst);
                return Ok(FlashSession {
                    registration: self,
                    _slot: slot,
                });
            }
            if Instant::now() >= deadline {
                return Err(SessionRefusal::Busy);
            }
            tokio::time::sleep(Duration::from_millis(BUSY_POLL_MS)).await;
        }
    }
}

impl Drop for FlashRegistration {
    fn drop(&mut self) {
        let mut owners = self.sessions.owners();
        owners.entries.remove(&self.id);
        if !self.state.is_waiting.load(Ordering::SeqCst) {
            owners.completed = Some((self.id.take(), self.state.clone()));
        }
    }
}

pub(crate) struct FlashSession {
    registration: FlashRegistration,
    _slot: OwnedMutexGuard<()>,
}

impl FlashSession {
    pub(crate) fn state(&self) -> Arc<FlashState> {
        self.registration.state.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(id: &str) -> Option<String> {
        Some(id.to_owned())
    }

    #[tokio::test]
    async fn early_cancel_is_scoped_before_registration() {
        let sessions = Arc::new(FlashSessions::default());
        sessions.cancel(id("early")).unwrap();
        assert!(matches!(
            sessions.register(id("early")),
            Err(SessionRefusal::Cancelled)
        ));
        assert!(sessions.progress(&id("early")).is_none());
        let old = sessions.register(None).unwrap().acquire().await.unwrap();
        assert!(old.state().ensure_not_cancelled().is_ok());
        drop(old);
        let new = sessions
            .register(id("new"))
            .unwrap()
            .acquire()
            .await
            .unwrap();
        assert!(new.state().ensure_not_cancelled().is_ok());
    }

    #[tokio::test]
    async fn queued_and_active_owners_do_not_share_progress_or_cancel() {
        let sessions = Arc::new(FlashSessions::default());
        let active = sessions
            .register(id("active"))
            .unwrap()
            .acquire()
            .await
            .unwrap();
        let waiting = sessions.register(id("waiting")).unwrap();
        active.state().written_bytes.store(42, Ordering::SeqCst);
        let progress = sessions.progress(&id("waiting")).unwrap();
        assert!(progress.is_waiting.load(Ordering::SeqCst));
        assert_eq!(progress.written_bytes.load(Ordering::SeqCst), 0);
        assert!(sessions.progress(&None).is_none());
        assert!(matches!(
            sessions.register(id("active")),
            Err(SessionRefusal::Busy)
        ));
        sessions.cancel(None).unwrap();
        sessions.cancel(id("waiting")).unwrap();
        assert!(matches!(
            waiting.acquire().await,
            Err(SessionRefusal::Cancelled)
        ));
        assert!(active.state().ensure_not_cancelled().is_ok());
    }

    #[tokio::test]
    async fn terminal_snapshot_is_readable_but_cannot_be_cancelled_or_cross_operations() {
        let sessions = Arc::new(FlashSessions::default());
        let old = sessions
            .register(id("old"))
            .unwrap()
            .acquire()
            .await
            .unwrap();
        let old_state = old.state();
        drop(old);
        assert!(Arc::ptr_eq(
            &sessions.progress(&id("old")).unwrap(),
            &old_state
        ));
        sessions.cancel(id("old")).unwrap();
        assert!(old_state.ensure_not_cancelled().is_ok());
        let new = sessions
            .register(id("new"))
            .unwrap()
            .acquire()
            .await
            .unwrap();
        assert!(sessions.progress(&id("old")).is_none());
        sessions.cancel(id("old")).unwrap();
        assert!(new.state().ensure_not_cancelled().is_ok());
    }

    #[tokio::test]
    async fn refuses_pending_owner_until_previous_session_releases() {
        let sessions = Arc::new(FlashSessions::default());
        let _old = sessions
            .register(id("old"))
            .unwrap()
            .acquire()
            .await
            .unwrap();
        let next = sessions.register(id("next")).unwrap();
        assert!(matches!(
            next.acquire_within(Duration::ZERO).await,
            Err(SessionRefusal::Busy)
        ));
        assert!(sessions.progress(&id("next")).is_none());
    }

    #[test]
    fn pending_cancel_tombstones_are_bounded_and_pruned_without_evicting_valid_ones() {
        let sessions = Arc::new(FlashSessions::default());
        for i in 0..FLASH_PENDING_CANCEL_LIMIT {
            sessions.cancel(id(&i.to_string())).unwrap();
        }
        assert_eq!(sessions.cancel(id("overflow")), Err(SessionRefusal::Busy));
        assert!(matches!(
            sessions.register(id("0")),
            Err(SessionRefusal::Cancelled)
        ));
        sessions
            .owners()
            .early_cancels
            .insert("0".into(), Instant::now());
        assert!(sessions.cancel(id("overflow")).is_ok());
        assert_eq!(
            sessions.owners().early_cancels.len(),
            FLASH_PENDING_CANCEL_LIMIT
        );
    }
}
