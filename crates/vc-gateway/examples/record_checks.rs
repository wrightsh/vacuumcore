//! Record demo flow checks for the Results subtab (Goal 13 step 13.12):
//! `flow_check_ar` on `ar_points`, run on the simulator at full speed with
//! the demo's own files, one run moved to each of the last days, and
//! written into a runs folder as the recorder writes them.
//!
//! ```text
//! cargo run --release -p vc-gateway --example record_checks -- <runs dir> [count]
//! ```
//!
//! Each run's MFC delivers a little more or less than it reads, as a real
//! one drifts; one run delivers 95 % (out of limit), one has gas passing
//! its valve in the hold, and from the middle on the flow tolerance is
//! 1.5 %, so its limit line steps. The runs are real: the recorder
//! calculated their results from their rows. Only their dates are moved.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::{Days, Local, NaiveTime, TimeZone};
use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, RunStatus};
use vc_api::local::{self, CoreEnd};
use vc_api::{Command, CycleStats, Level};
use vc_config::{
    BehaviorSource, Catalogue, DEMO_BEHAVIORS, DEMO_BUS, DEMO_DEVICES, DEMO_RECIPES, ResolvedBus,
    resolve, resolve_behaviors, resolve_devices,
};
use vc_gateway::run_file::{self, RunFile};
use vc_gateway::{
    CommandLog, Gateway, Library, Policy, RecipeLibrary, Recorder, Session, SettingsFile,
};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::{GasFault, SimBackend};

const HZ: u32 = 100;

struct Rig {
    gateway: Gateway,
    core: CoreEnd,
    task: CyclicTask<SimBackend>,
    bus: ResolvedBus,
    behaviors: vc_config::ResolvedBehaviors,
}

fn engineer() -> Session {
    Session::login(Level::Engineer)
}

impl Rig {
    fn new(work: &Path) -> Result<Self> {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin()?)?;
        let devices = resolve_devices("devices.toml", DEMO_DEVICES, &bus)?;
        let sources: Vec<BehaviorSource<'_>> = DEMO_BEHAVIORS
            .iter()
            .map(|(owner, text)| BehaviorSource {
                owner,
                file: "behaviors.json",
                text,
            })
            .collect();
        let behaviors = resolve_behaviors(&sources, &devices, &bus)?;
        let description = describe_tool(&bus, &devices, &behaviors);
        let policy = Policy::from_toml("access.toml", "", &description)?;
        let (client, mut core) = local::link(description, 64);
        let mut task = CyclicTask::with_behaviors(
            SimBackend::new(&bus, true),
            &bus,
            &devices,
            &behaviors,
            f64::from(HZ),
        );
        task.set_events(core.take_events().context("events")?);
        task.set_rows(core.take_rows().context("rows")?);
        std::fs::create_dir_all(work.join("recipes"))?;
        for (file, text) in DEMO_RECIPES {
            std::fs::write(work.join("recipes").join(format!("{file}.json")), text)?;
        }
        let mut gateway = Gateway::new(client, policy, "record_checks", f64::from(HZ));
        gateway.set_log(CommandLog::start(work.join("log"))?);
        gateway.set_recorder(Recorder::start(work.join("runs"))?);
        gateway.set_library(Library::new(
            work.join("behaviors"),
            &devices,
            &bus,
            &behaviors,
        ));
        gateway.set_settings(SettingsFile::load(work.join("settings.json"), &behaviors)?);
        gateway.set_recipes(RecipeLibrary::load(work.join("recipes"), &behaviors));
        Ok(Rig {
            gateway,
            core,
            task,
            bus,
            behaviors,
        })
    }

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

    fn chamber(&self) -> Result<(usize, vc_api::behavior::Owner)> {
        let owners = &self.gateway.description().owners;
        let n = owners
            .iter()
            .position(|o| o.name == "chamber")
            .context("no chamber")?;
        Ok((n, owners[n].owner))
    }

    fn run(&self) -> Result<RunStatus> {
        Ok(self.gateway.snapshot().owners[self.chamber()?.0].run)
    }

    fn behavior(&self, name: &str) -> Result<BehaviorId> {
        let o = &self.gateway.description().owners[self.chamber()?.0];
        let n = o
            .behaviors
            .iter()
            .position(|b| b.name == name)
            .with_context(|| format!("no behavior {name}"))?;
        Ok(BehaviorId(u8::try_from(n)?))
    }

    /// Run `behavior`, on `recipe` if given, to its end.
    fn run_to_end(&mut self, behavior: &str, recipe: Option<&str>) -> Result<RunStatus> {
        let (owner, id) = (self.chamber()?.1, self.behavior(behavior)?);
        match recipe {
            Some(r) => {
                self.gateway
                    .start_recipe(&engineer(), None, owner, id, r, &[])
                    .map_err(|e| anyhow::anyhow!("{behavior}: {e}"))?;
            }
            None => {
                let start = Command::Behavior {
                    owner,
                    behavior: id,
                    action: BehaviorAction::Start,
                    recipe: None,
                };
                self.gateway
                    .submit(&engineer(), None, start)
                    .map_err(|e| anyhow::anyhow!("{behavior}: {e}"))?;
            }
        }
        // Started, then to its end: at most an hour of bus time.
        for _ in 0..200 {
            if self.run()? == RunStatus::Running {
                break;
            }
            self.cycles(1);
        }
        for _ in 0..3600 * 10 {
            if !self.run()?.is_active() {
                break;
            }
            self.cycles(HZ / 10);
        }
        self.run()
    }

    /// Save the chamber's flow tolerance; the rest at their defaults.
    fn tolerance(&mut self, pct: f64) -> Result<()> {
        let owner = self.behaviors.owner("chamber").context("no chamber")?;
        let values: Vec<Option<f64>> = owner
            .settings
            .iter()
            .map(|s| (s.name == "flow_tolerance").then_some(pct))
            .collect();
        self.gateway
            .save_settings(&engineer(), None, "chamber", &values)
            .map_err(|e| anyhow::anyhow!("settings: {e}"))?;
        self.cycles(2);
        Ok(())
    }

    fn gas(&mut self, fault: GasFault) -> Result<()> {
        let flow = self.bus.signal("ai_mfc.ar_flow").context("no argon flow")?;
        if !self.task.backend_mut().set_gas_fault(flow, fault) {
            bail!("no gas line reads ai_mfc.ar_flow");
        }
        Ok(())
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

/// Write `file`, read from `bytes`, into `runs` as if it had started
/// `days_ago` days back at 09:00 plus `minute` minutes: renamed, its
/// header's start and its footer's end moved, its rows as they were, and
/// its lines added to that month's index. Its path.
fn place(runs: &Path, file: &RunFile, bytes: &[u8], days_ago: u64, minute: u32) -> Result<PathBuf> {
    let footer = file.footer.as_ref().context("a run with no footer")?;
    // The rows: after the first two lines, before the footer, whose
    // length is in the 8 bytes before the file's end mark.
    let n = bytes.len();
    let lines = bytes
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i)
        .nth(1)
        .context("no header")?;
    if n < 8 || &bytes[n - 4..] != run_file::END_MARK {
        bail!("{}: no end mark", file.header.run);
    }
    let len = u32::from_le_bytes([bytes[n - 8], bytes[n - 7], bytes[n - 6], bytes[n - 5]]);
    let footer_at = n
        .checked_sub(8 + usize::try_from(len)?)
        .context("a footer longer than the file")?;
    let rows = bytes.get(lines + 1..footer_at).context("no rows")?;
    let day = Local::now()
        .date_naive()
        .checked_sub_days(Days::new(days_ago))
        .context("a date")?;
    let time = NaiveTime::from_hms_opt(9, minute % 60, 0).context("a time")?;
    let started = Local
        .from_local_datetime(&day.and_time(time))
        .single()
        .context("a local time")?;
    let ended = started + chrono::Duration::milliseconds(i64::try_from(footer.duration_ms)?);
    let mut header = file.header.clone();
    header.run = run_file::run_id(&started, &header.system, &header.behavior);
    header.started.local = started.to_rfc3339_opts(chrono::SecondsFormat::Millis, false);
    let mut footer = footer.clone();
    footer.ended = ended.to_rfc3339_opts(chrono::SecondsFormat::Millis, false);
    let folder = run_file::month_dir(runs, &header.system, &started);
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{}.{}", header.run, run_file::EXTENSION));
    if path.exists() {
        bail!("{} is there already", path.display());
    }
    let mut out = run_file::header_bytes(&header);
    out.extend_from_slice(rows);
    out.extend(run_file::footer_bytes(&footer));
    std::fs::write(&path, out)?;
    let index = folder.join(run_file::INDEX);
    let mut text = std::fs::read_to_string(&index).unwrap_or_default();
    text.push_str(&run_file::index_start(&header));
    text.push('\n');
    text.push_str(&run_file::index_end(&footer, &header.run));
    text.push('\n');
    std::fs::write(&index, text)?;
    Ok(path)
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: record_checks <runs dir> [count]";
    let runs = PathBuf::from(args.next().context(usage)?);
    let count: u64 = match args.next() {
        Some(n) => n.parse().context(usage)?,
        None => 20,
    };
    let work = std::env::temp_dir().join(format!("vc-record-checks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let mut rig = Rig::new(&work)?;
    rig.cycles(10);
    let system = Command::System {
        system: 0,
        mode: Mode::Behavior,
    };
    rig.gateway
        .submit(&engineer(), None, system)
        .map_err(|e| anyhow::anyhow!("behavior mode: {e}"))?;
    rig.cycles(2);
    if rig.run_to_end("pump_down", None)? != RunStatus::Succeeded {
        bail!("pump_down did not succeed");
    }
    // A small drift of the MFC from run to run, the same each time.
    let mut seed: u64 = 0x5eed;
    let mut drift = || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) as f64 / f64::from(u32::MAX >> 1) - 0.5) * 1.6
    };
    for n in 0..count {
        let delivers = if n == 6 { 95.0 } else { 100.0 + drift() };
        let passing = if n == 13 { 0.3 } else { 0.0 };
        rig.gas(GasFault {
            delivers_pct: Some(delivers as f32),
            passing_sccm: Some(passing),
        })?;
        if n == count / 2 {
            rig.tolerance(1.5)?;
        }
        let status = rig.run_to_end("flow_check_ar", Some("ar_points"))?;
        println!(
            "run {}: {status:?} (delivers {delivers:.2} %, passing {passing} sccm)",
            n + 1
        );
        if status != RunStatus::Succeeded
            && rig.run_to_end("pump_down", None)? != RunStatus::Succeeded
        {
            bail!("pump_down did not succeed after run {}", n + 1);
        }
    }
    rig.gateway.shutdown();
    let mut files: Vec<(RunFile, Vec<u8>)> = walk(&work.join("runs"))
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == run_file::EXTENSION))
        .map(|p| {
            let bytes = std::fs::read(&p)?;
            let file = run_file::parse(&bytes)?;
            Ok::<_, anyhow::Error>((file, bytes))
        })
        .collect::<Result<_>>()?;
    files.retain(|(f, _)| f.header.behavior == "flow_check_ar");
    files.sort_by_key(|(f, _)| f.header.started.cycle);
    for (n, (file, bytes)) in files.iter().enumerate() {
        let days_ago = count - 1 - n as u64;
        let path = place(&runs, file, bytes, days_ago, (n as u32 * 7) % 60)?;
        println!("{}", path.display());
    }
    let _ = std::fs::remove_dir_all(&work);
    Ok(())
}
