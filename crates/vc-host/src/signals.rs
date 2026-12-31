use std::io::Write;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use vc_api::Snapshot;
use vc_gateway::{Closed, Closer};
use vc_rt::Stopper;

/// How long the cyclic thread gets to run its shutdown cycles.
const STOP_TIMEOUT: Duration = Duration::from_secs(1);

/// How long the window gets to close after a signal before the signal
/// thread ends the process itself.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(3);

/// How long the command log then gets to be ended without the window.
const LOG_TIMEOUT: Duration = Duration::from_secs(2);

/// Asks the window to close; set by the application once it has one.
type CloseRequest = Box<dyn Fn() + Send>;

#[derive(Default)]
struct State {
    /// The signal received, if any.
    signal: Option<i32>,
    /// How to ask the window to close, once the application has set it.
    close: Option<CloseRequest>,
    /// How to end the command log if the window does not (D227).
    closer: Option<Closer>,
    /// `main` has finished with the window and is exiting itself.
    finished: bool,
}

/// What [`exit_on_signal`] shares with `main`: the window's close request
/// going in, the signal received coming out.
#[derive(Clone)]
pub struct SignalExit {
    state: Arc<Mutex<State>>,
}

impl SignalExit {
    fn lock(&self) -> MutexGuard<'_, State> {
        // The lock is never held across anything that can panic, and the
        // state stays consistent if it were.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How to ask the window to close (for eframe: send
    /// `ViewportCommand::Close` and request a repaint). Called on the signal
    /// thread after the outputs are off. If a signal has already arrived, it
    /// is called now.
    pub fn on_signal_close(&self, close: impl Fn() + Send + 'static) {
        let mut state = self.lock();
        if state.signal.is_some() {
            close();
        }
        state.close = Some(Box::new(close));
    }

    /// What ends the command log when the window does not close.
    pub fn set_closer(&self, closer: Closer) {
        self.lock().closer = Some(closer);
    }

    /// Call when the window has closed, with what it returned. After a
    /// signal this exits with `128 + signal`, from this thread, with the GUI
    /// gone; otherwise it hands `result` back for `main` to return.
    pub fn finish<T>(&self, result: Result<T>) -> Result<T> {
        let mut state = self.lock();
        state.finished = true;
        match state.signal {
            Some(number) => {
                if let Err(e) = &result {
                    let _ = writeln!(std::io::stderr(), "error: {e:#}");
                }
                // The lock is held through `exit`, so the signal thread's
                // fallback cannot run `exit` at the same time.
                std::process::exit(128 + number)
            }
            None => result,
        }
    }
}

/// On SIGINT (Ctrl-C), SIGTERM, SIGHUP, or SIGQUIT: run the shutdown
/// cycles so the last frames carry safe outputs, then end the program.
/// Without this the process would die with outputs as they were, and only
/// the terminal watchdog would switch them off. SIGKILL cannot be caught;
/// that case is the watchdog's.
///
/// The program is not ended from the signal thread while the window is
/// open: `exit` there runs the C libraries' exit handlers while the GUI
/// thread is still drawing through them (X11, Mesa), which crashed or
/// panicked the GUI thread. Instead the signal thread asks the window to
/// close (see [`SignalExit::on_signal_close`]); `main` then calls
/// [`SignalExit::finish`], which exits with `128 + signal`. If the window
/// does not close within a few seconds, as when the screen is locked, or
/// none was set up, the signal thread ends the command log (see
/// [`SignalExit::set_closer`]) and exits itself.
pub fn exit_on_signal(stopper: Stopper) -> Result<SignalExit> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};

    let mut signals = signal_hook::iterator::Signals::new([SIGINT, SIGTERM, SIGHUP, SIGQUIT])
        .context("installing signal handlers")?;
    let shared = SignalExit {
        state: Arc::default(),
    };
    let exit = shared.clone();
    std::thread::Builder::new()
        .name("vc-signals".into())
        .spawn(move || {
            if let Some(number) = signals.forever().next() {
                // Outputs off first, before anything else.
                let stopped = stopper.stop_and_wait(STOP_TIMEOUT);
                let signal = signal_hook::low_level::signal_name(number).unwrap_or("signal");
                let message = if stopped {
                    format!("signal {signal}: outputs switched off, exiting")
                } else {
                    format!(
                        "signal {signal}: the cyclic thread did not stop within 1 s; exiting, \
                         the terminal watchdog switches the outputs off"
                    )
                };
                // Not `eprintln!`: it panics when stderr is closed (a pipe
                // whose reader has gone), and this thread must reach its
                // exit.
                let _ = writeln!(std::io::stderr(), "{message}");
                {
                    let mut state = exit.lock();
                    state.signal = Some(number);
                    if let Some(close) = &state.close {
                        close();
                    }
                }
                std::thread::sleep(CLOSE_TIMEOUT);
                // The window has not closed. `main` is stuck or never got
                // that far; end the program from here.
                let state = exit.lock();
                if !state.finished {
                    let _ = writeln!(
                        std::io::stderr(),
                        "signal {signal}: the window did not close within {} s; exiting",
                        CLOSE_TIMEOUT.as_secs()
                    );
                    // The lock is held, so `main` cannot exit before the
                    // log is on the disk.
                    match state.closer.as_ref().map(|c| c.close(LOG_TIMEOUT)) {
                        Some(Closed::Now(last)) => print_timing(&last),
                        Some(Closed::No) => {
                            let _ = writeln!(
                                std::io::stderr(),
                                "signal {signal}: the command log could not be ended; its last \
                                 entries may be missing"
                            );
                        }
                        Some(Closed::Before) | None => {}
                    }
                    std::process::exit(128 + number);
                }
            }
        })
        .context("starting the signal thread")?;
    Ok(shared)
}

/// Print the timing of the whole run, as an application does when it ends.
/// Not with `println!`, which panics when stdout is closed.
pub fn print_timing(last: &Snapshot) {
    let (t, cycles) = (last.timing, last.cycle);
    let _ = writeln!(
        std::io::stdout(),
        "{cycles} cycles: period min {} / mean {} / max {} µs, max latency {} µs, overruns {}",
        t.period_min_ns / 1000,
        t.period_mean_ns / 1000,
        t.period_max_ns / 1000,
        t.latency_max_ns / 1000,
        t.overruns
    );
    let _ = writeln!(std::io::stdout(), "{}", t.spread());
}
