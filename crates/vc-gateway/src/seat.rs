//! Where an application keeps its [`Gateway`], so that the command log is
//! written while the window is not drawn (D227).
//!
//! A window that cannot be seen is not drawn, and with a locked screen the
//! thread that draws can stand still for hours. The application therefore
//! has the gateway only for as long as a frame takes ([`Seat::take_back`],
//! [`Seat::leave`]). A thread polls a gateway that has been left for
//! [`AWAY`], which writes what the ring drain (D114) has kept. A
//! [`Closer`] can end the log from another thread, for a program told to
//! stop whose window does not answer.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use vc_api::Snapshot;

use crate::Gateway;

/// How long the gateway is left before it is polled for the window, and
/// how often from then on.
pub const AWAY: Duration = Duration::from_millis(250);

enum Place {
    /// With the application, or with what is ending it.
    Taken,
    /// Between two frames, since this time.
    Left(Box<Gateway>, Instant),
    /// Shut down, or gone with the application.
    Ended,
}

struct Shared {
    place: Mutex<Place>,
    /// Told when the gateway is wanted elsewhere: left or ended.
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Place> {
        // A place is replaced whole; one left by a panic is still one.
        self.place.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, place: Place) {
        *self.lock() = place;
        self.changed.notify_all();
    }

    /// The gateway, if it has been left.
    fn take(&self) -> Option<Box<Gateway>> {
        let mut place = self.lock();
        match std::mem::replace(&mut *place, Place::Taken) {
            Place::Left(gateway, _) => Some(gateway),
            other => {
                *place = other;
                None
            }
        }
    }

    /// Poll the gateway whenever it has been left for [`AWAY`].
    fn attend(&self) {
        let mut place = self.lock();
        loop {
            match &mut *place {
                Place::Ended => return,
                Place::Left(gateway, since) if since.elapsed() >= AWAY => gateway.poll(),
                _ => {}
            }
            // Not told of each frame: `changed` is for a `Closer`. Being
            // woken by it does no harm.
            place = self
                .changed
                .wait_timeout(place, AWAY)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// An application's gateway. It is used as the [`Gateway`] itself while it
/// is here: from the start, and from [`Seat::take_back`] to
/// [`Seat::leave`].
pub struct Seat {
    here: Option<Box<Gateway>>,
    shared: Arc<Shared>,
}

impl Seat {
    /// `gateway`, here until it is first left. If the thread that attends
    /// to it cannot be started, the log waits for the window as before.
    pub fn new(gateway: Gateway) -> Self {
        let shared = Arc::new(Shared {
            place: Mutex::new(Place::Taken),
            changed: Condvar::new(),
        });
        let attended = Arc::clone(&shared);
        let _ = std::thread::Builder::new()
            .name("vc-gateway-seat".into())
            .spawn(move || attended.attend());
        Seat {
            here: Some(Box::new(gateway)),
            shared,
        }
    }

    /// Have the gateway here for a frame. Waits for a poll of it to end,
    /// no longer. `false` if a [`Closer`] has it: the program is ending,
    /// and the gateway must not be used again.
    #[must_use]
    pub fn take_back(&mut self) -> bool {
        if self.here.is_none() {
            self.here = self.shared.take();
        }
        self.here.is_some()
    }

    /// The frame is done: leave the gateway to be attended to.
    pub fn leave(&mut self) {
        if let Some(gateway) = self.here.take() {
            self.shared.set(Place::Left(gateway, Instant::now()));
        }
    }

    /// The application is closing: [`Gateway::shutdown`]. Returns the last
    /// snapshot, or `None` if a [`Closer`] has done it or is doing it.
    pub fn end(&mut self) -> Option<Snapshot> {
        if !self.take_back() {
            return None;
        }
        let mut gateway = self.here.take()?;
        gateway.shutdown();
        self.shared.set(Place::Ended);
        Some(gateway.snapshot().clone())
    }

    /// What can end the log without the application.
    pub fn closer(&self) -> Closer {
        Closer(Arc::clone(&self.shared))
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        // Unless a `Closer` has it, which then says when it has ended.
        if self.take_back() {
            self.here = None;
            self.shared.set(Place::Ended);
        }
    }
}

const NOT_HERE: &str = "the gateway is used between take_back and leave";

impl Deref for Seat {
    type Target = Gateway;

    fn deref(&self) -> &Gateway {
        self.here.as_deref().expect(NOT_HERE)
    }
}

impl DerefMut for Seat {
    fn deref_mut(&mut self) -> &mut Gateway {
        self.here.as_deref_mut().expect(NOT_HERE)
    }
}

/// How [`Closer::close`] went.
#[derive(Debug)]
pub enum Closed {
    /// The log is ended and on the disk. The last snapshot.
    Now(Box<Snapshot>),
    /// The application had ended it itself.
    Before,
    /// Not in the time given: the application is in the middle of a
    /// frame, or the disk does not answer.
    No,
}

/// Ends the gateway of a [`Seat`] from another thread.
#[derive(Clone)]
pub struct Closer(Arc<Shared>);

impl Closer {
    /// [`Gateway::shutdown`], once the application has left the gateway,
    /// within `timeout`. The application does not get it back.
    pub fn close(&self, timeout: Duration) -> Closed {
        let give_up = Instant::now() + timeout;
        let left = || give_up.saturating_duration_since(Instant::now());
        let (place, _) = self
            .0
            .changed
            .wait_timeout_while(self.0.lock(), timeout, |p| matches!(p, Place::Taken))
            .unwrap_or_else(PoisonError::into_inner);
        let ended = matches!(*place, Place::Ended);
        drop(place);
        if ended {
            return Closed::Before;
        }
        let Some(mut gateway) = self.0.take() else {
            return Closed::No;
        };
        // On a thread of its own: a disk that hangs must not keep the
        // program from ending.
        let (tx, rx) = std::sync::mpsc::channel();
        let shared = Arc::clone(&self.0);
        let ending = std::thread::Builder::new()
            .name("vc-gateway-close".into())
            .spawn(move || {
                gateway.shutdown();
                shared.set(Place::Ended);
                let _ = tx.send(Box::new(gateway.snapshot().clone()));
            });
        match ending.ok().and_then(|_| rx.recv_timeout(left()).ok()) {
            Some(snapshot) => Closed::Now(snapshot),
            None => Closed::No,
        }
    }
}
