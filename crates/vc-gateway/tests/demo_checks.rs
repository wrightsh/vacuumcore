//! The demo tool's checks (Goal 13 step 13.9): the numbers under the
//! goal's "Acceptance criteria", on the simulator, with the demo's own
//! files, from a real pump-down, through the gateway, the recorder, and
//! the run files' results.
//!
//! The simulator's chamber is 20 l at 20 °C with a leak of 2.5e-3
//! Torr·l/s: 7.5 mTorr/min. A flow of Q sccm rises Q × 760 / 60 000 ×
//! 293.15 / 273.15 / 20 Torr/s.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::{Path, PathBuf};

use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::{Command, CycleStats, DeviceStatus, Level};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_RECIPES, ResolvedBus,
    resolve, resolve_behaviors, resolve_devices,
};
use vc_device::{MfcState, ValveState};
use vc_gateway::run_file::{self, ResultRecord, RunFile, Verdict};
use vc_gateway::{
    CommandLog, Gateway, Library, Policy, RecipeLibrary, Recorder, Session, SettingsFile, Tab,
};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::{GasFault, SimBackend};

const HZ: u32 = 100;

/// The chamber's settings in declaration order, by name.
const SETTINGS: [&str; 11] = [
    "volume",
    "base_pressure",
    "crossover_pressure",
    "leak_settle",
    "leak_time",
    "leak_max_pressure",
    "leak_rate_limit",
    "hold_time",
    "hold_rate_min",
    "hold_rate_max",
    "flow_tolerance",
];

/// Shorter checks for the cases that look at one thing: a leak-up of
/// 20 s and a hold of 10 s.
const SHORT: &str = r#"{ "chamber": { "leak_time": 20, "hold_time": 10 } }"#;

/// One argon point at `flow` sccm for `time` s, the gas at `temperature`.
fn one_point(flow: f64, time: f64, temperature: f64) -> String {
    format!(
        r#"{{ "for": "chamber.flow_check_ar", "title": "One point",
  "run": {{ "temperature": {temperature}, "settle": 2 }},
  "steps": [ {{ "name": "{flow} sccm", "flow": {flow}, "time": {time} }} ] }}"#
    )
}

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
    bus: ResolvedBus,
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

/// The demo tool from atmosphere, its settings as `saved`, with the
/// demo's recipes and `recipes`; pumped down by `chamber.pump_down`.
fn rig(name: &str, saved: Option<&str>, recipes: &[(&str, &str)]) -> Rig {
    let dir = std::env::temp_dir().join(format!("vc-demo-checks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let sources: Vec<BehaviorSource<'_>> = DEMO_BEHAVIORS
        .iter()
        .map(|(owner, text)| BehaviorSource {
            owner,
            file: "behaviors.json",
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
    for (file, text) in DEMO_RECIPES.iter().chain(recipes) {
        std::fs::write(dir.join("recipes").join(format!("{file}.json")), text).unwrap();
    }
    if let Some(text) = saved {
        std::fs::write(dir.join("settings.json"), text).unwrap();
    }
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
    gateway.set_recipes(RecipeLibrary::load(dir.join("recipes"), &behaviors));
    let mut r = Rig {
        gateway,
        core,
        task,
        bus,
        dir,
    };
    r.cycles(10);
    let system = Command::System {
        system: r.system(),
        mode: Mode::Behavior,
    };
    r.gateway.submit(&engineer(), None, system).unwrap();
    r.cycles(2);
    assert_eq!(r.run_to_end("pump_down", 120), RunStatus::Succeeded);
    assert_eq!(r.state().as_deref(), Some("high_vacuum"));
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

    fn system(&self) -> u16 {
        let systems = &self.gateway.description().systems;
        u16::try_from(systems.iter().position(|s| s.name == "chamber").unwrap()).unwrap()
    }

    fn chamber(&self) -> (usize, Owner) {
        let owners = &self.gateway.description().owners;
        let n = owners.iter().position(|o| o.name == "chamber").unwrap();
        (n, owners[n].owner)
    }

    fn behavior(&self, name: &str) -> BehaviorId {
        let o = &self.gateway.description().owners[self.chamber().0];
        let n = o.behaviors.iter().position(|b| b.name == name).unwrap();
        BehaviorId(u8::try_from(n).unwrap())
    }

    fn run(&self) -> RunStatus {
        self.gateway.snapshot().owners[self.chamber().0].run
    }

    fn state(&self) -> Option<String> {
        let o = &self.gateway.description().owners[self.chamber().0];
        let s = self.gateway.snapshot().owners[self.chamber().0].state?;
        o.states.get(usize::from(s.0)).cloned()
    }

    fn device(&self, name: &str) -> DeviceStatus {
        let devices = &self.gateway.description().devices;
        let n = devices.iter().position(|d| d.name == name).unwrap();
        self.gateway.snapshot().devices[n]
    }

    fn valve(&self, name: &str) -> ValveState {
        match self.device(name) {
            DeviceStatus::Valve(v) => v.state,
            other => panic!("not a valve: {other:?}"),
        }
    }

    /// Start `behavior` with no recipe, or on `recipe`.
    fn start(&mut self, behavior: &str, recipe: Option<&str>) {
        let (owner, id) = (self.chamber().1, self.behavior(behavior));
        match recipe {
            Some(recipe) => {
                self.gateway
                    .start_recipe(&engineer(), Some(Tab::Behaviors), owner, id, recipe, &[])
                    .unwrap();
            }
            None => {
                let command = Command::Behavior {
                    owner,
                    behavior: id,
                    action: BehaviorAction::Start,
                    recipe: None,
                };
                self.gateway
                    .submit(&engineer(), Some(Tab::Behaviors), command)
                    .unwrap();
            }
        }
        // A recipe reaches the task on the load ring first.
        let started = |r: &Rig| {
            let o = r.gateway.snapshot().owners[r.chamber().0];
            o.run == RunStatus::Running && o.behavior == Some(id)
        };
        for _ in 0..100 {
            if started(self) {
                break;
            }
            self.cycles(1);
        }
        assert!(started(self), "{behavior} started");
    }

    /// Step until the running behavior ends, at most `seconds`; how.
    fn finish(&mut self, seconds: u32) -> RunStatus {
        for _ in 0..seconds * 10 {
            if !self.run().is_active() {
                break;
            }
            self.cycles(HZ / 10);
        }
        self.run()
    }

    fn run_to_end(&mut self, behavior: &str, seconds: u32) -> RunStatus {
        self.start(behavior, None);
        self.finish(seconds)
    }

    fn flow_check(&mut self, recipe: &str, seconds: u32) -> RunStatus {
        self.start("flow_check_ar", Some(recipe));
        self.finish(seconds)
    }

    /// Save the chamber's settings with `values` by name, the rest at
    /// their defaults.
    fn save(&mut self, values: &[(&str, f64)]) {
        let all: Vec<Option<f64>> = SETTINGS
            .iter()
            .map(|n| values.iter().find(|(name, _)| name == n).map(|(_, v)| *v))
            .collect();
        self.gateway
            .save_settings(&engineer(), Some(Tab::Settings), "chamber", &all)
            .unwrap();
        self.cycles(2);
    }

    fn gas_fault(&mut self, fault: GasFault) {
        let flow = self.bus.signal("ai_mfc.ar_flow").unwrap();
        assert!(self.task.backend_mut().set_gas_fault(flow, fault));
    }

    /// Every run file, oldest first; the recorder is closed.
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

/// The file's results named `name`, in step order.
fn results(file: &RunFile, name: &str) -> Vec<ResultRecord> {
    let footer = file.footer.as_ref().expect("a footer");
    footer
        .results
        .iter()
        .filter(|r| r.name == name)
        .cloned()
        .collect()
}

fn near(value: Option<f64>, want: f64, within_pct: f64) -> bool {
    value.is_some_and(|v| ((v - want) / want).abs() * 100.0 <= within_pct)
}

#[test]
fn the_leak_check_records_its_rate_and_a_verdict_that_never_fails_it() {
    let mut r = rig("leak", None, &[]);
    // As shipped: 7.5 mTorr/min within 2 %, in limit against 10, and the
    // gate valve open again.
    assert_eq!(r.run_to_end("leak_check", 120), RunStatus::Succeeded);
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Open);
    assert_eq!(r.state().as_deref(), Some("high_vacuum"));

    // A limit of 5: out of limit, and the run still succeeds.
    r.save(&[("leak_rate_limit", 5.0), ("leak_time", 20.0)]);
    assert_eq!(r.run_to_end("leak_check", 120), RunStatus::Succeeded);

    // 1e-3 Torr allowed after the leak-up: the check fails, `on_abort`
    // opens the gate valve.
    r.save(&[("leak_max_pressure", 1e-3), ("leak_time", 20.0)]);
    assert_eq!(r.run_to_end("leak_check", 120), RunStatus::Failed);
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Open);
    assert_eq!(r.state().as_deref(), Some("check_aborted"));

    // Aborted in its leak-up.
    r.save(&[("leak_time", 20.0)]);
    r.start("leak_check", None);
    r.cycles(10 * HZ);
    let abort = Command::Behavior {
        owner: r.chamber().1,
        behavior: r.behavior("leak_check"),
        action: BehaviorAction::Abort,
        recipe: None,
    };
    r.gateway.submit(&engineer(), None, abort).unwrap();
    assert_eq!(r.finish(30), RunStatus::Aborted);

    let files = r.run_files();
    let checks: Vec<&RunFile> = files
        .iter()
        .filter(|f| f.header.behavior == "leak_check")
        .collect();
    assert_eq!(checks.len(), 4);
    let first = &results(checks[0], "leak_rate")[0];
    assert!(near(first.value, 7.5, 2.0), "{first:?}");
    assert_eq!(
        (first.verdict, first.max),
        (Some(Verdict::InLimit), Some(10.0))
    );
    let strict = &results(checks[1], "leak_rate")[0];
    assert!(near(strict.value, 7.5, 2.0), "{strict:?}");
    assert_eq!(
        (strict.verdict, strict.max),
        (Some(Verdict::OutOfLimit), Some(5.0))
    );
    for (file, how) in [(checks[2], "failed"), (checks[3], "aborted")] {
        let none = &results(file, "leak_rate")[0];
        assert_eq!((none.value, none.verdict), (None, None), "{none:?}");
        assert_eq!(
            none.reason.as_deref(),
            Some(&*format!("the run ended {how}"))
        );
    }
}

#[test]
fn the_argon_flow_check_records_each_point_within_1_percent() {
    let mut r = rig("argon", None, &[]);
    assert_eq!(r.flow_check("ar_points", 900), RunStatus::Succeeded);
    // Back at high vacuum.
    assert_eq!(r.state().as_deref(), Some("high_vacuum"));
    assert_eq!(r.valve("chamber.v_gate"), ValveState::Open);
    assert_eq!(r.valve("chamber.v_ar"), ValveState::Closed);
    let files = r.run_files();
    let check = files
        .iter()
        .find(|f| f.header.behavior == "flow_check_ar")
        .unwrap();
    let flows = results(check, "flow");
    let setpoints = [20.0, 50.0, 100.0, 150.0];
    assert_eq!(flows.len(), 4);
    for (flow, want) in flows.iter().zip(setpoints) {
        assert!(near(flow.value, want, 1.0), "{flow:?}");
        assert_eq!(flow.expected, Some(want));
        assert_eq!(flow.verdict, Some(Verdict::InLimit), "{flow:?}");
        // Each fill ends below the manometer's 0.9 Torr ceiling.
        assert!(flow.rows.unwrap() >= 40, "{flow:?}");
    }
    for leak in results(check, "leak_rate") {
        assert!(near(leak.value, 7.5, 3.0), "{leak:?}");
    }
    // Held isolated, the gas in it rises with the leak alone.
    for hold in results(check, "hold_rate") {
        assert!(near(hold.value, 7.5, 10.0), "{hold:?}");
        assert_eq!(hold.verdict, Some(Verdict::InLimit), "{hold:?}");
    }
}

#[test]
fn the_oxygen_flow_check_records_each_point_within_1_percent() {
    let mut r = rig("oxygen", None, &[]);
    r.start("flow_check_o2", Some("o2_points"));
    assert_eq!(r.finish(900), RunStatus::Succeeded);
    let files = r.run_files();
    let check = files
        .iter()
        .find(|f| f.header.behavior == "flow_check_o2")
        .unwrap();
    let flows = results(check, "flow");
    assert_eq!(flows.len(), 4);
    for (flow, want) in flows.iter().zip([10.0, 25.0, 40.0, 50.0]) {
        assert!(near(flow.value, want, 1.0), "{flow:?}");
    }
}

/// The error of the one point's flow, in %, and its verdict.
fn one_error(r: &mut Rig) -> (f64, Option<Verdict>) {
    let files = r.run_files();
    let check = files
        .iter()
        .rfind(|f| f.header.behavior == "flow_check_ar")
        .unwrap();
    let flow = &results(check, "flow")[0];
    (flow.error_pct.unwrap(), flow.verdict)
}

#[test]
fn a_temperature_of_0_reads_7_percent_high() {
    let recipe = one_point(100.0, 7.0, 0.0);
    let mut r = rig("cold", Some(SHORT), &[("cold", &recipe)]);
    assert_eq!(r.flow_check("cold", 300), RunStatus::Succeeded);
    let (error, verdict) = one_error(&mut r);
    assert!((error - 7.3).abs() < 0.5, "{error}");
    assert_eq!(verdict, Some(Verdict::OutOfLimit));
}

#[test]
fn a_volume_10_percent_high_reads_10_percent_high() {
    let recipe = one_point(100.0, 7.0, 20.0);
    let saved = r#"{ "chamber": { "leak_time": 20, "hold_time": 10, "volume": 22 } }"#;
    let mut r = rig("volume", Some(saved), &[("point", &recipe)]);
    assert_eq!(r.flow_check("point", 300), RunStatus::Succeeded);
    let (error, _) = one_error(&mut r);
    assert!((error - 10.0).abs() < 0.5, "{error}");
}

#[test]
fn an_mfc_delivering_95_percent_records_minus_5_out_of_limit() {
    let recipe = one_point(100.0, 7.0, 20.0);
    let mut r = rig("delivers", Some(SHORT), &[("point", &recipe)]);
    r.gas_fault(GasFault {
        delivers_pct: Some(95.0),
        passing_sccm: None,
    });
    assert_eq!(r.flow_check("point", 300), RunStatus::Succeeded);
    let (error, verdict) = one_error(&mut r);
    assert!((error + 5.0).abs() < 0.5, "{error}");
    assert_eq!(verdict, Some(Verdict::OutOfLimit));
}

#[test]
fn a_fill_left_to_reach_0_9_torr_trips_the_flow_and_fails_with_no_value() {
    // 100 sccm reaches 0.9 Torr in about 13 s.
    let recipe = one_point(100.0, 30.0, 20.0);
    let mut r = rig("ceiling", Some(SHORT), &[("long", &recipe)]);
    assert_eq!(r.flow_check("long", 300), RunStatus::Failed);
    let DeviceStatus::Mfc(mfc) = r.device("chamber.mfc_ar") else {
        panic!("an MFC");
    };
    assert_eq!((mfc.state, mfc.setpoint), (MfcState::Idle, 0.0));
    assert_eq!(r.valve("chamber.v_ar"), ValveState::Closed);
    assert_eq!(r.state().as_deref(), Some("check_aborted"));
    let files = r.run_files();
    let check = files
        .iter()
        .find(|f| f.header.behavior == "flow_check_ar")
        .unwrap();
    let flow = &results(check, "flow")[0];
    assert_eq!(flow.value, None);
    assert_eq!(flow.reason.as_deref(), Some("the run ended failed"));
}

#[test]
fn a_gas_line_passing_gas_in_the_hold_records_a_rising_rate_out_of_limit() {
    let recipe = one_point(100.0, 7.0, 20.0);
    let mut r = rig("passing", Some(SHORT), &[("point", &recipe)]);
    // 0.3 sccm: 12 mTorr/min more than the leak's 7.5.
    r.gas_fault(GasFault {
        delivers_pct: None,
        passing_sccm: Some(0.3),
    });
    assert_eq!(r.flow_check("point", 300), RunStatus::Succeeded);
    let files = r.run_files();
    let check = files
        .iter()
        .find(|f| f.header.behavior == "flow_check_ar")
        .unwrap();
    let hold = &results(check, "hold_rate")[0];
    assert!(near(hold.value, 7.5 + 12.2, 10.0), "{hold:?}");
    assert_eq!(hold.verdict, Some(Verdict::OutOfLimit));
    // The leak-up reads it too, and the flow, which subtracts it, is right.
    let flow = &results(check, "flow")[0];
    assert!(near(flow.value, 100.0, 1.0), "{flow:?}");
}

/// The chamber's pressure on `g_chamber` when `pump_down`'s roughing
/// valve closes, from a vented chamber.
fn crossover(r: &mut Rig) -> f32 {
    assert_eq!(r.run_to_end("vent", 120), RunStatus::Succeeded);
    r.start("pump_down", None);
    let mut opened = false;
    for _ in 0..120 * HZ {
        let open = r.valve("chamber.v_rough") == ValveState::Open;
        if opened && !open {
            let DeviceStatus::Gauge(g) = r.device("chamber.g_chamber") else {
                panic!("a gauge");
            };
            assert_eq!(r.finish(60), RunStatus::Succeeded);
            return g.pressure.unwrap();
        }
        opened |= open;
        r.cycles(1);
    }
    panic!("the roughing valve did not close");
}

#[test]
fn a_saved_crossover_pressure_is_where_the_next_pump_down_stops_roughing() {
    let mut r = rig("crossover", None, &[]);
    let shipped = crossover(&mut r);
    assert!((0.04..0.05).contains(&shipped), "{shipped}");
    r.save(&[("crossover_pressure", 0.08)]);
    let saved = crossover(&mut r);
    assert!((0.065..0.08).contains(&saved), "{saved}");
}
