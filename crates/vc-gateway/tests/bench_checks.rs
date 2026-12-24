//! The bench's flow check (Goal 13 step 13.15) on the simulator, before
//! it runs on the real bus: its settings read by the tree, its window in
//! the rows, and its two rates calculated by the recorder when it ends.
//! The bench's MFC is a loopback wire and its gauge a voltage played
//! back, so both rates are near zero.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::{Path, PathBuf};

use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::{Command, CycleStats, Level};
use vc_config::{
    BENCH_BEHAVIORS, BENCH_MFC_CONFIG, BENCH_TOOL_DEVICES, BehaviorSource, Catalogue, resolve,
    resolve_behaviors, resolve_devices,
};
use vc_gateway::run_file::{self, RunFile, Verdict};
use vc_gateway::{CommandLog, Gateway, Library, Policy, Recorder, Session, SettingsFile, Tab};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

const HZ: u32 = 100;

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn engineer() -> Session {
    Session::login(Level::Engineer)
}

fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("vc-bench-checks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bus = resolve("bus.toml", BENCH_MFC_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", BENCH_TOOL_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource<'_>> = BENCH_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: "bench.json",
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let policy = Policy::from_toml("access.toml", "", &description).unwrap();
    let (client, mut core) = local::link(description, 64);
    let sim = SimBackend::new(&bus, true);
    let mut task = CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, f64::from(HZ));
    task.set_events(core.take_events().unwrap());
    task.set_rows(core.take_rows().unwrap());
    let settings = SettingsFile::load(dir.join("settings.json"), &behaviors).unwrap();
    let mut gateway = Gateway::new(client, policy, "test", f64::from(HZ));
    gateway.set_log(CommandLog::start(dir.join("log")).unwrap());
    gateway.set_recorder(Recorder::start(dir.join("runs")).unwrap());
    gateway.set_library(Library::new(
        dir.join("behaviors"),
        &devices,
        &bus,
        &behaviors,
    ));
    gateway.set_settings(settings);
    let mut r = Rig {
        gateway,
        core,
        task,
        dir,
    };
    r.cycles(10);
    // v1's closed switch, played from `do.ch3` as on the bench; without
    // it v1 is in Fault and the system's behaviors fail.
    let signals = &r.gateway.description().signals;
    let n = signals.iter().position(|s| s.name == "do.ch3").unwrap();
    let on = Command::SetDigital {
        signal: vc_api::SignalId(u16::try_from(n).unwrap()),
        mode: vc_api::OutputMode::Manual { on: true },
    };
    r.gateway
        .submit(&Session::login(Level::Admin), None, on)
        .unwrap();
    r.cycles(10);
    let system = Command::System {
        system: 0,
        mode: Mode::Behavior,
    };
    r.gateway.submit(&engineer(), None, system).unwrap();
    r.cycles(2);
    r
}

impl Rig {
    fn cycles(&mut self, n: u32) {
        for i in 0..n {
            let task = &mut self.task;
            self.core.loads(|load| task.load(load));
            self.core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
            if i % 10 == 9 || i + 1 == n {
                self.gateway.poll();
            }
        }
    }

    fn bench(&self) -> usize {
        let owners = &self.gateway.description().owners;
        owners.iter().position(|o| o.name == "bench").unwrap()
    }

    /// Run the flow check to its end, at most a minute; how it ended.
    fn flow_check(&mut self) -> RunStatus {
        let o = self.bench();
        let owner = self.gateway.description().owners[o].owner;
        let behaviors = &self.gateway.description().owners[o].behaviors;
        let n = behaviors
            .iter()
            .position(|b| b.name == "flow_check")
            .unwrap();
        let command = Command::Behavior {
            owner,
            behavior: BehaviorId(u8::try_from(n).unwrap()),
            action: BehaviorAction::Start,
            recipe: None,
        };
        self.gateway
            .submit(&engineer(), Some(Tab::Behaviors), command)
            .unwrap();
        self.cycles(5);
        for _ in 0..600 {
            if !self.gateway.snapshot().owners[o].run.is_active() {
                break;
            }
            self.cycles(HZ / 10);
        }
        let status = self.gateway.snapshot().owners[o];
        if let Some(failure) = status.failure {
            eprintln!(
                "failed: {}",
                vc_gateway::log::failure_text(self.gateway.description(), failure.reason)
            );
        }
        status.run
    }

    fn run_files(&mut self) -> Vec<RunFile> {
        self.gateway.shutdown();
        let mut files: Vec<RunFile> = walk(&self.dir.join("runs"))
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == run_file::EXTENSION))
            .map(|p| run_file::read(&p).unwrap())
            .collect();
        files.sort_by_key(|f| f.header.started.cycle);
        files
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn the_bench_flow_check_records_two_rates_over_its_window() {
    let mut r = rig("flow");
    assert_eq!(r.flow_check(), RunStatus::Succeeded);
    // A saved check time is the next window's length.
    r.gateway
        .save_settings(
            &engineer(),
            Some(Tab::Settings),
            "bench",
            &[Some(50.0), Some(2.0), None],
        )
        .unwrap();
    r.cycles(2);
    assert_eq!(r.flow_check(), RunStatus::Succeeded);

    let files = r.run_files();
    assert_eq!(files.len(), 2);
    for (file, seconds) in files.iter().zip([5.0, 2.0]) {
        let results = &file.footer.as_ref().unwrap().results;
        let names: Vec<&str> = results.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["flow_drift", "pressure_rate"]);
        for result in results {
            let value = result
                .value
                .unwrap_or_else(|| panic!("{} has a value: {:?}", result.name, result.reason));
            assert!(value.abs() < 1.0, "{} is {value}", result.name);
            // The window's rows, at 100 ms, less an edge row at most.
            let rows = result.rows.unwrap();
            let want = (seconds * 10.0) as u64;
            assert!(rows + 1 >= want && rows <= want + 1, "{rows} rows");
        }
        assert_eq!(results[0].verdict, Some(Verdict::InLimit));
        assert_eq!(results[0].max, Some(5.0));
        assert_eq!(results[1].verdict, Some(Verdict::NoLimit));
    }
}
