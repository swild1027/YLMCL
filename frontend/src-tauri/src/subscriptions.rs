//! One transport subscription per window; cancellation never cancels the job.
use std::{collections::HashMap, sync::Mutex};
use tokio::sync::watch;
use ylmcl_contract::CommandError;
#[derive(Default)]
struct Slot {
    cancelled_through: u64,
    active: Option<(u64, watch::Sender<bool>)>,
}
#[derive(Default)]
pub struct Subscriptions(Mutex<HashMap<String, Slot>>);
pub struct Guard<'a> {
    registry: &'a Subscriptions,
    window: String,
    id: u64,
}
impl Subscriptions {
    pub fn open(
        &self,
        window: &str,
        id: u64,
    ) -> Result<(watch::Receiver<bool>, Guard<'_>), CommandError> {
        let mut slots = self.0.lock().unwrap();
        let slot = slots.entry(window.into()).or_default();
        if id <= slot.cancelled_through || slot.active.as_ref().is_some_and(|(old, _)| id <= *old) {
            return Err(CommandError::invalid_argument(
                "subscription superseded or cancelled",
            ));
        }
        if let Some((old, sender)) = slot.active.take() {
            slot.cancelled_through = slot.cancelled_through.max(old);
            let _ = sender.send(true);
        }
        let (sender, receiver) = watch::channel(false);
        slot.active = Some((id, sender));
        Ok((
            receiver,
            Guard {
                registry: self,
                window: window.into(),
                id,
            },
        ))
    }
    pub fn cancel(&self, window: &str, id: u64) {
        let mut slots = self.0.lock().unwrap();
        let slot = slots.entry(window.into()).or_default();
        slot.cancelled_through = slot.cancelled_through.max(id);
        if slot
            .active
            .as_ref()
            .is_some_and(|(active, _)| *active <= id)
        {
            if let Some((_, sender)) = slot.active.take() {
                let _ = sender.send(true);
            }
        }
    }
    pub fn remove_window(&self, window: &str) {
        self.0.lock().unwrap().remove(window);
    }
}
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        let mut slots = self.registry.0.lock().unwrap();
        if let Some(slot) = slots.get_mut(&self.window) {
            if slot.active.as_ref().is_some_and(|(id, _)| *id == self.id) {
                slot.active = None;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_before_registration_cannot_leak() {
        let r = Subscriptions::default();
        r.cancel("main", 2);
        assert!(r.open("main", 2).is_err());
    }
    #[test]
    fn stale_cleanup_cannot_cancel_replacement() {
        let r = Subscriptions::default();
        let (old, guard) = r.open("main", 1).unwrap();
        let (new, _next) = r.open("main", 2).unwrap();
        assert!(*old.borrow());
        drop(guard);
        r.cancel("main", 1);
        assert!(!*new.borrow());
        r.remove_window("main");
        assert!(new.has_changed().is_err());
    }
}
