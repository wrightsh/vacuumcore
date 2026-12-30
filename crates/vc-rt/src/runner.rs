use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use vc_api::local::CoreEnd;
use vc_api::{Command, CycleStats, Request, Snapshot};
use vc_config::{ResolvedBehaviors, ResolvedBus, ResolvedDevices};
use vc_io::{IoBackend, Pace};

use crate::rt::{self, DmaLatency};
use crate::{CyclicTask, RtConfig, RtStatus, StatsAccumulator};

/// How the cyclic thread runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunnerConfig {
    /// Cycle period. 10 ms unless the bus file says otherwise (decision
    /// D8).
    pub period: Duration,
    /// Cycles run with all outputs forced to their safe values before the
    /// thread exits, so that frame reaches the terminals.
    pub shutdown_cycles: u32,
    /// Real-time settings for the cyclic thread. None by default.
    pub rt: RtConfig,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            period: Duration::from_millis(10),
            shutdown_cycles: 3,
            rt: RtConfig::default(),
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

/// Stops the cyclic thread from anywhere, for example a signal handler
/// thread, without owning the [`RunnerHandle`]. Cloned from
/// [`RunnerHandle::stopper`].
#[derive(Clone, Debug)]
pub struct Stopper {
    stop: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
}

impl Stopper {
    /// Ask the thread to run its shutdown cycles and exit, then wait up to
    /// `timeout` for it to finish. Returns whether it finished: its last
    /// frames have been sent with every output at its safe value.
    pub fn stop_and_wait(&self, timeout: Duration) -> bool {
        self.stop.store(true, Ordering::Release);
        let give_up = Instant::now() + timeout;
        while !self.finished.load(Ordering::Acquire) {
            if Instant::now() >= give_up {
                return false;
            }
            thread::sleep(Duration::from_millis(1));
        }
        true
    }
}

/// Sets the flag when dropped, including during a panic unwind.
struct SetOnDrop(Arc<AtomicBool>);

impl Drop for SetOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Owns the cyclic thread. Dropping it stops the thread the same way as
/// [`RunnerHandle::stop`], so outputs go off on every normal exit path.
pub struct RunnerHandle {
    stop: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    rt: RtStatus,
    /// Held for as long as the cyclic thread may run.
    _dma_latency: Option<DmaLatency>,
}

impl RunnerHandle {
    /// Ask the thread to stop, wait for its shutdown cycles, and join it.
    /// Returns `Err` if the cyclic thread panicked.
    pub fn stop(mut self) -> thread::Result<()> {
        self.stop_and_join()
    }

    /// A handle that can stop the thread from elsewhere.
    pub fn stopper(&self) -> Stopper {
        Stopper {
            stop: Arc::clone(&self.stop),
            finished: Arc::clone(&self.finished),
        }
    }

    /// The real-time settings in effect for the cyclic thread.
    pub fn rt_status(&self) -> &RtStatus {
        &self.rt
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
///
/// Real-time settings in `config.rt` are applied before the first cycle.
/// If memory locking, the scheduling class, or the CPU affinity cannot be
/// set, nothing runs and the error says which and why. Not getting
/// `/dev/cpu_dma_latency` is reported in [`RunnerHandle::rt_status`].
pub fn spawn<B>(
    backend: B,
    bus: &ResolvedBus,
    link: CoreEnd,
    config: RunnerConfig,
) -> std::io::Result<RunnerHandle>
where
    B: IoBackend + Send + 'static,
{
    spawn_with_devices(backend, bus, &ResolvedDevices::default(), link, config)
}

/// [`spawn`], with `devices` stepped every cycle. `link` must have been
/// made from a description that includes the same devices.
pub fn spawn_with_devices<B>(
    backend: B,
    bus: &ResolvedBus,
    devices: &ResolvedDevices,
    link: CoreEnd,
    config: RunnerConfig,
) -> std::io::Result<RunnerHandle>
where
    B: IoBackend + Send + 'static,
{
    let none = ResolvedBehaviors::default();
    spawn_with_behaviors(backend, bus, devices, &none, link, config)
}

/// [`spawn_with_devices`], with the systems of `behaviors` able to run
/// their behaviors (Goal 7). `link` must have been made from a description
/// that includes the same owners ([`vc_io::describe_tool`]).
pub fn spawn_with_behaviors<B>(
    backend: B,
    bus: &ResolvedBus,
    devices: &ResolvedDevices,
    behaviors: &ResolvedBehaviors,
    link: CoreEnd,
    config: RunnerConfig,
) -> std::io::Result<RunnerHandle>
where
    B: IoBackend + Send + 'static,
{
    spawn_paced(backend, bus, devices, behaviors, link, config, None)
}

/// [`spawn_with_behaviors`], and with a `pace` in the loop that can stand
/// still between two cycles. Only the simulator gives one (D220): without it
/// the loop is the one of the real bus.
pub fn spawn_paced<B>(
    backend: B,
    bus: &ResolvedBus,
    devices: &ResolvedDevices,
    behaviors: &ResolvedBehaviors,
    link: CoreEnd,
    config: RunnerConfig,
    pace: Option<Pace>,
) -> std::io::Result<RunnerHandle>
where
    B: IoBackend + Send + 'static,
{
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    // Everything the loop needs is allocated here, before the thread starts.
    let task = CyclicTask::with_behaviors(backend, bus, devices, behaviors, cycle_rate_hz);
    start(task, link, config, pace, |_| None)
}

/// What a task that has run already goes on with ([`spawn_opened`]).
#[derive(Clone, Debug)]
pub struct Opening {
    /// Its last cycle's snapshot: the client has it before the next one runs.
    pub now: Snapshot,
    /// Commands that are given in a cycle to come, by its number, after the
    /// client's own of that cycle. Their outcomes are request 0's.
    pub commands: Vec<(u64, Command)>,
}

/// Go on with `task` on a thread of its own, from where it is: for a trial
/// that is replayed on the simulator (Goal 23, D226). `link` is as
/// [`spawn_paced`] has it.
pub fn spawn_opened<B>(
    task: CyclicTask<B>,
    mut link: CoreEnd,
    config: RunnerConfig,
    pace: Pace,
    opening: Opening,
) -> std::io::Result<RunnerHandle>
where
    B: IoBackend + Send + 'static,
{
    link.exchange(|_, snapshot, _| snapshot.clone_from(&opening.now));
    let commands = opening.commands;
    start(task, link, config, Some(pace), move |cycle| {
        let mut all = commands.iter();
        all.find(|(at, _)| *at == cycle).map(|(_, c)| *c)
    })
}

/// Run `task` on its thread. `given` is asked for a command in every cycle, by
/// its number; without an opening there is none, and nothing is asked.
fn start<B>(
    mut task: CyclicTask<B>,
    mut link: CoreEnd,
    config: RunnerConfig,
    pace: Option<Pace>,
    given: impl Fn(u64) -> Option<Command> + Send + 'static,
) -> std::io::Result<RunnerHandle>
where
    B: IoBackend + Send + 'static,
{
    // The task is dropped on the cyclic thread when the loop ends, including
    // by panic.
    if let Some(events) = link.take_events() {
        task.set_events(events);
    }
    if let Some(rows) = link.take_rows() {
        task.set_rows(rows);
    }
    let cycle = move |shutdown: bool, timing: CycleStats| {
        // A saved behavior is swapped in between two cycles (D79).
        if !shutdown {
            link.loads(|load| task.load(load));
        }
        link.exchange(|requests, snapshot, mut outcomes| {
            if shutdown {
                task.shutdown_step(timing, snapshot);
            } else {
                let given = given(task.next_cycle()).map(Request::from);
                task.step(requests.chain(given), timing, snapshot, &mut outcomes);
            }
        });
    };

    // Process-wide settings first, from this thread.
    let mut status = RtStatus::default();
    let dma_latency = match config.rt.cpu_dma_latency.then(DmaLatency::request) {
        None => None,
        Some(Ok(held)) => {
            status.cpu_dma_latency = true;
            Some(held)
        }
        Some(Err(e)) => {
            status
                .warnings
                .push(format!("could not hold /dev/cpu_dma_latency at 0: {e}"));
            None
        }
    };
    if config.rt.lock_memory {
        rt::lock_memory()?;
        status.memory_locked = true;
    }

    let stop = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
    let thread = thread::Builder::new().name("vc-cyclic".into()).spawn({
        let stop = Arc::clone(&stop);
        let finished = SetOnDrop(Arc::clone(&finished));
        move || {
            // Locals drop in reverse order: the task inside `cycle` writes
            // its safe outputs before `finished` is set.
            let _finished = finished;
            let mut cycle = cycle;
            // Per-thread settings, then report before the loop starts.
            let entered = rt::enter(&config.rt);
            let ok = entered.is_ok();
            let _ = entered_tx.send(entered);
            if ok {
                match pace {
                    None => run(config, &stop, &mut cycle),
                    Some(pace) => run_paced(config, &stop, pace, &mut Monotonic, &mut cycle),
                }
            }
        }
    })?;
    match entered_rx.recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            let _ = thread.join();
            return Err(e);
        }
        Err(_) => {
            let _ = thread.join();
            return Err(std::io::Error::other(
                "the cyclic thread died while starting",
            ));
        }
    }
    status.priority = config.rt.priority;
    status.cpu = config.rt.cpu;
    Ok(RunnerHandle {
        stop,
        finished,
        thread: Some(thread),
        rt: status,
        _dma_latency: dma_latency,
    })
}

/// The cyclic loop: `cycle` once per period until `stop` is set, then
/// `shutdown_cycles` more times with its first argument true. Nothing here
/// allocates or blocks other than the sleep.
fn run(config: RunnerConfig, stop: &AtomicBool, cycle: &mut impl FnMut(bool, CycleStats)) {
    let period_ns = u64::try_from(config.period.as_nanos())
        .unwrap_or(u64::MAX)
        .max(1);
    let mut stats = StatsAccumulator::new(period_ns);
    // Deadlines sit on a fixed grid of absolute times, so a late wake-up
    // does not push the following cycles back.
    let mut deadline = rt::now_ns();
    let mut shutdown_left = None;

    loop {
        rt::sleep_until(deadline);
        stats.record_wake(rt::now_ns(), deadline);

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

        // Next deadline on the grid; skip and count any missed ones.
        deadline = deadline.saturating_add(period_ns);
        let now = rt::now_ns();
        stats.record_work(now);
        if deadline <= now {
            let missed = (now - deadline) / period_ns + 1;
            deadline = deadline.saturating_add(period_ns.saturating_mul(missed));
            stats.record_overruns(missed);
        }
    }
}

/// The time [`run_paced`] goes by, so that a test can say how late it wakes.
trait Clock {
    fn now_ns(&self) -> u64;
    fn sleep_until(&mut self, deadline_ns: u64);
}

/// The clock of [`run`].
struct Monotonic;

impl Clock for Monotonic {
    fn now_ns(&self) -> u64 {
        rt::now_ns()
    }

    fn sleep_until(&mut self, deadline_ns: u64) {
        rt::sleep_until(deadline_ns);
    }
}

/// [`run`] for the simulator, whose deadlines `pace` can let go by with no
/// cycle. One that goes by is on the same grid, is no overrun, and is in no
/// statistic. A stop is seen at every deadline, paused or not.
fn run_paced(
    config: RunnerConfig,
    stop: &AtomicBool,
    mut pace: Pace,
    clock: &mut impl Clock,
    cycle: &mut impl FnMut(bool, CycleStats),
) {
    let period_ns = u64::try_from(config.period.as_nanos())
        .unwrap_or(u64::MAX)
        .max(1);
    let mut stats = StatsAccumulator::new(period_ns);
    let mut deadline = clock.now_ns();
    let mut shutdown_left = None;

    loop {
        clock.sleep_until(deadline);
        let woke = clock.now_ns();
        if shutdown_left.is_none() && stop.load(Ordering::Acquire) {
            shutdown_left = Some(config.shutdown_cycles);
        }
        let runs = shutdown_left.is_some() || pace.take();
        if runs {
            stats.record_wake(woke, deadline);
        } else {
            stats.stood_still();
        }
        match shutdown_left {
            None if runs => cycle(false, stats.current()),
            None => {}
            Some(0) => break,
            Some(ref mut n) => {
                *n -= 1;
                cycle(true, stats.current());
            }
        }

        deadline = deadline.saturating_add(period_ns);
        let now = clock.now_ns();
        if runs {
            stats.record_work(now);
        }
        if deadline <= now {
            let missed = (now - deadline) / period_ns + 1;
            deadline = deadline.saturating_add(period_ns.saturating_mul(missed));
            if runs {
                stats.record_overruns(missed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Instant;

    use vc_api::{OutputMode, SignalId, local};
    use vc_config::{BENCH_CONFIG, Catalogue, resolve};
    use vc_io::{PaceHandle, describe};
    use vc_sim::SimBackend;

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
            ..RunnerConfig::default()
        };
        let runner = spawn(SimBackend::new(&bus, true), &bus, core, config).unwrap();
        Rig { client, runner }
    }

    /// [`rig`] with a pace.
    fn paced(shutdown_cycles: u32) -> (Rig, PaceHandle) {
        let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
        let (client, core) = local::link(describe(&bus), 16);
        let config = RunnerConfig {
            period: Duration::from_millis(1),
            shutdown_cycles,
            ..RunnerConfig::default()
        };
        let (hand, pace) = vc_io::pace();
        let (devices, behaviors) = (ResolvedDevices::default(), ResolvedBehaviors::default());
        let sim = SimBackend::new(&bus, true);
        let runner = spawn_paced(sim, &bus, &devices, &behaviors, core, config, Some(pace));
        let runner = runner.unwrap();
        (Rig { client, runner }, hand)
    }

    /// Paused, and the last cycle before it.
    fn still(rig: &mut Rig, hand: &PaceHandle) -> u64 {
        let give_up = Instant::now() + Duration::from_secs(5);
        while !hand.stands_still() || hand.left() > 0 {
            assert!(Instant::now() < give_up, "it does not stand still");
            thread::sleep(Duration::from_millis(1));
        }
        rig.client.latest().cycle
    }

    #[test]
    fn paused_no_cycle_runs_and_a_command_waits_for_the_next() {
        let (mut rig, hand) = paced(2);
        let out = rig.id("do.ch1");
        rig.wait_for(|s| s.cycle > 20);
        hand.pause();
        let at = still(&mut rig, &hand);
        let on = OutputMode::Manual { on: true };
        let command = Command::SetDigital {
            signal: out,
            mode: on,
        };
        rig.client.send(command).unwrap();
        thread::sleep(Duration::from_millis(50));
        assert_eq!(rig.client.latest().cycle, at);
        assert!(!rig.client.latest().is_on(out));
        assert!(hand.step(1));
        let s = rig.wait_for(|s| s.cycle > at);
        assert!(s.cycle == at + 1 && s.is_on(out), "{}", s.cycle);
        assert!(hand.step(10));
        let s = rig.wait_for(|s| s.cycle >= at + 11);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(rig.client.latest().cycle, at + 11);
        // A busy machine may be as late as it likes, so the pauses are held
        // against how late the cycles that ran were. From one wake-up to the
        // next is at most the work, a period, and the delay; and a cycle
        // misses no more deadlines than its delay and its work are long.
        let t = &s.timing;
        let longest = t.work_max_ns + t.nominal_period_ns + t.latency_max_ns;
        assert!(t.period_max_ns <= longest, "{t:?}");
        // The first cycle is 0, and the means are rounded down.
        let behind = (s.cycle + 1) * (t.latency_mean_ns + t.work_mean_ns + 2);
        assert!(t.overruns * t.nominal_period_ns <= behind, "{t:?}");
        hand.resume();
        rig.wait_for(|s| s.cycle > at + 50);
        rig.runner.stop().unwrap();
    }

    #[test]
    fn an_opened_task_goes_on_from_where_it_was() {
        let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
        let (client, core) = local::link(describe(&bus), 16);
        let out = client.description().signal("do.ch1").unwrap();
        let mut task = CyclicTask::new(SimBackend::new(&bus, true), &bus, 1000.0);
        let mut now = Snapshot::for_description(client.description());
        for _ in 0..50 {
            task.step([], CycleStats::default(), &mut now, &mut Vec::new());
        }
        let config = RunnerConfig {
            period: Duration::from_millis(1),
            ..RunnerConfig::default()
        };
        let (hand, pace) = vc_io::pace();
        hand.pause();
        let on = Command::SetDigital {
            signal: out,
            mode: OutputMode::Manual { on: true },
        };
        let opening = Opening {
            now,
            commands: vec![(52, on)],
        };
        let runner = spawn_opened(task, core, config, pace, opening).unwrap();
        let mut rig = Rig { client, runner };
        // The client has the last cycle before any has run here.
        assert_eq!(still(&mut rig, &hand), 49);
        assert!(hand.step(2));
        let s = rig.wait_for(|s| s.cycle == 51);
        assert!(!s.is_on(out));
        assert!(hand.step(1));
        let s = rig.wait_for(|s| s.cycle == 52);
        assert!(s.is_on(out));
        rig.runner.stop().unwrap();
    }

    const PERIOD: u64 = 1_000_000;
    const DELAY: u64 = 70_000;
    const WORK: u64 = 30_000;

    /// A clock that wakes [`DELAY`] late, or as `at_wake` says for the
    /// wake-up of that number. `at_wake` is also the person's hand.
    struct Scripted<'a, F> {
        now: &'a Cell<u64>,
        wakes: u64,
        at_wake: F,
    }

    impl<F: FnMut(u64) -> u64> Clock for Scripted<'_, F> {
        fn now_ns(&self) -> u64 {
            self.now.get()
        }

        fn sleep_until(&mut self, deadline_ns: u64) {
            let delay = (self.at_wake)(self.wakes);
            self.wakes += 1;
            self.now.set(self.now.get().max(deadline_ns) + delay);
        }
    }

    /// The timing each cycle of [`run_paced`] was given, on a [`Scripted`]
    /// clock, up to the wake-up `stop_at`.
    fn timings(stop_at: u64, mut at_wake: impl FnMut(u64, &PaceHandle) -> u64) -> Vec<CycleStats> {
        let config = RunnerConfig {
            period: Duration::from_nanos(PERIOD),
            shutdown_cycles: 0,
            ..RunnerConfig::default()
        };
        let (hand, pace) = vc_io::pace();
        let stop = AtomicBool::new(false);
        let now = Cell::new(PERIOD);
        let mut clock = Scripted {
            now: &now,
            wakes: 0,
            at_wake: |wake| {
                stop.store(wake == stop_at, Ordering::Release);
                at_wake(wake, &hand)
            },
        };
        let mut seen = Vec::new();
        run_paced(config, &stop, pace, &mut clock, &mut |_, timing| {
            seen.push(timing);
            now.set(now.get() + WORK);
        });
        seen
    }

    #[test]
    fn a_pause_is_in_no_timing() {
        // 10 cycles, a pause, a step of 3, a pause, and 10 more. In a pause
        // the thread also wakes whole periods late.
        let paused = timings(80, |wake, hand| {
            match wake {
                10 => hand.pause(),
                40 => assert!(hand.step(3)),
                70 => hand.resume(),
                _ => {}
            }
            match wake {
                10..40 | 43..70 => 5 * PERIOD + DELAY,
                _ => DELAY,
            }
        });
        // Cycle for cycle as if nobody had paused.
        let never = timings(23, |_, _| DELAY);
        assert_eq!(paused.len(), 23);
        assert_eq!(paused, never);
        let last = paused.last().unwrap();
        assert_eq!((last.overruns, last.latency_max_ns), (0, DELAY));
        assert_eq!((last.period_min_ns, last.period_max_ns), (PERIOD, PERIOD));
    }

    #[test]
    fn a_late_cycle_counts_with_a_pace_too() {
        // Cycle 5 wakes two periods late, and 6 is the next one.
        let late = 2 * PERIOD + DELAY;
        let seen = timings(8, |wake, _| if wake == 5 { late } else { DELAY });
        assert_eq!(seen[4].overruns, 0);
        assert_eq!(seen[5].latency_max_ns, late);
        assert_eq!(seen[5].period_max_ns, 3 * PERIOD);
        assert_eq!(seen[6].overruns, 2);
    }

    #[test]
    fn a_stop_while_paused_leaves_the_outputs_off() {
        let (mut rig, hand) = paced(2);
        let out = rig.id("do.ch1");
        let on = OutputMode::Manual { on: true };
        let command = Command::SetDigital {
            signal: out,
            mode: on,
        };
        rig.client.send(command).unwrap();
        rig.wait_for(|s| s.is_on(out));
        hand.pause();
        let at = still(&mut rig, &hand);
        assert!(rig.client.latest().is_on(out));
        assert!(rig.runner.stopper().stop_and_wait(Duration::from_secs(5)));
        let last = rig.client.latest();
        assert!(!last.is_on(out));
        assert_eq!(last.cycle, at + 2);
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

    #[test]
    fn a_stopper_stops_the_thread_without_the_handle() {
        let mut rig = rig(2);
        let out = rig.id("do.ch4");
        let on = OutputMode::Manual { on: true };
        rig.client
            .send(Command::SetDigital {
                signal: out,
                mode: on,
            })
            .unwrap();
        rig.wait_for(|s| s.is_on(out));
        let stopper = rig.runner.stopper();
        let waiter = thread::spawn(move || stopper.stop_and_wait(Duration::from_secs(5)));
        assert!(waiter.join().unwrap());
        assert!(rig.runner.is_finished());
        assert!(!rig.client.latest().is_on(out));
        // Stopping again, or through the handle, is harmless.
        assert!(rig.runner.stopper().stop_and_wait(Duration::ZERO));
        rig.runner.stop().unwrap();
    }

    #[test]
    fn without_rt_settings_the_status_says_so() {
        let rig = rig(1);
        assert_eq!(rig.runner.rt_status(), &RtStatus::default());
        assert_eq!(rig.runner.rt_status().to_string(), "not real-time");
    }

    #[test]
    fn an_rt_setting_that_cannot_be_applied_stops_the_start() {
        let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
        let (_client, core) = local::link(describe(&bus), 16);
        let config = RunnerConfig {
            rt: RtConfig {
                cpu: Some(100_000),
                ..RtConfig::default()
            },
            ..RunnerConfig::default()
        };
        let err = spawn(SimBackend::new(&bus, true), &bus, core, config)
            .err()
            .unwrap();
        assert!(
            err.to_string().starts_with("pinning to CPU 100000"),
            "{err}"
        );
    }
}
