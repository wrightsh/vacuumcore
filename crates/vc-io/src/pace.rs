//! Whether the cyclic thread runs, stands still, or takes a number of cycles
//! (Goal 22, D220). Only the simulator has one: on the real bus nothing makes
//! a [`Pace`], and the loop that runs there does not know of it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// In `left`: no end of cycles.
const RUNNING: u64 = u64::MAX;

#[derive(Debug)]
struct Shared {
    /// How many cycles are still to run, or [`RUNNING`].
    left: AtomicU64,
    /// The loop has let a deadline go by since the last cycle.
    still: AtomicBool,
}

/// The cyclic loop's end.
#[derive(Debug)]
pub struct Pace(Arc<Shared>);

/// The other end, for a person's hand.
#[derive(Debug)]
pub struct PaceHandle(Arc<Shared>);

/// A pace that runs, and its handle.
pub fn pace() -> (PaceHandle, Pace) {
    let shared = Arc::new(Shared {
        left: AtomicU64::new(RUNNING),
        still: AtomicBool::new(false),
    });
    (PaceHandle(Arc::clone(&shared)), Pace(shared))
}

impl Pace {
    /// Whether this deadline's cycle runs. Once a deadline. Allocates nothing
    /// and never waits: when the handle is moved in the same instant, the
    /// deadline goes by and the next one sees it.
    pub fn take(&mut self) -> bool {
        let left = self.0.left.load(Ordering::Acquire);
        let runs = match left {
            RUNNING => true,
            0 => false,
            n => {
                let taken = Ordering::AcqRel;
                let shared = &self.0.left;
                shared
                    .compare_exchange(n, n - 1, taken, Ordering::Relaxed)
                    .is_ok()
            }
        };
        self.0.still.store(!runs, Ordering::Release);
        runs
    }
}

impl PaceHandle {
    /// Stand still after the cycle that runs now, if any.
    pub fn pause(&self) {
        self.0.still.store(false, Ordering::Release);
        self.0.left.store(0, Ordering::Release);
    }

    pub fn resume(&self) {
        self.0.left.store(RUNNING, Ordering::Release);
    }

    /// Run `cycles` more, one at each deadline, and then stand still. Nothing
    /// happens while it runs freely. Whether it was taken.
    pub fn step(&self, cycles: u64) -> bool {
        let shared = &self.0.left;
        let mut left = shared.load(Ordering::Acquire);
        // The loop takes one off at most once a deadline, so this ends.
        while left != RUNNING {
            let more = left.saturating_add(cycles).min(RUNNING - 1);
            match shared.compare_exchange(left, more, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return true,
                Err(now) => left = now,
            }
        }
        false
    }

    /// Paused, or in a step: it will stand still by itself.
    pub fn is_paused(&self) -> bool {
        self.0.left.load(Ordering::Acquire) != RUNNING
    }

    /// The cycles of a step that are still to run.
    pub fn left(&self) -> u64 {
        match self.0.left.load(Ordering::Acquire) {
            RUNNING => 0,
            n => n,
        }
    }

    /// The loop has let a deadline go by, so the latest cycle is the last one
    /// before the pause.
    pub fn stands_still(&self) -> bool {
        self.0.still.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(pace: &mut Pace, deadlines: usize) -> usize {
        (0..deadlines).filter(|_| pace.take()).count()
    }

    #[test]
    fn it_runs_until_it_is_paused_and_a_step_is_that_many_cycles() {
        let (hand, mut pace) = pace();
        assert_eq!(runs(&mut pace, 10), 10);
        assert!(!hand.is_paused() && !hand.step(5));
        assert_eq!(runs(&mut pace, 10), 10);
        hand.pause();
        assert!(hand.is_paused() && !hand.stands_still());
        assert_eq!(runs(&mut pace, 10), 0);
        assert!(hand.stands_still());
        assert!(hand.step(3) && hand.step(1));
        assert_eq!(hand.left(), 4);
        assert_eq!(runs(&mut pace, 10), 4);
        assert!(hand.is_paused() && hand.stands_still());
        // A pause in a step ends it, and a resume too.
        hand.step(100);
        assert_eq!(runs(&mut pace, 2), 2);
        hand.pause();
        assert_eq!(runs(&mut pace, 2), 0);
        hand.step(100);
        hand.resume();
        assert_eq!((runs(&mut pace, 200), hand.left()), (200, 0));
        assert!(!hand.stands_still());
    }
}
