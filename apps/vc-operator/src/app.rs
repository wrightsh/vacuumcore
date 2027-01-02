//! The application shell: tabs, status bar, settings, theme.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui::{self, Align, Button, DragValue, Layout, RadioButton, RichText, TextEdit, Ui};
use vc_api::{Command, DeviceCommand, DeviceId, InterlockAction, IoDescription, Snapshot};
use vc_gateway::{Authenticator, Denial, Gateway, IdleLogout, Seat, Session, SessionEvent, Users};
use vc_panel::{
    LoginDialog, LoginEvent, LogoutAnswer, Panel, PressureDisplay, logout_dialog, overrides_line,
    release_dialog,
};
use vc_rt::RunnerHandle;
use vc_theme::{ExportForm, Origin};

use crate::alarms::Alarms;
use crate::behaviors::{Asked, Behaviors};
use crate::datalog::Datalog;
use crate::manual::Manual;
use crate::recipes::Recipes;
use crate::settings::{MfcReading, Settings, Storage};
use crate::themes::ThemeState;
use crate::tray;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Run,
    Manual,
    Behaviors,
    Recipe,
    Alarms,
    Datalog,
    Maintenance,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::Run,
        Tab::Manual,
        Tab::Behaviors,
        Tab::Recipe,
        Tab::Alarms,
        Tab::Datalog,
        Tab::Maintenance,
    ];

    fn title(self) -> &'static str {
        match self {
            Tab::Run => "Run",
            Tab::Manual => "Manual",
            Tab::Behaviors => "Behaviors",
            Tab::Recipe => "Recipe",
            Tab::Alarms => "Alarms",
            Tab::Datalog => "Datalog",
            Tab::Maintenance => "Maintenance",
        }
    }

    /// The tab as the gateway knows it, for its access level.
    fn access(self) -> vc_gateway::Tab {
        match self {
            Tab::Run => vc_gateway::Tab::Run,
            Tab::Manual => vc_gateway::Tab::Manual,
            Tab::Behaviors => vc_gateway::Tab::Behaviors,
            Tab::Recipe => vc_gateway::Tab::Recipe,
            Tab::Alarms => vc_gateway::Tab::Alarms,
            Tab::Datalog => vc_gateway::Tab::Datalog,
            Tab::Maintenance => vc_gateway::Tab::Maintenance,
        }
    }
}

/// What the application was started on.
pub struct Host {
    pub tool_name: String,
    pub backend_label: String,
    pub cycle_rate_hz: f64,
    /// The password file people log in against.
    pub users: Arc<Users>,
    /// Every location, for the Files section (D159).
    pub locations: Option<vc_host::Locations>,
    pub backend: vc_host::Backend,
}

/// The categories of the Settings window, in the order of its side panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsCategory {
    Login,
    Appearance,
    ManualCanvas,
    /// Each system's settings (Goal 13).
    System,
    /// Where every file and folder is (Goal 15, D159).
    Files,
}

impl SettingsCategory {
    pub const ALL: [SettingsCategory; 5] = [
        SettingsCategory::Login,
        SettingsCategory::Appearance,
        SettingsCategory::ManualCanvas,
        SettingsCategory::System,
        SettingsCategory::Files,
    ];

    fn title(self) -> &'static str {
        match self {
            SettingsCategory::Login => "Login",
            SettingsCategory::Appearance => "Appearance",
            SettingsCategory::ManualCanvas => "Manual canvas",
            SettingsCategory::System => "System settings",
            SettingsCategory::Files => "Files",
        }
    }
}

/// The password form in Settings, for admin.
#[derive(Default)]
struct PasswordForm {
    level: Option<vc_api::Level>,
    new: String,
    repeat: String,
    /// What the last attempt said, and whether it was a problem.
    message: Option<(String, bool)>,
    /// The idle logout shown for `idle_of`, as last read or edited.
    idle_on: bool,
    idle_minutes: u32,
    idle_of: Option<vc_api::Level>,
}

impl PasswordForm {
    fn clear(&mut self) {
        for field in [&mut self.new, &mut self.repeat] {
            let mut bytes = std::mem::take(field).into_bytes();
            bytes.fill(0);
        }
    }
}

/// What an open file dialog was opened for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum DialogPurpose {
    /// The recipe folder, in the Files section of Settings.
    RecipeFolder,
    Import,
    Export {
        id: String,
        form: ExportForm,
    },
    /// The folder to export runs to, from Process data.
    ExportRuns {
        ids: Vec<String>,
    },
    /// The folder to export the Results subtab's table to: its file's
    /// name and text.
    ExportResults {
        name: String,
        text: String,
    },
}

pub struct OperatorApp {
    gateway: Seat,
    /// Who is at the station.
    session: Session,
    /// Dropped with the app; dropping it runs the shutdown cycles.
    runner: Option<RunnerHandle>,
    /// The simulator window (Goal 22); `None` on the real bus.
    sim_view: Option<vc_simview::SimView>,
    description: IoDescription,
    maintenance: Panel,
    manual: Manual,
    pub(crate) behaviors: Behaviors,
    pub(crate) recipes: Recipes,
    /// The Run tab (Goal 10).
    pub(crate) run: crate::run::Run,
    /// A start on a recipe from the Behaviors tab, in its asked-values
    /// window (D111): the owner, the behavior, the recipe, and the window.
    behaviors_prompt: Option<(
        vc_api::behavior::Owner,
        vc_api::behavior::BehaviorId,
        String,
        crate::asked::Prompt,
    )>,
    alarms: Alarms,
    pub(crate) datalog: Datalog,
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
    /// Whether the Manual canvas leaves out device names; saved too.
    pub hide_device_names: bool,
    /// The Files section of Settings (D159).
    pub files: crate::files::Files,
    /// The recipe folder's controls are open, under the Files header.
    recipe_folder_open: bool,
    /// Their folder field, and what the last change did.
    recipe_folder_text: String,
    recipe_folder_message: Option<(String, bool)>,
    notice: Option<String>,
    /// A file dialog open on its own thread, so the screen keeps updating.
    dialog: Option<(DialogPurpose, Receiver<Option<PathBuf>>)>,
    /// The dialog a test asked for: none opens in a test.
    #[cfg(test)]
    asked_dialog: Option<DialogPurpose>,
    users: Arc<Users>,
    login: LoginDialog,
    /// The device whose interlock override waits for confirmation.
    confirm_override: Option<DeviceId>,
    /// The device whose Release waits for its answer (D252).
    confirm_release: Option<DeviceId>,
    /// Log out was clicked with an override on: what becomes of it is asked.
    logging_out: bool,
    settings_open: bool,
    pub(crate) settings_category: SettingsCategory,
    /// The "System settings" category (Goal 13).
    system_settings: crate::system_settings::SystemSettings,
    passwords: PasswordForm,
    /// The egui time of the last input, for the idle logout.
    pub(crate) last_input: f64,
    /// How long the session at the station may sit idle; `None` is for
    /// ever. Read when it logs in, and when admin changes it.
    idle_limit: Option<std::time::Duration>,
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
            users,
            locations,
            backend,
        } = host;
        let own_rows = storage.rows();
        let Storage {
            settings: settings_path,
            themes: themes_dir,
        } = storage;
        // `--theme` first, then what was saved, then the fallback.
        let saved = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        let wanted = requested_theme.map(str::to_owned).or(saved.theme.clone());
        let (themes, notice) = ThemeState::new(themes_dir.as_deref(), wanted.as_deref());
        let description = gateway.description().clone();
        let snapshot = Snapshot::for_description(&description);
        let min_free = gateway.policy().runs_warn_free_bytes();
        let mut app = OperatorApp {
            files: crate::files::Files::new(locations, backend, own_rows, min_free),
            maintenance: Panel::new(description.clone(), cycle_rate_hz),
            manual: Manual::default(),
            behaviors: Behaviors::default(),
            recipes: Recipes::default(),
            run: crate::run::Run::default(),
            behaviors_prompt: None,
            alarms: Alarms::new(description.devices.len()),
            datalog: Datalog::default(),
            description,
            gateway: Seat::new(gateway),
            session,
            runner,
            sim_view: None,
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
            hide_device_names: saved.hide_device_names,
            recipe_folder_open: false,
            recipe_folder_text: String::new(),
            recipe_folder_message: None,
            notice,
            dialog: None,
            #[cfg(test)]
            asked_dialog: None,
            users,
            login: LoginDialog::default(),
            confirm_override: None,
            confirm_release: None,
            logging_out: false,
            settings_open: false,
            settings_category: SettingsCategory::Login,
            system_settings: crate::system_settings::SystemSettings::default(),
            passwords: PasswordForm::default(),
            last_input: 0.0,
            idle_limit: None,
        };
        app.idle_limit = app.idle_limit_of(app.session.level()).duration();
        app
    }

    /// The simulator's window, when that is the backend.
    pub fn set_sim_view(&mut self, view: Option<vc_simview::SimView>) {
        self.sim_view = view;
        // What it was started with, before any window is drawn. No person
        // did it.
        self.log_sim(false);
    }

    /// Log what was done to the simulator, with who is logged in when a
    /// person did it.
    fn log_sim(&mut self, by_person: bool) {
        let Some(view) = &mut self.sim_view else {
            return;
        };
        for did in view.take_done() {
            let by = by_person && did.event != "refused";
            self.gateway
                .sim_event(sim_entry(did), by.then_some(&self.session));
        }
    }

    /// What an idle station does with `level`: the level's own setting in
    /// the password file, or the default of `access.toml`.
    fn idle_limit_of(&self, level: vc_api::Level) -> IdleLogout {
        let default = self.gateway.policy().idle_logout().as_secs() / 60;
        match self.users.idle_logout(level) {
            Ok(Some(idle)) => idle,
            _ => IdleLogout::Minutes(u32::try_from(default).unwrap_or(u32::MAX)),
        }
    }

    /// Start `session`, replacing whoever was logged in, and log it.
    pub fn log_in(&mut self, session: Session) {
        self.idle_limit = self.idle_limit_of(session.level()).duration();
        let (user, level) = (session.user().to_owned(), session.level());
        self.session = session;
        self.system_settings.forget();
        self.gateway
            .session_event(&user, level, SessionEvent::Login, None);
    }

    /// Log out was clicked. An override stays on through a logout, so with one
    /// on it is asked about first (D252).
    fn ask_log_out(&mut self) {
        if self.gateway.overrides().is_empty() {
            self.log_out();
        } else {
            self.logging_out = true;
        }
    }

    /// Back to nobody, at Viewer. Every tab stays open to look at; only
    /// actions need a level (D61). It asks nothing and ends no override.
    pub fn log_out(&mut self) {
        self.end_session(SessionEvent::Logout);
    }

    /// Log out because of `event` (logout or auto-logout), and log it.
    fn end_session(&mut self, event: SessionEvent) {
        if self.session.is_logged_in() {
            let (user, level) = (self.session.user().to_owned(), self.session.level());
            self.gateway.session_event(&user, level, event, None);
        }
        self.session = Session::nobody();
        self.passwords.clear();
        self.system_settings.forget();
        // No question is left for whoever comes next to answer.
        self.confirm_override = None;
        self.confirm_release = None;
        self.logging_out = false;
        self.maintenance.forget_questions();
    }

    /// All off, from the header. Allowed at every level.
    fn all_off(&mut self) {
        let tab = Some(self.tab.access());
        if let Err(denial) = self.gateway.submit(&self.session, tab, Command::AllOff) {
            self.notice = Some(format!("All off not sent: {denial}"));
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

    /// Show or hide the device names on the Manual canvas and remember it.
    pub fn select_device_names(&mut self, show: bool) {
        self.hide_device_names = !show;
        self.notice = None;
        self.save_settings();
    }

    fn save_settings(&mut self) {
        let Some(path) = &self.settings_path else {
            return;
        };
        // Read first, so what an earlier version kept here and this one
        // only names (a recipe folder) is written back as it was.
        let mut settings = Settings::load(path);
        settings.theme = Some(self.themes.current_id().to_owned());
        settings.pressure = self.pressure;
        settings.mfc_reading = self.mfc_reading;
        settings.hide_device_names = self.hide_device_names;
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
        #[cfg(test)]
        {
            self.asked_dialog = Some(purpose);
            return;
        }
        #[allow(unreachable_code)]
        let dialog = rfd::AsyncFileDialog::new().add_filter("Theme", &["json"]);
        let (tx, rx) = mpsc::channel();
        let spawned = match &purpose {
            DialogPurpose::RecipeFolder => {
                let mut folder = rfd::AsyncFileDialog::new().set_title("Recipe folder");
                if let Some(dir) = self.gateway.recipes().map(|r| r.dir().to_path_buf()) {
                    folder = folder.set_directory(dir);
                }
                let picked = folder.pick_folder();
                std::thread::Builder::new()
                    .name("vc-file-dialog".into())
                    .spawn(move || {
                        let path = pollster::block_on(picked).map(|f| f.path().to_path_buf());
                        let _ = tx.send(path);
                    })
            }
            DialogPurpose::Import => {
                let picked = dialog.set_title("Import theme").pick_file();
                std::thread::Builder::new()
                    .name("vc-file-dialog".into())
                    .spawn(move || {
                        let path = pollster::block_on(picked).map(|f| f.path().to_path_buf());
                        let _ = tx.send(path);
                    })
            }
            DialogPurpose::ExportResults { .. } => {
                let mut folder = rfd::AsyncFileDialog::new().set_title("Export the results to");
                if let Some(dir) = &self.datalog.results.export_folder {
                    folder = folder.set_directory(dir);
                }
                let picked = folder.pick_folder();
                std::thread::Builder::new()
                    .name("vc-file-dialog".into())
                    .spawn(move || {
                        let path = pollster::block_on(picked).map(|f| f.path().to_path_buf());
                        let _ = tx.send(path);
                    })
            }
            DialogPurpose::ExportRuns { .. } => {
                let mut folder = rfd::AsyncFileDialog::new().set_title("Export runs to");
                if let Some(dir) = &self.datalog.process.export_folder {
                    folder = folder.set_directory(dir);
                }
                let picked = folder.pick_folder();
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
                DialogPurpose::RecipeFolder => {
                    self.recipe_folder_text = path.display().to_string();
                }
                DialogPurpose::Import => self.import_theme(&path),
                DialogPurpose::Export { id, form } => self.export_theme(&id, form, &path),
                DialogPurpose::ExportRuns { ids } => self.export_runs(&ids, &path),
                DialogPurpose::ExportResults { name, text } => {
                    self.export_results(&name, &text, &path);
                }
            },
        }
    }

    /// Write each of the runs `ids` into `folder` as a CSV and a JSON
    /// file, and its results as a CSV when it has any, each export logged
    /// (D140); what was done is told in the tray
    /// and the notice.
    pub fn export_runs(&mut self, ids: &[String], folder: &Path) {
        let mut problems = Vec::new();
        for id in ids {
            let result =
                self.gateway
                    .export_run(&self.session, Some(vc_gateway::Tab::Datalog), id, folder);
            if let Err(e) = result {
                problems.push(format!("{id}: {e}"));
            }
        }
        let done = ids.len() - problems.len();
        let outcome = if problems.is_empty() {
            Ok(format!(
                "{} exported to {}",
                if done == 1 {
                    "1 run".to_owned()
                } else {
                    format!("{done} runs")
                },
                folder.display()
            ))
        } else {
            Err(format!(
                "{done} of {} runs exported to {}; not exported: {}",
                ids.len(),
                folder.display(),
                problems.join("; ")
            ))
        };
        self.notice = Some(match &outcome {
            Ok(text) | Err(text) => text.clone(),
        });
        self.datalog.process.exported = Some(outcome);
        self.datalog.process.export_folder = Some(folder.to_path_buf());
    }

    /// Write the Results subtab's table, `text`, as `name` into `folder`,
    /// logged as `run_data.export` (Goal 13, D149).
    pub fn export_results(&mut self, name: &str, text: &str, folder: &Path) {
        let result = self.gateway.export_table(
            &self.session,
            Some(vc_gateway::Tab::Datalog),
            name,
            text,
            folder,
        );
        let outcome = match result {
            Ok(path) => Ok(format!("Exported to {}", path.display())),
            Err(e) => Err(format!("Not exported: {e}")),
        };
        self.notice = Some(match &outcome {
            Ok(text) | Err(text) => text.clone(),
        });
        self.datalog.results.exported = Some(outcome);
        self.datalog.results.export_folder = Some(folder.to_path_buf());
    }

    /// What ends the command log if the window does not (D227).
    pub fn closer(&self) -> vc_gateway::Closer {
        self.gateway.closer()
    }

    /// How many devices are in Alarms.
    pub fn alarms(&self) -> usize {
        crate::alarms::count(&self.snapshot)
    }

    /// Draw one frame. Separate from `eframe::App::ui` so tests can drive it.
    pub fn show(&mut self, ui: &mut Ui) {
        // Export clicked in Process data last frame: ask where to.
        if let Some(ids) = self.datalog.process.export_asked.take() {
            self.open_dialog(DialogPurpose::ExportRuns { ids });
        }
        if let Some((name, text)) = self.datalog.results.export_asked.take() {
            self.open_dialog(DialogPurpose::ExportResults { name, text });
        }
        self.poll_dialog();
        if self.applied != self.themes.generation() {
            vc_theme::apply(ui.ctx(), self.themes.theme());
            self.applied = self.themes.generation();
        }
        self.gateway.poll();
        self.snapshot = self.gateway.snapshot().clone();
        self.alarms.update(&self.snapshot);

        // Any input keeps the session; none for the idle time ends it.
        let (now, active) = ui.input(|i| {
            let active = !i.events.is_empty() || i.pointer.is_moving() || i.pointer.any_down();
            (i.time, active)
        });
        if active {
            self.last_input = now;
        }
        if self.session.is_logged_in()
            && let Some(limit) = self.idle_limit
            && now - self.last_input >= limit.as_secs_f64()
        {
            self.end_session(SessionEvent::AutoLogout);
            self.notice = Some("logged out after the idle time".to_owned());
        }
        let theme = self.themes.theme().clone();
        let authenticator: Arc<dyn Authenticator> = self.users.clone();
        let event = self.login.show(ui.ctx(), &authenticator);
        self.settings_window(ui.ctx());
        match event {
            Some(LoginEvent::LoggedIn(session)) => {
                self.last_input = now;
                self.log_in(session);
            }
            Some(LoginEvent::Failed { user, reason }) => {
                // The name tried, never the password.
                self.gateway.session_event(
                    &user,
                    vc_api::Level::Viewer,
                    SessionEvent::LoginFailed,
                    Some(reason),
                );
            }
            None => {}
        }
        if self.runner.as_ref().is_some_and(RunnerHandle::is_finished) {
            self.notice = Some("cyclic thread stopped; outputs are off".to_owned());
        }

        egui::Panel::top("tabs").show(ui, |ui| self.tab_bar(ui));
        if let Some(view) = &mut self.sim_view {
            view.refresh();
        }
        let status = egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        if let Some(view) = &mut self.sim_view {
            if status.inner {
                view.set_open(!view.is_open());
            }
            let (io, now, pressure) = (&self.description, &self.snapshot, self.pressure);
            let read = |n: usize| vc_simview::Reading {
                text: vc_panel::signal_text(io, now, n, pressure),
                raw: now.raw[n],
            };
            view.show(ui.ctx(), &theme, &read);
            // A person who steps through a run there is at the station.
            if view.take_used() {
                self.last_input = ui.input(|i| i.time);
            }
        }
        self.log_sim(true);
        let mut command: Option<Command> = None;
        // A save, rename, or delete from the Behaviors tab.
        let mut edit: Option<(String, vc_gateway::Edit)> = None;
        // And from the Recipe tab.
        let mut recipe_edit: Option<vc_gateway::RecipeEdit> = None;
        // A start on a recipe, from the Behaviors tab (Goal 9).
        let mut start: Option<(
            vc_api::behavior::Owner,
            vc_api::behavior::BehaviorId,
            String,
        )> = None;
        // A start or a stop from the Run tab (Goal 10).
        let mut run_ask: Option<crate::run::RunAsk> = None;
        let mut confirm = None;
        let mut release = None;
        let tab = Some(self.tab.access());
        let (gateway, session) = (&self.gateway, &self.session);
        let check = |device: DeviceId, command: DeviceCommand| {
            gateway
                .check(session, tab, &Command::Device { device, command })
                .err()
                .map(|d| d.to_string())
        };
        let latch_check = |device: DeviceId, action: InterlockAction| {
            gateway
                .check(session, tab, &Command::Interlock { device, action })
                .err()
                .map(|d| d.to_string())
        };
        if self.tab == Tab::Manual
            && let Some(device) = self.manual.selected()
        {
            egui::Panel::right("tray")
                .resizable(true)
                .default_size(theme.size.tray_width)
                .size_range(side_range(theme.size.tray_width))
                .show(ui, |ui| {
                    let clicked = tray::show(
                        ui,
                        device,
                        &self.description,
                        &self.snapshot,
                        &theme,
                        self.pressure,
                        &|c| check(device, c),
                        &|a| latch_check(device, a),
                    );
                    match clicked {
                        Some(tray::Action::Device(c)) => {
                            command = Some(Command::Device { device, command: c });
                        }
                        // Override is confirmed first (D67).
                        Some(tray::Action::Latch(InterlockAction::Override)) => {
                            confirm = Some(device);
                        }
                        // So is Release, which can move the device (D252).
                        Some(tray::Action::Latch(InterlockAction::Release)) => {
                            release = Some(device);
                        }
                        None => {}
                    }
                });
        }
        // With no device selected, the system's behaviors in the tray's
        // place: its mode, state, Start, Abort, Retry, Halt, and list.
        let tray_open = self.manual.selected().is_some();
        if self.tab == Tab::Manual
            && !tray_open
            && !self.manual.editing()
            && let Ok(system) = u16::try_from(self.manual.system())
            && let Some((o, _)) = gateway
                .description()
                .owner(vc_api::behavior::Owner::System(system))
        {
            egui::Panel::right("system panel")
                .resizable(true)
                .default_size(theme.size.behavior_panel_width)
                .size_range(side_range(theme.size.behavior_panel_width))
                .show(ui, |ui| {
                    match self.behaviors.system_panel(ui, gateway, session, &theme, o) {
                        Some(Asked::Command(c)) => command = Some(c),
                        Some(Asked::StartRecipe {
                            owner,
                            behavior,
                            recipe,
                        }) => start = Some((owner, behavior, recipe)),
                        Some(Asked::Edit { .. }) | None => {}
                    }
                });
        }
        // The layout editor's ribbon and panel, while the layout is edited
        // (D154). The tray and the system's panel are not drawn then.
        let mut layout_save = None;
        if self.tab == Tab::Manual && self.manual.ribbon_shown() {
            egui::Panel::top("layout ribbon").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(theme.size.control_height);
                    layout_save = self.manual.ribbon(ui, &theme);
                });
            });
        }
        if self.tab == Tab::Manual && self.manual.panel_shown() {
            egui::Panel::right("layout edit panel")
                .resizable(false)
                .exact_size(theme.size.layout_panel_width)
                .show(ui, |ui| self.manual.panel(ui, &theme));
        }
        // The draft's ribbon, across the tab while a behavior is edited
        // (D153).
        if self.tab == Tab::Behaviors && self.behaviors.ribbon_shown() {
            egui::Panel::top("behaviors ribbon").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(theme.size.control_height);
                    if let Some(Asked::Edit { owner, edit: e }) =
                        self.behaviors.ribbon(ui, gateway, session, &theme)
                    {
                        edit = Some((owner, e));
                    }
                });
            });
        }
        if self.tab == Tab::Behaviors {
            egui::Panel::right("behaviors panel")
                .resizable(true)
                .default_size(theme.size.behavior_panel_width)
                .size_range(side_range(theme.size.behavior_panel_width))
                .show(ui, |ui| {
                    match self.behaviors.panel(ui, gateway, session, &theme) {
                        Some(Asked::Command(c)) => command = Some(c),
                        Some(Asked::Edit { owner, edit: e }) => edit = Some((owner, e)),
                        Some(Asked::StartRecipe {
                            owner,
                            behavior,
                            recipe,
                        }) => start = Some((owner, behavior, recipe)),
                        None => {}
                    }
                });
        }
        if self.tab == Tab::Recipe {
            egui::Panel::right("recipes panel")
                .resizable(false)
                .exact_size(theme.size.recipe_list_width)
                .show(ui, |ui| {
                    if let Some(e) = self.recipes.panel(ui, gateway, session, &theme) {
                        recipe_edit = Some(e);
                    }
                });
        }
        // The run screen's ribbon, across the tab in edit mode (D113).
        let mut ribbon_ask = None;
        if self.tab == Tab::Run && self.run.ribbon_shown() {
            egui::Panel::top("run ribbon").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(theme.size.control_height);
                    ribbon_ask = self.run.ribbon(ui, gateway, &theme);
                });
            });
        }
        // The run screen's edit panel: always there while editing, of a
        // fixed width (D113).
        if self.tab == Tab::Run && self.run.panel_shown() {
            egui::Panel::right("run edit panel")
                .resizable(false)
                .exact_size(theme.size.run_panel_width)
                .show(ui, |ui| self.run.panel(ui, gateway, &theme));
        }
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Manual => {
                // A system that can run behaviors shows its mode, with the
                // same switch as the Behaviors tab (D75).
                // With no device selected the system panel has these.
                let switch = |ui: &mut Ui, n: usize| {
                    if !tray_open {
                        return None;
                    }
                    let system = u16::try_from(n).ok()?;
                    let owner = vc_api::behavior::Owner::System(system);
                    let (o, described) = gateway.description().owner(owner)?;
                    let status = gateway.snapshot().owners.get(o).copied()?;
                    let mut asked = None;
                    ui.horizontal(|ui| {
                        asked = crate::behaviors::mode_switch(
                            ui,
                            gateway,
                            session,
                            system,
                            status.mode,
                        );
                        let state = status
                            .state
                            .and_then(|s| described.states.get(usize::from(s.0)))
                            .map_or("unknown", String::as_str);
                        ui.label(format!("State: {state}"));
                        // What it runs, with the recipe and step (Goal 9).
                        crate::behaviors::run_line(ui, gateway, &theme, o);
                    });
                    asked
                };
                // The gateway's layout (D155), or the draft while it is
                // edited.
                if let Some(asked) = self.manual.show(
                    ui,
                    gateway,
                    session,
                    &self.description,
                    &self.snapshot,
                    &theme,
                    self.pressure,
                    self.mfc_reading,
                    !self.hide_device_names,
                    switch,
                ) {
                    command = Some(asked);
                }
            }
            Tab::Behaviors => match self.behaviors.canvas(ui, gateway, session, &theme) {
                Some(Asked::Command(c)) => command = Some(c),
                Some(Asked::Edit { owner, edit: e }) => edit = Some((owner, e)),
                Some(Asked::StartRecipe {
                    owner,
                    behavior,
                    recipe,
                }) => start = Some((owner, behavior, recipe)),
                None => {}
            },
            Tab::Alarms => {
                command = self
                    .alarms
                    .show(ui, &self.description, &self.snapshot, &theme, &|device| {
                        check(device, DeviceCommand::Reset)
                    })
                    .map(|(device, command)| Command::Device { device, command });
            }
            Tab::Datalog => {
                self.datalog
                    .show(ui, gateway, session, &self.description, &theme);
            }
            Tab::Maintenance => {
                lowerings(ui, gateway.policy());
                interlock_list(ui, &self.description);
                self.maintenance.refresh(gateway);
                self.maintenance.set_access_from(gateway, session, tab);
                self.maintenance.body(ui);
            }
            Tab::Recipe => {
                if let Some(e) = self.recipes.canvas(ui, gateway, session, &theme) {
                    recipe_edit = Some(e);
                }
            }
            Tab::Run => {
                run_ask = self.run.show(ui, gateway, session, &theme, self.pressure);
            }
        });
        if self.tab == Tab::Maintenance {
            self.maintenance
                .flush(&mut self.gateway, &self.session, tab);
        }
        if confirm.is_some() {
            self.confirm_override = confirm;
        }
        if let Some(device) = self.confirm_override
            && let Some(confirmed) = self.override_dialog(ui.ctx(), device, &theme)
        {
            self.confirm_override = None;
            if confirmed {
                command = Some(Command::Interlock {
                    device,
                    action: InterlockAction::Override,
                });
            }
        }
        if release.is_some() {
            self.confirm_release = release;
        }
        if let Some(device) = self.confirm_release
            && let Some(confirmed) = self.release_question(ui.ctx(), device, &theme)
        {
            self.confirm_release = None;
            if confirmed {
                command = Some(Command::Interlock {
                    device,
                    action: InterlockAction::Release,
                });
            }
        }
        if self.logging_out {
            let width = theme.size.dialog_width;
            match logout_dialog(ui.ctx(), &self.gateway, &self.session, tab, width) {
                Some(LogoutAnswer::Release(device)) => {
                    command = Some(Command::Interlock {
                        device,
                        action: InterlockAction::Release,
                    });
                }
                Some(LogoutAnswer::LogOut) => self.log_out(),
                Some(LogoutAnswer::Cancel) => self.logging_out = false,
                None => {}
            }
        }
        if let Some((owner, e)) = edit {
            let what = match &e {
                vc_gateway::Edit::Save { behavior, .. } => {
                    format!("Saved {owner}.{}", behavior.name)
                }
                vc_gateway::Edit::Delete { name } => format!("Deleted {owner}.{name}"),
                vc_gateway::Edit::Rename { from, to } => format!("Renamed {owner}.{from} to {to}"),
                vc_gateway::Edit::Settings { .. } => format!("Saved {owner}'s settings"),
            };
            let result = self.gateway.edit_behavior(&self.session, tab, &owner, e);
            self.behaviors.edited(result, &what);
        }
        // A recipe with asked cells opens their window first, as on the
        // Run tab (D111); one with none starts at once.
        if let Some((owner, behavior, recipe)) = start {
            let values = crate::asked::AskedValues::of(&self.gateway, &recipe)
                .filter(|v| !v.rows.is_empty());
            match values {
                Some(values) => {
                    let title = self
                        .gateway
                        .description()
                        .owner(owner)
                        .and_then(|(_, o)| o.behaviors.get(usize::from(behavior.0)))
                        .map_or(recipe.clone(), |b| {
                            b.title.clone().unwrap_or_else(|| b.name.clone())
                        });
                    let prompt = crate::asked::Prompt {
                        title: format!("Start {title}"),
                        values,
                    };
                    self.behaviors_prompt = Some((owner, behavior, recipe, prompt));
                }
                None => self.start_recipe(tab, owner, behavior, &recipe, &[]),
            }
        }
        let answer = self
            .behaviors_prompt
            .as_mut()
            .and_then(|(_, _, _, p)| p.show(ui.ctx(), &self.gateway, &theme));
        if let Some(start) = answer
            && let Some((owner, behavior, recipe, prompt)) = self.behaviors_prompt.take()
            && start
        {
            self.start_recipe(tab, owner, behavior, &recipe, &prompt.values.given());
        }
        if let Some(def) = layout_save {
            let result = self.gateway.save_layout(&self.session, tab, def);
            self.manual.saved(result);
        }
        let run_ask = run_ask.or(ribbon_ask);
        match run_ask {
            Some(crate::run::RunAsk::Start {
                owner,
                behavior,
                recipe,
                given,
            }) => {
                let started = self.gateway.run_start(
                    &self.session,
                    tab,
                    owner,
                    behavior,
                    recipe.as_deref(),
                    &given,
                );
                if let Err(denial) = started {
                    self.notice = Some(format!("not started: {denial}"));
                }
            }
            Some(crate::run::RunAsk::Save(screen)) => {
                let result = self.gateway.save_run_screen(&self.session, tab, screen);
                self.run.saved(result);
            }
            Some(crate::run::RunAsk::Act {
                owner,
                behavior,
                action,
            }) => {
                let sent = self
                    .gateway
                    .run_act(&self.session, tab, owner, behavior, action);
                if let Err(denial) = sent {
                    let what = match action {
                        vc_api::behavior::BehaviorAction::Retry => "retried",
                        _ => "aborted",
                    };
                    self.notice = Some(format!("not {what}: {denial}"));
                }
            }
            None => {}
        }
        if let Some(e) = recipe_edit {
            let what = match &e {
                vc_gateway::RecipeEdit::Save { name, .. } => format!("Saved {name}"),
                vc_gateway::RecipeEdit::Delete { name } => format!("Deleted {name}"),
                vc_gateway::RecipeEdit::Rename { from, to } => format!("Renamed {from} to {to}"),
            };
            let result = self.gateway.edit_recipe(&self.session, tab, e);
            self.recipes.edited(result, &what);
        }
        if let Some(command) = command {
            match self.gateway.submit(&self.session, tab, command) {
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

    /// Start `behavior` on `recipe` from the Behaviors tab, with the
    /// asked values `given`; a refusal goes in the notice.
    fn start_recipe(
        &mut self,
        tab: Option<vc_gateway::Tab>,
        owner: vc_api::behavior::Owner,
        behavior: vc_api::behavior::BehaviorId,
        recipe: &str,
        given: &[vc_config::Asked],
    ) {
        let started = self
            .gateway
            .start_recipe(&self.session, tab, owner, behavior, recipe, given);
        if let Err(denial) = started {
            self.notice = Some(format!("not started: {denial}"));
        }
    }

    /// The tabs, then on the right: All off, the session, and Settings.
    /// Every tab is open to everyone (D61).
    fn tab_bar(&mut self, ui: &mut Ui) {
        let faults = self.alarms();
        let height = self.themes.theme().size.tab_height;
        ui.horizontal(|ui| {
            ui.set_min_height(height);
            for tab in Tab::ALL {
                let title = match (tab, faults) {
                    (Tab::Alarms, n) if n > 0 => format!("Alarms ({n})"),
                    // A draft open there is not forgotten behind another tab.
                    (Tab::Behaviors, _) if self.behaviors.editing() => {
                        "Behaviors (editing)".to_owned()
                    }
                    (Tab::Recipe, _) if self.recipes.editing() => "Recipe (editing)".to_owned(),
                    (Tab::Run, _) if self.run.editing() => "Run (editing)".to_owned(),
                    (Tab::Manual, _) if self.manual.editing() => "Manual (editing)".to_owned(),
                    (Tab::Recipe, _) => match crate::recipes::invalid_count(&self.gateway) {
                        0 => tab.title().to_owned(),
                        n => format!("Recipe ({n} invalid)"),
                    },
                    _ => tab.title().to_owned(),
                };
                if ui.add(Button::selectable(self.tab == tab, title)).clicked() {
                    self.tab = tab;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Settings").clicked() {
                    self.settings_open = !self.settings_open;
                }
                ui.separator();
                self.session_controls(ui);
                ui.separator();
                if ui.button("All off").clicked() {
                    self.all_off();
                }
                self.override_indicator(ui);
            });
        });
    }

    /// The question before `device`'s override is released: `Some(false)` too
    /// when it has ended by itself meanwhile, by All off or a lost bus.
    fn release_question(
        &self,
        ctx: &egui::Context,
        device: DeviceId,
        theme: &vc_theme::Theme,
    ) -> Option<bool> {
        let n = device.index();
        let interlocks = self.snapshot.interlocks.get(n).copied().unwrap_or_default();
        match (
            self.description.devices.get(n),
            self.snapshot.devices.get(n),
        ) {
            (Some(info), Some(status)) if interlocks.overridden => {
                release_dialog(ctx, info, interlocks, status, theme.size.dialog_width)
            }
            _ => Some(false),
        }
    }

    /// "Interlock overridden: chamber.v_o2, by service since 14:05" beside All
    /// off, on every tab and for everyone, while any override is on (D67,
    /// D252). Clicking it shows the device.
    fn override_indicator(&mut self, ui: &mut Ui) {
        let Some((text, list)) = overrides_line(&self.gateway) else {
            return;
        };
        let first = self.gateway.overrides().first().map(|o| o.device);
        ui.separator();
        let color = self.themes.theme().color.interlock.overridden;
        // Shortened, and whole on hover, where the window is narrow.
        let button = Button::new(RichText::new(text).color(color).strong()).truncate();
        if ui.add(button).on_hover_text(list).clicked()
            && let Some(device) = first
        {
            self.tab = Tab::Manual;
            self.manual.select(&self.description, device);
        }
    }

    /// Ask before overriding `device`'s interlocks, naming each one it
    /// bypasses. `Some(true)` to override, `Some(false)` to cancel, `None`
    /// while it waits.
    fn override_dialog(
        &self,
        ctx: &egui::Context,
        device: DeviceId,
        theme: &vc_theme::Theme,
    ) -> Option<bool> {
        let info = self.description.devices.get(device.index())?;
        let status = self
            .snapshot
            .interlocks
            .get(device.index())
            .copied()
            .unwrap_or_default();
        let mut answer = None;
        let mut suspends = false;
        let modal = egui::Modal::new(egui::Id::unique("override interlocks")).show(ctx, |ui| {
            ui.set_max_width(theme.size.dialog_width);
            ui.heading("Override interlocks?");
            ui.label(format!(
                "{} will accept the commands these interlocks block, whether they hold or not:",
                info.name
            ));
            ui.add_space(theme.space.s);
            for (k, interlock) in info.interlocks.iter().enumerate() {
                let held = if status.is_unmet(k) { "not met" } else { "met" };
                if interlock.overridable {
                    ui.label(format!("Bypassed ({held}): {}", interlock.reason));
                    if let Some(command) = interlock.on_lost {
                        suspends = true;
                        ui.label(format!(
                            "{} by itself is suspended",
                            vc_api::trip_label(info.kind, command)
                        ));
                    }
                } else {
                    ui.weak(format!("Still checked: {}", interlock.reason));
                }
            }
            ui.add_space(theme.space.s);
            ui.weak(
                "It stays on until Release, All off, a lost bus, or the end of the program. \
                 Logging out does not end it.",
            );
            if suspends {
                ui.label("If the condition is still lost at Release, the device moves.");
            }
            ui.add_space(theme.space.m);
            ui.horizontal(|ui| {
                if ui.button("Override interlocks").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        answer
    }

    /// Log in or Log out, and who is at the station.
    fn session_controls(&mut self, ui: &mut Ui) {
        // One way in at a time: not while the dialog is up.
        let busy = self.login.is_open() || self.login.is_checking();
        if self.session.is_logged_in() {
            if ui.button("Log out").clicked() {
                self.ask_log_out();
            }
            ui.label(format!("Logged in: {}", self.session.level()));
        } else {
            if ui.add_enabled(!busy, Button::new("Log in")).clicked() {
                self.login.open();
            }
            ui.label(self.session.level().label());
        }
    }

    /// The Settings window: categories on the left, the chosen one on the
    /// right.
    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let theme = self.themes.theme().clone();
        let mut open = true;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        for category in SettingsCategory::ALL {
                            let selected = self.settings_category == category;
                            let button = Button::selectable(selected, category.title());
                            if ui.add(button).clicked() {
                                self.settings_category = category;
                                if category == SettingsCategory::Files {
                                    self.files.refresh();
                                }
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        // The settings' table is wider than a tray.
                        let width = if matches!(
                            self.settings_category,
                            SettingsCategory::System | SettingsCategory::Files
                        ) {
                            theme.size.tray_width * 2.5
                        } else {
                            theme.size.tray_width
                        };
                        ui.set_min_width(width);
                        ui.set_max_width(width);
                        ui.heading(self.settings_category.title());
                        ui.add_space(theme.space.s);
                        match self.settings_category {
                            SettingsCategory::Login => self.login_settings(ui),
                            SettingsCategory::Appearance => self.appearance_settings(ui),
                            SettingsCategory::ManualCanvas => self.canvas_settings(ui),
                            SettingsCategory::System => self.system_settings.show(
                                ui,
                                &mut self.gateway,
                                &self.session,
                                &theme,
                            ),
                            SettingsCategory::Files => self.files_settings(ui, &theme),
                        }
                    });
                });
            });
        self.settings_open = open;
    }

    /// Who is logged in, and for admin, the passwords.
    fn login_settings(&mut self, ui: &mut Ui) {
        let theme = self.themes.theme().clone();
        ui.horizontal(|ui| self.session_controls(ui));
        if self.session.is_logged_in() {
            ui.weak(match self.idle_limit {
                Some(limit) => format!(
                    "{} logs out after {} minutes without input.",
                    self.session.level(),
                    limit.as_secs() / 60
                ),
                None => format!("{} stays logged in when idle.", self.session.level()),
            });
        }
        ui.weak("Viewer is the logged-out level: it can look at everything and press All off.");
        ui.separator();
        ui.label(RichText::new("Passwords").strong());
        if self.session.level() < vc_api::Level::Admin {
            ui.label("Log in as admin to change passwords.");
            return;
        }
        let with_password = match self.users.levels_with_password() {
            Ok(levels) => levels,
            Err(e) => {
                ui.colored_label(theme.color.error.text, e.to_string());
                return;
            }
        };
        let chosen = self.passwords.level.unwrap_or(vc_api::Level::Operator);
        for level in vc_api::Level::ALL.into_iter().skip(1) {
            let text = if with_password.contains(&level) {
                level.label().to_owned()
            } else {
                format!("{} (no password yet)", level.label())
            };
            if ui.add(RadioButton::new(chosen == level, text)).clicked() {
                self.passwords.level = Some(level);
                self.passwords.message = None;
            }
        }
        ui.add_space(theme.space.s);
        let label = ui.label("New password");
        ui.add(TextEdit::singleline(&mut self.passwords.new).password(true))
            .labelled_by(label.id);
        let label = ui.label("Repeat");
        ui.add(TextEdit::singleline(&mut self.passwords.repeat).password(true))
            .labelled_by(label.id);
        let ready = !self.passwords.new.is_empty();
        if ui.add_enabled(ready, Button::new("Set password")).clicked() {
            let result = if self.passwords.new == self.passwords.repeat {
                self.users
                    .set_password(chosen, &self.passwords.new)
                    .map_err(|e| e.to_string())
            } else {
                Err("the two do not match".to_owned())
            };
            self.passwords.clear();
            if result.is_ok() {
                let (user, level) = (self.session.user().to_owned(), self.session.level());
                let detail = Some(chosen.name().to_owned());
                self.gateway
                    .session_event(&user, level, SessionEvent::PasswordChanged, detail);
            }
            self.passwords.message = Some(match result {
                Ok(()) => (format!("Password set for {}.", chosen.name()), false),
                Err(e) => (format!("Not changed: {e}."), true),
            });
        }

        // The same level's idle logout.
        ui.separator();
        ui.label(RichText::new(format!("Idle logout for {chosen}")).strong());
        if self.passwords.idle_of != Some(chosen) {
            let idle = self.idle_limit_of(chosen);
            self.passwords.idle_on = idle != IdleLogout::Never;
            if let IdleLogout::Minutes(m) = idle {
                self.passwords.idle_minutes = m;
            } else if self.passwords.idle_minutes == 0 {
                let default = self.gateway.policy().idle_logout().as_secs() / 60;
                self.passwords.idle_minutes = u32::try_from(default).unwrap_or(u32::MAX);
            }
            self.passwords.idle_of = Some(chosen);
        }
        ui.checkbox(&mut self.passwords.idle_on, "Log out when idle");
        ui.horizontal(|ui| {
            let label = ui.label("Idle minutes");
            ui.add_enabled(
                self.passwords.idle_on,
                DragValue::new(&mut self.passwords.idle_minutes)
                    .range(1..=IdleLogout::MAX_MINUTES)
                    .suffix(" min"),
            )
            .labelled_by(label.id);
        });
        if ui.button("Save idle logout").clicked() {
            let idle = if self.passwords.idle_on {
                IdleLogout::Minutes(self.passwords.idle_minutes)
            } else {
                IdleLogout::Never
            };
            self.passwords.message = Some(match self.users.set_idle_logout(chosen, idle) {
                Ok(()) => {
                    // It applies at once to a session of that level.
                    if chosen == self.session.level() {
                        self.idle_limit = idle.duration();
                    }
                    let detail = match idle {
                        IdleLogout::Never => format!("{}: never", chosen.name()),
                        IdleLogout::Minutes(m) => format!("{}: {m} min", chosen.name()),
                    };
                    let (user, level) = (self.session.user().to_owned(), self.session.level());
                    self.gateway.session_event(
                        &user,
                        level,
                        SessionEvent::IdleLogoutChanged,
                        Some(detail),
                    );
                    let text = match idle {
                        IdleLogout::Never => format!("{chosen} now stays logged in when idle."),
                        IdleLogout::Minutes(m) => {
                            format!("{chosen} now logs out after {m} idle minutes.")
                        }
                    };
                    (text, false)
                }
                Err(e) => (format!("Not changed: {e}."), true),
            });
        }
        if let Some((text, problem)) = &self.passwords.message {
            let color = if *problem {
                theme.color.error.text
            } else {
                theme.color.success.text
            };
            ui.colored_label(color, text);
        }
    }

    /// The theme, and its files.
    fn appearance_settings(&mut self, ui: &mut Ui) {
        let error = self.themes.theme().color.error.text;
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

    /// How the Manual canvas and its tray show values.
    fn canvas_settings(&mut self, ui: &mut Ui) {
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
        ui.label(RichText::new("Device names").strong());
        let mut show = !self.hide_device_names;
        if ui.checkbox(&mut show, "Show device names").changed() {
            self.select_device_names(show);
        }
    }

    /// The Files section (D159). Change… on its Recipes row opens the
    /// recipe folder's controls under the header.
    fn files_settings(&mut self, ui: &mut Ui, theme: &vc_theme::Theme) {
        if !self.files.header(ui, theme) {
            return;
        }
        if let Some((text, problem)) = &self.recipe_folder_message {
            let color = if *problem {
                theme.color.error.text
            } else {
                theme.color.success.text
            };
            ui.colored_label(color, text);
        }
        let change = self.recipe_folder_change();
        if change.is_err() {
            self.recipe_folder_open = false;
        }
        if self.recipe_folder_open {
            self.recipe_folder_controls(ui);
        }
        if self.files.table(ui, theme, &change) {
            self.recipe_folder_open = true;
            self.recipe_folder_message = None;
            self.recipe_folder_text = self
                .gateway
                .recipes()
                .map(|r| r.dir().display().to_string())
                .unwrap_or_default();
        }
    }

    /// Whether the recipe folder can be changed now, or why not: Admin
    /// changes it, and `--recipes` comes first for its run.
    fn recipe_folder_change(&self) -> Result<(), String> {
        if self
            .files
            .locations()
            .is_some_and(vc_host::Locations::recipes_by_flag)
        {
            Err("Set by --recipes for this run.".to_owned())
        } else if self.session.level() < vc_api::Level::Admin {
            Err("Log in as admin to change the folder.".to_owned())
        } else {
            Ok(())
        }
    }

    /// The folder the recipes are read from and saved to (Goal 9). It
    /// is read at once and kept in the station file, for every
    /// application that runs the tool (D158).
    fn recipe_folder_controls(&mut self, ui: &mut Ui) {
        let current = self.gateway.recipes().map(|r| r.dir().to_path_buf());
        let mut apply = None;
        ui.group(|ui| {
            ui.label(RichText::new("Recipe folder").strong());
            ui.weak("Each recipe is a file there, named after the recipe: oxide_etch.json.");
            let label = ui.label("Folder");
            ui.add(TextEdit::singleline(&mut self.recipe_folder_text).desired_width(f32::INFINITY))
                .labelled_by(label.id);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Browse…").clicked() {
                    self.open_dialog(DialogPurpose::RecipeFolder);
                }
                let text = self.recipe_folder_text.trim();
                let typed = (!text.is_empty()).then(|| PathBuf::from(text));
                let same = typed.is_some() && typed == current;
                if ui
                    .add_enabled(typed.is_some() && !same, Button::new("Use this folder"))
                    .clicked()
                {
                    apply = Some(typed);
                }
                if let Some(locations) = self.files.locations() {
                    let is_default = locations.recipes_are_default();
                    if ui
                        .add_enabled(!is_default, Button::new("Use the default"))
                        .on_hover_text(locations.recipes_default.display().to_string())
                        .clicked()
                    {
                        apply = Some(None);
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.recipe_folder_open = false;
                }
            });
            ui.weak(
                "The folder is made when the first recipe is saved in it. The choice is \
                 kept in the station file.",
            );
        });
        if let Some(dir) = apply {
            self.set_recipe_folder(dir);
        }
    }

    /// Read the recipes from `dir` (`None`: the default) and keep it in
    /// the station file. Refused while a recipe draft is open.
    pub fn set_recipe_folder(&mut self, dir: Option<PathBuf>) {
        if self.recipes.editing() {
            self.recipe_folder_message =
                Some(("Save or discard the recipe draft first.".to_owned(), true));
            return;
        }
        let Some(default) = self.files.locations().map(|l| l.recipes_default.clone()) else {
            return;
        };
        let path = dir.clone().unwrap_or(default);
        let Some(behaviors) = self.gateway.library().map(|l| l.behaviors().clone()) else {
            self.recipe_folder_message = Some(("Recipes cannot be read here.".to_owned(), true));
            return;
        };
        if path.exists() && !path.is_dir() {
            let text = format!("{} is a file, not a folder.", path.display());
            self.recipe_folder_message = Some((text, true));
            return;
        }
        if let Err(e) = self.files.choose_recipes(dir) {
            self.recipe_folder_message = Some((format!("{e:#}"), true));
            return;
        }
        let library = vc_gateway::RecipeLibrary::load(&path, &behaviors);
        let count = library.recipes().len();
        self.gateway.set_recipes(library);
        self.recipes = Recipes::default();
        self.recipe_folder_open = false;
        self.recipe_folder_text = path.display().to_string();
        self.recipe_folder_message = Some((
            format!("Reading recipes from {}: {count} found.", path.display()),
            false,
        ));
    }

    /// True when the simulator window's button was clicked.
    fn status_bar(&self, ui: &mut Ui) -> bool {
        let (s, theme) = (&self.snapshot, self.themes.theme());
        let mut clicked = false;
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
            // The cyclic task stops with this window until the service split, a
            // future goal (D28, D130).
            ui.weak(format!(
                "{}; control runs in this process",
                self.backend_label
            ));
            if let Some(view) = &self.sim_view {
                ui.separator();
                clicked = ui.selectable_label(view.is_open(), "Simulator").clicked();
                // With its window shut too: nobody takes a simulator with a
                // fault for a healthy one, or one that stands still for one
                // that runs.
                if view.is_paused() {
                    warn(ui, "Simulator paused: commands wait".to_owned());
                }
                match view.faults_in_force() {
                    0 => {}
                    1 => warn(ui, "1 simulated fault".to_owned()),
                    n => warn(ui, format!("{n} simulated faults")),
                }
            }
        });
        if let Some(problem) = self.gateway.log_problem() {
            ui.colored_label(
                theme.color.error.text,
                format!("Command log not writing: {problem}"),
            );
        }
        if let Some(problem) = self.gateway.recorder_problem() {
            ui.colored_label(
                theme.color.error.text,
                format!("Process data not writing: {problem}"),
            );
        }
        if let Some(space) = self.gateway.runs_low_space() {
            ui.colored_label(theme.color.warning.text, format!("Process data: {space}"));
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(theme.color.error.text, notice);
        }
        if let Some(first) = self.themes.warnings().first() {
            ui.colored_label(theme.color.warning.text, format!("theme: {first}"));
        }
        clicked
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

impl eframe::App for OperatorApp {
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

/// The entries of the access file that lower a level, with their reasons
/// (D56). Nothing when there are none.
/// Every interlock of the tool, as the device file gives it (Goal 6).
fn interlock_list(ui: &mut Ui, description: &IoDescription) {
    if description.devices.iter().all(|d| d.interlocks.is_empty()) {
        return;
    }
    egui::CollapsingHeader::new("Interlocks in the device file")
        .default_open(false)
        .show(ui, |ui| {
            for d in &description.devices {
                for interlock in &d.interlocks {
                    let blocks: Vec<&str> = interlock
                        .commands
                        .iter()
                        .map(|c| vc_api::registry::device_label(d.kind, *c))
                        .collect();
                    let can = if interlock.overridable {
                        "can be overridden"
                    } else {
                        "cannot be overridden"
                    };
                    let on_lost = interlock
                        .on_lost_text(d.kind)
                        .map_or_else(String::new, |t| format!("; {t}"));
                    ui.label(format!(
                        "{}: {} needs {} ({can}{on_lost})",
                        d.name,
                        blocks.join(", "),
                        interlock.reason
                    ));
                }
            }
        });
}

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

/// How narrow and how wide a resizable right panel can be dragged, for
/// one `width` wide at first: never narrower than that, and up to two
/// and a half times it.
fn side_range(width: f32) -> std::ops::RangeInclusive<f32> {
    width..=width * 2.5
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use vc_api::{DeviceStatus, local};
    use vc_config::{BENCH_CONFIG, BENCH_DEVICES, Catalogue, resolve, resolve_devices};
    use vc_device::ValveState;
    use vc_rt::RunnerConfig;
    use vc_sim::SimBackend;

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
        app_on(BENCH_CONFIG, BENCH_DEVICES, settings, theme, access)
    }

    /// The same, on another bus and device file.
    fn app_on(
        bus: &str,
        devices: &str,
        settings: Option<PathBuf>,
        theme: Option<&str>,
        access: &str,
    ) -> OperatorApp {
        let bus = resolve("bench.toml", bus, &Catalogue::builtin().unwrap()).unwrap();
        let devices = resolve_devices("devices.toml", devices, &bus).unwrap();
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
        let mut gateway = Gateway::new(client, policy, "test", RATE_HZ);
        // No layout file: a plain grid.
        gateway.set_layout(
            vc_gateway::LayoutFile::load(
                std::env::temp_dir().join("vc-operator-no-layout.json"),
                None,
                &devices,
            )
            .unwrap(),
        );
        OperatorApp::new(
            gateway,
            Session::login(vc_api::Level::Admin),
            Some(runner),
            Host {
                tool_name: "bench".into(),
                backend_label: "sim".into(),
                cycle_rate_hz: RATE_HZ,
                users: test_users(),
                locations: None,
                backend: vc_host::Backend::Sim,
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
        settle_within(h, Duration::from_secs(5), done);
    }

    /// [`settle`], waiting up to `limit`. The cyclic thread runs in real
    /// time, so a behavior's cycles take as long as a busy machine needs.
    fn settle_within(
        h: &mut Harness<'static, OperatorApp>,
        limit: Duration,
        done: impl Fn(&OperatorApp) -> bool,
    ) {
        let give_up = Instant::now() + limit;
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
    /// Open the Settings window on Appearance and let it settle.
    fn open_settings(h: &mut Harness<'static, OperatorApp>) {
        open_settings_at(h, SettingsCategory::Appearance);
    }

    /// A password file of this test's own, empty.
    fn test_users() -> Arc<Users> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("vc-operator-users-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Arc::new(Users::for_tests(dir.join("users.toml")))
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

    /// Every valve has settled closed: the first at startup, and those
    /// with travel times, whose closing the foreline valve's and roughing
    /// valve's interlocks wait for.
    fn all_closed(app: &OperatorApp) -> bool {
        app.snapshot.devices.iter().all(|d| match d {
            DeviceStatus::Valve(v) => v.state == ValveState::Closed,
            _ => true,
        })
    }

    /// The demo tool with its chamber pumped down: the simulator's inputs
    /// held as [`vc_config::DEMO_PUMPED`] says.
    fn demo_app_pumped() -> OperatorApp {
        demo_app_forced(vc_config::DEMO_DEVICES, &vc_config::DEMO_PUMPED)
    }

    /// Start the turbo and open the gate valve, and wait for both, so the
    /// trips on RF and the gases hold (Goal 11 step 11.4). The demo needs
    /// [`vc_config::DEMO_PUMPED`]'s inputs held for this.
    fn pump(h: &mut Harness<'static, OperatorApp>) {
        let service = Session::login(vc_api::Level::Service);
        let index = |h: &Harness<'static, OperatorApp>, name: &str| {
            let devices = &h.state().gateway.description().devices;
            devices.iter().position(|d| d.name == name).unwrap()
        };
        let (tmp, gate) = (index(h, "chamber.tmp"), index(h, "chamber.v_gate"));
        for (n, command) in [(tmp, DeviceCommand::Start), (gate, DeviceCommand::Open)] {
            let device = vc_api::DeviceId(u16::try_from(n).unwrap());
            h.state_mut()
                .gateway
                .submit(&service, None, Command::Device { device, command })
                .unwrap();
        }
        settle(h, |a| {
            matches!(a.snapshot.devices[tmp], DeviceStatus::TurboPump(p)
                if p.state == vc_device::TurboState::AtSpeed)
                && matches!(a.snapshot.devices[gate], DeviceStatus::Valve(v)
                    if v.state == ValveState::Open)
        });
    }

    /// The demo tool with `devices` as its device file.
    fn demo_app(devices: &str) -> OperatorApp {
        // The chamber held at 1 mTorr (3 V) and the foreline at 10 mTorr
        // (4 V): the simulator's chamber starts at atmosphere, and these
        // tests are not about pumping down.
        demo_app_forced(devices, &[("ai.ch1.value", 9830), ("ai.ch2.value", 13107)])
    }

    /// The same, with inputs held at a raw value.
    fn demo_app_forced(devices_text: &str, forced: &[(&str, i32)]) -> OperatorApp {
        demo_app_with(devices_text, forced, None, &[])
    }

    /// The same, with the chamber's behavior file replaced by `chamber`
    /// and the recipes directory holding `recipes` at startup.
    fn demo_app_with(
        devices_text: &str,
        forced: &[(&str, i32)],
        chamber: Option<&str>,
        recipes: &[(&str, &str)],
    ) -> OperatorApp {
        let catalogue = Catalogue::builtin().unwrap();
        // The readings are forced, and not the pressure a plasma would be in.
        let bus = vc_config::demo_bus_without_plasma();
        let bus = resolve("bus.toml", &bus, &catalogue).unwrap();
        let devices = resolve_devices("devices.toml", devices_text, &bus).unwrap();
        // The two-system fixture (the demo tool before Goal 9, D102) is
        // drawn with its own layout.
        let layout_text = if devices_text.contains("name = \"gasbox\"") {
            vc_config::TWO_SYSTEM_LAYOUT
        } else {
            vc_config::DEMO_LAYOUT
        };
        // The demo behaviors, as `main` loads them, for the demo's own
        // device file, and the fixture's for the fixture's; another device
        // file runs without.
        let files = if devices_text == vc_config::DEMO_DEVICES || chamber.is_some() {
            Some(&vc_config::DEMO_BEHAVIORS[..])
        } else if devices_text == vc_config::TWO_SYSTEM_DEVICES {
            Some(&vc_config::TWO_SYSTEM_BEHAVIORS[..])
        } else {
            None
        };
        let behaviors = if let Some(files) = files {
            let sources: Vec<vc_config::BehaviorSource<'_>> = files
                .iter()
                .map(|(owner, text)| vc_config::BehaviorSource {
                    owner,
                    file: owner,
                    text: match chamber {
                        Some(chamber) if *owner == "chamber" => chamber,
                        _ => text,
                    },
                })
                .collect();
            vc_config::resolve_behaviors(&sources, &devices, &bus).unwrap()
        } else {
            vc_config::ResolvedBehaviors::default()
        };
        let (client, core) = local::link(vc_io::describe_tool(&bus, &devices, &behaviors), 64);
        let mut sim = SimBackend::new(&bus, true);
        for (name, raw) in forced {
            sim.force_input(bus.signal(name).unwrap(), Some(*raw));
        }
        let runner = vc_rt::spawn_with_behaviors(
            sim,
            &bus,
            &devices,
            &behaviors,
            core,
            RunnerConfig::for_bus(&bus),
        )
        .unwrap();
        let mut gateway = Gateway::new(client, vc_gateway::Policy::defaults(), "test", RATE_HZ);
        // A directory of its own: the editing tests save into it.
        let dir = {
            use std::sync::atomic::{AtomicU32, Ordering};
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir()
                .join(format!("vc-operator-behaviors-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            dir
        };
        let recipes_dir = PathBuf::from(format!("{}-recipes", dir.display()));
        let _ = std::fs::remove_dir_all(&recipes_dir);
        std::fs::create_dir_all(&recipes_dir).unwrap();
        for (name, text) in recipes {
            std::fs::write(recipes_dir.join(format!("{name}.json")), text).unwrap();
        }
        gateway.set_recipes(vc_gateway::RecipeLibrary::load(&recipes_dir, &behaviors));
        // The demo's own run screen, saved beside its behaviors (Goal 10).
        gateway.set_run_screen(vc_gateway::RunScreenFile::load(
            format!("{}-run.json", dir.display()),
            (devices_text == vc_config::DEMO_DEVICES).then_some(vc_config::DEMO_RUN_SCREEN),
        ));
        // The layout, built in until one is saved beside the behaviors
        // (Goal 14).
        let layout = format!("{}-layout.json", dir.display());
        let _ = std::fs::remove_file(&layout);
        gateway.set_layout(
            vc_gateway::LayoutFile::load(layout, Some(("layout.json", layout_text)), &devices)
                .unwrap(),
        );
        let settings = format!("{}-settings.json", dir.display());
        gateway.set_library(vc_gateway::Library::new(dir, &devices, &bus, &behaviors));
        let _ = std::fs::remove_file(&settings);
        gateway.set_settings(
            vc_gateway::SettingsFile::load(settings, &behaviors).expect("no settings file"),
        );
        OperatorApp::new(
            gateway,
            Session::login(vc_api::Level::Admin),
            Some(runner),
            Host {
                tool_name: "demo-tool".into(),
                backend_label: "sim".into(),
                cycle_rate_hz: RATE_HZ,
                users: test_users(),
                locations: None,
                backend: vc_host::Backend::Sim,
            },
            Storage::default(),
            None,
        )
    }

    #[test]
    fn the_demo_tool_starts_on_the_simulator_with_its_systems() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, |a| a.snapshot.cycle > 0 && all_closed(a));
        h.get_by_label_contains("Tool: demo-tool");
        h.get_by_label("chamber.v_rough Closed");
        h.get_by_label("chamber.v_gate Closed");
        // The gases are on the chamber's canvas (D102).
        assert!(h.query_by_label("Gas box").is_none());
        h.get_by_label_contains("chamber.v_ar");
        h.get_by_label_contains("chamber.v_o2");
        // The load lock is a system of its own (D104).
        button(&h, "Load lock").click();
        h.step();
        h.step();
        h.get_by_label_contains("loadlock.v_vent");
        h.get_by_label_contains("loadlock.v_rough");
        h.get_by_label_contains("loadlock.g_lock");
        assert!(h.query_by_label_contains("chamber.v_gate").is_none());
        assert_eq!(h.state().alarms(), 0);
    }

    /// The simulator window is opened from the status bar, says a reading as
    /// the Manual tab does, and is not there without a simulator (Goal 22).
    #[test]
    fn the_simulator_window_opens_from_the_status_bar() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        steps(&mut h, 3);
        assert!(
            h.query_by_label("Simulator").is_none(),
            "no simulator given"
        );
        let catalogue = Catalogue::builtin().unwrap();
        let bus = resolve("bus.toml", vc_config::DEMO_BUS, &catalogue).unwrap();
        let devices = resolve_devices("devices.toml", vc_config::DEMO_DEVICES, &bus).unwrap();
        let (mut handle, mut sim) = vc_sim::link(&bus, true);
        let rough = bus.signal("do.ch1").unwrap();
        let stuck = vc_sim::Fault::on(rough, vc_sim::FaultKind::Stuck, None);
        handle.send(vc_sim::SimCommand::Set(stuck)).unwrap();
        let names = vc_host::signal_names(&bus, &devices).into_iter();
        let names = names.map(|n| vc_simview::Name {
            signal: n.signal,
            device: n.device,
            system: n.system,
            status_bit: n.status_bit,
        });
        let systems = devices.systems.iter().map(|s| s.title.clone()).collect();
        let mut view = vc_simview::SimView::new(handle, names.collect(), systems, bus.cycle_ms);
        view.started_with(&[stuck], Vec::new());
        let (hand, mut pace) = vc_io::pace();
        view.set_pace(Some(hand));
        h.state_mut().set_sim_view(Some(view));
        // Logged before any window is drawn, and as nobody's doing.
        let sim_lines = |h: &Harness<'static, OperatorApp>| -> Vec<serde_json::Value> {
            let entries = h.state().gateway.entries().iter();
            let lines = entries.map(|e| serde_json::from_str(&e.to_json()).unwrap());
            lines
                .filter(|l: &serde_json::Value| l["kind"] == "sim")
                .collect()
        };
        let start = sim_lines(&h);
        assert_eq!(start.len(), 1);
        assert_eq!(start[0]["event"], "at_start");
        assert_eq!(start[0]["target"], "do.ch1");
        assert_eq!(start[0]["device"], "chamber.v_rough");
        assert_eq!(start[0]["fault"], "stuck");
        assert!(start[0].get("user").is_none());
        steps(&mut h, 2);
        assert!(h.query_by_label_contains("chamber.v_gate, Valve").is_none());
        h.get_by_label("Simulator").click();
        steps(&mut h, 3);
        h.get_by_label_contains(
            "chamber.v_gate, Valve: actual shut; tool reads actuated off, at rest on",
        );
        // The truth is this handle's, whose simulator never ran, and the
        // reading the tool's, whose gauge this rig holds at 1 mTorr.
        h.get_by_label_contains("chamber.g_chamber, Gauge: actual 0 Torr; tool reads 1.00 mTorr");
        h.get_by_label("do_h2.ch1 (chamber.v_h2)");
        // A fault is said in the status bar, with the window shut too.
        vc_io::IoBackend::receive(&mut sim);
        steps(&mut h, 2);
        h.get_by_label("1 simulated fault");
        let commands = |h: &Harness<'static, OperatorApp>| h.state().gateway.records().len();
        let before = commands(&h);
        h.get_by_label("Clear all").click();
        steps(&mut h, 2);
        let line = sim_lines(&h).pop().unwrap();
        assert_eq!(line["event"], "cleared_all");
        assert_eq!((&line["count"], &line["cycle"]), (&1.into(), &1.into()));
        assert_eq!(line["user"], h.state().session.user());
        assert_eq!(commands(&h), before, "it is no command of the tool");
        // Paused, this window says so, and the log has it once it is so.
        h.key_press(egui::Key::Space);
        steps(&mut h, 2);
        h.get_by_label("Simulator paused: commands wait");
        assert!(!pace.take());
        steps(&mut h, 2);
        let line = sim_lines(&h).pop().unwrap();
        assert_eq!(
            (&line["event"], &line["cycle"]),
            (&"paused".into(), &0.into())
        );
        // The window has its name in it too.
        button(&h, "Simulator").click();
        steps(&mut h, 2);
        assert!(h.query_by_label_contains("chamber.v_gate, Valve").is_none());
        h.get_by_label("1 simulated fault");
    }

    #[test]
    fn a_device_moved_in_the_file_appears_under_the_other_system() {
        // On the two-system fixture. Its interlock's gauge is then in
        // another system, so it needs the gauge's full name.
        let moved = vc_config::TWO_SYSTEM_DEVICES
            .replacen(
                "name = \"v_gate\"\nsystem = \"chamber\"",
                "name = \"v_gate\"\nsystem = \"gasbox\"",
                1,
            )
            .replacen(
                "device = \"g_chamber\"",
                "device = \"chamber.g_chamber\"",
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
        settle(&mut h, all_closed);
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
            settle(&mut h, all_closed);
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
    fn a_saved_layout_is_drawn_without_a_restart() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, all_closed);
        let before = h.get_by_label("chamber.v_rough Closed").rect().center();
        // Saved through the gateway (Goal 14): the roughing valve two
        // cells to the left.
        let admin = Session::login(vc_api::Level::Admin);
        let gateway = &mut h.state_mut().gateway;
        let mut def = gateway.layout().unwrap().def().unwrap().clone();
        let place = def.systems[0]
            .1
            .devices
            .iter_mut()
            .find(|d| d.name == "v_rough")
            .unwrap();
        place.at[0] -= 2;
        gateway.save_layout(&admin, None, def).unwrap();
        steps(&mut h, 2);
        let after = h.get_by_label("chamber.v_rough Closed").rect().center();
        assert!(after.x < before.x, "{before:?} to {after:?}");
        assert!((after.y - before.y).abs() < 0.5);
    }

    #[test]
    fn the_selection_survives_a_subtab_change_and_the_canvas_closes_the_tray() {
        // Two subtabs: the two-system fixture.
        let mut h = harness(demo_app(vc_config::TWO_SYSTEM_DEVICES));
        settle(&mut h, all_closed);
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
            settle(&mut h, all_closed);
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
            let mut a = demo_app_pumped();
            a.select_theme(theme);
            let mut h = harness(a);
            let ar = h
                .state()
                .description
                .devices
                .iter()
                .position(|d| d.name == "chamber.mfc_ar")
                .unwrap();
            settle(&mut h, all_closed);
            pump(&mut h);
            h.get_by_label("chamber.mfc_ar Idle").click();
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
    fn device_names_on_the_canvas_can_be_hidden_and_the_icons_still_work() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, all_closed);
        assert!(!h.state().hide_device_names, "shown by default");
        open_settings_at(&mut h, SettingsCategory::ManualCanvas);
        h.get_by_label("Show device names").click();
        steps(&mut h, 2);
        assert!(h.state().hide_device_names);
        h.state_mut().settings_open = false;
        steps(&mut h, 2);
        // The names are only painted; each icon keeps its accessible
        // label and still opens its tray.
        h.get_by_label("chamber.g_fore Ok").click();
        steps(&mut h, 2);
        h.get_by_label("Pressure gauge");
        h.get_by_label("10.0 mTorr");
        open_settings_at(&mut h, SettingsCategory::ManualCanvas);
        h.get_by_label("Show device names").click();
        steps(&mut h, 2);
        assert!(!h.state().hide_device_names);
    }

    #[test]
    fn the_mfc_canvas_reading_is_a_setting_and_the_tray_keeps_both() {
        let mut h = harness(demo_app_pumped());
        settle(&mut h, all_closed);
        pump(&mut h);
        assert_eq!(h.state().mfc_reading, MfcReading::FlowAndSetpoint);
        open_settings_at(&mut h, SettingsCategory::ManualCanvas);
        h.get_by_label("Flow only").click();
        h.step();
        h.step();
        assert_eq!(h.state().mfc_reading, MfcReading::FlowOnly);
        h.state_mut().settings_open = false;
        h.step();
        h.get_by_label("chamber.mfc_ar Idle").click();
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
        // A program start begins with a rundown (D174): a shorter one, so
        // that the test need not wait 5 s for it.
        let devices = vc_config::DEMO_DEVICES.replace("rundown_ms = 5000", "rundown_ms = 2000");
        for theme in ["dark", "light"] {
            let mut a = demo_app(&devices);
            a.select_theme(theme);
            let mut h = harness(a);
            settle(&mut h, all_closed);
            settle(&mut h, |a| turbo(a) == Some(TurboState::Stopped));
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
            h.get_by_label_contains("/ 2.00 s");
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
            let mut a = demo_app_pumped();
            a.select_theme(theme);
            let mut h = harness(a);
            settle(&mut h, all_closed);
            pump(&mut h);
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

    fn apc(app: &OperatorApp) -> Option<vc_device::ThrottleValveStatus> {
        let n = app
            .description
            .devices
            .iter()
            .position(|d| d.name == "chamber.apc")?;
        match app.snapshot.devices.get(n) {
            Some(vc_api::DeviceStatus::ThrottleValve(s)) => Some(*s),
            _ => None,
        }
    }

    /// Goal 11 step 11.3 (D124): open, close, and a set point in mTorr,
    /// from the tray.
    #[test]
    fn a_throttle_valve_opens_closes_and_takes_a_pressure_from_the_tray() {
        use vc_device::ThrottleValveState as S;
        for theme in ["dark", "light"] {
            let mut a = demo_app(vc_config::DEMO_DEVICES);
            a.select_theme(theme);
            let mut h = harness(a);
            settle(&mut h, all_closed);
            h.get_by_label("chamber.apc Idle").click();
            steps(&mut h, 2);
            h.get_by_label("Throttle valve");
            h.get_by_label_contains("% open");
            // Reset is not offered until there is a fault.
            assert!(
                h.query_by_role_and_label(egui::Role::Button, "Reset")
                    .is_none()
            );

            button(&h, "Open").click();
            settle(&mut h, |a| apc(a).is_some_and(|s| s.state == S::Open));
            h.get_by_label("chamber.apc Open");
            h.get_by_label_contains("100 % open");
            h.get_by_label_contains("travel");
            button(&h, "Close").click();
            settle(&mut h, |a| apc(a).is_some_and(|s| s.state == S::Closed));
            h.get_by_label("chamber.apc Closed");

            // The set point in the device's unit, mTorr on the demo.
            h.get_by_role_and_label(egui::Role::SpinButton, "Setpoint")
                .focus();
            h.step();
            h.get_by_role_and_label(egui::Role::SpinButton, "Setpoint")
                .type_text("500");
            h.step();
            button(&h, "Set pressure").click();
            settle(&mut h, |a| {
                apc(a).is_some_and(|s| s.setpoint == Some(500.0))
            });
            assert_eq!(apc(h.state()).unwrap().state, S::Settling);
            h.get_by_label_contains("/ 500 mTorr");
        }
    }

    fn heater(app: &OperatorApp) -> Option<vc_device::TemperatureStatus> {
        match app.snapshot.devices.get(1) {
            Some(vc_api::DeviceStatus::TemperatureController(s)) => Some(*s),
            _ => None,
        }
    }

    /// Goal 17 step 17.9 (D181): a set point is not offered without the
    /// contactor; then it is given, and Off stops it, from the tray.
    #[test]
    fn a_temperature_controller_takes_a_set_point_and_off_from_the_tray() {
        use vc_config::{BENCH_HEATER_CONFIG, BENCH_HEATER_DEVICES};
        use vc_device::TemperatureState as S;
        for theme in ["dark", "light"] {
            let a = app_on(
                BENCH_HEATER_CONFIG,
                BENCH_HEATER_DEVICES,
                None,
                Some(theme),
                "",
            );
            let mut h = harness(a);
            // The line needs a moment for its first answers.
            settle_within(&mut h, Duration::from_secs(20), |a| {
                heater(a).is_some_and(|s| s.temperature.is_some())
            });
            h.get_by_label("heater.tc_heater Off (interlocked)").click();
            steps(&mut h, 2);
            h.get_by_label("Temperature controller");
            let set = "Set temperature";
            assert!(button(&h, set).accesskit_node().is_disabled());

            // The contactor, On and Off from its own tray (D182).
            h.get_by_label("heater.k_heater Off").click();
            steps(&mut h, 2);
            h.get_by_label("Contactor");
            button(&h, "On").click();
            settle(&mut h, |a| {
                matches!(a.snapshot.devices[0], DeviceStatus::Contactor(s)
                    if s.state == vc_device::ContactorState::On)
            });
            h.get_by_label("heater.k_heater On");
            h.get_by_label("heater.tc_heater Off").click();
            steps(&mut h, 2);
            h.get_by_role_and_label(egui::Role::SpinButton, "Setpoint")
                .focus();
            h.step();
            h.get_by_role_and_label(egui::Role::SpinButton, "Setpoint")
                .type_text("50");
            h.step();
            button(&h, set).click();
            settle(&mut h, |a| {
                heater(a).is_some_and(|s| s.setpoint == Some(50.0) && s.state == S::Settling)
            });
            h.get_by_label("heater.tc_heater Settling");
            h.get_by_label_contains("/ 50.0 °C");
            button(&h, "Off").click();
            settle(&mut h, |a| heater(a).is_some_and(|s| s.state == S::Off));
        }
    }

    fn cryo(app: &OperatorApp) -> Option<vc_device::CryoState> {
        match app.snapshot.devices.first() {
            Some(vc_api::DeviceStatus::CryoPump(s)) => Some(s.state),
            _ => None,
        }
    }

    /// Goal 21 step 21.4: the bench's simulated cryo pump is started and
    /// stopped from the tray, which shows its times.
    #[test]
    fn a_cryo_pump_starts_and_stops_from_the_tray() {
        use vc_config::{BENCH_CRYO_CONFIG, BENCH_CRYO_DEVICES};
        use vc_device::CryoState as S;
        // Cold in a second and a half, not half a minute.
        let bus = BENCH_CRYO_CONFIG.replace("cooldown_s = 30.0", "cooldown_s = 1.5");
        assert_ne!(bus, BENCH_CRYO_CONFIG);
        for theme in ["dark", "light"] {
            let a = app_on(&bus, BENCH_CRYO_DEVICES, None, Some(theme), "");
            let mut h = harness(a);
            settle(&mut h, |a| cryo(a) == Some(S::Off));
            h.get_by_label("cryo Off").click();
            steps(&mut h, 2);
            h.get_by_label("Cryo pump");
            button(&h, "Start").click();
            settle(&mut h, |a| cryo(a) == Some(S::Cooling));
            h.get_by_label("cryo Cooling");
            h.get_by_label_contains("s / 1 min 30 s");
            settle(&mut h, |a| cryo(a) == Some(S::Cold));
            h.get_by_label("cryo Cold");
            h.get_by_label_contains("cold in 1.");
            button(&h, "Stop").click();
            settle(&mut h, |a| cryo(a) == Some(S::Off));
        }
    }

    fn dome(app: &OperatorApp) -> Option<vc_device::DriveStatus> {
        match app.snapshot.devices.first() {
            Some(vc_api::DeviceStatus::RotationDrive(s)) => Some(*s),
            _ => None,
        }
    }

    /// Goal 21 step 21.7: the bench's simulated dome is started at a speed,
    /// parked, and stopped from the tray.
    #[test]
    fn a_rotation_drive_starts_parks_and_stops_from_the_tray() {
        use vc_config::{BENCH_DRIVE_CONFIG, BENCH_DRIVE_DEVICES};
        use vc_device::DriveState as S;
        // It counts as stopped at once at the start.
        let devices = BENCH_DRIVE_DEVICES.replace("stop_ms = 3000", "stop_ms = 100");
        assert_ne!(devices, BENCH_DRIVE_DEVICES);
        for theme in ["dark", "light"] {
            let a = app_on(BENCH_DRIVE_CONFIG, &devices, None, Some(theme), "");
            let mut h = harness(a);
            let is = |a: &OperatorApp, state| dome(a).is_some_and(|s| s.state == state);
            settle(&mut h, |a| is(a, S::Stopped));
            h.get_by_label("dome Stopped").click();
            steps(&mut h, 2);
            h.get_by_label("Rotation drive");
            h.get_by_role_and_label(egui::Role::SpinButton, "Speed")
                .focus();
            h.step();
            h.get_by_role_and_label(egui::Role::SpinButton, "Speed")
                .type_text("45");
            h.step();
            button(&h, "Start").click();
            settle(&mut h, |a| dome(a).is_some_and(|s| s.speed == 45.0));
            h.get_by_label_contains("45.0 rpm, turning");
            button(&h, "Park").click();
            settle(&mut h, |a| is(a, S::Parking));
            button(&h, "Stop").click();
            settle(&mut h, |a| dome(a).is_some_and(|s| s.speed == 0.0));
        }
    }

    fn indexer(app: &OperatorApp) -> Option<vc_device::GenevaStatus> {
        match app.snapshot.devices.first() {
            Some(vc_api::DeviceStatus::GenevaIndexer(s)) => Some(*s),
            _ => None,
        }
    }

    /// Goal 21 step 21.6: the bench's simulated crucible is sent to a pocket
    /// and stopped in a move from the tray, and its icon says where it is.
    #[test]
    fn an_indexer_goes_to_a_pocket_and_stops_from_the_tray() {
        use vc_config::{BENCH_GENEVA_CONFIG, BENCH_GENEVA_DEVICES};
        use vc_device::GenevaState as S;
        // A pocket in half a second, not five.
        let bus = BENCH_GENEVA_CONFIG.replace("turn_ms = 5000", "turn_ms = 500");
        assert_ne!(bus, BENCH_GENEVA_CONFIG);
        let devices =
            BENCH_GENEVA_DEVICES.replace("index_input", "input_filter_ms = 20\nindex_input");
        for theme in ["dark", "light"] {
            let a = app_on(&bus, &devices, None, Some(theme), "");
            let mut h = harness(a);
            settle(&mut h, |a| indexer(a).is_some_and(|s| s.pocket == Some(1)));
            h.get_by_label("crucible At position").click();
            steps(&mut h, 2);
            h.get_by_label("Geneva indexer");
            h.get_by_label_contains("pocket 1");
            h.get_by_role_and_label(egui::Role::SpinButton, "Pocket")
                .focus();
            h.step();
            h.get_by_role_and_label(egui::Role::SpinButton, "Pocket")
                .type_text("3");
            h.step();
            button(&h, "Go").click();
            settle(&mut h, |a| {
                indexer(a).is_some_and(|s| s.state == S::Moving && s.wanted == Some(3))
            });
            h.get_by_label_contains("to pocket 3");
            settle(&mut h, |a| indexer(a).is_some_and(|s| s.pocket == Some(3)));
            h.get_by_role_and_label(egui::Role::SpinButton, "Pocket")
                .focus();
            h.step();
            h.get_by_role_and_label(egui::Role::SpinButton, "Pocket")
                .type_text("6");
            h.step();
            button(&h, "Go").click();
            settle(&mut h, |a| indexer(a).is_some_and(|s| s.run));
            button(&h, "Stop").click();
            settle(&mut h, |a| indexer(a).is_some_and(|s| !s.run));
        }
    }

    fn rf_match(app: &OperatorApp) -> Option<vc_device::RfMatchStatus> {
        match app.snapshot.devices.first() {
            Some(vc_api::DeviceStatus::RfMatch(s)) => Some(*s),
            _ => None,
        }
    }

    /// Goal 19 (D192, D195): a match is held, takes a set position for each
    /// capacitor, and is let go, from the tray.
    #[test]
    fn an_rf_match_holds_moves_and_is_let_go_from_the_tray() {
        use vc_config::{BENCH_MATCH_CONFIG, BENCH_MATCH_DEVICES};
        use vc_device::RfMatchState as S;
        for theme in ["dark", "light"] {
            let a = app_on(
                BENCH_MATCH_CONFIG,
                BENCH_MATCH_DEVICES,
                None,
                Some(theme),
                "",
            );
            let mut h = harness(a);
            settle(&mut h, |a| {
                rf_match(a).is_some_and(|s| s.load_position.is_some())
            });
            h.get_by_label("match1 Auto").click();
            steps(&mut h, 2);
            h.get_by_label("RF match");
            button(&h, "Hold").click();
            settle(&mut h, |a| {
                rf_match(a).is_some_and(|s| s.state == S::Holding)
            });
            h.get_by_label("match1 Holding");
            h.get_by_label_contains("load 40.0 / 40.0 %, tune 60.0 / 60.0 %");
            // Each capacitor has a line of its own: the field, then its button.
            let middle = |h: &Harness<'static, OperatorApp>, field: &str, send: &str| {
                let field = h.get_by_role_and_label(egui::Role::SpinButton, field);
                let (field, send) = (field.rect(), button(h, send).rect());
                assert!(field.right() < send.left());
                assert!((field.center().y - send.center().y).abs() < 2.0);
                field.center().y
            };
            let hold = button(&h, "Hold").rect().bottom();
            let load = middle(&h, "Load setpoint", "Set load");
            let tune = middle(&h, "Tune setpoint", "Set tune");
            assert!(hold < load && load + 10.0 < tune, "{hold} {load} {tune}");
            // A device takes one
            // command a cycle, and two frames can be faster than that: wait
            // for the first to be taken, as a person would.
            for (field, send, value, set) in [
                ("Load setpoint", "Set load", "25", (25.0, 60.0)),
                ("Tune setpoint", "Set tune", "75", (25.0, 75.0)),
            ] {
                h.get_by_role_and_label(egui::Role::SpinButton, field)
                    .focus();
                h.step();
                h.get_by_role_and_label(egui::Role::SpinButton, field)
                    .type_text(value);
                h.step();
                button(&h, send).click();
                settle(&mut h, |a| {
                    rf_match(a).is_some_and(|s| {
                        s.state == S::Holding
                            && (s.load_setpoint, s.tune_setpoint) == (Some(set.0), Some(set.1))
                    })
                });
            }
            button(&h, "Auto").click();
            settle(&mut h, |a| rf_match(a).is_some_and(|s| s.state == S::Auto));
        }
    }

    #[test]
    fn a_gauge_shows_its_value_on_the_icon_and_in_a_tray_with_no_commands() {
        for theme in ["dark", "light"] {
            let mut a = demo_app(vc_config::DEMO_DEVICES);
            a.select_theme(theme);
            let mut h = harness(a);
            settle(&mut h, all_closed);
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
        settle(&mut h, all_closed);
        h.get_by_label("chamber.g_chamber Ok").click();
        h.step();
        h.step();
        assert_eq!(h.state().pressure, PressureDisplay::TorrAndMilliTorr);
        h.get_by_label("1.00 mTorr");
        open_settings_at(&mut h, SettingsCategory::ManualCanvas);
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
        settle(&mut h, all_closed);
        h.get_by_label("chamber.g_chamber OverRange").click();
        h.step();
        h.step();
        h.get_by_label("> 1000 Torr");
        assert_eq!(h.state().alarms(), 0, "out of range is a reading");

        // A channel the terminal flags reads as invalid, with no value, and
        // is an alarm with no Reset.
        let forced = [("ai.ch1.error", 1)];
        let mut h = harness(demo_app_forced(vc_config::DEMO_DEVICES, &forced));
        settle(&mut h, all_closed);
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
            ("Run", "This tool has no run screen."),
            ("Recipe", "There is no recipe directory here."),
            ("Alarms", "No alarms."),
            ("Behaviors", "This tool has no behaviors."),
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
        // The raw I/O panel, with the bench valve in its Devices section,
        // and its own All off beside the header's.
        assert_eq!(h.get_all_by_label("All off").count(), 2);
        h.get_by_label("Devices");
        h.get_by_label("v1 (valve)");
        assert_eq!(h.state().tab, Tab::Maintenance);
    }

    // Access levels and login (Goal 5 step 5.6, D60 to D62).

    fn is_disabled(node: &egui_kittest::Node<'_>) -> bool {
        node.accesskit_node().is_disabled()
    }

    fn steps(h: &mut Harness<'static, OperatorApp>, n: usize) {
        for _ in 0..n {
            h.step();
        }
    }

    /// Hover `label`'s button long enough for its tooltip to show.
    fn hover_button(h: &mut Harness<'static, OperatorApp>, label: &str) {
        button(h, label).hover();
        steps(h, 60);
    }

    /// The demo tool with `session` at the station, settled.
    fn demo_as(session: Session, theme: &str) -> Harness<'static, OperatorApp> {
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.select_theme(theme);
        a.log_in(session);
        let mut h = harness(a);
        settle(&mut h, all_closed);
        h
    }

    #[test]
    fn as_viewer_every_tab_opens_actions_are_locked_and_all_off_works() {
        for theme in ["dark", "light"] {
            let mut h = demo_as(Session::nobody(), theme);
            assert_eq!(h.state().tab, Tab::Manual);
            h.get_by_label("Viewer");
            // Maintenance first: its panel has "Manual" buttons of its own.
            for tab in ["Maintenance", "Run", "Recipe", "Alarms", "Manual"] {
                assert!(!is_disabled(&button(&h, tab)), "{tab}");
                button(&h, tab).click();
                steps(&mut h, 2);
            }
            assert_eq!(h.state().tab, Tab::Manual);

            // The tray opens to look; its commands need Service.
            h.get_by_label("chamber.v_rough Closed").click();
            steps(&mut h, 2);
            assert!(is_disabled(&button(&h, "Open")));
            hover_button(&mut h, "Open");
            h.get_by_label("Needs Service");

            let before = h.state().gateway.records().len();
            button(&h, "All off").click();
            settle(&mut h, |a| {
                a.gateway.records().len() > before
                    && matches!(
                        a.gateway.records().back().map(|r| r.result),
                        Some(vc_gateway::RecordResult::Done(_))
                    )
            });
            let record = h.state().gateway.records().back().unwrap().clone();
            assert_eq!(record.command, Some(vc_api::CommandId::ALL_OFF));
            assert_eq!(
                (record.user.as_str(), record.level),
                ("", vc_api::Level::Viewer)
            );
            assert!(matches!(
                record.result,
                vc_gateway::RecordResult::Done(o) if o.result == vc_api::CommandResult::Applied
            ));
        }
    }

    #[test]
    fn as_process_the_device_controls_and_reset_need_service() {
        for theme in ["dark", "light"] {
            let text = vc_config::DEMO_DEVICES.replacen(
                "open_timeout_ms = 2000",
                "open_timeout_ms = 100",
                1,
            );
            let mut a = demo_app(&text);
            a.select_theme(theme);
            let mut h = harness(a);
            settle(&mut h, all_closed);
            // Fault the valve as admin, then look at it as process.
            h.get_by_label("chamber.v_rough Closed").click();
            steps(&mut h, 2);
            button(&h, "Open").click();
            settle(&mut h, |a| valve(a) == Some(ValveState::Fault));
            h.state_mut().log_in(Session::login(vc_api::Level::Process));
            steps(&mut h, 2);
            h.get_by_label("Logged in: Process");
            assert!(is_disabled(&button(&h, "Reset")));
            hover_button(&mut h, "Reset");
            h.get_by_label("Needs Service");

            // The same on the Alarms tab.
            h.get_by_label("Alarms (1)").click();
            steps(&mut h, 2);
            assert!(is_disabled(&button(&h, "Reset")));

            // Service can reset it.
            h.state_mut().log_in(Session::login(vc_api::Level::Service));
            steps(&mut h, 2);
            button(&h, "Reset").click();
            settle(&mut h, |a| a.alarms() == 0);
        }
    }

    #[test]
    fn raw_io_on_maintenance_needs_engineer() {
        let mut h = demo_as(Session::login(vc_api::Level::Service), "dark");
        button(&h, "Maintenance").click();
        steps(&mut h, 3);
        let toggles: Vec<_> = h.get_all_by_label("Toggle").collect();
        assert!(!toggles.is_empty());
        assert!(toggles.iter().all(is_disabled), "raw I/O needs Engineer");
        drop(toggles);
        // The device rows in the same panel are Service's.
        assert!(h.get_all_by_label("Open").any(|b| !is_disabled(&b)));

        h.state_mut()
            .log_in(Session::login(vc_api::Level::Engineer));
        steps(&mut h, 3);
        assert!(h.get_all_by_label("Toggle").any(|b| !is_disabled(&b)));
    }

    #[test]
    fn the_idle_time_logs_out_and_leaves_the_screen_as_it_is() {
        let mut h = demo_as(Session::login(vc_api::Level::Service), "dark");
        h.get_by_label("chamber.v_rough Closed").click();
        steps(&mut h, 4);
        assert!(h.state().session.is_logged_in(), "not yet");

        let idle = h.state().gateway.policy().idle_logout().as_secs_f64();
        h.state_mut().last_input = -idle;
        steps(&mut h, 2);
        assert!(!h.state().session.is_logged_in());
        assert_eq!(h.state().tab, Tab::Manual, "the tab stays");
        assert!(h.state().manual.selected().is_some(), "and the tray");
        assert!(is_disabled(&button(&h, "Open")), "but its commands lock");
        h.get_by_label("logged out after the idle time");
        button(&h, "Log in");
    }

    /// The enabled "Log in": the dialog's while it is open, else the
    /// header's.
    fn log_in_button<'h>(h: &'h Harness<'static, OperatorApp>) -> egui_kittest::Node<'h> {
        h.get_all_by_role_and_label(egui::Role::Button, "Log in")
            .find(|b| !is_disabled(b))
            .unwrap()
    }

    fn log_in_with(h: &mut Harness<'static, OperatorApp>, user: &str, password: &str) {
        // Draw what the state says now before looking for widgets.
        steps(h, 2);
        if !h.state().login.is_open() {
            log_in_button(h).click();
            steps(h, 6);
        }
        let name = h.get_by_label("Name");
        name.focus();
        name.type_text(user);
        h.step();
        let field = h.get_by_label("Password");
        field.focus();
        field.type_text(password);
        h.step();
        log_in_button(h).click();
        settle(h, |a| !a.login.is_checking());
        h.step();
    }

    #[test]
    fn logging_in_is_a_name_and_a_password_and_the_name_sets_the_level() {
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.log_out();
        a.users
            .set_password(vc_api::Level::Service, "service-pass")
            .unwrap();
        let mut h = harness(a);
        settle(&mut h, all_closed);

        log_in_with(&mut h, "service", "wrong-password");
        h.get_by_label("wrong name or password");
        assert!(!h.state().session.is_logged_in());

        // A level with no password yet gets the same answer.
        h.state_mut().login.close();
        log_in_with(&mut h, "admin", "service-pass");
        h.get_by_label("wrong name or password");

        h.state_mut().login.close();
        log_in_with(&mut h, "service", "service-pass");
        h.get_by_label("Logged in: Service");
        assert_eq!(h.state().session, Session::login(vc_api::Level::Service));

        button(&h, "Log out").click();
        steps(&mut h, 2);
        h.get_by_label("Viewer");
    }

    #[test]
    fn each_level_has_its_own_idle_logout() {
        let a = demo_app(vc_config::DEMO_DEVICES);
        a.users
            .set_idle_logout(vc_api::Level::Service, IdleLogout::Never)
            .unwrap();
        a.users
            .set_idle_logout(vc_api::Level::Operator, IdleLogout::Minutes(2))
            .unwrap();
        let mut h = harness(a);
        settle(&mut h, all_closed);

        // Service never logs out, however long it sits.
        h.state_mut().log_in(Session::login(vc_api::Level::Service));
        h.state_mut().last_input = -1.0e9;
        steps(&mut h, 3);
        assert!(h.state().session.is_logged_in());

        // Operator goes after its two minutes, not before.
        h.state_mut()
            .log_in(Session::login(vc_api::Level::Operator));
        let now = h.state().last_input;
        h.state_mut().last_input = -100.0;
        steps(&mut h, 3);
        assert!(h.state().session.is_logged_in(), "under two minutes");
        h.state_mut().last_input = now.min(0.0) - 121.0;
        steps(&mut h, 3);
        assert!(!h.state().session.is_logged_in());

        // A level with nothing set uses the default.
        h.state_mut()
            .log_in(Session::login(vc_api::Level::Engineer));
        let default = h.state().gateway.policy().idle_logout();
        assert_eq!(h.state().idle_limit, Some(default));
    }

    #[test]
    fn admin_sets_a_levels_idle_logout_in_settings() {
        let mut h = demo_as(Session::login(vc_api::Level::Admin), "dark");
        open_settings_at(&mut h, SettingsCategory::Login);
        h.get_by_label("Admin logs out after 15 minutes without input.");
        // The form starts on Operator; choose Admin itself.
        h.get_by_label("Admin (no password yet)").click();
        steps(&mut h, 3);
        h.get_by_label("Idle logout for Admin");
        h.get_by_label("Log out when idle").click();
        steps(&mut h, 2);
        button(&h, "Save idle logout").click();
        steps(&mut h, 3);
        h.get_by_label("Admin now stays logged in when idle.");
        h.get_by_label("Admin stays logged in when idle.");
        assert_eq!(
            h.state().users.idle_logout(vc_api::Level::Admin),
            Ok(Some(IdleLogout::Never))
        );
        assert_eq!(h.state().idle_limit, None, "it applies at once");
        h.state_mut().last_input = -1.0e9;
        steps(&mut h, 3);
        assert!(h.state().session.is_logged_in());

        // Back on, the minutes it had are kept.
        h.get_by_label("Log out when idle").click();
        steps(&mut h, 2);
        h.state_mut().last_input = 0.0;
        button(&h, "Save idle logout").click();
        steps(&mut h, 3);
        h.get_by_label("Admin now logs out after 15 idle minutes.");
        assert_eq!(
            h.state().users.idle_logout(vc_api::Level::Admin),
            Ok(Some(IdleLogout::Minutes(15)))
        );
    }

    #[test]
    fn sessions_are_logged_and_a_log_that_cannot_write_says_so() {
        use vc_gateway::log::Body;
        let root = std::env::temp_dir().join(format!("vc-operator-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let blocked = root.join("log");
        std::fs::write(&blocked, "not a directory").unwrap();

        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.gateway
            .set_log(vc_gateway::CommandLog::start(&blocked).unwrap());
        a.log_out();
        a.users
            .set_password(vc_api::Level::Service, "service-pass")
            .unwrap();
        let mut h = harness(a);
        settle(&mut h, |a| a.gateway.log_problem().is_some());
        steps(&mut h, 2);
        h.get_by_label_contains("Command log not writing");

        log_in_with(&mut h, "service", "wrong-password");
        h.state_mut().login.close();
        log_in_with(&mut h, "service", "service-pass");
        h.state_mut().last_input = -1.0e9;
        steps(&mut h, 3);
        let events: Vec<(String, &str)> = h
            .state()
            .gateway
            .entries()
            .iter()
            .filter_map(|e| match &e.body {
                Body::Session { user, event, .. } => Some((user.clone(), event.text())),
                _ => None,
            })
            .collect();
        assert_eq!(
            events,
            [
                ("admin".to_owned(), "logout"),
                ("service".to_owned(), "login failed"),
                ("service".to_owned(), "login"),
                ("service".to_owned(), "auto-logout"),
            ]
        );

        // All off still goes out and is recorded.
        button(&h, "All off").click();
        settle(&mut h, |a| {
            matches!(
                a.gateway.records().back().map(|r| r.result),
                Some(vc_gateway::RecordResult::Done(_))
            )
        });
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_commands_subtab_shows_each_command_and_session_newest_first() {
        for theme in ["dark", "light"] {
            let mut a = demo_app(vc_config::DEMO_DEVICES);
            a.select_theme(theme);
            a.log_out();
            let mut h = harness(a);
            settle(&mut h, all_closed);
            // A denied Open as Viewer, then as Service an applied one.
            h.get_by_label("chamber.v_rough Closed").click();
            steps(&mut h, 2);
            let open = |h: &mut Harness<'static, OperatorApp>| {
                let device = h.state().manual.selected().unwrap();
                let tab = Some(Tab::Manual.access());
                let session = h.state().session.clone();
                let command = Command::Device {
                    device,
                    command: DeviceCommand::Open,
                };
                let _ = h.state_mut().gateway.submit(&session, tab, command);
            };
            open(&mut h);
            h.state_mut().log_in(Session::login(vc_api::Level::Service));
            open(&mut h);
            settle(&mut h, |a| valve(a) == Some(ValveState::Opening));

            button(&h, "Datalog").click();
            steps(&mut h, 3);
            button(&h, "Commands");
            for header in [
                "Time", "User", "Level", "Source", "Target", "Command", "Value", "Result",
            ] {
                h.get_by_label(header);
            }
            h.get_by_label_contains("service valve.open chamber.v_rough applied");
            h.get_by_label_contains("- valve.open chamber.v_rough denied: needs service");
            h.get_by_label_contains("service login");
            h.get_by_label_contains("admin logout");

            // Newest first.
            let labels: Vec<String> = h.state().datalog.rows().iter().map(|r| r.label()).collect();
            let applied = labels.iter().position(|l| l.ends_with("applied")).unwrap();
            let denied = labels
                .iter()
                .position(|l| l.ends_with("needs service"))
                .unwrap();
            assert!(applied < denied, "{labels:?}");

            // Only what was not applied, and no sessions.
            h.state_mut().datalog.filters.result = crate::datalog::ResultFilter::NotApplied;
            steps(&mut h, 2);
            assert!(
                h.query_by_label_contains("chamber.v_rough applied")
                    .is_none()
            );
            h.get_by_label_contains("- valve.open chamber.v_rough denied: needs service");
            assert!(h.query_by_label_contains("service login").is_none());

            // One device, by its system.
            h.state_mut().datalog.filters = crate::datalog::Filters {
                target: Some("gasbox".into()),
                ..Default::default()
            };
            steps(&mut h, 2);
            h.get_by_label("No entries.");
        }
    }

    #[test]
    fn datalog_rows_move_with_the_scroll_and_nothing_else() {
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        // Enough rows for several screens; each label is its own.
        for n in 0..300 {
            a.gateway.session_event(
                &format!("u{n}"),
                vc_api::Level::Service,
                vc_gateway::SessionEvent::Login,
                None,
            );
        }
        let mut h = harness(a);
        settle(&mut h, all_closed);
        button(&h, "Datalog").click();
        steps(&mut h, 3);
        let over_table = button(&h, "Commands").rect().center() + egui::Vec2::Y * 200.0;
        let wheel = |h: &mut Harness<'static, OperatorApp>, points: f32| {
            h.hover_at(over_table);
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::Vec2::Y * -points,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            });
            steps(h, 10);
        };
        // Newest first, so u280 is twentieth from the top.
        let top =
            |h: &Harness<'static, OperatorApp>| h.get_by_label_contains(" u280 login").rect().top();
        let mut last = top(&h);
        let mut moved = Vec::new();
        for _ in 0..12 {
            wheel(&mut h, 5.0);
            let now = top(&h);
            moved.push(last - now);
            last = now;
        }
        // Each step moves the row up by the same amount; a row block
        // re-anchored at the wrong pitch would jump instead.
        let first = moved[0];
        assert!(first > 0.0, "it scrolled: {moved:?}");
        assert!(
            moved.iter().all(|m| (m - first).abs() < 0.5),
            "rows jumped while scrolling: {moved:?}"
        );
    }

    #[test]
    fn an_earlier_day_is_read_from_its_file() {
        let dir = std::env::temp_dir().join(format!("vc-operator-datalog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();
        std::fs::write(
            vc_gateway::log::day_file(&dir, day),
            concat!(
                r#"{"kind":"command","time":"2026-11-20T09:15:02.000-05:00","user":"engineer","level":"engineer","source":"vc-bench","target":"do.ch2","command":"io.set_digital","value":1.0,"result":"applied","cycle":5}"#,
                "\n",
                "not json at all\n",
                r#"{"kind":"shutdown","time":"2026-11-20T17:00:00.000-05:00","source":"vc-bench"}"#,
                "\n",
            ),
        )
        .unwrap();
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.gateway
            .set_log(vc_gateway::CommandLog::start(&dir).unwrap());
        let mut h = harness(a);
        settle(&mut h, all_closed);
        button(&h, "Datalog").click();
        steps(&mut h, 3);
        h.state_mut().datalog.filters.day = Some(day);
        settle(&mut h, |a| a.datalog.rows().len() == 2);
        steps(&mut h, 2);
        h.get_by_label("09:15:02 engineer io.set_digital do.ch2 applied");
        h.get_by_label_contains("17:00:00 - shutdown");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A runs directory with an index of today's runs written by hand: 12
    /// of descum (the newest on a changed file), one of oxide with a
    /// retry that ended aborted, and one cut short.
    fn runs_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vc-operator-runs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let today = chrono::Local::now().date_naive();
        let month = dir
            .join("chamber")
            .join(today.format("%Y").to_string())
            .join(today.format("%m").to_string());
        std::fs::create_dir_all(&month).unwrap();
        let mut index = String::new();
        let mut run = |n: u32, recipe: &str, hash: &str, end: Option<(&str, u32)>| {
            let started = format!("{today}T08:{n:02}:00.000-05:00");
            let id = format!("{}-08{n:02}00-chamber-process", today.format("%Y%m%d"));
            index.push_str(
                &serde_json::json!({
                    "line": "start", "run": id, "system": "chamber", "behavior": "process",
                    "behavior_title": "Run process",
                    "started": {"local": started, "cycle": 1}, "user": "operator",
                    "recipe": {"name": recipe, "hash": hash}, "format": 1,
                })
                .to_string(),
            );
            index.push('\n');
            if let Some((outcome, retries)) = end {
                index.push_str(
                    &serde_json::json!({
                        "line": "end", "run": id, "ended": started, "outcome": outcome,
                        "retries": retries, "rows": 650, "lost_rows": 0, "duration_ms": 65_000,
                    })
                    .to_string(),
                );
                index.push('\n');
            }
        };
        for n in 0..12 {
            let hash = if n == 11 { "new" } else { "old" };
            run(n, "descum", hash, Some(("succeeded", 0)));
        }
        run(20, "oxide", "x", Some(("aborted", 1)));
        run(30, "oxide", "x", None);
        std::fs::write(month.join("index.jsonl"), index).unwrap();
        dir
    }

    /// The label of the run of today at 08:`n`.
    fn run_box(n: u32, recipe: &str) -> String {
        let today = chrono::Local::now().date_naive();
        format!("{today} 08:{n:02}:00 Run process · {recipe}")
    }

    fn open_process_data(dir: &Path) -> Harness<'static, OperatorApp> {
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.gateway
            .set_recorder(vc_gateway::Recorder::start(dir).unwrap());
        let mut h = harness(a);
        settle(&mut h, all_closed);
        button(&h, "Datalog").click();
        steps(&mut h, 2);
        button(&h, "Process data").click();
        settle(&mut h, |a| a.datalog.process.runs().len() == 14);
        h
    }

    #[test]
    fn process_data_lists_the_runs_with_their_filters() {
        let dir = runs_dir("list");
        let mut h = open_process_data(&dir);
        for label in ["System", "Dates", "From", "To", "Find", "Text to find"] {
            h.get_by_label(label);
        }
        // A filter and a column each (and Recipe a tab).
        for label in ["Behavior", "Recipe", "Ended"] {
            assert!(h.query_all_by_label(label).count() >= 2, "{label}");
        }
        h.get_by_label("With retries");
        button(&h, "Refresh");
        for header in ["Started", "Duration", "Retries"] {
            h.get_by_label(header);
        }
        h.get_by_label("14 of 14 runs · 0 of 12 selected");
        h.get_by_role_and_label(egui::Role::CheckBox, &run_box(0, "descum"));
        // Older runs of a recipe whose file changed since are marked; the
        // newest is not.
        assert_eq!(h.query_all_by_label("descum (changed since)").count(), 11);
        h.get_by_label("Aborted");
        h.get_by_label("Cut short");

        // Each filter: a recipe, how it ended, with retries, text.
        fn p<'a>(
            h: &'a mut Harness<'static, OperatorApp>,
        ) -> &'a mut crate::process_data::ProcessData {
            &mut h.state_mut().datalog.process
        }
        p(&mut h).filter.recipe = Some("oxide".into());
        steps(&mut h, 2);
        h.get_by_label("2 of 14 runs · 0 of 12 selected");
        assert!(h.query_by_label(&run_box(0, "descum")).is_none());
        p(&mut h).filter.ended = Some(vc_api::process_data::RunEnd::CutShort);
        steps(&mut h, 2);
        h.get_by_role_and_label(egui::Role::CheckBox, &run_box(30, "oxide"));
        assert!(h.query_by_label(&run_box(20, "oxide")).is_none());
        p(&mut h).filter = vc_api::process_data::RunFilter {
            with_retries: true,
            ..Default::default()
        };
        steps(&mut h, 2);
        h.get_by_label("1 of 14 runs · 0 of 12 selected");
        // These runs have no results: none is out of limit.
        h.get_by_role_and_label(egui::Role::CheckBox, "Out of limit");
        p(&mut h).filter = vc_api::process_data::RunFilter {
            out_of_limit: true,
            ..Default::default()
        };
        steps(&mut h, 2);
        h.get_by_label("0 of 14 runs · 0 of 12 selected");
        p(&mut h).filter = vc_api::process_data::RunFilter {
            text: "OXI".into(),
            ..Default::default()
        };
        steps(&mut h, 2);
        h.get_by_label("2 of 14 runs · 0 of 12 selected");

        // Dates with nothing in them; then a date that is not one.
        p(&mut h).filter = Default::default();
        p(&mut h).from = "2001-01-01".into();
        p(&mut h).to = "2001-01-31".into();
        settle(&mut h, |a| a.datalog.process.runs().is_empty());
        h.get_by_label("No runs.");
        p(&mut h).to = "January".into();
        steps(&mut h, 2);
        h.get_by_label("To: write a date as YYYY-MM-DD");
        drop(h);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn process_data_selects_up_to_twelve_runs() {
        let dir = runs_dir("select");
        let mut h = open_process_data(&dir);
        h.get_by_label("Select runs in the list to chart them.");
        for n in 0..12 {
            h.get_by_role_and_label(egui::Role::CheckBox, &run_box(n, "descum"))
                .click();
            steps(&mut h, 2);
        }
        h.get_by_label("14 of 14 runs · 12 of 12 selected");
        h.get_by_label("Selected runs");
        // A thirteenth is refused, with the reason, and nothing dropped.
        h.get_by_role_and_label(egui::Role::CheckBox, &run_box(20, "oxide"))
            .click();
        steps(&mut h, 2);
        h.get_by_label(crate::process_data::LIMIT_REASON);
        assert_eq!(h.state().datalog.process.selected().len(), 12);
        assert!(!h.state().datalog.process.is_selected(&format!(
            "{}-082000-chamber-process",
            chrono::Local::now().date_naive().format("%Y%m%d")
        )));
        // Clearing one makes room.
        button(&h, &format!("Clear {}", run_box(0, "descum"))).click();
        steps(&mut h, 2);
        assert!(
            h.query_by_label(crate::process_data::LIMIT_REASON)
                .is_none()
        );
        h.get_by_role_and_label(egui::Role::CheckBox, &run_box(20, "oxide"))
            .click();
        steps(&mut h, 2);
        h.get_by_label("14 of 14 runs · 12 of 12 selected");
        h.get_by_label_contains("chamber · Aborted · 1:05 · 1 retry · 650 rows · by operator");
        // A selected run stays selected when a filter hides it.
        h.state_mut().datalog.process.filter.recipe = Some("descum".into());
        steps(&mut h, 2);
        h.get_by_label("12 of 14 runs · 12 of 12 selected");
        h.get_by_label_contains("Aborted · 1:05");
        button(&h, "Clear all").click();
        steps(&mut h, 2);
        h.get_by_label("12 of 14 runs · 0 of 12 selected");
        drop(h);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A runs directory with one descum run of today, written with the
    /// run file's own functions: 30 s at 100 ms, Purge then Descum, Held
    /// from 15 s to 17 s, then a retry; the gauge with no value for a
    /// second; and rows lost from 25 s to 26 s.
    /// Whether `text` was painted in the last frame where it can be seen:
    /// within its clip.
    fn painted(h: &Harness<'_, OperatorApp>, text: &str) -> bool {
        h.output().shapes.iter().any(|c| match &c.shape {
            egui::Shape::Text(t) => {
                t.galley.text() == text && c.clip_rect.contains_rect(t.visual_bounding_rect())
            }
            _ => false,
        })
    }

    fn descum_dir(name: &str) -> (PathBuf, String) {
        descum_runs(name, &[(9, 10_000, 300.0, true)])
    }

    /// A folder of descum runs, each `(hour, purge ms, RF W, rows lost)`:
    /// the purge to the purge's end, then the descum to 30 s; Held from 15
    /// to 17 s then a retry; the gauge without a value from 5 to 6 s; if
    /// rows are lost, from 25 to 26 s. Returns the folder and the first
    /// run's id.
    fn descum_runs(name: &str, runs: &[(u32, u32, f32, bool)]) -> (PathBuf, String) {
        use vc_api::process_data::{NO_STEP, Row, RowStatus};
        use vc_gateway::run_file::{self, Column, Footer, Header, Started};
        let dir =
            std::env::temp_dir().join(format!("vc-operator-descum-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let today = chrono::Local::now().date_naive();
        let month = dir
            .join("chamber")
            .join(today.format("%Y").to_string())
            .join(today.format("%m").to_string());
        std::fs::create_dir_all(&month).unwrap();
        let column = |device: &str, reading: &str, title: &str, unit: &str| Column {
            name: format!("{device}.{reading}"),
            title: title.into(),
            unit: Some(unit.into()),
            device: device.into(),
            reading: reading.into(),
        };
        let mut index = String::new();
        let mut first = None;
        for (hour, purge, power, loses) in runs.iter().copied() {
            let id = format!("{}-{hour:02}0000-chamber-process", today.format("%Y%m%d"));
            first.get_or_insert_with(|| id.clone());
            let header = Header {
                run: id.clone(),
                system: "chamber".into(),
                behavior: "process".into(),
                behavior_title: Some("Run process".into()),
                started: Started {
                    local: format!("{today}T{hour:02}:00:00.000-05:00"),
                    cycle: 1,
                },
                user: Some("operator".into()),
                level: Some("operator".into()),
                tool_run: None,
                recipe: Some(run_file::RecipeHeader {
                    name: "descum".into(),
                    hash: "h".into(),
                    values: serde_json::json!({"run": {}, "steps": [
                    {"name": "Purge", "time": purge / 1000},
                    {"name": "Descum", "power": power}]}),
                    asked: serde_json::json!([]),
                }),
                steps: vec!["Purge".into(), "Descum".into()],
                settings: Vec::new(),
                windows: Vec::new(),
                results: Vec::new(),
                period_ms: 100,
                held_period_ms: 1000,
                cycle_ms: 10,
                columns: vec![
                    column("mfc_o2", "setpoint", "O2 setpoint", "sccm"),
                    column("mfc_o2", "flow", "O2 flow", "sccm"),
                    column("g_chamber", "pressure", "Chamber pressure", "mTorr"),
                    column("rf", "forward", "RF forward", "W"),
                ],
                encoding: "raw".into(),
                row_bytes: run_file::row_bytes(4),
                version: "test".into(),
            };
            let mut bytes = run_file::header_bytes(&header);
            let mut rows = 0;
            let mut t = 0;
            while t <= 30_000 {
                let held = (15_000..17_000).contains(&t);
                let lost = loses && (25_000..26_000).contains(&t);
                let step = match t {
                    0 => NO_STEP,
                    t if t < purge => 0,
                    t if t < 30_000 => 1,
                    _ => NO_STEP,
                };
                if !lost {
                    let mut row = Row::new(0, vc_api::behavior::BehaviorId(0), 1);
                    row.t_ms = t;
                    row.counted_ms = t;
                    row.step = step;
                    row.status = if held {
                        RowStatus::Held
                    } else {
                        RowStatus::Running
                    };
                    row.retries = u8::from(t >= 17_000);
                    let s = f64::from(t) / 1000.0;
                    let pressure = (!(5_000..6_000).contains(&t))
                        .then(|| (760_000.0 * (-s).exp() + 20.0) as f32);
                    let flow = (50.0 * (1.0 - (-s).exp())) as f32;
                    let rf = if step == 1 { power } else { 0.0 };
                    for v in [Some(50.0), Some(flow), pressure, Some(rf)] {
                        row.push(v);
                    }
                    run_file::push_row(&mut bytes, &row);
                    rows += 1;
                }
                t += if held { 1000 } else { 100 };
            }
            let footer = Footer {
                ended: format!("{today}T{hour:02}:00:30.000-05:00"),
                outcome: "succeeded".into(),
                cause: None,
                retries: 1,
                rows,
                lost_rows: if loses { 10 } else { 0 },
                duration_ms: 30_000,
                steps: Vec::new(),
                results: Vec::new(),
            };
            bytes.extend(run_file::footer_bytes(&footer));
            std::fs::write(month.join(format!("{id}.vcrun")), bytes).unwrap();
            index += &format!(
                "{}\n{}\n",
                run_file::index_start(&header),
                run_file::index_end(&footer, &id)
            );
        }
        std::fs::write(month.join(run_file::INDEX), index).unwrap();
        (dir, first.unwrap())
    }

    /// A folder with one flow check of today at 11:00 (Goal 13): a leak-up
    /// before its one step, a fill in it at 107 % of the 100 sccm it
    /// expects, and the results the recorder calculates from them.
    fn check_dir(name: &str) -> (PathBuf, String) {
        let (dir, ids) = check_runs(name, &[(0, 1.073, "succeeded")]);
        (dir, ids[0].clone())
    }

    /// A folder of flow checks, each `(days ago, flow over expected,
    /// outcome)`, at 11:00: as [`check_dir`]'s.
    fn check_runs(name: &str, runs: &[(u64, f64, &str)]) -> (PathBuf, Vec<String>) {
        use vc_api::process_data::{NO_STEP, Row, RowStatus, with_window};
        use vc_gateway::run_file::{
            self, Column, Footer, Header, ResultHeader, SettingHeader, SpecNumber, Started,
        };
        let dir =
            std::env::temp_dir().join(format!("vc-operator-check-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut ids = Vec::new();
        for (ago, factor, outcome) in runs.iter().copied() {
            let today = chrono::Local::now()
                .date_naive()
                .checked_sub_days(chrono::Days::new(ago))
                .unwrap();
            let month = dir
                .join("chamber")
                .join(today.format("%Y").to_string())
                .join(today.format("%m").to_string());
            std::fs::create_dir_all(&month).unwrap();
            let id = format!("{}-110000-chamber-flow_check_ar", today.format("%Y%m%d"));
            ids.push(id.clone());
            let result = |name: &str, kind: &str, title: &str, window: u8| ResultHeader {
                name: name.into(),
                title: Some(title.into()),
                kind: kind.into(),
                variable: "g_baratron.pressure".into(),
                column: 0,
                window: ["", "leak", "fill"][usize::from(window)].into(),
                window_number: window,
                per_step: window == 2,
                unit: if kind == "flow" { "sccm" } else { "mTorr/min" }.into(),
                min: None,
                max: (kind == "rate").then_some(SpecNumber::Number(10.0)),
                subtract: (kind == "flow").then(|| "leak_rate".into()),
                volume: (kind == "flow").then_some(SpecNumber::Number(20.0)),
                temperature: (kind == "flow").then_some(SpecNumber::Number(20.0)),
                reference_c: (kind == "flow").then_some(0.0),
                expected: (kind == "flow").then_some(SpecNumber::Number(100.0)),
                tolerance_pct: (kind == "flow").then_some(SpecNumber::Number(2.0)),
            };
            let header = Header {
                run: id.clone(),
                system: "chamber".into(),
                behavior: "flow_check_ar".into(),
                behavior_title: Some("Argon flow check".into()),
                started: Started {
                    local: format!("{today}T11:00:00.000-05:00"),
                    cycle: 1,
                },
                user: Some("engineer".into()),
                level: Some("engineer".into()),
                tool_run: None,
                recipe: None,
                steps: vec!["100 sccm".into()],
                settings: vec![SettingHeader {
                    name: "volume".into(),
                    title: Some("Chamber volume".into()),
                    value: 20.0,
                    unit: Some("l".into()),
                    default: true,
                }],
                windows: vec!["leak".into(), "fill".into()],
                results: vec![
                    result("leak_rate", "rate", "Leak-up rate", 1),
                    result("flow", "flow", "Flow", 2),
                ],
                period_ms: 100,
                held_period_ms: 1000,
                cycle_ms: 10,
                columns: vec![Column {
                    name: "g_baratron.pressure".into(),
                    title: "Manometer pressure".into(),
                    unit: Some("Torr".into()),
                    device: "g_baratron".into(),
                    reading: "pressure".into(),
                }],
                encoding: "raw".into(),
                row_bytes: run_file::row_bytes(1),
                version: "test".into(),
            };
            // 7.5 mTorr/min in the leak-up; 107.3 sccm's rise in the fill.
            let leak = 7.5e-3 / 60.0;
            let fill = 100.0 * 760.0 / 60_000.0 * (293.15 / 273.15) / 20.0 * factor + leak;
            let mut bytes = run_file::header_bytes(&header);
            let mut stored = Vec::new();
            for i in 0..150u32 {
                let t = i * 100;
                let s = f64::from(t) / 1000.0;
                let (step, window, p) = match t {
                    t if t < 1000 => (NO_STEP, 0, 1e-5),
                    t if t < 7000 => (NO_STEP, 1, 1e-5 + leak * (s - 1.0)),
                    t if t < 8000 => (0, 0, 1e-3),
                    t if t < 14_000 => (0, 2, 1e-3 + fill * (s - 8.0)),
                    _ => (NO_STEP, 0, 0.5),
                };
                let mut row = Row::new(0, vc_api::behavior::BehaviorId(0), 1);
                row.t_ms = t;
                row.counted_ms = t;
                row.step = step;
                row.status = RowStatus::Running;
                row.flags = with_window(0, window);
                row.push(Some(p as f32));
                run_file::push_row(&mut bytes, &row);
                stored.push(row);
            }
            let rows = run_file::decode_rows(
                &bytes[run_file::header_bytes(&header).len()..],
                header.row_bytes,
            );
            let footer = Footer {
                ended: format!("{today}T11:00:15.000-05:00"),
                outcome: outcome.into(),
                cause: None,
                retries: 0,
                rows: stored.len() as u64,
                lost_rows: 0,
                duration_ms: 14_900,
                steps: Vec::new(),
                results: vc_gateway::results::calculate(&header, &rows, outcome, 0),
            };
            bytes.extend(run_file::footer_bytes(&footer));
            std::fs::write(month.join(format!("{id}.vcrun")), bytes).unwrap();
            let mut index =
                std::fs::read_to_string(month.join(run_file::INDEX)).unwrap_or_default();
            index.push_str(&format!(
                "{}\n{}\n",
                run_file::index_start(&header),
                run_file::index_end(&footer, &id)
            ));
            std::fs::write(month.join(run_file::INDEX), index).unwrap();
        }
        (dir, ids)
    }

    #[test]
    fn the_results_subtab_draws_a_result_by_date_and_opens_a_run() {
        // Two days ago in limit, yesterday 7 % over, today failed.
        let (dir, ids) = check_runs(
            "trend",
            &[
                (2, 1.0, "succeeded"),
                (1, 1.073, "succeeded"),
                (0, 1.0, "failed"),
            ],
        );
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.gateway
            .set_recorder(vc_gateway::Recorder::start(&dir).unwrap());
        a.log_in(Session::login(vc_api::Level::Operator));
        let mut h = harness(a);
        settle(&mut h, all_closed);
        button(&h, "Datalog").click();
        steps(&mut h, 2);
        button(&h, "Results").click();
        steps(&mut h, 3);
        // The demo's checks are the choices; the argon check's flow.
        {
            let r = &mut h.state_mut().datalog.results;
            r.behavior = Some("flow_check_ar".into());
            r.result = Some("flow".into());
        }
        settle(&mut h, |a| a.datalog.results.trend().points.len() == 3);
        steps(&mut h, 3);
        let trend = h.state().datalog.results.trend();
        assert_eq!(trend.series, ["100 sccm"]);
        h.get_by_label("Chart of sccm by date");
        // The table, newest first: the failed run, then 7 % over.
        for title in [
            "Date", "Recipe", "Step", "Series", "Value", "Expected", "Error", "Verdict",
        ] {
            h.get_by_role_and_label(egui::Role::Label, title);
        }
        h.get_by_label("No value: the run ended failed");
        h.get_by_label("out of limit");
        h.get_by_label("in limit");
        h.get_by_label_contains("+7.3");

        // The error instead of the value.
        h.state_mut().datalog.results.show = crate::trend::Show::Error;
        steps(&mut h, 3);
        h.get_by_label("Chart of error, % by date");
        // With a run that has no value, the axis stays where it is.
        let low = |h: &Harness<'static, OperatorApp>| {
            egui_plot::PlotMemory::load(&h.ctx, crate::results_tab::chart_id())
                .map(|m| m.bounds().min()[1])
                .unwrap()
        };
        steps(&mut h, 5);
        let before = low(&h);
        steps(&mut h, 30);
        assert_eq!(low(&h), before, "the Y axis does not run away");

        // The table dragged up as far as it goes: the chart keeps its
        // least height above the table's edge, its dates clear of it.
        let date = h.get_by_role_and_label(egui::Role::Label, "Date").rect();
        let x = date.left() + 40.0;
        let mut moved = false;
        for dy in [2.0, 4.0, 6.0, 8.0, 10.0, 12.0] {
            let from = egui::pos2(x, date.top() - dy);
            h.event(egui::Event::PointerMoved(from));
            h.step();
            h.event(egui::Event::PointerButton {
                pos: from,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
            for y in [600.0, 300.0, 50.0, 0.0] {
                h.event(egui::Event::PointerMoved(egui::pos2(x, y)));
                h.step();
            }
            h.event(egui::Event::PointerButton {
                pos: egui::pos2(x, 0.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            steps(&mut h, 4);
            let now = h.get_by_role_and_label(egui::Role::Label, "Date").rect();
            if now.top() < date.top() - 50.0 {
                moved = true;
                break;
            }
        }
        assert!(moved, "the table's edge can be dragged");
        let chart = h.get_by_label("Chart of error, % by date").rect();
        let table = h.get_by_role_and_label(egui::Role::Label, "Date").rect();
        let theme = h.state().themes.theme().clone();
        // Its plotting area, the dates under it, and the table under them.
        assert!(
            chart.height() >= theme.size.chart_pane * 0.75,
            "the chart keeps its height: {chart:?}"
        );
        assert!(
            table.top() - chart.bottom() >= theme.font.body * 1.5,
            "the dates are clear of the table: {chart:?} {table:?}"
        );

        // A row chosen, then opened in Process data.
        assert!(is_disabled(&button(&h, "Open run")));
        let yesterday = chrono::Local::now()
            .date_naive()
            .checked_sub_days(chrono::Days::new(1))
            .unwrap();
        h.get_by_label(&format!("{yesterday} 11:00:00")).click();
        steps(&mut h, 3);
        assert_eq!(
            h.state().datalog.results.selected,
            Some((ids[1].clone(), Some(0)))
        );
        button(&h, "Open run").click();
        steps(&mut h, 3);
        assert_eq!(
            h.state().datalog.subtab,
            crate::datalog::Subtab::ProcessData
        );
        assert!(h.state().datalog.process.is_selected(&ids[1]));

        // Export the table, logged as run_data.export.
        let out = dir.join("exported");
        let text = crate::trend::csv(&trend, &|p| format!("{:?}", p.step));
        h.state_mut().export_results("table.csv", &text, &out);
        assert_eq!(
            std::fs::read_to_string(out.join("table.csv")).unwrap(),
            text
        );
        let logged = h.state().gateway.entries().iter().any(|e| {
            let line: serde_json::Value = serde_json::from_str(&e.to_json()).unwrap();
            line["command"] == "run_data.export" && line["target"] == "table.csv"
        });
        assert!(logged);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_checks_results_are_in_the_list_under_the_chart_and_its_windows_shaded() {
        let (dir, _) = check_dir("results");
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.gateway
            .set_recorder(vc_gateway::Recorder::start(&dir).unwrap());
        let mut h = harness(a);
        settle(&mut h, all_closed);
        button(&h, "Datalog").click();
        steps(&mut h, 2);
        button(&h, "Process data").click();
        settle(&mut h, |a| a.datalog.process.runs().len() == 1);
        // In the list: two results, one out of limit.
        h.get_by_role_and_label(egui::Role::Label, "Results");
        h.get_by_label("2 · out of limit");
        let today = chrono::Local::now().date_naive();
        h.get_by_role_and_label(
            egui::Role::CheckBox,
            &format!("{today} 11:00:00 Argon flow check"),
        )
        .click();
        settle(&mut h, |a| a.datalog.process.chart_data().is_some());
        steps(&mut h, 4);
        let data = h.state().datalog.process.chart_data().unwrap().clone();
        assert_eq!(
            data.windows,
            [
                (1.0, 7.0, "leak".to_owned()),
                (8.0, 14.0, "fill".to_owned())
            ]
        );
        // The windows are named over the chart.
        for name in ["leak", "fill"] {
            assert!(painted(&h, name), "{name} is not seen");
        }
        // Under the chart: each result, its verdict, what went into it.
        for title in [
            "Result", "Step", "Value", "Expected", "Error", "Limit", "Verdict",
        ] {
            h.get_by_label(title);
        }
        h.get_by_label("Leak-up rate");
        h.get_by_label("7.5 mTorr/min");
        h.get_by_label("≤ 10 mTorr/min");
        h.get_by_label("in limit");
        h.get_by_label("Flow");
        h.get_by_label("Step 1 · 100 sccm");
        h.get_by_label("100 sccm");
        h.get_by_label("± 2 %");
        h.get_by_label("out of limit");
        h.get_by_label_contains("slope 1.25e-4 Torr/s over 60 rows");
        h.get_by_label_contains("volume 20 l · gas at 20 °C, sccm at 0 °C · less leak_rate");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn process_data_charts_a_run_with_a_pane_per_unit() {
        let (dir, _) = descum_dir("chart");
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.gateway
            .set_recorder(vc_gateway::Recorder::start(&dir).unwrap());
        let mut h = harness(a);
        settle(&mut h, all_closed);
        button(&h, "Datalog").click();
        steps(&mut h, 2);
        button(&h, "Process data").click();
        settle(&mut h, |a| a.datalog.process.runs().len() == 1);
        let today = chrono::Local::now().date_naive();
        h.get_by_role_and_label(
            egui::Role::CheckBox,
            &format!("{today} 09:00:00 Run process · descum"),
        )
        .click();
        settle(&mut h, |a| a.datalog.process.chart_data().is_some());
        let data = h.state().datalog.process.chart_data().unwrap().clone();
        assert_eq!(data.held, [(15.0, 17.0)]);
        assert_eq!(data.retries, [(17.0, 1)]);
        assert_eq!(data.gaps, 1);

        // A pane per unit, the setpoint and the flow in one.
        h.get_by_label("Chart of sccm: O2 setpoint, O2 flow");
        h.get_by_label("Chart of mTorr: Chamber pressure");
        h.get_by_label("Chart of W: RF forward");
        h.get_by_label("Rows are missing where a line breaks.");
        // The step names at the top of the first pane do not push its
        // automatic Y axis up frame after frame.
        let top = |h: &Harness<'_, OperatorApp>| {
            egui_plot::PlotMemory::load(&h.ctx, crate::chart_view::pane_id(&Some("sccm".into())))
                .map(|m| m.bounds().max()[1])
                .unwrap()
        };
        let before = top(&h);
        steps(&mut h, 30);
        assert_eq!(top(&h), before);
        // The names above the chart can be seen.
        for name in ["Descum", "Held", "Retry 1"] {
            assert!(painted(&h, name), "{name} is not seen");
        }
        // The tray: a box per entry under its device, the axes.
        for device in ["mfc_o2", "g_chamber", "rf"] {
            h.get_by_label(device);
        }
        for name in [
            "Time minimum",
            "Time maximum",
            "sccm minimum",
            "mTorr logarithmic",
        ] {
            h.get_by_label(name);
        }
        assert!(h.state().datalog.process.view.panes[&Some("mTorr".into())].log);
        assert!(!h.state().datalog.process.view.panes[&Some("sccm".into())].log);

        // Hiding both sccm entries leaves no sccm pane, and no sccm axis.
        h.get_by_label("O2 setpoint").click();
        steps(&mut h, 2);
        h.get_by_label("Chart of sccm: O2 flow");
        h.get_by_label("O2 flow").click();
        steps(&mut h, 2);
        assert!(h.query_by_label_contains("Chart of sccm").is_none());
        assert!(h.query_by_label("sccm minimum").is_none());
        h.get_by_label("O2 flow").click();
        steps(&mut h, 2);

        // Under the pointer, the tray reads each shown line's value.
        let pane = h.get_by_label("Chart of W: RF forward").rect();
        h.hover_at(pane.center());
        steps(&mut h, 3);
        let t = h
            .state()
            .datalog
            .process
            .view
            .pointer
            .expect("the pointer's time");
        assert!(t > 0.0 && t < 30.5, "{t}");
        h.get_by_label_contains("At ");
        let expected = if (10.0..30.0).contains(&t) {
            "300.0 W"
        } else {
            "0 W"
        };
        h.get_by_label(expected);

        // A time typed by hand needs both ends in order.
        h.get_by_label("Time automatic").click();
        steps(&mut h, 2);
        h.get_by_label("Give a time minimum below the maximum.");
        h.state_mut().datalog.process.view.x.min = "10".into();
        h.state_mut().datalog.process.view.x.max = "20".into();
        steps(&mut h, 2);
        assert!(
            h.query_by_label("Give a time minimum below the maximum.")
                .is_none()
        );
        drop(h);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn process_data_charts_several_runs_lined_up_with_what_differs() {
        // Two descum runs: the second purges 4 s longer at less RF power.
        // The second loses no rows.
        let (dir, _) = descum_runs(
            "several",
            &[(9, 10_000, 300.0, true), (10, 14_000, 280.0, false)],
        );
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.gateway
            .set_recorder(vc_gateway::Recorder::start(&dir).unwrap());
        let mut h = harness(a);
        // Short, so the panes at their least height need more than the
        // space above the table.
        h.set_size(egui::Vec2::new(1200.0, 700.0));
        settle(&mut h, all_closed);
        button(&h, "Datalog").click();
        steps(&mut h, 2);
        button(&h, "Process data").click();
        settle(&mut h, |a| a.datalog.process.runs().len() == 2);
        let today = chrono::Local::now().date_naive();
        let label = |hour: u32| format!("{today} {hour:02}:00:00 Run process · descum");
        for hour in [9, 10] {
            h.get_by_role_and_label(egui::Role::CheckBox, &label(hour))
                .click();
            steps(&mut h, 2);
        }
        settle(&mut h, |a| a.datalog.process.chart_runs().len() == 2);
        steps(&mut h, 2);
        h.get_by_label("2 runs");
        h.get_by_label("Chart of W: RF forward");
        assert!(painted(&h, "Descum"), "the step's name is not seen");

        // By step, the descum starts at the same X in both: after the
        // longer purge, 14 s in.
        let line_up = h
            .state()
            .datalog
            .process
            .view
            .line_up_drawn()
            .expect("lined up by step");
        let descum = line_up
            .slots
            .iter()
            .find(|s| s.name.as_deref() == Some("Descum"))
            .unwrap();
        assert!((descum.start - 14.0).abs() < 1e-6, "{}", descum.start);

        // The recipe values that differ, a column per run.
        h.get_by_label("Values that differ");
        for text in [
            "Step 1 · Purge",
            "10",
            "14",
            "Step 2 · Descum",
            "300",
            "280",
        ] {
            h.get_by_label(text);
        }
        assert!(
            h.query_by_label("The runs' recipes and settings are the same throughout.")
                .is_none()
        );

        // The table's top edge can be dragged up: no pane lies over it.
        let table = h.get_by_label("Values that differ").rect();
        let x = table.center().x;
        let mut moved = false;
        for dy in 1..20 {
            let y = table.top() - dy as f32;
            h.drag_at(egui::pos2(x, y));
            steps(&mut h, 1);
            h.hover_at(egui::pos2(x, y - 60.0));
            steps(&mut h, 1);
            h.drop_at(egui::pos2(x, y - 60.0));
            steps(&mut h, 2);
            if h.get_by_label("Values that differ").rect().top() < table.top() - 30.0 {
                moved = true;
                break;
            }
        }
        assert!(moved, "the table's edge was not reached");

        // By time: each on its own seconds.
        h.get_by_label("By time").click();
        steps(&mut h, 2);
        assert!(h.state().datalog.process.view.line_up_drawn().is_none());

        // A run hidden without unselecting it: one run drawn again.
        h.get_by_label(&format!("Show {}", label(9))).click();
        steps(&mut h, 2);
        assert!(
            h.state()
                .datalog
                .process
                .view
                .hidden_runs
                .contains(&format!(
                    "{}-090000-chamber-process",
                    today.format("%Y%m%d")
                ))
        );
        assert_eq!(h.state().datalog.process.selected().len(), 2);
        h.get_by_label("Chart of W: RF forward");
        // Clearing the other run in the tray: the one left is hidden, and
        // keeps its box to be shown again.
        h.get_by_label(&format!("Clear {}", label(10))).click();
        steps(&mut h, 3);
        assert_eq!(h.state().datalog.process.selected().len(), 1);
        h.get_by_label("No runs are shown: tick one in the tray.");
        h.get_by_label(&format!("Show {}", label(9))).click();
        steps(&mut h, 3);
        h.get_by_label("Chart of W: RF forward");
        drop(h);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn process_data_exports_the_selected_runs_from_the_tray() {
        let (dir, id) = descum_dir("export");
        let out = dir.join("exported");
        std::fs::create_dir_all(&out).unwrap();
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.gateway
            .set_recorder(vc_gateway::Recorder::start(&dir).unwrap());
        let mut h = harness(a);
        settle(&mut h, all_closed);
        button(&h, "Datalog").click();
        steps(&mut h, 2);
        button(&h, "Process data").click();
        settle(&mut h, |a| a.datalog.process.runs().len() == 1);
        let today = chrono::Local::now().date_naive();
        h.get_by_role_and_label(
            egui::Role::CheckBox,
            &format!("{today} 09:00:00 Run process · descum"),
        )
        .click();
        settle(&mut h, |a| a.datalog.process.chart_data().is_some());

        // A viewer: Export needs Operator, and says so.
        h.state_mut().log_in(Session::login(vc_api::Level::Viewer));
        steps(&mut h, 2);
        let export = |h: &Harness<'static, OperatorApp>| {
            h.get_by_role_and_label(egui::Role::Button, "Export the run…")
                .accesskit_node()
                .is_disabled()
        };
        assert!(export(&h));
        h.get_by_label("Needs Operator");

        // An operator: Export asks for the folder.
        h.state_mut()
            .log_in(Session::login(vc_api::Level::Operator));
        steps(&mut h, 2);
        assert!(!export(&h));
        h.get_by_role_and_label(egui::Role::Button, "Export the run…")
            .click();
        steps(&mut h, 3);
        assert_eq!(
            h.state().asked_dialog,
            Some(DialogPurpose::ExportRuns {
                ids: vec![id.clone()]
            })
        );

        // The folder given: a CSV with its columns named with their
        // units, a row per sample, and the header and end beside it.
        h.state_mut().export_runs(std::slice::from_ref(&id), &out);
        steps(&mut h, 2);
        // Told in the tray and in the notice.
        let told = format!("1 run exported to {}", out.display());
        assert_eq!(h.query_all_by_label(&told).count(), 2);
        let csv = std::fs::read_to_string(out.join(format!("{id}.csv"))).unwrap();
        let mut lines = csv.lines();
        let names = lines.next().unwrap();
        for name in [
            "O2 setpoint (sccm)",
            "O2 flow (sccm)",
            "Chamber pressure (mTorr)",
            "RF forward (W)",
        ] {
            assert!(names.contains(name), "{name} in {names}");
        }
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join(format!("{id}.json"))).unwrap())
                .unwrap();
        let rows = json["footer"]["rows"].as_u64().expect("the footer's rows");
        assert_eq!(lines.count() as u64, rows);
        assert_eq!(
            h.state().datalog.process.export_folder.as_deref(),
            Some(out.as_path())
        );
        drop(h);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn process_data_says_when_nothing_is_recorded() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, all_closed);
        button(&h, "Datalog").click();
        steps(&mut h, 2);
        button(&h, "Process data").click();
        steps(&mut h, 2);
        h.get_by_label("Process data is not recorded by this application.");
    }

    fn open_settings_at(h: &mut Harness<'static, OperatorApp>, category: SettingsCategory) {
        if !h.state().settings_open {
            button(h, "Settings").click();
            steps(h, 6);
        }
        button(h, category.title()).click();
        steps(h, 4);
    }

    #[test]
    fn settings_is_a_window_with_six_categories() {
        let mut h = demo_as(Session::nobody(), "dark");
        open_settings_at(&mut h, SettingsCategory::Login);
        for category in [
            "Login",
            "Appearance",
            "Manual canvas",
            "System settings",
            "Files",
        ] {
            button(&h, category);
        }
        h.get_by_label("Log in as admin to change passwords.");
        open_settings_at(&mut h, SettingsCategory::Appearance);
        h.get_by_label("Theme");
        h.get_by_label("Reload themes");
        assert!(h.query_by_label("Pressure").is_none());
        open_settings_at(&mut h, SettingsCategory::ManualCanvas);
        h.get_by_label("Pressure");
        h.get_by_label("MFC on the canvas");
        h.get_by_label("Show device names");
        assert!(h.query_by_label("Reload themes").is_none());
    }

    /// The value field of the chamber's setting titled `title`.
    fn setting_field<'h>(
        h: &'h Harness<'static, OperatorApp>,
        title: &'h str,
    ) -> egui_kittest::Node<'h> {
        h.get_by_role_and_label(egui::Role::TextInput, title)
    }

    /// Replace what the field of `title` holds with `text`.
    fn type_setting(h: &mut Harness<'static, OperatorApp>, title: &str, text: &str) {
        setting_field(h, title).click();
        steps(h, 2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.key_press(egui::Key::Backspace);
        steps(h, 1);
        if !text.is_empty() {
            setting_field(h, title).type_text(text);
        }
        steps(h, 3);
    }

    fn chamber_setting(h: &Harness<'static, OperatorApp>, name: &str) -> (f64, bool) {
        let gateway = &h.state().gateway;
        let owner = gateway
            .library()
            .unwrap()
            .behaviors()
            .owner("chamber")
            .unwrap();
        let n = owner.settings.iter().position(|s| s.name == name).unwrap();
        let values = gateway.settings().unwrap().system("chamber").unwrap();
        (values.values[n], values.saved[n])
    }

    #[test]
    fn system_settings_are_read_by_everyone_and_saved_at_engineer() {
        for theme in ["dark", "light"] {
            // At Service: every setting with its range and default; no field.
            let mut h = demo_as(Session::login(vc_api::Level::Service), theme);
            open_settings_at(&mut h, SettingsCategory::System);
            h.get_by_label("Crossover pressure");
            h.get_by_label("0.001 to 0.09 Torr");
            h.get_by_label("0.05 Torr");
            h.get_by_label("Leak-up rate limit");
            h.get_by_label("10 mTorr/min");
            h.get_by_label("Saving needs engineer.");
            assert!(is_disabled(&button(&h, "Save")));
            assert!(
                h.query_by_role_and_label(egui::Role::TextInput, "Crossover pressure")
                    .is_none()
            );
            // Every value is its default.
            assert_eq!(h.query_all_by_label("default").count(), 11);

            // At Engineer: typed, checked as typed, saved.
            h.state_mut()
                .log_in(Session::login(vc_api::Level::Engineer));
            steps(&mut h, 3);
            type_setting(&mut h, "Crossover pressure", "0.5");
            h.get_by_label("outside 0.001 to 0.09 Torr");
            assert!(is_disabled(&button(&h, "Save")), "out of range");
            type_setting(&mut h, "Chamber volume", "big");
            h.get_by_label("`big` is not a number");
            type_setting(&mut h, "Chamber volume", "");
            type_setting(&mut h, "Crossover pressure", "0.08");
            assert_eq!(h.query_all_by_label("default").count(), 10);
            assert!(!is_disabled(&button(&h, "Save")));
            button(&h, "Save").click();
            steps(&mut h, 4);
            h.get_by_label("Saved; the next run reads them.");
            assert_eq!(chamber_setting(&h, "crossover_pressure"), (0.08, true));
            assert!(is_disabled(&button(&h, "Save")), "nothing changed since");

            // Revert takes back what is typed.
            type_setting(&mut h, "Hold time", "45");
            assert!(!is_disabled(&button(&h, "Revert")));
            button(&h, "Revert").click();
            steps(&mut h, 3);
            assert!(is_disabled(&button(&h, "Revert")));
            assert_eq!(chamber_setting(&h, "hold_time"), (10.0, false));

            // An empty field saves the default again.
            type_setting(&mut h, "Crossover pressure", "");
            button(&h, "Save").click();
            steps(&mut h, 4);
            assert_eq!(chamber_setting(&h, "crossover_pressure"), (0.05, false));
        }
    }

    #[test]
    fn a_system_setting_cannot_be_saved_while_the_system_runs() {
        let mut h = demo_as(Session::login(vc_api::Level::Engineer), "dark");
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").mode == vc_api::behavior::Mode::Manual
        });
        let service = Session::login(vc_api::Level::Service);
        let (owner, system) = {
            let d = h.state().gateway.description();
            let n = d.owners.iter().position(|o| o.name == "chamber").unwrap();
            let system = d.systems.iter().position(|s| s.name == "chamber").unwrap();
            (d.owners[n].owner, u16::try_from(system).unwrap())
        };
        h.state_mut()
            .gateway
            .submit(
                &service,
                None,
                Command::System {
                    system,
                    mode: vc_api::behavior::Mode::Behavior,
                },
            )
            .unwrap();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
        });
        // Pumping down from atmosphere: half a minute at least.
        h.state_mut()
            .gateway
            .submit(
                &service,
                None,
                Command::Behavior {
                    owner,
                    behavior: vc_api::behavior::BehaviorId(0),
                    action: vc_api::behavior::BehaviorAction::Start,
                    recipe: None,
                },
            )
            .unwrap();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").run.is_active()
        });
        open_settings_at(&mut h, SettingsCategory::System);
        type_setting(&mut h, "Crossover pressure", "0.08");
        h.get_by_label("Not now: a behavior of the system is running.");
        assert!(is_disabled(&button(&h, "Save")));
    }

    #[test]
    fn admin_sets_each_levels_password_in_settings() {
        let mut h = demo_as(Session::login(vc_api::Level::Admin), "dark");
        open_settings_at(&mut h, SettingsCategory::Login);
        h.get_by_label("Operator (no password yet)");
        h.get_by_label("Engineer (no password yet)").click();
        steps(&mut h, 2);

        let type_both = |h: &mut Harness<'static, OperatorApp>, new: &str, repeat: &str| {
            let field = h.get_by_label("New password");
            field.focus();
            field.type_text(new);
            h.step();
            let field = h.get_by_label("Repeat");
            field.focus();
            field.type_text(repeat);
            h.step();
            button(h, "Set password").click();
            steps(h, 3);
        };
        type_both(&mut h, "engineer-pw", "engineer-px");
        h.get_by_label("Not changed: the two do not match.");
        type_both(&mut h, "short", "short");
        h.get_by_label_contains("at least 8 characters");
        type_both(&mut h, "engineer-pw", "engineer-pw");
        h.get_by_label("Password set for engineer.");
        h.get_by_label("Engineer");
        assert!(h.query_by_label("Engineer (no password yet)").is_none());

        // It works at the next login, and nobody below admin sees the form.
        let users = h.state().users.clone();
        assert_eq!(
            vc_gateway::Authenticator::check(&*users, "engineer", "engineer-pw"),
            Ok(Session::login(vc_api::Level::Engineer))
        );
        h.state_mut()
            .log_in(Session::login(vc_api::Level::Engineer));
        steps(&mut h, 3);
        h.get_by_label("Log in as admin to change passwords.");
        assert!(h.query_by_label("New password").is_none());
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
        h.get_by_label_contains("\"valve.open\": service lowered to operator: bench training");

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

    // Interlocks (Goal 6 step 6.6).

    fn valve_named(app: &OperatorApp, name: &str) -> Option<ValveState> {
        let n = app
            .description
            .devices
            .iter()
            .position(|d| d.name == name)?;
        match app.snapshot.devices.get(n) {
            Some(DeviceStatus::Valve(v)) => Some(v.state),
            _ => None,
        }
    }

    /// The demo tool as `session`, with hydrogen open and
    /// oxygen selected: oxygen's Open is interlocked.
    fn hydrogen_open(session: Session, theme: &str) -> Harness<'static, OperatorApp> {
        let mut h = demo_as(Session::login(vc_api::Level::Service), theme);
        settle(&mut h, |a| {
            valve_named(a, "chamber.v_o2") == Some(ValveState::Closed)
                && valve_named(a, "chamber.v_h2") == Some(ValveState::Closed)
        });
        h.get_by_label("chamber.v_h2 Closed").click();
        steps(&mut h, 2);
        button(&h, "Open").click();
        settle(&mut h, |a| {
            valve_named(a, "chamber.v_h2") == Some(ValveState::Open)
        });
        h.state_mut().log_in(session);
        h.get_by_label("chamber.v_o2 Closed (interlocked)").click();
        steps(&mut h, 3);
        h
    }

    #[test]
    fn the_tray_shows_the_interlocks_and_why_a_command_is_blocked() {
        for theme in ["dark", "light"] {
            let mut h = hydrogen_open(Session::login(vc_api::Level::Service), theme);
            h.get_by_label("Interlocks");
            h.get_by_label("Not met: H2 valve must be closed");
            h.get_by_label("Blocks Open");
            assert!(is_disabled(&button(&h, "Open")));
            hover_button(&mut h, "Open");
            h.get_by_label("Interlocked: H2 valve must be closed");
            assert!(!is_disabled(&button(&h, "Override")));

            // Hydrogen's own tray: its interlock holds.
            h.get_by_label("chamber.v_h2 Open").click();
            steps(&mut h, 3);
            h.get_by_label("Met: O2 valve must be closed");
        }
    }

    #[test]
    fn override_needs_service_asks_first_and_shows_through_a_logout() {
        for theme in ["dark", "light"] {
            let mut h = hydrogen_open(Session::nobody(), theme);
            assert!(is_disabled(&button(&h, "Override")));
            hover_button(&mut h, "Override");
            h.get_by_label("Needs Service");

            h.state_mut().log_in(Session::login(vc_api::Level::Service));
            steps(&mut h, 2);
            button(&h, "Override").click();
            steps(&mut h, 3);
            h.get_by_label("Override interlocks?");
            h.get_by_label("Bypassed (not met): H2 valve must be closed");
            // Cancel sends nothing.
            let before = h.state().gateway.records().len();
            button(&h, "Cancel").click();
            steps(&mut h, 3);
            assert!(h.query_by_label("Override interlocks?").is_none());
            assert_eq!(h.state().gateway.records().len(), before);

            button(&h, "Override").click();
            steps(&mut h, 3);
            button(&h, "Override interlocks").click();
            settle(&mut h, |a| {
                a.snapshot.interlocks.iter().any(|s| s.overridden)
            });
            let line = "Interlock overridden: chamber.v_o2, by service since ";
            h.get_by_label_contains(line);
            h.get_by_label("Interlocks overridden");
            h.get_by_label("chamber.v_o2 Closed (interlock overridden)");
            assert!(!is_disabled(&button(&h, "Open")));
            assert!(!is_disabled(&button(&h, "Release")));

            // The indicator is on every tab, and leads back to the device.
            button(&h, "Alarms").click();
            steps(&mut h, 2);
            h.get_by_label_contains(line).click();
            steps(&mut h, 3);
            assert_eq!(h.state().tab, Tab::Manual);
            let selected = h.state().manual.selected().unwrap();
            assert_eq!(
                h.state().description.devices[selected.index()].name,
                "chamber.v_o2"
            );
            h.get_by_label("Not met: H2 valve must be closed");

            // Logged out it stays on, on every tab, with nobody there.
            h.state_mut().log_out();
            steps(&mut h, 30);
            h.get_by_label("chamber.v_o2 Closed (interlock overridden)");
            for tab in ["Alarms", "Run", "Manual"] {
                button(&h, tab).click();
                steps(&mut h, 2);
                h.get_by_label_contains(line);
            }
            assert!(h.state().snapshot.interlocks.iter().any(|s| s.overridden));
        }
    }

    /// `hydrogen_open` at Service with the override of `chamber.v_o2` on.
    fn overridden(theme: &str) -> Harness<'static, OperatorApp> {
        let mut h = hydrogen_open(Session::login(vc_api::Level::Service), theme);
        button(&h, "Override").click();
        steps(&mut h, 3);
        button(&h, "Override interlocks").click();
        settle(&mut h, |a| {
            a.snapshot.interlocks.iter().any(|s| s.overridden)
        });
        h
    }

    #[test]
    fn release_asks_first_and_says_what_moves() {
        let mut h = overridden("dark");
        button(&h, "Release").click();
        steps(&mut h, 3);
        h.get_by_label("Release the override of chamber.v_o2?");
        h.get_by_label("Nothing will move.");
        button(&h, "Cancel").click();
        steps(&mut h, 20);
        assert!(h.state().snapshot.interlocks.iter().any(|s| s.overridden));
        button(&h, "Release").click();
        steps(&mut h, 3);
        button(&h, "Release override").click();
        settle(&mut h, |a| {
            a.snapshot.interlocks.iter().all(|s| !s.overridden)
        });
        steps(&mut h, 2);
        assert!(h.query_by_label_contains("Release the override").is_none());
        assert!(
            h.query_by_label_contains("Interlock overridden: ")
                .is_none()
        );
        assert!(is_disabled(&button(&h, "Open")));
    }

    /// The question before a Release goes when All off has answered it.
    #[test]
    fn the_question_goes_when_the_override_ends_meanwhile() {
        let mut h = overridden("dark");
        button(&h, "Release").click();
        steps(&mut h, 3);
        h.get_by_label("Release the override of chamber.v_o2?");
        h.state_mut().all_off();
        settle(&mut h, |a| {
            a.snapshot.interlocks.iter().all(|s| !s.overridden)
        });
        steps(&mut h, 2);
        assert!(h.query_by_label_contains("Release the override").is_none());
    }

    #[test]
    fn logging_out_by_hand_asks_about_an_override() {
        for theme in ["dark", "light"] {
            // Cancel, then leave it on.
            let mut h = overridden(theme);
            button(&h, "Log out").click();
            steps(&mut h, 3);
            h.get_by_label("Log out?");
            h.get_by_label_contains("Overridden by service since ");
            button(&h, "Cancel").click();
            steps(&mut h, 3);
            assert!(h.state().session.is_logged_in());
            assert!(h.query_by_label("Log out?").is_none());
            button(&h, "Log out").click();
            steps(&mut h, 3);
            let sent = h.state().gateway.records().len();
            button(&h, "Leave on and log out").click();
            steps(&mut h, 20);
            assert!(!h.state().session.is_logged_in());
            assert!(h.query_by_label("Log out?").is_none());
            assert!(h.state().snapshot.interlocks.iter().any(|s| s.overridden));
            assert_eq!(h.state().gateway.records().len(), sent, "no command");

            // Release it there, then log out.
            let mut h = overridden(theme);
            button(&h, "Log out").click();
            steps(&mut h, 3);
            button(&h, "Release chamber.v_o2").click();
            settle(&mut h, |a| {
                a.snapshot.interlocks.iter().all(|s| !s.overridden)
            });
            steps(&mut h, 2);
            h.get_by_label("No override is on.");
            assert!(h.state().session.is_logged_in());
            button(&h, "Log out now").click();
            steps(&mut h, 3);
            assert!(!h.state().session.is_logged_in());

            // With none on it asks nothing.
            h.state_mut().log_in(Session::login(vc_api::Level::Service));
            steps(&mut h, 2);
            button(&h, "Log out").click();
            steps(&mut h, 2);
            assert!(!h.state().session.is_logged_in());
        }
    }

    /// Overrides on each of `names`, or on all that can have one, set through the
    /// gateway.
    fn override_all(h: &mut Harness<'static, OperatorApp>, names: &[&str]) -> usize {
        let devices = h.state().description.devices.clone();
        let wanted = |d: &vc_api::DeviceDescription| {
            d.can_override() && (names.is_empty() || names.contains(&d.name.as_str()))
        };
        let on: Vec<usize> = (0..devices.len())
            .filter(|n| wanted(&devices[*n]))
            .collect();
        let a = h.state_mut();
        for n in &on {
            let latch = Command::Interlock {
                device: DeviceId(u16::try_from(*n).unwrap()),
                action: InterlockAction::Override,
            };
            a.gateway.submit(&a.session, None, latch).unwrap();
        }
        let count = on.len();
        settle(h, |a| {
            let latches = a.snapshot.interlocks.iter();
            latches.filter(|s| s.overridden).count() == count
        });
        count
    }

    /// With every override on and a small screen, the list scrolls and both
    /// answers stay on the screen.
    #[test]
    fn the_answers_at_a_logout_stay_on_a_small_screen() {
        let mut h = demo_as(Session::login(vc_api::Level::Service), "dark");
        assert_eq!(override_all(&mut h, &[]), 11);
        h.get_by_label_contains("11 interlocks overridden, first by service since ");
        let size = egui::Vec2::new(1024.0, 600.0);
        h.set_size(size);
        steps(&mut h, 2);
        button(&h, "Log out").click();
        steps(&mut h, 4);
        for answer in ["Leave on and log out", "Cancel"] {
            let rect = button(&h, answer).rect();
            assert!(
                rect.min.y > 0.0 && rect.max.y < size.y,
                "{answer}: {rect:?}"
            );
        }
        button(&h, "Leave on and log out").click();
        steps(&mut h, 3);
        assert!(!h.state().session.is_logged_in());
    }

    /// An idle station asks nothing and leaves the override on, and no question
    /// stays open for whoever comes next.
    #[test]
    fn an_automatic_logout_leaves_the_override_on_and_closes_the_question() {
        let mut h = overridden("dark");
        button(&h, "Release").click();
        steps(&mut h, 3);
        h.get_by_label("Release the override of chamber.v_o2?");
        let sent = h.state().gateway.records().len();
        h.state_mut().end_session(SessionEvent::AutoLogout);
        steps(&mut h, 20);
        assert!(h.query_by_label_contains("Release the override").is_none());
        assert!(h.query_by_label("Log out?").is_none());
        assert!(h.state().snapshot.interlocks.iter().any(|s| s.overridden));
        assert_eq!(h.state().gateway.records().len(), sent, "no command");
        let last = h.state().gateway.entries().back().unwrap().to_json();
        assert!(
            last.contains("auto-logout") && last.contains("overrides left on: chamber.v_o2"),
            "{last}"
        );
    }

    #[test]
    fn a_close_interlock_says_it_is_not_a_safety_function_and_cannot_be_overridden() {
        let mut h = demo_as(Session::login(vc_api::Level::Service), "dark");
        h.get_by_label_contains("chamber.v_gate").click();
        steps(&mut h, 3);
        h.get_by_label("Blocks Close; cannot be overridden");
        h.get_by_label_contains("not a safety function");
    }

    #[test]
    fn maintenance_lists_every_interlock() {
        let mut h = demo_as(Session::nobody(), "dark");
        button(&h, "Maintenance").click();
        steps(&mut h, 3);
        h.get_by_label("Interlocks in the device file").click();
        steps(&mut h, 3);
        h.get_by_label("chamber.v_o2: Open needs H2 valve must be closed (can be overridden)");
        h.get_by_label("chamber.v_gate: Close needs robot arm must be home (cannot be overridden)");
        h.get_by_label(
            "chamber.v_gate: Open needs chamber below 0.1 Torr (can be overridden; Close when lost)",
        );
    }

    // Trips (Goal 8 step 8.6).

    /// The demo tool with the chamber at 10 Torr and the gate valve opened
    /// under its override, which is then released: the valve trips, or is
    /// held with the arm not home.
    fn gate_released(theme: &str, arm_home: bool) -> Harness<'static, OperatorApp> {
        let mut a = demo_app_forced(
            vc_config::DEMO_DEVICES,
            &[
                ("ai.ch1.value", 22937),
                ("ai.ch2.value", 13107),
                ("di_rf.arm_home", i32::from(arm_home)),
            ],
        );
        a.select_theme(theme);
        a.log_in(Session::login(vc_api::Level::Service));
        let mut h = harness(a);
        settle(&mut h, all_closed);
        h.get_by_label("chamber.v_gate Closed (interlocked)")
            .click();
        steps(&mut h, 3);
        h.get_by_label("Close when lost");
        button(&h, "Override").click();
        steps(&mut h, 3);
        h.get_by_label("Close by itself is suspended");
        h.get_by_label("If the condition is still lost at Release, the device moves.");
        button(&h, "Override interlocks").click();
        settle(&mut h, |a| {
            a.snapshot.interlocks.iter().any(|s| s.overridden)
        });
        button(&h, "Open").click();
        settle(&mut h, |a| {
            valve_named(a, "chamber.v_gate") == Some(ValveState::Open)
        });
        assert_eq!(h.state().alarms(), 0);
        button(&h, "Release").click();
        steps(&mut h, 3);
        h.get_by_label(match arm_home {
            true => "Release will send Close at once",
            false => "Close will wait for: robot arm must be home",
        });
        h.get_by_label("Not met:");
        h.get_by_label("• chamber below 0.1 Torr");
        button(&h, "Release override").click();
        settle(&mut h, |a| {
            a.snapshot
                .interlocks
                .iter()
                .any(|s| s.tripped != 0 || s.held != 0)
        });
        h
    }

    #[test]
    fn a_trip_shows_on_the_icon_in_the_tray_and_on_alarms() {
        for theme in ["dark", "light"] {
            let mut h = gate_released(theme, true);
            settle(&mut h, all_closed);
            h.get_by_label("chamber.v_gate Closed (tripped)");
            h.get_by_label("Tripped: chamber below 0.1 Torr");
            assert!(is_disabled(&button(&h, "Open")));
            assert_eq!(h.state().alarms(), 1);
            h.state_mut().tab = Tab::Alarms;
            steps(&mut h, 3);
            h.get_by_label("Tripped: chamber below 0.1 Torr");
            h.get_by_label("Clears at its next command");
            // A command the device takes ends it.
            h.state_mut().tab = Tab::Manual;
            steps(&mut h, 3);
            button(&h, "Close").click();
            settle(&mut h, |a| a.alarms() == 0);
            h.get_by_label("chamber.v_gate Closed (interlocked)");
        }
    }

    #[test]
    fn a_held_trip_says_what_it_waits_for() {
        for theme in ["dark", "light"] {
            let mut h = gate_released(theme, false);
            let text = "Held: chamber below 0.1 Torr (waiting: robot arm must be home)";
            h.get_by_label(text);
            h.get_by_label("chamber.v_gate Open (interlocked)");
            h.state_mut().tab = Tab::Alarms;
            steps(&mut h, 3);
            h.get_by_label(text);
            h.get_by_label("Clears by itself");
        }
    }

    // The Behaviors tab: viewing (Goal 7 step 7.8).

    /// How long a test waits for a behavior on the cyclic thread.
    const BEHAVIOR_WAIT: Duration = Duration::from_secs(30);

    /// The owner called `name`'s status, as the app last saw it.
    fn owner_status(app: &OperatorApp, name: &str) -> vc_api::behavior::OwnerStatus {
        let owners = &app.gateway.description().owners;
        let n = owners.iter().position(|o| o.name == name).unwrap();
        app.snapshot.owners[n]
    }

    fn open_behaviors(h: &mut Harness<'static, OperatorApp>, subtab: &str) {
        button(h, "Behaviors").click();
        steps(h, 2);
        button(h, subtab).click();
        steps(h, 3);
    }

    #[test]
    fn the_tab_shows_each_owners_behaviors_and_their_trees() {
        for theme in ["dark", "light"] {
            let mut h = demo_as(Session::login(vc_api::Level::Service), theme);
            open_behaviors(&mut h, "Tool");
            for subtab in ["Tool", "Chamber"] {
                button(&h, subtab);
            }
            h.get_by_label("State: unknown");
            h.get_by_label("prepare Idle");
            h.get_by_label("shut_down Idle");
            // The first behavior is drawn, its nodes by their titles.
            h.get_by_label("prepare tree");
            h.get_by_label("Sequence sequence idle");
            h.get_by_label("Set state preparing set_state idle");
            h.get_by_label("Run chamber.pump_down run idle");
            // The tool has no mode; a system does.
            assert!(h.query_by_label("Behavior mode").is_none());
            // One system (D102).
            assert!(h.query_by_label("Gas box").is_none());

            button(&h, "Chamber").click();
            steps(&mut h, 3);
            h.get_by_label("pump_down Idle");
            h.get_by_label("vent Idle");
            h.get_by_label("argon_oxygen Idle");
            h.get_by_label("gas_off Idle");
            h.get_by_label("pump_down tree");
            h.get_by_label("Wait for the crossover pressure wait_until idle");
            assert!(!is_disabled(&button(&h, "Behavior mode")));
            // Another behavior of the list is drawn when clicked.
            h.get_by_label("vent Idle").click();
            steps(&mut h, 3);
            h.get_by_label("vent tree");
            h.get_by_label("Open vent valve command idle");
            // Clicking a node shows what it is.
            h.get_by_label("Wait for 705 Torr wait_until idle").click();
            steps(&mut h, 3);
            h.get_by_label("Node");
            h.get_by_label("g_chamber above 705 Torr: not met");
        }
    }

    #[test]
    fn a_behavior_started_here_is_seen_running_node_by_node_to_success() {
        let mut h = demo_as(Session::login(vc_api::Level::Service), "dark");
        // Pump down: the turbo pump takes 6 s of bus time to reach speed,
        // long enough to see the behavior running on any machine. (The
        // gauge is held at 1 mTorr, so the wait for 0.05 Torr passes.) A
        // short behavior can start and end between two frames.
        open_behaviors(&mut h, "Chamber");
        // In Manual it cannot start.
        assert!(is_disabled(&button(&h, "Start")));
        hover_button(&mut h, "Start");
        h.get_by_label("Chamber is in Manual");
        button(&h, "Behavior mode").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
        });
        assert!(!is_disabled(&button(&h, "Start")));
        assert!(is_disabled(&button(&h, "Halt")));
        button(&h, "Start").click();
        // The turbo pump's node is index 7: the root, set_state, the
        // three valves closed, roughing open, the wait, roughing closed,
        // the foreline open, then it.
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            let status = owner_status(a, "chamber");
            status.run != vc_api::behavior::RunStatus::Idle
                && status.nodes[7] != vc_bt::NodeStatus::Idle
        });
        h.get_by_label("pump_down Running");
        h.get_by_label("Chamber running");
        h.get_by_label("State: pumping_down");
        assert!(!is_disabled(&button(&h, "Halt")));
        // The demo's pump down cannot be interrupted (Goal 11): no
        // Abort, and nothing is held to retry.
        disabled_reason(&mut h, "Abort", "cannot be interrupted");
        assert!(is_disabled(&button(&h, "Retry")));
        // The nodes before it have succeeded; it runs; the last waits.
        h.get_by_label("Open roughing valve command success");
        h.get_by_label("Wait for the crossover pressure wait_until success");
        h.get_by_label("Open foreline valve command success");
        h.get_by_label("Open gate valve command idle");
        h.get_by_label("Set state high_vacuum set_state idle");
        h.get_by_label("Start turbo pump command running").click();
        steps(&mut h, 3);
        h.get_by_label("tmp turbo.start until at_speed: not yet");
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Succeeded
        });
        h.get_by_label("pump_down Succeeded");
        h.get_by_label("State: high_vacuum");
        h.get_by_label("Start turbo pump command success");
        h.get_by_label("Open gate valve command success");
        h.get_by_label("Set state high_vacuum set_state success");
        h.get_by_label("tmp turbo.start until at_speed: reached");
        assert!(h.query_by_label("Chamber running").is_none());
        // The start is in the log as the person's command, from this tab.
        let log = h.state().gateway.entries();
        let start = log.iter().find_map(|e| match &e.body {
            vc_gateway::log::Body::Command {
                command, tab, user, ..
            } if command.map(|c| c.as_str()) == Some("behavior.start") => {
                Some((*tab, user.clone()))
            }
            _ => None,
        });
        assert_eq!(
            start,
            Some((Some(vc_gateway::Tab::Behaviors), "service".to_owned()))
        );
    }

    #[test]
    fn a_failure_is_shown_on_its_node_with_the_reason() {
        for theme in ["dark", "light"] {
            let mut h = hydrogen_open(Session::login(vc_api::Level::Service), theme);
            open_behaviors(&mut h, "Chamber");
            h.get_by_label("argon_oxygen Idle").click();
            steps(&mut h, 3);
            button(&h, "Behavior mode").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
            });
            button(&h, "Start").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Failed
            });
            h.get_by_label("argon_oxygen Failed");
            h.get_by_label("Chamber failed");
            h.get_by_label("State: unknown");
            h.get_by_label("Open gas valves command failure").click();
            steps(&mut h, 3);
            h.get_by_label("Failed: chamber.v_o2 rejected: interlocked: H2 valve must be closed");
            // The nodes it never reached stay idle.
            h.get_by_label("Set flows command idle");
        }
    }

    #[test]
    fn halt_ends_a_behavior_where_it_is() {
        let mut h = demo_as(Session::login(vc_api::Level::Service), "light");
        // Pumping down waits on the turbo pump, which takes seconds.
        open_behaviors(&mut h, "Chamber");
        button(&h, "Behavior mode").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
        });
        button(&h, "Start").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Running
        });
        button(&h, "Halt").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Halted
        });
        h.get_by_label("pump_down Halted");
        h.get_by_label("Sequence sequence idle").click();
        steps(&mut h, 3);
        h.get_by_label("Halted: halt");
        // Manual mode stops nothing more and is always allowed.
        button(&h, "Manual mode").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").mode == vc_api::behavior::Mode::Manual
        });
    }

    #[test]
    fn as_viewer_the_tab_shows_everything_and_each_action_says_what_it_needs() {
        for theme in ["dark", "light"] {
            let mut h = demo_as(Session::nobody(), theme);
            open_behaviors(&mut h, "Chamber");
            h.get_by_label("pump_down Idle");
            h.get_by_label("Close vent, gate, and foreline valves command idle");
            for label in ["Start", "Behavior mode"] {
                assert!(is_disabled(&button(&h, label)), "{label}");
            }
            hover_button(&mut h, "Behavior mode");
            h.get_by_label("Needs Service");
            // Viewing needs nothing: another subtab, another behavior, a node.
            button(&h, "Tool").click();
            steps(&mut h, 3);
            h.get_by_label("shut_down Idle").click();
            steps(&mut h, 3);
            h.get_by_label("shut_down tree");
            assert!(!is_disabled(&button(&h, "Fit")));
        }
    }

    #[test]
    fn the_manual_tab_shows_the_mode_and_behavior_mode_locks_the_tray() {
        for theme in ["dark", "light"] {
            // Two systems: the two-system fixture.
            let mut a = demo_app(vc_config::TWO_SYSTEM_DEVICES);
            a.select_theme(theme);
            a.log_in(Session::login(vc_api::Level::Service));
            let mut h = harness(a);
            settle(&mut h, all_closed);
            assert_eq!(h.state().tab, Tab::Manual);
            h.get_by_label("State: unknown");
            assert!(!is_disabled(&button(&h, "Behavior mode")));
            button(&h, "Behavior mode").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
            });
            h.get_by_label("chamber.v_rough Closed").click();
            steps(&mut h, 3);
            assert!(is_disabled(&button(&h, "Open")));
            hover_button(&mut h, "Open");
            h.get_by_label("Chamber is in Behavior mode");
            // The other system is still in Manual.
            button(&h, "Gas box").click();
            steps(&mut h, 3);
            h.get_by_label("gasbox.v_ar Closed").click();
            steps(&mut h, 3);
            assert!(!is_disabled(&button(&h, "Open")));
        }
    }

    // The Behaviors tab: editing (Goal 7 step 7.9).

    /// Open the ribbon's menu `menu` and click `word` in it (D153).
    fn from_menu(h: &mut Harness<'static, OperatorApp>, menu: &str, word: &str) {
        button(h, menu).click();
        steps(h, 2);
        button(h, word).click();
        steps(h, 3);
    }

    /// Arm `word` from the ribbon's Add menu `menu` and press Enter: it
    /// goes after the selected node's last child (D153).
    fn add_node(h: &mut Harness<'static, OperatorApp>, menu: &str, word: &str) {
        from_menu(h, menu, word);
        h.key_press(egui::Key::Enter);
        steps(h, 3);
    }

    /// The demo tool at Admin on the Behaviors tab, on `subtab`.
    fn editing_as_admin(theme: &str, subtab: &str) -> Harness<'static, OperatorApp> {
        let mut h = demo_as(Session::login(vc_api::Level::Admin), theme);
        open_behaviors(&mut h, subtab);
        h
    }

    #[test]
    fn an_edit_from_new_to_save_then_runs() {
        for theme in ["dark", "light"] {
            let mut h = editing_as_admin(theme, "Chamber");
            button(&h, "New").click();
            steps(&mut h, 3);
            h.get_by_label("Editing new_behavior");
            h.get_by_label("Behaviors (editing)");
            h.get_by_label("new_behavior draft");
            // A new behavior is a sequence that succeeds.
            h.get_by_label("Success success idle");
            // Add a command under the root: the chamber's first device
            // that takes one, with its first command.
            h.get_by_label("Sequence sequence idle").click();
            steps(&mut h, 3);
            add_node(&mut h, "Leaf", "Command");
            h.get_by_label("Open v_rough command idle");
            assert!(!is_disabled(&button(&h, "Save")));
            // Another subtab waits for the draft.
            assert!(is_disabled(&button(&h, "Tool")));
            button(&h, "Save").click();
            steps(&mut h, 4);
            h.get_by_label("Saved chamber.new_behavior");
            h.get_by_label("new_behavior Idle");
            h.get_by_label("new_behavior tree");
            assert!(h.query_by_label("Behaviors (editing)").is_none());

            // It runs.
            button(&h, "Behavior mode").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
            });
            button(&h, "Start").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Succeeded
            });
            settle(&mut h, |a| {
                valve_named(a, "chamber.v_rough") == Some(ValveState::Open)
            });
            h.get_by_label("new_behavior Succeeded");
            h.get_by_label("Open v_rough command success");
        }
    }

    #[test]
    fn the_log_shape_helper_adds_the_readings_of_the_devices_commanded() {
        let mut h = editing_as_admin("dark", "Chamber");
        h.get_by_label("argon_oxygen Idle").click();
        steps(&mut h, 3);
        button(&h, "Edit").click();
        steps(&mut h, 3);
        h.get_by_label("Editing argon_oxygen");
        h.get_by_label("Log shape: none").click();
        steps(&mut h, 3);
        button(&h, "Add a log shape").click();
        steps(&mut h, 3);
        // It commands the gas valves and both MFCs: the MFCs' readings,
        // as the device file has them; a valve has none.
        button(&h, "Add the readings of the devices it commands").click();
        steps(&mut h, 3);
        let names: Vec<String> = h
            .state()
            .behaviors
            .draft_log()
            .unwrap()
            .entries
            .iter()
            .map(|e| e.variable.clone())
            .collect();
        assert_eq!(
            names,
            [
                "mfc_ar.setpoint",
                "mfc_ar.flow",
                "mfc_o2.setpoint",
                "mfc_o2.flow"
            ]
        );
        h.get_by_label("Log shape: 4 readings");
        // All in: nothing left for it to add.
        assert!(is_disabled(&button(
            &h,
            "Add the readings of the devices it commands"
        )));
        // Removing the shape takes it all away; Undo brings it back.
        button(&h, "Remove the log shape").click();
        steps(&mut h, 3);
        assert!(h.state().behaviors.draft_log().is_none());
        button(&h, "Undo").click();
        steps(&mut h, 3);
        assert_eq!(h.state().behaviors.draft_log().unwrap().entries.len(), 4);
    }

    /// The chamber's settings as the gateway's library has them.
    fn declared(h: &Harness<'static, OperatorApp>) -> Vec<String> {
        h.state()
            .gateway
            .library()
            .unwrap()
            .behaviors()
            .owner("chamber")
            .unwrap()
            .settings
            .iter()
            .map(|s| s.name.clone())
            .collect()
    }

    /// Type `text` into the text field labelled `field`, after what it
    /// holds is selected away.
    fn type_into(h: &mut Harness<'static, OperatorApp>, field: &str, text: &str) {
        h.get_by_role_and_label(egui::Role::TextInput, field)
            .focus();
        h.step();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.step();
        h.get_by_role_and_label(egui::Role::TextInput, field)
            .type_text(text);
        steps(h, 3);
    }

    #[test]
    fn a_systems_settings_are_declared_on_the_behaviors_tab_at_admin() {
        // At Engineer they are listed and cannot be declared anew.
        let mut h = demo_as(Session::login(vc_api::Level::Engineer), "dark");
        open_behaviors(&mut h, "Chamber");
        h.get_by_label("Settings: 11").click();
        steps(&mut h, 3);
        h.get_by_label("Crossover pressure: 0.001 to 0.09 Torr, default 0.05 Torr");
        assert!(is_disabled(&button(&h, "Declare settings")));

        for theme in ["dark", "light"] {
            let mut h = editing_as_admin(theme, "Chamber");
            h.get_by_label("Settings: 11").click();
            steps(&mut h, 3);
            button(&h, "Declare settings").click();
            steps(&mut h, 3);
            h.get_by_label("Settings of chamber");
            // Nothing changed: nothing to save.
            assert!(is_disabled(&button(&h, "Save")));

            // A setting a behavior reads cannot go.
            button(&h, "Remove crossover_pressure").click();
            steps(&mut h, 3);
            assert!(is_disabled(&button(&h, "Save")));
            assert!(
                h.query_all_by_label_contains("crossover_pressure")
                    .next()
                    .is_some()
            );
            button(&h, "Cancel").click();
            steps(&mut h, 3);
            assert!(h.query_by_label("Settings of chamber").is_none());

            // A new one, its max mistyped and then put right, moved up.
            button(&h, "Declare settings").click();
            steps(&mut h, 3);
            button(&h, "Add a setting").click();
            steps(&mut h, 3);
            // A name's field is wide enough to read one.
            let field = h.state().themes.theme().size.field;
            let width = h
                .get_by_role_and_label(egui::Role::TextInput, "Name of setting")
                .rect()
                .width();
            assert!(width >= field * 1.25, "{width} against {}", field * 1.25);
            type_into(&mut h, "Name of setting", "pump_time");
            type_into(&mut h, "Max of pump_time", "6O");
            h.get_by_label("pump_time: the max `6O` is not a number");
            assert!(is_disabled(&button(&h, "Save")));
            type_into(&mut h, "Max of pump_time", "60");
            type_into(&mut h, "Unit of pump_time", "min");
            button(&h, "Move up pump_time").click();
            steps(&mut h, 3);
            assert!(!is_disabled(&button(&h, "Save")));
            button(&h, "Save").click();
            steps(&mut h, 4);
            h.get_by_label("Saved chamber's settings");
            assert!(h.query_by_label("Settings of chamber").is_none());
            let names = declared(&h);
            assert_eq!(names.len(), 12);
            assert_eq!(names[10], "pump_time");
            assert_eq!(names[11], "flow_tolerance");
            h.get_by_label("Settings: 12");
        }
    }

    #[test]
    fn a_result_is_made_on_screen_from_a_window_and_a_setting() {
        let mut h = editing_as_admin("dark", "Chamber");
        // The saved tree names its settings and its window.
        h.get_by_label("leak_check Idle").click();
        steps(&mut h, 3);
        h.get_by_label("Wait for base pressure wait_until idle")
            .click();
        steps(&mut h, 3);
        assert!(
            h.query_all_by_label_contains("below setting base_pressure")
                .next()
                .is_some()
        );
        button(&h, "Edit").click();
        steps(&mut h, 3);
        h.get_by_label("Editing leak_check");

        // A wait's window, and a number that reads a setting.
        h.get_by_label("Settle wait idle").click();
        steps(&mut h, 3);
        type_into(&mut h, "Window", "settle");
        h.get_by_role_and_label(egui::Role::ComboBox, "Milliseconds")
            .click();
        steps(&mut h, 2);
        h.get_by_label("setting Leak-up time").click();
        steps(&mut h, 3);
        let draft = h.state().behaviors.draft().unwrap();
        let settle = &draft.content().behavior.root.children.as_ref().unwrap()[4];
        assert_eq!(settle.window.as_deref(), Some("settle"));
        assert_eq!(
            settle.ms,
            Some(vc_config::Number::Setting {
                setting: "leak_time".to_owned()
            })
        );

        // A second result, a rate over the new window with a setting for
        // its upper limit: the behavior's own, with nothing selected.
        h.key_press(egui::Key::Escape);
        steps(&mut h, 3);
        h.get_by_label("Results: 1").click();
        steps(&mut h, 3);
        button(&h, "Add a result").click();
        steps(&mut h, 3);
        h.get_by_label("Results: 2");
        h.get_by_role_and_label(egui::Role::ComboBox, "Window of result")
            .click();
        steps(&mut h, 2);
        h.get_by_label("settle").click();
        steps(&mut h, 3);
        h.get_by_label("Max of result").click();
        steps(&mut h, 3);
        h.get_by_role_and_label(egui::Role::ComboBox, "Max of result")
            .click();
        steps(&mut h, 2);
        h.get_by_label_contains("setting Leak-up rate limit")
            .click();
        steps(&mut h, 3);
        let result = |h: &Harness<'static, OperatorApp>| {
            h.state()
                .behaviors
                .draft()
                .unwrap()
                .content()
                .behavior
                .results[1]
                .clone()
        };
        let made = result(&h);
        assert_eq!(made.kind, "rate");
        assert_eq!(made.variable, "g_chamber.pressure");
        assert_eq!(made.window, "settle");
        assert_eq!(made.unit.as_deref(), Some("mTorr/min"));
        assert_eq!(
            made.max,
            Some(vc_config::Number::Setting {
                setting: "leak_rate_limit".to_owned()
            })
        );
        assert!(!is_disabled(&button(&h, "Save")));
        button(&h, "Save").click();
        steps(&mut h, 4);
        h.get_by_label("Saved chamber.leak_check");
        let saved = h
            .state()
            .gateway
            .library()
            .unwrap()
            .behaviors()
            .owner("chamber")
            .unwrap()
            .behaviors
            .iter()
            .find(|b| b.name == "leak_check")
            .unwrap()
            .def
            .results
            .clone();
        let names: Vec<&str> = saved.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["leak_rate", "result"]);
        assert_eq!(saved[1].window, "settle");
    }

    #[test]
    fn a_log_shape_made_on_screen_is_in_the_next_runs_file() {
        let runs_dir =
            std::env::temp_dir().join(format!("vc-operator-log-shape-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runs_dir);
        let mut h = editing_as_admin("dark", "Chamber");
        h.state_mut()
            .gateway
            .set_recorder(vc_gateway::Recorder::start(&runs_dir).unwrap());
        button(&h, "New").click();
        steps(&mut h, 3);
        h.get_by_label("Sequence sequence idle").click();
        steps(&mut h, 3);
        add_node(&mut h, "Leaf", "Command");
        // The behavior's own fields are shown with nothing selected.
        h.key_press(egui::Key::Escape);
        steps(&mut h, 3);

        // Closed at first, under a heading that counts its readings. A
        // log shape starts empty, which is a problem to fix.
        h.get_by_label("Log shape: none").click();
        steps(&mut h, 3);
        h.get_by_label("Nothing is recorded while it runs.");
        button(&h, "Add a log shape").click();
        steps(&mut h, 3);
        assert!(is_disabled(&button(&h, "Save")));
        assert!(
            h.query_all_by_label_contains("give at least one reading")
                .next()
                .is_some()
        );
        // Two readings of the chamber's devices, the second moved up and
        // the first given a title; a period typed.
        for reading in ["g_chamber.pressure", "mfc_ar.flow"] {
            h.get_by_role_and_label(egui::Role::ComboBox, "Reading to add")
                .click();
            steps(&mut h, 2);
            h.get_by_label_contains(&format!("{reading}  (")).click();
            steps(&mut h, 3);
        }
        h.get_by_label("Readings, 2 of at most 64");
        h.get_by_label("Log shape: 2 readings");
        // A reading in the log is not offered again; another system's
        // devices are never offered.
        h.get_by_role_and_label(egui::Role::ComboBox, "Reading to add")
            .click();
        steps(&mut h, 2);
        assert!(h.query_by_label_contains("g_chamber.pressure  (").is_none());
        assert!(h.query_by_label_contains("g_lock").is_none());
        h.key_press(egui::Key::Escape);
        steps(&mut h, 2);
        h.get_by_label("Move up mfc_ar.flow").click();
        steps(&mut h, 3);
        for (field, text) in [
            ("Title of g_chamber.pressure", "Chamber"),
            ("Sample period, ms", "50"),
        ] {
            h.get_by_role_and_label(egui::Role::TextInput, field)
                .focus();
            h.step();
            h.get_by_role_and_label(egui::Role::TextInput, field)
                .type_text(text);
            steps(&mut h, 3);
        }
        let log = h
            .state()
            .behaviors
            .draft_log()
            .expect("a log shape in the draft");
        let entries: Vec<(&str, Option<&str>)> = log
            .entries
            .iter()
            .map(|e| (e.variable.as_str(), e.title.as_deref()))
            .collect();
        assert_eq!(
            entries,
            [
                ("mfc_ar.flow", None),
                ("g_chamber.pressure", Some("Chamber"))
            ]
        );
        assert_eq!(log.period_ms, Some(50));
        assert!(!is_disabled(&button(&h, "Save")));
        button(&h, "Save").click();
        steps(&mut h, 4);
        h.get_by_label("Saved chamber.new_behavior");

        // The next run of it records those readings, in that order, every
        // 50 ms.
        button(&h, "Behavior mode").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
        });
        button(&h, "Start").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Succeeded
        });
        let runs = h.state().gateway.runs().unwrap();
        settle_within(&mut h, BEHAVIOR_WAIT, |_| {
            runs.list(&vc_api::process_data::RunFilter::default())
                .iter()
                .any(|r| {
                    r.behavior == "new_behavior" && r.end != vc_api::process_data::RunEnd::Running
                })
        });
        let run = runs
            .list(&vc_api::process_data::RunFilter::default())
            .into_iter()
            .find(|r| r.behavior == "new_behavior")
            .unwrap();
        let file = runs.read(&run.id).unwrap();
        let columns: Vec<(&str, &str)> = file
            .header
            .columns
            .iter()
            .map(|c| (c.name.as_str(), c.title.as_str()))
            .collect();
        assert_eq!(
            columns,
            [
                ("mfc_ar.flow", "mfc_ar Flow"),
                ("g_chamber.pressure", "Chamber")
            ]
        );
        assert_eq!(file.header.period_ms, 50);
        // Named as saved, though saved after startup.
        assert_eq!(file.header.behavior, "new_behavior");
        drop(h);
        let _ = std::fs::remove_dir_all(&runs_dir);
    }

    #[test]
    fn a_draft_with_a_problem_cannot_be_saved_and_undo_takes_it_back() {
        for theme in ["dark", "light"] {
            let mut h = editing_as_admin(theme, "Chamber");
            button(&h, "Edit").click();
            steps(&mut h, 3);
            h.get_by_label("Editing pump_down");
            // Nothing changed yet: nothing to save.
            assert!(is_disabled(&button(&h, "Save")));
            assert!(is_disabled(&button(&h, "Undo")));
            // A new check comes with a condition; without it, it has a
            // problem, shown on its node.
            h.get_by_label("Sequence sequence idle").click();
            steps(&mut h, 3);
            add_node(&mut h, "Leaf", "Check");
            h.get_by_label("Check check idle");
            button(&h, "Remove condition").click();
            steps(&mut h, 3);
            h.get_by_label("Check check problem");
            assert!(is_disabled(&button(&h, "Save")));
            hover_button(&mut h, "Save");
            assert!(
                h.query_all_by_label_contains("empty; give at least one condition")
                    .next()
                    .is_some()
            );

            // Undo takes the removal back, then the node; Redo brings
            // both back.
            button(&h, "Undo").click();
            steps(&mut h, 3);
            h.get_by_label("Check check idle");
            button(&h, "Undo").click();
            steps(&mut h, 3);
            assert!(h.query_by_label("Check check idle").is_none());
            assert!(is_disabled(&button(&h, "Save")), "back as opened");
            button(&h, "Redo").click();
            steps(&mut h, 3);
            button(&h, "Redo").click();
            steps(&mut h, 3);
            h.get_by_label("Check check problem").click();
            steps(&mut h, 3);
            // A condition fixes it.
            button(&h, "Add condition").click();
            steps(&mut h, 3);
            h.get_by_label("Check check idle");
            assert!(!is_disabled(&button(&h, "Save")));

            // Discard asks first, then leaves pump_down as it was.
            button(&h, "Discard").click();
            steps(&mut h, 3);
            h.get_by_label("Discard the changes?");
            button(&h, "Discard changes").click();
            steps(&mut h, 3);
            h.get_by_label("pump_down tree");
            assert!(h.query_by_label("Check check idle").is_none());
            assert!(h.query_by_label("Behaviors (editing)").is_none());
        }
    }

    // The Behaviors tab's ribbon and panel (Goal 14 step 14.5, D153).

    /// The kinds of the draft's root's children.
    fn root_kinds(h: &Harness<'static, OperatorApp>) -> Vec<String> {
        let draft = h.state().behaviors.draft().unwrap();
        let root = &draft.content().behavior.root;
        root.children
            .iter()
            .flatten()
            .map(|c| c.title.clone().unwrap_or_else(|| c.kind.clone()))
            .collect()
    }

    #[test]
    fn a_draft_has_the_ribbon_and_the_panel_shows_one_thing() {
        for theme in ["dark", "light"] {
            let mut h = editing_as_admin(theme, "Chamber");
            button(&h, "Edit").click();
            steps(&mut h, 3);
            h.get_by_label("Editing pump_down");
            // The three groups, in a row across the tab.
            let words = [
                "Control",
                "Decorator",
                "Leaf",
                "Undo",
                "Redo",
                "Cut",
                "Copy",
                "Paste",
                "Delete",
                "Move left",
                "Move right",
                "Wrap",
                "Fit",
                "Discard",
                "Save",
            ];
            let top = button(&h, "Control").rect().center().y;
            for word in words {
                let at = button(&h, word).rect().center().y;
                assert!((at - top).abs() < 1.0, "{word} in the row");
            }
            // Nothing selected: the behavior's own, and nothing of a node.
            for label in ["Name", "Behavior title", "Can be interrupted", "States"] {
                h.get_by_label(label);
            }
            h.get_by_label("Log shape: 1 reading");
            h.get_by_label("Results: none");
            for word in ["Cut", "Copy", "Paste", "Delete", "Move left", "Wrap"] {
                assert!(is_disabled(&button(&h, word)), "{word}");
            }
            // A command node: its fields and nothing else, and no
            // structural button in the panel.
            h.get_by_label("Open roughing valve command idle").click();
            steps(&mut h, 3);
            h.get_by_label("Command node");
            h.get_by_label("Node title");
            for label in [
                "Name",
                "Can be interrupted",
                "States",
                "Log shape: 1 reading",
            ] {
                assert!(h.query_by_label(label).is_none(), "{label}");
            }
            for label in [
                "Add Command",
                "Wrap in Sequence",
                "Delete node",
                "Add as its last child",
                "Wrap it in",
            ] {
                assert!(h.query_by_label(label).is_none(), "{label}");
            }
            // pump_down has no step parameters: Steps is listed, greyed,
            // with the reason.
            h.get_by_label("Sequence sequence idle").click();
            steps(&mut h, 3);
            button(&h, "Decorator").click();
            steps(&mut h, 2);
            assert!(!is_disabled(&button(&h, "Repeat")));
            assert!(is_disabled(&button(&h, "Steps")));
            hover_button(&mut h, "Steps");
            assert!(
                h.query_all_by_label_contains("Steps needs step parameters")
                    .next()
                    .is_some()
            );
            h.key_press(egui::Key::Escape);
            steps(&mut h, 2);
            // A system's Leaf menu has Command and not Run.
            button(&h, "Leaf").click();
            steps(&mut h, 2);
            button(&h, "Command");
            for word in [
                "Wait",
                "Wait until",
                "Check",
                "Set state",
                "Success",
                "Failure",
            ] {
                assert!(!is_disabled(&button(&h, word)), "{word}");
            }
            assert_eq!(
                h.query_all_by_role_and_label(egui::Role::Button, "Run")
                    .count(),
                1,
                "only the Run tab"
            );
            h.key_press(egui::Key::Escape);
            steps(&mut h, 2);
            button(&h, "Discard").click();
            steps(&mut h, 3);
            h.get_by_label("pump_down tree");
        }
    }

    #[test]
    fn the_ribbons_keys_cut_copy_paste_move_delete_and_undo() {
        let mut h = editing_as_admin("dark", "Chamber");
        button(&h, "Edit").click();
        steps(&mut h, 3);
        let before = root_kinds(&h);
        assert_eq!(before.len(), 9);
        // Alt+Left moves the selected node among its siblings.
        h.get_by_label("Open roughing valve command idle").click();
        steps(&mut h, 3);
        h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowLeft);
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h)[1], "Open roughing valve");
        h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowRight);
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h), before);
        // Ctrl+X takes it out; with the root selected, Ctrl+V puts it
        // last.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::X);
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h).len(), 8);
        assert!(
            h.query_by_label("Open roughing valve command idle")
                .is_none()
        );
        h.get_by_label("Sequence sequence idle").click();
        steps(&mut h, 3);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::V);
        steps(&mut h, 3);
        h.key_press(egui::Key::Enter);
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h).last().unwrap(), "Open roughing valve");
        // Pasted, it is selected; Ctrl+C and Ctrl+V on the root make a
        // second.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
        steps(&mut h, 3);
        h.get_by_label("Sequence sequence idle").click();
        steps(&mut h, 3);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::V);
        steps(&mut h, 3);
        h.key_press(egui::Key::Enter);
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h).len(), 10);
        // Delete takes the selected node out, Ctrl+Z brings it back, and
        // Ctrl+Y takes it out again.
        h.key_press(egui::Key::Delete);
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h).len(), 9);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h).len(), 10);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h).len(), 9);
        // The root stays: Delete on it does nothing, and says why.
        h.get_by_label("Sequence sequence idle").click();
        steps(&mut h, 3);
        h.key_press(egui::Key::Delete);
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h).len(), 9);
        hover_button(&mut h, "Delete");
        assert!(
            h.query_all_by_label_contains("A behavior keeps its root")
                .next()
                .is_some()
        );
        // Esc clears the selection, and the behavior's own are shown.
        h.key_press(egui::Key::Escape);
        steps(&mut h, 3);
        assert!(h.state().behaviors.draft().unwrap().selected.is_none());
        h.get_by_label("Can be interrupted");
    }

    #[test]
    fn on_a_narrow_window_the_edit_entries_are_icons_with_their_names() {
        let mut a = demo_app(vc_config::DEMO_DEVICES);
        a.log_in(Session::login(vc_api::Level::Admin));
        let mut h = Harness::builder()
            .with_size(egui::Vec2::new(900.0, 900.0))
            .build_ui_state(|ui, app: &mut OperatorApp| app.show(ui), a);
        settle(&mut h, all_closed);
        open_behaviors(&mut h, "Chamber");
        button(&h, "Edit").click();
        steps(&mut h, 3);
        // Found by their words, still in one row, and Undo works.
        let top = button(&h, "Control").rect().center().y;
        for word in ["Undo", "Delete", "Move right", "Wrap", "Save"] {
            let at = button(&h, word).rect().center().y;
            assert!((at - top).abs() < 1.0, "{word} in the row");
        }
        let save = button(&h, "Save").rect();
        assert!(save.right() <= 900.0, "Save is on screen");
        h.get_by_label("Open roughing valve command idle").click();
        steps(&mut h, 3);
        button(&h, "Delete").click();
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h).len(), 8);
        button(&h, "Undo").click();
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h).len(), 9);
    }

    // Insert points (Goal 14 step 14.6, D153).

    /// The insert points drawn under the node named `node` ("Sequence
    /// sequence"), by their numbers.
    fn marks_under(h: &Harness<'static, OperatorApp>, node: &str) -> Vec<usize> {
        (1..20)
            .filter(|n| {
                h.query_by_role_and_label(egui::Role::Button, &format!("{node} place {n}"))
                    .is_some()
            })
            .collect()
    }

    /// The kinds of the children of the draft's node at `path`, by child
    /// indexes from the root.
    fn kinds_at(h: &Harness<'static, OperatorApp>, path: &[usize]) -> Vec<String> {
        let draft = h.state().behaviors.draft().unwrap();
        let mut node = &draft.content().behavior.root;
        for n in path {
            node = &node.children.as_ref().unwrap()[*n];
        }
        node.children
            .iter()
            .flatten()
            .map(|c| c.kind.clone())
            .collect()
    }

    /// Press on `from` and move off it, so a drag has started.
    fn start_drag(h: &mut Harness<'static, OperatorApp>, from: egui::Pos2) {
        use egui::{Event, Modifiers, PointerButton};
        h.event(Event::PointerMoved(from));
        h.step();
        h.event(Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.step();
        for d in [4.0, 12.0, 20.0] {
            h.event(Event::PointerMoved(from + egui::vec2(d, d)));
            h.step();
        }
        steps(h, 2);
    }

    /// Move to `at` and let go.
    fn release_at(h: &mut Harness<'static, OperatorApp>, at: egui::Pos2) {
        use egui::{Event, Modifiers, PointerButton};
        h.event(Event::PointerMoved(at));
        h.step();
        h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        steps(h, 3);
    }

    #[test]
    fn an_armed_kind_is_put_at_a_mark_and_enter_puts_it_at_the_default() {
        for theme in ["dark", "light"] {
            let mut h = editing_as_admin(theme, "Chamber");
            button(&h, "New").click();
            steps(&mut h, 3);
            // Nothing armed: no marks.
            assert!(marks_under(&h, "Sequence sequence").is_empty());
            // Arm, Enter, arm, Enter: two children at the end, in order.
            h.get_by_label("Sequence sequence idle").click();
            steps(&mut h, 3);
            add_node(&mut h, "Leaf", "Wait");
            h.get_by_label("Sequence sequence idle").click();
            steps(&mut h, 3);
            add_node(&mut h, "Leaf", "Check");
            assert_eq!(kinds_at(&h, &[]), ["success", "wait", "check"]);
            // Armed, a sequence of three has four marks; a click on the
            // second puts the node between the first and second child,
            // selected, and disarms.
            h.get_by_label("Sequence sequence idle").click();
            steps(&mut h, 3);
            from_menu(&mut h, "Leaf", "Set state");
            assert_eq!(marks_under(&h, "Sequence sequence"), [1, 2, 3, 4]);
            button(&h, "Sequence sequence place 2").click();
            steps(&mut h, 3);
            assert_eq!(kinds_at(&h, &[]), ["success", "set_state", "wait", "check"]);
            h.get_by_label("Set state node");
            assert!(marks_under(&h, "Sequence sequence").is_empty(), "disarmed");
            // One Undo takes it out.
            button(&h, "Undo").click();
            steps(&mut h, 3);
            assert_eq!(kinds_at(&h, &[]), ["success", "wait", "check"]);
            // Esc disarms first, then clears the selection.
            h.get_by_label("Sequence sequence idle").click();
            steps(&mut h, 3);
            from_menu(&mut h, "Control", "Selector");
            assert!(!marks_under(&h, "Sequence sequence").is_empty());
            h.key_press(egui::Key::Escape);
            steps(&mut h, 3);
            assert!(marks_under(&h, "Sequence sequence").is_empty());
            assert!(h.state().behaviors.draft().unwrap().selected.is_some());
            h.key_press(egui::Key::Escape);
            steps(&mut h, 3);
            assert!(h.state().behaviors.draft().unwrap().selected.is_none());
            // Armed with nothing selected, a mark still places it; Enter
            // has no default.
            from_menu(&mut h, "Leaf", "Failure");
            h.key_press(egui::Key::Enter);
            steps(&mut h, 3);
            assert_eq!(kinds_at(&h, &[]).len(), 3);
            button(&h, "Sequence sequence place 1").click();
            steps(&mut h, 3);
            assert_eq!(kinds_at(&h, &[])[0], "failure");
            // Paste arms what was copied, and puts it at a mark.
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
            steps(&mut h, 3);
            button(&h, "Paste").click();
            steps(&mut h, 3);
            // The tree has grown past the canvas: Fit brings it in.
            button(&h, "Fit").click();
            steps(&mut h, 3);
            button(&h, "Sequence sequence place 5").click();
            steps(&mut h, 3);
            assert_eq!(
                kinds_at(&h, &[]),
                ["failure", "success", "wait", "check", "failure"]
            );
            button(&h, "Discard").click();
            steps(&mut h, 3);
            button(&h, "Discard changes").click();
            steps(&mut h, 3);
        }
    }

    #[test]
    fn a_node_dragged_onto_a_mark_moves_there_and_anywhere_else_goes_back() {
        let mut h = editing_as_admin("dark", "Chamber");
        button(&h, "Edit").click();
        steps(&mut h, 3);
        // A branch of its own: the roughing valve wrapped and titled.
        h.get_by_label("Open roughing valve command idle").click();
        steps(&mut h, 3);
        from_menu(&mut h, "Wrap", "Sequence");
        type_into(&mut h, "Node title", "Inner");
        h.key_press(egui::Key::Escape);
        steps(&mut h, 3);
        h.get_by_label("Inner sequence idle");
        let before = root_kinds(&h);
        // A drag shows where the node may go: never inside itself.
        let inner = h.get_by_label("Inner sequence idle").rect().center();
        start_drag(&mut h, inner);
        assert!(marks_under(&h, "Inner sequence").is_empty());
        assert!(!marks_under(&h, "Sequence sequence").is_empty());
        // Let go off a mark: it goes back.
        let away = h.get_by_label("Editing pump_down").rect().center();
        release_at(&mut h, away);
        assert_eq!(root_kinds(&h), before);
        assert!(marks_under(&h, "Sequence sequence").is_empty());
        // A node of another branch dragged onto a mark in it moves there.
        let close = h
            .get_by_label("Close roughing valve command idle")
            .rect()
            .center();
        start_drag(&mut h, close);
        assert_eq!(marks_under(&h, "Inner sequence"), [1, 2]);
        let mark = button(&h, "Inner sequence place 2").rect().center();
        release_at(&mut h, mark);
        assert_eq!(kinds_at(&h, &[2]), ["command", "command"]);
        assert_eq!(root_kinds(&h).len(), before.len() - 1);
        assert!(marks_under(&h, "Inner sequence").is_empty());
        // One Undo puts it back.
        button(&h, "Undo").click();
        steps(&mut h, 3);
        assert_eq!(root_kinds(&h), before);
    }

    #[test]
    fn duplicate_rename_and_delete_and_the_states() {
        let mut h = editing_as_admin("dark", "Chamber");
        button(&h, "Duplicate").click();
        steps(&mut h, 3);
        h.get_by_label("Editing pump_down_copy");
        // The owner's states: a new one is added with the draft.
        h.get_by_role_and_label(egui::Role::TextInput, "State name")
            .click();
        steps(&mut h, 2);
        h.get_by_role_and_label(egui::Role::TextInput, "State name")
            .type_text("baking");
        steps(&mut h, 3);
        button(&h, "Add state").click();
        steps(&mut h, 3);
        h.get_by_label(
            "vented, pumping_down, high_vacuum, venting, gas_starting, gas_flowing, \
             gas_stopping, gas_off, processing, process_aborted, leak_checking, \
             flow_checking, check_aborted, baking",
        );
        button(&h, "Save").click();
        steps(&mut h, 4);
        h.get_by_label("Saved chamber.pump_down_copy");
        h.get_by_label("pump_down_copy Idle").click();
        steps(&mut h, 3);

        button(&h, "Rename").click();
        steps(&mut h, 3);
        h.get_by_label("Rename pump_down_copy");
        h.get_by_role_and_label(egui::Role::TextInput, "New name")
            .click();
        steps(&mut h, 2);
        h.get_by_role_and_label(egui::Role::TextInput, "New name")
            .type_text("_fast");
        steps(&mut h, 3);
        button(&h, "Rename behavior").click();
        steps(&mut h, 4);
        h.get_by_label("Renamed chamber.pump_down_copy to pump_down_copy_fast");
        h.get_by_label("pump_down_copy_fast Idle");

        button(&h, "Delete").click();
        steps(&mut h, 3);
        h.get_by_label("Delete pump_down_copy_fast?");
        button(&h, "Delete behavior").click();
        steps(&mut h, 4);
        h.get_by_label("Deleted chamber.pump_down_copy_fast");
        assert!(h.query_by_label("pump_down_copy_fast Idle").is_none());

        // A behavior the tool runs cannot be deleted: the gateway says why,
        // naming the tool's behavior that needs it.
        h.get_by_label("vent Idle").click();
        steps(&mut h, 3);
        button(&h, "Delete").click();
        steps(&mut h, 3);
        button(&h, "Delete behavior").click();
        steps(&mut h, 4);
        h.get_by_label_contains("shut_down");
        h.get_by_label("vent Idle");
    }

    /// What is written for the trials (Goal 23) is shown, and a state that
    /// has a definition keeps its name.
    #[test]
    fn a_rest_and_the_definitions_are_shown_and_not_edited() {
        let mut h = editing_as_admin("dark", "Chamber");
        h.get_by_label("vent Idle").click();
        steps(&mut h, 3);
        button(&h, "Edit").click();
        steps(&mut h, 3);
        assert!(
            h.query_by_label("v_vent closed").is_none(),
            "closed at first"
        );
        h.get_by_label("What it leaves when it fails").click();
        steps(&mut h, 20);
        h.get_by_label("v_vent closed");
        h.get_by_label("rf off");
        h.get_by_label("What they mean: 6 said").click();
        steps(&mut h, 20);
        h.get_by_label("g_chamber above 700");
        h.get_all_by_label("Not said: it says what was done, which no reading shows")
            .next()
            .unwrap();
    }

    #[test]
    fn editing_needs_admin_and_says_so() {
        for theme in ["dark", "light"] {
            let mut h = demo_as(Session::login(vc_api::Level::Service), theme);
            open_behaviors(&mut h, "Chamber");
            for label in ["Edit", "New", "Duplicate", "Rename", "Delete"] {
                assert!(is_disabled(&button(&h, label)), "{label}");
            }
            hover_button(&mut h, "Edit");
            h.get_by_label("Needs Admin");
        }
    }

    #[test]
    fn a_number_typed_in_a_field_is_applied_on_enter_and_only_then() {
        let mut h = editing_as_admin("dark", "Chamber");
        button(&h, "Edit").click();
        steps(&mut h, 3);
        h.get_by_label("Sequence sequence idle").click();
        steps(&mut h, 3);
        add_node(&mut h, "Leaf", "Wait");
        h.get_by_label("Wait 1 s wait idle");
        let field = || egui::Role::SpinButton;
        // Type `digits` one key at a time into the field, as a person does.
        // "2" alone would be shorter than a cycle; nothing typed is applied
        // yet, so nothing is a problem.
        let type_in = |h: &mut Harness<'static, OperatorApp>, digits: &str| {
            h.get_by_role_and_label(field(), "Milliseconds").click();
            steps(h, 3);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            for digit in digits.chars() {
                h.get_by_role_and_label(field(), "Milliseconds")
                    .type_text(&digit.to_string());
                steps(h, 2);
                h.get_by_label("Wait 1 s wait idle");
                assert!(h.query_by_label_contains("wait problem").is_none());
            }
        };

        // Esc puts the number back.
        type_in(&mut h, "2500");
        h.key_press(egui::Key::Escape);
        steps(&mut h, 3);
        h.get_by_label("Wait 1 s wait idle");
        // So does clicking away, here into the title.
        type_in(&mut h, "2500");
        h.get_by_role_and_label(egui::Role::TextInput, "Node title")
            .click();
        steps(&mut h, 3);
        h.get_by_label("Wait 1 s wait idle");

        // Enter applies it, as one change that one Undo takes back.
        type_in(&mut h, "2500");
        h.key_press(egui::Key::Enter);
        steps(&mut h, 3);
        h.get_by_label("Wait 2.5 s wait idle");
        button(&h, "Undo").click();
        steps(&mut h, 3);
        h.get_by_label("Wait 1 s wait idle");
    }

    // The Recipe tab (Goal 9 step 9.7).

    /// A recipe behavior for the demo chamber with a parameter of each
    /// type in both lists. For the run: a base pressure to wait for, a
    /// time to settle, and the RF regulation. Per step: a time, an argon
    /// flow, an RF power, and whether the argon valve is open.
    const PROCESS: &str = r#"{ "name": "process", "title": "Process",
      "recipe": { "max_steps": 20,
        "run": [
          { "name": "base_pressure", "title": "Base pressure", "type": "float",
            "unit": "Torr", "min": 1e-6, "max": 1, "default": 5e-5 },
          { "name": "settle", "title": "Settle time", "type": "time", "min": 0.1, "max": 60,
            "default": 1 },
          { "name": "rf_mode", "title": "RF regulation", "type": "choice",
            "options": [ { "name": "forward", "title": "Forward" },
                         { "name": "load", "title": "Load" } ],
            "default": "forward" } ],
        "step": [
          { "name": "time", "title": "Step time", "type": "time", "min": 0.1, "max": 60,
            "default": 0.5 },
          { "name": "ar_flow", "title": "Ar flow", "type": "float", "unit": "sccm",
            "min": 5, "max": 150, "default": 50 },
          { "name": "rf_power", "title": "RF power", "type": "float", "unit": "W",
            "min": 10, "max": 600, "default": 100 },
          { "name": "argon", "title": "Argon valve", "type": "choice",
            "options": [ { "name": "open", "title": "Open" },
                         { "name": "closed", "title": "Closed" } ],
            "default": "open" } ] },
      "root": { "kind": "sequence", "children": [
        { "kind": "wait_until", "title": "Base pressure", "timeout_ms": 60000,
          "conditions": [ { "device": "g_chamber", "below": { "param": "base_pressure" } } ] },
        { "kind": "wait", "title": "Settle", "ms": { "param": "settle" } },
        { "kind": "selector", "children": [
          { "kind": "check", "conditions": [ { "param": "rf_mode", "is": "forward" } ] },
          { "kind": "check", "conditions": [ { "param": "rf_mode", "is": "load" } ] } ] },
        { "kind": "steps", "children": [ { "kind": "sequence", "children": [
          { "kind": "selector", "children": [
            { "kind": "sequence", "children": [
              { "kind": "check", "conditions": [ { "param": "argon", "is": "open" } ] },
              { "kind": "command", "commands": [
                { "device": "v_ar", "command": "valve.open", "until": "open" } ] } ] },
            { "kind": "sequence", "children": [
              { "kind": "check", "conditions": [ { "param": "argon", "is": "closed" } ] },
              { "kind": "command", "commands": [
                { "device": "v_ar", "command": "valve.close", "until": "closed" } ] } ] } ] },
          { "kind": "command", "title": "Set", "timeout_ms": 10000, "commands": [
            { "device": "mfc_ar", "command": "mfc.set_flow",
              "value": { "param": "ar_flow" }, "until": "controlling" },
            { "device": "rf", "command": "rf.set_power", "value": { "param": "rf_power" } } ] },
          { "kind": "wait", "ms": { "param": "time" } } ] } ] },
        { "kind": "command", "timeout_ms": 10000, "commands": [
          { "device": "mfc_ar", "command": "mfc.set_flow", "value": 0, "until": "idle" },
          { "device": "v_ar", "command": "valve.close", "until": "closed" } ] } ] } }"#;

    /// A valid recipe for [`PROCESS`]; the chamber in the tests sits at
    /// 1 mTorr, below its base pressure.
    const ETCH: &str = r#"{ "for": "chamber.process", "title": "Etch",
      "run": { "base_pressure": 0.01, "settle": 2, "rf_mode": "forward" },
      "steps": [
        { "name": "Strike", "time": 0.3, "ar_flow": 100, "rf_power": 50, "argon": "open" },
        { "name": "Etch", "time": 0.5, "ar_flow": 40, "rf_power": 300, "argon": "open" } ] }"#;

    /// The demo chamber's file with [`PROCESS`] in place of its own.
    fn process_chamber() -> String {
        let chamber = vc_config::DEMO_BEHAVIORS
            .iter()
            .find(|(owner, _)| *owner == "chamber")
            .unwrap()
            .1;
        let mut file: serde_json::Value = serde_json::from_str(chamber).unwrap();
        let process: serde_json::Value = serde_json::from_str(PROCESS).unwrap();
        // In place of the demo's own `process` (step 9.8), and the only
        // behavior with a recipe: without the flow checks (Goal 13).
        let behaviors = file["behaviors"].as_array_mut().unwrap();
        behaviors.retain(|b| b["name"] != "process" && b.get("recipe").is_none());
        behaviors.push(process);
        file.to_string()
    }

    /// The demo tool with [`PROCESS`] and `recipes`, as `session`, on the
    /// Recipe tab.
    fn recipes_as(
        session: Session,
        theme: &str,
        devices: &str,
        recipes: &[(&str, &str)],
    ) -> Harness<'static, OperatorApp> {
        let chamber = process_chamber();
        let mut a = demo_app_with(devices, &vc_config::DEMO_PUMPED, Some(&chamber), recipes);
        a.select_theme(theme);
        a.log_in(session);
        a.tab = Tab::Recipe;
        let mut h = harness(a);
        settle(&mut h, all_closed);
        pump(&mut h);
        h
    }

    fn recipe_file(h: &Harness<'static, OperatorApp>, name: &str) -> PathBuf {
        h.state()
            .gateway
            .recipes()
            .unwrap()
            .dir()
            .join(format!("{name}.json"))
    }

    fn spin<'h>(h: &'h Harness<'static, OperatorApp>, label: &'h str) -> egui_kittest::Node<'h> {
        h.get_by_role_and_label(egui::Role::TextInput, label)
    }

    /// Type `text` into the number field `label` and press Enter.
    fn enter(h: &mut Harness<'static, OperatorApp>, label: &str, text: &str) {
        spin(h, label).focus();
        steps(h, 2);
        spin(h, label).type_text(text);
        steps(h, 1);
        h.key_press(egui::Key::Enter);
        steps(h, 3);
    }

    #[test]
    fn as_viewer_recipes_are_listed_and_read_and_each_action_says_what_it_needs() {
        let bad = ETCH.replace(r#""rf_power": 300"#, r#""rf_power": 800"#);
        for theme in ["dark", "light"] {
            let mut h = recipes_as(
                Session::nobody(),
                theme,
                vc_config::DEMO_DEVICES,
                &[("etch", ETCH), ("bad", &bad)],
            );
            h.get_by_label("Recipe (1 invalid)");
            h.get_by_label("Recipes");
            h.get_by_label("chamber.process");
            // One line each; an invalid one marked, the reason on hover.
            h.get_by_label("invalid");
            assert!(is_disabled(&button(&h, "New")));
            button(&h, "etch").click();
            steps(&mut h, 3);
            h.get_by_label("Recipe etch, for chamber.process");
            h.get_by_label("Run parameters");
            h.get_by_label("RF regulation");
            h.get_by_label("Forward");
            h.get_by_label("Strike");
            h.get_by_label("100 sccm");
            h.get_by_label("0.5 s");
            h.get_by_label("5 to 150 sccm");
            h.get_by_label("0.01 Torr");
            h.get_by_label("Settle time");
            for action in ["Edit", "Copy", "Rename", "Delete"] {
                assert!(is_disabled(&button(&h, action)), "{action}");
            }
            hover_button(&mut h, "Edit");
            h.get_by_label("Needs Process");

            // The invalid one: its cell marked with the reason.
            button(&h, "bad").click();
            steps(&mut h, 3);
            h.get_by_label("800 W");
            h.get_by_label("800 W is above 600 W");
        }
    }

    #[test]
    fn a_recipe_made_from_new_with_steps_copied_moved_and_removed_is_saved_and_runs() {
        for theme in ["dark", "light"] {
            let mut h = recipes_as(
                Session::login(vc_api::Level::Process),
                theme,
                vc_config::DEMO_DEVICES,
                &[],
            );
            h.get_by_label("No recipes yet.");
            button(&h, "New").click();
            steps(&mut h, 3);
            h.get_by_label("New recipe");
            button(&h, "Make recipe").click();
            steps(&mut h, 3);
            h.get_by_label("Editing new_recipe");
            h.get_by_label("Recipe (editing)");
            // One step of defaults.
            assert_eq!(
                h.get_all_by_role(egui::Role::TextInput).count(),
                8,
                "title, note, two run values, the step's name and its three values; \
                 the choices are lists"
            );
            assert!(is_disabled(&button(&h, "Copy step")), "no step chosen");

            // Step 2, a copy of it, moved left, then removed: two steps.
            button(&h, "Add step").click();
            steps(&mut h, 3);
            enter(&mut h, "Ar flow, step 2", "120");
            button(&h, "Copy step").click();
            steps(&mut h, 3);
            assert_eq!(h.get_all_by_role(egui::Role::TextInput).count(), 4 + 3 * 4);
            button(&h, "Move left").click();
            steps(&mut h, 3);
            let names = |h: &Harness<'static, OperatorApp>| -> Vec<String> {
                let draft = h.state().recipes.draft_content().unwrap();
                draft.steps.iter().map(|s| s.name.clone()).collect()
            };
            assert_eq!(names(&h), ["Step 1", "Step 2 copy", "Step 2"]);
            button(&h, "Remove step").click();
            steps(&mut h, 3);
            assert_eq!(names(&h), ["Step 1", "Step 2"]);
            // And a third, by copying.
            enter(&mut h, "Step time, step 2", "0.3");
            button(&h, "Copy step").click();
            steps(&mut h, 3);
            assert_eq!(names(&h), ["Step 1", "Step 2", "Step 2 copy"]);
            // The tests' chamber sits at 1 mTorr.
            enter(&mut h, "Base pressure", "0.01");
            enter(&mut h, "Settle time", "0.2");
            button(&h, "Save").click();
            steps(&mut h, 4);
            h.get_by_label("Saved new_recipe");
            assert!(h.query_by_label("Recipe (editing)").is_none());
            let written = std::fs::read_to_string(recipe_file(&h, "new_recipe")).unwrap();
            let def = vc_config::parse_recipe(&written).unwrap();
            assert_eq!(def.steps.len(), 3);
            assert_eq!(
                def.steps[2].cell("ar_flow"),
                Some(&vc_config::RecipeCell::Number(120.0))
            );
            let saves = h
                .state()
                .gateway
                .entries()
                .iter()
                .filter(|e| e.to_json().contains("recipe.save"))
                .count();
            assert_eq!(saves, 1, "the log has the save");

            // It runs, and its column is marked as each step runs.
            let (system, behavior) = {
                let d = h.state().gateway.description();
                let (o, chamber) = d
                    .owners
                    .iter()
                    .enumerate()
                    .find(|(_, o)| o.name == "chamber")
                    .unwrap();
                let b = chamber
                    .behaviors
                    .iter()
                    .position(|b| b.name == "process")
                    .unwrap();
                let _ = o;
                (chamber.owner, vc_api::behavior::BehaviorId(b as u8))
            };
            let vc_api::behavior::Owner::System(n) = system else {
                panic!("a system");
            };
            let service = Session::login(vc_api::Level::Service);
            let app = h.state_mut();
            app.gateway
                .submit(
                    &service,
                    None,
                    Command::System {
                        system: n,
                        mode: vc_api::behavior::Mode::Behavior,
                    },
                )
                .unwrap();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
            });
            h.state_mut()
                .gateway
                .start_recipe(&service, None, system, behavior, "new_recipe", &[])
                .unwrap();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").step == Some(1)
            });
            steps(&mut h, 2);
            h.get_by_label_contains("Running in chamber: step 2 of 3");
            // In the list, and on the column.
            assert_eq!(h.get_all_by_label("running").count(), 2);
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Succeeded
            });
        }
    }

    #[test]
    fn a_behavior_with_no_recipe_does_not_mark_the_last_recipe_running() {
        use vc_api::behavior::{BehaviorAction, BehaviorId, Mode, Owner, RunStatus};
        let mut h = recipes_as(
            Session::login(vc_api::Level::Service),
            "dark",
            vc_config::DEMO_DEVICES,
            &[("etch", ETCH)],
        );
        let (owner, of) = {
            let d = h.state().gateway.description();
            let chamber = d.owners.iter().find(|o| o.name == "chamber").unwrap();
            let of = |name: &str| {
                let b = chamber.behaviors.iter().position(|b| b.name == name);
                BehaviorId(u8::try_from(b.unwrap()).unwrap())
            };
            (chamber.owner, of("process"))
        };
        let Owner::System(n) = owner else {
            panic!("a system");
        };
        let service = Session::login(vc_api::Level::Service);
        let to_behavior = Command::System {
            system: n,
            mode: Mode::Behavior,
        };
        h.state_mut()
            .gateway
            .submit(&service, None, to_behavior)
            .unwrap();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").mode == Mode::Behavior
        });
        let stop = |behavior| Command::Behavior {
            owner,
            behavior,
            action: BehaviorAction::Halt,
            recipe: None,
        };
        // On the recipe: marked running in the list.
        h.state_mut()
            .gateway
            .start_recipe(&service, None, owner, of, "etch", &[])
            .unwrap();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            let s = owner_status(a, "chamber");
            s.run == RunStatus::Running && s.recipe.is_some()
        });
        steps(&mut h, 2);
        assert_eq!(h.get_all_by_label("running").count(), 1);
        h.state_mut()
            .gateway
            .submit(&service, None, stop(of))
            .unwrap();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").run != RunStatus::Running
        });

        // Then the tool runs it on a behavior that takes none, as
        // `prepare` runs the pump-down: the recipe is not running.
        let prepare = {
            let d = h.state().gateway.description();
            let tool = d.owners.iter().find(|o| o.owner == Owner::Tool).unwrap();
            let b = tool.behaviors.iter().position(|b| b.name == "prepare");
            BehaviorId(u8::try_from(b.unwrap()).unwrap())
        };
        let start = Command::Behavior {
            owner: Owner::Tool,
            behavior: prepare,
            action: BehaviorAction::Start,
            recipe: None,
        };
        h.state_mut().gateway.submit(&service, None, start).unwrap();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "chamber").run == RunStatus::Running
        });
        steps(&mut h, 2);
        assert_eq!(h.query_all_by_label("running").count(), 0);
        let stop = Command::Behavior {
            owner: Owner::Tool,
            behavior: prepare,
            action: BehaviorAction::Halt,
            recipe: None,
        };
        h.state_mut().gateway.submit(&service, None, stop).unwrap();
    }

    #[test]
    fn a_value_out_of_range_blocks_save_with_why_and_ask_and_undo_work() {
        for theme in ["dark", "light"] {
            let mut h = recipes_as(
                Session::login(vc_api::Level::Process),
                theme,
                vc_config::DEMO_DEVICES,
                &[("etch", ETCH)],
            );
            button(&h, "etch").click();
            steps(&mut h, 3);
            button(&h, "Edit").click();
            steps(&mut h, 3);
            h.get_by_label("Editing etch");
            assert!(is_disabled(&button(&h, "Save")), "nothing changed");
            assert!(
                is_disabled(&h.get_by_label("Ask at run")),
                "no value chosen"
            );
            enter(&mut h, "RF power, step 2", "800");
            h.get_by_label("800 W is above 600 W");
            assert!(is_disabled(&button(&h, "Save")));
            hover_button(&mut h, "Save");
            assert!(
                h.query_all_by_label_contains("step 2 (Etch): rf_power 800 W is above 600 W")
                    .next()
                    .is_some()
            );
            // Undo puts it back.
            button(&h, "Undo").click();
            steps(&mut h, 3);
            assert!(h.query_by_label("800 W is above 600 W").is_none());
            assert!(is_disabled(&button(&h, "Save")), "back as opened");

            // Text that is not a number stays, marked; Esc puts the value
            // back.
            enter(&mut h, "RF power, step 2", "lots");
            h.get_by_label("not a number");
            h.key_press(egui::Key::Escape);
            steps(&mut h, 3);
            assert!(h.query_by_label("not a number").is_none());
            assert!(is_disabled(&button(&h, "Save")), "nothing was applied");
            assert!(!h.state().recipes.draft_changed());

            // Ask at run, on the step time of step 1.
            spin(&h, "Step time, step 1").focus();
            steps(&mut h, 3);
            h.key_press(egui::Key::Escape);
            steps(&mut h, 2);
            h.get_by_label("Ask at run").click();
            steps(&mut h, 3);
            h.get_by_label("ask");
            button(&h, "Save").click();
            steps(&mut h, 4);
            h.get_by_label("Saved etch");
            let def =
                vc_config::parse_recipe(&std::fs::read_to_string(recipe_file(&h, "etch")).unwrap())
                    .unwrap();
            assert!(def.steps[0].cell("time").unwrap().is_ask());
            // Shown in the saved recipe too.
            h.get_by_label("ask");
        }
    }

    #[test]
    fn the_notice_names_an_added_and_a_removed_parameter_and_a_narrowed_device() {
        // Saved before `rf_power` was in the shape, with `bias` since gone.
        let old = r#"{ "for": "chamber.process", "run": { "rf_mode": "load" },
          "steps": [ { "name": "Strike", "time": 0.3, "ar_flow": 100, "bias": 5 } ] }"#;
        // `mfc_ar` lowered to 80 sccm: 100 no longer fits.
        let devices = vc_config::DEMO_DEVICES.replace("full_scale = 200.0", "full_scale = 80.0");
        for theme in ["dark", "light"] {
            let mut h = recipes_as(
                Session::login(vc_api::Level::Process),
                theme,
                &devices,
                &[("old", old)],
            );
            h.get_by_label("Recipe (1 invalid)");
            button(&h, "old").click();
            steps(&mut h, 3);
            h.get_by_label("The behavior changed since this recipe was saved:");
            h.get_by_label("RF power was added, set to 100 W");
            h.get_by_label("bias is no longer part of this behavior and will be removed");
            h.get_by_label("removed at the save");
            // The new row shows its default, marked.
            h.get_by_label("100 W");
            // The narrowed device is named on the cell.
            h.get_by_label("100 sccm is above 80 sccm, what `chamber.mfc_ar` takes");

            // Saved with a flow that fits, it is valid again.
            button(&h, "Edit").click();
            steps(&mut h, 3);
            enter(&mut h, "Ar flow, step 1", "70");
            assert!(!is_disabled(&button(&h, "Save")));
            button(&h, "Save").click();
            steps(&mut h, 4);
            h.get_by_label("Saved old");
            h.get_by_label("Recipe");
            assert!(
                h.query_by_label("The behavior changed since this recipe was saved:")
                    .is_none()
            );
            let def =
                vc_config::parse_recipe(&std::fs::read_to_string(recipe_file(&h, "old")).unwrap())
                    .unwrap();
            assert!(def.steps[0].cell("bias").is_none());
            assert_eq!(
                def.steps[0].cell("rf_power"),
                Some(&vc_config::RecipeCell::Number(100.0))
            );
        }
    }

    // The Behaviors tab and the demo's recipes (Goal 9 step 9.8).

    /// The demo's `process` with short times, for a test that runs it.
    const QUICK_ETCH: &str = r#"{ "for": "chamber.process", "title": "Quick etch",
      "run": { "base_pressure": 5e-5, "settle": 1, "rf_mode": "load", "strike_time": 2 },
      "steps": [
        { "name": "Strike", "time": 1, "ar_flow": 100, "o2_flow": 5, "pressure": 20,
          "rf_power": 50, "plasma": "on",
          "match_start": "auto", "strike_pressure": 20, "strike_load": 50, "strike_tune": 50 },
        { "name": "Etch", "time": 1, "ar_flow": 100, "o2_flow": 20, "pressure": 20,
          "rf_power": 300, "plasma": "on",
          "match_start": "auto", "strike_pressure": 20, "strike_load": 50, "strike_tune": 50 } ] }"#;

    /// 20 mTorr on the throttle valve's 0 to 1000 mTorr transducer, raw.
    const APC_20_MTORR: i32 = 655;

    /// The demo tool, its own behaviors and `recipes`, the chamber held at
    /// 1e-5 Torr (1 V), below the base pressure, and the throttle valve's
    /// transducer at 20 mTorr, the process pressure of these tests' recipes
    /// (the simulator's chamber is still at atmosphere), on the Behaviors
    /// tab's chamber.
    fn demo_recipes_as(
        session: Session,
        theme: &str,
        recipes: &[(&str, &str)],
    ) -> Harness<'static, OperatorApp> {
        let mut a = demo_app_with(
            vc_config::DEMO_DEVICES,
            &[
                ("ai.ch1.value", 3277),
                ("ai.ch2.value", 13107),
                ("di.ch7", 1),
                ("di.ch8", 0),
                ("ai_apc.pressure", APC_20_MTORR),
                // The 1 Torr manometer at 1 mTorr: under the gases' ceiling.
                ("ai_ll.ch2.value", 33),
            ],
            None,
            recipes,
        );
        a.select_theme(theme);
        a.log_in(session);
        let mut h = harness(a);
        settle(&mut h, all_closed);
        pump(&mut h);
        open_behaviors(&mut h, "Chamber");
        h
    }

    /// With no device selected, the Manual tab's right side is the
    /// system's: its mode, state, Start, Abort, Retry, Halt, what it runs,
    /// and its behaviors. A device's tray takes its place, and the mode
    /// and state go back above the canvas.
    #[test]
    fn with_no_device_selected_the_manual_tab_shows_the_systems_behaviors() {
        for theme in ["dark", "light"] {
            let mut h = demo_recipes_as(
                Session::login(vc_api::Level::Service),
                theme,
                &[("quick_etch", QUICK_ETCH)],
            );
            button(&h, "Manual").click();
            steps(&mut h, 2);
            button(&h, "Chamber").click();
            steps(&mut h, 3);
            // Once each: in the panel, not above the canvas too.
            assert_eq!(h.query_all_by_label("Behavior mode").count(), 1);
            assert_eq!(h.query_all_by_label_contains("State: ").count(), 1);
            h.get_by_label("pump_down Idle");
            for b in ["Abort", "Retry", "Halt"] {
                assert!(is_disabled(&button(&h, b)), "{b}: nothing runs");
            }
            button(&h, "Behavior mode").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
            });
            // A start on a recipe opens the picker.
            h.get_by_label("process Idle").click();
            steps(&mut h, 3);
            button(&h, "Start").click();
            steps(&mut h, 3);
            h.get_by_label("Start Run process");
            button(&h, "quick_etch").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Running
            });
            steps(&mut h, 3);
            h.get_by_label("process Running");
            h.get_by_label("Run process");
            assert!(!is_disabled(&button(&h, "Abort")));
            assert!(!is_disabled(&button(&h, "Halt")));
            button(&h, "Abort").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                !owner_status(a, "chamber").run.is_active()
            });
            // A device's tray in its place; the mode and state above.
            h.get_by_label("chamber.v_rough Closed").click();
            steps(&mut h, 3);
            assert!(h.query_by_label("pump_down Idle").is_none());
            assert_eq!(h.query_all_by_label("Behavior mode").count(), 1);
            assert_eq!(h.query_all_by_label_contains("State: ").count(), 1);
        }
    }

    #[test]
    fn start_on_process_lists_its_recipes_and_runs_the_one_chosen_step_by_step() {
        let bad = QUICK_ETCH.replace(r#""rf_power": 300"#, r#""rf_power": 800"#);
        for theme in ["dark", "light"] {
            let mut h = demo_recipes_as(
                Session::login(vc_api::Level::Service),
                theme,
                &[("quick_etch", QUICK_ETCH), ("too_hot", &bad)],
            );
            h.get_by_label("process Idle").click();
            steps(&mut h, 3);
            button(&h, "Behavior mode").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
            });
            button(&h, "Start").click();
            steps(&mut h, 3);
            h.get_by_label("Start Run process");
            h.get_by_label("Choose a recipe for chamber.process:");
            assert!(is_disabled(&button(&h, "too_hot")), "invalid");
            h.get_by_label("invalid");
            button(&h, "quick_etch").click();
            steps(&mut h, 3);
            assert!(h.query_by_label("Start Run process").is_none(), "closed");
            // The step's wait: its time is counted from there.
            let wait = {
                let d = h.state().gateway.description();
                let chamber = d.owners.iter().find(|o| o.name == "chamber").unwrap();
                let process = chamber
                    .behaviors
                    .iter()
                    .find(|b| b.name == "process")
                    .unwrap();
                process.nodes.iter().position(|t| t == "Step time").unwrap()
            };
            let waiting = move |a: &OperatorApp| {
                owner_status(a, "chamber").nodes[wait] == vc_bt::NodeStatus::Running
            };
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").step == Some(0)
            });
            steps(&mut h, 2);
            // The header: the recipe and the step, setting up until the
            // flows settle and RF is on.
            assert!(
                h.query_all_by_label_contains("quick_etch · step 1 of 2: Strike (")
                    .next()
                    .is_some(),
                "the header says the recipe and the step"
            );
            if !waiting(h.state()) {
                assert!(
                    h.query_all_by_label_contains("(setting up ")
                        .next()
                        .is_some()
                );
            }
            settle_within(&mut h, BEHAVIOR_WAIT, waiting);
            steps(&mut h, 1);
            assert!(h.query_all_by_label_contains(" / 1 s)").next().is_some());
            // And the Manual tab, beside the chamber's state.
            button(&h, "Manual").click();
            steps(&mut h, 3);
            h.get_by_label("Run process");
            assert!(h.query_all_by_label_contains("Running ").next().is_some());
            assert!(
                h.query_all_by_label_contains("quick_etch · step")
                    .next()
                    .is_some()
            );
            button(&h, "Behaviors").click();
            steps(&mut h, 3);
            // Load regulation, from the run parameter.
            assert_eq!(rf(h.state()).unwrap().mode, vc_device::RfMode::Load);
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Succeeded
            });
            let status = owner_status(h.state(), "chamber");
            assert_eq!(status.failure, None);
            assert!(!rf(h.state()).unwrap().rf_on, "RF off at the end");
            let log: Vec<String> = h
                .state()
                .gateway
                .entries()
                .iter()
                .map(|e| e.to_json())
                .collect();
            assert!(log.iter().any(|l| l.contains("\"recipe\":\"quick_etch\"")));
            assert_eq!(
                log.iter()
                    .filter(|l| l.contains("\"kind\":\"step\""))
                    .count(),
                2
            );
        }
    }

    #[test]
    fn the_tools_run_recipe_lists_the_recipes_of_what_it_runs() {
        let mut h = demo_recipes_as(
            Session::login(vc_api::Level::Service),
            "dark",
            &vc_config::DEMO_RECIPES,
        );
        button(&h, "Tool").click();
        steps(&mut h, 3);
        h.get_by_label("run_recipe Idle").click();
        steps(&mut h, 3);
        button(&h, "Start").click();
        steps(&mut h, 3);
        h.get_by_label("Start Run a recipe");
        h.get_by_label("Choose a recipe for chamber.process:");
        assert!(!is_disabled(&button(&h, "oxide_etch")));
        assert!(!is_disabled(&button(&h, "descum")));
        // oxide_etch's Etch time is asked at run (D100).
        h.get_by_label("1 asked at run");
        button(&h, "Cancel").click();
        steps(&mut h, 3);
        assert!(h.query_by_label("Start Run a recipe").is_none());
    }

    #[test]
    fn a_value_field_takes_a_parameter_and_the_shape_is_shown() {
        let mut h = demo_recipes_as(Session::login(vc_api::Level::Admin), "dark", &[]);
        // Tall enough for the wait's fields and their list under the
        // recipe shape and the palette.
        h.set_size(egui::Vec2::new(1200.0, 2000.0));
        h.get_by_label("process Idle").click();
        steps(&mut h, 3);
        button(&h, "Edit").click();
        steps(&mut h, 3);
        h.get_by_label("Recipe shape");
        h.get_by_label("  Ar flow: number, 5 to 150 sccm, default 50");
        h.get_by_label("  Plasma: one of On, Off, default on");
        h.get_by_label("For each step, up to 20 steps:");
        // The step's wait reads the step time; set to a number, the
        // parameter is read by no node and the draft says so.
        h.get_by_label("Step time wait idle").click();
        steps(&mut h, 3);
        // On a parameter, the list is the field: "Milliseconds" names it.
        h.get_by_role_and_label(egui::Role::ComboBox, "Milliseconds")
            .click();
        steps(&mut h, 3);
        h.get_by_label("a number").click();
        steps(&mut h, 3);
        assert!(is_disabled(&button(&h, "Save")));
        hover_button(&mut h, "Save");
        assert!(h.query_all_by_label_contains("`time`").next().is_some());
        // And back to the parameter.
        h.get_by_label("Wait from").click();
        steps(&mut h, 3);
        h.get_by_label("Step time").click();
        steps(&mut h, 3);
        assert!(
            is_disabled(&button(&h, "Save")),
            "as opened: nothing to save"
        );
        // `steps` can be added to a behavior with step parameters.
        h.get_by_label("Recipe steps steps idle").click();
        steps(&mut h, 3);
        button(&h, "Wrap").click();
        steps(&mut h, 2);
        assert!(!is_disabled(&button(&h, "Steps")));
    }

    // The Run tab in run mode (Goal 10 step 10.5).

    /// The demo tool with its recipes and run screen, both systems in
    /// Behavior, `session` at the station, on the Run tab.
    fn run_tab_as(session: Session, theme: &str) -> Harness<'static, OperatorApp> {
        run_tab_sized(session, theme, 1200.0)
    }

    /// [`run_tab_as`] in a window `width` points wide.
    fn run_tab_sized(session: Session, theme: &str, width: f32) -> Harness<'static, OperatorApp> {
        run_tab_with(session, theme, width, None)
    }

    /// [`run_tab_sized`], with `chamber` in place of the demo chamber's
    /// behavior file.
    fn run_tab_with(
        session: Session,
        theme: &str,
        width: f32,
        chamber: Option<&str>,
    ) -> Harness<'static, OperatorApp> {
        let mut a = demo_app_with(
            vc_config::DEMO_DEVICES,
            &[("ai.ch1.value", 3277), ("ai.ch2.value", 13107)],
            chamber,
            &vc_config::DEMO_RECIPES,
        );
        a.select_theme(theme);
        let service = Session::login(vc_api::Level::Service);
        for system in 0..2 {
            a.gateway
                .submit(
                    &service,
                    None,
                    Command::System {
                        system,
                        mode: vc_api::behavior::Mode::Behavior,
                    },
                )
                .unwrap();
        }
        a.log_in(session);
        a.tab = Tab::Run;
        let mut h = Harness::builder()
            .with_size(egui::Vec2::new(width, 1500.0))
            .build_ui_state(|ui, app: &mut OperatorApp| app.show(ui), a);
        settle(&mut h, |a| {
            all_closed(a)
                && a.snapshot.owners.len() == 3
                && a.snapshot
                    .owners
                    .iter()
                    .skip(1)
                    .all(|o| o.mode == vc_api::behavior::Mode::Behavior)
        });
        h
    }

    /// The text of `label`'s button's tooltip, once hovered.
    fn disabled_reason(h: &mut Harness<'static, OperatorApp>, label: &str, says: &str) {
        assert!(is_disabled(&button(h, label)), "{label} is greyed");
        hover_button(h, label);
        h.get_by_label_contains(says);
    }

    #[test]
    fn as_operator_a_button_starts_its_behavior_and_is_its_abort() {
        for theme in ["dark", "light"] {
            let mut h = run_tab_as(Session::login(vc_api::Level::Operator), theme);
            h.get_by_label("Run canvas");
            assert!(!is_disabled(&button(&h, "Prepare")));
            button(&h, "Prepare").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
            });
            let record = h.state().gateway.records().back().unwrap().clone();
            assert_eq!(record.command, Some(vc_api::registry::RUN_START));
            assert_eq!(record.tab, Some(vc_gateway::Tab::Run));
            // The button is now the behavior's Abort, and the status line
            // shows the run.
            h.get_by_label_contains("Status tool");
            h.get_by_label_contains("Prepare: Running");
            // Shut down is the tool's too: busy.
            disabled_reason(&mut h, "Shut down", "Tool is running Prepare");
            // It pumps down first, which cannot be interrupted (Goal 11).
            disabled_reason(&mut h, "Abort Prepare", "cannot be interrupted");
            halt_tool(&mut h);
            assert!(!is_disabled(&button(&h, "Prepare")));
            // Shut down aborts: the tool waits for the chamber's vent to
            // close its vent valve, then ends Aborted.
            button(&h, "Shut down").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
            });
            steps(&mut h, 3);
            button(&h, "Abort Shut down").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "tool").run == vc_api::behavior::RunStatus::Aborted
            });
            let record = h.state().gateway.records().back().unwrap().clone();
            assert_eq!(record.command, Some(vc_api::registry::RUN_ABORT));
            assert!(!is_disabled(&button(&h, "Shut down")));
        }
    }

    /// Halt the tool's behavior from the Behaviors tab's level, as a
    /// person at Service would, and wait for it to end.
    fn halt_tool(h: &mut Harness<'static, OperatorApp>) {
        let behavior = owner_status(h.state(), "tool").behavior.unwrap();
        let halt = Command::Behavior {
            owner: vc_api::behavior::Owner::Tool,
            behavior,
            action: vc_api::behavior::BehaviorAction::Halt,
            recipe: None,
        };
        let service = Session::login(vc_api::Level::Service);
        h.state_mut().gateway.submit(&service, None, halt).unwrap();
        settle_within(h, BEHAVIOR_WAIT, |a| {
            !owner_status(a, "tool").run.is_active()
        });
    }

    #[test]
    fn as_viewer_the_screen_is_shown_and_each_button_says_what_it_needs() {
        for theme in ["dark", "light"] {
            let mut h = run_tab_as(Session::nobody(), theme);
            for label in ["Prepare", "Shut down", "Pump down", "Clean"] {
                assert!(is_disabled(&button(&h, label)), "{label}");
            }
            disabled_reason(&mut h, "Prepare", "Needs Operator");
            h.get_by_label("Chamber pressure");
            h.get_by_label("Ar flow");
            h.get_by_label_contains("Status chamber");
        }
    }

    #[test]
    fn a_system_behavior_in_manual_is_greyed_and_says_so() {
        let mut h = run_tab_as(Session::login(vc_api::Level::Operator), "dark");
        let service = Session::login(vc_api::Level::Service);
        let system = 1;
        h.state_mut()
            .gateway
            .submit(
                &service,
                None,
                Command::System {
                    system,
                    mode: vc_api::behavior::Mode::Manual,
                },
            )
            .unwrap();
        settle(&mut h, |a| {
            owner_status(a, "loadlock").mode == vc_api::behavior::Mode::Manual
        });
        disabled_reason(&mut h, "Pump down", "is in Manual");
        h.get_by_label_contains("· Manual");
    }

    #[test]
    fn the_recipe_button_runs_its_recipe() {
        let mut h = run_tab_as(Session::login(vc_api::Level::Operator), "dark");
        button(&h, "Clean").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
        });
        let record = h.state().gateway.records().back().unwrap().clone();
        assert_eq!(record.command, Some(vc_api::registry::RUN_START));
        assert_eq!(record.recipe.as_ref().unwrap().name, "descum");
        button(&h, "Abort Clean");
    }

    #[test]
    fn the_selector_says_choose_a_recipe_until_one_is_chosen() {
        let mut h = run_tab_as(Session::login(vc_api::Level::Operator), "dark");
        disabled_reason(&mut h, "Run a recipe", "choose a recipe");
        h.get_by_role(egui::Role::ComboBox).click();
        steps(&mut h, 3);
        button(&h, "oxide_etch").click();
        steps(&mut h, 3);
        assert!(!is_disabled(&button(&h, "Run a recipe")));
        button(&h, "Run a recipe").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
        });
        let record = h.state().gateway.records().back().unwrap().clone();
        assert_eq!(record.recipe.as_ref().unwrap().name, "oxide_etch");
        // Locked on the recipe running.
        let list = h.get_by_role(egui::Role::ComboBox);
        assert!(is_disabled(&list));
    }

    #[test]
    fn an_object_whose_recipe_has_gone_is_greyed_and_the_rest_works() {
        let mut h = run_tab_as(Session::login(vc_api::Level::Operator), "dark");
        let dir = h.state().gateway.recipes().unwrap().dir().to_owned();
        std::fs::remove_file(dir.join("descum.json")).unwrap();
        let behaviors = h.state().gateway.library().unwrap().behaviors().clone();
        h.state_mut()
            .gateway
            .set_recipes(vc_gateway::RecipeLibrary::load(&dir, &behaviors));
        steps(&mut h, 3);
        disabled_reason(&mut h, "Clean", "there is no recipe `descum`");
        assert!(!is_disabled(&button(&h, "Prepare")));
    }

    #[test]
    fn the_variable_table_shows_readings_in_their_units() {
        let h = run_tab_as(Session::login(vc_api::Level::Operator), "dark");
        for name in [
            "Name",
            "Setpoint",
            "Readback",
            "Chamber pressure",
            "RF power",
        ] {
            h.get_by_label(name);
        }
        // Chamber and foreline pressures as the Manual canvas shows them
        // (held at 1 V and 10 mTorr), the gases in sccm, RF in W; no
        // setpoint for a gauge.
        h.get_by_label("1.00e-5 Torr");
        h.get_by_label("10.0 mTorr");
        assert_eq!(h.get_all_by_label("—").count(), 2);
        assert_eq!(h.get_all_by_label("0.00 sccm").count(), 4);
        assert_eq!(h.get_all_by_label("0.00 W").count(), 2);
    }

    #[test]
    fn a_tool_without_a_run_screen_says_so() {
        let mut h = harness(app(None, Some("dark")));
        h.state_mut().tab = Tab::Run;
        steps(&mut h, 3);
        h.get_by_label("This tool has no run screen.");
    }

    // Asked values on the Run tab and in a window (Goal 10 step 10.6).

    /// Choose `recipe` in the demo screen's recipe selector.
    fn choose(h: &mut Harness<'static, OperatorApp>, recipe: &str) {
        h.get_by_role(egui::Role::ComboBox).click();
        steps(h, 3);
        button(h, recipe).click();
        steps(h, 3);
    }

    /// The last record's asked values: each value and whether it was typed.
    fn last_asked(h: &Harness<'static, OperatorApp>) -> Vec<(f64, bool)> {
        let record = h.state().gateway.records().back().unwrap().clone();
        record
            .recipe
            .unwrap()
            .asked
            .iter()
            .map(|a| match a.asked.value {
                vc_config::RecipeCell::Number(v) => (v, a.typed),
                _ => panic!("a number"),
            })
            .collect()
    }

    #[test]
    fn asked_values_in_the_selectors_table_are_checked_kept_and_locked() {
        for theme in ["dark", "light"] {
            let mut h = run_tab_as(Session::login(vc_api::Level::Operator), theme);
            h.get_by_label("Choose a recipe to see its asked values.");
            choose(&mut h, "oxide_etch");
            h.get_by_label("1 asked value");
            h.get_by_label("1 to 3600 s");
            // Out of range: marked, and the button says why.
            enter(&mut h, "Step time, step 2", "4000");
            h.get_by_label("4000 s is above 3600 s");
            disabled_reason(
                &mut h,
                "Run a recipe",
                "step 2 (Etch): time 4000 s is above 3600 s",
            );
            enter(&mut h, "Step time, step 2", "45");
            assert!(!is_disabled(&button(&h, "Run a recipe")));
            // Another recipe and back: the default again.
            choose(&mut h, "descum");
            h.get_by_label("No values are asked at run.");
            choose(&mut h, "oxide_etch");
            assert!(
                spin(&h, "Step time, step 2")
                    .value()
                    .is_some_and(|v| v == "60")
            );
            enter(&mut h, "Step time, step 2", "45");
            button(&h, "Run a recipe").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
            });
            let record = h.state().gateway.records().back().unwrap().clone();
            assert_eq!(record.command, Some(vc_api::registry::RUN_START));
            assert_eq!(last_asked(&h), [(45.0, true)]);
            // Locked: what the run was started with, and no field.
            assert!(
                h.query_by_role_and_label(egui::Role::TextInput, "Step time, step 2")
                    .is_none()
            );
            h.get_by_label("45 s");
            // Kept for the next run (D111). The tool pumps down first,
            // which cannot be interrupted (Goal 11): halted here.
            disabled_reason(&mut h, "Abort Run a recipe", "cannot be interrupted");
            halt_tool(&mut h);
            assert!(
                spin(&h, "Step time, step 2")
                    .value()
                    .is_some_and(|v| v == "45")
            );
        }
    }

    /// A chamber behavior that holds at once, with one retry, and whose
    /// `on_abort` takes a while (Goal 11).
    const HOLDING: &str = r#"{
      "name": "holding", "title": "Holding",
      "root": { "kind": "hold", "title": "Hold", "max_retries": 1,
        "child": { "kind": "failure", "title": "Fails" },
        "on_hold": { "kind": "success", "title": "Ready" } },
      "on_abort": { "kind": "wait", "title": "Come to rest", "ms": 400 } }"#;

    /// The demo chamber's file with [`HOLDING`] added.
    fn holding_chamber() -> String {
        let chamber = vc_config::DEMO_BEHAVIORS
            .iter()
            .find(|(owner, _)| *owner == "chamber")
            .unwrap()
            .1;
        let mut file: serde_json::Value = serde_json::from_str(chamber).unwrap();
        let holding: serde_json::Value = serde_json::from_str(HOLDING).unwrap();
        file["behaviors"].as_array_mut().unwrap().push(holding);
        file.to_string()
    }

    /// Goal 11: while its behavior is held, a button is Retry above
    /// Abort, the status line says why and what is left, and Abort asks
    /// first on `confirm_abort`; while `on_abort` runs it is a greyed
    /// Aborting.
    #[test]
    fn a_held_behavior_is_retried_or_aborted_from_its_button() {
        for theme in ["dark", "light"] {
            let chamber = holding_chamber();
            let session = Session::login(vc_api::Level::Operator);
            let mut h = run_tab_with(session, theme, 1200.0, Some(&chamber));
            let admin = Session::login(vc_api::Level::Admin);
            let gateway = &mut h.state_mut().gateway;
            let mut screen = gateway.run_screen().unwrap().screen().unwrap().clone();
            screen.objects.push(vc_config::RunObject {
                at: [2, 20],
                size: [8, 3],
                kind: vc_config::ObjectKind::Button(vc_config::ButtonDef {
                    behavior: "chamber.holding".into(),
                    text: None,
                    confirm: false,
                    confirm_abort: true,
                    confirm_retry: false,
                }),
            });
            gateway.save_run_screen(&admin, None, screen).unwrap();
            steps(&mut h, 3);

            button(&h, "Holding").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Held
            });
            steps(&mut h, 3);
            h.get_by_label_contains("Holding: Held: Fails: the node failed · 1 of 1 retries left");
            assert!(!is_disabled(&button(&h, "Retry Holding")));
            assert!(!is_disabled(&button(&h, "Abort Holding")));
            // The two are stacked in the button's place.
            let (retry, abort) = (
                button(&h, "Retry Holding").rect(),
                button(&h, "Abort Holding").rect(),
            );
            assert!(retry.bottom() <= abort.top(), "{retry:?} {abort:?}");

            // Retry, which no button asks first: it holds again, none left.
            button(&h, "Retry Holding").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber")
                    .held
                    .is_some_and(|held| held.retries_left == 0 && held.waiting)
            });
            let record = h.state().gateway.records().back().unwrap().clone();
            assert_eq!(record.command, Some(vc_api::registry::RUN_RETRY));
            steps(&mut h, 3);
            disabled_reason(&mut h, "Retry Holding", "no retries left");

            // Abort asks first; Cancel aborts nothing.
            button(&h, "Abort Holding").click();
            steps(&mut h, 3);
            h.get_by_label("Abort Holding?");
            button(&h, "Cancel").click();
            steps(&mut h, 3);
            assert_eq!(
                owner_status(h.state(), "chamber").run,
                vc_api::behavior::RunStatus::Held
            );
            button(&h, "Abort Holding").click();
            steps(&mut h, 3);
            button(&h, "Abort").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Aborting
            });
            steps(&mut h, 2);
            assert!(is_disabled(&button(&h, "Aborting Holding")));
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Aborted
            });
            let record = h.state().gateway.records().back().unwrap().clone();
            assert_eq!(record.command, Some(vc_api::registry::RUN_ABORT));
            steps(&mut h, 3);
            h.get_by_label_contains("Holding: Aborted: abort");
            assert!(!is_disabled(&button(&h, "Holding")));
        }
    }

    /// Goal 11 step 11.13: a tool button whose run has the chamber's
    /// behavior held shows that behavior's Retry above its Abort, which
    /// aborts it alone, so the tool's tree goes on.
    #[test]
    fn a_tool_button_answers_the_hold_of_the_process_it_started() {
        for theme in ["dark", "light"] {
            let chamber = holding_chamber();
            let session = Session::login(vc_api::Level::Operator);
            let mut h = run_tab_with(session, theme, 1200.0, Some(&chamber));
            let admin = Session::login(vc_api::Level::Admin);
            let tool = r#"{ "behaviors": [ { "name": "prepare", "title": "Prepare",
              "root": { "kind": "selector", "children": [
                { "kind": "run", "system": "chamber", "behavior": "holding" },
                { "kind": "success" } ] } } ] }"#;
            let behavior = vc_config::parse_behavior_file(tool)
                .unwrap()
                .behaviors
                .remove(0);
            let gateway = &mut h.state_mut().gateway;
            let states = gateway.description().owners[0].states.clone();
            let edit = vc_gateway::Edit::Save {
                states,
                behavior: Box::new(behavior),
            };
            gateway.edit_behavior(&admin, None, "tool", edit).unwrap();
            steps(&mut h, 3);

            button(&h, "Prepare").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber")
                    .held
                    .is_some_and(|held| held.waiting)
            });
            steps(&mut h, 3);
            assert_eq!(
                owner_status(h.state(), "tool").run,
                vc_api::behavior::RunStatus::Running
            );
            let (retry, abort) = (
                button(&h, "Retry Holding").rect(),
                button(&h, "Abort Holding").rect(),
            );
            assert!(retry.bottom() <= abort.top(), "{retry:?} {abort:?}");
            button(&h, "Retry Holding").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber")
                    .held
                    .is_some_and(|held| held.retries_left == 0 && held.waiting)
            });
            steps(&mut h, 3);
            disabled_reason(&mut h, "Retry Holding", "no retries left");
            button(&h, "Abort Holding").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "tool").run == vc_api::behavior::RunStatus::Succeeded
            });
            assert_eq!(
                owner_status(h.state(), "chamber").run,
                vc_api::behavior::RunStatus::Aborted
            );
            let record = h.state().gateway.records().back().unwrap().clone();
            assert_eq!(record.command, Some(vc_api::registry::RUN_ABORT));
            steps(&mut h, 3);
            assert!(!is_disabled(&button(&h, "Prepare")));
        }
    }

    /// Goal 11 on the Behaviors tab: a saved behavior's `on_hold` and
    /// `on_abort` are drawn and live; a draft adds and removes an
    /// `on_abort`, wraps a node in a hold, and says it cannot be
    /// interrupted.
    #[test]
    fn on_abort_and_on_hold_are_drawn_and_edited_like_any_tree() {
        for theme in ["dark", "light"] {
            let chamber = holding_chamber();
            let mut a = demo_app_with(
                vc_config::DEMO_DEVICES,
                &[],
                Some(&chamber),
                &vc_config::DEMO_RECIPES,
            );
            a.select_theme(theme);
            a.log_in(Session::login(vc_api::Level::Admin));
            let mut h = harness(a);
            settle(&mut h, all_closed);
            open_behaviors(&mut h, "Chamber");
            h.get_by_label("holding Idle").click();
            steps(&mut h, 3);
            h.get_by_label("holding tree");
            h.get_by_label("Hold hold idle");
            h.get_by_label("Fails failure idle");
            h.get_by_label("Ready success idle");
            h.get_by_label("Come to rest wait idle");
            // Each node goes where Goal 11 puts it.
            let rect = |label: &str| h.get_by_label(label).rect();
            let (hold, on_hold, abort) = (
                rect("Hold hold idle"),
                rect("Ready success idle"),
                rect("Come to rest wait idle"),
            );
            assert!((on_hold.top() - hold.top()).abs() < 0.5, "beside its hold");
            assert!(on_hold.left() > hold.right());
            assert!(abort.top() > rect("Fails failure idle").bottom(), "under");

            // Held, then aborted from here: the header says so.
            button(&h, "Behavior mode").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").mode == vc_api::behavior::Mode::Behavior
            });
            button(&h, "Start").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Held
            });
            steps(&mut h, 3);
            h.get_by_label("holding Held");
            h.get_by_label("Fails failure failure");
            assert!(!is_disabled(&button(&h, "Retry")));
            button(&h, "Abort").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").run == vc_api::behavior::RunStatus::Aborted
            });
            steps(&mut h, 3);
            h.get_by_label("Come to rest wait success");
            h.get_by_label("Aborted: abort");
            button(&h, "Manual mode").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "chamber").mode == vc_api::behavior::Mode::Manual
            });

            button(&h, "Edit").click();
            steps(&mut h, 3);
            h.get_by_label("Editing holding");
            let draft = |h: &Harness<'static, OperatorApp>| {
                h.state()
                    .behaviors
                    .draft()
                    .unwrap()
                    .content()
                    .behavior
                    .clone()
            };
            // Not interruptible: written only then.
            h.get_by_label("Can be interrupted").click();
            steps(&mut h, 3);
            assert_eq!(draft(&h).interruptible, Some(false));
            // The on_abort goes with its top node, and comes back as a
            // sequence that succeeds, selected.
            h.get_by_label("Come to rest wait idle").click();
            steps(&mut h, 3);
            button(&h, "Delete").click();
            steps(&mut h, 3);
            assert!(h.query_by_label("Come to rest wait idle").is_none());
            assert!(draft(&h).on_abort.is_none());
            button(&h, "Add on_abort").click();
            steps(&mut h, 3);
            assert_eq!(draft(&h).on_abort.unwrap().kind, "sequence");
            assert!(!is_disabled(&button(&h, "Delete")));
            // Neither a hold nor steps inside it: listed, greyed.
            button(&h, "Decorator").click();
            steps(&mut h, 2);
            assert!(is_disabled(&button(&h, "Hold")));
            assert!(is_disabled(&button(&h, "Steps")));
            h.key_press(egui::Key::Escape);
            steps(&mut h, 2);
            // The hold's on_hold is a node like another: wrap it.
            h.get_by_label("Ready success idle").click();
            steps(&mut h, 3);
            from_menu(&mut h, "Wrap", "Sequence");
            // With the new on_abort's, two sequences now.
            assert_eq!(h.query_all_by_label("Sequence sequence idle").count(), 2);
            let on_hold = draft(&h).root.on_hold.unwrap();
            assert_eq!(on_hold.kind, "sequence");
            // The child can be wrapped in a further hold, from the
            // palette.
            h.get_by_label("Fails failure idle").click();
            steps(&mut h, 3);
            from_menu(&mut h, "Wrap", "Hold");
            assert_eq!(draft(&h).root.child.unwrap().kind, "hold");
            button(&h, "Discard").click();
            steps(&mut h, 3);
            button(&h, "Discard changes").click();
            steps(&mut h, 3);
        }
    }

    /// The demo screen with Clean on `oxide_etch`, its values asked in a
    /// window.
    fn clean_on_oxide_etch(h: &mut Harness<'static, OperatorApp>) {
        let admin = Session::login(vc_api::Level::Admin);
        let gateway = &mut h.state_mut().gateway;
        let mut screen = gateway.run_screen().unwrap().screen().unwrap().clone();
        for object in &mut screen.objects {
            if let vc_config::ObjectKind::RecipeButton { recipe, .. } = &mut object.kind {
                *recipe = "oxide_etch".into();
            }
        }
        gateway.save_run_screen(&admin, None, screen).unwrap();
        steps(h, 3);
    }

    #[test]
    fn asked_values_in_a_window_at_the_start() {
        for theme in ["dark", "light"] {
            let mut h = run_tab_as(Session::login(vc_api::Level::Operator), theme);
            clean_on_oxide_etch(&mut h);
            // Cancel starts nothing.
            button(&h, "Clean").click();
            steps(&mut h, 3);
            h.get_by_label("oxide_etch: 1 asked value");
            button(&h, "Cancel").click();
            steps(&mut h, 3);
            assert!(h.query_by_label("oxide_etch: 1 asked value").is_none());
            assert_eq!(
                owner_status(h.state(), "tool").run,
                vc_api::behavior::RunStatus::Idle
            );
            // Start is greyed with the first problem.
            button(&h, "Clean").click();
            steps(&mut h, 3);
            enter(&mut h, "Step time, step 2", "4000");
            disabled_reason(
                &mut h,
                "Start",
                "step 2 (Etch): time 4000 s is above 3600 s",
            );
            enter(&mut h, "Step time, step 2", "45");
            button(&h, "Start").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
            });
            assert_eq!(last_asked(&h), [(45.0, true)]);
            let start = h
                .state()
                .gateway
                .entries()
                .iter()
                .map(|e| e.to_json())
                .find(|l| l.contains(r#""command":"run.start""#) && l.contains("applied"))
                .unwrap();
            assert!(start.contains(r#""from":"operator""#), "{start}");
        }
    }

    #[test]
    fn a_recipe_with_no_asked_values_opens_no_window() {
        let mut h = run_tab_as(Session::login(vc_api::Level::Operator), "dark");
        button(&h, "Clean").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
        });
        assert!(last_asked(&h).is_empty());
    }

    #[test]
    fn the_behaviors_tab_asks_too() {
        let mut h = run_tab_as(Session::login(vc_api::Level::Service), "dark");
        h.state_mut().tab = Tab::Behaviors;
        steps(&mut h, 3);
        button(&h, "Tool").click();
        steps(&mut h, 3);
        h.get_by_label("run_recipe Idle").click();
        steps(&mut h, 3);
        button(&h, "Start").click();
        steps(&mut h, 3);
        h.get_by_label("1 asked at run");
        button(&h, "oxide_etch").click();
        steps(&mut h, 3);
        h.get_by_label("oxide_etch: 1 asked value");
        button(&h, "Cancel").click();
        steps(&mut h, 3);
        assert_eq!(
            owner_status(h.state(), "tool").run,
            vc_api::behavior::RunStatus::Idle
        );
        button(&h, "Start").click();
        steps(&mut h, 3);
        button(&h, "oxide_etch").click();
        steps(&mut h, 3);
        // The window's Start, drawn after the behavior's own.
        h.get_all_by_role_and_label(egui::Role::Button, "Start")
            .last()
            .unwrap()
            .click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
        });
        let record = h.state().gateway.records().back().unwrap().clone();
        assert_eq!(record.command, Some(vc_api::registry::BEHAVIOR_START));
        assert_eq!(last_asked(&h), [(60.0, false)]);
    }

    // Edit mode on the Run tab's canvas (Goal 10 step 10.7).

    /// Press at `from`, move to `to` in steps, and let go.
    fn drag(h: &mut Harness<'static, OperatorApp>, from: egui::Pos2, to: egui::Pos2) {
        use egui::{Event, Modifiers, PointerButton};
        h.event(Event::PointerMoved(from));
        h.step();
        h.event(Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.step();
        for t in [0.25, 0.5, 0.75, 1.0] {
            h.event(Event::PointerMoved(from + (to - from) * t));
            h.step();
        }
        h.event(Event::PointerButton {
            pos: to,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        steps(h, 3);
    }

    /// Object `n`'s place and size in the draft.
    fn drafted(h: &Harness<'static, OperatorApp>, n: usize) -> ([u16; 2], [u16; 2]) {
        let o = &h.state().run.draft().unwrap().screen().objects[n];
        (o.at, o.size)
    }

    /// The demo as Admin on the Run tab, in edit mode; one cell's side.
    fn editing(theme: &str) -> (Harness<'static, OperatorApp>, f32) {
        let mut h = run_tab_as(Session::login(vc_api::Level::Admin), theme);
        button(&h, "Edit").click();
        steps(&mut h, 3);
        button(&h, "Run (editing)");
        // Prepare is 8 cells wide.
        let cell = h.get_by_label("object 1 (button)").rect().width() / 8.0;
        (h, cell)
    }

    #[test]
    fn edit_says_it_needs_admin() {
        let mut h = run_tab_as(Session::login(vc_api::Level::Operator), "dark");
        disabled_reason(&mut h, "Edit", "Needs Admin");
    }

    #[test]
    fn an_object_is_dragged_on_whole_cells_and_a_drop_on_another_goes_back() {
        for theme in ["dark", "light"] {
            let (mut h, cell) = editing(theme);
            // A click selects and starts nothing.
            h.get_by_label("object 1 (button)").click();
            steps(&mut h, 3);
            assert_eq!(h.state().run.draft().unwrap().selected(), Some(0));
            assert_eq!(
                owner_status(h.state(), "tool").run,
                vc_api::behavior::RunStatus::Idle
            );
            // Down 18 cells and a bit: whole cells.
            let from = h.get_by_label("object 1 (button)").rect().center();
            drag(&mut h, from, from + egui::vec2(0.2, 18.3) * cell);
            assert_eq!(drafted(&h, 0), ([2, 20], [8, 3]));
            // Shut down onto Clean: back where it was, and why.
            let from = h.get_by_label("object 2 (button)").rect().center();
            drag(&mut h, from, from + egui::vec2(0.0, 4.0) * cell);
            assert_eq!(drafted(&h, 1), ([12, 2], [8, 3]));
            h.get_by_label("not moved: overlaps object 4 (recipe button)");
            // Off the grid: back too.
            let from = h.get_by_label("object 2 (button)").rect().center();
            drag(&mut h, from, from - egui::vec2(0.0, 5.0) * cell);
            assert_eq!(drafted(&h, 1), ([12, 2], [8, 3]));
            // One undo step per drag.
            button(&h, "Undo").click();
            steps(&mut h, 3);
            assert_eq!(drafted(&h, 0), ([2, 2], [8, 3]));
            assert!(!h.state().run.draft().unwrap().changed());
        }
    }

    #[test]
    fn a_corner_resizes_and_the_opposite_corner_stays() {
        let (mut h, cell) = editing("dark");
        h.get_by_label("object 1 (button)").click();
        steps(&mut h, 3);
        let from = h.get_by_label("BottomRight anchor").rect().center();
        drag(&mut h, from, from + egui::vec2(1.0, 0.0) * cell);
        assert_eq!(drafted(&h, 0), ([2, 2], [9, 3]));
        let from = h.get_by_label("TopLeft anchor").rect().center();
        drag(&mut h, from, from - egui::vec2(1.0, 1.0) * cell);
        assert_eq!(drafted(&h, 0), ([1, 1], [10, 4]));
        // Below the minimum: back, and why.
        let from = h.get_by_label("BottomRight anchor").rect().center();
        drag(&mut h, from, from - egui::vec2(8.0, 0.0) * cell);
        assert_eq!(drafted(&h, 0), ([1, 1], [10, 4]));
        h.get_by_label("not resized: smaller than a button's 3 × 2 cells");
    }

    #[test]
    fn keys_move_grow_delete_copy_and_undo() {
        let (mut h, _) = editing("dark");
        h.get_by_label("object 1 (button)").click();
        steps(&mut h, 3);
        h.key_press(egui::Key::ArrowDown);
        steps(&mut h, 2);
        assert_eq!(drafted(&h, 0), ([2, 3], [8, 3]));
        // Onto Pump down: not applied.
        h.key_press(egui::Key::ArrowDown);
        steps(&mut h, 2);
        assert_eq!(drafted(&h, 0), ([2, 3], [8, 3]));
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
        steps(&mut h, 2);
        assert_eq!(drafted(&h, 0), ([2, 3], [9, 3]));
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
        steps(&mut h, 2);
        let draft = h.state().run.draft().unwrap();
        assert_eq!(draft.screen().objects.len(), 10);
        assert_eq!(draft.selected(), Some(9));
        h.key_press(egui::Key::Delete);
        steps(&mut h, 2);
        assert_eq!(h.state().run.draft().unwrap().screen().objects.len(), 9);
        h.key_press(egui::Key::Escape);
        steps(&mut h, 2);
        assert_eq!(h.state().run.draft().unwrap().selected(), None);
        for _ in 0..4 {
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
            steps(&mut h, 2);
        }
        assert!(!h.state().run.draft().unwrap().changed());
    }

    #[test]
    fn a_saved_screen_is_the_one_used() {
        let (mut h, cell) = editing("dark");
        let from = h.get_by_label("object 1 (button)").rect().center();
        drag(&mut h, from, from + egui::vec2(0.0, 18.0) * cell);
        button(&h, "Save").click();
        steps(&mut h, 3);
        assert!(h.state().run.draft().is_none());
        button(&h, "Run");
        let saved = h.state().gateway.run_screen().unwrap();
        assert_eq!(saved.screen().unwrap().objects[0].at, [2, 20]);
        assert!(saved.path().exists());
        // And it runs.
        button(&h, "Prepare").click();
        settle_within(&mut h, BEHAVIOR_WAIT, |a| {
            owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
        });
    }

    #[test]
    fn discard_asks_only_when_something_would_be_lost() {
        let (mut h, _) = editing("dark");
        button(&h, "Discard").click();
        steps(&mut h, 3);
        assert!(
            h.state().run.draft().is_none(),
            "nothing changed: no question"
        );
        button(&h, "Edit").click();
        steps(&mut h, 3);
        h.get_by_label("object 1 (button)").click();
        steps(&mut h, 2);
        h.key_press(egui::Key::ArrowDown);
        steps(&mut h, 2);
        button(&h, "Discard").click();
        steps(&mut h, 3);
        h.get_by_label("Discard the changes to the run screen?");
        button(&h, "Keep editing").click();
        steps(&mut h, 3);
        assert!(h.state().run.draft().unwrap().changed());
        button(&h, "Discard").click();
        steps(&mut h, 3);
        button(&h, "Discard changes").click();
        steps(&mut h, 3);
        assert!(h.state().run.draft().is_none());
        assert_eq!(
            h.state()
                .gateway
                .run_screen()
                .unwrap()
                .screen()
                .unwrap()
                .objects[0]
                .at,
            [2, 2]
        );
    }

    // Edit mode's ribbon and panel (Goal 10 step 10.8).

    /// A press and release at `at`.
    fn click_at(h: &mut Harness<'static, OperatorApp>, at: egui::Pos2) {
        use egui::{Event, Modifiers, PointerButton};
        h.event(Event::PointerMoved(at));
        h.step();
        for pressed in [true, false] {
            h.event(Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
            h.step();
        }
        steps(h, 2);
    }

    /// The demo as Admin, editing an empty run screen; the canvas grid.
    fn editing_empty(theme: &str) -> (Harness<'static, OperatorApp>, crate::canvas::Grid) {
        // Wide enough that the canvas beside the panel does not scroll.
        let mut h = run_tab_sized(Session::login(vc_api::Level::Admin), theme, 1800.0);
        let admin = Session::login(vc_api::Level::Admin);
        h.state_mut()
            .gateway
            .save_run_screen(&admin, None, vc_config::RunScreen::default())
            .unwrap();
        steps(&mut h, 2);
        button(&h, "Edit").click();
        steps(&mut h, 3);
        let rect = h.get_by_label("Run canvas").rect();
        let grid = crate::canvas::Grid::fit(rect, [48, 27], h.state().themes.theme().size.run_cell);
        (h, grid)
    }

    /// The middle of cell `at` on the canvas.
    fn cell_at(grid: crate::canvas::Grid, at: [u16; 2]) -> egui::Pos2 {
        grid.rect(at, [1, 1]).center()
    }

    /// Arm `word` on the ribbon, from its Add menu if the ribbon has one,
    /// and click cell `at`.
    fn add(
        h: &mut Harness<'static, OperatorApp>,
        grid: crate::canvas::Grid,
        word: &str,
        at: [u16; 2],
    ) {
        arm(h, word);
        click_at(h, cell_at(grid, at));
    }

    fn arm(h: &mut Harness<'static, OperatorApp>, word: &str) {
        if h.query_by_role_and_label(egui::Role::Button, word)
            .is_none()
        {
            button(h, "Add").click();
            steps(h, 2);
        }
        button(h, word).click();
        steps(h, 2);
    }
    #[test]
    fn as_admin_a_screen_is_built_from_empty_saved_and_used() {
        for theme in ["dark", "light"] {
            let (mut h, grid) = editing_empty(theme);
            h.get_by_label("Run screen");
            disabled_reason(&mut h, "Delete", "nothing is selected");
            // One of each type, each usable at once and selected.
            add(&mut h, grid, "Button", [2, 2]);
            h.get_by_label("Placement");
            add(&mut h, grid, "Recipe button", [12, 2]);
            add(&mut h, grid, "Recipe selector", [2, 7]);
            add(&mut h, grid, "Variables", [24, 2]);
            add(&mut h, grid, "Status", [24, 6]);
            let draft = h.state().run.draft().unwrap();
            let types: Vec<_> = draft
                .screen()
                .objects
                .iter()
                .map(|o| (o.kind.object_type(), o.at))
                .collect();
            use vc_config::ObjectType as T;
            assert_eq!(
                types,
                [
                    (T::Button, [2, 2]),
                    (T::RecipeButton, [12, 2]),
                    (T::RecipeSelect, [2, 7]),
                    (T::Variables, [24, 2]),
                    (T::Status, [24, 6]),
                ]
            );
            assert_eq!(draft.selected(), Some(4), "the new one is selected");
            assert!(h.state().run.armed.is_none(), "one object per arming");
            assert!(
                h.state()
                    .gateway
                    .run_screen_problems(draft.screen())
                    .is_empty()
            );
            // A placement on another object is refused, and stays armed.
            add(&mut h, grid, "Button", [3, 3]);
            assert_eq!(h.state().run.draft().unwrap().screen().objects.len(), 5);
            h.get_by_label("not placed: overlaps object 1 (button)");
            h.key_press(egui::Key::Escape);
            steps(&mut h, 2);
            assert!(h.state().run.armed.is_none(), "Esc disarms");
            // A width typed in the panel changes the canvas.
            h.get_by_label("object 1 (button)").click();
            steps(&mut h, 3);
            enter(&mut h, "Width", "10");
            assert_eq!(drafted(&h, 0), ([2, 2], [10, 3]));
            // Onto the recipe button: refused with the reason, not applied.
            enter(&mut h, "Width", "11");
            assert_eq!(drafted(&h, 0), ([2, 2], [10, 3]));
            h.get_by_label("not changed: overlaps object 2 (recipe button)");
            // Save, then the saved screen is the one read again.
            button(&h, "Save").click();
            steps(&mut h, 3);
            assert!(h.state().run.draft().is_none());
            let saved = h.state().gateway.run_screen().unwrap().clone();
            let again = vc_gateway::RunScreenFile::load(saved.path(), None);
            assert_eq!(again.screen(), saved.screen());
            assert_eq!(again.screen().unwrap().objects.len(), 5);
            // And it runs.
            button(&h, "Prepare").click();
            settle_within(&mut h, BEHAVIOR_WAIT, |a| {
                owner_status(a, "tool").run == vc_api::behavior::RunStatus::Running
            });
        }
    }

    #[test]
    fn an_add_entry_dragged_onto_the_canvas_places_its_object() {
        let (mut h, grid) = editing_empty("dark");
        let from = button(&h, "Status").rect().center();
        drag(&mut h, from, cell_at(grid, [5, 5]));
        let draft = h.state().run.draft().unwrap();
        assert_eq!(draft.screen().objects.len(), 1);
        assert_eq!(draft.screen().objects[0].at, [5, 5]);
    }

    #[test]
    fn the_panel_changes_settings_and_grows_the_object_where_it_must() {
        let (mut h, grid) = editing_empty("dark");
        add(&mut h, grid, "Recipe button", [2, 2]);
        // Asked values on the object need two more rows: it grows.
        h.get_by_label("On the object").click();
        steps(&mut h, 3);
        assert_eq!(drafted(&h, 0), ([2, 2], [8, 5]));
        // Text: the behavior's title is the default; typed, it is kept.
        enter(&mut h, "Text", "Clean");
        let kind = &h.state().run.draft().unwrap().screen().objects[0].kind;
        assert_eq!(kind.button().unwrap().text.as_deref(), Some("Clean"));
        h.get_by_label("Ask \"Start …?\" first").click();
        steps(&mut h, 3);
        let kind = &h.state().run.draft().unwrap().screen().objects[0].kind;
        assert!(kind.button().unwrap().confirm);
        // A table's new row grows it by a row.
        add(&mut h, grid, "Variables", [20, 2]);
        assert_eq!(drafted(&h, 1), ([20, 2], [16, 2]));
        button(&h, "Add row").click();
        steps(&mut h, 3);
        assert_eq!(drafted(&h, 1), ([20, 2], [16, 3]));
        // Removing a table with rows asks first.
        button(&h, "Delete").click();
        steps(&mut h, 3);
        h.get_by_label("Remove the variable table and its 2 rows?");
        button(&h, "Keep").click();
        steps(&mut h, 3);
        assert_eq!(h.state().run.draft().unwrap().screen().objects.len(), 2);
        // A button goes at once; Undo brings it back.
        h.get_by_label("object 1 (recipe button)").click();
        steps(&mut h, 3);
        button(&h, "Delete").click();
        steps(&mut h, 3);
        assert_eq!(h.state().run.draft().unwrap().screen().objects.len(), 1);
        button(&h, "Undo").click();
        steps(&mut h, 3);
        assert_eq!(h.state().run.draft().unwrap().screen().objects.len(), 2);
    }

    #[test]
    fn the_grid_is_set_in_the_panel_with_nothing_selected() {
        let (mut h, grid) = editing_empty("dark");
        // A status line from column 10 to 26.
        add(&mut h, grid, "Status", [10, 20]);
        h.key_press(egui::Key::Escape);
        steps(&mut h, 2);
        h.get_by_label("Run screen");
        enter(&mut h, "Columns", "40");
        assert_eq!(h.state().run.draft().unwrap().screen().grid, [40, 27]);
        enter(&mut h, "Columns", "20");
        assert_eq!(h.state().run.draft().unwrap().screen().grid, [40, 27]);
        h.get_by_label("not changed: object 1 (status): outside the grid of 20 × 27 cells");
    }

    #[test]
    fn preview_hides_the_ribbon_and_the_panel_and_keeps_the_draft() {
        let (mut h, grid) = editing_empty("dark");
        add(&mut h, grid, "Button", [2, 2]);
        button(&h, "Preview").click();
        steps(&mut h, 3);
        assert!(h.query_by_label("Placement").is_none(), "no panel");
        assert!(
            h.query_by_role_and_label(egui::Role::Button, "Save")
                .is_none(),
            "no ribbon"
        );
        // As run mode draws it, and a press starts nothing.
        button(&h, "Prepare").click();
        steps(&mut h, 5);
        assert_eq!(
            owner_status(h.state(), "tool").run,
            vc_api::behavior::RunStatus::Idle
        );
        button(&h, "End preview").click();
        steps(&mut h, 3);
        assert_eq!(h.state().run.draft().unwrap().screen().objects.len(), 1);
        h.get_by_label("Placement");
    }

    #[test]
    fn resizing_a_button_leaves_the_selectors_button_alone() {
        let mut h = run_tab_sized(Session::login(vc_api::Level::Admin), "dark", 1800.0);
        button(&h, "Edit").click();
        steps(&mut h, 3);
        let before = button(&h, "Run a recipe").rect();
        // Three of the four plain buttons made shorter: most buttons on
        // the screen are now another size, which used to move the
        // selector's button with them.
        for n in 1..=3 {
            h.get_by_label(&format!("object {n} (button)")).click();
            steps(&mut h, 3);
            enter(&mut h, "Height", "2");
            assert_eq!(drafted(&h, n - 1).1, [8, 2]);
        }
        assert_eq!(button(&h, "Run a recipe").rect(), before);
    }

    #[test]
    fn a_selectors_split_is_typed_or_dragged_and_a_resize_keeps_to_it() {
        let mut h = run_tab_sized(Session::login(vc_api::Level::Admin), "dark", 1800.0);
        button(&h, "Edit").click();
        steps(&mut h, 3);
        let cell = h.get_by_label("object 1 (button)").rect().width() / 8.0;
        // The demo's selector, 18 wide, its values beside its list.
        h.get_by_label("object 5 (recipe selector)").click();
        steps(&mut h, 3);
        let split = |h: &Harness<'static, OperatorApp>| match &h
            .state()
            .run
            .draft()
            .unwrap()
            .screen()
            .objects[4]
            .kind
        {
            vc_config::ObjectKind::RecipeSelect { list, .. } => *list,
            _ => panic!("a selector"),
        };
        assert_eq!(split(&h), None);
        enter(&mut h, "List width", "6");
        assert_eq!(split(&h), Some(6));
        enter(&mut h, "List width", "4");
        assert_eq!(split(&h), Some(6));
        h.get_by_label("not changed: the list is at least 5 cells wide, in whole cells");
        // Dragged two cells right.
        let from = h.get_by_label("Divider").rect().center();
        drag(&mut h, from, from + egui::vec2(2.0, 0.0) * cell);
        assert_eq!(split(&h), Some(8));
        // Too far: the values would have fewer than 8 cells.
        let from = h.get_by_label("Divider").rect().center();
        drag(&mut h, from, from + egui::vec2(3.0, 0.0) * cell);
        assert_eq!(split(&h), Some(8));
        // A resize that would squeeze the values is refused, with why.
        enter(&mut h, "Width", "15");
        assert_eq!(drafted(&h, 4).1, [18, 8]);
        h.get_by_label("not changed: the asked values need 8 cells beside a list of 8");
        // In a window, the split goes.
        h.get_by_label("In a window").click();
        steps(&mut h, 3);
        assert_eq!(split(&h), None);
    }

    // The layout editor on the Manual tab (Goal 14 step 14.9).

    /// The demo as Admin on the Manual tab, editing the layout.
    fn layout_editing() -> Harness<'static, OperatorApp> {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, all_closed);
        button(&h, "Edit").click();
        steps(&mut h, 3);
        assert!(h.state().manual.editing());
        h
    }

    /// Device `name`'s place in the chamber's layout, in the draft.
    fn drafted_place(
        h: &Harness<'static, OperatorApp>,
        name: &str,
    ) -> (usize, vc_config::LayoutPlace) {
        let system = h.state().manual.draft().unwrap().system(0).unwrap();
        let n = system.devices.iter().position(|p| p.name == name).unwrap();
        (n, system.devices[n].clone())
    }

    /// One cell's side on the chamber's canvas: `v_ar` and `v_o2` are
    /// four cells apart.
    fn layout_cell(h: &Harness<'static, OperatorApp>) -> f32 {
        let ar = h.get_by_label("chamber.v_ar Closed").rect().center();
        let o2 = h.get_by_label("chamber.v_o2 Closed").rect().center();
        (o2.y - ar.y) / 4.0
    }

    #[test]
    fn at_engineer_the_layouts_edit_is_greyed_with_the_level_it_needs() {
        let mut h = harness(demo_app(vc_config::DEMO_DEVICES));
        settle(&mut h, all_closed);
        h.state_mut()
            .log_in(Session::login(vc_api::Level::Engineer));
        steps(&mut h, 2);
        disabled_reason(&mut h, "Edit", "Admin");
    }

    #[test]
    fn in_layout_edit_a_click_on_a_valve_selects_it_and_sends_nothing() {
        let mut h = layout_editing();
        h.get_by_label("Manual (editing)");
        let records = h.state().gateway.records().len();
        h.get_by_label("chamber.v_vent Closed").click();
        steps(&mut h, 3);
        let (n, _) = drafted_place(&h, "v_vent");
        let draft = h.state().manual.draft().unwrap();
        assert_eq!(
            draft.selected(0),
            Some(crate::layout_draft::Item::Device(n))
        );
        assert_eq!(h.state().gateway.records().len(), records, "nothing sent");
        // The panel has the place, and there is no tray to command from.
        h.get_by_label("Valve");
        h.get_by_label("Rotation");
        assert!(
            h.query_by_role_and_label(egui::Role::Button, "Open")
                .is_none()
        );
        // A click on the canvas clears the selection.
        h.get_by_label("Chamber canvas").click();
        steps(&mut h, 3);
        assert_eq!(h.state().manual.draft().unwrap().selected(0), None);
        h.get_by_label("Grid");
    }

    #[test]
    fn a_device_dragged_moves_by_whole_cells_and_off_the_grid_is_put_back() {
        let mut h = layout_editing();
        let cell = layout_cell(&h);
        let from = h.get_by_label("chamber.v_vent Closed").rect().center();
        drag(&mut h, from, from + egui::vec2(2.0 * cell, 0.0));
        assert_eq!(drafted_place(&h, "v_vent").1.at, [24, 6]);
        // Past the right of the grid, 32 columns: put back, with why.
        let from = h.get_by_label("chamber.v_vent Closed").rect().center();
        drag(&mut h, from, from + egui::vec2(9.0 * cell, 0.0));
        assert_eq!(drafted_place(&h, "v_vent").1.at, [24, 6]);
        h.get_by_label_contains("outside the grid");
        // A typed X outside the grid is refused in the same words.
        enter(&mut h, "X", "40");
        assert_eq!(drafted_place(&h, "v_vent").1.at, [24, 6]);
        enter(&mut h, "X", "30");
        assert_eq!(drafted_place(&h, "v_vent").1.at, [30, 6]);
        // Undo twice: where it was.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        steps(&mut h, 2);
        assert_eq!(drafted_place(&h, "v_vent").1.at, [22, 6]);
    }

    #[test]
    fn r_and_rotate_turn_a_device_and_the_arrows_move_it() {
        let mut h = layout_editing();
        h.get_by_label("chamber.v_ar Closed").click();
        steps(&mut h, 3);
        button(&h, "Rotate").click();
        steps(&mut h, 2);
        assert_eq!(drafted_place(&h, "v_ar").1.rotate, 90);
        h.key_press(egui::Key::R);
        h.key_press(egui::Key::ArrowDown);
        steps(&mut h, 2);
        let (_, place) = drafted_place(&h, "v_ar");
        assert_eq!((place.rotate, place.at), (180, [12, 2]));
    }

    /// A size of its own (D211): given in the panel, it is the icon's on the
    /// canvas, a round icon keeps its shape in it, and undo takes it back.
    #[test]
    fn a_device_is_given_a_size_of_its_own() {
        let mut h = layout_editing();
        let cell = layout_cell(&h);
        let pump = "chamber.tmp Stopped";
        let pump = if h.query_by_label(pump).is_some() {
            pump
        } else {
            "chamber.tmp Decelerating"
        };
        let usual = h.get_by_label(pump).rect().width();
        h.get_by_label(pump).click();
        steps(&mut h, 3);
        assert!(h.query_by_label("Width").is_none());
        h.get_by_role_and_label(egui::Role::CheckBox, "Its own size")
            .click();
        steps(&mut h, 3);
        assert_eq!(drafted_place(&h, "tmp").1.size, Some([2, 2]));
        h.get_by_label("It keeps its shape.");
        assert!(h.query_by_label("Width").is_none(), "one number");
        let icon = |h: &Harness<'static, OperatorApp>| {
            h.query_all_by_label_contains("chamber.tmp ")
                .next()
                .unwrap()
                .rect()
        };
        assert!((icon(&h).width() - 2.0 * cell).abs() < 1.0);
        let (n, place) = drafted_place(&h, "tmp");
        let wide = vc_config::LayoutPlace {
            size: Some([6, 4]),
            ..place.clone()
        };
        let system = h.state().manual.system;
        let edit = h.state_mut().manual.edit.as_mut().unwrap();
        edit.draft.set_place(system, n, wide).unwrap();
        steps(&mut h, 3);
        let r = icon(&h);
        assert!((r.width() - 4.0 * cell).abs() < 1.0 && (r.height() - r.width()).abs() < 0.1);
        h.get_by_role_and_label(egui::Role::CheckBox, "Its own size")
            .click();
        steps(&mut h, 3);
        assert_eq!(drafted_place(&h, "tmp").1.size, None);
        assert!((icon(&h).width() - usual).abs() < 0.1);
    }

    /// A valve's one number makes it larger, and a file with two shows the one
    /// that it is drawn at.
    #[test]
    fn a_valve_is_made_larger_by_one_number() {
        let mut h = layout_editing();
        let cell = layout_cell(&h);
        let valve = "chamber.v_ar Closed";
        h.get_by_label(valve).click();
        steps(&mut h, 3);
        h.get_by_role_and_label(egui::Role::CheckBox, "Its own size")
            .click();
        steps(&mut h, 3);
        enter(&mut h, "Size", "4");
        let (n, place) = drafted_place(&h, "v_ar");
        assert_eq!(place.size, Some([4, 4]));
        assert!((h.get_by_label(valve).rect().width() - 4.0 * cell).abs() < 1.0);

        let uneven = vc_config::LayoutPlace {
            size: Some([6, 3]),
            ..place
        };
        let system = h.state().manual.system;
        let edit = h.state_mut().manual.edit.as_mut().unwrap();
        edit.draft.set_place(system, n, uneven).unwrap();
        steps(&mut h, 3);
        assert_eq!(spin(&h, "Size").value().as_deref(), Some("3"));
    }

    #[test]
    fn a_device_deleted_is_in_the_device_menu_and_placing_it_takes_it_out() {
        let mut h = layout_editing();
        assert!(is_disabled(&button(&h, "Device")), "every device is placed");
        let cell = layout_cell(&h);
        h.get_by_label("chamber.v_ar Closed").click();
        steps(&mut h, 3);
        h.key_press(egui::Key::Delete);
        steps(&mut h, 3);
        assert!(
            h.query_by_label("chamber.v_ar Closed").is_none(),
            "off the canvas"
        );
        h.get_by_label("1 device not placed");
        button(&h, "Device").click();
        steps(&mut h, 3);
        button(&h, "v_ar").click();
        steps(&mut h, 3);
        // A click on an empty grid point, [30, 30], places it.
        let canvas = h.get_by_label("Chamber canvas").rect();
        let grid = crate::canvas::Grid::fit(canvas, [32, 31], 1.0);
        assert!((grid.cell - cell).abs() < 0.5, "{} {cell}", grid.cell);
        click_at(&mut h, grid.at([30, 30]));
        assert_eq!(drafted_place(&h, "v_ar").1.at, [30, 30]);
        h.get_by_label("chamber.v_ar Closed");
        assert!(h.query_by_label("1 device not placed").is_none());
        assert!(is_disabled(&button(&h, "Device")));
    }

    #[test]
    fn a_rectangle_and_a_text_are_added_and_a_note_is_saved_in_the_file() {
        let mut h = layout_editing();
        let canvas = h.get_by_label("Chamber canvas").rect();
        let grid = crate::canvas::Grid::fit(canvas, [32, 31], 1.0);
        button(&h, "Rectangle").click();
        steps(&mut h, 2);
        click_at(&mut h, grid.at([1, 20]));
        let shapes = |h: &Harness<'static, OperatorApp>| {
            h.state()
                .manual
                .draft()
                .unwrap()
                .system(0)
                .unwrap()
                .shapes
                .clone()
        };
        let rect = shapes(&h).last().unwrap().clone();
        assert_eq!(
            (rect.kind.as_str(), rect.from, rect.to),
            ("rect", Some([1, 20]), Some([7, 24]))
        );
        h.get_by_label("Rectangle 18");
        // Its label and a note, typed in the panel.
        text_enter(&mut h, "Label", "Pump cart");
        text_enter(&mut h, "Note", "Wheeled in for service.");
        let rect = shapes(&h).last().unwrap().clone();
        assert_eq!(rect.label.as_deref(), Some("Pump cart"));
        assert_eq!(rect.note.as_deref(), Some("Wheeled in for service."));
        button(&h, "Text").click();
        steps(&mut h, 2);
        click_at(&mut h, grid.at([1, 26]));
        assert_eq!(shapes(&h).last().unwrap().at, Some([1, 26]));
        // Saved: written, logged with the user, drawn at once.
        button(&h, "Save").click();
        steps(&mut h, 3);
        assert!(!h.state().manual.editing());
        let file = h.state().gateway.layout().unwrap();
        let written = std::fs::read_to_string(file.path()).unwrap();
        assert!(written.contains("Wheeled in for service."), "{written}");
        let record = h.state().gateway.records().back().unwrap().clone();
        assert_eq!(record.command, Some(vc_api::registry::LAYOUT_SAVE));
        assert_eq!(record.tab, Some(vc_gateway::Tab::Manual));
        h.get_by_label("Manual");
        assert_eq!(file.layout().systems[0].shapes.len(), 19);
    }

    /// Type `text` into the text field `label` and press Enter.
    fn text_enter(h: &mut Harness<'static, OperatorApp>, label: &str, text: &str) {
        h.get_by_role_and_label(egui::Role::TextInput, label)
            .focus();
        steps(h, 2);
        h.get_by_role_and_label(egui::Role::TextInput, label)
            .type_text(text);
        steps(h, 1);
        h.key_press(egui::Key::Enter);
        steps(h, 3);
    }

    #[test]
    fn preview_hides_the_layout_ribbon_and_panel_and_discard_asks_first() {
        let mut h = layout_editing();
        h.get_by_label("chamber.v_ar Closed").click();
        steps(&mut h, 3);
        h.key_press(egui::Key::ArrowRight);
        steps(&mut h, 2);
        button(&h, "Preview").click();
        steps(&mut h, 3);
        assert!(h.query_by_label("Undo").is_none());
        assert!(h.query_by_label("Rotation").is_none());
        button(&h, "End preview").click();
        steps(&mut h, 3);
        button(&h, "Discard").click();
        steps(&mut h, 3);
        button(&h, "Keep editing").click();
        steps(&mut h, 3);
        assert!(h.state().manual.editing());
        button(&h, "Discard").click();
        steps(&mut h, 3);
        button(&h, "Discard changes").click();
        steps(&mut h, 3);
        assert!(!h.state().manual.editing());
        // Nothing was saved: the valve is where it was.
        let def = h.state().gateway.layout().unwrap().layout().clone();
        let saved = vc_config::parse_layout(vc_config::DEMO_LAYOUT).unwrap();
        let place = saved.systems[0]
            .1
            .devices
            .iter()
            .find(|p| p.name == "v_ar")
            .unwrap();
        assert_eq!(place.at, [12, 1]);
        assert!(!def.systems.is_empty());
    }

    #[test]
    fn a_rectangle_is_selected_by_its_side_and_resized_by_its_corner() {
        let mut h = layout_editing();
        let cell = layout_cell(&h);
        // The chamber, [14, 10] to [24, 16]: shape 1.
        h.get_by_label("Rectangle 1").click();
        steps(&mut h, 3);
        let draft = h.state().manual.draft().unwrap();
        assert_eq!(draft.selected(0), Some(crate::layout_draft::Item::Shape(0)));
        spin(&h, "From X");
        let corner = h.get_by_label("BottomRight anchor").rect().center();
        drag(&mut h, corner, corner + egui::vec2(2.0 * cell, 1.0 * cell));
        let rect = h.state().manual.draft().unwrap().system(0).unwrap().shapes[0].clone();
        assert_eq!((rect.from, rect.to), (Some([14, 10]), Some([26, 17])));
        // Ctrl+D: a copy beside it, selected.
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::D);
        steps(&mut h, 2);
        let draft = h.state().manual.draft().unwrap();
        assert_eq!(draft.system(0).unwrap().shapes.len(), 18);
        assert_eq!(
            draft.selected(0),
            Some(crate::layout_draft::Item::Shape(17))
        );
    }

    // The layout editor's lines (Goal 14 step 14.10).

    /// The chamber's canvas grid while the layout is edited.
    fn layout_grid(h: &Harness<'static, OperatorApp>) -> crate::canvas::Grid {
        let canvas = h.get_by_label("Chamber canvas").rect();
        crate::canvas::Grid::fit(canvas, [32, 31], 1.0)
    }

    /// The chamber's last shape in the draft.
    fn last_shape(h: &Harness<'static, OperatorApp>) -> vc_config::LayoutShape {
        let system = h.state().manual.draft().unwrap().system(0).unwrap();
        system.shapes.last().unwrap().clone()
    }

    #[test]
    fn a_line_drawn_with_four_clicks_and_enter_is_held_level_and_free_with_shift() {
        let mut h = layout_editing();
        let grid = layout_grid(&h);
        let off = |x: f32, y: f32| egui::vec2(x, y) * grid.cell;
        button(&h, "Line").click();
        steps(&mut h, 2);
        // A little off the grid point each time: each segment is held.
        click_at(&mut h, grid.at([1, 20]));
        click_at(&mut h, grid.at([8, 20]) + off(0.0, 0.4));
        click_at(&mut h, grid.at([8, 26]) + off(0.4, 0.0));
        click_at(&mut h, grid.at([12, 26]) + off(0.0, -0.3));
        h.key_press(egui::Key::Enter);
        steps(&mut h, 3);
        let line = last_shape(&h);
        assert_eq!(line.kind, "line");
        assert_eq!(
            line.points.as_deref(),
            Some(&[[1, 20], [8, 20], [8, 26], [12, 26]][..])
        );
        let n = h
            .state()
            .manual
            .draft()
            .unwrap()
            .system(0)
            .unwrap()
            .shapes
            .len()
            - 1;
        assert_eq!(
            h.state().manual.draft().unwrap().selected(0),
            Some(crate::layout_draft::Item::Shape(n))
        );
        assert!(!is_selected_entry(&h, "Line"), "disarmed");

        // With Shift held, a segment at an angle (D163); Backspace takes the last
        // vertex back.
        button(&h, "Line").click();
        steps(&mut h, 2);
        click_at(&mut h, grid.at([20, 29]));
        h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
        click_at(&mut h, grid.at([23, 27]));
        h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        click_at(&mut h, grid.at([30, 27]));
        h.key_press(egui::Key::Backspace);
        h.key_press(egui::Key::Enter);
        steps(&mut h, 3);
        assert_eq!(
            last_shape(&h).points.as_deref(),
            Some(&[[20, 29], [23, 27]][..])
        );
    }

    /// Whether the ribbon entry `word` is drawn armed.
    fn is_selected_entry(h: &Harness<'static, OperatorApp>, word: &str) -> bool {
        button(h, word).accesskit_node().is_selected() == Some(true)
    }

    #[test]
    fn a_middle_handle_makes_a_vertex_and_delete_takes_it_out() {
        let mut h = layout_editing();
        let grid = layout_grid(&h);
        button(&h, "Line").click();
        steps(&mut h, 2);
        for p in [[1, 20], [8, 20], [8, 26], [12, 26]] {
            click_at(&mut h, grid.at(p));
        }
        h.key_press(egui::Key::Enter);
        steps(&mut h, 3);
        let middle = h.get_by_label("Middle 1").rect().center();
        drag(&mut h, middle, grid.at([4, 17]));
        assert_eq!(
            last_shape(&h).points.as_deref(),
            Some(&[[1, 20], [4, 17], [8, 20], [8, 26], [12, 26]][..])
        );
        h.key_press(egui::Key::Delete);
        steps(&mut h, 3);
        assert_eq!(
            last_shape(&h).points.as_deref(),
            Some(&[[1, 20], [8, 20], [8, 26], [12, 26]][..])
        );
        // A vertex dragged off the grid is put back.
        let point = h.get_by_label("Point 4").rect().center();
        drag(&mut h, point, point + egui::vec2(25.0 * grid.cell, 0.0));
        assert_eq!(last_shape(&h).points.as_ref().unwrap()[3], [12, 26]);
        h.get_by_label_contains("outside the grid");
        // A vertex dragged onto a grid point moves there.
        drag(&mut h, point, grid.at([12, 28]));
        assert_eq!(last_shape(&h).points.as_ref().unwrap()[3], [12, 28]);
        // The panel's Remove point: a line left with one point is gone.
        let lines = h
            .state()
            .manual
            .draft()
            .unwrap()
            .system(0)
            .unwrap()
            .shapes
            .len();
        for _ in 0..3 {
            button(&h, "Remove point 1").click();
            steps(&mut h, 3);
        }
        let after = h
            .state()
            .manual
            .draft()
            .unwrap()
            .system(0)
            .unwrap()
            .shapes
            .len();
        assert_eq!(after, lines - 1);
    }

    // The Files section (Goal 15 step 15.8, D159).

    /// The bench app with the Files section of `list` started on a
    /// station whose per-user folders are under `base`, as a viewer.
    fn files_app(base: &Path, list: &[&str]) -> Harness<'static, OperatorApp> {
        let mut app = app(None, None);
        app.files = files_of(base, list);
        app.log_in(Session::nobody());
        let mut h = harness(app);
        open_settings_at(&mut h, SettingsCategory::Files);
        settle(&mut h, |app| !app.files.reading());
        h
    }

    /// The Files section of `list` on a station under `base`.
    fn files_of(base: &Path, list: &[&str]) -> crate::files::Files {
        let args =
            vc_host::CommonArgs::parse(list.iter().map(|s| s.to_string()), &[], "usage").unwrap();
        let chosen = vc_host::choose_tool(&args, true).unwrap();
        let start = vc_host::Start {
            tool: chosen.as_ref(),
            ..vc_host::Start::default()
        };
        let homes = vc_host::Homes {
            config: Some(base.join("config")),
            data: Some(base.join("data")),
            target_access: false,
        };
        let locations = vc_host::Locations::resolve(&args, &start, &homes).unwrap();
        crate::files::Files::new(
            Some(locations),
            vc_host::Backend::Sim,
            Storage {
                settings: Some(base.join("config/operator.json")),
                themes: None,
            }
            .rows(),
            0,
        )
    }

    fn files_base(name: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("vc-operator-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn the_files_table_is_open_to_everyone() {
        let base = files_base("table");
        let h = files_app(&base, &[]);
        h.get_by_label("RIE (demo)");
        h.get_by_label("rie");
        h.get_by_label("built in, default");
        h.get_by_label(&format!("Version {}", env!("CARGO_PKG_VERSION")));
        h.get_by_label("Simulator");
        for what in [
            "Tool file",
            "Bus file",
            "Device file",
            "Layout",
            "Behaviors",
            "Behaviors of the tool folder",
            "Recipes",
            "Run screen",
            "Settings",
            "Station file",
            "Process data",
            "Command log",
            "Users",
            "Access",
            "Catalogue",
            "This screen's own settings",
        ] {
            // Some are also the name of a tab or a category.
            assert!(h.query_all_by_label(what).count() >= 1, "{what}");
        }
        h.get_by_label("tools/rie/bus.toml (built in)");
        h.get_by_label("built-in levels");
        let behaviors = base.join("config/tools/rie/behaviors");
        h.get_by_label(&behaviors.display().to_string());
        let run = base.join("config/tools/rie/run.json");
        h.get_by_label(&format!("not saved; saves go to {}", run.display()));
        // A viewer reads it all; only the recipe folder's Change… waits
        // for an admin.
        assert!(!is_disabled(&button(&h, "Refresh")));
        assert!(is_disabled(&button(&h, "Change the recipe folder")));
        assert!(h.query_by_label("Recipe folder").is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_row_from_a_flag_says_so() {
        let base = files_base("flag");
        let r = base.join("r");
        let h = files_app(&base, &["--recipes", r.to_str().unwrap()]);
        h.get_by_label("--recipes");
        h.get_by_label(&r.display().to_string());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn admin_changes_the_recipe_folder_on_its_row_and_the_station_keeps_it() {
        let base = files_base("recipes");
        // The demo with a recipe, so there are behaviors to read recipes
        // against.
        let mut h = recipes_as(
            Session::login(vc_api::Level::Admin),
            "dark",
            vc_config::DEMO_DEVICES,
            &[("etch", ETCH)],
        );
        button(&h, "etch");
        let other = base.join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(
            other.join("descum.json"),
            ETCH.replace("\"Etch\",", "\"Descum\","),
        )
        .unwrap();
        h.state_mut().files = files_of(&base, &[]);
        open_settings_at(&mut h, SettingsCategory::Files);
        settle(&mut h, |app| !app.files.reading());
        button(&h, "Change the recipe folder").scroll_to_me();
        steps(&mut h, 6);
        button(&h, "Change the recipe folder").click();
        steps(&mut h, 4);
        h.get_by_label("Recipe folder");
        let field = h.get_by_role_and_label(egui::Role::TextInput, "Folder");
        field.focus();
        steps(&mut h, 2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.get_by_role_and_label(egui::Role::TextInput, "Folder")
            .type_text(&other.display().to_string());
        steps(&mut h, 2);
        button(&h, "Use this folder").click();
        steps(&mut h, 4);
        settle(&mut h, |app| !app.files.reading());
        h.get_by_label(&format!(
            "Reading recipes from {}: 1 found.",
            other.display()
        ));
        // The controls close, the recipes are read from there, and the
        // row says where the folder came from.
        assert!(h.query_by_label("Recipe folder").is_none());
        assert_eq!(h.state().gateway.recipes().unwrap().dir(), other.as_path());
        let locations = h.state().files.locations().unwrap();
        assert_eq!(locations.recipes.from, vc_host::Source::Setting);
        h.get_by_label("setting");
        // In the station file, so the next start of either application
        // reads it.
        let file = base.join("config/tools/rie/station.json");
        assert_eq!(
            vc_host::StationFile::load(&file).unwrap().recipes_dir,
            Some(other.clone())
        );
        // The Recipe tab's list follows.
        h.state_mut().settings_open = false;
        steps(&mut h, 2);
        button(&h, "descum");
        assert!(
            h.query_by_role_and_label(egui::Role::Button, "etch")
                .is_none()
        );
        // And back.
        h.state_mut().set_recipe_folder(None);
        assert_eq!(vc_host::StationFile::load(&file).unwrap().recipes_dir, None);
        assert_eq!(
            h.state().gateway.recipes().unwrap().dir(),
            base.join("config/tools/rie/recipes")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_recipe_folder_from_the_flag_is_not_changed_on_screen() {
        let base = files_base("recipes-flag");
        let r = base.join("r");
        let mut h = files_app(&base, &["--recipes", r.to_str().unwrap()]);
        h.state_mut().log_in(Session::login(vc_api::Level::Admin));
        steps(&mut h, 2);
        assert!(is_disabled(&button(&h, "Change the recipe folder")));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_runs_folder_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let base = files_base("read-only");
        let runs = base.join("runs");
        std::fs::create_dir_all(&runs).unwrap();
        std::fs::set_permissions(&runs, std::fs::Permissions::from_mode(0o555)).unwrap();
        let h = files_app(&base, &["--runs-dir", runs.to_str().unwrap()]);
        if !vc_host::writable(&runs) {
            assert!(
                h.query_all_by_label_contains("0 runs; read-only").count() == 1,
                "the runs folder's state"
            );
        }
        std::fs::set_permissions(&runs, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn copy_puts_the_whole_path_on_the_clipboard() {
        let base = files_base("copy");
        let mut h = files_app(&base, &[]);
        let path = base
            .join("config/tools/rie/behaviors")
            .display()
            .to_string();
        // A long temporary folder (macOS's) wraps every path, so the row
        // is below the table's visible part: scroll to it, give the
        // scroll a few frames to start, and click where the button stays.
        button(&h, "Copy the path of Behaviors").scroll_to_me();
        steps(&mut h, 4);
        let mut at = button(&h, "Copy the path of Behaviors").rect();
        for _ in 0..10 {
            h.step();
            let now = button(&h, "Copy the path of Behaviors").rect();
            if now == at {
                break;
            }
            at = now;
        }
        button(&h, "Copy the path of Behaviors").click();
        h.step();
        let copied = h
            .output()
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(text) if *text == path));
        steps(&mut h, 2);
        h.get_by_label(&format!("Copied {path}"));
        assert!(copied, "the clipboard command");
        assert_eq!(h.state().files.copied(), Some(path.as_str()));
        let _ = std::fs::remove_dir_all(&base);
    }
}
