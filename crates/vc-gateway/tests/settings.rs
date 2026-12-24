//! A system's settings through the gateway and the cyclic task (Goal 13
//! step 13.3, D141, D142), on the demo tool's simulator: the table on the
//! load ring, `settings.save` at its level and logged with old and new
//! values, refused while the system runs, and every setting in a run
//! file's header.

#![allow(clippy::unwrap_used)] // test helpers

use std::path::{Path, PathBuf};

use serde_json::Value;
use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::{Command, CycleStats, Level};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_PUMPED, SettingDef,
    parse_behavior_file, resolve, resolve_behaviors, resolve_devices,
};
use vc_gateway::run_file::{self, RunFile};
use vc_gateway::{
    CommandLog, Denial, Edit, EditError, Gateway, Library, Policy, Recorder, Session, SettingsFile,
    Tab,
};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::SimBackend;

const HZ: u32 = 100;

/// The chamber pumped to 1 mTorr (`DEMO_PUMPED`). `wait_base` waits up
/// to half a second for the gauge to be below `threshold`, then `dwell`;
/// `hold` runs for ten minutes.
const CHAMBER: &str = r#"{ "states": ["done"],
  "settings": [
    { "name": "threshold", "title": "Threshold", "type": "float", "unit": "Torr",
      "min": 1e-6, "max": 1, "default": 1e-4 },
    { "name": "dwell", "type": "time", "min": 0.1, "max": 60, "default": 0.2 } ],
  "behaviors": [
    { "name": "wait_base",
      "log": { "entries": [ { "variable": "g_chamber.pressure" } ] },
      "results": [ { "name": "drift", "kind": "rate", "variable": "g_chamber.pressure",
                     "window": "dwell", "unit": "mTorr/min", "max": 10 } ],
      "root": { "kind": "sequence", "children": [
        { "kind": "wait_until", "timeout_ms": 500,
          "conditions": [ { "device": "g_chamber", "below": { "setting": "threshold" } } ] },
        { "kind": "wait", "ms": { "setting": "dwell" }, "window": "dwell" },
        { "kind": "set_state", "state": "done" } ] } },
    { "name": "hold", "root": { "kind": "wait", "ms": 600000 } } ] }"#;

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

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-settings-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The demo tool with [`CHAMBER`], `settings.json` as `saved` if given,
/// and `access` as `access.toml`; the chamber in Behavior.
fn rig(name: &str, saved: Option<&str>, access: &str) -> Rig {
    let dir = dir(name);
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let sources = [
        BehaviorSource {
            owner: "chamber",
            file: "chamber.json",
            text: CHAMBER,
        },
        BehaviorSource {
            owner: "loadlock",
            file: "loadlock.json",
            text: DEMO_BEHAVIORS[2].1,
        },
    ];
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    let description = describe_tool(&bus, &devices, &behaviors);
    let policy = Policy::from_toml("access.toml", access, &description).unwrap();
    let (client, mut core) = local::link(description, 64);
    let mut sim = SimBackend::new(&bus, true);
    for (signal, raw) in DEMO_PUMPED {
        sim.force_input(bus.signal(signal).unwrap(), Some(raw));
    }
    let mut task = CyclicTask::with_behaviors(sim, &bus, &devices, &behaviors, f64::from(HZ));
    task.set_events(core.take_events().unwrap());
    task.set_rows(core.take_rows().unwrap());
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
    let mut r = Rig {
        gateway,
        core,
        task,
        dir,
    };
    r.cycles(10);
    let system = r.system();
    r.gateway
        .submit(
            &Session::login(Level::Service),
            None,
            Command::System {
                system,
                mode: Mode::Behavior,
            },
        )
        .unwrap();
    r.cycles(2);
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
            self.gateway.poll();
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

    fn run(&self) -> RunStatus {
        self.gateway.snapshot().owners[self.chamber().0].run
    }

    fn start(&mut self, behavior: u8) {
        let command = Command::Behavior {
            owner: self.chamber().1,
            behavior: BehaviorId(behavior),
            action: BehaviorAction::Start,
            recipe: None,
        };
        self.gateway
            .submit(&Session::login(Level::Service), None, command)
            .unwrap();
        self.cycles(2);
    }

    /// Run `wait_base` to its end; how it ended and in how many cycles.
    fn wait_base(&mut self) -> (RunStatus, u32) {
        self.start(0);
        for n in 0..500 {
            if self.run() != RunStatus::Running {
                return (self.run(), n);
            }
            self.cycles(1);
        }
        (self.run(), 500)
    }

    fn save(&mut self, level: Level, values: &[Option<f64>]) -> Result<(), EditError> {
        let result = self.gateway.save_settings(
            &Session::login(level),
            Some(Tab::Settings),
            "chamber",
            values,
        );
        self.cycles(2);
        result
    }

    fn file(&self) -> Option<Value> {
        let text = std::fs::read_to_string(self.dir.join("settings.json")).ok()?;
        Some(serde_json::from_str(&text).unwrap())
    }

    /// Every `settings.save` line of the command log, once there are
    /// `n`: the log is written on a thread of its own.
    fn saves(&self, n: usize) -> Vec<Value> {
        for _ in 0..500 {
            let lines = self.save_lines();
            if lines.len() >= n {
                return lines;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        self.save_lines()
    }

    fn save_lines(&self) -> Vec<Value> {
        let mut out = Vec::new();
        for path in walk(&self.dir.join("log")) {
            for line in std::fs::read_to_string(path).unwrap().lines() {
                let v: Value = serde_json::from_str(line).unwrap();
                if v["command"] == "settings.save" {
                    out.push(v);
                }
            }
        }
        out
    }

    fn run_files(&mut self) -> Vec<RunFile> {
        self.gateway.shutdown();
        walk(&self.dir.join("runs"))
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "vcrun"))
            .map(|p| run_file::read(&p).unwrap())
            .collect()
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
    out.sort();
    out
}

#[test]
fn a_saved_threshold_is_what_the_next_run_waits_for() {
    let mut r = rig("threshold", None, "");
    // 1e-4 Torr by default; the chamber is at 1 mTorr.
    assert_eq!(r.wait_base().0, RunStatus::Failed);
    r.save(Level::Engineer, &[Some(1e-2), None]).unwrap();
    let (ended, cycles) = r.wait_base();
    assert_eq!(ended, RunStatus::Succeeded);
    // The dwell's default, 0.2 s.
    assert!((15..40).contains(&cycles), "{cycles}");

    // Only the saved value is in the file.
    assert_eq!(
        r.file().unwrap(),
        serde_json::json!({ "chamber": { "threshold": 1e-2 } })
    );
}

#[test]
fn a_saved_time_is_what_the_next_wait_waits() {
    let mut r = rig("time", Some(r#"{ "chamber": { "threshold": 0.01 } }"#), "");
    let (_, short) = r.wait_base();
    r.save(Level::Engineer, &[Some(1e-2), Some(1.0)]).unwrap();
    let (ended, long) = r.wait_base();
    assert_eq!(ended, RunStatus::Succeeded);
    assert!(long >= short + 75, "{short} then {long}");
}

#[test]
fn settings_json_at_startup_is_what_the_task_reads() {
    let mut r = rig(
        "startup",
        Some(r#"{ "chamber": { "threshold": 0.01 } }"#),
        "",
    );
    assert_eq!(r.wait_base().0, RunStatus::Succeeded);
    let saved = r.gateway.settings().unwrap().system("chamber").unwrap();
    assert_eq!(saved.values, [0.01, 0.2]);
    assert_eq!(saved.saved, [true, false]);
}

#[test]
fn a_bad_settings_file_stops_startup_with_the_system_and_the_name() {
    let dir = dir("bad");
    let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
    let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus).unwrap();
    let sources = [BehaviorSource {
        owner: "chamber",
        file: "chamber.json",
        text: CHAMBER,
    }];
    let behaviors = resolve_behaviors(&sources, &devices, &bus).unwrap();
    std::fs::write(
        dir.join("settings.json"),
        r#"{ "chamber": { "threshold": 5 } }"#,
    )
    .unwrap();
    let e = SettingsFile::load(dir.join("settings.json"), &behaviors).unwrap_err();
    let text = e.to_string();
    assert!(
        text.contains(
            "system `chamber`, setting `threshold`: 5 is outside the limits, 1e-6 to 1 Torr"
        ) || text.contains("system `chamber`, setting `threshold`: 5 is outside the limits"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_save_needs_engineer_and_access_toml_can_change_that() {
    let mut r = rig("level", None, "");
    let service = Session::login(Level::Service);
    assert_eq!(
        r.gateway.check_settings_save(&service, "chamber"),
        Err(Denial::Level(Level::Engineer))
    );
    assert_eq!(
        r.save(Level::Service, &[Some(1e-2), None]),
        Err(EditError::Denied(Denial::Level(Level::Engineer)))
    );
    assert!(r.file().is_none(), "nothing written");
    assert_eq!(
        r.gateway
            .check_settings_save(&Session::login(Level::Engineer), "chamber"),
        Ok(())
    );
    // The tool and a system without settings have none to save.
    assert_eq!(
        r.gateway
            .check_settings_save(&Session::login(Level::Admin), "tool"),
        Err(Denial::Unknown)
    );
    assert_eq!(
        r.gateway
            .check_settings_save(&Session::login(Level::Admin), "loadlock"),
        Err(Denial::Unknown)
    );

    let r = rig(
        "level-lowered",
        None,
        "[system.chamber]\n\"settings.save\" = { level = \"service\", lower = \"test\" }\n",
    );
    assert_eq!(r.gateway.check_settings_save(&service, "chamber"), Ok(()));
}

#[test]
fn a_save_is_logged_with_each_change_old_and_new() {
    let mut r = rig("log", Some(r#"{ "chamber": { "dwell": 5 } }"#), "");
    r.save(Level::Engineer, &[Some(1e-2), None]).unwrap();
    let saves = r.saves(1);
    assert_eq!(saves.len(), 1);
    let line = &saves[0];
    assert_eq!(line["target"], "chamber");
    assert_eq!(line["level"], "engineer");
    assert_eq!(
        line["settings"],
        serde_json::json!([
            { "name": "threshold", "old": 1e-4, "new": 1e-2, "old_default": true,
              "new_default": false, "unit": "Torr" },
            { "name": "dwell", "old": 5.0, "new": 0.2, "old_default": false,
              "new_default": true, "unit": "s" } ])
    );
    let result = line["result"].as_str().unwrap();
    assert!(
        result.contains("threshold 0.0001 Torr (default) → 0.01 Torr")
            && result.contains("dwell 5 s → 0.2 s (default)"),
        "{result}"
    );
}

#[test]
fn a_save_is_refused_while_a_behavior_of_the_system_runs() {
    let mut r = rig("running", None, "");
    r.start(1);
    assert_eq!(r.run(), RunStatus::Running);
    let engineer = Session::login(Level::Engineer);
    let refused = Err(Denial::Refused("a behavior of the system is running"));
    assert_eq!(r.gateway.check_settings_save(&engineer, "chamber"), refused);
    assert_eq!(
        r.save(Level::Engineer, &[Some(1e-2), None]),
        refused.map_err(EditError::Denied)
    );
    assert!(r.file().is_none());
    let line = &r.saves(1)[0];
    assert!(
        line["result"]
            .as_str()
            .unwrap()
            .contains("a behavior of the system is running"),
        "{line}"
    );
}

#[test]
fn a_value_outside_its_limits_is_refused_and_nothing_written() {
    let mut r = rig("limits", None, "");
    for (values, says) in [
        (
            vec![Some(2.0), None],
            "setting `threshold`: 2 Torr is outside the limits, 0.000001 to 1 Torr",
        ),
        (
            vec![None, Some(0.0)],
            "setting `dwell`: 0 s is outside the limits",
        ),
        (vec![Some(f64::NAN), None], "setting `threshold`: NaN"),
        (vec![None], "has 2 settings, and 1 values were given"),
    ] {
        match r.save(Level::Engineer, &values) {
            Err(EditError::Problem(text)) => assert!(text.contains(says), "{text}"),
            other => panic!("{values:?}: {other:?}"),
        }
    }
    assert!(r.file().is_none());
    // The task still has the defaults.
    assert_eq!(r.wait_base().0, RunStatus::Failed);
}

#[test]
fn a_run_files_header_has_every_setting_of_its_system() {
    let mut r = rig(
        "header",
        Some(r#"{ "chamber": { "threshold": 0.01 } }"#),
        "",
    );
    assert_eq!(r.wait_base().0, RunStatus::Succeeded);
    let files = r.run_files();
    assert_eq!(files.len(), 1);
    let settings = &files[0].header.settings;
    let shown: Vec<_> = settings
        .iter()
        .map(|s| (s.name.as_str(), s.value, s.unit.as_deref(), s.default))
        .collect();
    assert_eq!(
        shown,
        [
            ("threshold", 0.01, Some("Torr"), false),
            ("dwell", 0.2, Some("s"), true)
        ]
    );
    assert_eq!(settings[0].title.as_deref(), Some("Threshold"));

    // The window (Goal 13 step 13.4): named in the header, numbered in
    // the rows, 0.2 s of them at one row in ten cycles.
    assert_eq!(files[0].header.windows, ["dwell"]);
    // The result (Goal 13 step 13.5), as the run started with it.
    let results = &files[0].header.results;
    assert_eq!(results.len(), 1);
    let drift = &results[0];
    assert_eq!(
        (
            drift.name.as_str(),
            drift.kind.as_str(),
            drift.unit.as_str()
        ),
        ("drift", "rate", "mTorr/min")
    );
    assert_eq!(
        (drift.column, drift.window_number, drift.per_step),
        (0, 1, false)
    );
    assert_eq!(drift.max, Some(run_file::SpecNumber::Number(10.0)));
    let marked: Vec<u32> = files[0]
        .rows
        .iter()
        .filter(|r| vc_api::process_data::window_of(r.flags) == 1)
        .map(|r| r.t_ms)
        .collect();
    assert!(!marked.is_empty());
    let span = marked.last().unwrap() - marked.first().unwrap();
    assert!((150..=220).contains(&span), "{marked:?}");
    // Its value (Goal 13 step 13.6): none, from three rows.
    let footer = files[0].footer.as_ref().unwrap();
    assert_eq!(footer.results.len(), 1);
    assert_eq!(footer.results[0].value, None);
    assert!(
        footer.results[0]
            .reason
            .as_ref()
            .unwrap()
            .contains("fewer than 10"),
        "{:?}",
        footer.results[0]
    );
}

#[test]
fn the_recorder_calculates_a_runs_results_when_it_ends() {
    let mut r = rig(
        "calculated",
        Some(r#"{ "chamber": { "threshold": 0.01, "dwell": 2 } }"#),
        "",
    );
    assert_eq!(r.wait_base().0, RunStatus::Succeeded);
    // A second run that fails at its first wait: no value, and why.
    r.save(Level::Engineer, &[Some(1e-6), None]).unwrap();
    assert_eq!(r.wait_base().0, RunStatus::Failed);
    let mut files = r.run_files();
    files.sort_by_key(|f| f.header.started.cycle);
    assert_eq!(files.len(), 2);
    let footer = files[0].footer.as_ref().unwrap();
    let drift = &footer.results[0];
    // The pumped chamber holds steady: about 0 mTorr/min, under 10.
    assert_eq!(
        (drift.name.as_str(), drift.unit.as_str()),
        ("drift", "mTorr/min")
    );
    assert!(drift.value.unwrap().abs() < 1.0, "{drift:?}");
    assert_eq!(drift.verdict, Some(run_file::Verdict::InLimit));
    assert!((19..=21).contains(&drift.rows.unwrap()), "{drift:?}");
    assert_eq!(drift.max, Some(10.0));
    let failed = &files[1].footer.as_ref().unwrap().results[0];
    assert_eq!(failed.value, None);
    assert_eq!(failed.reason.as_deref(), Some("the run ended failed"));
    // The index's end lines have them too.
    let index = walk(&r.dir.join("runs"))
        .into_iter()
        .find(|p| p.ends_with(run_file::INDEX))
        .unwrap();
    let text = std::fs::read_to_string(index).unwrap();
    let ends: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|v| v["line"] == "end")
        .collect();
    assert_eq!(ends[0]["results"][0]["verdict"], "in_limit");
    assert_eq!(ends[1]["results"][0]["reason"], "the run ended failed");
}

/// Declare the chamber's settings anew as Admin.
fn redeclare(r: &mut Rig, edit: impl FnOnce(&mut Vec<SettingDef>)) -> Result<(), EditError> {
    let library = r.gateway.library().unwrap();
    let mut settings = library
        .behaviors()
        .owner("chamber")
        .unwrap()
        .file()
        .settings;
    edit(&mut settings);
    let result = r.gateway.edit_behavior(
        &Session::login(Level::Admin),
        None,
        "chamber",
        Edit::Settings { settings },
    );
    r.cycles(2);
    result
}

#[test]
fn new_declarations_keep_saved_values_by_name_and_refuse_one_out_of_new_limits() {
    let mut r = rig(
        "redeclare",
        Some(r#"{ "chamber": { "threshold": 0.01, "dwell": 5 } }"#),
        "",
    );
    // `dwell` is saved as 5 s: a maximum of 2 s is refused.
    let narrowed = redeclare(&mut r, |s| {
        s[1].max = Some(2.0);
        s[1].default = Some(1.0);
    });
    match narrowed {
        Err(EditError::Problem(text)) => assert!(
            text.contains(
                "system `chamber`, setting `dwell` is saved as 5 s, outside its new limits"
            ),
            "{text}"
        ),
        other => panic!("{other:?}"),
    }

    // A new setting has its default; the saved ones keep their values,
    // by name, wherever they now are.
    redeclare(&mut r, |s| {
        s.insert(
            0,
            parse_behavior_file(
                r#"{ "settings": [ { "name": "volume", "type": "float", "unit": "l",
                     "min": 1, "max": 500, "default": 20 } ] }"#,
            )
            .unwrap()
            .settings
            .remove(0),
        );
    })
    .unwrap();
    let saved = r.gateway.settings().unwrap().system("chamber").unwrap();
    assert_eq!(saved.values, [20.0, 0.01, 5.0]);
    assert_eq!(saved.saved, [false, true, true]);
    // The task reads `threshold` at its new place.
    assert_eq!(r.wait_base().0, RunStatus::Succeeded);

    // A removed setting's saved value leaves the file.
    redeclare(&mut r, |s| {
        s.remove(2);
    })
    .unwrap_err();
    // `wait_base` reads `dwell`, so it cannot go; `volume` can.
    redeclare(&mut r, |s| {
        s.remove(0);
    })
    .unwrap();
    assert_eq!(
        r.file().unwrap(),
        serde_json::json!({ "chamber": { "threshold": 0.01, "dwell": 5 } })
    );
}

#[test]
fn a_change_to_the_settings_table_is_refused_while_the_system_runs() {
    let mut r = rig("redeclare-running", None, "");
    r.start(1);
    let added = redeclare(&mut r, |s| {
        s.push(
            parse_behavior_file(
                r#"{ "settings": [ { "name": "volume", "type": "float",
                     "min": 1, "max": 500, "default": 20 } ] }"#,
            )
            .unwrap()
            .settings
            .remove(0),
        );
    });
    assert_eq!(
        added,
        Err(EditError::Denied(Denial::Refused(
            "a behavior of the system is running"
        )))
    );
}
