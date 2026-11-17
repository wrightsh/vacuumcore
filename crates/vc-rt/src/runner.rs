use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use vc_api::CycleStats;
use vc_api::local::CoreEnd;
use vc_config::ResolvedBus;
use vc_io::IoBackend;

use crate::{CyclicTask, StatsAccumulator};

/// How the cyclic thread runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunnerConfig {
    /// Cycle period. 10 ms unless the bus file says otherwise (decision
    /// D8).
    pub period: Duration,
    /// Cycles run with all outputs forced to their safe values before the
    /// thread exits, so that frame reaches the terminals.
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

impl RunnerConfig {
    /// The default configuration at the cycle time of `bus`.
    pub fn for_bus(bus: &ResolvedBus) -> Self {
        Self {
            period: Duration::from_millis(u64::from(bus.cycle_ms)),
            ..Self::default()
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

/// Start the cyclic task for `bus` on its own thread. `backend` and `link`
/// must have been built for the same bus. The period comes from `config`;
/// use [`RunnerConfig::for_bus`] to take it from the bus file.
pub fn spawn<B>(
    backend: B,
    bus: &ResolvedBus,
    mut link: CoreEnd,
    config: RunnerConfig,
) -> std::io::Result<RunnerHandle>
where
    B: IoBackend + Send + 'static,
{
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    // Everything the loop needs is allocated here, before the thread
    // starts.
    let mut task = CyclicTask::new(backend, bus, cycle_rate_hz);
    spawn_loop(config, move |shutdown, timing| {
        link.exchange(|commands, snapshot| {
            if shutdown {
                task.shutdown_step(timing, snapshot);
            } else {
                task.step(commands, timing, snapshot);
            }
        });
    })
}

/// Run `cycle` on a new thread once per period until the handle is stopped
/// or dropped, then `shutdown_cycles` more times with its first argument
/// true. `cycle` is dropped on that thread when the loop ends, including
/// by panic.
pub(crate) fn spawn_loop(
    config: RunnerConfig,
    mut cycle: impl FnMut(bool, CycleStats) + Send + 'static,
) -> std::io::Result<RunnerHandle> {
    let stop = Arc::new(AtomicBool::new(false));
    let thread = thread::Builder::new().name("vc-cyclic".into()).spawn({
        let stop = Arc::clone(&stop);
        move || run(config, &stop, &mut cycle)
    })?;
    Ok(RunnerHandle {
        stop,
        thread: Some(thread),
    })
}

/// The cyclic loop. Nothing here allocates or blocks other than the sleep.
fn run(config: RunnerConfig, stop: &AtomicBool, cycle: &mut impl FnMut(bool, CycleStats)) {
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
        match shutdown_left {
            None => cycle(false, stats.current()),
            Some(0) => break,
            Some(ref mut n) => {
                *n -= 1;
                cycle(true, stats.current());
            }
        }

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
    use vc_api::{Command, OutputMode, SignalId, Snapshot, local};
    use vc_config::{BENCH_CONFIG, Catalogue, resolve};
    use vc_io::{SimBackend, describe};

    use super::*;

    struct Rig {
        client: local::ClientEnd,
        runner: RunnerHandle,
    }

    fn rig(shutdown_cycles: u32) -> Rig {
        let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
        let (client, core) = local::link(describe(&bus), 16);
        let config = RunnerConfig {
            period: Duration::from_millis(1),
            shutdown_cycles,
        };
        let runner = spawn(SimBackend::new(&bus, true), &bus, core, config).unwrap();
        Rig { client, runner }
    }

    impl Rig {
        fn id(&self, name: &str) -> SignalId {
            self.client.description().signal(name).unwrap()
        }

        fn wait_for(&mut self, what: impl Fn(&Snapshot) -> bool) -> Snapshot {
            let give_up = Instant::now() + Duration::from_secs(5);
            loop {
                let s = self.client.latest();
                if what(s) {
                    return s.clone();
                }
                assert!(Instant::now() < give_up, "timed out; last snapshot {s:?}");
                thread::sleep(Duration::from_millis(1));
            }
        }
    }

    #[test]
    fn config_takes_the_period_from_the_bus() {
        let text = BENCH_CONFIG.replace("cycle_ms = 10", "cycle_ms = 4");
        let bus = resolve("bench.toml", &text, &Catalogue::builtin().unwrap()).unwrap();
        let config = RunnerConfig::for_bus(&bus);
        assert_eq!(config.period, Duration::from_millis(4));
        assert_eq!(
            config.shutdown_cycles,
            RunnerConfig::default().shutdown_cycles
        );
    }

    #[test]
    fn runs_commands_and_shuts_outputs_off() {
        let mut rig = rig(2);
        let (out, input) = (rig.id("do.ch1"), rig.id("di.ch1"));
        let (ao, ai) = (rig.id("ao.ch1.value"), rig.id("ai.ch1.value"));
        let on = OutputMode::Manual { on: true };
        rig.client
            .send(Command::SetDigital {
                signal: out,
                mode: on,
            })
            .unwrap();
        rig.client
            .send(Command::SetAnalog {
                signal: ao,
                value: 5.0,
            })
            .unwrap();

        let s = rig.wait_for(|s| s.is_on(input) && s.raw[ai.index()] != 0);
        assert!(s.is_on(out));
        assert_eq!(s.modes[out.index()], on);
        assert!((s.eng[ai.index()] - 5.0).abs() < 0.001);
        assert_eq!(s.timing.nominal_period_ns, 1_000_000);
        assert!(s.bus.is_operational());
        assert_eq!(s.rejected_commands, 0);

        let before_stop = rig.client.latest().cycle;
        rig.runner.stop().unwrap();
        let last = rig.client.latest();
        assert!(!last.is_on(out));
        assert_eq!(last.raw[ao.index()], 0);
        assert!(
            last.modes
                .iter()
                .all(|m| *m == OutputMode::Manual { on: false })
        );
        assert!(last.cycle >= before_stop + 2);
    }

    #[test]
    fn dropping_the_handle_stops_the_thread() {
        let Rig { mut client, runner } = rig(1);
        let out = client.description().signal("relay.ch2").unwrap();
        let on = OutputMode::Manual { on: true };
        client
            .send(Command::SetDigital {
                signal: out,
                mode: on,
            })
            .unwrap();
        let give_up = Instant::now() + Duration::from_secs(5);
        while !client.latest().is_on(out) {
            assert!(Instant::now() < give_up, "timed out");
            thread::sleep(Duration::from_millis(1));
        }
        drop(runner);
        assert!(!client.latest().is_on(out));
    }
}
