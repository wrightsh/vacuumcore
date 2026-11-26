//! The bench window: the shared panel over a cyclic task hosted in this
//! process.

use std::io::Write;

use std::sync::Arc;

use eframe::egui::{self, Button, Ui};
use vc_gateway::{Authenticator, Gateway, Session, Users};
use vc_panel::{LoginDialog, LoginEvent, Panel};
use vc_rt::RunnerHandle;

pub struct BenchApp {
    panel: Panel,
    gateway: Gateway,
    /// Who is at the station; nobody, at Viewer, until someone logs in.
    session: Session,
    users: Arc<Users>,
    login: LoginDialog,
    /// Dropped with the app; dropping it runs the shutdown cycles.
    runner: Option<RunnerHandle>,
    backend_label: String,
}

impl BenchApp {
    pub fn new(
        gateway: Gateway,
        users: Arc<Users>,
        runner: Option<RunnerHandle>,
        backend_label: String,
        cycle_rate_hz: f64,
    ) -> Self {
        BenchApp {
            panel: Panel::new(gateway.description().clone(), cycle_rate_hz),
            gateway,
            session: Session::nobody(),
            users,
            login: LoginDialog::default(),
            runner,
            backend_label,
        }
    }
}

impl eframe::App for BenchApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let stopped = self.runner.as_ref().is_some_and(RunnerHandle::is_finished);
        // The same login as the operator application (D60). There is no
        // idle logout here: the panel is a bench tool.
        let authenticator: Arc<dyn Authenticator> = self.users.clone();
        if let Some(LoginEvent::LoggedIn(session)) = self.login.show(ui.ctx(), &authenticator) {
            self.session = session;
        }
        egui::Panel::top("session").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.session.is_logged_in() {
                    ui.label(format!("Logged in: {}", self.session.level()));
                    if ui.button("Log out").clicked() {
                        self.session = Session::nobody();
                    }
                } else {
                    ui.label(self.session.level().label());
                    let busy = self.login.is_open() || self.login.is_checking();
                    if ui.add_enabled(!busy, Button::new("Log in")).clicked() {
                        self.login.open();
                    }
                }
            });
        });
        self.panel.show(
            ui,
            &mut self.gateway,
            &self.session,
            &self.backend_label,
            stopped,
        );
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Stop explicitly rather than rely on drop order inside eframe.
        if let Some(runner) = self.runner.take() {
            let _ = runner.stop();
        }
        // The timing of the whole run, for the record.
        let (t, cycles) = (self.panel.snapshot.timing, self.panel.snapshot.cycle);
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
