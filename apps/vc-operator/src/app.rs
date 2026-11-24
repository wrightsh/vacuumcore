//! The application shell: tabs, status bar, settings, theme.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, Align, Button, Layout, RadioButton, RichText, Ui};
use vc_api::Snapshot;
use vc_api::local::ClientEnd;
use vc_panel::Panel;
use vc_rt::RunnerHandle;
use vc_theme::{ExportForm, Origin};

use crate::settings::{Settings, Storage};
use crate::themes::ThemeState;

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

    /// What the tab says until the goal that fills it arrives.
    fn placeholder(self) -> Option<&'static str> {
        match self {
            Tab::Run => Some("Run: filled by Goal 5 (systems and behavior trees)."),
            Tab::Recipe => Some("Recipe: filled by Goal 6 (recipes)."),
            Tab::Manual => Some("Manual: the graphic of the tool arrives in step 4.6."),
            Tab::Alarms => Some("Alarms: the list of devices in fault arrives in step 4.6."),
            Tab::Maintenance => None,
        }
    }
}

/// What an open file dialog was opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum DialogPurpose {
    Import,
    Export { id: String, form: ExportForm },
}

pub struct OperatorApp {
    client: ClientEnd,
    /// Dropped with the app; dropping it runs the shutdown cycles.
    runner: Option<RunnerHandle>,
    maintenance: Panel,
    pub tab: Tab,
    tool_name: String,
    backend_label: String,
    cycle_rate_hz: f64,
    pub snapshot: Snapshot,
    pub themes: ThemeState,
    /// The generation of the theme last given to egui.
    applied: u64,
    settings_path: Option<PathBuf>,
    notice: Option<String>,
    /// A file dialog open on its own thread, so the screen keeps updating.
    dialog: Option<(DialogPurpose, Receiver<Option<PathBuf>>)>,
}

impl OperatorApp {
    pub fn new(
        client: ClientEnd,
        runner: Option<RunnerHandle>,
        tool_name: String,
        backend_label: String,
        cycle_rate_hz: f64,
        storage: Storage,
        requested_theme: Option<&str>,
    ) -> Self {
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
        let snapshot = Snapshot::for_description(client.description());
        OperatorApp {
            maintenance: Panel::new(client.description().clone(), cycle_rate_hz),
            client,
            runner,
            tab: Tab::Manual,
            tool_name,
            backend_label,
            cycle_rate_hz,
            snapshot,
            themes,
            applied: 0,
            settings_path,
            notice,
            dialog: None,
        }
    }

    /// Switch theme and remember the choice.
    pub fn select_theme(&mut self, id: &str) {
        match self.themes.select(id) {
            Ok(()) => {
                self.notice = None;
                if let Some(path) = &self.settings_path {
                    let settings = Settings {
                        theme: Some(self.themes.current_id().to_owned()),
                    };
                    if let Err(e) = settings.save(path) {
                        self.notice = Some(format!("could not save the theme choice: {e}"));
                    }
                }
            }
            Err(e) => self.notice = Some(format!("theme `{id}` not applied: {e}")),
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
    pub fn faults(&self) -> usize {
        self.snapshot
            .devices
            .iter()
            .filter(|d| d.is_fault())
            .count()
    }

    /// Draw one frame. Separate from `eframe::App::ui` so tests can drive it.
    pub fn show(&mut self, ui: &mut Ui) {
        self.poll_dialog();
        if self.applied != self.themes.generation() {
            vc_theme::apply(ui.ctx(), self.themes.theme());
            self.applied = self.themes.generation();
        }
        self.snapshot = self.client.latest().clone();
        if self.runner.as_ref().is_some_and(RunnerHandle::is_finished) {
            self.notice = Some("cyclic thread stopped; outputs are off".to_owned());
        }

        egui::Panel::top("tabs").show(ui, |ui| self.tab_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| match self.tab.placeholder() {
            Some(text) => {
                ui.heading(self.tab.title());
                ui.label(text);
                if self.tab == Tab::Manual {
                    self.system_list(ui);
                }
            }
            None => {
                self.maintenance.refresh(&mut self.client);
                self.maintenance.body(ui);
                self.maintenance.flush(&mut self.client);
            }
        });

        // Repaint at display rate; the snapshot changes every cycle.
        ui.ctx().request_repaint();
    }

    /// The systems and their devices, as text until the canvas (step 4.6).
    fn system_list(&self, ui: &mut Ui) {
        let description = self.client.description();
        for system in &description.systems {
            let names: Vec<&str> = system
                .devices
                .iter()
                .filter_map(|d| description.devices.get(d.index()))
                .map(|d| d.name.as_str())
                .collect();
            ui.label(format!("{}: {}", system.title, names.join(", ")));
        }
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let faults = self.faults();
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
            // The cyclic task stops with this window until Goal 7 (D28).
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
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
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
        let bus = resolve("bench.toml", BENCH_CONFIG, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", BENCH_DEVICES, &bus).unwrap();
        let (client, core) = local::link(vc_io::describe_with_devices(&bus, &devices), 64);
        let runner = vc_rt::spawn_with_devices(
            SimBackend::new(&bus, true),
            &bus,
            &devices,
            core,
            RunnerConfig::for_bus(&bus),
        )
        .unwrap();
        OperatorApp::new(
            client,
            Some(runner),
            "bench".into(),
            "sim".into(),
            RATE_HZ,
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
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bus.toml", vc_config::DEMO_BUS, &catalogue).unwrap();
        let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
        vc_config::resolve_layout("layout.toml", vc_config::DEMO_LAYOUT, &devices).unwrap();
        let (client, core) = local::link(vc_io::describe_with_devices(&bus, &devices), 64);
        let runner = vc_rt::spawn_with_devices(
            SimBackend::new(&bus, true),
            &bus,
            &devices,
            core,
            RunnerConfig::for_bus(&bus),
        )
        .unwrap();
        OperatorApp::new(
            client,
            Some(runner),
            "demo-tool".into(),
            "sim".into(),
            RATE_HZ,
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
        h.get_by_label("Chamber: chamber.v_rough, chamber.v_gate");
        h.get_by_label("Gas box: gasbox.v_ar, gasbox.v_o2");
        assert_eq!(h.state().faults(), 0);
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
        h.get_by_label("Chamber: chamber.v_rough");
        h.get_by_label("Gas box: gasbox.v_gate, gasbox.v_ar, gasbox.v_o2");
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
            ("Run", "Run: filled by Goal 5"),
            ("Recipe", "Recipe: filled by Goal 6"),
            ("Alarms", "Alarms:"),
            ("Manual", "Manual:"),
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
