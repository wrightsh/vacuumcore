//! A tool made ready for its trials (Goal 23), and one of its trials for a
//! person to go on with: `--replay` (D226).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use vc_config::{
    BehaviorSource, CheckedRecipe, TRIALS_FILE, TrialsDef, check_recipe, parse_recipe,
    parse_trials, problems_text, resolve_behaviors,
};
use vc_trials::{Bench, Judge, Replay};

use crate::{Backend, CommonArgs, Homes, Location, Locations, Place, Start, Tool, ToolFile};

/// A tool's files, made ready for its trials.
pub struct TrialTool {
    /// `rie`.
    pub name: String,
    pub title: String,
    /// Its folder; `None` for a built-in tool.
    pub folder: Option<PathBuf>,
    /// What was read, and where it is.
    pub files: Vec<(&'static str, String)>,
    pub bench: Bench,
    /// Checked.
    pub recipes: Vec<(String, CheckedRecipe)>,
    /// `None` when the tool has no `trials.toml`.
    pub def: Option<TrialsDef>,
}

/// Read `tool` for its trials: the tool folder's files alone, or with
/// `as_started` what the station of `locations` has saved in their place, as
/// an application starts with it. Nothing is written.
pub fn load_trials(locations: &Locations, tool: &Tool, as_started: bool) -> Result<TrialTool> {
    let mut files = vec![
        ("bus", read_from(&locations.bus)),
        ("devices", read_from(&locations.devices)),
    ];
    let Some(folder) = locations.tool.as_ref().map(|c| &c.folder) else {
        bail!("only a tool with a tool folder has trials: name it with --tool");
    };
    let texts = folder.json_files("behaviors")?;
    let (behaviors, settings, recipes) = if as_started {
        let behaviors = crate::load_behaviors(locations, tool)?;
        for owner in &behaviors.owners {
            let saved = locations
                .behaviors_dir()
                .join(format!("{}.json", owner.name));
            if saved.is_file() {
                files.push(("behaviors", saved.display().to_string()));
            } else if let Some((_, own)) = texts.iter().find(|(name, _)| *name == owner.name) {
                files.push(("behaviors", own.name.clone()));
            }
        }
        let settings = crate::settings(locations, &behaviors)?;
        if settings.path().is_file() {
            files.push(("settings", settings.path().display().to_string()));
        }
        let entries = settings.entries(&behaviors);
        let saved = saved_recipes(locations.recipes_dir())?;
        (behaviors, entries, saved)
    } else {
        files.extend(texts.iter().map(|(_, f)| ("behaviors", f.name.clone())));
        let sources: Vec<BehaviorSource<'_>> = texts
            .iter()
            .map(|(owner, file)| BehaviorSource {
                owner,
                file: &file.name,
                text: &file.text,
            })
            .collect();
        let behaviors = resolve_behaviors(&sources, &tool.devices, &tool.bus)?;
        (behaviors, Vec::new(), Vec::new())
    };
    let saved = !recipes.is_empty();
    let texts = match saved {
        true => recipes,
        // An application writes these into its empty recipe folder.
        false => folder.json_files("recipes")?,
    };
    let mut recipes = Vec::new();
    for (name, file) in texts {
        let checked = parse_recipe(&file.text)
            .map_err(|p| vec![p])
            .and_then(|def| check_recipe(&def, &behaviors))
            .map_err(|p| format!("{}: {}", file.name, problems_text(&p)));
        match checked {
            Ok(checked) => {
                files.push(("recipes", file.name));
                recipes.push((name, checked));
            }
            // As an application: marked, and no reason not to start.
            Err(why) if saved => eprintln!("note: recipe left out: {why}"),
            Err(why) => bail!(why),
        }
    }
    let trials = folder.file(TRIALS_FILE)?;
    files.extend(trials.iter().map(|f| ("trials", f.name.clone())));
    let def = trials.map(|f| parse_trials(&f.name, &f.text)).transpose()?;
    let (bus, devices) = (tool.bus.clone(), tool.devices.clone());
    Ok(TrialTool {
        name: folder.def.name.clone(),
        title: tool.name.clone(),
        folder: (!folder.is_built_in()).then(|| folder.path("")),
        files,
        bench: Bench::new(bus, devices, behaviors, settings),
        recipes,
        def,
    })
}

/// The recipe files of a station, by name; none where there is no folder.
fn saved_recipes(dir: &Path) -> Result<Vec<(String, ToolFile)>> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let name = path.file_stem().and_then(|s| s.to_str());
        let (Some(name), true) = (name, path.extension().is_some_and(|e| e == "json")) else {
            continue;
        };
        let text = std::fs::read_to_string(&path);
        let file = ToolFile {
            name: path.display().to_string(),
            text: text.with_context(|| format!("reading {}", path.display()))?,
        };
        out.push((name.to_owned(), file));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn read_from(location: &Location) -> String {
    match &location.place {
        Place::Path(path) => path.display().to_string(),
        Place::BuiltIn { name, .. } => name.clone(),
        Place::Nothing => "none".to_owned(),
    }
}

/// `--replay <cell>`, and `--as-started` with it, for the application that
/// takes them.
pub const REPLAY_FLAGS: [(&str, bool); 2] = [("--replay", true), ("--as-started", false)];

/// The cell that `--replay` names, if it was given. An error where the other
/// arguments do not go with it: it is for the simulator alone, and its fault
/// and its plant are the trial's.
pub fn replay_asked(args: &CommonArgs) -> Result<Option<String>> {
    let as_started = args.extra("--as-started").is_some();
    let Some(cell) = args.extra("--replay").cloned().flatten() else {
        if as_started {
            bail!("--as-started goes with --replay: without it the station's files are read");
        }
        return Ok(None);
    };
    if args.backend != Backend::Sim {
        bail!("--replay is for the simulator: a trial is never run on the real bus");
    }
    let faults = !args.sim_fault.is_empty()
        || !args.sim_force.is_empty()
        || !args.sim_gas.is_empty()
        || !args.sim_instrument.is_empty();
    if faults || !args.loopback {
        bail!(
            "--replay sets the trial's own fault: leave out the other --sim flags and --no-loopback"
        );
    }
    let named = args.config.is_some()
        || args.devices.is_some()
        || args.behaviors.is_some()
        || args.recipes.is_some()
        || !args.catalogs.is_empty();
    if named && !as_started {
        bail!("--replay reads the tool folder alone: file flags go with --as-started");
    }
    Ok(Some(cell))
}

/// Where a replay of the tool folder's own files keeps what a station writes:
/// a folder of its own, taken away when this is dropped. So the files that
/// this station has saved are neither read nor written over.
pub struct ReplayHome(PathBuf);

impl ReplayHome {
    pub fn new() -> Result<Self> {
        for n in 0..100 {
            let name = format!("vacuumcore-replay-{}-{n}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e).with_context(|| format!("making {}", dir.display())),
            }
        }
        bail!(
            "no folder for the replay could be made in {}",
            std::env::temp_dir().display()
        )
    }

    /// The locations of a start that reads the tool folder alone. The command
    /// log, the passwords, and the access levels are this station's.
    pub fn locations(
        &self,
        args: &CommonArgs,
        start: &Start<'_>,
        homes: &Homes,
    ) -> Result<Locations> {
        let station = Locations::resolve(args, start, homes)?;
        let own = Homes {
            config: Some(self.0.join("config")),
            data: Some(self.0.join("data")),
            target_access: homes.target_access,
        };
        Ok(Locations {
            log: station.log,
            users: station.users,
            ..Locations::resolve(args, start, &own)?
        })
    }
}

impl Drop for ReplayHome {
    fn drop(&mut self) {
        // It holds nothing that anyone asked to keep.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Run the trial that `cell` names of `tool`, as `locations` has its files, to
/// one cycle before its fault.
pub fn replay(args: &CommonArgs, locations: &Locations, tool: &Tool, cell: &str) -> Result<Replay> {
    let read = load_trials(locations, tool, true)?;
    let Some(def) = &read.def else {
        bail!(
            "{} has no {TRIALS_FILE}: there is nothing to replay",
            read.title
        );
    };
    let (plan, problems) = read.bench.plan(def, &read.recipes);
    if !problems.is_empty() {
        bail!("wrong or missing:\n    {}", problems.join("\n    "));
    }
    let judge = Judge::new(&read.bench, def).map_err(|e| anyhow!(e))?;
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut words = args.tool.clone().unwrap_or(read.name);
    if args.extra("--as-started").is_some() {
        words += " --as-started";
    }
    let replay = judge.replay(&plan, cell, &words, threads);
    replay.map_err(|e| anyhow!("--replay: {e}"))
}

#[cfg(test)]
mod tests {
    use vc_api::local;
    use vc_rt::{Opening, RunnerConfig, spawn_opened};

    use super::*;
    use crate::{choose_tool, load_tool};

    fn args(words: &[&str]) -> CommonArgs {
        let words = words.iter().map(|w| (*w).to_owned());
        CommonArgs::parse(words, &REPLAY_FLAGS, "usage").unwrap()
    }

    #[test]
    fn a_replay_is_refused_with_what_does_not_go_with_it() {
        let cell = ["--tool", "rie", "--replay", "a / b"];
        let with = |more: &[&str]| replay_asked(&args(&[&cell, more].concat()));
        assert_eq!(with(&[]).unwrap().as_deref(), Some("a / b"));
        assert_eq!(replay_asked(&args(&["--tool", "rie"])).unwrap(), None);
        for (more, wanted) in [
            (&["--backend", "igh"][..], "--replay is for the simulator"),
            (&["--sim-fault", "bus:lost"], "the trial's own fault"),
            (&["--sim-force", "di.ch1=1"], "the trial's own fault"),
            (&["--no-loopback"], "the trial's own fault"),
            (&["--behaviors", "x"], "go with --as-started"),
        ] {
            let why = with(more).unwrap_err().to_string();
            assert!(why.contains(wanted), "{more:?}: {why}");
        }
        assert!(with(&["--as-started", "--behaviors", "x"]).is_ok());
        assert!(replay_asked(&args(&["--as-started"])).is_err());
    }

    /// The whole way of an application, but for its window: this station's own
    /// files are left alone, and one step sets the fault.
    #[test]
    fn a_step_from_the_start_of_a_replay_sets_its_fault() {
        let cell = "loadlock.vent / loadlock.v_rough:stuck @ before";
        let args = args(&["--tool", "rie", "--replay", cell]);
        let chosen = choose_tool(&args, true).unwrap();
        let start = Start {
            tool: chosen.as_ref(),
            ..Start::default()
        };
        let station = std::env::temp_dir().join(format!("vc-host-station-{}", std::process::id()));
        let homes = Homes {
            config: Some(station.join("config")),
            data: Some(station.join("data")),
            target_access: false,
        };
        let home = ReplayHome::new().unwrap();
        let locations = home.locations(&args, &start, &homes).unwrap();
        assert!(locations.behaviors_dir().starts_with(&home.0));
        assert!(locations.recipes_dir().starts_with(&home.0));
        assert!(locations.log_dir().starts_with(&station));
        assert!(locations.users_path().starts_with(&station));

        let tool = load_tool(&locations).unwrap();
        let mut replay = replay(&args, &locations, &tool, cell).unwrap();
        let next = replay.task.next_cycle();
        let mut sim = vc_sim::link_to(replay.task.backend_mut(), &tool.bus);
        // Before it runs here, the plant is there to look at.
        assert_eq!(sim.plant().cycle + 1, next);
        let behaviors = crate::load_behaviors(&locations, &tool).unwrap();
        let description = vc_io::describe_tool(&tool.bus, &tool.devices, &behaviors);
        let (mut client, core) = local::link(description, 16);
        let (hand, pace) = vc_io::pace();
        hand.pause();
        let opening = Opening {
            now: replay.now,
            commands: replay.commands,
        };
        let config = RunnerConfig::for_bus(&tool.bus);
        let runner = spawn_opened(replay.task, core, config, pace, opening).unwrap();
        assert_eq!(client.latest().cycle + 1, next);
        let mut run_to = |cycles: u64, cycle: u64| {
            assert!(hand.step(cycles));
            let give_up = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while client.latest().cycle < cycle {
                assert!(std::time::Instant::now() < give_up);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            client.latest().clone()
        };
        let owner = behaviors.owners.iter().position(|o| o.name == "loadlock");
        let owner = owner.unwrap();
        let s = run_to(1, next);
        assert_eq!(sim.plant().faults.iter().flatten().count(), 1);
        assert!(!s.owners[owner].run.is_active());
        // The behavior starts in the cycle after, by itself.
        assert!(run_to(1, next + 1).owners[owner].run.is_active());
        runner.stop().unwrap();
        let dir = home.0.clone();
        drop(home);
        assert!(!dir.exists() && !station.exists());
    }
}
