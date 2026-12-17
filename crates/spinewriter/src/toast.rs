//! Toast messages: short notices that show over the window and go away by
//! themselves. The queue is plain data with the time passed in, so it can be
//! tested without a window. The view draws it and re-renders when the next
//! toast expires.

use std::time::{Duration, Instant};

use gpui::SharedString;

/// How many toasts show at once. The oldest is dropped to make room.
pub const MAX_SHOWN: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Success,
    Warning,
    Error,
}

impl Level {
    /// How long a toast of this level stays up. Errors stay longest.
    pub fn lifetime(self) -> Duration {
        match self {
            Level::Success => Duration::from_secs(3),
            Level::Warning => Duration::from_secs(5),
            Level::Error => Duration::from_secs(8),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub level: Level,
    pub text: SharedString,
    pub expires: Instant,
}

#[derive(Default)]
pub struct ToastQueue {
    toasts: Vec<Toast>,
    next_id: u64,
}

impl ToastQueue {
    /// Shows `text` at `now`. A toast with the same text already showing is
    /// restarted instead of repeated. Returns the id of the toast.
    pub fn push(&mut self, level: Level, text: impl Into<SharedString>, now: Instant) -> u64 {
        let text = text.into();
        let expires = now + level.lifetime();
        if let Some(existing) = self.toasts.iter_mut().find(|t| t.text == text) {
            existing.level = level;
            existing.expires = expires;
            return existing.id;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.toasts.push(Toast { id, level, text, expires });
        while self.toasts.len() > MAX_SHOWN {
            self.toasts.remove(0);
        }
        id
    }

    /// Removes the toast with `id`, if it is still showing.
    pub fn dismiss(&mut self, id: u64) {
        self.toasts.retain(|t| t.id != id);
    }

    /// Removes the toasts whose time is up at `now`. Returns true if any were removed.
    pub fn prune(&mut self, now: Instant) -> bool {
        let before = self.toasts.len();
        self.toasts.retain(|t| t.expires > now);
        self.toasts.len() != before
    }

    /// When the first toast expires, so the view knows when to redraw.
    pub fn next_expiry(&self) -> Option<Instant> {
        self.toasts.iter().map(|t| t.expires).min()
    }

    /// The toasts showing, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &Toast> {
        self.toasts.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_toast_gets_its_own_id_in_order() {
        let t0 = Instant::now();
        let mut q = ToastQueue::default();
        let a = q.push(Level::Success, "one", t0);
        let b = q.push(Level::Error, "two", t0);
        assert_ne!(a, b);
        let texts: Vec<&str> = q.iter().map(|t| t.text.as_ref()).collect();
        assert_eq!(texts, ["one", "two"]);
    }

    #[test]
    fn the_same_text_restarts_instead_of_repeating() {
        let t0 = Instant::now();
        let mut q = ToastQueue::default();
        let first = q.push(Level::Success, "Saved", t0);
        let again = q.push(Level::Success, "Saved", t0 + Duration::from_secs(2));
        assert_eq!(first, again);
        assert_eq!(q.iter().count(), 1);
        // Restarted at 2 s, so it is still up at 4 s (its lifetime is 3 s).
        assert!(!q.prune(t0 + Duration::from_secs(4)));
        assert_eq!(q.iter().count(), 1);
    }

    #[test]
    fn only_the_newest_few_show() {
        let t0 = Instant::now();
        let mut q = ToastQueue::default();
        for i in 0..MAX_SHOWN + 1 {
            q.push(Level::Success, format!("toast {i}"), t0);
        }
        assert_eq!(q.iter().count(), MAX_SHOWN);
        assert_eq!(q.iter().next().map(|t| t.text.to_string()), Some("toast 1".to_string()));
    }

    #[test]
    fn prune_removes_only_the_expired() {
        let t0 = Instant::now();
        let mut q = ToastQueue::default();
        q.push(Level::Success, "quick", t0); // up to 3 s
        q.push(Level::Error, "long", t0); // up to 8 s
        assert!(q.prune(t0 + Duration::from_secs(4)));
        let left: Vec<&str> = q.iter().map(|t| t.text.as_ref()).collect();
        assert_eq!(left, ["long"]);
        assert!(!q.prune(t0 + Duration::from_secs(4)));
    }

    #[test]
    fn next_expiry_is_the_soonest() {
        let t0 = Instant::now();
        let mut q = ToastQueue::default();
        assert_eq!(q.next_expiry(), None);
        q.push(Level::Error, "long", t0);
        q.push(Level::Warning, "middle", t0);
        assert_eq!(q.next_expiry(), Some(t0 + Duration::from_secs(5)));
    }

    #[test]
    fn dismiss_removes_by_id() {
        let t0 = Instant::now();
        let mut q = ToastQueue::default();
        let keep = q.push(Level::Success, "keep", t0);
        let gone = q.push(Level::Success, "gone", t0);
        q.dismiss(gone);
        let ids: Vec<u64> = q.iter().map(|t| t.id).collect();
        assert_eq!(ids, [keep]);
        // Dismissing something already gone does nothing.
        q.dismiss(gone);
        assert_eq!(q.iter().count(), 1);
    }
}
