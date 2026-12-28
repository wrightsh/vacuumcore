//! The bench window: the shared panel over a cyclic task hosted in this
//! process.

use std::io::Write;

use std::sync::Arc;

use eframe::egui::{self, Button, Ui};
use vc_gateway::{Authenticator, Gateway, Session, SessionEvent, Users};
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
        match self.login.show(ui.ctx(), &authenticator) {
            Some(LoginEvent::LoggedIn(session)) => {
                let (user, level) = (session.user().to_owned(), session.level());
                self.gateway
                    .session_event(&user, level, SessionEvent::Login, None);
                self.session = session;
                self.gateway.session_changed(&self.session, "login");
            }
            Some(LoginEvent::Failed { user, reason }) => {
                self.gateway.session_event(
                    &user,
                    vc_api::Level::Viewer,
                    SessionEvent::LoginFailed,
                    Some(reason),
                );
            }
            None => {}
        }
        if let Some(problem) = self.gateway.log_problem() {
            self.panel
                .set_notice(format!("Command log not writing: {problem}"));
        } else if let Some(problem) = self.gateway.recorder_problem() {
            self.panel
                .set_notice(format!("Process data not writing: {problem}"));
        } else if let Some(space) = self.gateway.runs_low_space() {
            self.panel.set_notice(format!("Process data: {space}"));
        }
        let mut log_out = false;
        egui::Panel::top("session").show(ui, |ui| {
            ui.horizontal(|ui| {
                if self.session.is_logged_in() {
                    ui.label(format!("Logged in: {}", self.session.level()));
                    log_out = ui.button("Log out").clicked();
                } else {
                    ui.label(self.session.level().label());
                    let busy = self.login.is_open() || self.login.is_checking();
                    if ui.add_enabled(!busy, Button::new("Log in")).clicked() {
                        self.login.open();
                    }
                }
            });
        });
        if log_out {
            let (user, level) = (self.session.user().to_owned(), self.session.level());
            self.gateway
                .session_event(&user, level, SessionEvent::Logout, None);
            self.session = Session::nobody();
            self.gateway.session_changed(&self.session, "logout");
        }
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
        // Outputs are off; now the log's `shutdown` entry, synced.
        self.gateway.shutdown();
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
        let _ = writeln!(std::io::stdout(), "{}", t.spread());
    }
}
