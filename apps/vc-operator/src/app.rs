//! The application shell: tabs, status bar, settings, theme.

use std::path::PathBuf;

use eframe::egui::{self, Align, Button, Layout, RichText, Ui};
use vc_api::Snapshot;
use vc_api::local::ClientEnd;
use vc_panel::Panel;
use vc_rt::RunnerHandle;

use crate::settings::Settings;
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
}

impl OperatorApp {
    pub fn new(
        client: ClientEnd,
        runner: Option<RunnerHandle>,
        tool_name: String,
        backend_label: String,
        cycle_rate_hz: f64,
        settings_path: Option<PathBuf>,
        requested_theme: Option<&str>,
    ) -> Self {
        // `--theme` first, then what was saved, then the fallback.
        let saved = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        let wanted = requested_theme.map(str::to_owned).or(saved.theme);
        let (themes, notice) = ThemeState::new(wanted.as_deref());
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
        }
    }

    /// Switch theme and remember the choice.
    pub fn select_theme(&mut self, id: &str) {
        match self.themes.select(id) {
            Ok(()) => {
                if let Some(path) = &self.settings_path {
                    let settings = Settings {
                        theme: Some(id.to_owned()),
                    };
                    if let Err(e) = settings.save(path) {
                        self.notice = Some(format!("could not save the theme choice: {e}"));
                    }
                }
            }
            Err(e) => self.notice = Some(format!("theme `{id}` not applied: {e}")),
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
        ui.label(RichText::new("Theme").strong());
        let mut chosen = None;
        for entry in self.themes.entries() {
            let selected = entry.id == self.themes.current_id();
            if ui.radio(selected, &entry.label).clicked() && !selected {
                chosen = Some(entry.id.clone());
            }
        }
        if let Some(id) = chosen {
            self.select_theme(&id);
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
            settings,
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

    fn panel_fill(h: &Harness<'static, OperatorApp>) -> egui::Color32 {
        h.ctx.global_style().visuals.panel_fill
    }

    fn valve(app: &OperatorApp) -> Option<ValveState> {
        match app.snapshot.devices.first() {
            Some(DeviceStatus::Valve(v)) => Some(v.state),
            _ => None,
        }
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
        button(&h, "Settings").click();
        h.step();
        h.step();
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
            button(&h, "Settings").click();
            h.step();
            h.step();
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
    fn an_unknown_theme_falls_back_and_says_why() {
        let mut h = harness(app(None, Some("neon")));
        settle(&mut h, |a| a.snapshot.cycle > 0);
        assert_eq!(h.state().themes.current_id(), "dark");
        h.get_by_label_contains("theme `neon` not applied");
    }
}
