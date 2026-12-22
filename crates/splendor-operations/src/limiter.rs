//! Bounds concurrent geometry work, so that removing serialisation does not let a burst of
//! requests exhaust memory.

use std::sync::{Condvar, Mutex, PoisonError};

pub struct Limiter {
    free: Mutex<usize>,
    released: Condvar,
}

/// A compute slot, returned when dropped.
pub struct Slot<'a>(&'a Limiter);

impl Limiter {
    pub fn new(slots: usize) -> Self {
        Self {
            free: Mutex::new(slots.max(1)),
            released: Condvar::new(),
        }
    }

    /// Wait for a free slot.
    pub fn acquire(&self) -> Slot<'_> {
        let guard = self.free.lock().unwrap_or_else(PoisonError::into_inner);
        let mut free = self
            .released
            .wait_while(guard, |free| *free == 0)
            .unwrap_or_else(PoisonError::into_inner);
        *free -= 1;
        Slot(self)
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        self.0.released.notify_one();
    }
}
