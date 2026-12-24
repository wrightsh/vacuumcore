//! The command log against a temporary directory, with a real cyclic task
//! on the simulator behind the gateway: the bench valve (`v1`) on do.ch1,
//! and do.ch2 free.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{Local, TimeZone};
use serde_json::Value;
use vc_api::local::{self, CoreEnd};
use vc_api::{Command, CycleStats, DeviceCommand, DeviceId, Discard, Level, OutputMode};
use vc_config::{BENCH_CONFIG, BENCH_DEVICES, Catalogue, resolve, resolve_devices};
use vc_gateway::log::{Body, Entry, Limits, day_file};
use vc_gateway::{CommandLog, Gateway, Policy, Session, SessionEvent, Tab};
use vc_io::describe_with_devices;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-log-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Every line of every day file in `dir`, as JSON, in file order.
fn lines(dir: &Path) -> Vec<Value> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    files
        .iter()
        .flat_map(|f| {
            std::fs::read_to_string(f)
                .unwrap()
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect::<Vec<Value>>()
        })
        .collect()
}

fn wait_for(what: impl Fn() -> bool) {
    let give_up = Instant::now() + Duration::from_secs(5);
    while !what() {
        assert!(Instant::now() < give_up, "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
}

fn rig(capacity: usize, access: &str) -> Rig {
    let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", BENCH_DEVICES, &bus).unwrap();
    let description = describe_with_devices(&bus, &devices);
    let policy = Policy::from_toml("access.toml", access, &description).unwrap();
    let (client, core) = local::link(description, capacity);
    let task = CyclicTask::with_devices(SimBackend::new(&bus, true), &bus, &devices, 100.0);
    let mut r = Rig {
        gateway: Gateway::new(client, policy, "test", 100.0),
        core,
        task,
    };
    r.cycles(3);
    r
}

impl Rig {
    fn cycles(&mut self, n: u32) {
        for _ in 0..n {
            let task = &mut self.task;
            self.core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        }
        self.gateway.poll();
    }

    fn cycle_dropping_outcomes(&mut self) {
        let task = &mut self.task;
        self.core.exchange(|requests, snapshot, _| {
            task.step(requests, CycleStats::default(), snapshot, &mut Discard);
        });
        self.gateway.poll();
    }

    fn signal(&self, name: &str) -> vc_api::SignalId {
        self.gateway.description().signal(name).unwrap()
    }
}

fn digital(r: &Rig, name: &str, on: bool) -> Command {
    Command::SetDigital {
        signal: r.signal(name),
        mode: OutputMode::Manual { on },
    }
}

#[test]
fn every_request_is_written_once_with_its_result() {
    let dir = temp("results");
    let access =
        "[device.v1]\n\"valve.close\" = { level = \"operator\", lower = \"bench training\" }\n";
    let mut r = rig(64, access);
    r.gateway.set_log(CommandLog::start(&dir).unwrap());
    let engineer = Session::login(Level::Engineer);
    let open = Command::Device {
        device: DeviceId(0),
        command: DeviceCommand::Open,
    };

    r.gateway
        .session_event("engineer", Level::Engineer, SessionEvent::Login, None);
    // applied
    r.gateway
        .submit(&engineer, Some(Tab::Manual), open)
        .unwrap();
    r.cycles(1);
    // denied: needs service
    let _ = r
        .gateway
        .submit(&Session::nobody(), Some(Tab::Manual), open);
    // refused: by the valve's state, before sending
    let reset = Command::Device {
        device: DeviceId(0),
        command: DeviceCommand::Reset,
    };
    let _ = r.gateway.submit(&engineer, None, reset);
    // denied: unknown
    let unknown = Command::Device {
        device: DeviceId(9),
        command: DeviceCommand::Open,
    };
    let _ = r.gateway.submit(&engineer, None, unknown);
    // rejected by the cyclic task: the valve owns do.ch1
    r.gateway
        .submit(&engineer, None, digital(&r, "do.ch1", true))
        .unwrap();
    r.cycles(1);
    // no outcome: the outcome was lost
    r.gateway
        .submit(&engineer, None, digital(&r, "do.ch2", true))
        .unwrap();
    r.cycle_dropping_outcomes();
    r.cycles(u32::try_from(vc_gateway::NO_OUTCOME_CYCLES).unwrap() + 1);
    // still waiting at shutdown: no outcome
    r.gateway.submit(&engineer, None, Command::AllOff).unwrap();
    r.gateway
        .session_event("engineer", Level::Engineer, SessionEvent::Logout, None);
    r.gateway.shutdown();

    let lines = lines(&dir);
    let commands: Vec<(&str, &str)> = lines
        .iter()
        .filter(|l| l["kind"] == "command")
        .map(|l| {
            (
                l["command"].as_str().unwrap_or("-"),
                l["result"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        commands,
        [
            ("valve.open", "applied"),
            ("valve.open", "denied: needs service"),
            ("valve.reset", "refused: not in fault"),
            ("-", "denied: unknown"),
            ("io.set_digital", "rejected: owned by a device"),
            ("io.set_digital", "no outcome"),
            ("all_off", "no outcome"),
        ]
    );
    let kinds: Vec<&str> = lines.iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds.first(), Some(&"policy"), "the lowering, first");
    assert_eq!(kinds.last(), Some(&"shutdown"));
    assert_eq!(kinds.iter().filter(|k| **k == "session").count(), 2);

    let policy = &lines[0];
    assert_eq!(policy["key"], "valve.close");
    assert_eq!(policy["from"], "service");
    assert_eq!(policy["level"], "operator");
    assert_eq!(policy["reason"], "bench training");

    let applied = &lines[2];
    assert_eq!(applied["user"], "engineer");
    assert_eq!(applied["level"], "engineer");
    assert_eq!(applied["source"], "test");
    assert_eq!(applied["tab"], "manual");
    assert_eq!(applied["target"], "v1");
    assert!(applied["cycle"].as_u64().is_some());
    assert!(applied["time"].as_str().unwrap().contains('T'));
    let denied = &lines[3];
    assert_eq!(
        (denied["user"].as_str(), denied["level"].as_str()),
        (Some(""), Some("viewer"))
    );
    // Sequence numbers are the gateway's, in the order asked.
    let seqs: Vec<u64> = lines
        .iter()
        .filter(|l| l["kind"] == "command")
        .map(|l| l["seq"].as_u64().unwrap())
        .collect();
    assert_eq!(seqs, (1..=7).collect::<Vec<_>>());

    // The same entries are kept in memory for the Datalog tab.
    assert_eq!(r.gateway.entries().len(), lines.len());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_login_failure_names_the_user_tried_and_nothing_else() {
    let dir = temp("session");
    let log = CommandLog::start(&dir).unwrap();
    let at = Local.with_ymd_and_hms(2026, 11, 26, 8, 30, 0).unwrap();
    log.send(Entry {
        time: at,
        source: "vc-operator",
        body: Body::Session {
            user: "admin".into(),
            level: Level::Viewer,
            event: SessionEvent::LoginFailed,
            detail: Some("wrong name or password".into()),
        },
    });
    log.close();
    let text = std::fs::read_to_string(day_file(&dir, at.date_naive())).unwrap();
    let line: Value = serde_json::from_str(text.trim()).unwrap();
    assert_eq!(line["event"], "login failed");
    assert_eq!(line["user"], "admin");
    assert_eq!(line["detail"], "wrong name or password");
    assert_eq!(line.as_object().unwrap().len(), 7, "{line}");
    assert!(
        line["time"]
            .as_str()
            .unwrap()
            .starts_with("2026-11-26T08:30:00.000")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_new_day_starts_a_new_file() {
    let dir = temp("days");
    let log = CommandLog::start(&dir).unwrap();
    let late = Local.with_ymd_and_hms(2026, 11, 25, 23, 59, 59).unwrap();
    let early = Local.with_ymd_and_hms(2026, 11, 26, 0, 0, 1).unwrap();
    for time in [late, early, early] {
        log.send(Entry {
            time,
            source: "test",
            body: Body::Shutdown,
        });
    }
    log.close();
    let count = |t: chrono::DateTime<Local>| {
        std::fs::read_to_string(day_file(&dir, t.date_naive()))
            .unwrap()
            .lines()
            .count()
    };
    assert_eq!((count(late), count(early)), (1, 2));
    assert!(day_file(&dir, early.date_naive()).ends_with("commands-2026-11-26.jsonl"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn when_the_log_cannot_be_written_commands_still_go_out() {
    // A file where the directory should be: nothing can be created in it.
    let root = temp("failing");
    std::fs::create_dir_all(&root).unwrap();
    let blocked = root.join("log");
    std::fs::write(&blocked, "not a directory").unwrap();

    let mut r = rig(64, "");
    r.gateway.set_log(CommandLog::start(&blocked).unwrap());
    let service = Session::login(Level::Service);
    let open = Command::Device {
        device: DeviceId(0),
        command: DeviceCommand::Open,
    };
    r.gateway.submit(&service, None, open).unwrap();
    r.cycles(1);
    wait_for(|| r.gateway.log_problem().is_some());
    assert!(r.gateway.log_problem().unwrap().contains("log"));

    // Control is untouched: the command applied, and All off works.
    let record = r.gateway.records().back().unwrap();
    assert!(matches!(
        record.result,
        vc_gateway::RecordResult::Done(o) if o.result == vc_api::CommandResult::Applied
    ));
    r.gateway
        .submit(&Session::nobody(), None, Command::AllOff)
        .unwrap();
    r.cycles(1);
    assert_eq!(r.gateway.entries().len(), 2, "kept in memory all the same");

    // Fixed, the waiting entries are written.
    std::fs::remove_file(&blocked).unwrap();
    wait_for(|| r.gateway.log_problem().is_none());
    r.gateway.shutdown();
    let written: Vec<_> = lines(&blocked)
        .iter()
        .map(|l| l["kind"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(written, ["command", "command", "shutdown"]);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn entries_beyond_the_bound_are_counted_and_reported() {
    let root = temp("lost");
    std::fs::create_dir_all(&root).unwrap();
    let blocked = root.join("log");
    std::fs::write(&blocked, "not a directory").unwrap();
    let limits = Limits {
        channel: 64,
        waiting: 3,
    };
    let log = CommandLog::start_with(&blocked, limits).unwrap();
    let at = Local.with_ymd_and_hms(2026, 11, 26, 9, 0, 0).unwrap();
    for _ in 0..5 {
        log.send(Entry {
            time: at,
            source: "test",
            body: Body::Shutdown,
        });
    }
    wait_for(|| log.problem().is_some());
    std::fs::remove_file(&blocked).unwrap();
    wait_for(|| log.problem().is_none());
    log.close();
    let written = lines(&blocked);
    assert_eq!(written[0]["kind"], "lost");
    assert_eq!(written[0]["count"], 2);
    assert_eq!(written.len(), 4, "the report, then the three it kept");
    std::fs::remove_dir_all(&root).unwrap();
}
