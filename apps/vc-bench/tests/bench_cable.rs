//! What the network card does with frames sent as the EtherCAT cable comes out
//! (found in Goal 19 step 19.10: a relay that was on closed for a moment when
//! the cable was put back). Relay 1 is on, the cable is pulled and put back
//! three times, and IgH's frames sent are held against those that came back:
//! one that is missing while the cable is out and returns with it was kept by
//! the card, and said "on".
//!
//! It sends every 1 ms, where the bench does every 10, so that a frame is
//! likely to be on its way at the pull. Nothing but the wire from relay 1 to
//! `di.ch5` may be on the relay. Ignored by default; in a terminal:
//!
//! ```text
//! cargo test --release -p vc-bench --features igh --test bench_cable \
//!     -- --ignored --nocapture
//! ```

#![cfg(feature = "igh")]
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::process::Command as Program;
use std::thread::sleep;
use std::time::{Duration, Instant};

use vc_api::{Command, CycleStats, OutputMode, Request, SignalId, Snapshot};
use vc_config::{BENCH_MATCH_CONFIG, Catalogue, resolve};
use vc_ethercat::IghBackend;
use vc_rt::CyclicTask;

const CYCLE: Duration = Duration::from_millis(1);
const PULLS: usize = 3;
const PERSON: Duration = Duration::from_secs(120);

struct Rig {
    task: CyclicTask<IghBackend>,
    snap: Snapshot,
    next: Instant,
    relay: SignalId,
}

impl Rig {
    fn open() -> Self {
        let text = BENCH_MATCH_CONFIG.replace("cycle_ms = 10\n", "cycle_ms = 1\n");
        assert_ne!(text, BENCH_MATCH_CONFIG);
        let catalogue = Catalogue::builtin().expect("built-in catalogue");
        let bus = resolve("bus.toml", &text, &catalogue).expect("bus file");
        let igh = IghBackend::open(0, &bus, &catalogue).expect("open the bus");
        let description = vc_io::describe(&bus);
        Rig {
            relay: description.signal("relay.ch1").expect("signal"),
            snap: Snapshot::for_description(&description),
            task: CyclicTask::new(igh, &bus, 1000.0),
            next: Instant::now(),
        }
    }

    fn step(&mut self, command: Option<Command>) {
        self.task.step(
            command.into_iter().map(Request::from),
            CycleStats::default(),
            &mut self.snap,
            &mut vc_api::Discard,
        );
        self.wait();
    }

    fn wait(&mut self) {
        // Late by more than a few cycles: do not catch up in a burst.
        let now = Instant::now();
        self.next = (self.next + CYCLE).max(now - 3 * CYCLE);
        sleep(self.next.saturating_duration_since(now));
    }

    fn run(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.step(None);
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + PERSON;
        while !done(self) {
            assert!(Instant::now() < end, "{what}: gave up after {PERSON:?}");
            self.step(None);
        }
    }

    /// Operational for a second without a break.
    fn settle(&mut self) {
        let mut since = Instant::now();
        let end = since + PERSON;
        while since.elapsed() < Duration::from_secs(1) {
            assert!(Instant::now() < end, "the bus never settled");
            self.step(None);
            if !self.snap.bus.is_operational() {
                since = Instant::now();
            }
        }
    }

    fn relay(&mut self, on: bool) {
        let signal = self.relay;
        let mode = OutputMode::Manual { on };
        self.step(Some(Command::SetDigital { signal, mode }));
    }

    /// Frames sent and not come back, by IgH's count over all time. The least
    /// of some readings: one frame may be on its way.
    fn missing(&mut self) -> i64 {
        let mut least = i64::MAX;
        for _ in 0..10 {
            let out = Program::new("ethercat").arg("master").output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            let common = text.split_once("Common:").expect("counts").1;
            let count = |name: &str| -> i64 {
                let after = common.split_once(name).expect("a count").1;
                after.split_whitespace().next().unwrap().parse().unwrap()
            };
            least = least.min(count("Tx frames:") - count("Rx frames:"));
            self.run(Duration::from_millis(7));
        }
        least
    }
}

impl Drop for Rig {
    /// Also after a panic.
    fn drop(&mut self) {
        for _ in 0..20 {
            self.task
                .shutdown_step(CycleStats::default(), &mut self.snap);
            self.wait();
        }
    }
}

#[test]
#[ignore = "needs the bench hardware, and a person at the EtherCAT cable"]
fn real_frames_held_at_a_pull() {
    let mut rig = Rig::open();
    let mut results = Vec::new();
    for pull in 1..=PULLS {
        rig.settle();
        rig.relay(true);
        rig.run(Duration::from_secs(1));
        let before = rig.missing();
        println!("\n>>> {pull} of {PULLS}: PULL OUT the ETHERCAT CABLE now");
        rig.until("the pull", |r| !r.snap.bus.is_operational());
        rig.run(Duration::from_secs(5));
        let out = rig.missing();
        println!(">>> PUT IT BACK now, and WATCH relay 1 and input 5");
        rig.until("the cable", |r| r.snap.bus.link_up);
        rig.run(Duration::from_secs(1));
        let back = rig.missing();
        let line = format!(
            "pull {pull}: {} frame(s) missing with the cable out, {} once it was back",
            out - before,
            back - before
        );
        println!("{line}");
        results.push(line);
    }
    rig.settle();
    println!("\nRESULT\n{}", results.join("\n"));
}
