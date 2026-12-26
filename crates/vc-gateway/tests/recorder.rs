//! The recorder (Goal 12 step 12.5, D131 to D137), on the demo tool with
//! a log shape on `chamber.process` and `chamber.pump_down`, through the
//! gateway, its ring drain, and its command log: a file per run with
//! its header, rows, and footer, the month's index, the run's id in the
//! log's `started` entry, a run cut short, and a directory that cannot
//! be written.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::{Path, PathBuf};

use serde_json::Value;
use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, OwnerStatus, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::process_data::{NO_STEP, RowStatus};
use vc_api::{Command, CycleStats, DeviceCommand, DeviceId, Level};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_DEVICES, DEMO_PUMPED, DEMO_RECIPES,
    ResolvedBus, demo_bus_without_plasma, resolve, resolve_behaviors, resolve_devices,
};
use vc_gateway::run_file::{self, RunFile};
use vc_gateway::{CommandLog, Gateway, Library, Policy, RecipeLibrary, Recorder, Session, Tab};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

const HZ: u32 = 100;
const APC_10_MTORR: i32 = 328;
const GAUGE_1E5_TORR: i32 = 3277;

/// The demo's `process` log shape: 11 entries, the design's.
const PROCESS_LOG: &str = r#"{ "entries": [
  { "variable": "mfc_ar.setpoint" }, { "variable": "mfc_ar.flow" },
  { "variable": "mfc_o2.setpoint" }, { "variable": "mfc_o2.flow" },
  { "variable": "apc.setpoint" }, { "variable": "apc.pressure" }, { "variable": "apc.position" },
  { "variable": "rf.setpoint" }, { "variable": "rf.forward" }, { "variable": "rf.reflected" },
  { "variable": "g_chamber.pressure", "title": "Chamber pressure" } ] }"#;

/// A short descum: one second of purge, two of plasma.
const QUICK: &str = r#"{ "for": "chamber.process", "title": "Quick descum",
  "run": { "base_pressure": 5e-5, "settle": 2, "rf_mode": "forward", "strike_time": 2 },
  "steps": [
    { "name": "Purge", "time": 1, "ar_flow": 50, "o2_flow": 5, "pressure": 10,
      "rf_power": 10, "plasma": "off",
      "match_start": "auto", "strike_pressure": 20, "strike_load": 50, "strike_tune": 50 },
    { "name": "Descum", "time": 2, "ar_flow": 5, "o2_flow": 50, "pressure": 10,
      "rf_power": 500, "plasma": "on",
      "match_start": "auto", "strike_pressure": 20, "strike_load": 50, "strike_tune": 50 } ] }"#;

/// The demo chamber's file with a log on `process`, its period while
/// Held `held_ms` if given, and on `pump_down`.
fn chamber_with_logs(held_ms: Option<u32>) -> String {
    let mut file: Value = serde_json::from_str(DEMO_BEHAVIORS[1].1).unwrap();
    for b in file["behaviors"].as_array_mut().unwrap() {
        match b["name"].as_str() {
            Some("process") => {
                b["log"] = serde_json::from_str(PROCESS_LOG).unwrap();
                if let Some(ms) = held_ms {
                    b["log"]["held_period_ms"] = ms.into();
                }
            }
            Some("pump_down") => {
                b["log"] =
                    serde_json::json!({ "entries": [ { "variable": "g_chamber.pressure" } ] });
            }
            _ => {}
        }
    }
    file.to_string()
}

/// The demo's descum left in auto: the chamber's readings are held where the
/// descum is, so nothing here goes to a strike pressure, and there is no
/// plasma to strike (Goal 20).
fn descum() -> String {
    let (_, text) = DEMO_RECIPES.iter().find(|(f, _)| *f == "descum").unwrap();
    assert!(text.contains(r#""match_start": "strike""#));
    text.replace(r#""match_start": "strike""#, r#""match_start": "auto""#)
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
        // A read-only test directory is made writable to be removed.
        make_writable(&self.dir);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn make_writable(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir.join("runs"), std::fs::Permissions::from_mode(0o755));
    }
    let _ = dir;
}

fn service() -> Session {
    Session::login(Level::Service)
}

/// The demo tool, pumped down, the chamber in Behavior, recording into
/// `<dir>/runs` and logging into `<dir>/log`.
fn demo(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("vc-recorder-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    demo_in(dir, true)
}

fn demo_in(dir: PathBuf, recorder: bool) -> Rig {
    demo_with(dir, recorder, None)
}

/// [`demo`] with `process`'s period while Held `held_ms`.
fn demo_held(name: &str, held_ms: u32) -> Rig {
    let dir = std::env::temp_dir().join(format!("vc-recorder-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    demo_with(dir, true, Some(held_ms))
}

fn demo_with(dir: PathBuf, recorder: bool, held_ms: Option<u32>) -> Rig {
    let bus = resolve(
        "bus.toml",
        &demo_bus_without_plasma(),
        &Catalogue::builtin().unwrap(),
    )
    .unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let chamber = chamber_with_logs(held_ms);
    let texts = [DEMO_BEHAVIORS[0].1, &chamber, DEMO_BEHAVIORS[2].1];
    let sources: Vec<BehaviorSource<'_>> = DEMO_BEHAVIORS
        .iter()
        .zip(texts)
        .map(|((owner, _), text)| BehaviorSource {
            owner,
            file: "behaviors.json",
            text,
        })
        .collect();
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let policy = Policy::from_toml("access.toml", "", &description).unwrap();
    let (client, mut core) = local::link(description, 64);
    let mut sim = SimBackend::new(&bus, true);
    for (signal, raw) in DEMO_PUMPED {
        sim.force_input(bus.signal(signal).unwrap(), Some(raw));
    }
    sim.force_input(bus.signal("ai.ch1.value").unwrap(), Some(GAUGE_1E5_TORR));
    sim.force_input(bus.signal("ai_apc.pressure").unwrap(), Some(APC_10_MTORR));
    let mut task = CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, f64::from(HZ));
    task.set_events(core.take_events().unwrap());
    task.set_rows(core.take_rows().unwrap());
    for (file, text) in DEMO_RECIPES {
        std::fs::write(dir.join("recipes").join(format!("{file}.json")), text).unwrap();
    }
    std::fs::write(dir.join("recipes").join("descum.json"), descum()).unwrap();
    std::fs::write(dir.join("recipes").join("quick.json"), QUICK).unwrap();
    let mut gateway = Gateway::new(client, policy, "test", f64::from(HZ));
    gateway.set_log(CommandLog::start(dir.join("log")).unwrap());
    if recorder {
        gateway.set_recorder(Recorder::start(dir.join("runs")).unwrap());
    }
    gateway.set_library(Library::new(
        dir.join("behaviors"),
        &devices,
        &bus,
        &behaviors,
    ));
    gateway.set_recipes(RecipeLibrary::load(dir.join("recipes"), &behaviors));
    let mut r = Rig {
        gateway,
        core,
        task,
        bus,
        dir,
    };
    r.cycles(60);
    for (name, command) in [
        ("chamber.tmp", DeviceCommand::Start),
        ("chamber.v_gate", DeviceCommand::Open),
    ] {
        let device = r.device(name);
        r.send(Command::Device { device, command });
    }
    r.cycles(200);
    r.send(Command::System {
        system: 0,
        mode: Mode::Behavior,
    });
    r.cycles(1);
    r
}

impl Rig {
    fn cycles(&mut self, n: u32) {
        for _ in 0..n {
            let task = &mut self.task;
            self.core.loads(|load| task.load(load));
            self.core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        }
        self.gateway.poll();
    }

    fn force(&mut self, signal: &str, raw: Option<i32>) {
        let n = self.bus.signal(signal).unwrap();
        self.task.backend_mut().force_input(n, raw);
    }

    fn until(&mut self, max: u32, done: impl Fn(&Rig) -> bool) -> bool {
        for _ in 0..max {
            if done(self) {
                return true;
            }
            self.cycles(1);
        }
        done(self)
    }

    fn send(&mut self, command: Command) {
        self.gateway
            .submit(&service(), Some(Tab::Behaviors), command)
            .unwrap();
    }

    fn device(&self, name: &str) -> DeviceId {
        let devices = &self.gateway.description().devices;
        let n = devices.iter().position(|d| d.name == name).unwrap();
        DeviceId(u16::try_from(n).unwrap())
    }

    fn owner(&self, name: &str) -> (usize, Owner) {
        let owners = &self.gateway.description().owners;
        let n = owners.iter().position(|o| o.name == name).unwrap();
        (n, owners[n].owner)
    }

    fn status(&self, owner: &str) -> OwnerStatus {
        self.gateway.snapshot().owners[self.owner(owner).0]
    }

    fn run(&self, owner: &str) -> RunStatus {
        self.status(owner).run
    }

    fn behavior(&self, owner: &str, name: &str) -> BehaviorId {
        let o = &self.gateway.description().owners[self.owner(owner).0];
        let n = o.behaviors.iter().position(|b| b.name == name).unwrap();
        BehaviorId(u8::try_from(n).unwrap())
    }

    fn act(&mut self, owner: &str, behavior: &str, action: BehaviorAction) {
        let command = Command::Behavior {
            owner: self.owner(owner).1,
            behavior: self.behavior(owner, behavior),
            action,
            recipe: None,
        };
        self.send(command);
    }

    fn start_recipe(&mut self, owner: &str, behavior: &str, recipe: &str) {
        let (o, id) = (self.owner(owner).1, self.behavior(owner, behavior));
        self.gateway
            .start_recipe(&service(), Some(Tab::Behaviors), o, id, recipe, &[])
            .unwrap();
        // The table is loaded at one poll, the start sent at the next.
        self.cycles(1);
        self.cycles(1);
        assert_eq!(self.run(owner), RunStatus::Running);
    }

    /// Run `owner` to its end.
    fn finish(&mut self, owner: &str) -> RunStatus {
        assert!(self.until(60 * HZ, |r| !r.run(owner).is_active()));
        self.run(owner)
    }

    /// Close the gateway, which writes what the recorder has.
    fn close(&mut self) {
        self.gateway.shutdown();
    }

    /// Every run file under `runs/<system>`, read, by name.
    fn files(&self, system: &str) -> Vec<(String, RunFile)> {
        let mut out = Vec::new();
        for path in walk(&self.dir.join("runs").join(system)) {
            if path.extension().is_some_and(|e| e == "vcrun") {
                let name = path.file_stem().unwrap().to_string_lossy().into_owned();
                out.push((name, run_file::read(&path).unwrap()));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Every line of every month's index under `runs/<system>`.
    fn index(&self, system: &str) -> Vec<Value> {
        walk(&self.dir.join("runs").join(system))
            .into_iter()
            .filter(|p| p.file_name().is_some_and(|n| n == "index.jsonl"))
            .flat_map(|p| {
                std::fs::read_to_string(p)
                    .unwrap()
                    .lines()
                    .map(|l| serde_json::from_str(l).unwrap())
                    .collect::<Vec<Value>>()
            })
            .collect()
    }

    /// The command log's `started` entries, from its files.
    fn logged_starts(&self) -> Vec<Value> {
        walk(&self.dir.join("log"))
            .into_iter()
            .flat_map(|p| {
                std::fs::read_to_string(p)
                    .unwrap()
                    .lines()
                    .map(|l| serde_json::from_str::<Value>(l).unwrap())
                    .collect::<Vec<_>>()
            })
            .filter(|l| l["kind"] == "behavior" && l["event"] == "started")
            .collect()
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(read) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in read.flatten() {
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
fn a_recipe_run_leaves_one_file_with_its_header_rows_and_footer() {
    let mut r = demo("descum");
    r.start_recipe("chamber", "process", "quick");
    assert_eq!(r.finish("chamber"), RunStatus::Succeeded);
    r.close();

    let files = r.files("chamber");
    assert_eq!(files.len(), 1, "one file");
    let (name, file) = &files[0];
    let h = &file.header;
    assert_eq!(&h.run, name);
    assert!(name.ends_with("-chamber-process"), "{name}");
    assert_eq!(
        (h.system.as_str(), h.behavior.as_str()),
        ("chamber", "process")
    );
    assert_eq!((h.period_ms, h.held_period_ms, h.cycle_ms), (100, 1000, 10));
    assert_eq!(h.columns.len(), 11);
    assert_eq!(h.columns[10].title, "Chamber pressure");
    assert_eq!(h.columns[1].unit.as_deref(), Some("sccm"));
    assert_eq!(h.row_bytes, 12 + 4 * 11);
    assert_eq!(h.user.as_deref(), Some("service"));
    assert_eq!(h.steps, ["Purge", "Descum"]);
    let recipe = h.recipe.as_ref().expect("a recipe");
    assert_eq!(recipe.name, "quick");
    assert_eq!(recipe.values["steps"][1]["o2_flow"], 50.0);
    assert_eq!(h.tool_run, None);

    // In the folder of its month.
    let path = walk(&r.dir.join("runs"))
        .into_iter()
        .find(|p| p.extension().is_some_and(|e| e == "vcrun"))
        .unwrap();
    // `VC_KEEP_RUN=<file>` keeps a copy, to look at with `head -2`.
    if let Ok(to) = std::env::var("VC_KEEP_RUN") {
        std::fs::copy(&path, to).unwrap();
    }
    let month = path.parent().unwrap();
    assert_eq!(
        month.parent().unwrap().parent().unwrap(),
        r.dir.join("runs/chamber")
    );

    // A row every 100 ms, and at the steps' edges in between.
    let rows = &file.rows;
    assert_eq!(rows[0].t_ms, 0);
    assert!(rows.windows(2).all(|w| w[1].t_ms - w[0].t_ms <= 100));
    assert!(
        rows.iter()
            .all(|row| row.status == Some(RowStatus::Running))
    );
    let steps: Vec<u8> = {
        let mut s: Vec<u8> = rows.iter().map(|row| row.step).collect();
        s.dedup();
        s
    };
    assert_eq!(steps, [NO_STEP, 0, 1, NO_STEP]);

    let footer = file.footer.as_ref().expect("a footer");
    assert_eq!(footer.outcome, "succeeded");
    assert_eq!(footer.rows, u64::try_from(rows.len()).unwrap());
    assert_eq!((footer.retries, footer.lost_rows), (0, 0));
    let counted: Vec<(Option<&str>, u64)> = footer
        .steps
        .iter()
        .map(|s| (s.name.as_deref(), s.counted_ms))
        .collect();
    // Each step's counted time is the recipe's, to a row's period.
    assert_eq!(counted.len(), 2);
    assert_eq!(counted[0].0, Some("Purge"));
    assert!((900..=1000).contains(&counted[0].1), "{counted:?}");
    assert!((1900..=2000).contains(&counted[1].1), "{counted:?}");

    // The index: a start line and an end line, naming the file.
    let index = r.index("chamber");
    assert_eq!(index.len(), 2);
    assert_eq!(index[0]["line"], "start");
    assert_eq!(index[0]["run"], name.as_str());
    assert_eq!(index[0]["recipe"]["name"], "quick");
    assert!(index[0].get("columns").is_none());
    assert!(index[0]["recipe"].get("values").is_none());
    assert_eq!(index[1]["line"], "end");
    assert_eq!(index[1]["outcome"], "succeeded");
    assert_eq!(index[1]["run"], name.as_str());

    // The command log's start entry names the run.
    let starts = r.logged_starts();
    let process = starts
        .iter()
        .find(|l| l["behavior"] == "chamber.process")
        .unwrap();
    assert_eq!(process["run"], name.as_str());
}

#[test]
fn a_run_with_no_recipe_has_one_column_and_a_behavior_with_no_log_no_file() {
    let mut r = demo("pump_down");
    // `vent` has no log.
    r.act("chamber", "vent", BehaviorAction::Start);
    r.cycles(5);
    r.act("chamber", "vent", BehaviorAction::Halt);
    r.cycles(5);
    assert!(r.files("chamber").is_empty());
    r.act("chamber", "pump_down", BehaviorAction::Start);
    r.cycles(50);
    r.act("chamber", "pump_down", BehaviorAction::Halt);
    r.cycles(5);
    r.close();
    let files = r.files("chamber");
    assert_eq!(files.len(), 1);
    let file = &files[0].1;
    assert_eq!(file.header.columns.len(), 1);
    assert_eq!(file.header.recipe, None);
    assert!(file.header.steps.is_empty());
    let footer = file.footer.as_ref().unwrap();
    assert_eq!(footer.outcome, "halted");
    assert_eq!(footer.cause.as_deref(), Some("halt by service"));
    // The vent's start entry has no run.
    let starts = r.logged_starts();
    let vent = starts
        .iter()
        .find(|l| l["behavior"] == "chamber.vent")
        .unwrap();
    assert!(vent.get("run").is_none());
}

#[test]
fn a_run_the_tool_started_has_the_tools_run_and_its_starter() {
    let mut r = demo("tool");
    r.start_recipe("tool", "run_recipe", "quick");
    assert_eq!(r.finish("tool"), RunStatus::Succeeded);
    r.close();
    let files = r.files("chamber");
    let process = files
        .iter()
        .find(|(_, f)| f.header.behavior == "process")
        .map(|(_, f)| f)
        .unwrap();
    let tool_run = process.header.tool_run.as_ref().expect("the tool's run");
    assert_eq!(tool_run.behavior, "tool.run_recipe");
    assert!(tool_run.started.is_some());
    assert_eq!(process.header.user.as_deref(), Some("service"));
    assert_eq!(process.header.recipe.as_ref().unwrap().name, "quick");
    assert_eq!(process.footer.as_ref().unwrap().outcome, "succeeded");
}

/// The descum recipe held 23 s into its Descum step by the O2 flow, left
/// waiting, and retried: rows Held, every 100 ms while `on_hold` runs,
/// then every `held_ms` while it waits; `retries` 1 after; a footer with
/// one retry on that step.
fn held_and_retried(name: &str, held_ms: u32) -> RunFile {
    let mut r = demo_held(name, held_ms);
    r.start_recipe("chamber", "process", "descum");
    let in_descum = |r: &Rig| {
        let s = r.status("chamber");
        s.step == Some(1) && s.held.is_none()
    };
    assert!(r.until(60 * HZ, in_descum));
    r.cycles(23 * HZ);
    // Half the O2 set point comes back.
    r.force("ai_mfc.o2_flow", Some(32767 / 4));
    assert!(r.until(5 * HZ, |r| {
        r.status("chamber").held.is_some_and(|h| h.waiting)
    }));
    r.cycles(30 * HZ);
    r.force("ai_mfc.o2_flow", None);
    r.act("chamber", "process", BehaviorAction::Retry);
    assert_eq!(r.finish("chamber"), RunStatus::Succeeded);
    r.close();
    let files = r.files("chamber");
    assert_eq!(files.len(), 1);
    let file = files.into_iter().next().unwrap().1;
    assert_eq!(file.header.held_period_ms, u64::from(held_ms));
    file
}

/// The gaps between the rows Held, in ms.
fn held_gaps(file: &RunFile) -> Vec<u32> {
    let held: Vec<u32> = file
        .rows
        .iter()
        .filter(|row| row.status == Some(RowStatus::Held))
        .map(|row| row.t_ms)
        .collect();
    held.windows(2).map(|w| w[1] - w[0]).collect()
}

#[test]
fn a_held_and_retried_run_has_its_rows_held_its_retry_and_the_held_period() {
    let file = held_and_retried("held", 1000);
    let gaps = held_gaps(&file);
    // Rows at the sample period while `on_hold` brings the flows to zero
    // (on the simulator in 30 ms, so one), a row as it starts to wait,
    // then one a second while it waits for an answer.
    assert!(gaps[0] <= 100, "{gaps:?}");
    assert!(
        gaps.iter().filter(|g| **g == 1000).count() >= 25,
        "{gaps:?}"
    );
    assert!(gaps.iter().all(|g| *g <= 1000), "{gaps:?}");
    let first_held = file
        .rows
        .iter()
        .position(|row| row.status == Some(RowStatus::Held))
        .unwrap();
    assert!(file.rows[..first_held].iter().all(|row| row.retries == 0));
    let last_held = file
        .rows
        .iter()
        .rposition(|row| row.status == Some(RowStatus::Held))
        .unwrap();
    assert!(
        file.rows[last_held + 1..]
            .iter()
            .all(|row| row.retries == 1)
    );
    let footer = file.footer.as_ref().unwrap();
    assert_eq!((footer.outcome.as_str(), footer.retries), ("succeeded", 1));
    let descum = footer
        .steps
        .iter()
        .find(|s| s.name.as_deref() == Some("Descum"))
        .unwrap();
    assert_eq!(descum.retries, 1);

    // The same with `held_period_ms` 5000: a row every 5 s while it waits.
    let file = held_and_retried("held-5s", 5000);
    let gaps = held_gaps(&file);
    assert!(gaps.iter().filter(|g| **g == 5000).count() >= 5, "{gaps:?}");
    assert!(gaps.iter().all(|g| *g <= 5000), "{gaps:?}");
}

#[test]
fn an_aborted_run_has_rows_through_on_abort_and_says_by_whom() {
    let mut r = demo("abort");
    r.start_recipe("chamber", "process", "quick");
    r.cycles(80);
    r.act("chamber", "process", BehaviorAction::Abort);
    assert_eq!(r.finish("chamber"), RunStatus::Aborted);
    r.close();
    let files = r.files("chamber");
    let file = &files[0].1;
    assert!(
        file.rows
            .iter()
            .any(|row| row.status == Some(RowStatus::Aborting))
    );
    let footer = file.footer.as_ref().unwrap();
    assert_eq!(footer.outcome, "aborted");
    assert_eq!(footer.cause.as_deref(), Some("abort by service"));
}

#[test]
fn a_run_left_without_its_end_is_cut_short_at_the_next_start() {
    let mut r = demo("cut");
    r.act("chamber", "pump_down", BehaviorAction::Start);
    r.cycles(30);
    // Closed with the run still going: no footer, no end line.
    r.close();
    let files = r.files("chamber");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].1.footer, None);
    assert!(!files[0].1.rows.is_empty());
    assert_eq!(r.index("chamber").len(), 1);
    // The next start of a recorder there ends it in the index.
    let again = Recorder::start(r.dir.join("runs")).unwrap();
    again.close();
    let index = r.index("chamber");
    assert_eq!(index.len(), 2);
    assert_eq!(index[1]["line"], "end");
    assert_eq!(index[1]["outcome"], "cut short");
    assert_eq!(index[1]["run"], files[0].0.as_str());
    // Once only.
    Recorder::start(r.dir.join("runs")).unwrap().close();
    assert_eq!(r.index("chamber").len(), 2);
}

#[cfg(unix)]
#[test]
fn with_the_runs_directory_read_only_a_run_runs_and_the_problem_is_shown() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("vc-recorder-readonly-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    std::fs::create_dir_all(dir.join("runs")).unwrap();
    std::fs::set_permissions(dir.join("runs"), std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(dir.join("runs/probe"), b"").is_ok() {
        // Running as root: permissions do not stop it. Nothing to test.
        make_writable(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    let mut r = demo_in(dir, true);
    r.start_recipe("chamber", "process", "quick");
    assert_eq!(r.finish("chamber"), RunStatus::Succeeded);
    // The recorder tries once a second.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while r.gateway.recorder_problem().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let problem = r.gateway.recorder_problem().expect("a problem");
    assert!(problem.contains("ermission"), "{problem}");
    assert_eq!(r.gateway.log_problem(), None, "the command log is written");
    r.close();
    assert!(r.files("chamber").is_empty());
    // The command log has the whole run.
    let starts = r.logged_starts();
    assert!(starts.iter().any(|l| l["behavior"] == "chamber.process"));
}

#[test]
fn without_a_recorder_nothing_is_written_and_the_run_goes_on() {
    let dir = std::env::temp_dir().join(format!("vc-recorder-none-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("recipes")).unwrap();
    let mut r = demo_in(dir, false);
    r.act("chamber", "pump_down", BehaviorAction::Start);
    r.cycles(30);
    assert_eq!(r.run("chamber"), RunStatus::Running);
    r.close();
    assert!(!r.dir.join("runs").exists());
}

#[test]
fn a_run_is_exported_at_operator_and_the_export_is_logged() {
    let mut r = demo("export");
    r.start_recipe("chamber", "process", "quick");
    assert_eq!(r.finish("chamber"), RunStatus::Succeeded);
    // Written within a flush of the end.
    let runs = r.gateway.runs().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while r.gateway.runs_finished() == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let list = runs.list(&vc_api::process_data::RunFilter::default());
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].end, vc_api::process_data::RunEnd::Succeeded);
    let id = list[0].id.clone();

    let out = r.dir.join("export");
    let viewer = Session::nobody();
    assert!(r.gateway.check_export(&viewer).is_err());
    assert!(r.gateway.export_run(&viewer, None, &id, &out).is_err());
    assert!(!out.exists());
    let operator = Session::login(Level::Operator);
    assert_eq!(r.gateway.check_export(&operator), Ok(()));
    let written = r.gateway.export_run(&operator, None, &id, &out).unwrap();
    let csv = &written[0];
    let rows = std::fs::read_to_string(csv).unwrap().lines().count() - 1;
    assert_eq!(rows as u64, list[0].rows);
    let logged: Vec<Value> = r
        .gateway
        .entries()
        .iter()
        .map(|e| serde_json::from_str::<Value>(&e.to_json()).unwrap())
        .filter(|l| l["command"] == "run_data.export")
        .collect();
    assert_eq!(logged.len(), 2);
    assert!(
        logged[0]["result"].as_str().unwrap().starts_with("denied"),
        "{}",
        logged[0]
    );
    assert_eq!(logged[1]["target"], id.as_str());
    assert!(
        logged[1]["result"].as_str().unwrap().contains("export"),
        "{}",
        logged[1]
    );
    r.close();
}

#[test]
fn a_running_behaviors_run_is_listed_as_running_and_read_to_its_last_flush() {
    let mut r = demo("running");
    r.act("chamber", "pump_down", BehaviorAction::Start);
    r.cycles(30);
    let runs = r.gateway.runs().unwrap();
    // The file is made at the next flush, within a second.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut list = Vec::new();
    while list.is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
        r.cycles(1);
        list = runs.list(&vc_api::process_data::RunFilter::default());
    }
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].end, vc_api::process_data::RunEnd::Running);
    let file = runs.read(&list[0].id).unwrap();
    assert_eq!(file.footer, None);
    assert!(!file.rows.is_empty());
    r.act("chamber", "pump_down", BehaviorAction::Halt);
    r.cycles(5);
    r.close();
}
