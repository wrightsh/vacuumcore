//! The bench panel: outputs, inputs, status bar.
//!
//! The panel reads the latest snapshot every frame and sends commands. It
//! never touches the backend and never waits on the cyclic thread. Channels
//! are numbered 1–8 on screen, as on the terminals; 0–7 in commands.

use eframe::egui::{
    self, Align, Button, Color32, DragValue, Grid, Layout, Response, RichText, Sense, Ui, Vec2,
    WidgetInfo,
};
use vc_api::goal1::local::ClientEnd;
use vc_api::goal1::{CHANNELS, Command, Snapshot};
use vc_api::{BusState, OutputMode, toggle};
use vc_rt::RunnerHandle;

const DEFAULT_HZ: f64 = 1.0;
const OUTPUT_ON: Color32 = Color32::from_rgb(230, 160, 40);
const INPUT_ON: Color32 = Color32::from_rgb(70, 190, 90);

pub struct BenchApp {
    client: ClientEnd,
    /// Dropped with the app; dropping it runs the all-off shutdown cycles.
    runner: Option<RunnerHandle>,
    backend_label: String,
    cycle_rate_hz: f64,
    /// Frequency entered per channel, kept while in manual mode.
    pub requested_hz: [f64; CHANNELS],
    /// The snapshot shown in the current frame.
    pub snapshot: Snapshot,
    /// Last problem worth telling the operator about.
    notice: Option<String>,
}

impl BenchApp {
    pub fn new(
        client: ClientEnd,
        runner: Option<RunnerHandle>,
        backend_label: String,
        cycle_rate_hz: f64,
    ) -> Self {
        Self {
            client,
            runner,
            backend_label,
            cycle_rate_hz,
            requested_hz: [DEFAULT_HZ; CHANNELS],
            snapshot: Snapshot::default(),
            notice: None,
        }
    }

    /// Draw one frame. Separate from `eframe::App::ui` so tests can drive it.
    pub fn show(&mut self, ui: &mut Ui) {
        self.snapshot = self.client.latest();
        if self.runner.as_ref().is_some_and(RunnerHandle::is_finished) {
            self.notice = Some("cyclic thread stopped; outputs are off".to_owned());
        }

        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Outputs");
            if ui.button("All off").clicked() {
                self.send(Command::AllOff);
            }
            ui.add_space(4.0);
            self.outputs(ui);
            ui.add_space(12.0);
            ui.separator();
            ui.heading("Inputs");
            self.inputs(ui);
        });

        // Repaint at display rate; the snapshot changes every cycle.
        ui.ctx().request_repaint();
    }

    fn send(&mut self, command: Command) {
        if self.client.send(command).is_err() {
            self.notice = Some("command queue full; command dropped".to_owned());
        }
    }

    fn outputs(&mut self, ui: &mut Ui) {
        Grid::new("outputs")
            .num_columns(6)
            .spacing([12.0, 6.0])
            .striped(true)
            .show(ui, |ui| {
                for title in ["Ch", "Output", "Mode", "Frequency", "Actual", "State"] {
                    ui.label(RichText::new(title).strong());
                }
                ui.end_row();
                for ch in 0..CHANNELS {
                    self.output_row(ui, ch);
                    ui.end_row();
                }
            });
    }

    fn output_row(&mut self, ui: &mut Ui, ch: usize) {
        let channel = u8::try_from(ch).unwrap_or(u8::MAX);
        let mode = self.snapshot.modes[ch];
        let lit = self.snapshot.outputs & (1 << ch) != 0;
        let setting = toggle::setting(self.requested_hz[ch], self.cycle_rate_hz);

        ui.label(format!("{}", ch + 1));

        // On/off: only meaningful in manual mode.
        let manual_on = match mode {
            OutputMode::Manual { on } => Some(on),
            OutputMode::Toggle { .. } => None,
        };
        let text = if manual_on == Some(true) { "On" } else { "Off" };
        let button =
            Button::selectable(manual_on == Some(true), text).min_size(Vec2::new(44.0, 0.0));
        if ui.add_enabled(manual_on.is_some(), button).clicked() {
            let on = !manual_on.unwrap_or(false);
            self.send(Command::SetOutputMode {
                channel,
                mode: OutputMode::Manual { on },
            });
        }

        // Mode selector. Leaving toggle mode turns the output off.
        ui.horizontal(|ui| {
            if ui
                .add(Button::selectable(manual_on.is_some(), "Manual"))
                .clicked()
                && manual_on.is_none()
            {
                self.send(Command::SetOutputMode {
                    channel,
                    mode: OutputMode::Manual { on: false },
                });
            }
            if ui
                .add(Button::selectable(manual_on.is_none(), "Toggle"))
                .clicked()
                && manual_on.is_some()
            {
                self.send(Command::SetOutputMode {
                    channel,
                    mode: setting.mode(),
                });
            }
        });

        // Frequency. While toggling, a change that moves the half period is
        // sent at once; one that rounds to the same half period is not, so
        // the phase is not restarted for nothing.
        let field = DragValue::new(&mut self.requested_hz[ch])
            .range(toggle::MIN_HZ..=1000.0)
            .speed(0.1)
            .max_decimals(2)
            .suffix(" Hz");
        if ui.add(field).changed() {
            let new = toggle::setting(self.requested_hz[ch], self.cycle_rate_hz);
            if let OutputMode::Toggle { half_period_cycles } = mode
                && half_period_cycles != new.half_period_cycles
            {
                self.send(Command::SetOutputMode {
                    channel,
                    mode: new.mode(),
                });
            }
        }

        ui.label(actual_text(&setting, self.cycle_rate_hz));
        lamp(ui, lit, OUTPUT_ON, &format!("Output {}", ch + 1));
    }

    fn inputs(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            for ch in 0..CHANNELS {
                ui.vertical(|ui| {
                    ui.set_width(36.0);
                    ui.label(format!("{}", ch + 1));
                    let lit = self.snapshot.inputs & (1 << ch) != 0;
                    lamp(ui, lit, INPUT_ON, &format!("Input {}", ch + 1));
                });
            }
        });
    }

    fn status_bar(&self, ui: &mut Ui) {
        let s = &self.snapshot;
        let t = &s.timing;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Backend: {}", self.backend_label));
            ui.separator();
            let bus = bus_text(&s.bus);
            if s.bus.is_operational() {
                ui.label(format!("Bus: {bus}"));
            } else {
                ui.colored_label(ui.visuals().warn_fg_color, format!("Bus: {bus}"));
            }
            ui.separator();
            ui.label(format!(
                "Cycle {:.2} ms (mean {:.2})",
                ms(t.nominal_period_ns),
                ms(t.period_mean_ns)
            ));
            ui.separator();
            ui.label(format!("Max latency {} µs", t.latency_max_ns / 1000));
            ui.separator();
            ui.label(format!("Overruns {}", t.overruns));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.monospace(format!("#{}", s.cycle));
            });
        });
        if let Some(notice) = &self.notice {
            ui.colored_label(ui.visuals().error_fg_color, notice);
        }
    }
}

impl eframe::App for BenchApp {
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

/// A round indicator, exposed to accessibility (and tests) as
/// "`name` on" / "`name` off".
fn lamp(ui: &mut Ui, on: bool, color: Color32, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
    let visuals = ui.visuals();
    let fill = if on {
        color
    } else {
        visuals.widgets.inactive.bg_fill
    };
    ui.painter().circle(
        rect.center(),
        8.0,
        fill,
        visuals.widgets.noninteractive.bg_stroke,
    );
    let label = format!("{name} {}", if on { "on" } else { "off" });
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &label));
    response
}

/// "16.67 Hz", with a note when the request was clamped.
fn actual_text(setting: &toggle::ToggleSetting, cycle_rate_hz: f64) -> String {
    let note = if !setting.clamped {
        ""
    } else if setting.actual_hz >= toggle::max_hz(cycle_rate_hz) {
        " (max)"
    } else {
        " (min)"
    };
    format!("{:.2} Hz{note}", setting.actual_hz)
}

/// Short bus description for the status bar.
pub fn bus_text(bus: &BusState) -> String {
    if !bus.link_up {
        return "link down".to_owned();
    }
    if bus.slaves_responding == 0 {
        return "no slaves responding".to_owned();
    }
    let names = [
        (BusState::AL_INIT, "INIT"),
        (BusState::AL_PREOP, "PREOP"),
        (BusState::AL_SAFEOP, "SAFEOP"),
        (BusState::AL_OP, "OP"),
    ];
    let states: Vec<&str> = names
        .iter()
        .filter(|(bit, _)| bus.al_states & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    let states = if states.is_empty() {
        "unknown state".to_owned()
    } else {
        states.join("+")
    };
    let wkc = if bus.wkc_ok {
        ""
    } else {
        ", working counter error"
    };
    format!("{states}, {} slaves{wkc}", bus.slaves_responding)
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use vc_api::goal1::local;
    use vc_io::goal1::{SimBackend, SimConfig};
    use vc_rt::RunnerConfig;

    use super::*;

    const RATE_HZ: f64 = 100.0;

    /// The panel over a real runner on a 10 ms simulated loopback bus.
    fn harness() -> Harness<'static, BenchApp> {
        let (client, core) = local::link(64);
        let sim = SimBackend::new(SimConfig {
            loopback: true,
            ..SimConfig::default()
        });
        let runner = vc_rt::goal1::spawn(sim, core, RunnerConfig::default()).unwrap();
        let app = BenchApp::new(client, Some(runner), "sim (loopback)".into(), RATE_HZ);
        Harness::builder()
            .with_size(Vec2::new(700.0, 520.0))
            .build_ui_state(|ui, app: &mut BenchApp| app.show(ui), app)
    }

    /// Step frames until `done` holds for the shown snapshot.
    fn settle(h: &mut Harness<'static, BenchApp>, done: impl Fn(&Snapshot) -> bool) {
        let give_up = Instant::now() + Duration::from_secs(5);
        loop {
            h.step();
            if done(&h.state().snapshot) {
                h.step();
                return;
            }
            assert!(
                Instant::now() < give_up,
                "timed out: {:?}",
                h.state().snapshot
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn clicking_an_output_lights_its_loopback_input() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        h.get_all_by_label("Off").nth(2).unwrap().click();
        settle(&mut h, |s| s.inputs == 0b100);
        assert_eq!(h.state().snapshot.outputs, 0b100);
        h.get_by_label("Output 3 on");
        h.get_by_label("Input 3 on");
        h.get_by_label("Input 1 off");

        h.get_by_label("On").click();
        settle(&mut h, |s| s.inputs == 0);
        h.get_by_label("Output 3 off");
    }

    #[test]
    fn toggling_shows_actual_frequency() {
        let mut h = harness();
        h.state_mut().requested_hz[0] = 16.7;
        h.state_mut().requested_hz[1] = 80.0;
        h.state_mut().requested_hz[2] = 0.001;
        h.step();
        h.get_by_label("16.67 Hz");
        h.get_by_label("50.00 Hz (max)");
        h.get_by_label("0.01 Hz (min)");

        h.get_all_by_label("Toggle").next().unwrap().click();
        settle(&mut h, |s| {
            s.modes[0]
                == OutputMode::Toggle {
                    half_period_cycles: 3,
                }
        });
        // Toggling at 16.67 Hz: the loopback input changes level.
        let mut seen = [false; 2];
        let give_up = Instant::now() + Duration::from_secs(5);
        while seen != [true, true] {
            assert!(Instant::now() < give_up, "input 1 never toggled");
            h.step();
            seen[usize::from(h.state().snapshot.inputs & 1)] = true;
            std::thread::sleep(Duration::from_millis(5));
        }

        // Back to manual leaves the output off.
        h.get_all_by_label("Manual").next().unwrap().click();
        settle(&mut h, |s| {
            s.modes[0] == OutputMode::Manual { on: false } && s.outputs == 0
        });
    }

    #[test]
    fn all_off_clears_everything() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        h.get_all_by_label("Off").next().unwrap().click();
        h.step();
        h.get_all_by_label("Toggle").nth(4).unwrap().click();
        settle(&mut h, |s| {
            s.outputs & 1 != 0 && matches!(s.modes[4], OutputMode::Toggle { .. })
        });

        h.get_by_label("All off").click();
        settle(&mut h, |s| {
            s.outputs == 0 && s.modes == [OutputMode::Manual { on: false }; CHANNELS]
        });
    }

    #[test]
    fn status_bar() {
        let mut h = harness();
        settle(&mut h, |s| s.cycle > 0);
        h.get_by_label_contains("Backend: sim (loopback)");
        h.get_by_label_contains("Bus: OP, 3 slaves");
        h.get_by_label_contains("Cycle 10.00 ms");
        h.get_by_label_contains("Overruns");
    }

    #[test]
    fn bus_text_cases() {
        let op = BusState {
            link_up: true,
            slaves_responding: 3,
            al_states: BusState::AL_OP,
            wkc_ok: true,
        };
        assert_eq!(bus_text(&op), "OP, 3 slaves");
        assert_eq!(
            bus_text(&BusState {
                wkc_ok: false,
                ..op
            }),
            "OP, 3 slaves, working counter error"
        );
        assert_eq!(
            bus_text(&BusState {
                al_states: BusState::AL_PREOP | BusState::AL_OP,
                ..op
            }),
            "PREOP+OP, 3 slaves"
        );
        assert_eq!(
            bus_text(&BusState { al_states: 0, ..op }),
            "unknown state, 3 slaves"
        );
        assert_eq!(
            bus_text(&BusState {
                slaves_responding: 0,
                ..op
            }),
            "no slaves responding"
        );
        assert_eq!(bus_text(&BusState::default()), "link down");
    }

    #[test]
    fn actual_text_cases() {
        assert_eq!(
            actual_text(&toggle::setting(10.0, RATE_HZ), RATE_HZ),
            "10.00 Hz"
        );
        assert_eq!(
            actual_text(&toggle::setting(500.0, RATE_HZ), RATE_HZ),
            "50.00 Hz (max)"
        );
        assert_eq!(
            actual_text(&toggle::setting(0.0, RATE_HZ), RATE_HZ),
            "0.01 Hz (min)"
        );
    }
}
