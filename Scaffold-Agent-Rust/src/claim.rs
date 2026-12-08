//! The run lock: one run at a time, held for exactly the run's life.

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a run is in progress.
static CLAIMED: AtomicBool = AtomicBool::new(false);

/// The run lock, held.
///
/// Taken by the first `/run` to arrive while none is in progress, by
/// an atomic swap, so two arrivals at once resolve to one winner. It
/// is released the instant it drops: the run holds it, so a run that
/// ended and a run whose caller left both free the container at once.
#[must_use = "dropping the claim releases the run lock"]
pub struct Claim(());

impl Claim {
    /// Take the lock, or learn that a run is in progress.
    pub fn take() -> Option<Self> {
        if CLAIMED.swap(true, Ordering::SeqCst) { None } else { Some(Claim(())) }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        CLAIMED.store(false, Ordering::SeqCst);
    }
}
