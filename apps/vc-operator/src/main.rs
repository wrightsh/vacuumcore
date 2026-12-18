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
mod icons;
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
use vc_config::ResolvedLayout;
use vc_gateway::{Gateway, Session};
use vc_host::{Backend, BuiltInTool, COMMON_USAGE, CommonArgs, Tool};

use crate::app::{Host, OperatorApp};

/// Commands in flight between the application and the cyclic task.
const COMMAND_CAPACITY: usize = 64;

const USAGE: &str = "usage: vc-operator [options]\n\nOn the simulator, with no --config or --devices, runs the built-in demo tool.\n\n  --layout <file>       layout file, layout.json: how each system is drawn\n                        (default: a plain grid of icons). A layout.toml\n                        of 0.13: cargo xtask layout-json converts it\n  --theme <name>        start in this theme (by name) instead of the\n                        saved choice\n";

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
    if vc_host::set_password_command(&args)? {
        return Ok(());
    }
    let requested_theme = args.extra("--theme").and_then(|v| v.clone());

    // The demo tool exists only on the simulator. On the real bus the
    // default stays the bench and its valve.
    let demo = (args.backend == Backend::Sim).then_some(BuiltInTool {
        name: "demo-tool",
        bus: vc_config::DEMO_BUS,
        devices: vc_config::DEMO_DEVICES,
    });
    let uses_demo = demo.is_some() && args.config.is_none() && args.devices.is_none();
    let tool = vc_host::load_tool(
        &args,
        demo,
        Some((
            "configs/bench-devices.toml (built in)",
            vc_config::BENCH_DEVICES,
        )),
    )?;
    // A bad behavior file stops startup, like a bad device file.
    let demo_behaviors: &[(&str, &str)] = if uses_demo {
        &vc_config::DEMO_BEHAVIORS
    } else {
        &[]
    };
    let behaviors = vc_host::load_behaviors(&args, &tool, demo_behaviors)?;
    // Before the cyclic thread starts: a bad value stops startup (D141).
    let system_settings = vc_host::settings(&args, &behaviors)?;
    let layout = load_layout(&args, &tool, uses_demo)?;
    for warning in &layout.warnings {
        eprintln!("warning: {warning}");
    }
    let (backend, backend_label) = vc_host::open_backend(&args, &tool.bus, &tool.catalogue)?;
    let config = vc_host::runner_config(&args, &tool.bus);
    let cycle_rate_hz = 1.0 / config.period.as_secs_f64();
    let description = vc_io::describe_tool(&tool.bus, &tool.devices, &behaviors);
    let policy = vc_host::load_policy(&args, &description)?;
    let recorder = vc_host::start_recorder(&args, &policy)?;
    let (client, core) = local::link(description, COMMAND_CAPACITY);
    let runner =
        vc_rt::spawn_with_behaviors(backend, &tool.bus, &tool.devices, &behaviors, core, config)
            .context("starting the cyclic thread")?;
    let signal_exit = vc_host::exit_on_signal(runner.stopper())?;
    for warning in &runner.rt_status().warnings {
        eprintln!("warning: {warning}");
    }
    let backend_label = format!("{backend_label}, {}", runner.rt_status());
    let mut gateway = Gateway::new(client, policy, "vc-operator", cycle_rate_hz);
    gateway.set_log(vc_host::start_log(&args)?);
    gateway.set_recorder(recorder);
    gateway.set_library(vc_host::library(&args, &tool, &behaviors)?);
    gateway.set_settings(system_settings);
    // `--recipes`, then the folder chosen in Settings, then the default.
    let saved = settings::default_path()
        .map(|p| settings::Settings::load(&p))
        .unwrap_or_default();
    let recipes_flag = args.recipes.is_some();
    let mut recipe_args = args.clone();
    recipe_args.recipes = None;
    let default_recipes = vc_host::recipes_dir(&recipe_args).ok();
    if !recipes_flag {
        recipe_args.recipes = saved.recipes_dir.clone();
    } else {
        recipe_args.recipes = args.recipes.clone();
    }
    // The demo's own recipes, the first time.
    if uses_demo
        && let Some(note) = vc_host::seed_recipes(
            &vc_host::recipes_dir(&recipe_args)?,
            &vc_config::DEMO_RECIPES,
        )?
    {
        eprintln!("note: {note}");
    }
    gateway.set_recipes(vc_host::recipes(&recipe_args, &behaviors)?);
    // The demo's own run screen until one is saved (Goal 10).
    let built_in_screen = uses_demo.then_some(vc_config::DEMO_RUN_SCREEN);
    gateway.set_run_screen(vc_host::run_screen(&args, built_in_screen)?);
    // Nobody is logged in at the start: the station is at Viewer (D60).
    let session = Session::nobody();
    let users = Arc::new(vc_host::users(&args)?);
    let app = OperatorApp::new(
        gateway,
        session,
        Some(runner),
        Host {
            tool_name: tool.name,
            backend_label,
            cycle_rate_hz,
            layout,
            users,
            recipes_flag,
            default_recipes,
        },
        settings::Storage::per_user(),
        requested_theme.as_deref(),
    );

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("VacuumCore")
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
                ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
                ctx.request_repaint();
            });
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow!("application failed: {e}"));
    signal_exit.finish(result)
}

/// The `--layout` file, the demo tool's own, or a plain grid.
fn load_layout(args: &CommonArgs, tool: &Tool, uses_demo: bool) -> Result<ResolvedLayout> {
    if let Some(Some(path)) = args.extra("--layout") {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
        return Ok(vc_config::resolve_layout(path, &text, &tool.devices)?);
    }
    if uses_demo {
        return Ok(vc_config::resolve_layout(
            "demo-tool layout (built in)",
            vc_config::DEMO_LAYOUT,
            &tool.devices,
        )?);
    }
    Ok(ResolvedLayout::plain(&tool.devices))
}
