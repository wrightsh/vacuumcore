//! The bench window: the shared panel over a cyclic task hosted in this
//! process.

use std::sync::Arc;

use anyhow::Context;
use eframe::egui::{self, Button, Ui};
use vc_api::{Command, InterlockAction};
use vc_gateway::{Authenticator, Gateway, Seat, Session, SessionEvent, Users};
use vc_panel::{
    DIALOG_WIDTH, LoginDialog, LoginEvent, LogoutAnswer, Panel, PressureDisplay, logout_dialog,
};
use vc_rt::RunnerHandle;

pub struct BenchApp {
    panel: Panel,
    gateway: Seat,
    /// Who is at the station; nobody, at Viewer, until someone logs in.
    session: Session,
    users: Arc<Users>,
    login: LoginDialog,
    /// Log out was clicked with an override on: what becomes of it is asked.
    logging_out: bool,
    /// Dropped with the app; dropping it runs the shutdown cycles.
    runner: Option<RunnerHandle>,
    backend_label: String,
    /// The simulator window (Goal 22) and what it is drawn in, as this
    /// application has no theme; `None` on the real bus.
    sim: Option<(vc_simview::SimView, vc_theme::Theme)>,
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
            gateway: Seat::new(gateway),
            session: Session::nobody(),
            users,
            login: LoginDialog::default(),
            logging_out: false,
            runner,
            backend_label,
            sim: None,
        }
    }

    /// What ends the command log if the window does not (D227).
    pub fn closer(&self) -> vc_gateway::Closer {
        self.gateway.closer()
    }

    /// The simulator's window, when that is the backend, in the built-in
    /// light theme.
    pub fn set_sim_view(&mut self, view: Option<vc_simview::SimView>) -> anyhow::Result<()> {
        let light = vc_theme::builtin_source("light").context("no built-in light theme")?;
        let theme = vc_theme::resolve_builtin(&light)?.theme;
        self.sim = view.map(|view| (view, theme));
        self.log_sim(false);
        Ok(())
    }

    /// Log what was done to the simulator, with who is logged in when a
    /// person did it.
    fn log_sim(&mut self, by_person: bool) {
        let Some((view, _)) = &mut self.sim else {
            return;
        };
        for did in view.take_done() {
            let by = by_person && did.event != "refused";
            self.gateway
                .sim_event(sim_entry(did), by.then_some(&self.session));
        }
    }
}

/// What was done to the simulator, as the command log has it (D219).
fn sim_entry(did: vc_simview::Did) -> vc_gateway::log::SimEntry {
    vc_gateway::log::SimEntry {
        event: did.event,
        target: did.target,
        device: did.device,
        fault: did.fault,
        value: did.value,
        after_s: did.after_s,
        count: did.count,
        cycle: did.cycle,
        note: did.note,
    }
}

impl eframe::App for BenchApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        // Not here only when the program is being ended without us.
        if self.gateway.take_back() {
            self.show(ui);
            self.gateway.leave();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Stop explicitly rather than rely on drop order inside eframe.
        if let Some(runner) = self.runner.take() {
            let _ = runner.stop();
        }
        // Outputs are off; now the log's `shutdown` entry, synced. After a
        // signal it may have been written for us, with the timing.
        if let Some(last) = self.gateway.end() {
            // The timing of the whole run, for the record.
            vc_host::print_timing(&last);
        }
    }
}

impl BenchApp {
    /// Draw one frame.
    fn show(&mut self, ui: &mut Ui) {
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
                if let Some((view, theme)) = &mut self.sim {
                    view.refresh();
                    ui.separator();
                    if ui.selectable_label(view.is_open(), "Simulator").clicked() {
                        view.set_open(!view.is_open());
                    }
                    let warning = theme.color.warning.text;
                    if view.is_paused() {
                        ui.colored_label(warning, "Simulator paused: commands wait");
                    }
                    match view.faults_in_force() {
                        0 => {}
                        1 => {
                            ui.colored_label(warning, "1 simulated fault");
                        }
                        n => {
                            ui.colored_label(warning, format!("{n} simulated faults"));
                        }
                    }
                }
            });
        });
        // An override stays on through a logout, so it is asked about (D252).
        if log_out && !self.gateway.overrides().is_empty() {
            self.logging_out = true;
            log_out = false;
        }
        if self.logging_out {
            match logout_dialog(ui.ctx(), &self.gateway, &self.session, None, DIALOG_WIDTH) {
                Some(LogoutAnswer::Release(device)) => self.panel.send(Command::Interlock {
                    device,
                    action: InterlockAction::Release,
                }),
                Some(LogoutAnswer::LogOut) => log_out = true,
                Some(LogoutAnswer::Cancel) => self.logging_out = false,
                None => {}
            }
        }
        if log_out {
            self.logging_out = false;
            self.panel.forget_questions();
            let (user, level) = (self.session.user().to_owned(), self.session.level());
            self.gateway
                .session_event(&user, level, SessionEvent::Logout, None);
            self.session = Session::nobody();
        }
        self.panel.show(
            ui,
            &mut self.gateway,
            &self.session,
            &self.backend_label,
            stopped,
        );
        if let Some((view, theme)) = &mut self.sim {
            let (io, now) = (self.gateway.description(), &self.panel.snapshot);
            let pressure = PressureDisplay::default();
            let read = |n: usize| vc_simview::Reading {
                text: vc_panel::signal_text(io, now, n, pressure),
                raw: now.raw[n],
            };
            view.show(ui.ctx(), theme, &read);
        }
        self.log_sim(true);
    }
}
