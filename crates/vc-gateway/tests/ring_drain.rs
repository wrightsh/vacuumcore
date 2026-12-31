//! The log does not depend on `poll` being called (D114): the gateway
//! empties the cyclic task's rings on a thread of its own, an entry keeps
//! the time of its event's cycle however late it is written, and what
//! the task dropped is logged as lost. With events made by hand, so that
//! as many as wanted come in as few cycles as wanted.

#![allow(clippy::unwrap_used)] // test helpers

use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use vc_api::behavior::{BehaviorEvent, EventKind, Owner};
use vc_api::local::{self, CoreEnd, EventSender};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BUS, TWO_SYSTEM_BEHAVIORS, TWO_SYSTEM_DEVICES, resolve,
    resolve_behaviors, resolve_devices,
};
use vc_gateway::{Closed, CommandLog, DRAIN_PERIOD, Gateway, Policy, Seat};
use vc_io::describe_tool;

const RATE_HZ: f64 = 100.0;

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    ring: EventSender,
    cycle: u64,
}

fn rig() -> Rig {
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", TWO_SYSTEM_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource<'_>> = TWO_SYSTEM_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: owner,
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let (client, mut core) = local::link(description, 16);
    let ring = core.take_events().unwrap();
    let gateway = Gateway::new(client, Policy::defaults(), "test", RATE_HZ);
    Rig {
        gateway,
        core,
        ring,
        cycle: 0,
    }
}

impl Rig {
    /// One cycle, in which the first system's state becomes unknown
    /// `events` times and the task has dropped `lost` events in all.
    fn cycle(&mut self, events: u32, lost: u64) {
        self.cycle += 1;
        let cycle = self.cycle;
        for _ in 0..events {
            let event = BehaviorEvent {
                cycle,
                owner: Owner::System(0),
                kind: EventKind::State(None),
            };
            assert!(self.ring.push(event), "the ring is full at cycle {cycle}");
        }
        self.core.exchange(|_, snapshot, _| {
            snapshot.cycle = cycle;
            snapshot.events_lost = lost;
        });
    }

    /// The entries written from `from` on, as the log file has them.
    fn lines(&self, from: usize) -> Vec<Value> {
        let entries = self.gateway.entries();
        entries
            .iter()
            .skip(from)
            .map(|e| serde_json::from_str(&e.to_json()).unwrap())
            .collect()
    }
}

#[test]
fn nothing_is_lost_while_poll_is_not_called() {
    let mut r = rig();
    r.gateway.poll();
    let before = r.gateway.entries().len();
    // Three ringfuls, with no poll: the thread empties the ring between
    // chunks of well under one.
    let chunk = local::EVENT_CAPACITY / 4;
    let chunks = 12;
    for _ in 0..chunks {
        for _ in 0..chunk / 4 {
            r.cycle(4, 0);
        }
        std::thread::sleep(DRAIN_PERIOD * 10);
    }
    r.gateway.poll();
    let lines = r.lines(before);
    assert_eq!(lines.len(), chunks * chunk);
    assert!(lines.iter().all(|l| l["kind"] == "behavior"));
    assert!(lines.iter().all(|l| l["event"] == "state"));
    let cycles: Vec<u64> = lines.iter().map(|l| l["cycle"].as_u64().unwrap()).collect();
    assert!(cycles.is_sorted(), "in order");
    assert_eq!(cycles.last(), Some(&r.cycle));
}

#[test]
fn an_entry_keeps_the_time_of_its_cycle() {
    let mut r = rig();
    r.gateway.stop_drain_thread();
    r.gateway.poll();
    let before = r.gateway.entries().len();
    r.cycle(1, 0);
    let first = r.cycle;
    // Three seconds of cycles at 100 Hz, then another event.
    for _ in 0..300 {
        r.cycle(0, 0);
    }
    r.cycle(1, 0);
    let start = SystemTime::now();
    r.gateway.ring_drain().unwrap().drain();
    let end = SystemTime::now();
    // Written well after it was taken.
    std::thread::sleep(Duration::from_millis(200));
    r.gateway.poll();
    let entries: Vec<_> = r.gateway.entries().iter().skip(before).collect();
    assert_eq!(entries.len(), 2);
    let ago = Duration::from_secs_f64((r.cycle - first) as f64 / RATE_HZ);
    let (a, b) = (
        SystemTime::from(entries[0].time),
        SystemTime::from(entries[1].time),
    );
    assert!(a >= start - ago && a <= end - ago, "{a:?}");
    assert!(b >= start && b <= end, "{b:?}");
    assert_eq!(b.duration_since(a).unwrap(), Duration::from_millis(3010));
}

#[test]
fn what_the_task_dropped_is_logged_as_lost() {
    let mut r = rig();
    r.gateway.stop_drain_thread();
    r.cycle(1, 0);
    r.gateway.poll();
    let before = r.gateway.entries().len();
    // The task drops only while the ring is full, so an event it kept
    // after a drop was taken after the ring had been emptied.
    r.cycle(0, 7);
    r.gateway.ring_drain().unwrap().drain();
    r.cycle(1, 7);
    r.gateway.poll();
    let lines = r.lines(before);
    assert_eq!(lines.len(), 2, "{lines:?}");
    let lost = &lines[0];
    assert_eq!(lost["kind"], "lost");
    assert_eq!(lost["source"], "test");
    assert_eq!(lost["events"], 7);
    assert_eq!(lost["outcomes"], 0);
    assert_eq!(lost["cycle"], 2);
    assert_eq!(lines[1]["event"], "state");
    // Counted once.
    r.cycle(0, 7);
    r.gateway.poll();
    assert_eq!(r.lines(before).len(), 2);
}

/// The row ring's size against the drain (Goal 12 step 12.4, D135): four
/// systems, each writing a row every cycle on the fastest bus a bus file
/// allows (1 ms), fill 40 rows between two drains. The ring holds what
/// they write in a quarter of a second, so a drain thread that is late
/// by up to 200 ms loses nothing; on the 10 ms bench, by 2.5 s.
#[test]
fn the_row_ring_holds_four_systems_at_a_row_a_cycle_for_a_late_drain() {
    let capacity = u32::try_from(vc_api::process_data::ROW_CAPACITY).unwrap();
    let (systems, fastest_cycle) = (4u32, Duration::from_millis(1));
    let cycles_per_drain = DRAIN_PERIOD.as_micros() / fastest_cycle.as_micros();
    let per_drain = u128::from(systems) * cycles_per_drain;
    assert_eq!(per_drain, 40);
    let lasts = fastest_cycle * (capacity / systems);
    assert!(
        lasts >= Duration::from_millis(200) + DRAIN_PERIOD,
        "{lasts:?}"
    );
    let bench_cycle = Duration::from_millis(10);
    assert!(bench_cycle * (capacity / systems) >= Duration::from_millis(2500));
}

/// A log folder of this test's own, and the entries its files hold.
struct LogDir(std::path::PathBuf);

impl LogDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("vc-seat-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        LogDir(dir)
    }

    fn lines(&self) -> Vec<Value> {
        let mut lines = Vec::new();
        for file in std::fs::read_dir(&self.0).into_iter().flatten() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            lines.extend(text.lines().map(|l| serde_json::from_str(l).unwrap()));
        }
        lines
    }

    fn states(&self) -> usize {
        self.lines()
            .iter()
            .filter(|l| l["event"] == "state")
            .count()
    }
}

impl Drop for LogDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn push_state(core: &mut CoreEnd, ring: &mut EventSender, cycle: u64) {
    assert!(ring.push(BehaviorEvent {
        cycle,
        owner: Owner::System(0),
        kind: EventKind::State(None),
    }));
    core.exchange(|_, snapshot, _| snapshot.cycle = cycle);
}

/// The window stops after a frame and never draws again (D227): what
/// happens then is in the file while the program runs on.
#[test]
fn a_gateway_left_by_the_window_still_writes_the_log() {
    let dir = LogDir::new("left");
    let mut r = rig();
    r.gateway.set_log(CommandLog::start(&dir.0).unwrap());
    let mut seat = Seat::new(r.gateway);
    assert!(seat.take_back(), "here from the start");
    seat.poll();
    seat.leave();
    push_state(&mut r.core, &mut r.ring, 1);
    let give_up = Instant::now() + Duration::from_secs(10);
    while dir.states() < 1 {
        assert!(Instant::now() < give_up, "not written: {:?}", dir.lines());
        std::thread::sleep(Duration::from_millis(20));
    }
    // The window is back: it has the entry too, once.
    assert!(seat.take_back());
    seat.poll();
    let states = seat.entries().iter().map(vc_gateway::log::Entry::to_json);
    assert_eq!(states.filter(|l| l.contains("\"state\"")).count(), 1);
    assert_eq!(seat.end().map(|s| s.cycle), Some(1));
    assert_eq!(dir.states(), 1);
    assert_eq!(dir.lines().last().unwrap()["kind"], "shutdown");
}

/// Told to stop with a window that does not answer (D227).
#[test]
fn a_closer_ends_the_log_without_the_window() {
    let dir = LogDir::new("closer");
    let mut r = rig();
    r.gateway.set_log(CommandLog::start(&dir.0).unwrap());
    let mut seat = Seat::new(r.gateway);
    let closer = seat.closer();
    // In the middle of a frame it is not taken away.
    push_state(&mut r.core, &mut r.ring, 1);
    assert!(matches!(
        closer.close(Duration::from_millis(50)),
        Closed::No
    ));
    seat.leave();
    match closer.close(Duration::from_secs(10)) {
        Closed::Now(last) => assert_eq!(last.cycle, 1),
        other => panic!("{other:?}"),
    }
    assert_eq!(dir.states(), 1);
    let lines = dir.lines();
    assert_eq!(lines.last().unwrap()["kind"], "shutdown");
    // The window wakes: it does not get the gateway, and ends nothing twice.
    assert!(!seat.take_back());
    assert!(seat.end().is_none());
    assert!(matches!(closer.close(Duration::ZERO), Closed::Before));
    drop(seat);
    assert_eq!(dir.lines(), lines);
}

/// The window closed in time after all: there is nothing left to end.
#[test]
fn a_closer_finds_an_ended_log_ended() {
    let mut seat = Seat::new(rig().gateway);
    let closer = seat.closer();
    seat.leave();
    assert!(seat.end().is_some());
    assert!(matches!(
        closer.close(Duration::from_secs(10)),
        Closed::Before
    ));
}
