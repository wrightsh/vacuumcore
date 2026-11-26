//! The application shell: tabs, status bar, settings, theme.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, Align, Button, Layout, RadioButton, RichText, Ui};
use vc_api::{Command, DeviceCommand, DeviceId, IoDescription, Snapshot};
use vc_config::ResolvedLayout;
use vc_gateway::{Denial, Gateway, Session};
use vc_panel::{Panel, PressureDisplay};
use vc_rt::RunnerHandle;
use vc_theme::{ExportForm, Origin};

use crate::alarms::Alarms;
use crate::manual::Manual;
use crate::settings::{MfcReading, Settings, Storage};
use crate::themes::ThemeState;
use crate::tray;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Run,
    Manual,
    Recipe,
    Alarms,
    Maintenance,
}

impl Tab {
    pub const ALL: [Tab; 5] = [
        Tab::Run,
        Tab::Manual,
        Tab::Recipe,
        Tab::Alarms,
        Tab::Maintenance,
    ];

    fn title(self) -> &'static str {
        match self {
            Tab::Run => "Run",
            Tab::Manual => "Manual",
            Tab::Recipe => "Recipe",
            Tab::Alarms => "Alarms",
            Tab::Maintenance => "Maintenance",
        }
    }

    /// The tab as the gateway knows it, for its access level.
    fn access(self) -> vc_gateway::Tab {
        match self {
            Tab::Run => vc_gateway::Tab::Run,
            Tab::Manual => vc_gateway::Tab::Manual,
            Tab::Recipe => vc_gateway::Tab::Recipe,
            Tab::Alarms => vc_gateway::Tab::Alarms,
            Tab::Maintenance => vc_gateway::Tab::Maintenance,
        }
    }

    /// What the tab says until the goal that fills it arrives.
    fn placeholder(self) -> Option<&'static str> {
        match self {
            Tab::Run => Some("Run: filled by Goal 6 (systems and behavior trees)."),
            Tab::Recipe => Some("Recipe: filled by Goal 7 (recipes)."),
            Tab::Manual | Tab::Alarms | Tab::Maintenance => None,
        }
    }
}

/// What the application was started on.
pub struct Host {
    pub tool_name: String,
    pub backend_label: String,
    pub cycle_rate_hz: f64,
    pub layout: ResolvedLayout,
}

/// What an open file dialog was opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum DialogPurpose {
    Import,
    Export { id: String, form: ExportForm },
}

pub struct OperatorApp {
    gateway: Gateway,
    /// Who is at the station.
    session: Session,
    /// Dropped with the app; dropping it runs the shutdown cycles.
    runner: Option<RunnerHandle>,
    description: IoDescription,
    maintenance: Panel,
    manual: Manual,
    alarms: Alarms,
    pub tab: Tab,
    tool_name: String,
    backend_label: String,
    cycle_rate_hz: f64,
    pub snapshot: Snapshot,
    pub themes: ThemeState,
    /// The generation of the theme last given to egui.
    applied: u64,
    settings_path: Option<PathBuf>,
    /// How pressures are shown; saved with the theme choice.
    pub pressure: PressureDisplay,
    /// What an MFC's icon shows; saved with the theme choice.
    pub mfc_reading: MfcReading,
    notice: Option<String>,
    /// A file dialog open on its own thread, so the screen keeps updating.
    dialog: Option<(DialogPurpose, Receiver<Option<PathBuf>>)>,
}

impl OperatorApp {
    pub fn new(
        gateway: Gateway,
        session: Session,
        runner: Option<RunnerHandle>,
        host: Host,
        storage: Storage,
        requested_theme: Option<&str>,
    ) -> Self {
        let Host {
            tool_name,
            backend_label,
            cycle_rate_hz,
            layout,
        } = host;
        let Storage {
            settings: settings_path,
            themes: themes_dir,
        } = storage;
        // `--theme` first, then what was saved, then the fallback.
        let saved = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        let wanted = requested_theme.map(str::to_owned).or(saved.theme);
        let (themes, notice) = ThemeState::new(themes_dir.as_deref(), wanted.as_deref());
        let description = gateway.description().clone();
        let snapshot = Snapshot::for_description(&description);
        OperatorApp {
            maintenance: Panel::new(description.clone(), cycle_rate_hz),
            manual: Manual::new(layout),
            alarms: Alarms::new(description.devices.len()),
            description,
            gateway,
            session,
            runner,
            tab: Tab::Manual,
            tool_name,
            backend_label,
            cycle_rate_hz,
            snapshot,
            themes,
            applied: 0,
            settings_path,
            pressure: saved.pressure,
            mfc_reading: saved.mfc_reading,
            notice,
            dialog: None,
        }
    }

    /// Switch theme and remember the choice.
    pub fn select_theme(&mut self, id: &str) {
        match self.themes.select(id) {
            Ok(()) => {
                self.notice = None;
                self.save_settings();
            }
            Err(e) => self.notice = Some(format!("theme `{id}` not applied: {e}")),
        }
    }

    /// Change how pressures are shown and remember the choice.
    pub fn select_pressure(&mut self, display: PressureDisplay) {
        self.pressure = display;
        self.notice = None;
        self.save_settings();
    }

    /// Change what an MFC's icon shows and remember the choice.
    pub fn select_mfc_reading(&mut self, reading: MfcReading) {
        self.mfc_reading = reading;
        self.notice = None;
        self.save_settings();
    }

    fn save_settings(&mut self) {
        let Some(path) = &self.settings_path else {
            return;
        };
        let settings = Settings {
            theme: Some(self.themes.current_id().to_owned()),
            pressure: self.pressure,
            mfc_reading: self.mfc_reading,
        };
        if let Err(e) = settings.save(path) {
            self.notice = Some(format!("could not save the settings: {e}"));
        }
    }

    /// Read the themes directory again.
    pub fn reload_themes(&mut self) {
        self.notice = self.themes.reload();
    }

    /// Check a theme file and copy it into the themes directory.
    pub fn import_theme(&mut self, path: &Path) {
        self.notice = Some(match self.themes.import(path) {
            Ok(id) => format!("theme `{id}` imported"),
            Err(e) => format!("not imported: {e}"),
        });
    }

    /// Write theme `id` to `path`.
    pub fn export_theme(&mut self, id: &str, form: ExportForm, path: &Path) {
        self.notice = Some(match self.themes.export(id, form, path) {
            Ok(()) => format!("theme `{id}` exported to {}", path.display()),
            Err(e) => format!("not exported: {e}"),
        });
    }

    /// Open a file dialog without stopping the frame loop.
    fn open_dialog(&mut self, purpose: DialogPurpose) {
        if self.dialog.is_some() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new().add_filter("Theme", &["json"]);
        let (tx, rx) = mpsc::channel();
        let spawned = match &purpose {
            DialogPurpose::Import => {
                let picked = dialog.set_title("Import theme").pick_file();
                std::thread::Builder::new()
                    .name("vc-file-dialog".into())
                    .spawn(move || {
                        let path = pollster::block_on(picked).map(|f| f.path().to_path_buf());
                        let _ = tx.send(path);
                    })
            }
            DialogPurpose::Export { id, .. } => {
                let file = vc_theme::file_name_for(id);
                let picked = dialog
                    .set_title("Export theme")
                    .set_file_name(file)
                    .save_file();
                std::thread::Builder::new()
                    .name("vc-file-dialog".into())
                    .spawn(move || {
                        let path = pollster::block_on(picked).map(|f| f.path().to_path_buf());
                        let _ = tx.send(path);
                    })
            }
        };
        match spawned {
            Ok(_) => self.dialog = Some((purpose, rx)),
            Err(e) => self.notice = Some(format!("could not open a file dialog: {e}")),
        }
    }

    /// Act on a file dialog that has closed.
    fn poll_dialog(&mut self) {
        let Some((purpose, rx)) = self.dialog.take() else {
            return;
        };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => self.dialog = Some((purpose, rx)),
            Err(TryRecvError::Disconnected) => {
                self.notice = Some("the file dialog failed".to_owned());
            }
            Ok(None) => {}
            Ok(Some(path)) => match purpose {
                DialogPurpose::Import => self.import_theme(&path),
                DialogPurpose::Export { id, form } => self.export_theme(&id, form, &path),
            },
        }
    }

    /// Devices in `Fault` right now.
    /// How many devices are in Alarms.
    pub fn alarms(&self) -> usize {
        self.snapshot
            .devices
            .iter()
            .filter(|d| d.is_alarm())
            .count()
    }

    /// Draw one frame. Separate from `eframe::App::ui` so tests can drive it.
    pub fn show(&mut self, ui: &mut Ui) {
        self.poll_dialog();
        if self.applied != self.themes.generation() {
            vc_theme::apply(ui.ctx(), self.themes.theme());
            self.applied = self.themes.generation();
        }
        self.gateway.poll();
        self.snapshot = self.gateway.snapshot().clone();
        self.alarms.update(&self.snapshot);
        if self.runner.as_ref().is_some_and(RunnerHandle::is_finished) {
            self.notice = Some("cyclic thread stopped; outputs are off".to_owned());
        }

        egui::Panel::top("tabs").show(ui, |ui| self.tab_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        let theme = self.themes.theme().clone();
        let mut command: Option<(DeviceId, DeviceCommand)> = None;
        if self.tab == Tab::Manual
            && let Some(device) = self.manual.selected()
        {
            egui::Panel::right("tray")
                .resizable(false)
                .exact_size(theme.size.tray_width)
                .show(ui, |ui| {
                    let clicked = tray::show(
                        ui,
                        device,
                        &self.description,
                        &self.snapshot,
                        &theme,
                        self.pressure,
                    );
                    command = clicked.map(|c| (device, c));
                });
        }
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Manual => {
                self.manual.show(
                    ui,
                    &self.description,
                    &self.snapshot,
                    &theme,
                    self.pressure,
                    self.mfc_reading,
                );
            }
            Tab::Alarms => {
                command = self
                    .alarms
                    .show(ui, &self.description, &self.snapshot, &theme);
            }
            Tab::Maintenance => {
                lowerings(ui, self.gateway.policy());
                self.maintenance.refresh(&self.gateway);
                self.maintenance.body(ui);
                let tab = Some(self.tab.access());
                self.maintenance
                    .flush(&mut self.gateway, &self.session, tab);
            }
            Tab::Run | Tab::Recipe => {
                ui.heading(self.tab.title());
                ui.label(self.tab.placeholder().unwrap_or_default());
            }
        });
        if let Some((device, command)) = command {
            let tab = Some(self.tab.access());
            match self
                .gateway
                .submit(&self.session, tab, Command::Device { device, command })
            {
                Ok(_) => {}
                Err(Denial::QueueFull) => {
                    self.notice = Some("command queue full; command dropped".to_owned());
                }
                Err(denial) => self.notice = Some(format!("not sent: {denial}")),
            }
        }

        // Repaint at display rate; the snapshot changes every cycle.
        ui.ctx().request_repaint();
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let faults = self.alarms();
        let height = self.themes.theme().size.tab_height;
        ui.horizontal(|ui| {
            ui.set_min_height(height);
            for tab in Tab::ALL {
                let title = match (tab, faults) {
                    (Tab::Alarms, n) if n > 0 => format!("Alarms ({n})"),
                    _ => tab.title().to_owned(),
                };
                if ui.add(Button::selectable(self.tab == tab, title)).clicked() {
                    self.tab = tab;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("Settings", |ui| self.settings_menu(ui));
            });
        });
    }

    fn settings_menu(&mut self, ui: &mut Ui) {
        let theme = self.themes.theme();
        let (error, width) = (theme.color.error.text, theme.size.tray_width);
        ui.set_max_width(width);
        ui.label(RichText::new("Theme").strong());
        let mut chosen = None;
        let entries = self.themes.entries();
        let user_from = entries.iter().position(|e| e.origin == Origin::User);
        for (n, entry) in entries.iter().enumerate() {
            if user_from == Some(n) {
                ui.separator();
            }
            let selected = entry.id == self.themes.current_id();
            let label = match (&entry.problem, entry.replaces_builtin) {
                (Some(_), _) => format!("{} (unavailable)", entry.label),
                (None, true) => format!("{} (replaces built-in)", entry.label),
                (None, false) => entry.label.clone(),
            };
            let radio = ui.add_enabled(entry.problem.is_none(), RadioButton::new(selected, label));
            if radio.clicked() && !selected {
                chosen = Some(entry.id.clone());
            }
            if let Some(problem) = &entry.problem {
                ui.colored_label(error, problem);
            } else if !entry.warnings.is_empty() {
                radio.on_hover_text(entry.warnings.join("\n"));
            }
        }
        if let Some(id) = chosen {
            self.select_theme(&id);
        }

        ui.separator();
        ui.label(RichText::new("Pressure").strong());
        let mut picked = None;
        for display in PressureDisplay::ALL {
            let selected = display == self.pressure;
            if ui
                .add(RadioButton::new(selected, display.label()))
                .clicked()
                && !selected
            {
                picked = Some(display);
            }
        }
        if let Some(display) = picked {
            self.select_pressure(display);
        }

        ui.separator();
        ui.label(RichText::new("MFC on the canvas").strong());
        let mut picked = None;
        for reading in MfcReading::ALL {
            let selected = reading == self.mfc_reading;
            if ui
                .add(RadioButton::new(selected, reading.label()))
                .clicked()
                && !selected
            {
                picked = Some(reading);
            }
        }
        if let Some(reading) = picked {
            self.select_mfc_reading(reading);
        }

        ui.separator();
        if ui.button("Reload themes").clicked() {
            self.reload_themes();
        }
        let idle = self.dialog.is_none();
        if ui.add_enabled(idle, Button::new("Import…")).clicked() {
            self.open_dialog(DialogPurpose::Import);
        }
        for (text, form) in [
            ("Export as written…", ExportForm::AsWritten),
            ("Export standalone…", ExportForm::Standalone),
        ] {
            if ui.add_enabled(idle, Button::new(text)).clicked() {
                let id = self.themes.current_id().to_owned();
                self.open_dialog(DialogPurpose::Export { id, form });
            }
        }
    }

    fn status_bar(&self, ui: &mut Ui) {
        let (s, theme) = (&self.snapshot, self.themes.theme());
        let warn = |ui: &mut Ui, text: String| {
            ui.colored_label(theme.color.warning.text, text);
        };
        ui.horizontal_wrapped(|ui| {
            let bus = vc_panel::bus_text(&s.bus);
            if s.bus.is_operational() {
                ui.label(format!("Bus: {bus}"));
            } else {
                warn(ui, format!("Bus: {bus}"));
            }
            ui.separator();
            ui.label(format!("{:.0} Hz", self.cycle_rate_hz));
            ui.separator();
            ui.label(format!("Overruns {}", s.timing.overruns));
            if s.rejected_commands > 0 {
                ui.separator();
                warn(ui, format!("Rejected commands {}", s.rejected_commands));
            }
            if s.bus_losses > 0 {
                ui.separator();
                warn(ui, format!("Bus losses {}", s.bus_losses));
            }
            ui.separator();
            ui.label(format!("Tool: {}", self.tool_name));
            ui.separator();
            ui.label(format!("Theme: {}", self.themes.current_label()));
            ui.separator();
            // The cyclic task stops with this window until Goal 8 (D28).
            ui.weak(format!(
                "{}; control runs in this process",
                self.backend_label
            ));
        });
        if let Some(notice) = &self.notice {
            ui.colored_label(theme.color.error.text, notice);
        }
        if let Some(first) = self.themes.warnings().first() {
            ui.colored_label(theme.color.warning.text, format!("theme: {first}"));
        }
    }
}

impl eframe::App for OperatorApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Stop explicitly rather than rely on drop order inside eframe.
        if let Some(runner) = self.runner.take() {
            let _ = runner.stop();
        }
        // The timing of the whole run, for the record, as `vc-bench` prints.
        let (t, cycles) = (self.snapshot.timing, self.snapshot.cycle);
        // Not `println!`, which panics when stdout is closed.
        let _ = writeln!(
            std::io::stdout(),
            "{cycles} cycles: period min {} / mean {} / max {} µs, max latency {} µs, overruns {}",
            t.period_min_ns / 1000,
            t.period_mean_ns / 1000,
            t.period_max_ns / 1000,
            t.latency_max_ns / 1000,
            t.overruns
        );
    }
}

/// The entries of the access file that lower a level, with their reasons
/// (D56). Nothing when there are none.
fn lowerings(ui: &mut Ui, policy: &vc_gateway::Policy) {
    if policy.lowerings().is_empty() {
        return;
    }
    egui::CollapsingHeader::new("Access lowered from the defaults")
        .default_open(true)
        .show(ui, |ui| {
            for lowering in policy.lowerings() {
                ui.label(lowering.to_string());
            }
        });
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use vc_api::{DeviceStatus, local};
    use vc_config::{BENCH_CONFIG, BENCH_DEVICES, Catalogue, resolve, resolve_devices};
    use vc_device::ValveState;
    use vc_io::SimBackend;
    use vc_rt::RunnerConfig;

    use super::*;

    const RATE_HZ: f64 = 100.0;

    fn temp_settings(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("vc-operator-{name}-{}", std::process::id()))
            .join("operator.json")
    }

    /// The bench with its valve on the simulator, hosted as in `main`.
    fn app(settings: Option<PathBuf>, theme: Option<&str>) -> OperatorApp {
        app_with_access(settings, theme, "")
    }

    /// [`app`], with `access` as its access file.
    fn app_with_access(
        settings: Option<PathBuf>,
        theme: Option<&str>,
        access: &str,
    ) -> OperatorApp {
        let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", BENCH_DEVICES, &bus).unwrap();
        let description = vc_io::describe_with_devices(&bus, &devices);
        let policy = vc_gateway::Policy::from_toml("access.toml", access, &description).unwrap();
        let (client, core) = local::link(description, 64);
        let runner = vc_rt::spawn_with_devices(
            SimBackend::new(&bus, true),
            &bus,
            &devices,
            core,
            RunnerConfig::for_bus(&bus),
        )
        .unwrap();
        OperatorApp::new(
            Gateway::new(client, policy, "test", RATE_HZ),
            Session::dev("test", vc_api::Level::Maintenance),
            Some(runner),
            Host {
                tool_name: "bench".into(),
                backend_label: "sim".into(),
                cycle_rate_hz: RATE_HZ,
                layout: vc_config::ResolvedLayout::plain(&devices),
            },
            Storage {
                settings,
                themes: None,
            },
            theme,
        )
    }

    fn harness(app: OperatorApp) -> Harness<'static, OperatorApp> {
        Harness::builder()
            .with_size(egui::Vec2::new(1200.0, 1500.0))
            .build_ui_state(|ui, app: &mut OperatorApp| app.show(ui), app)
    }

    fn settle(h: &mut Harness<'static, OperatorApp>, done: impl Fn(&OperatorApp) -> bool) {
        let give_up = Instant::now() + Duration::from_secs(5);
        loop {
            h.step();
            if done(h.state()) {
                h.step();
                return;
            }
            assert!(Instant::now() < give_up, "timed out on {:?}", h.state().tab);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn button<'h>(h: &'h Harness<'static, OperatorApp>, label: &'h str) -> egui_kittest::Node<'h> {
        h.get_by_role_and_label(egui::Role::Button, label)
    }

    /// Open the Settings menu and let its size and position settle.
    fn open_settings(h: &mut Harness<'static, OperatorApp>) {
        button(h, "Settings").click();
        for _ in 0..4 {
            h.step();
        }
    }

    fn panel_fill(h: &Harness<'static, OperatorApp>) -> egui::Color32 {
        h.ctx.global_style().visuals.panel_fill
    }

    fn valve(app: &OperatorApp) -> Option<ValveState> {
        match app.snapshot.devices.first() {
            Some(DeviceStatus::Valve(v)) => Some(v.state),
            _ => None,
        }
    }

    /// The demo tool with `devices` as its device file.
    fn demo_app(devices: &str) -> OperatorApp {
        demo_app_forced(devices, &[])
    }

    /// The same, with inputs held at a raw value.
    fn demo_app_forced(devices: &str, forced: &[(&str, i32)]) -> OperatorApp {
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bus.toml", vc_config::DEMO_BUS, &catalogue).unwrap();
        let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
        let layout =
            vc_config::resolve_layout("layout.toml", vc_config::DEMO_LAYOUT, &devices).unwrap();
        let (client, core) = local::link(vc_io::describe_with_devices(&bus, &devices), 64);
        let mut sim = SimBackend::new(&bus, true);
        for (name, raw) in forced {
            sim.force_input(bus.signal(name).unwrap(), Some(*raw));
        }
        let runner =
            vc_rt::spawn_with_devices(sim, &bus, &devices, core, RunnerConfig::for_bus(&bus))
                .unwrap();
        OperatorApp::new(
            Gateway::new(client, vc_gateway::Policy::defaults(), "test", RATE_HZ),
            Session::dev("test", vc_api::Level::Maintenance),
            Some(runner),
            Host {
                tool_name: "demo-tool".into(),
                backend_label: "sim".into(),
                cycle_rate_hz: RATE_HZ,
                layout,
            },
            Storage::default(),
            None,
        )
    }

    #[test]
    fn the_demo_tool_starts_on_the_simulator_with_its_systems() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, |a| {
            a.snapshot.cycle > 0 && valve(a) == Some(ValveState::Closed)
        });
        h.get_by_label_contains("Tool: demo-tool");
        h.get_by_label("chamber.v_rough Closed");
        h.get_by_label("chamber.v_gate Closed");
        button(&h, "Gas box").click();
        h.step();
        h.step();
        h.get_by_label_contains("gasbox.v_ar");
        h.get_by_label_contains("gasbox.v_o2");
        assert_eq!(h.state().alarms(), 0);
    }

    #[test]
    fn a_device_moved_in_the_file_appears_under_the_other_system() {
        let moved = vc_config::DEMO_DEVICES.replacen(
            "name = \"v_gate\"\nsystem = \"chamber\"",
            "name = \"v_gate\"\nsystem = \"gasbox\"",
            1,
        );
        let mut h = harness(demo_app(&moved));
        settle(&mut h, |a| a.snapshot.cycle > 0);
        h.get_by_label_contains("chamber.v_rough");
        assert!(h.query_by_label_contains("v_gate").is_none());
        button(&h, "Gas box").click();
        h.step();
        h.step();
        h.get_by_label_contains("gasbox.v_gate");
        h.get_by_label_contains("gasbox.v_ar");
        h.get_by_label_contains("gasbox.v_o2");
    }

    /// The demo tool with the roughing valve's timeout below its 400 ms
    /// of travel, so opening it faults.
    fn faulting_demo(theme: &str) -> Harness<'static, OperatorApp> {
        let text =
            vc_config::DEMO_DEVICES.replacen("open_timeout_ms = 2000", "open_timeout_ms = 100", 1);
        let mut a = demo_app(&text);
        a.select_theme(theme);
        let mut h = harness(a);
        settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
        h
    }

    #[test]
    fn clicking_a_valve_opens_the_tray_and_open_runs_with_a_time() {
        for theme in ["dark", "light"] {
            let mut h = harness({
                let mut a = demo_app(vc_config::DEMO_DEVICES);
                a.select_theme(theme);
                a
            });
            settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
            assert!(
                h.query_by_role_and_label(egui::Role::Button, "Open")
                    .is_none()
            );

            h.get_by_label("chamber.v_rough Closed").click();
            h.step();
            h.step();
            button(&h, "Open");
            button(&h, "Close");
            assert!(
                h.query_by_role_and_label(egui::Role::Button, "Reset")
                    .is_none(),
                "Reset only in fault"
            );
            h.get_by_label("v_rough");
            h.get_by_label("System: Chamber");

            let top = button(&h, "Open").rect().top();
            button(&h, "Open").click();
            settle(&mut h, |a| valve(a) == Some(ValveState::Opening));
            h.get_by_label("chamber.v_rough Opening");
            h.get_by_label_contains(" / 2.00 s");
            assert_eq!(
                button(&h, "Open").rect().top(),
                top,
                "a running timer moves nothing"
            );
            settle(&mut h, |a| valve(a) == Some(ValveState::Open));
            h.get_by_label("chamber.v_rough Open");
            h.get_by_label_contains("open 0.40 s");
            assert_eq!(button(&h, "Open").rect().top(), top, "nor does its end");
        }
    }

    #[test]
    fn the_selection_survives_a_subtab_change_and_the_canvas_closes_the_tray() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
        h.get_by_label("chamber.v_gate Closed").click();
        h.step();
        h.step();
        h.get_by_label("v_gate");

        button(&h, "Gas box").click();
        h.step();
        h.step();
        assert!(
            h.query_by_label("v_gate").is_none(),
            "this system has no selection"
        );
        button(&h, "Chamber").click();
        h.step();
        h.step();
        h.get_by_label("v_gate");

        h.get_by_label("Chamber canvas").click();
        h.step();
        h.step();
        assert!(h.query_by_label("v_gate").is_none(), "the tray closed");
        assert_eq!(h.state().manual.selected(), None);
    }

    #[test]
    fn a_fault_shows_on_the_icon_in_the_tray_and_in_alarms_and_reset_clears_all_three() {
        for theme in ["dark", "light"] {
            let mut h = faulting_demo(theme);
            h.get_by_label("chamber.v_rough Closed").click();
            h.step();
            h.step();
            button(&h, "Open").click();
            settle(&mut h, |a| valve(a) == Some(ValveState::Fault));

            h.get_by_label("chamber.v_rough Fault");
            h.get_by_label("Fault: OpenTimeout");
            button(&h, "Reset");
            h.get_by_label("Alarms (1)");

            h.get_by_label("Alarms (1)").click();
            h.step();
            h.step();
            h.get_by_label("v_rough");
            h.get_by_label("Chamber");
            h.get_by_label("OpenTimeout");
            h.get_by_label("Time");

            button(&h, "Reset").click();
            settle(&mut h, |a| a.alarms() == 0);
            h.get_by_label("No alarms.");
            assert!(h.query_by_label_contains("Alarms (").is_none());

            button(&h, "Manual").click();
            settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
            h.get_by_label("chamber.v_rough Closed");
            assert!(
                h.query_by_role_and_label(egui::Role::Button, "Reset")
                    .is_none()
            );
            assert!(h.query_by_label_contains("Fault:").is_none());
        }
    }

    #[test]
    fn in_fault_open_and_close_are_disabled() {
        let mut h = faulting_demo("dark");
        h.get_by_label("chamber.v_rough Closed").click();
        h.step();
        h.step();
        button(&h, "Open").click();
        settle(&mut h, |a| valve(a) == Some(ValveState::Fault));
        assert!(button(&h, "Open").accesskit_node().is_disabled());
        assert!(button(&h, "Close").accesskit_node().is_disabled());
        assert!(!button(&h, "Reset").accesskit_node().is_disabled());
    }

    fn mfc(app: &OperatorApp, n: usize) -> Option<vc_device::MfcStatus> {
        match app.snapshot.devices.get(n) {
            Some(vc_api::DeviceStatus::Mfc(m)) => Some(*m),
            _ => None,
        }
    }

    #[test]
    fn an_mfc_takes_a_setpoint_from_the_tray_and_settles() {
        for theme in ["dark", "light"] {
            let mut a = demo_app(vc_config::DEMO_DEVICES);
            a.select_theme(theme);
            let mut h = harness(a);
            let ar = h
                .state()
                .description
                .devices
                .iter()
                .position(|d| d.name == "gasbox.mfc_ar")
                .unwrap();
            settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
            button(&h, "Gas box").click();
            h.step();
            h.step();
            h.get_by_label("gasbox.mfc_ar Idle").click();
            h.step();
            h.step();
            h.get_by_label("Mass flow controller");
            h.get_by_label("0.0 / 0.0 sccm");
            assert!(
                button(&h, "Flow off").accesskit_node().is_disabled(),
                "already off"
            );
            // Reset is not offered until there is a fault.
            assert!(
                h.query_by_role_and_label(egui::Role::Button, "Reset")
                    .is_none()
            );

            let field = h.get_by_role_and_label(egui::Role::SpinButton, "Setpoint");
            field.focus();
            h.step();
            h.get_by_role_and_label(egui::Role::SpinButton, "Setpoint")
                .type_text("50");
            h.step();
            button(&h, "Set flow").click();
            h.step();
            h.step();
            settle(&mut h, |a| {
                mfc(a, ar).is_some_and(|m| m.state != vc_device::MfcState::Idle)
            });
            assert_eq!(mfc(h.state(), ar).unwrap().setpoint, 50.0);
            settle(&mut h, |a| {
                mfc(a, ar).is_some_and(|m| m.state == vc_device::MfcState::Controlling)
            });
            h.get_by_label_contains("/ 50.0 sccm");
            h.get_by_label_contains("settled in");

            button(&h, "Flow off").click();
            settle(&mut h, |a| {
                mfc(a, ar).is_some_and(|m| m.state == vc_device::MfcState::Idle)
            });
            assert_eq!(mfc(h.state(), ar).unwrap().setpoint, 0.0);
            assert!(button(&h, "Flow off").accesskit_node().is_disabled());
        }
    }

    #[test]
    fn the_mfc_canvas_reading_is_a_setting_and_the_tray_keeps_both() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
        assert_eq!(h.state().mfc_reading, MfcReading::FlowAndSetpoint);
        open_settings(&mut h);
        h.get_by_label("Flow only").click();
        h.step();
        h.step();
        assert_eq!(h.state().mfc_reading, MfcReading::FlowOnly);
        h.key_press(egui::Key::Escape);
        h.step();
        button(&h, "Gas box").click();
        h.step();
        h.step();
        h.get_by_label("gasbox.mfc_ar Idle").click();
        h.step();
        h.step();
        h.get_by_label("0.0 / 0.0 sccm");
    }

    fn turbo(app: &OperatorApp) -> Option<vc_device::TurboState> {
        app.snapshot.devices.iter().find_map(|d| match d {
            vc_api::DeviceStatus::TurboPump(p) => Some(p.state),
            _ => None,
        })
    }

    #[test]
    fn a_turbo_pump_starts_and_stops_from_the_tray() {
        use vc_device::TurboState;
        for theme in ["dark", "light"] {
            let mut a = demo_app(vc_config::DEMO_DEVICES);
            a.select_theme(theme);
            let mut h = harness(a);
            settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
            h.get_by_label("chamber.tmp Stopped").click();
            h.step();
            h.step();
            h.get_by_label("Turbo pump");
            h.get_by_label("reached speed in —");
            assert!(
                h.query_by_role_and_label(egui::Role::Button, "Reset")
                    .is_none()
            );
            button(&h, "Start").click();
            settle(&mut h, |a| turbo(a) == Some(TurboState::Accelerating));
            h.get_by_label("chamber.tmp Accelerating");
            h.get_by_label_contains("/ 15.00 s");
            button(&h, "Stop").click();
            settle(&mut h, |a| turbo(a) == Some(TurboState::Decelerating));
            h.get_by_label_contains("/ 5.00 s");
            // Start again during the rundown.
            button(&h, "Start").click();
            settle(&mut h, |a| turbo(a) == Some(TurboState::Accelerating));
        }
    }

    fn rf(app: &OperatorApp) -> Option<vc_device::RfStatus> {
        app.snapshot.devices.iter().find_map(|d| match d {
            vc_api::DeviceStatus::RfGenerator(s) => Some(*s),
            _ => None,
        })
    }

    #[test]
    fn an_rf_generator_takes_a_power_and_comes_on_from_the_tray() {
        use egui_kittest::kittest::NodeT;
        use vc_device::RfState;
        for theme in ["dark", "light"] {
            let mut a = demo_app(vc_config::DEMO_DEVICES);
            a.select_theme(theme);
            let mut h = harness(a);
            settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
            h.get_by_label("chamber.rf Off").click();
            h.step();
            h.step();
            h.get_by_label("RF generator");
            assert!(
                !button(&h, "RF on").accesskit_node().is_disabled(),
                "0 W is a setpoint"
            );
            // Regulation switches while RF is off, and starts at forward.
            assert!(
                button(&h, "Regulate forward")
                    .accesskit_node()
                    .is_disabled()
            );
            button(&h, "Regulate load").click();
            settle(&mut h, |a| {
                rf(a).is_some_and(|s| s.mode == vc_device::RfMode::Load)
            });
            h.get_by_label_contains("load 0 / 0 W");
            h.get_by_role_and_label(egui::Role::SpinButton, "Setpoint")
                .focus();
            h.step();
            h.get_by_role_and_label(egui::Role::SpinButton, "Setpoint")
                .type_text("300");
            h.step();
            button(&h, "Set power").click();
            settle(&mut h, |a| rf(a).is_some_and(|s| s.setpoint == 300.0));
            assert_eq!(rf(h.state()).unwrap().state, RfState::Off, "stored only");
            button(&h, "RF on").click();
            settle(&mut h, |a| rf(a).is_some_and(|s| s.state == RfState::On));
            h.get_by_label_contains("/ 300 W");
            h.get_by_label_contains("ramped in");
            assert!(
                button(&h, "Regulate forward")
                    .accesskit_node()
                    .is_disabled(),
                "not while RF is on"
            );
            button(&h, "RF off").click();
            settle(&mut h, |a| rf(a).is_some_and(|s| s.state == RfState::Off));
        }
    }

    #[test]
    fn a_gauge_shows_its_value_on_the_icon_and_in_a_tray_with_no_commands() {
        for theme in ["dark", "light"] {
            let mut a = demo_app(vc_config::DEMO_DEVICES);
            a.select_theme(theme);
            let mut h = harness(a);
            settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
            h.get_by_label("chamber.g_chamber Ok").click();
            h.step();
            h.step();
            h.get_by_label("Pressure gauge");
            h.get_by_label("1.00 mTorr");
            for command in ["Open", "Close", "Reset"] {
                assert!(
                    h.query_by_role_and_label(egui::Role::Button, command)
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn the_pressure_setting_changes_every_reading() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
        h.get_by_label("chamber.g_chamber Ok").click();
        h.step();
        h.step();
        assert_eq!(h.state().pressure, PressureDisplay::TorrAndMilliTorr);
        h.get_by_label("1.00 mTorr");
        open_settings(&mut h);
        h.get_by_label("mbar, scientific").click();
        h.step();
        h.step();
        assert_eq!(
            h.state().pressure,
            PressureDisplay::Scientific(vc_device::PressureUnit::Mbar)
        );
        // 1 mTorr is 1.333e-3 mbar. The tray's label is what can be found;
        // the canvas reading is painted from the same `value_text`.
        h.get_by_label("1.33e-3 mbar");
    }

    #[test]
    fn the_gauge_icon_follows_a_simulated_value() {
        // 10 V is 1e4 Torr, above the gauge's 1000.
        let forced = [("ai.ch1.value", 32767)];
        let mut h = harness(demo_app_forced(vc_config::DEMO_DEVICES, &forced));
        settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
        h.get_by_label("chamber.g_chamber OverRange").click();
        h.step();
        h.step();
        h.get_by_label("> 1000 Torr");
        assert_eq!(h.state().alarms(), 0, "out of range is a reading");

        // A channel the terminal flags reads as invalid, with no value, and
        // is an alarm with no Reset.
        let forced = [("ai.ch1.error", 1)];
        let mut h = harness(demo_app_forced(vc_config::DEMO_DEVICES, &forced));
        settle(&mut h, |a| valve(a) == Some(ValveState::Closed));
        h.get_by_label("chamber.g_chamber Invalid").click();
        h.step();
        h.step();
        h.get_by_label("—");
        assert_eq!(h.state().alarms(), 1);
        h.get_by_label("Alarms (1)").click();
        h.step();
        h.step();
        h.get_by_label("No valid reading");
        h.get_by_label("Clears by itself");
        assert!(
            h.query_by_role_and_label(egui::Role::Button, "Reset")
                .is_none()
        );
    }

    #[test]
    fn every_tab_opens_under_both_themes() {
        for theme in ["dark", "light"] {
            every_tab_opens(theme);
        }
    }

    fn every_tab_opens(theme: &str) {
        let mut h = harness(app(None, Some(theme)));
        settle(&mut h, |a| a.snapshot.cycle > 0);
        for (tab, shows) in [
            ("Run", "Run: filled by Goal 6"),
            ("Recipe", "Recipe: filled by Goal 7"),
            ("Alarms", "No alarms."),
            ("Manual", "Tool canvas"),
        ] {
            button(&h, tab).click();
            h.step();
            h.step();
            h.get_by_label_contains(shows);
        }
        button(&h, "Maintenance").click();
        h.step();
        h.step();
        // The raw I/O panel, with the bench valve in its Devices section.
        h.get_by_label("All off");
        h.get_by_label("Devices");
        h.get_by_label("v1 (valve)");
        assert_eq!(h.state().tab, Tab::Maintenance);
    }

    #[test]
    fn maintenance_lists_what_the_access_file_lowers() {
        let access =
            "[device.v1]\n\"valve.open\" = { level = \"operator\", lower = \"bench training\" }\n";
        let mut h = harness(app_with_access(None, None, access));
        button(&h, "Maintenance").click();
        h.step();
        h.step();
        h.get_by_label("Access lowered from the defaults");
        h.get_by_label_contains("\"valve.open\": engineer lowered to operator: bench training");

        // None, no section.
        let mut h = harness(app(None, None));
        button(&h, "Maintenance").click();
        h.step();
        h.step();
        assert!(
            h.query_by_label("Access lowered from the defaults")
                .is_none()
        );
    }

    #[test]
    fn the_status_bar_names_the_tool_theme_and_where_control_runs() {
        let mut h = harness(app(None, None));
        settle(&mut h, |a| a.snapshot.cycle > 0);
        h.get_by_label_contains("Tool: bench");
        h.get_by_label_contains("Theme: Dark");
        h.get_by_label_contains("control runs in this process");
        h.get_by_label_contains("Overruns");
        h.get_by_label_contains("100 Hz");
    }

    #[test]
    fn switching_theme_takes_effect_next_frame_with_the_task_running_and_no_command_lost() {
        let mut h = harness(app(None, Some("dark")));
        settle(&mut h, |a| a.snapshot.cycle > 0);
        let (dark, light) = (
            h.state().themes.theme().color.panel.background,
            vc_theme::resolve_builtin(&vc_theme::builtin_source("light").unwrap())
                .unwrap()
                .theme
                .color
                .panel
                .background,
        );
        assert_eq!(panel_fill(&h), dark);

        // A device command and a theme switch in the same frame.
        button(&h, "Maintenance").click();
        h.step();
        h.step();
        let cycle = h.state().snapshot.cycle;
        button(&h, "Open").click();
        h.step();
        open_settings(&mut h);
        h.get_by_label("Light").click();
        h.step();
        h.step();
        assert_eq!(panel_fill(&h), light, "the style follows in the next frame");
        h.get_by_label_contains("Theme: Light");

        // The task kept running and the command arrived.
        settle(&mut h, |a| valve(a) == Some(ValveState::Open));
        assert!(h.state().snapshot.cycle > cycle);
        assert_eq!(h.state().snapshot.rejected_commands, 0);
        assert_eq!(h.state().snapshot.bus_losses, 0);
    }

    #[test]
    fn the_theme_choice_is_saved_and_restored_on_restart() {
        let path = temp_settings("restore");
        {
            let mut h = harness(app(Some(path.clone()), None));
            settle(&mut h, |a| a.snapshot.cycle > 0);
            assert_eq!(h.state().themes.current_id(), "dark");
            open_settings(&mut h);
            h.get_by_label("Light").click();
            h.step();
            h.step();
            assert_eq!(h.state().themes.current_id(), "light");
        }
        // A new run with the same settings file.
        let h = harness(app(Some(path.clone()), None));
        assert_eq!(h.state().themes.current_id(), "light");
        // `--theme` wins over what was saved.
        let h2 = harness(app(Some(path.clone()), Some("dark")));
        assert_eq!(h2.state().themes.current_id(), "dark");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_picker_lists_user_themes_and_broken_ones_with_a_reason() {
        let root = temp_settings("picker");
        let themes = root.parent().unwrap().join("themes");
        std::fs::create_dir_all(&themes).unwrap();
        std::fs::write(
            themes.join("amber.json"),
            r##"{"name": "Amber", "base": "dark", "accent": {"seed": "#ffb000"}}"##,
        )
        .unwrap();
        std::fs::write(
            themes.join("bad.json"),
            r##"{"name": "Bad", "base": "dark", "color": {"text": {"primary": "red"}}}"##,
        )
        .unwrap();
        let mut a = app(None, Some("dark"));
        (a.themes, _) = ThemeState::new(Some(&themes), Some("dark"));
        let mut h = harness(a);
        settle(&mut h, |a| a.snapshot.cycle > 0);
        open_settings(&mut h);
        h.get_by_label("Bad (unavailable)");
        h.get_by_label_contains("text.primary");
        h.get_by_label("Reload themes");
        h.get_by_label("Export standalone…");
        h.get_by_label("Amber").click();
        h.step();
        h.step();
        assert_eq!(h.state().themes.current_id(), "amber");
        h.get_by_label_contains("Theme: Amber");
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    #[test]
    fn an_unknown_theme_falls_back_and_says_why() {
        let mut h = harness(app(None, Some("neon")));
        settle(&mut h, |a| a.snapshot.cycle > 0);
        assert_eq!(h.state().themes.current_id(), "dark");
        h.get_by_label_contains("theme `neon` not applied");
    }
}
