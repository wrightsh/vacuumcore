//! VacuumCore operator application.
//!
//! Hosts the cyclic task in-process and talks to it only through the
//! `vc-api` command queue and snapshot (D2, D28), like `vc-bench`. It is
//! drawn entirely from a theme: code names tokens, never colours or sizes.

#![forbid(unsafe_code)]

mod alarms;
mod app;
mod asked;
mod behavior_ribbon;
mod behaviors;
mod canvas;
mod chart;
mod chart_view;
mod datalog;
mod edit_panel;
mod editor;
mod files;
mod icons;
mod layout_draft;
mod layout_edit;
mod layout_panel;
mod manual;
mod process_data;
mod recipe_editor;
mod recipes;
mod results_tab;
mod ribbon;
mod run;
mod run_draft;
mod run_edit;
mod run_panel;
mod setting_decls;
mod settings;
mod system_settings;
mod themes;
mod tray;
mod trend;

use anyhow::{Context, Result, anyhow};
use std::sync::Arc;

use vc_api::local;
use vc_gateway::{Gateway, Session};
use vc_host::{COMMON_USAGE, CommonArgs, Homes, Locations, Start};

use crate::app::{Host, OperatorApp};

/// Commands in flight between the application and the cyclic task.
const COMMAND_CAPACITY: usize = 64;

const USAGE: &str = "usage: vc-operator [options]\n\nWith no --tool, --config, or --devices, runs the demo tool, rie, on the\nsimulator.\n\n  --layout <file>       layout file: how each system is drawn (default:\n                        layout.json beside the behaviors directory; with\n                        none, a plain grid). A layout.toml of 0.13:\n                        cargo xtask layout-json converts it\n  --theme <name>        start in this theme (by name) instead of the\n                        saved choice\n";

fn usage() -> String {
    format!("{USAGE}{COMMON_USAGE}")
}

fn main() -> Result<()> {
    let args = CommonArgs::parse(
        std::env::args().skip(1),
        &[("--theme", true), ("--layout", true)],
        &usage(),
    )?;
    if args.help {
        println!("{}", usage());
        return Ok(());
    }
    // `--layout`, which only the operator takes.
    let given = args
        .extra("--layout")
        .cloned()
        .flatten()
        .map(std::path::PathBuf::from);
    let saved = settings::default_path()
        .map(|p| settings::Settings::load(&p))
        .unwrap_or_default();
    // `--tool`, or the demo tool on the simulator (D157). With no tool on
    // the real bus the default stays the bench and its valve, as in 0.13.
    let chosen = vc_host::choose_tool(&args, true)?;
    let start = Start {
        tool: chosen.as_ref(),
        default_devices: Some((
            "tools/bench/devices.toml (built in)",
            vc_config::BENCH_DEVICES,
        )),
        layout: given.as_deref(),
    };
    // Every location, once (D159).
    let locations = Locations::resolve(&args, &start, &Homes::here())?;
    if vc_host::where_command(&args, &locations, &settings::Storage::per_user().rows()) {
        return Ok(());
    }
    // Files of 0.13 that this tool has no own copy of yet: named, never
    // moved or read (D158). The Files section names them all.
    for left in locations.notes_from_0_13() {
        eprintln!("note: {left}");
    }
    // The recipe folder is the station's, in the station file (D158).
    // One an earlier version kept in this screen's own settings is named
    // while the station has chosen nothing, and never used.
    let tool_name = chosen.as_ref().map(|t| t.folder.def.name.as_str());
    if let Some(old) = saved.old_recipes_dir(tool_name)
        && locations.recipes_are_default()
        && !locations
            .station_file
            .as_path()
            .is_some_and(std::path::Path::exists)
    {
        eprintln!(
            "note: not used: the recipe folder an earlier version kept in this screen's \
             own settings, {}. Recipes are read from {}; to change that, log in as admin \
             and press Change… on the Recipes row of Settings, Files",
            old.display(),
            locations.recipes_dir().display()
        );
    }
    if vc_host::set_password_command(&args, &locations)? {
        return Ok(());
    }
    let requested_theme = args.extra("--theme").and_then(|v| v.clone());

    let tool = vc_host::load_tool(&locations)?;
    if vc_host::sim_list_command(&args, &tool) {
        return Ok(());
    }
    // The station's file for an owner, or the tool folder's. A bad
    // behavior file stops startup, like a bad device file.
    let behaviors = vc_host::load_behaviors(&locations, &tool)?;
    // Before the cyclic thread starts: a bad value stops startup (D141).
    let system_settings = vc_host::settings(&locations, &behaviors)?;
    // The tool folder's layout until one is saved (Goal 14). A problem
    // stops startup.
    let layout = vc_host::layout(&locations, &tool.devices)?;
    // `sim` is the way into the simulator, and goes to its window. On the
    // real bus there is none (D191, D217).
    let vc_host::Opened {
        backend,
        label: backend_label,
        sim,
        pace,
        faults_at_start,
        faults_to_come,
    } = vc_host::open_backend(&args, &tool.bus, &tool.catalogue)?;
    let (hand, pace) = pace.unzip();
    let sim_view = sim.map(|handle| {
        let names = vc_host::signal_names(&tool.bus, &tool.devices);
        let names = names.into_iter().map(|n| vc_simview::Name {
            signal: n.signal,
            device: n.device,
            system: n.system,
            status_bit: n.status_bit,
        });
        let systems = tool
            .devices
            .systems
            .iter()
            .map(|s| s.title.clone())
            .collect();
        let mut view =
            vc_simview::SimView::new(handle, names.collect(), systems, tool.bus.cycle_ms);
        view.started_with(&faults_at_start, faults_to_come);
        view.set_open(args.sim_window);
        view.set_pace(hand);
        view
    });
    let config = vc_host::runner_config(&args, &tool.bus);
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    let description = vc_io::describe_tool(&tool.bus, &tool.devices, &behaviors);
    let policy = vc_host::load_policy(&args, &locations, &description)?;
    let recorder = vc_host::start_recorder(&locations, &policy)?;
    let (client, core) = local::link(description, COMMAND_CAPACITY);
    let runner = vc_rt::spawn_paced(
        backend,
        &tool.bus,
        &tool.devices,
        &behaviors,
        core,
        config,
        pace,
    )
    .context("starting the cyclic thread")?;
    let signal_exit = vc_host::exit_on_signal(runner.stopper())?;
    for warning in &runner.rt_status().warnings {
        eprintln!("warning: {warning}");
    }
    let backend_label = format!("{backend_label}, {}", runner.rt_status());
    let mut gateway = Gateway::new(client, policy, "vc-operator", cycle_rate_hz);
    gateway.set_log(vc_host::start_log(&locations)?);
    gateway.set_recorder(recorder);
    gateway.set_library(vc_host::library(&locations, &tool, &behaviors)?);
    gateway.set_settings(system_settings);
    // The tool folder's recipes into an empty recipe folder, the first
    // time.
    vc_host::seed_tool_recipes(&locations)?;
    gateway.set_recipes(vc_host::recipes(&locations, &behaviors)?);
    // The tool folder's run screen until one is saved (Goal 10).
    gateway.set_run_screen(vc_host::run_screen(&locations)?);
    gateway.set_layout(layout);
    // Nobody is logged in at the start: the station is at Viewer (D60).
    let session = Session::nobody();
    let users = Arc::new(vc_host::users(&locations));
    let mut app = OperatorApp::new(
        gateway,
        session,
        Some(runner),
        Host {
            tool_name: tool.name,
            backend_label,
            cycle_rate_hz,
            users,
            locations: Some(locations.clone()),
            backend: args.backend,
        },
        settings::Storage::per_user(),
        requested_theme.as_deref(),
    );
    app.set_sim_view(sim_view);

    let title = match &locations.tool {
        Some(t) => format!("VacuumCore — {}", t.folder.def.title),
        None => "VacuumCore".to_owned(),
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([1100.0, 760.0]),
        ..Default::default()
    };
    // The app (and with it the runner) is dropped when the window closes,
    // which runs the shutdown cycles with all outputs at their safe values.
    // A signal closes the window the same way, after switching the outputs
    // off; `finish` then exits with the signal's status.
    let on_signal = signal_exit.clone();
    let result = eframe::run_native(
        "VacuumCore",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            on_signal.on_signal_close(move || {
                // This one by name: from another thread "the current window"
                // may be the simulator's, which would close alone.
                let main = eframe::egui::ViewportId::ROOT;
                ctx.send_viewport_cmd_to(main, eframe::egui::ViewportCommand::Close);
                ctx.request_repaint_of(main);
            });
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow!("application failed: {e}"));
    signal_exit.finish(result)
}
