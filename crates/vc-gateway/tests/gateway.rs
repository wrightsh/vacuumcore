//! The gateway in front of a real cyclic task on the simulator: the bench
//! valve (`v1`) on do.ch1, and do.ch2 free.

#![allow(clippy::unwrap_used)] // test helpers

use vc_api::local::{self, CoreEnd};
use vc_api::{
    Command, CommandId, CommandResult, CycleStats, DeviceCommand, DeviceId, Discard, Level,
    OutputMode, RejectReason, SignalId,
};
use vc_config::{BENCH_CONFIG, BENCH_DEVICES, Catalogue, resolve, resolve_devices};
use vc_gateway::{
    Denial, Gateway, MAX_RECORDS, NO_OUTCOME_CYCLES, Policy, RecordResult, Session, Tab,
};
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

const V1: DeviceId = DeviceId(0);

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
}

fn rig(capacity: usize) -> Rig {
    let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", BENCH_DEVICES, &bus).unwrap();
    let (client, core) = local::link(describe_with_devices(&bus, &devices), capacity);
    let task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let mut r = Rig {
        gateway: Gateway::new(client, Policy::defaults(), "test", 100.0),
        core,
        task,
    };
    r.cycles(3);
    r
}

impl Rig {
    /// Cycles of the task, then a poll, as a frame would.
    fn cycles(&mut self, n: u32) {
        for _ in 0..n {
            let task = &mut self.task;
            self.core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        }
        self.gateway.poll();
    }

    /// A cycle that loses every outcome.
    fn cycle_dropping_outcomes(&mut self) {
        let task = &mut self.task;
        self.core.exchange(|requests, snapshot, _| {
            task.step(requests, CycleStats::default(), snapshot, &mut Discard);
        });
        self.gateway.poll();
    }

    fn signal(&self, name: &str) -> SignalId {
        self.gateway.description().signal(name).unwrap()
    }

    fn last_result(&self) -> RecordResult {
        self.gateway.records().back().unwrap().result
    }
}

fn device(command: DeviceCommand) -> Command {
    Command::Device {
        device: V1,
        command,
    }
}

fn digital(signal: SignalId, on: bool) -> Command {
    Command::SetDigital {
        signal,
        mode: OutputMode::Manual { on },
    }
}

#[test]
fn each_level_is_allowed_what_its_default_levels_allow() {
    let r = rig(16);
    let free = r.signal("do.ch2");
    let cases = [
        (device(DeviceCommand::Open), Level::Service),
        (digital(free, true), Level::Engineer),
        (
            Command::SetDigital {
                signal: free,
                mode: OutputMode::Toggle {
                    half_period_cycles: 5,
                },
            },
            Level::Engineer,
        ),
        (
            Command::SetAnalog {
                signal: r.signal("ao.ch1.value"),
                value: 1.0,
            },
            Level::Engineer,
        ),
    ];
    for level in Level::ALL {
        let session = Session::login(level);
        for (command, needs) in cases {
            let got = r.gateway.check(&session, None, &command);
            let want = if level >= needs {
                Ok(())
            } else {
                Err(Denial::Level(needs))
            };
            assert_eq!(got, want, "{level:?} {command:?}");
        }
        // Reset needs Service; from there, the valve's state refuses it.
        let reset = r
            .gateway
            .check(&session, None, &device(DeviceCommand::Reset));
        if level >= Level::Service {
            assert_eq!(reset, Err(Denial::Refused("not in fault")));
        } else {
            assert_eq!(reset, Err(Denial::Level(Level::Service)));
        }
    }
}

#[test]
fn all_off_is_allowed_at_every_level_and_tab_with_nobody_logged_in() {
    let mut r = rig(64);
    let mut sessions = vec![Session::nobody()];
    sessions.extend(Level::ALL.into_iter().skip(1).map(Session::login));
    for session in &sessions {
        for tab in Tab::ALL.map(Some).into_iter().chain([None]) {
            assert_eq!(r.gateway.check(session, tab, &Command::AllOff), Ok(()));
        }
    }
    let seq = r
        .gateway
        .submit(&Session::nobody(), Some(Tab::Maintenance), Command::AllOff)
        .unwrap();
    r.cycles(1);
    let record = r.gateway.records().back().unwrap();
    assert_eq!(record.seq, seq);
    assert_eq!(record.target, "tool");
    assert_eq!(record.command, Some(CommandId::ALL_OFF));
    assert_eq!(record.user, "");
    assert!(matches!(
        record.result,
        RecordResult::Done(o) if o.result == CommandResult::Applied
    ));
}

#[test]
fn the_tab_is_recorded_and_never_checked() {
    let r = rig(16);
    let open = device(DeviceCommand::Open);
    for tab in Tab::ALL.map(Some).into_iter().chain([None]) {
        assert_eq!(
            r.gateway.check(&Session::login(Level::Process), tab, &open),
            Err(Denial::Level(Level::Service)),
            "{tab:?}"
        );
        assert_eq!(
            r.gateway.check(&Session::login(Level::Service), tab, &open),
            Ok(())
        );
    }
}

#[test]
fn check_and_submit_agree_on_every_command_and_level() {
    let mut r = rig(64);
    let free = r.signal("do.ch2");
    let commands = [
        Command::AllOff,
        device(DeviceCommand::Open),
        device(DeviceCommand::Close),
        device(DeviceCommand::Reset),
        device(DeviceCommand::Start),
        Command::Device {
            device: DeviceId(99),
            command: DeviceCommand::Open,
        },
        digital(free, true),
        digital(r.signal("do.ch1"), true),
    ];
    let mut sessions = vec![Session::nobody()];
    sessions.extend(Level::ALL.into_iter().skip(1).map(Session::login));
    for session in &sessions {
        for tab in [None, Some(Tab::Manual), Some(Tab::Maintenance)] {
            for command in commands {
                let checked = r.gateway.check(session, tab, &command);
                let submitted = r.gateway.submit(session, tab, command).map(|_| ());
                assert_eq!(checked, submitted, "{session:?} {tab:?} {command:?}");
                // Keep the valve where it was, so the next check sees the
                // same state.
                r.cycles(1);
                r.gateway
                    .submit(&Session::nobody(), None, Command::AllOff)
                    .unwrap();
                r.cycles(60);
            }
        }
    }
}

#[test]
fn records_get_the_cyclic_tasks_outcome() {
    let mut r = rig(16);
    let engineer = Session::login(Level::Engineer);

    let seq = r
        .gateway
        .submit(
            &engineer,
            Some(Tab::Maintenance),
            device(DeviceCommand::Open),
        )
        .unwrap();
    assert!(matches!(r.last_result(), RecordResult::Sent { .. }));
    r.cycles(1);
    let record = r.gateway.records().back().unwrap();
    assert_eq!((record.seq, record.target.as_str()), (seq, "v1"));
    assert_eq!(record.command.map(CommandId::as_str), Some("valve.open"));
    assert_eq!(
        (record.user.as_str(), record.level),
        ("engineer", Level::Engineer)
    );
    assert_eq!(record.tab, Some(Tab::Maintenance));
    assert!(matches!(
        record.result,
        RecordResult::Done(o) if o.seq == seq && o.result == CommandResult::Applied
    ));

    // The gateway does not know who owns an output; the task does.
    r.gateway
        .submit(&engineer, None, digital(r.signal("do.ch1"), true))
        .unwrap();
    r.cycles(1);
    let record = r.gateway.records().back().unwrap();
    assert_eq!(record.value, Some(1.0));
    assert!(matches!(
        record.result,
        RecordResult::Done(o) if o.result == CommandResult::Rejected(RejectReason::OwnedByDevice)
    ));
}

#[test]
fn denied_requests_are_recorded_and_not_sent() {
    let mut r = rig(16);
    let before = r.gateway.snapshot().rejected_commands;
    let viewer = Session::nobody();
    assert_eq!(
        r.gateway
            .submit(&viewer, Some(Tab::Manual), device(DeviceCommand::Open)),
        Err(Denial::Level(Level::Service))
    );
    let unknown = Command::Device {
        device: DeviceId(99),
        command: DeviceCommand::Open,
    };
    assert_eq!(
        r.gateway
            .submit(&Session::login(Level::Admin), None, unknown),
        Err(Denial::Unknown)
    );
    r.cycles(2);
    let records: Vec<_> = r.gateway.records().iter().collect();
    assert_eq!(records.len(), 2);
    assert_eq!(
        records[0].result,
        RecordResult::Denied(Denial::Level(Level::Service))
    );
    assert_eq!(records[1].command, None);
    assert_eq!(records[1].target, "device 99");
    assert_eq!(records[1].result, RecordResult::Denied(Denial::Unknown));
    assert!(records[0].seq < records[1].seq);
    assert_eq!(
        r.gateway.snapshot().rejected_commands,
        before,
        "nothing reached the task"
    );
}

#[test]
fn a_full_queue_is_a_denial() {
    let mut r = rig(1);
    let admin = Session::login(Level::Admin);
    let free = r.signal("do.ch2");
    assert!(r.gateway.submit(&admin, None, digital(free, true)).is_ok());
    assert_eq!(
        r.gateway.submit(&admin, None, digital(free, false)),
        Err(Denial::QueueFull)
    );
    assert_eq!(r.last_result(), RecordResult::Denied(Denial::QueueFull));
}

/// D240: All off is accepted with the queue full, from anyone, and what waits
/// in the queue is refused with it. Two in one cycle are both answered.
#[test]
fn all_off_is_accepted_with_the_queue_full() {
    let mut r = rig(2);
    let admin = Session::login(Level::Admin);
    let free = r.signal("do.ch2");
    let on = digital(free, true);
    let waits: Vec<u32> = (0..2)
        .map(|_| r.gateway.submit(&admin, None, on).unwrap())
        .collect();
    assert_eq!(
        r.gateway.submit(&admin, None, on),
        Err(Denial::QueueFull),
        "it is full"
    );
    let off: Vec<u32> = (0..2)
        .map(|_| {
            let nobody = Session::nobody();
            r.gateway.submit(&nobody, None, Command::AllOff).unwrap()
        })
        .collect();
    r.cycles(1);
    let result = |seq: u32| {
        let mut records = r.gateway.records().iter();
        match records.find(|r| r.seq == seq).unwrap().result {
            RecordResult::Done(outcome) => outcome.result,
            other => panic!("{seq}: {other:?}"),
        }
    };
    for seq in waits {
        assert_eq!(
            result(seq),
            CommandResult::Rejected(RejectReason::OverriddenByAllOff)
        );
    }
    for seq in off {
        assert_eq!(result(seq), CommandResult::Applied);
    }
    assert!(!r.gateway.snapshot().is_on(free));
    // Each has its one entry in the log: the refused one, and the four.
    assert_eq!(r.gateway.entries().len(), 5);
    r.cycles(3);
    assert!(!r.gateway.snapshot().is_on(free));
    assert_eq!(r.gateway.entries().len(), 5);
}

#[test]
fn a_lost_outcome_becomes_no_outcome() {
    let mut r = rig(16);
    let admin = Session::login(Level::Admin);
    r.gateway
        .submit(&admin, None, digital(r.signal("do.ch2"), true))
        .unwrap();
    r.cycle_dropping_outcomes();
    r.cycles(u32::try_from(NO_OUTCOME_CYCLES).unwrap() - 1);
    assert!(matches!(r.last_result(), RecordResult::Sent { .. }));
    r.cycles(2);
    assert_eq!(r.last_result(), RecordResult::NoOutcome);
}

#[test]
fn records_are_bounded() {
    let mut r = rig(16);
    let viewer = Session::nobody();
    for _ in 0..=MAX_RECORDS {
        let _ = r.gateway.submit(&viewer, None, device(DeviceCommand::Open));
    }
    assert_eq!(r.gateway.records().len(), MAX_RECORDS);
    assert_eq!(r.gateway.records().front().unwrap().seq, 2);
}

#[test]
fn a_toggle_is_recorded_as_its_frequency() {
    let mut r = rig(16);
    let toggle = Command::SetDigital {
        signal: r.signal("do.ch2"),
        mode: OutputMode::Toggle {
            half_period_cycles: 25,
        },
    };
    r.gateway
        .submit(&Session::login(Level::Engineer), None, toggle)
        .unwrap();
    let record = r.gateway.records().back().unwrap();
    assert_eq!(record.command.map(CommandId::as_str), Some("io.toggle"));
    assert_eq!(record.value, Some(2.0));
}
