use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use vc_api::local::CoreEnd;
use vc_io::IoBackend;

use crate::{CyclicTask, StatsAccumulator};

/// How the cyclic thread runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunnerConfig {
    /// Cycle period. 10 ms in Goal 1 (decision D8).
    pub period: Duration,
    /// Cycles run with all outputs forced off before the thread exits, so
    /// the all-off frame reaches the terminals.
    pub shutdown_cycles: u32,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            period: Duration::from_millis(10),
            shutdown_cycles: 3,
        }
    }
}

/// Owns the cyclic thread. Dropping it stops the thread the same way as
/// [`RunnerHandle::stop`], so outputs go off on every normal exit path.
pub struct RunnerHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RunnerHandle {
    /// Ask the thread to stop, wait for its shutdown cycles, and join it.
    /// Returns `Err` if the cyclic thread panicked.
    pub fn stop(mut self) -> thread::Result<()> {
        self.stop_and_join()
    }

    /// The cyclic thread has exited (normally or by panic).
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn stop_and_join(&mut self) -> thread::Result<()> {
        self.stop.store(true, Ordering::Release);
        match self.thread.take() {
            Some(thread) => thread.join(),
            None => Ok(()),
        }
    }
}

impl Drop for RunnerHandle {
    fn drop(&mut self) {
        // A panic in the cyclic thread has already been contained there and
        // its outputs written off by `CyclicTask`'s drop.
        let _ = self.stop_and_join();
    }
}

/// Start the cyclic task on its own thread.
pub fn spawn<B>(backend: B, link: CoreEnd, config: RunnerConfig) -> std::io::Result<RunnerHandle>
where
    B: IoBackend + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    let thread = thread::Builder::new().name("vc-cyclic".into()).spawn({
        let stop = Arc::clone(&stop);
        move || run(CyclicTask::new(backend), link, config, &stop)
    })?;
    Ok(RunnerHandle {
        stop,
        thread: Some(thread),
    })
}

/// The cyclic loop. Nothing here allocates or blocks other than the sleep.
fn run<B: IoBackend>(
    mut task: CyclicTask<B>,
    mut link: CoreEnd,
    config: RunnerConfig,
    stop: &AtomicBool,
) {
    let period = config.period;
    let epoch = Instant::now();
    let ns = |t: Instant| u64::try_from(t.duration_since(epoch).as_nanos()).unwrap_or(u64::MAX);
    let mut stats = StatsAccumulator::new(u64::try_from(period.as_nanos()).unwrap_or(u64::MAX));
    let mut deadline = epoch;
    let mut shutdown_left = None;

    loop {
        sleep_until(deadline);
        stats.record_wake(ns(Instant::now()), ns(deadline));

        if shutdown_left.is_none() && stop.load(Ordering::Acquire) {
            shutdown_left = Some(config.shutdown_cycles);
        }
        let snapshot = match shutdown_left {
            None => task.step(std::iter::from_fn(|| link.try_recv()), stats.current()),
            Some(0) => break,
            Some(ref mut n) => {
                *n -= 1;
                task.shutdown_step(stats.current())
            }
        };
        link.publish(snapshot);

        // Next deadline on the fixed grid; skip and count any missed ones.
        deadline += period;
        let now = Instant::now();
        if deadline <= now {
            let behind = now.duration_since(deadline).as_nanos() / period.as_nanos().max(1) + 1;
            let missed = u32::try_from(behind).unwrap_or(u32::MAX);
            deadline += period * missed;
            stats.record_overruns(u64::from(missed));
        }
    }
}

fn sleep_until(deadline: Instant) {
    if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
        thread::sleep(wait);
    }
}

#[cfg(test)]
mod tests {
    use vc_api::{Command, OutputMode, Snapshot, local};
    use vc_io::{SimBackend, SimConfig};

    use super::*;

    fn wait_for(client: &mut local::ClientEnd, what: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let give_up = Instant::now() + Duration::from_secs(5);
        loop {
            let s = client.latest();
            if what(&s) {
                return s;
            }
            assert!(Instant::now() < give_up, "timed out; last snapshot {s:?}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn runs_commands_and_shuts_outputs_off() {
        let (mut client, core) = local::link(16);
        let sim = SimBackend::new(SimConfig {
            loopback: true,
            ..SimConfig::default()
        });
        let config = RunnerConfig {
            period: Duration::from_millis(1),
            shutdown_cycles: 2,
        };
        let runner = spawn(sim, core, config).unwrap();

        client
            .send(Command::SetOutputMode {
                channel: 2,
                mode: OutputMode::Manual { on: true },
            })
            .unwrap();
        let s = wait_for(&mut client, |s| s.inputs == 0b100);
        assert_eq!(s.outputs, 0b100);
        assert_eq!(s.timing.nominal_period_ns, 1_000_000);
        assert!(s.bus.is_operational());

        let before_stop = client.latest().cycle;
        runner.stop().unwrap();
        let last = client.latest();
        assert_eq!(last.outputs, 0);
        assert_eq!(last.modes, [OutputMode::Manual { on: false }; 8]);
        assert!(last.cycle >= before_stop + 2);
    }

    #[test]
    fn dropping_the_handle_stops_the_thread() {
        let (mut client, core) = local::link(4);
        let runner = spawn(
            SimBackend::new(SimConfig::default()),
            core,
            RunnerConfig {
                period: Duration::from_millis(1),
                shutdown_cycles: 1,
            },
        )
        .unwrap();
        client
            .send(Command::SetOutputMode {
                channel: 0,
                mode: OutputMode::Manual { on: true },
            })
            .unwrap();
        wait_for(&mut client, |s| s.outputs == 1);
        drop(runner);
        assert_eq!(client.latest().outputs, 0);
    }
}
