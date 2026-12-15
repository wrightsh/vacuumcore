//! Process data rows of a system's run (Goal 12 step 12.4, D134), on the
//! two-valve bench at a 10 ms cycle: a row every sample period, a row at
//! every edge of the step, the status, the retries, and `on_hold`, the
//! held period once `on_hold` has ended, and a last row when the run
//! ends.

mod common;

use common::{Bench, ms};
use vc_api::behavior::{
    AbortCause, BehaviorId, Condition, HaltCause, Leaf, Mode, ParamId, RecipeKey, RecipeShape,
    RecipeTable, Time, Tree,
};
use vc_api::process_data::{FLAG_ON_HOLD, LogEntry, LogSpec, NO_STEP, Row, RowStatus};
use vc_api::{DeviceId, DeviceKind, DeviceStatus, Reading};
use vc_bt::Spec;
use vc_device::BusDuration;
use vc_system::{Behavior, Devices, System};

type S = Spec<Leaf, Condition>;

const B: BehaviorId = BehaviorId(0);

fn wait(ms: u64) -> S {
    Spec::Wait(BusDuration::from_millis(ms).into())
}

fn hold(max_retries: u8, child: S, on_hold: S) -> S {
    Spec::Hold {
        max_retries,
        child: Box::new(child),
        on_hold: Box::new(on_hold),
    }
}

/// A log of valve 0's (non-existent) pressure and device 2's flow, a row
/// every `period` cycles and every `held` cycles while Held.
fn log(period: u32, held: u32) -> LogSpec {
    let entries = [
        LogEntry {
            device: DeviceId(0),
            reading: Reading::Pressure,
        },
        LogEntry {
            device: DeviceId(2),
            reading: Reading::Flow,
        },
    ];
    LogSpec::new(&entries, period, held).expect("a log")
}

fn with(root: S, on_abort: Option<S>, log: Option<LogSpec>) -> Behavior {
    Behavior {
        tree: Tree::build_with(root, on_abort).expect("the tree builds"),
        ignore_device_faults: false,
        interruptible: true,
        recipe: None,
        passes: None,
        log,
    }
}

/// The two valves, and an MFC as device 2 whose flow is 12.5.
struct Rig {
    system: System,
    bench: Bench,
    rows: Vec<Row>,
    t: u64,
}

impl Rig {
    fn new(behavior: Behavior) -> Self {
        let mut system = System::new(&[DeviceId(0), DeviceId(1)], 2, vec![behavior]);
        system
            .set_mode(Mode::Behavior, |_| false)
            .expect("to Behavior");
        Rig {
            system,
            bench: Bench::default(),
            rows: Vec::new(),
            t: 0,
        }
    }

    fn started(behavior: Behavior) -> Self {
        let mut rig = Rig::new(behavior);
        rig.system.start(B, ms(0)).expect("started");
        rig
    }

    /// One 10 ms cycle: the system ticks, the devices step, then the
    /// rows that are due.
    fn cycle(&mut self) {
        let now = ms(self.t);
        self.system.tick(now, &mut self.bench);
        self.bench.step();
        self.rows_now();
        self.t += 10;
    }

    fn rows_now(&mut self) {
        let now = ms(self.t);
        let bench = &self.bench;
        let status = |d: DeviceId| match d.0 {
            2 => match DeviceStatus::initial(DeviceKind::Mfc) {
                DeviceStatus::Mfc(mut s) => {
                    s.flow = Some(12.5);
                    Some(DeviceStatus::Mfc(s))
                }
                _ => None,
            },
            _ => bench.status(d),
        };
        let rows = &mut self.rows;
        self.system.rows(now, 3, status, |r| rows.push(r));
    }

    fn cycles(&mut self, n: usize) {
        (0..n).for_each(|_| self.cycle());
    }

    fn times(&self) -> Vec<u32> {
        self.rows.iter().map(|r| r.t_ms).collect()
    }
}

#[test]
fn a_behavior_with_no_log_writes_no_row() {
    let mut rig = Rig::started(with(wait(100), None, None));
    rig.cycles(20);
    assert!(rig.rows.is_empty());
}

#[test]
fn a_run_has_a_row_every_period_from_its_first_cycle_and_one_in_its_last() {
    // 95 ms: the wait ends in the tick at 100 ms.
    let mut rig = Rig::started(with(wait(95), None, Some(log(3, 100))));
    rig.cycles(15);
    assert_eq!(rig.times(), [0, 30, 60, 90, 100]);
    let first = rig.rows[0];
    assert_eq!((first.system, first.behavior, first.run), (3, B, 1));
    assert_eq!(
        (first.step, first.status, first.retries, first.flags),
        (NO_STEP, RowStatus::Running, 0, 0)
    );
    // Valve 0 has no pressure: NaN. The MFC's flow is read.
    assert!(first.values()[0].is_nan());
    assert_eq!(first.values()[1], 12.5);
    assert!(rig.rows.iter().all(|r| r.run == 1));

    // The next run is the next number.
    rig.system.start(B, ms(rig.t)).expect("again");
    rig.cycle();
    assert_eq!(rig.rows.last().map(|r| (r.run, r.t_ms)), Some((2, 0)));
}

#[test]
fn a_run_at_one_row_a_cycle_has_a_row_in_every_cycle() {
    let mut rig = Rig::started(with(wait(45), None, Some(log(1, 1))));
    rig.cycles(8);
    assert_eq!(rig.times(), [0, 10, 20, 30, 40, 50]);
}

#[test]
fn each_step_starts_with_a_row_at_its_exact_cycle() {
    let shape = RecipeShape {
        run: 0,
        step: 1,
        max_steps: 4,
    };
    let root = Spec::Sequence(vec![
        wait(15),
        Spec::Steps(Box::new(Spec::Wait(Time::Param(ParamId(0))))),
        wait(15),
    ]);
    let mut behavior = with(root, None, Some(log(10, 100)));
    behavior.recipe = Some(shape);
    let mut rig = Rig::new(behavior);
    let steps = [vec![25.0], vec![45.0]];
    let mut table = RecipeTable::new(RecipeKey(7), B, &[], &steps);
    rig.system.load_recipe(&mut table);
    rig.system
        .start_with(B, Some(RecipeKey(7)), ms(0))
        .expect("started");
    rig.cycles(20);
    let edges: Vec<(u32, u8)> = rig
        .rows
        .windows(2)
        .filter(|w| w[0].step != w[1].step)
        .map(|w| (w[1].t_ms, w[1].step))
        .collect();
    // Before the steps until 20 ms. Step 0's wait ends in the tick at
    // 50 ms and the `steps` node begins step 1 in the next; step 1's
    // ends at 110 ms, after the steps from then. Each edge is a row at
    // the cycle the system's step changed.
    assert_eq!(edges, [(20, 0), (60, 1), (110, NO_STEP)]);
    // A period of 10 cycles, but the edges in between.
    assert_eq!(rig.times(), [0, 20, 60, 110, 130]);
}

#[test]
fn while_held_rows_keep_the_sample_period_during_on_hold_then_the_held_period() {
    // The child fails at once; `on_hold` takes 40 ms; then it waits.
    let root = hold(3, Spec::Failure, wait(35));
    let mut rig = Rig::started(with(root, None, Some(log(2, 7))));
    rig.cycles(25);
    let held: Vec<(u32, bool)> = rig.rows.iter().map(|r| (r.t_ms, r.on_hold())).collect();
    assert_eq!(rig.rows[0].status, RowStatus::Held);
    assert!(rig.rows[0].flags & FLAG_ON_HOLD != 0);
    // Every 2 cycles while `on_hold` runs, a row when it ends (at 40 ms),
    // then every 7.
    assert_eq!(
        held,
        [
            (0, true),
            (20, true),
            (40, false),
            (110, false),
            (180, false)
        ]
    );

    // A retry is an edge: Running again, one retry so far.
    rig.system.retry(&mut rig.bench).expect("retried");
    rig.cycle();
    let r = rig.rows.last().copied().expect("a row");
    assert_eq!((r.t_ms, r.status, r.retries), (250, RowStatus::Running, 1));
    // The child fails again in the next tick: Held, still one retry.
    rig.cycle();
    let r = rig.rows.last().copied().expect("a row");
    assert_eq!((r.t_ms, r.status, r.retries), (260, RowStatus::Held, 1));
}

#[test]
fn the_held_period_may_be_shorter_than_the_sample_period() {
    let root = hold(1, Spec::Failure, wait(5));
    let mut rig = Rig::started(with(root, None, Some(log(50, 2))));
    rig.cycles(8);
    // `on_hold` ends at 10 ms; then a row every 2 cycles.
    assert_eq!(rig.times(), [0, 10, 30, 50, 70]);
}

#[test]
fn an_aborted_run_has_rows_through_on_abort_and_a_last_one() {
    let mut rig = Rig::started(with(wait(10_000), Some(wait(25)), Some(log(100, 100))));
    rig.cycles(3);
    rig.system.abort(AbortCause::Person).expect("aborted");
    rig.cycles(6);
    let rows: Vec<(u32, RowStatus)> = rig.rows.iter().map(|r| (r.t_ms, r.status)).collect();
    // The abort is seen at 30 ms; `on_abort` ends in the tick at 60 ms.
    assert_eq!(
        rows,
        [
            (0, RowStatus::Running),
            (30, RowStatus::Aborting),
            (60, RowStatus::Aborting)
        ]
    );
    let after = rig.rows.len();
    rig.cycles(3);
    assert_eq!(rig.rows.len(), after, "nothing after the end");
}

#[test]
fn a_halt_writes_the_last_row_and_a_start_in_the_same_cycle_begins_the_next_run() {
    let mut rig = Rig::started(with(wait(10_000), None, Some(log(100, 100))));
    rig.cycles(3);
    // Halted and started again before this cycle's rows.
    rig.system.halt(HaltCause::Person).expect("halted");
    rig.system.start(B, ms(rig.t)).expect("started again");
    rig.cycle();
    let rows: Vec<(u32, u32)> = rig.rows.iter().map(|r| (r.run, r.t_ms)).collect();
    assert_eq!(rows, [(1, 0), (1, 30), (2, 0)]);

    // All off: halted, and the last row written.
    rig.cycle();
    rig.system.release(HaltCause::AllOff);
    rig.rows_now();
    // Run 2 started at 30 ms; All off at 50 ms.
    assert_eq!(rig.rows.last().map(|r| (r.run, r.t_ms)), Some((2, 20)));
    let after = rig.rows.len();
    rig.cycles(3);
    assert_eq!(rig.rows.len(), after);
}

#[test]
fn a_run_that_ends_in_its_first_cycle_has_one_row() {
    let mut rig = Rig::started(with(Spec::Success, None, Some(log(10, 10))));
    rig.cycles(3);
    assert_eq!(rig.times(), [0]);
    assert_eq!(rig.rows[0].status, RowStatus::Running);
}

/// What making a row of 64 entries costs, the most a log shape can have
/// (Goal 12 step 12.14): a row every cycle for 100 000 cycles, each
/// entry the MFC's flow, the rows pushed where nothing grows. A log
/// shape cannot name a reading twice, and no tool here has 64 readings,
/// so this stands in for the timing run's shape. Prints the time each
/// cycle's rows took. Run on the target:
///
/// ```text
/// taskset -c 5 cargo test --release -p vc-system --test rows -- \
///     --ignored --nocapture
/// ```
#[test]
#[ignore = "a measurement, run by hand on the target"]
fn a_row_of_64_entries_every_cycle_costs() {
    use vc_api::behavior::MAX_LOG_ENTRIES;
    let entries = [LogEntry {
        device: DeviceId(2),
        reading: Reading::Flow,
    }; MAX_LOG_ENTRIES];
    let spec = LogSpec::new(&entries, 1, 1).expect("a log");
    let mut rig = Rig::started(with(wait(10_000_000), None, Some(spec)));
    let mfc = match DeviceStatus::initial(DeviceKind::Mfc) {
        DeviceStatus::Mfc(mut s) => {
            s.flow = Some(12.5);
            Some(DeviceStatus::Mfc(s))
        }
        _ => None,
    };
    let mut rows: Vec<Row> = Vec::with_capacity(4);
    let n = 100_000;
    let mut took: Vec<u32> = Vec::with_capacity(n);
    for _ in 0..n {
        let now = ms(rig.t);
        rig.system.tick(now, &mut rig.bench);
        let start = std::time::Instant::now();
        rig.system.rows(now, 3, |_| mfc, |r| rows.push(r));
        took.push(u32::try_from(start.elapsed().as_nanos()).unwrap_or(u32::MAX));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].values().len(), MAX_LOG_ENTRIES);
        rows.clear();
        rig.t += 10;
    }
    took.sort_unstable();
    let at = |q: f64| took[((n as f64 - 1.0) * q) as usize];
    let mean = took.iter().map(|t| u64::from(*t)).sum::<u64>() / n as u64;
    println!(
        "64 entries, {n} rows: mean {mean} ns, median {} ns, 99.9 % {} ns, max {} ns",
        at(0.5),
        at(0.999),
        took[n - 1]
    );
}

fn window(window: u8, wait: S) -> S {
    Spec::Window {
        window,
        wait: Box::new(wait),
    }
}

#[test]
fn a_windows_number_is_in_its_rows_with_an_exact_first_and_last_row() {
    // Rows only at edges: the period is 100 cycles.
    let root = Spec::Sequence(vec![
        wait(30),
        window(1, wait(50)),
        wait(20),
        window(2, wait(20)),
        wait(20),
    ]);
    let mut rig = Rig::started(with(root, None, Some(log(100, 100))));
    rig.cycles(20);
    let rows: Vec<_> = rig.rows.iter().map(|r| (r.t_ms, r.window())).collect();
    assert_eq!(
        rows,
        [(0, 0), (30, 1), (80, 0), (100, 2), (120, 0), (140, 0)]
    );
    assert!(rig.rows.iter().all(|r| !r.on_hold()));
}

#[test]
fn the_window_and_on_hold_share_the_flags() {
    use vc_api::process_data::with_window;
    // The bit on hold and the window share the flags.
    assert_eq!(with_window(FLAG_ON_HOLD, 3), FLAG_ON_HOLD | 0b110);
    assert_eq!(with_window(0b111, 0), FLAG_ON_HOLD);
}
