use std::collections::VecDeque;
use std::time::SystemTime;

use vc_api::behavior::{
    BehaviorAction, BehaviorEvent, BehaviorId, EventKind, Failure, Load, Mode, Owner, RecipeEntry,
    RecipeKey, RunStatus, SettingsEntry,
};
use vc_api::local::ClientEnd;
use vc_api::registry::{
    BEHAVIOR_DELETE, BEHAVIOR_SAVE, BEHAVIOR_START, INTERLOCK_OVERRIDE, INTERLOCK_RELEASE,
    LAYOUT_SAVE, RECIPE_DELETE, RECIPE_SAVE, RUN_ABORT, RUN_DATA_EXPORT, RUN_RETRY,
    RUN_SCREEN_SAVE, RUN_START, SETTINGS_SAVE,
};
use vc_api::{
    Command, CommandId, CommandResult, DeviceCommand, DeviceId, IoDescription, Level, Outcome,
    OutputMode, RejectReason, Request, Snapshot, id_of, toggle,
};
use vc_config::{
    Asked, BehaviorDef, ObjectKind, ObjectProblem, RecipeCell, RecipeDef, RunContext, RunProblem,
    RunScreen, SettingDef,
};

use crate::log::{Body, CommandLog, Entry, SessionEvent};
use crate::process::{Process, SharedBook, StartInfo};
use crate::recipes::check_recipe_name;
use crate::ring_drain::{DrainThread, RingDrain, Taken};
use crate::runs::Runs;
use crate::settings::{SettingChange, SettingsFile};
use crate::{
    LayoutFile, Library, Place, Policy, RecipeLibrary, Recorder, RunScreenFile, Session, Tab,
};

/// Records kept in memory, oldest dropped first. The command log on disk
/// (step 5.7) keeps everything.
pub const MAX_RECORDS: usize = 10_000;

/// Cycles after sending with no outcome before a request is marked
/// [`RecordResult::NoOutcome`]. The cyclic task answers in the cycle it
/// takes the request, so this is far more than a queue's worth.
pub const NO_OUTCOME_CYCLES: u64 = 100;

/// Why a start sent with a recipe table's key is refused: a recipe is
/// started by its name, through [`Gateway::start_recipe`].
pub const RECIPE_BY_NAME: &str = "start a recipe by its name";

/// Why `run.start`, `run.abort`, or `run.retry` is refused for what the
/// Admin has not put on the run screen (D109).
pub const NOT_ON_RUN_SCREEN: &str = "not on the run screen";

/// Why `run.abort` is refused for a behavior that is not the one running
/// or held.
pub const NOT_RUNNING: &str = "not running";

/// Why an abort is refused while a behavior marked `"interruptible":
/// false` runs, or while the tool runs one (D122).
pub const NOT_INTERRUPTIBLE: &str = "cannot be interrupted";

/// Why a retry is refused when nothing is held.
pub const NOT_HELD: &str = "not held";

/// The refusal of a change to a behavior that is running.
const BEHAVIOR_RUNNING: &str = "the behavior is running";
/// Why a save of a system's settings is refused while it runs (D142).
const SYSTEM_RUNNING: &str = "a behavior of the system is running";

/// Why the gateway did not send a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Denial {
    /// The command does not resolve: no such device, or the device does
    /// not have the command.
    #[error("unknown command or target")]
    Unknown,
    /// The command needs this level.
    #[error("Needs {0}")]
    Level(Level),
    /// The device refuses it in its current state, as of the latest
    /// snapshot.
    #[error("{0}")]
    Refused(&'static str),
    /// The command queue was full.
    #[error("command queue full")]
    QueueFull,
    /// An interlock of the device blocks it, as of the latest snapshot;
    /// the interlock's reason (Goal 6).
    #[error("Interlocked: {0}")]
    Interlocked(&'static str),
    /// The system's mode does not allow it (D75): a person's device
    /// command in Behavior mode, or a start in Manual. The text names the
    /// system: "Chamber is in Behavior mode".
    #[error("{0}")]
    Mode(&'static str),
    /// A behavior that needs a recipe was started without one (Goal 9).
    #[error("needs a recipe")]
    NeedsRecipe,
    /// The recipe a start names is invalid, missing, or for another
    /// behavior (Goal 9). The record's `detail` says what is wrong.
    #[error("recipe invalid")]
    RecipeInvalid,
    /// A value given for an asked cell is out of its range, or names a
    /// cell that is not asked (Goal 10, D111). The record's `detail`
    /// says which and why.
    #[error("asked value not allowed")]
    AskedInvalid,
}

/// A change to the recipe library (Goal 9, D99). Like an [`Edit`], it
/// never reaches the command queue: nothing reaches the task until a
/// start.
#[derive(Clone, Debug, PartialEq)]
pub enum RecipeEdit {
    /// Save `recipe` as `name`, replacing the file of that name or adding
    /// it. Refused while the recipe is invalid.
    Save {
        name: String,
        recipe: Box<RecipeDef>,
    },
    Delete {
        name: String,
    },
    /// Give recipe `from` the name `to`; needs both `recipe.save` and
    /// `recipe.delete`.
    Rename {
        from: String,
        to: String,
    },
}

/// A recipe in a record and its log entry (D101): for a save, its name
/// and the hash of the file written; for a start, also every value the
/// run uses and the cells that ran with their default.
#[derive(Clone, Debug, PartialEq)]
pub struct RecipeRun {
    pub name: String,
    pub hash: String,
    /// `{"run": {...}, "steps": [{"name": ..., ...}]}`, as the file gives
    /// them, an asked cell as its default. `None` for a save.
    pub values: Option<serde_json::Value>,
    pub asked: Vec<AskedRun>,
    /// The steps' names, for the step entries.
    pub steps: Vec<String>,
}

impl RecipeRun {
    fn of_start(name: &str, hash: &str, def: &RecipeDef, asked: &[Asked], given: &[Asked]) -> Self {
        let cell = |c: &RecipeCell| match c.value() {
            RecipeCell::Number(v) => serde_json::json!(v),
            RecipeCell::Name(n) => serde_json::json!(n),
            RecipeCell::Ask(_) => serde_json::Value::Null,
        };
        let mut run = serde_json::Map::new();
        for (p, c) in &def.run {
            run.insert(p.clone(), cell(c));
        }
        let steps: Vec<serde_json::Value> = def
            .steps
            .iter()
            .map(|s| {
                let mut step = serde_json::Map::new();
                step.insert("name".into(), serde_json::json!(s.name));
                for (p, c) in &s.cells {
                    step.insert(p.clone(), cell(c));
                }
                serde_json::Value::Object(step)
            })
            .collect();
        RecipeRun {
            name: name.to_owned(),
            hash: hash.to_owned(),
            values: Some(serde_json::json!({ "run": run, "steps": steps })),
            asked: asked
                .iter()
                .map(|a| AskedRun {
                    typed: given.iter().any(|g| g.step == a.step && g.param == a.param),
                    asked: a.clone(),
                })
                .collect(),
            steps: def.steps.iter().map(|s| s.name.clone()).collect(),
        }
    }
}

/// An asked value as a run used it (D111): the cell and its value, and
/// whether a person gave it with the start (`"from": "operator"` in the
/// log) or it was the recipe's default (`"from": "default"`).
#[derive(Clone, Debug, PartialEq)]
pub struct AskedRun {
    pub asked: Asked,
    pub typed: bool,
}

/// Who set an override, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct OverrideBy {
    pub user: String,
    pub since: chrono::DateTime<chrono::Local>,
    /// The cycle that took it.
    cycle: u64,
}

/// An override that is on ([`Gateway::overrides`]).
#[derive(Clone, Debug, PartialEq)]
pub struct OverrideOn {
    pub device: DeviceId,
    /// `None` if this gateway did not see it set.
    pub by: Option<OverrideBy>,
}

impl OverrideOn {
    /// "by service since 14:05", with the day if it was not today.
    pub fn by_text(&self) -> Option<String> {
        let by = self.by.as_ref()?;
        let today = chrono::Local::now().date_naive() == by.since.date_naive();
        let format = if today { "%H:%M" } else { "%Y-%m-%d %H:%M" };
        Some(format!("by {} since {}", by.user, by.since.format(format)))
    }
}

/// A start waiting for its recipe's table to reach the system's slot.
#[derive(Clone, Copy, Debug)]
struct PendingStart {
    /// Made when the start was checked, with the behavior's version then.
    request: Request,
}

/// A change to the behavior library (D77). It never reaches the command
/// queue: the gateway checks it, writes the owner's file, and hands the
/// compiled trees to the cyclic task.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Save `behavior`, replacing the owner's behavior of that name or
    /// adding it, with `states` as the owner's whole list of states.
    Save {
        states: Vec<String>,
        behavior: Box<BehaviorDef>,
    },
    /// Delete the owner's behavior called `name`.
    Delete { name: String },
    /// Give the owner's behavior `from` the name `to`. Refused if a
    /// behavior of the tool names it, as a save would be.
    Rename { from: String, to: String },
    /// Declare the system's settings anew (Goal 13, D141): each saved
    /// value is kept by name, and one outside its setting's new limits
    /// refuses the change.
    Settings { settings: Vec<SettingDef> },
}

/// Why a change to the behavior library was not made.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("{0}")]
    Denied(Denial),
    /// The owner's file would not load with the change. The message
    /// names the owner, the behavior, the node, and the key.
    #[error("{0}")]
    Problem(String),
    /// The owner's file could not be written; nothing was changed.
    #[error("{0}")]
    File(String),
}

/// What became of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordResult {
    /// Not sent.
    Denied(Denial),
    /// On the queue since this cycle, waiting for its outcome.
    Sent { cycle: u64 },
    /// The cyclic task's outcome. Final.
    Done(Outcome),
    /// No outcome came within [`NO_OUTCOME_CYCLES`]: the outcome ring was
    /// full, or the task stopped.
    NoOutcome,
}

/// One request, whatever happened to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub seq: u32,
    pub time: SystemTime,
    pub user: String,
    pub level: Level,
    /// The application that asked, such as `vc-operator`.
    pub source: &'static str,
    pub tab: Option<Tab>,
    /// The device name, the signal name, or `tool` for All off.
    pub target: String,
    /// `None` for a command that does not resolve.
    pub command: Option<CommandId>,
    /// In the target's unit: the setpoint, 1 or 0 for a digital output,
    /// the frequency in Hz for a toggle.
    pub value: Option<f32>,
    pub result: RecordResult,
    /// For a recipe's save or a start with one (Goal 9).
    pub recipe: Option<RecipeRun>,
    /// What a denial does not say on its own, such as what is wrong with
    /// an invalid recipe.
    pub detail: Option<String>,
    /// For a save of a system's settings (Goal 13): each that changed,
    /// with its old and new value.
    pub changes: Vec<SettingChange>,
}

/// The gateway in front of one link to the cyclic task. Never blocks.
pub struct Gateway {
    client: ClientEnd,
    /// The link's description, with its owners as last saved.
    description: IoDescription,
    /// The behaviors as saved, when they can be changed here.
    library: Option<Library>,
    /// Loads for the cyclic task, oldest first. One is sent at a time,
    /// and one the task refused is sent again: its file is written, so
    /// the task must come to hold it.
    loads: VecDeque<Box<Load>>,
    /// The front of `loads` has been sent and not yet come back.
    load_sent: bool,
    /// Beside each of `loads`: for a recipe's table, the start that waits
    /// for it (Goal 9). Such a load is not sent again if refused.
    load_starts: VecDeque<Option<PendingStart>>,
    /// The recipes as saved, when they can be changed and run here.
    recipes: Option<RecipeLibrary>,
    /// The systems' settings as saved (Goal 13), when they can be changed
    /// here.
    settings: Option<SettingsFile>,
    /// The key of the last recipe table made.
    recipe_key: u32,
    /// Per owner: the recipe its running or last behavior was started
    /// with, for the step entries and the Recipe tab.
    recipe_runs: Vec<Option<RecipeRun>>,
    /// The run screen as saved, when there is one here (Goal 10).
    run_screen: Option<RunScreenFile>,
    /// The Manual tab's layout as saved, when there is one here (Goal 14).
    layout: Option<LayoutFile>,
    policy: Policy,
    source: &'static str,
    cycle_rate_hz: f64,
    /// What empties the outcome and event rings (D114); `None` only if
    /// the client's feed had already been taken.
    drain: Option<RingDrain>,
    /// Drains `drain` every few milliseconds, drawn or not.
    drain_thread: Option<DrainThread>,
    /// As of the last [`Gateway::poll`].
    snapshot: Snapshot,
    next_seq: u32,
    records: VecDeque<Record>,
    /// Records in `Sent`.
    waiting: usize,
    /// Where finished entries go, if anywhere.
    log: Option<CommandLog>,
    /// Every entry written, newest last, for the Datalog tab. Kept even
    /// while the log cannot be written.
    entries: VecDeque<Entry>,
    /// Entries written since the start, including those since dropped
    /// from `entries`.
    written: u64,
    /// Each device's interlock reasons, in device-file order, for
    /// [`Denial::Interlocked`]. Leaked once here so a denial stays `Copy`;
    /// a gateway lives as long as its application.
    reasons: Vec<Vec<&'static str>>,
    /// Per system of the device file, the two [`Denial::Mode`] texts: in
    /// Behavior mode, in Manual. Leaked once, like `reasons`.
    modes: Vec<[&'static str; 2]>,
    /// Per owner, in the description's order: who started the behavior it
    /// is running or ran last, and whether it is still running, as the
    /// events say. For the `user` of a behavior's log entries.
    started_by: Vec<(Option<String>, bool)>,
    /// Per device: who set the override that is on, or is on its way out of the
    /// snapshot.
    overridden_by: Vec<Option<OverrideBy>>,
    /// What the recorder needs to know of starts and log shapes, shared
    /// with the ring drain (Goal 12).
    book: SharedBook,
    /// Writes the run files, when process data is recorded here.
    recorder: Option<Recorder>,
}

impl Gateway {
    /// A gateway for `client`. `source` names the application in the
    /// records; `cycle_rate_hz` turns toggle settings into frequencies.
    ///
    /// Starts a thread that empties the task's outcome and event rings
    /// every [`DRAIN_PERIOD`](crate::DRAIN_PERIOD), so that nothing is lost
    /// while `poll` is not called (D114).
    pub fn new(
        mut client: ClientEnd,
        policy: Policy,
        source: &'static str,
        cycle_rate_hz: f64,
    ) -> Self {
        let drain = client
            .take_feed()
            .map(|feed| RingDrain::new(feed, cycle_rate_hz));
        let drain_thread = drain.as_ref().and_then(RingDrain::spawn);
        let snapshot = Snapshot::for_description(client.description());
        let reasons = client
            .description()
            .devices
            .iter()
            .map(|d| {
                d.interlocks
                    .iter()
                    .map(|i| &*Box::leak(i.reason.clone().into_boxed_str()))
                    .collect()
            })
            .collect();
        let modes = client
            .description()
            .systems
            .iter()
            .map(|s| {
                let name = if s.title.is_empty() {
                    &s.name
                } else {
                    &s.title
                };
                [
                    format!("{name} is in Behavior mode"),
                    format!("{name} is in Manual"),
                ]
                .map(|text| &*Box::leak(text.into_boxed_str()))
            })
            .collect();
        let description_devices = client.description().devices.len();
        Self {
            description: client.description().clone(),
            library: None,
            loads: VecDeque::new(),
            load_sent: false,
            load_starts: VecDeque::new(),
            recipes: None,
            settings: None,
            recipe_key: 0,
            recipe_runs: Vec::new(),
            run_screen: None,
            layout: None,
            client,
            policy,
            source,
            cycle_rate_hz,
            drain,
            drain_thread,
            snapshot,
            next_seq: 1,
            records: VecDeque::new(),
            waiting: 0,
            log: None,
            entries: VecDeque::new(),
            written: 0,
            overridden_by: vec![None; description_devices],
            reasons,
            modes,
            started_by: Vec::new(),
            book: SharedBook::default(),
            recorder: None,
        }
    }

    /// Record process data with `recorder` from now on (Goal 12): the
    /// ring drain hands it the rows and the runs, drawn or not (D114).
    pub fn set_recorder(&mut self, recorder: Recorder) {
        if let (Some(drain), Some(link)) = (&self.drain, recorder.link()) {
            drain.set_process(Process::new(
                link,
                self.book.clone(),
                self.description.clone(),
                self.cycle_rate_hz,
            ));
        }
        self.recorder = Some(recorder);
    }

    /// The runs directory, or `None` without a recorder.
    pub fn runs_dir(&self) -> Option<&std::path::Path> {
        self.recorder.as_ref().map(Recorder::dir)
    }

    /// What stops process data being written, or `None` while it is or
    /// there is no recorder.
    pub fn recorder_problem(&self) -> Option<String> {
        self.recorder.as_ref().and_then(Recorder::problem)
    }

    /// A warning that the runs directory is short of space (D135).
    pub fn runs_low_space(&self) -> Option<String> {
        self.recorder.as_ref().and_then(Recorder::low_space)
    }

    /// What reads the recorded runs (D137), to be called off the UI
    /// thread; `None` without a recorder. Looking at runs is open to
    /// everyone (D61).
    pub fn runs(&self) -> Option<Runs> {
        self.recorder.as_ref().map(Recorder::runs)
    }

    /// Whether [`Gateway::export_run`] is allowed for `session`: the level
    /// of `run_data.export`, and a recorder to read from.
    pub fn check_export(&self, session: &Session) -> Result<(), Denial> {
        if self.recorder.is_none() {
            return Err(Denial::Unknown);
        }
        let needs = self.policy.required_at(RUN_DATA_EXPORT, Place::None);
        if session.level() < needs {
            return Err(Denial::Level(needs));
        }
        Ok(())
    }

    /// Write run `id` as `<id>.csv` and `<id>.json` into `folder` (D140).
    /// Recorded and logged as `run_data.export`, with the folder. The
    /// paths written.
    pub fn export_run(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        id: &str,
        folder: &std::path::Path,
    ) -> Result<Vec<std::path::PathBuf>, EditError> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let result = self
            .check_export(session)
            .map_err(EditError::Denied)
            .and_then(|()| {
                let runs = self.runs().ok_or(EditError::Denied(Denial::Unknown))?;
                let file = runs
                    .read(id)
                    .map_err(|e| EditError::Problem(e.to_string()))?;
                crate::runs::export(&file, folder)
                    .map_err(|e| EditError::File(format!("{}: {e}", folder.display())))
            });
        let record = Record {
            seq,
            time: SystemTime::now(),
            user: session.user().to_owned(),
            level: session.level(),
            source: self.source,
            tab,
            target: id.to_owned(),
            command: Some(RUN_DATA_EXPORT),
            value: None,
            result: match &result {
                Ok(_) => RecordResult::Done(Outcome {
                    seq,
                    cycle: self.snapshot.cycle,
                    result: CommandResult::Applied,
                }),
                Err(EditError::Denied(denial)) => RecordResult::Denied(*denial),
                Err(EditError::Problem(_)) => {
                    RecordResult::Denied(Denial::Refused("the run could not be read"))
                }
                Err(EditError::File(_)) => {
                    RecordResult::Denied(Denial::Refused("the files could not be written"))
                }
            },
            recipe: None,
            changes: Vec::new(),
            detail: match &result {
                Ok(_) => Some(format!("to {}", folder.display())),
                Err(EditError::Problem(text) | EditError::File(text)) => Some(text.clone()),
                Err(EditError::Denied(_)) => None,
            },
        };
        self.push(record);
        self.write_record(self.records.len() - 1);
        result
    }

    /// Write `text`, a table of results drawn from the runs' indexes, as
    /// `name` into `folder` (Goal 13, D149). Allowed and logged as
    /// `run_data.export`, the target the file's name. The path written.
    pub fn export_table(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        name: &str,
        text: &str,
        folder: &std::path::Path,
    ) -> Result<std::path::PathBuf, EditError> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let path = folder.join(name);
        let result = self
            .check_export(session)
            .map_err(EditError::Denied)
            .and_then(|()| {
                std::fs::create_dir_all(folder)
                    .and_then(|()| std::fs::write(&path, text))
                    .map_err(|e| EditError::File(format!("{}: {e}", path.display())))
            })
            .map(|()| path.clone());
        let record = Record {
            seq,
            time: SystemTime::now(),
            user: session.user().to_owned(),
            level: session.level(),
            source: self.source,
            tab,
            target: name.to_owned(),
            command: Some(RUN_DATA_EXPORT),
            value: None,
            result: match &result {
                Ok(_) => RecordResult::Done(Outcome {
                    seq,
                    cycle: self.snapshot.cycle,
                    result: CommandResult::Applied,
                }),
                Err(EditError::Denied(denial)) => RecordResult::Denied(*denial),
                Err(_) => RecordResult::Denied(Denial::Refused("the file could not be written")),
            },
            recipe: None,
            changes: Vec::new(),
            detail: match &result {
                Ok(_) => Some(format!("to {}", folder.display())),
                Err(EditError::Problem(text) | EditError::File(text)) => Some(text.clone()),
                Err(EditError::Denied(_)) => None,
            },
        };
        self.push(record);
        self.write_record(self.records.len() - 1);
        result
    }

    /// Run files written whole since the start.
    pub fn runs_finished(&self) -> u64 {
        self.recorder.as_ref().map_or(0, Recorder::finished)
    }

    /// The log shapes as saved, for the recorder's headers.
    fn share_log_shapes(&self) {
        if let Some(library) = &self.library {
            self.book.lock().set_shapes(library.behaviors());
        }
    }

    /// Tell the ring drain every system's settings, for a run's header
    /// (Goal 13).
    fn share_settings(&self) {
        let (Some(library), Some(file)) = (&self.library, &self.settings) else {
            return;
        };
        let mut all = std::collections::HashMap::new();
        for owner in &library.behaviors().owners {
            let (Owner::System(system), Some(values)) = (owner.owner, file.system(&owner.name))
            else {
                continue;
            };
            let headers = owner
                .settings
                .iter()
                .zip(&values.values)
                .zip(&values.saved)
                .map(|((s, v), saved)| crate::run_file::SettingHeader {
                    name: s.name.clone(),
                    title: s.title.clone(),
                    value: *v,
                    unit: s.unit().map(str::to_owned),
                    default: !saved,
                })
                .collect();
            all.insert(system, headers);
        }
        self.book.lock().set_settings(all);
    }

    /// Request `seq`, `command`, was sent for `session`: tell the ring
    /// drain who asked, and with which recipe, for a run's header.
    fn note_sent(
        &self,
        seq: u32,
        command: &Command,
        user: &str,
        level: Level,
        recipe: Option<RecipeRun>,
    ) {
        let Command::Behavior {
            owner,
            behavior,
            action,
            ..
        } = *command
        else {
            return;
        };
        let mut book = self.book.lock();
        match action {
            BehaviorAction::Start => book.start_sent(
                seq,
                owner,
                StartInfo {
                    behavior,
                    user: user.to_owned(),
                    level,
                    recipe,
                },
            ),
            BehaviorAction::Abort | BehaviorAction::Halt => {
                book.stop_sent(seq, owner, user.to_owned());
            }
            BehaviorAction::Retry => {}
        }
    }

    /// Write every entry from now on to `log`, starting with each
    /// `access.toml` lowering (D56).
    pub fn set_log(&mut self, log: CommandLog) {
        self.log = Some(log);
        let lowerings = self.policy.lowerings().to_vec();
        for lowering in lowerings {
            self.write(Body::Policy(lowering), chrono::Local::now());
        }
        // What can be bypassed, and by whom (Goal 6).
        let mut notes = Vec::new();
        for (n, d) in self.description().devices.iter().enumerate() {
            let id = u16::try_from(n).ok().map(DeviceId);
            for (k, i) in d.interlocks.iter().enumerate() {
                if !i.overridable {
                    notes.push(Body::InterlockPolicy {
                        device: d.name.clone(),
                        key: format!("interlock {}", k + 1),
                        detail: format!("{}: cannot be overridden", i.reason),
                    });
                }
                // What moves a device with nobody asking (Goal 8).
                if let Some(command) = i.on_lost
                    && let Some(sent) = vc_api::registry::device_command_id(d.kind, command)
                {
                    let delay = match i.on_lost_delay_ms {
                        0 => String::new(),
                        ms => format!(" after {ms} ms"),
                    };
                    let can = if i.overridable { "can" } else { "cannot" };
                    notes.push(Body::InterlockPolicy {
                        device: d.name.clone(),
                        key: format!("interlock {} on_lost", k + 1),
                        detail: format!(
                            "{}: sends {} when lost{delay}; {can} be overridden",
                            i.reason,
                            sent.as_str()
                        ),
                    });
                }
            }
            if d.can_override() {
                for cmd in [INTERLOCK_OVERRIDE, INTERLOCK_RELEASE] {
                    let level = self.policy.required(cmd, id);
                    let default = vc_api::spec(cmd.as_str()).map(|s| s.default_level);
                    if Some(level) != default {
                        notes.push(Body::InterlockPolicy {
                            device: d.name.clone(),
                            key: cmd.as_str().to_owned(),
                            detail: format!("needs {}", level.name()),
                        });
                    }
                }
            }
        }
        for body in notes {
            self.write(body, chrono::Local::now());
        }
    }

    /// Let behaviors be saved and deleted here, in `library`.
    pub fn set_library(&mut self, library: Library) {
        self.library = Some(library);
        self.share_log_shapes();
    }

    /// The behaviors as saved, with their definitions for the editor.
    pub fn library(&self) -> Option<&Library> {
        self.library.as_ref()
    }

    /// Let recipes be saved, deleted, and started with here (Goal 9).
    /// Needs the behavior library, which they are checked against.
    pub fn set_recipes(&mut self, recipes: RecipeLibrary) {
        self.recipes = Some(recipes);
    }

    /// The recipes as saved, each with whether it is valid.
    pub fn recipes(&self) -> Option<&RecipeLibrary> {
        self.recipes.as_ref()
    }

    /// The recipe owner `owner` (its place in the description) is running
    /// or ran last, as it was when started: a later save does not change
    /// it (D99).
    pub fn running_recipe(&self, owner: usize) -> Option<&RecipeRun> {
        self.recipe_runs.get(owner)?.as_ref()
    }

    /// Use `file` as the run screen (Goal 10). Without one, `run.start`
    /// and `run.stop` start and stop nothing.
    pub fn set_run_screen(&mut self, file: RunScreenFile) {
        self.run_screen = Some(file);
    }

    /// The run screen as saved, with where its file is.
    pub fn run_screen(&self) -> Option<&RunScreenFile> {
        self.run_screen.as_ref()
    }

    /// Use `file` as the Manual tab's layout (Goal 14, D155).
    pub fn set_layout(&mut self, file: LayoutFile) {
        self.layout = Some(file);
    }

    /// The layout as saved, with where its file is.
    pub fn layout(&self) -> Option<&LayoutFile> {
        self.layout.as_ref()
    }

    /// Whether [`Gateway::save_layout`] would be let through the level
    /// now, for the Manual tab's Edit.
    pub fn check_layout_save(&self, session: &Session) -> Result<(), Denial> {
        if self.layout.is_none() {
            return Err(Denial::Unknown);
        }
        let needs = self.policy.required_at(LAYOUT_SAVE, Place::None);
        if session.level() < needs {
            return Err(Denial::Level(needs));
        }
        Ok(())
    }

    /// Check `def` and write it to `layout.json` (D154, D155); the Manual
    /// tab draws it at once. Recorded and logged as `layout.save`. Nothing
    /// reaches the cyclic task, so a behavior that is running keeps
    /// running.
    pub fn save_layout(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        def: vc_config::LayoutDef,
    ) -> Result<(), EditError> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let result = self
            .check_layout_save(session)
            .map_err(EditError::Denied)
            .and_then(|()| {
                let file = self
                    .layout
                    .as_ref()
                    .ok_or(EditError::Denied(Denial::Unknown))?;
                match file.problems(&def).first() {
                    Some(problem) => Err(EditError::Problem(problem.to_string())),
                    None => Ok(()),
                }
            })
            .and_then(|()| {
                self.layout
                    .as_mut()
                    .ok_or(EditError::Denied(Denial::Unknown))?
                    .write(def)
                    .map_err(EditError::File)
            });
        self.record_tool_edit(
            seq,
            session,
            tab,
            LAYOUT_SAVE,
            "the layout has a problem",
            &result,
        );
        result
    }

    /// Record and log a save of a file of the tool's: `command`, refused
    /// (`problem` says why when the file has one) or done, with the
    /// problem's text or the file's error.
    fn record_tool_edit(
        &mut self,
        seq: u32,
        session: &Session,
        tab: Option<Tab>,
        command: CommandId,
        problem: &'static str,
        result: &Result<(), EditError>,
    ) {
        let record = Record {
            seq,
            time: SystemTime::now(),
            user: session.user().to_owned(),
            level: session.level(),
            source: self.source,
            tab,
            target: "tool".to_owned(),
            command: Some(command),
            value: None,
            result: match result {
                Ok(()) => RecordResult::Done(Outcome {
                    seq,
                    cycle: self.snapshot.cycle,
                    result: CommandResult::Applied,
                }),
                Err(EditError::Denied(denial)) => RecordResult::Denied(*denial),
                Err(EditError::Problem(_)) => RecordResult::Denied(Denial::Refused(problem)),
                Err(EditError::File(_)) => {
                    RecordResult::Denied(Denial::Refused("the file could not be written"))
                }
            },
            recipe: None,
            changes: Vec::new(),
            detail: match result {
                Err(EditError::Problem(text) | EditError::File(text)) => Some(text.clone()),
                _ => None,
            },
        };
        self.push(record);
        self.write_record(self.records.len() - 1);
    }

    /// The objects of `screen` whose behavior, recipe, reading, or owner
    /// does not match the tool now (D107): drawn greyed with the reason,
    /// and the rest of the screen works. At most one per object.
    pub fn run_screen_marks(&self, screen: &RunScreen) -> Vec<ObjectProblem> {
        vc_config::check_run_screen(screen, &ToolNames(self))
    }

    /// What a save of `screen` would refuse, first to last (D113): its
    /// placement, then each button on the wrong kind of behavior. The
    /// code a save uses, for a draft to show after each change.
    pub fn run_screen_problems(&self, screen: &RunScreen) -> Vec<RunProblem> {
        let mut problems = screen.placement_problems();
        problems.extend(
            self.run_screen_marks(screen)
                .into_iter()
                .filter(|m| m.refuses_save)
                .map(|m| RunProblem {
                    object: screen
                        .objects
                        .get(m.object)
                        .map(|o| (m.object, o.kind.object_type())),
                    text: m.text,
                }),
        );
        problems
    }

    /// The systems' settings as saved (Goal 13, D141), after
    /// [`Gateway::set_library`]: from now on `settings.save` is accepted,
    /// and every system's table goes to the cyclic task, before which a
    /// tree reads no setting.
    pub fn set_settings(&mut self, file: SettingsFile) {
        if let Some(library) = &self.library {
            let settings = file.entries(library.behaviors());
            if !settings.is_empty() {
                self.loads.push_back(Box::new(Load {
                    version: library.version,
                    entries: Vec::new(),
                    states: Vec::new(),
                    recipes: Vec::new(),
                    settings,
                    result: None,
                }));
                self.load_starts.push_back(None);
                self.exchange_loads();
            }
        }
        self.settings = Some(file);
        self.share_settings();
    }

    /// The systems' settings as saved, if they can be changed here.
    pub fn settings(&self) -> Option<&SettingsFile> {
        self.settings.as_ref()
    }

    /// Whether [`Gateway::save_settings`] would be let through for
    /// `system` now, for the Save button: the level of `settings.save` on
    /// that system, and no behavior of it running, held, or aborting
    /// (D142).
    pub fn check_settings_save(&self, session: &Session, system: &str) -> Result<(), Denial> {
        let (o, described) = self
            .description
            .owners
            .iter()
            .enumerate()
            .find(|(_, d)| d.name == system && d.owner != Owner::Tool)
            .ok_or(Denial::Unknown)?;
        if self.settings.is_none() || self.library.is_none() || described.settings.is_empty() {
            return Err(Denial::Unknown);
        }
        let needs = self
            .policy
            .required_at(SETTINGS_SAVE, Place::Owner(described.owner));
        if session.level() < needs {
            return Err(Denial::Level(needs));
        }
        if self
            .snapshot
            .owners
            .get(o)
            .is_some_and(|s| s.run.is_active())
        {
            return Err(Denial::Refused(SYSTEM_RUNNING));
        }
        Ok(())
    }

    /// Save `system`'s settings: `values` has one per declared setting, in
    /// order, `None` for its default. Checks the level, the running
    /// system, and each value against its limits, with nothing clamped
    /// (D99); writes `settings.json`; and hands the system's table to the
    /// cyclic task. Recorded and logged as `settings.save`, with each
    /// setting that changed and its old and new value (D142).
    pub fn save_settings(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        system: &str,
        values: &[Option<f64>],
    ) -> Result<(), EditError> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let result = self.try_save_settings(session, system, values);
        if result.is_ok() {
            self.share_settings();
        }
        let changes = result.as_ref().map_or_else(|_| Vec::new(), Clone::clone);
        let record = Record {
            seq,
            time: SystemTime::now(),
            user: session.user().to_owned(),
            level: session.level(),
            source: self.source,
            tab,
            target: system.to_owned(),
            command: Some(SETTINGS_SAVE),
            value: None,
            result: match &result {
                Ok(_) => RecordResult::Done(Outcome {
                    seq,
                    cycle: self.snapshot.cycle,
                    result: CommandResult::Applied,
                }),
                Err(EditError::Denied(denial)) => RecordResult::Denied(*denial),
                Err(EditError::Problem(_)) => {
                    RecordResult::Denied(Denial::Refused("a setting has a problem"))
                }
                Err(EditError::File(_)) => {
                    RecordResult::Denied(Denial::Refused("the file could not be written"))
                }
            },
            recipe: None,
            detail: match &result {
                Ok(changes) if changes.is_empty() => Some("nothing changed".to_owned()),
                Ok(changes) => Some(
                    changes
                        .iter()
                        .map(SettingChange::text)
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
                Err(EditError::Problem(text) | EditError::File(text)) => Some(text.clone()),
                Err(EditError::Denied(_)) => None,
            },
            changes,
        };
        self.push(record);
        self.write_record(self.records.len() - 1);
        result.map(|_| ())
    }

    fn try_save_settings(
        &mut self,
        session: &Session,
        system: &str,
        values: &[Option<f64>],
    ) -> Result<Vec<SettingChange>, EditError> {
        self.check_settings_save(session, system)
            .map_err(EditError::Denied)?;
        let unknown = EditError::Denied(Denial::Unknown);
        let library = self.library.as_ref().ok_or(unknown.clone())?;
        let file = self.settings.as_mut().ok_or(unknown.clone())?;
        let behaviors = library.behaviors();
        let owner = behaviors.owner(system).ok_or(unknown.clone())?;
        if values.len() != owner.settings.len() {
            return Err(EditError::Problem(format!(
                "system `{system}` has {} settings, and {} values were given",
                owner.settings.len(),
                values.len()
            )));
        }
        let old = file.system(system).ok_or(unknown)?.clone();
        let mut new = old.clone();
        for (n, (setting, value)) in owner.settings.iter().zip(values).enumerate() {
            match value {
                None => {
                    new.values[n] = setting.default;
                    new.saved[n] = false;
                }
                Some(v) => {
                    let (lo, hi) = setting.limits;
                    if !v.is_finite() || !(lo..=hi).contains(v) {
                        let unit = setting.unit().map(|u| format!(" {u}")).unwrap_or_default();
                        return Err(EditError::Problem(format!(
                            "setting `{}`: {v}{unit} is outside the limits, {lo} to {hi}{unit}",
                            setting.name
                        )));
                    }
                    new.values[n] = *v;
                    new.saved[n] = true;
                }
            }
        }
        let changes = crate::settings::changes(owner, &old, &new);
        let entry = crate::settings::entry(owner, &new);
        let mut all = file.values().clone();
        if let Some(into) = all.systems.iter_mut().find(|s| s.system == system) {
            *into = new;
        }
        file.write(all, behaviors).map_err(EditError::File)?;
        if let Some(entry) = entry {
            self.loads.push_back(Box::new(Load {
                version: library.version,
                entries: Vec::new(),
                states: Vec::new(),
                recipes: Vec::new(),
                settings: vec![entry],
                result: None,
            }));
            self.load_starts.push_back(None);
            self.exchange_loads();
        }
        Ok(changes)
    }

    /// Whether [`Gateway::save_run_screen`] would be let through the
    /// level now, for the Edit button.
    pub fn check_run_screen_save(&self, session: &Session) -> Result<(), Denial> {
        if self.run_screen.is_none() {
            return Err(Denial::Unknown);
        }
        let needs = self.policy.required_at(RUN_SCREEN_SAVE, Place::None);
        if session.level() < needs {
            return Err(Denial::Level(needs));
        }
        Ok(())
    }

    /// Check `screen` as [`Gateway::run_screen_problems`] does and write
    /// it to `run.json` (D107). Recorded and logged as `run_screen.save`.
    /// A behavior that is running keeps running: the cyclic task never
    /// sees the screen.
    pub fn save_run_screen(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        screen: RunScreen,
    ) -> Result<(), EditError> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let result = self
            .check_run_screen_save(session)
            .map_err(EditError::Denied)
            .and_then(|()| match self.run_screen_problems(&screen).first() {
                Some(problem) => Err(EditError::Problem(problem.to_string())),
                None => Ok(()),
            })
            .and_then(|()| {
                self.run_screen
                    .as_mut()
                    .ok_or(EditError::Denied(Denial::Unknown))?
                    .write(screen)
                    .map_err(EditError::File)
            });
        self.record_tool_edit(
            seq,
            session,
            tab,
            RUN_SCREEN_SAVE,
            "the run screen has a problem",
            &result,
        );
        result
    }

    /// Whether [`Gateway::run_start`] would start `behavior` of `owner`,
    /// on `recipe` for a recipe button or selector, now: the level of
    /// `run.start` for that behavior, the object on the saved screen, the
    /// mode, and the recipe as last read. For a button's greying.
    pub fn check_run_start(
        &self,
        session: &Session,
        owner: Owner,
        behavior: BehaviorId,
        recipe: Option<&str>,
    ) -> Result<(), Denial> {
        let command = Command::Behavior {
            owner,
            behavior,
            action: BehaviorAction::Start,
            recipe: recipe.map(|_| RecipeKey(0)),
        };
        self.decide_as(session, &command, Some(recipe))?;
        if let Some(recipe) = recipe {
            let file = self
                .recipes
                .as_ref()
                .and_then(|r| r.get(recipe))
                .ok_or(Denial::RecipeInvalid)?;
            self.recipe_for(file, owner, behavior)?;
        }
        Ok(())
    }

    /// Start `behavior` of `owner` from the Run tab (Goal 10, D109): as
    /// `behavior.start`, or [`Gateway::start_recipe`] with `recipe` and
    /// the asked values `given`, at `run.start`'s level and only for what
    /// is on the saved run screen. Recorded and logged as `run.start`.
    pub fn run_start(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        owner: Owner,
        behavior: BehaviorId,
        recipe: Option<&str>,
        given: &[Asked],
    ) -> Result<u32, Denial> {
        match recipe {
            Some(recipe) => {
                self.start_recipe_as(session, tab, owner, behavior, recipe, given, true)
            }
            None => {
                let command = Command::Behavior {
                    owner,
                    behavior,
                    action: BehaviorAction::Start,
                    recipe: None,
                };
                self.send_as(session, tab, command, Some(None))
            }
        }
    }

    /// Whether [`Gateway::run_act`] would abort or retry `behavior` now.
    pub fn check_run_act(
        &self,
        session: &Session,
        owner: Owner,
        behavior: BehaviorId,
        action: BehaviorAction,
    ) -> Result<(), Denial> {
        let command = Command::Behavior {
            owner,
            behavior,
            action,
            recipe: None,
        };
        self.decide_as(session, &command, Some(None)).map(|_| ())
    }

    /// The Abort or Retry of a behavior's button on the Run tab (D110,
    /// D123): the owner's Abort or Retry, for a behavior that is on the
    /// saved run screen and is the one running, or held. Recorded and
    /// logged as `run.abort` or `run.retry`. There is no Halt here: Halt
    /// is the Behaviors tab's, at Service.
    pub fn run_act(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        owner: Owner,
        behavior: BehaviorId,
        action: BehaviorAction,
    ) -> Result<u32, Denial> {
        let command = Command::Behavior {
            owner,
            behavior,
            action,
            recipe: None,
        };
        self.send_as(session, tab, command, Some(None))
    }

    /// What a start of `recipe` with `given` would find wrong with the
    /// values (D111), as the start checks them: for an asked-values table
    /// to mark a value and grey its button.
    pub fn check_asked(
        &self,
        recipe: &str,
        given: &[Asked],
    ) -> Result<(), Vec<vc_config::RecipeProblem>> {
        let problem = |text: String| {
            vec![vc_config::RecipeProblem {
                step: None,
                param: None,
                text,
            }]
        };
        let (Some(library), Some(recipes)) = (self.library.as_ref(), self.recipes.as_ref()) else {
            return Err(problem("there are no recipes here".into()));
        };
        let Some(def) = recipes.get(recipe).and_then(|f| f.def.as_ref()) else {
            return Err(problem(format!("there is no recipe `{recipe}`")));
        };
        let def = vc_config::with_asked(def, given).map_err(|p| vec![p])?;
        vc_config::check_recipe(&def, library.behaviors()).map(|_| ())
    }

    /// `owner.behavior`, as the run screen names it.
    fn behavior_name(&self, owner: Owner, behavior: BehaviorId) -> Option<String> {
        let (_, o) = self.description.owner(owner)?;
        let b = o.behaviors.get(usize::from(behavior.0))?;
        Some(format!("{}.{}", o.name, b.name))
    }

    /// An object on the saved run screen opens this to `run.start`,
    /// `run.abort`, or `run.retry` (D109): for a start, a behavior button,
    /// a recipe button on `recipe`, or a recipe selector; for an abort or
    /// a retry, any of the three.
    fn on_run_screen(
        &self,
        owner: Owner,
        behavior: BehaviorId,
        action: BehaviorAction,
        recipe: Option<&str>,
    ) -> bool {
        let Some(screen) = self.run_screen.as_ref().and_then(|f| f.screen()) else {
            return false;
        };
        let Some(name) = self.behavior_name(owner, behavior) else {
            return false;
        };
        screen
            .objects
            .iter()
            .any(|o| match (&o.kind, action, recipe) {
                (kind, BehaviorAction::Abort | BehaviorAction::Retry, _) => {
                    kind.button().is_some_and(|b| b.behavior == name)
                }
                (ObjectKind::Button(b), BehaviorAction::Start, None) => b.behavior == name,
                (
                    ObjectKind::RecipeButton {
                        button, recipe: r, ..
                    },
                    BehaviorAction::Start,
                    Some(x),
                ) => button.behavior == name && r == x,
                (ObjectKind::RecipeSelect { button, .. }, BehaviorAction::Start, Some(_)) => {
                    button.behavior == name
                }
                _ => false,
            })
    }

    /// A system behavior that the tool's running behavior started, that is
    /// Held, and whose tool behavior has a button on the saved run screen:
    /// that button answers its hold with Retry, or aborts it alone so the
    /// tool's tree goes on (Goal 11 step 11.13, D121).
    fn held_under_screen_tool(
        &self,
        owner: Owner,
        behavior: BehaviorId,
        action: BehaviorAction,
    ) -> bool {
        if !matches!(action, BehaviorAction::Abort | BehaviorAction::Retry) || owner == Owner::Tool
        {
            return false;
        }
        let description = self.description();
        let status = |o: Owner| {
            description
                .owner(o)
                .and_then(|(n, _)| self.snapshot.owners.get(n))
        };
        let held = status(owner).is_some_and(|s| {
            s.from_tool && s.run == RunStatus::Held && s.behavior == Some(behavior)
        });
        let tool = status(Owner::Tool)
            .filter(|t| t.run.is_active())
            .and_then(|t| t.behavior);
        held && tool.is_some_and(|t| self.on_run_screen(Owner::Tool, t, action, None))
    }

    /// Whether [`Gateway::edit_recipe`] would be let through the level
    /// now, for a button: `id` is `recipe.save` or `recipe.delete`. The
    /// recipe itself is checked only by the edit.
    pub fn check_recipe_edit(&self, session: &Session, id: CommandId) -> Result<(), Denial> {
        if self.recipes.is_none()
            || self.library.is_none()
            || ![RECIPE_SAVE, RECIPE_DELETE].contains(&id)
        {
            return Err(Denial::Unknown);
        }
        let needs = self.policy.required_at(id, Place::None);
        if session.level() < needs {
            return Err(Denial::Level(needs));
        }
        Ok(())
    }

    /// Save, delete, or rename a recipe: check the level, check a saved
    /// recipe against its behavior, and write its file. Recorded and
    /// logged like a command, as `recipe.save` or `recipe.delete`, a save
    /// with the hash of what was written (D101). A recipe saved or
    /// deleted while a run uses it does not touch the run (D99).
    pub fn edit_recipe(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        edit: RecipeEdit,
    ) -> Result<(), EditError> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let (name, id) = match &edit {
            RecipeEdit::Save { name, .. } => (name.clone(), RECIPE_SAVE),
            RecipeEdit::Delete { name } => (name.clone(), RECIPE_DELETE),
            // A rename needs both; it is recorded as the one the level
            // lacks, or as a save.
            RecipeEdit::Rename { from, .. } => {
                let delete = self.check_recipe_edit(session, RECIPE_SAVE).is_ok()
                    && self.check_recipe_edit(session, RECIPE_DELETE).is_err();
                (
                    from.clone(),
                    if delete { RECIPE_DELETE } else { RECIPE_SAVE },
                )
            }
        };
        // What a rename made of it, for the log: the old name is the
        // target, the new one is said.
        let renamed = match &edit {
            RecipeEdit::Rename { to, .. } => Some(format!("renamed to `{to}`")),
            _ => None,
        };
        let result = self.try_recipe_edit(session, edit);
        let (recipe, detail) = match &result {
            Ok(hash) => (
                hash.as_ref().map(|h| RecipeRun {
                    name: name.clone(),
                    hash: h.clone(),
                    values: None,
                    asked: Vec::new(),
                    steps: Vec::new(),
                }),
                renamed,
            ),
            Err(EditError::Problem(text) | EditError::File(text)) => (None, Some(text.clone())),
            Err(_) => (None, None),
        };
        let record = Record {
            seq,
            time: SystemTime::now(),
            user: session.user().to_owned(),
            level: session.level(),
            source: self.source,
            tab,
            target: name,
            command: Some(id),
            value: None,
            result: match &result {
                Ok(_) => RecordResult::Done(Outcome {
                    seq,
                    cycle: self.snapshot.cycle,
                    result: CommandResult::Applied,
                }),
                Err(EditError::Denied(denial)) => RecordResult::Denied(*denial),
                Err(EditError::Problem(_)) => RecordResult::Denied(Denial::RecipeInvalid),
                Err(EditError::File(_)) => {
                    RecordResult::Denied(Denial::Refused("the file could not be written"))
                }
            },
            recipe,
            changes: Vec::new(),
            detail,
        };
        self.push(record);
        self.write_record(self.records.len() - 1);
        result.map(|_| ())
    }

    /// The edit; for a save, the hash of the file written.
    fn try_recipe_edit(
        &mut self,
        session: &Session,
        edit: RecipeEdit,
    ) -> Result<Option<String>, EditError> {
        let id = match &edit {
            RecipeEdit::Delete { .. } => RECIPE_DELETE,
            _ => RECIPE_SAVE,
        };
        self.check_recipe_edit(session, id)
            .map_err(EditError::Denied)?;
        if let RecipeEdit::Rename { .. } = edit {
            self.check_recipe_edit(session, RECIPE_DELETE)
                .map_err(EditError::Denied)?;
        }
        let unknown = EditError::Denied(Denial::Unknown);
        let (Some(library), Some(recipes)) = (self.library.as_ref(), self.recipes.as_mut()) else {
            return Err(unknown);
        };
        let behaviors = library.behaviors();
        match edit {
            RecipeEdit::Save { name, recipe } => {
                check_recipe_name(&name).map_err(EditError::Problem)?;
                RecipeLibrary::check(&recipe, behaviors)
                    .map_err(|p| EditError::Problem(vc_config::problems_text(&p)))?;
                let file = recipes
                    .write(&name, &recipe, behaviors)
                    .map_err(EditError::File)?;
                Ok(Some(file.hash.clone()))
            }
            RecipeEdit::Delete { name } => {
                if recipes.get(&name).is_none() {
                    return Err(unknown);
                }
                recipes.delete(&name).map_err(EditError::File)?;
                Ok(None)
            }
            RecipeEdit::Rename { from, to } => {
                check_recipe_name(&to).map_err(EditError::Problem)?;
                if recipes.get(&from).is_none() {
                    return Err(unknown);
                }
                if recipes.get(&to).is_some() {
                    return Err(EditError::Problem(format!(
                        "there is already a recipe `{to}`"
                    )));
                }
                recipes.rename(&from, &to).map_err(EditError::File)?;
                Ok(None)
            }
        }
    }

    /// Whether [`Gateway::start_recipe`] would start `behavior` of `owner`
    /// on some valid recipe now, for the Start button that opens the list
    /// of recipes: the level, the mode, and whether it is running. Each
    /// recipe is then checked with [`Gateway::check_start_recipe`].
    pub fn check_start_on_recipe(
        &self,
        session: &Session,
        owner: Owner,
        behavior: BehaviorId,
    ) -> Result<(), Denial> {
        let command = Command::Behavior {
            owner,
            behavior,
            action: BehaviorAction::Start,
            recipe: Some(RecipeKey(0)),
        };
        self.decide(session, &command).map(|_| ())
    }

    /// Whether [`Gateway::start_recipe`] would start `behavior` of `owner`
    /// on recipe `recipe` now, for a button and a picker: the checks a
    /// start makes, with the recipe as last read.
    pub fn check_start_recipe(
        &self,
        session: &Session,
        owner: Owner,
        behavior: BehaviorId,
        recipe: &str,
    ) -> Result<(), Denial> {
        self.check_start_on_recipe(session, owner, behavior)?;
        let file = self
            .recipes
            .as_ref()
            .and_then(|r| r.get(recipe))
            .ok_or(Denial::RecipeInvalid)?;
        self.recipe_for(file, owner, behavior).map(|_| ())
    }

    /// `file` is valid and for `behavior` of `owner`, or for the system
    /// behavior a tool behavior passes its recipe to: its values.
    fn recipe_for<'a>(
        &self,
        file: &'a crate::RecipeFile,
        owner: Owner,
        behavior: BehaviorId,
    ) -> Result<&'a vc_config::CheckedRecipe, Denial> {
        let checked = file.check.as_ref().map_err(|_| Denial::RecipeInvalid)?;
        let target = match owner {
            Owner::System(_) => Some((owner, behavior)),
            Owner::Tool => self
                .passes(behavior)
                .map(|t| (Owner::System(t.system), t.behavior)),
        };
        if target != Some((Owner::System(checked.system), checked.behavior)) {
            return Err(Denial::RecipeInvalid);
        }
        Ok(checked)
    }

    /// The system behavior tool behavior `behavior` passes its recipe to.
    fn passes(&self, behavior: BehaviorId) -> Option<vc_api::behavior::RecipeTarget> {
        self.description
            .owner(Owner::Tool)?
            .1
            .behaviors
            .get(usize::from(behavior.0))?
            .passes
    }

    /// Start `behavior` of `owner` on recipe `recipe` (Goal 9, D99): the
    /// file is read and checked again, compiled, and its table loaded into
    /// the system's slot; the start goes on the queue once the slot holds
    /// it. The run keeps that table whatever is saved later. Recorded and
    /// logged as `behavior.start`, with the recipe's name, its hash, and
    /// every value the run uses (D101).
    ///
    /// `given` holds the asked values a person gave (D111), each checked
    /// against its range again here; an asked cell not in it runs with
    /// its default. The log says which was which.
    pub fn start_recipe(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        owner: Owner,
        behavior: BehaviorId,
        recipe: &str,
        given: &[Asked],
    ) -> Result<u32, Denial> {
        self.start_recipe_as(session, tab, owner, behavior, recipe, given, false)
    }

    /// [`Gateway::start_recipe`], or with `run` the same start as
    /// `run.start` (Goal 10).
    #[allow(clippy::too_many_arguments)]
    fn start_recipe_as(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        owner: Owner,
        behavior: BehaviorId,
        recipe: &str,
        given: &[Asked],
        run: bool,
    ) -> Result<u32, Denial> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        self.recipe_key = self.recipe_key.wrapping_add(1);
        let key = RecipeKey(self.recipe_key);
        let command = Command::Behavior {
            owner,
            behavior,
            action: BehaviorAction::Start,
            recipe: Some(key),
        };
        let mut logged = None;
        let mut detail = None;
        let screen = run.then_some(Some(recipe));
        let decided = self.decide_as(session, &command, screen).and_then(|_| {
            let library = self.library.as_ref().ok_or(Denial::Unknown)?;
            let recipes = self.recipes.as_mut().ok_or(Denial::Unknown)?;
            let Some(file) = recipes.reread(recipe, library.behaviors()).cloned() else {
                detail = Some(format!("there is no recipe `{recipe}`"));
                return Err(Denial::RecipeInvalid);
            };
            detail = (!file.is_valid()).then(|| file.problem());
            let checked = self.recipe_for(&file, owner, behavior).inspect_err(|_| {
                if detail.is_none() {
                    let target = file.behavior().unwrap_or("?");
                    detail = Some(format!("`{recipe}` is for {target}"));
                }
            })?;
            let def = file.def.as_ref().ok_or(Denial::RecipeInvalid)?;
            // The values given take the place of the defaults, and are
            // checked against the range as a save checks them (D111).
            let (def, checked) = if given.is_empty() {
                (def.clone(), checked.clone())
            } else {
                let def = vc_config::with_asked(def, given).map_err(|p| {
                    detail = Some(p.to_string());
                    Denial::AskedInvalid
                })?;
                let checked = vc_config::check_recipe(&def, library.behaviors()).map_err(|p| {
                    detail = Some(vc_config::problems_text(&p));
                    Denial::AskedInvalid
                })?;
                (def, checked)
            };
            let mut table = checked.table(key).ok_or(Denial::RecipeInvalid)?;
            // Compiled against the behavior as saved now; the task refuses
            // it once that behavior is saved again (D99).
            let slot = library
                .behaviors()
                .owners
                .iter()
                .position(|o| o.owner == Owner::System(checked.system));
            table.version = slot.map_or(0, |o| library.slot_version(o, checked.behavior));
            logged = Some(RecipeRun::of_start(
                recipe,
                &file.hash,
                &def,
                &checked.asked,
                given,
            ));
            Ok((checked.system, table))
        });
        let result = match decided {
            Err(denial) => Err(denial),
            Ok((system, table)) => {
                let request = self.request(seq, command);
                let version = self.library.as_ref().map_or(0, |l| l.version);
                self.loads.push_back(Box::new(Load {
                    version,
                    entries: Vec::new(),
                    states: Vec::new(),
                    recipes: vec![RecipeEntry {
                        system,
                        table: Some(table),
                    }],
                    settings: Vec::new(),
                    result: None,
                }));
                self.load_starts.push_back(Some(PendingStart { request }));
                self.note_sent(
                    seq,
                    &command,
                    session.user(),
                    session.level(),
                    logged.clone(),
                );
                Ok(())
            }
        };
        let record = Record {
            seq,
            time: SystemTime::now(),
            user: session.user().to_owned(),
            level: session.level(),
            source: self.source,
            tab,
            target: self.target_name(&command),
            command: Some(if run { RUN_START } else { BEHAVIOR_START }),
            value: None,
            result: match result {
                Ok(()) => {
                    self.waiting += 1;
                    RecordResult::Sent {
                        cycle: self.snapshot.cycle,
                    }
                }
                Err(denial) => RecordResult::Denied(denial),
            },
            recipe: logged,
            changes: Vec::new(),
            detail: detail.filter(|_| result.is_err()),
        };
        let denied = matches!(record.result, RecordResult::Denied(_));
        self.push(record);
        if denied {
            self.write_record(self.records.len() - 1);
        } else {
            self.exchange_loads();
        }
        result.map(|()| seq)
    }

    /// Whether the node statuses in owner `owner`'s part of the snapshot
    /// are of the tree now saved for that behavior: `false` once the
    /// behavior it last ran has been saved again or moved.
    pub fn statuses_current(&self, owner: usize) -> bool {
        let Some(status) = self.snapshot.owners.get(owner) else {
            return false;
        };
        match (&self.library, status.behavior) {
            (Some(library), Some(b)) => library.slot_version(owner, b) == status.version,
            _ => true,
        }
    }

    /// Whether [`Gateway::edit_behavior`] would be let through the level
    /// and the running check now, for a button: `id` is `behavior.save`
    /// or `behavior.delete`. The file check is made only by the edit.
    pub fn check_edit(
        &self,
        session: &Session,
        owner: &str,
        name: &str,
        id: CommandId,
    ) -> Result<(), Denial> {
        let (o, described) = self
            .description
            .owners
            .iter()
            .enumerate()
            .find(|(_, d)| d.name == owner)
            .ok_or(Denial::Unknown)?;
        if self.library.is_none() || ![BEHAVIOR_SAVE, BEHAVIOR_DELETE].contains(&id) {
            return Err(Denial::Unknown);
        }
        let needs = self
            .policy
            .required_at(id, Place::Behavior(described.owner, name));
        if session.level() < needs {
            return Err(Denial::Level(needs));
        }
        let slot = described.behaviors.iter().position(|b| b.name == name);
        let status = self.snapshot.owners.get(o);
        let running = status.is_some_and(|s| {
            s.run == RunStatus::Running && s.behavior.map(|b| usize::from(b.0)) == slot
        });
        if running {
            return Err(Denial::Refused(BEHAVIOR_RUNNING));
        }
        Ok(())
    }

    /// Save or delete a behavior of `owner` (`tool`, or a system's name):
    /// check the level, check the owner's file with the change against
    /// every other owner's, refuse a change to anything that is running,
    /// write the file, and hand the compiled trees to the cyclic task.
    /// Recorded and logged like a command, as `behavior.save` or
    /// `behavior.delete` (D77).
    pub fn edit_behavior(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        owner: &str,
        edit: Edit,
    ) -> Result<(), EditError> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let (name, id) = match &edit {
            Edit::Save { behavior, .. } => (behavior.name.clone(), BEHAVIOR_SAVE),
            Edit::Delete { name } => (name.clone(), BEHAVIOR_DELETE),
            Edit::Rename { from, .. } => (from.clone(), BEHAVIOR_SAVE),
            Edit::Settings { .. } => ("settings".to_owned(), BEHAVIOR_SAVE),
        };
        let result = self.try_edit(session, owner, &name, id, edit);
        if result.is_ok() {
            self.share_log_shapes();
            self.share_settings();
        }
        let record = Record {
            seq,
            time: SystemTime::now(),
            user: session.user().to_owned(),
            level: session.level(),
            source: self.source,
            tab,
            target: format!("{owner}.{name}"),
            command: Some(id),
            value: None,
            result: match &result {
                Ok(()) => RecordResult::Done(Outcome {
                    seq,
                    cycle: self.snapshot.cycle,
                    result: CommandResult::Applied,
                }),
                Err(EditError::Denied(denial)) => RecordResult::Denied(*denial),
                Err(EditError::Problem(_)) => {
                    RecordResult::Denied(Denial::Refused("the behavior has a problem"))
                }
                Err(EditError::File(_)) => {
                    RecordResult::Denied(Denial::Refused("the file could not be written"))
                }
            },
            recipe: None,
            changes: Vec::new(),
            detail: None,
        };
        self.push(record);
        self.write_record(self.records.len() - 1);
        result
    }

    fn try_edit(
        &mut self,
        session: &Session,
        owner: &str,
        name: &str,
        id: CommandId,
        edit: Edit,
    ) -> Result<(), EditError> {
        self.check_edit(session, owner, name, id)
            .map_err(EditError::Denied)?;
        let unknown = EditError::Denied(Denial::Unknown);
        let library = self.library.as_ref().ok_or(unknown.clone())?;
        let o = library
            .behaviors()
            .owners
            .iter()
            .position(|b| b.name == owner)
            .ok_or(unknown.clone())?;
        let mut file = library.behaviors().owners[o].file();
        match edit {
            Edit::Save { states, behavior } => {
                file.states = states;
                match file.behaviors.iter_mut().find(|b| b.name == behavior.name) {
                    Some(old) => *old = *behavior,
                    None => file.behaviors.push(*behavior),
                }
            }
            Edit::Delete { name } => {
                let n = file.behaviors.iter().position(|b| b.name == name);
                file.behaviors.remove(n.ok_or(unknown)?);
            }
            Edit::Rename { from, to } => {
                if file.behaviors.iter().any(|b| b.name == to) {
                    return Err(EditError::Problem(format!(
                        "owner `{owner}` already has a behavior `{to}`"
                    )));
                }
                let behavior = file.behaviors.iter_mut().find(|b| b.name == from);
                behavior.ok_or(unknown)?.name = to;
            }
            Edit::Settings { settings } => file.settings = settings,
        }
        let new = library.resolve_with(o, &file).map_err(EditError::Problem)?;
        let (entries, states) = library.diff(&new);
        // The settings' values by name, if their declarations changed
        // (Goal 13); a saved value outside its new limits refuses the save.
        let redeclared = match &self.settings {
            Some(saved) => Some(
                saved
                    .redeclared(library.behaviors(), &new)
                    .map_err(EditError::Problem)?,
            ),
            None => None,
        };
        let settings: Vec<SettingsEntry> = match (&self.settings, &redeclared) {
            (Some(saved), Some((values, _))) => new
                .owners
                .iter()
                .filter_map(|n| {
                    let table = crate::settings::entry(n, values.system(&n.name)?)?;
                    let before = library.behaviors().owner(&n.name).and_then(|old| {
                        crate::settings::entry(old, saved.values().system(&old.name)?)
                    });
                    (before.map(|b| b.table) != Some(table.table)).then_some(table)
                })
                .collect(),
            _ => Vec::new(),
        };
        // Nothing that is running changes under it, whichever owner's.
        for (n, owner) in new.owners.iter().enumerate() {
            let Some(status) = self.snapshot.owners.get(n) else {
                continue;
            };
            let touched = states.iter().any(|(o, _)| *o == owner.owner)
                || entries
                    .iter()
                    .any(|e| e.owner == owner.owner && Some(e.slot) == status.behavior);
            if touched && status.run == RunStatus::Running {
                return Err(EditError::Denied(Denial::Refused(BEHAVIOR_RUNNING)));
            }
            let resettled = settings
                .iter()
                .any(|s| Owner::System(s.system) == owner.owner);
            if resettled && status.run.is_active() {
                return Err(EditError::Denied(Denial::Refused(SYSTEM_RUNNING)));
            }
        }
        library.write(owner, &file).map_err(EditError::File)?;
        if let (Some(saved), Some((values, dropped))) = (self.settings.as_mut(), redeclared) {
            if dropped {
                saved.write(values, &new).map_err(EditError::File)?;
            } else {
                saved.keep(values);
            }
        }

        let version = library.version.wrapping_add(1);
        self.description.owners = new.describe();
        // A shape, or a device's range through a binding, may have
        // changed: every recipe is checked again (D99).
        if let Some(recipes) = self.recipes.as_mut() {
            recipes.recheck(&new);
        }
        if let Some(library) = self.library.as_mut() {
            library.saved(new, version, &entries);
        }
        self.loads.push_back(Box::new(Load {
            version,
            entries,
            states,
            result: None,
            recipes: Vec::new(),
            settings,
        }));
        self.load_starts.push_back(None);
        self.exchange_loads();
        Ok(())
    }

    /// Take back the load the task has dealt with, and send the next. One
    /// the task refused, because a behavior started between the check
    /// here and the load there, stays first and is sent again.
    fn exchange_loads(&mut self) {
        let returned: Vec<Box<Load>> = self.client.loaded().collect();
        for load in returned {
            self.load_sent = false;
            let start = self.load_starts.front().copied().flatten();
            match (load.result, start) {
                // Dropping it frees what the task had before. A recipe's
                // table is in the slot: its start goes on the queue.
                (Some(Ok(())), start) => {
                    self.loads.pop_front();
                    self.load_starts.pop_front();
                    if let Some(start) = start {
                        self.send_start(start);
                    }
                }
                // A recipe's table refused, because the system runs a
                // recipe behavior: the start is refused with it, and the
                // table is not sent again.
                (result, Some(start)) => {
                    self.loads.pop_front();
                    self.load_starts.pop_front();
                    let reason = match result {
                        Some(Err(reason)) => reason,
                        _ => RejectReason::BehaviorRunning,
                    };
                    self.finish_start(start.request.seq, CommandResult::Rejected(reason));
                }
                (_, None) => {
                    if let Some(front) = self.loads.front_mut() {
                        *front = load;
                    }
                }
            }
        }
        if self.load_sent {
            return;
        }
        // While it is with the task, an empty one stands in its place.
        let Some(front) = self.loads.front_mut() else {
            return;
        };
        let placeholder = Box::new(Load {
            version: front.version,
            entries: Vec::new(),
            states: Vec::new(),
            result: None,
            recipes: Vec::new(),
            settings: Vec::new(),
        });
        let load = std::mem::replace(front, placeholder);
        match self.client.send_load(load) {
            Ok(()) => self.load_sent = true,
            Err(load) => *front = load,
        }
    }

    /// `command` as request `seq`. A start has the version of its behavior as
    /// saved now, which is what it has just been checked against: the task
    /// refuses it if it finds another in the slot.
    fn request(&self, seq: u32, command: Command) -> Request {
        let behavior_version = match command {
            Command::Behavior {
                owner,
                behavior,
                action: BehaviorAction::Start,
                ..
            } => self
                .description
                .owner(owner)
                .zip(self.library.as_ref())
                .map(|((n, _), library)| library.slot_version(n, behavior)),
            _ => None,
        };
        Request {
            behavior_version,
            ..Request::new(seq, command)
        }
    }

    /// Put a start whose recipe is in the slot on the queue. Only one whose
    /// record still waits: a start that has ended (at shutdown, say) is
    /// never sent after it, so the log never says a behavior did not start
    /// when it did.
    fn send_start(&mut self, start: PendingStart) {
        let Some(n) = self.records.iter().rposition(|r| {
            r.seq == start.request.seq && matches!(r.result, RecordResult::Sent { .. })
        }) else {
            return;
        };
        if self.client.send(start.request).is_err() {
            self.records[n].result = RecordResult::Denied(Denial::QueueFull);
            self.waiting -= 1;
            self.write_record(n);
        } else {
            // The task answers from here.
            self.records[n].result = RecordResult::Sent {
                cycle: self.snapshot.cycle,
            };
        }
    }

    /// All off: a start that waits here for its recipe's table is not on the
    /// queue, where the task would refuse it, so it is refused here (D241).
    /// The table is loaded all the same.
    fn drop_waiting_starts(&mut self) {
        let waiting: Vec<u32> = self
            .load_starts
            .iter_mut()
            .filter_map(|s| s.take().map(|s| s.request.seq))
            .collect();
        for seq in waiting {
            let result = CommandResult::Rejected(RejectReason::OverriddenByAllOff);
            self.finish_start(seq, result);
        }
    }

    /// A start that never reached the queue ends with `result`.
    fn finish_start(&mut self, seq: u32, result: CommandResult) {
        let sent = self
            .records
            .iter()
            .rposition(|r| r.seq == seq && matches!(r.result, RecordResult::Sent { .. }));
        if let Some(n) = sent {
            self.records[n].result = RecordResult::Done(Outcome {
                seq,
                cycle: self.snapshot.cycle,
                result,
            });
            self.waiting -= 1;
            self.write_record(n);
        }
    }

    /// What stops the command log being written, or `None` while it is or
    /// there is none.
    pub fn log_problem(&self) -> Option<String> {
        self.log.as_ref().and_then(CommandLog::problem)
    }

    /// The command log's directory, or `None` without a log.
    pub fn log_dir(&self) -> Option<&std::path::Path> {
        self.log.as_ref().map(CommandLog::dir)
    }

    /// How many entries have been written since the start: a client that
    /// remembers it takes the newest `entries_written() - seen` from
    /// [`Gateway::entries`].
    pub fn entries_written(&self) -> u64 {
        self.written
    }

    /// Every entry written since the start, oldest first (the last
    /// [`MAX_RECORDS`]).
    pub fn entries(&self) -> &VecDeque<Entry> {
        &self.entries
    }

    /// Record something that happened to a session: `user` and `level` are
    /// whose it was (for a failed login, the name tried, at Viewer). A logout
    /// ends no override, so its entry names those it leaves on, also one on its
    /// way to the task (D252).
    pub fn session_event(
        &mut self,
        user: &str,
        level: Level,
        event: SessionEvent,
        detail: Option<String>,
    ) {
        let detail = match event {
            SessionEvent::Logout | SessionEvent::AutoLogout => detail.or(self.left_on()),
            _ => detail,
        };
        let body = Body::Session {
            user: user.to_owned(),
            level,
            event,
            detail,
        };
        self.write(body, chrono::Local::now());
    }

    /// "overrides left on: chamber.v_o2, chamber.v_gate".
    fn left_on(&self) -> Option<String> {
        let latches = self
            .description
            .devices
            .iter()
            .zip(&self.snapshot.interlocks);
        let on = latches.filter(|(d, status)| {
            // What is on its way counts, and the last of it.
            let on_its_way = self.records.iter().rev().find(|r| {
                matches!(r.command, Some(INTERLOCK_OVERRIDE | INTERLOCK_RELEASE))
                    && matches!(r.result, RecordResult::Sent { .. })
                    && r.target == d.name
            });
            on_its_way.map_or(status.overridden, |r| r.command == Some(INTERLOCK_OVERRIDE))
        });
        let on: Vec<&str> = on.map(|(d, _)| d.name.as_str()).collect();
        (!on.is_empty()).then(|| format!("overrides left on: {}", on.join(", ")))
    }

    /// Record something done to the simulator (D219), with who was logged in,
    /// or `None` for a fault it was started with. It only writes: it is no
    /// command, and has no id, no level, and no outcome.
    pub fn sim_event(&mut self, entry: crate::log::SimEntry, by: Option<&Session>) {
        let user = by.map(|session| session.user().to_owned());
        self.write(Body::Sim { entry, user }, chrono::Local::now());
    }

    /// The application is closing: requests still waiting get no outcome,
    /// a `shutdown` entry is written, and the log is synced and closed.
    pub fn shutdown(&mut self) {
        // What the task reported last, before the entry that ends it.
        self.drain_thread = None;
        self.poll();
        let waiting: Vec<usize> = (0..self.records.len())
            .filter(|n| matches!(self.records[*n].result, RecordResult::Sent { .. }))
            .collect();
        for n in waiting {
            self.records[n].result = RecordResult::NoOutcome;
            self.waiting -= 1;
            self.write_record(n);
        }
        self.write(Body::Shutdown, chrono::Local::now());
        if let Some(log) = self.log.take() {
            log.close();
        }
        // After the last drain: what it took of the runs is with the
        // recorder, which writes it and syncs.
        if let Some(recorder) = self.recorder.take() {
            recorder.close();
        }
    }

    fn write(&mut self, body: Body, time: chrono::DateTime<chrono::Local>) {
        let entry = Entry {
            time,
            source: self.source,
            body,
        };
        if let Some(log) = &self.log {
            log.send(entry.clone());
        }
        if self.entries.len() == MAX_RECORDS {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
        self.written += 1;
    }

    /// Write record `n`, whose result is final.
    fn write_record(&mut self, n: usize) {
        let Some(r) = self.records.get(n) else { return };
        let body = Body::Command {
            seq: r.seq,
            user: r.user.clone(),
            level: r.level,
            tab: r.tab,
            target: r.target.clone(),
            command: r.command,
            value: r.value,
            result: r.result,
            recipe: r.recipe.clone(),
            detail: r.detail.clone(),
            settings: r.changes.clone(),
        };
        let time = chrono::DateTime::<chrono::Local>::from(r.time);
        self.write(body, time);
    }

    /// The tool this gateway's link was made for. Its owners' states and
    /// behaviors are as last saved (Goal 7); everything else is as at
    /// startup.
    pub fn description(&self) -> &IoDescription {
        &self.description
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    /// The snapshot as of the last [`Gateway::poll`].
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// Every request kept in memory, oldest first.
    pub fn records(&self) -> &VecDeque<Record> {
        &self.records
    }

    /// What empties the task's rings, to drain by hand (tests that
    /// choose when, with [`Gateway::stop_drain_thread`]).
    pub fn ring_drain(&self) -> Option<&RingDrain> {
        self.drain.as_ref()
    }

    /// Stop the thread that empties the task's rings; they are then
    /// emptied only by `poll` and [`RingDrain::drain`]. For tests.
    pub fn stop_drain_thread(&mut self) {
        self.drain_thread = None;
    }

    /// Take the latest snapshot, and log the outcomes and behavior events
    /// reported since the last call. Call once a frame; between frames a
    /// [`Seat`](crate::Seat) calls it (D227). What was reported while it
    /// was not called has been kept, and an event's entry has
    /// the time of its cycle (D114).
    pub fn poll(&mut self) {
        self.snapshot.clone_from(self.client.latest());
        let mut done = Vec::new();
        let mut applied = Vec::new();
        let (outcomes, taken) = self.drain.as_ref().map(RingDrain::take).unwrap_or_default();
        for outcome in outcomes {
            let sent = self.records.iter().rposition(|r| {
                r.seq == outcome.seq && matches!(r.result, RecordResult::Sent { .. })
            });
            if let Some(n) = sent {
                self.records[n].result = RecordResult::Done(outcome);
                self.waiting -= 1;
                done.push(n);
                if self.records[n].command == Some(CommandId::ALL_OFF) {
                    // One sent before it that the task had not taken was
                    // done with it, and has no outcome of its own.
                    for (n, earlier) in self.records.iter_mut().take(n).enumerate() {
                        if earlier.command == Some(CommandId::ALL_OFF)
                            && matches!(earlier.result, RecordResult::Sent { .. })
                        {
                            let seq = earlier.seq;
                            earlier.result = RecordResult::Done(Outcome { seq, ..outcome });
                            self.waiting -= 1;
                            done.push(n);
                        }
                    }
                }
                if outcome.result == CommandResult::Applied {
                    applied.push(n);
                    self.note_override(n, outcome.cycle);
                }
            }
        }
        for n in applied {
            self.started(n);
        }
        // One that ended with no command of its own, by a lost bus. The
        // snapshot may be older than the outcome that set it.
        let latches = self.snapshot.interlocks.iter();
        for (slot, status) in self.overridden_by.iter_mut().zip(latches) {
            let seen = |by: &OverrideBy| self.snapshot.cycle >= by.cycle;
            if !status.overridden && slot.as_ref().is_some_and(seen) {
                *slot = None;
            }
        }
        if self.waiting > 0 {
            let now = self.snapshot.cycle;
            // A start still waiting for its recipe's table is not on the
            // queue yet, so the task cannot have answered it: its time
            // counts from when it is sent (Goal 9).
            let loading: Vec<u32> = self
                .load_starts
                .iter()
                .flatten()
                .map(|s| s.request.seq)
                .collect();
            for (n, record) in self.records.iter_mut().enumerate().rev() {
                if let RecordResult::Sent { cycle } = record.result
                    && now > cycle.saturating_add(NO_OUTCOME_CYCLES)
                    && !loading.contains(&record.seq)
                {
                    record.result = RecordResult::NoOutcome;
                    self.waiting -= 1;
                    done.push(n);
                }
            }
        }
        done.sort_unstable();
        for n in done {
            self.write_record(n);
        }
        // After the outcomes: a start's entry comes before what the
        // behavior then did, and names who started it.
        self.exchange_loads();
        for taken in taken {
            match taken {
                Taken::Event { event, time, run } => self.log_event(event, time.into(), run),
                Taken::Lost {
                    events,
                    outcomes,
                    cycle,
                    time,
                } => {
                    let body = Body::Dropped {
                        events,
                        outcomes,
                        cycle,
                    };
                    self.write(body, time.into());
                }
            }
        }
    }

    /// Record `n` was applied: if it started a behavior, remember whose
    /// it is.
    fn started(&mut self, n: usize) {
        let Some(record) = self.records.get(n) else {
            return;
        };
        if record.command != Some(BEHAVIOR_START) && record.command != Some(RUN_START) {
            return;
        }
        let Some((owner, _)) = record.target.rsplit_once('.') else {
            return;
        };
        let owners = &self.description.owners;
        if let Some(o) = owners.iter().position(|o| o.name == owner) {
            let user = record.user.clone();
            let recipe = record.recipe.clone();
            // A tool behavior's recipe is the system's it goes to.
            let passed = record
                .target
                .rsplit_once('.')
                .and_then(|(_, b)| owners[o].behaviors.iter().position(|d| d.name == b))
                .and_then(|b| owners[o].behaviors[b].passes)
                .and_then(|t| self.description.owner(Owner::System(t.system)))
                .map(|(n, _)| n)
                .filter(|_| owners[o].owner == Owner::Tool && recipe.is_some());
            self.started_by.resize(owners.len(), (None, false));
            self.started_by[o] = (Some(user), true);
            // What the run uses, for its steps' entries (Goal 9).
            self.recipe_runs.resize(owners.len(), None);
            if let Some(n) = passed {
                self.recipe_runs[n] = recipe.clone();
            }
            self.recipe_runs[o] = recipe;
        }
    }

    /// Write a trip, or a held one, to the log.
    fn log_trip(
        &mut self,
        time: chrono::DateTime<chrono::Local>,
        cycle: u64,
        device: DeviceId,
        interlock: u8,
        command: DeviceCommand,
        held_by: Option<u8>,
    ) {
        let Some(d) = self.description.devices.get(device.index()) else {
            return;
        };
        let reason = |k: u8| {
            d.interlocks
                .get(usize::from(k))
                .map_or("", |i| i.reason.as_str())
        };
        let body = Body::Trip {
            device: d.name.clone(),
            command: vc_api::registry::device_command_id(d.kind, command),
            result: match held_by {
                None => "applied".to_owned(),
                Some(k) => format!("held: {}", reason(k)),
            },
            cause: format!("interlock: {}", reason(interlock)),
            cycle,
        };
        self.write(body, time);
    }

    /// Write to the log that an instrument on a serial port was lost or is
    /// back (Goal 17).
    fn log_instrument(
        &mut self,
        time: chrono::DateTime<chrono::Local>,
        cycle: u64,
        event: &'static str,
        instrument: u16,
        status: vc_api::InstrumentStatus,
    ) {
        let d = &self.description;
        let Some(i) = d.instruments.get(usize::from(instrument)) else {
            return;
        };
        let slave = d.ports.get(i.port).and_then(|p| d.slaves.get(p.slave));
        let body = Body::Instrument {
            event,
            instrument: i.name.clone(),
            port: slave.map(|s| s.name.clone()).unwrap_or_default(),
            status,
            cycle,
        };
        self.write(body, time);
    }

    /// Write one behavior event to the log, with names for its numbers,
    /// at `time`, when its cycle ran.
    fn log_event(
        &mut self,
        e: BehaviorEvent,
        time: chrono::DateTime<chrono::Local>,
        run: Option<String>,
    ) {
        // A trip is a device's; whose the event is plays no part, and a
        // tool with no behaviors has no owner to find.
        if let EventKind::Trip {
            device,
            interlock,
            command,
            held_by,
        } = e.kind
        {
            self.log_trip(time, e.cycle, device, interlock, command, held_by);
            return;
        }
        // Nor is an instrument's.
        if let EventKind::InstrumentLost { instrument, status } = e.kind {
            self.log_instrument(time, e.cycle, "lost", instrument, status);
            return;
        }
        if let EventKind::InstrumentBack { instrument, status } = e.kind {
            self.log_instrument(time, e.cycle, "back", instrument, status);
            return;
        }
        let description = &self.description;
        let Some((o, owner)) = description.owner(e.owner) else {
            return;
        };
        // Each step as it begins, with its name from the recipe the run
        // started with (D101).
        if let EventKind::Step { behavior, step, of } = e.kind {
            let name = owner
                .behaviors
                .get(usize::from(behavior.0))
                .map_or("?", |b| b.name.as_str());
            let run = self.recipe_runs.get(o).and_then(Option::as_ref);
            let body = Body::Step {
                target: format!("{}.{name}", owner.name),
                step: u16::from(step) + 1,
                of: u16::from(of),
                name: run.and_then(|r| r.steps.get(usize::from(step)).cloned()),
                recipe: run.map(|r| r.name.clone()),
                cycle: e.cycle,
            };
            self.write(body, time);
            return;
        }
        self.started_by
            .resize(description.owners.len(), (None, false));
        let behavior_name = |b: BehaviorId| {
            let name = owner
                .behaviors
                .get(usize::from(b.0))
                .map(|b| b.name.as_str());
            format!("{}.{}", owner.name, name.unwrap_or("?"))
        };
        let node_title = |b: BehaviorId, node: u16| {
            let behavior = owner.behaviors.get(usize::from(b.0))?;
            behavior.nodes.get(usize::from(node)).cloned()
        };
        let device_name = |d: DeviceId| {
            description
                .devices
                .get(d.index())
                .map_or_else(|| format!("device {}", d.0), |d| d.name.clone())
        };
        let rejected = |device: DeviceId, reason: RejectReason, interlock: Option<u8>| {
            crate::log::rejected_text(description, device, reason, interlock)
        };
        // A system behavior the tool started is the tool's starter's.
        if let EventKind::Started { by_tool, .. } = e.kind {
            if by_tool {
                let user = self.started_by.first().and_then(|t| t.0.clone());
                self.started_by[o] = (user, true);
            } else {
                self.started_by[o].1 = true;
            }
        }
        let (user, running) = self.started_by[o].clone();
        let user = user.filter(|_| running);
        let mut body = Body::Behavior {
            event: "",
            target: owner.name.clone(),
            behavior: None,
            node: None,
            command: None,
            value: None,
            result: None,
            detail: None,
            cause: None,
            step: None,
            counted_ms: None,
            retries_left: None,
            retry: None,
            user,
            run,
            cycle: e.cycle,
        };
        if let Body::Behavior {
            event,
            target,
            behavior,
            node,
            command,
            value,
            result,
            detail,
            cause,
            step,
            counted_ms,
            retries_left,
            retry,
            user,
            ..
        } = &mut body
        {
            match e.kind {
                EventKind::Mode(mode) => {
                    *event = "mode";
                    *detail = Some(
                        match mode {
                            Mode::Manual => "manual",
                            Mode::Behavior => "behavior",
                        }
                        .to_owned(),
                    );
                    // A mode is not a behavior's doing.
                    *user = None;
                }
                EventKind::Started {
                    behavior: b,
                    by_tool,
                    ..
                } => {
                    *event = "started";
                    *behavior = Some(behavior_name(b));
                    *detail = by_tool.then(|| "by the tool".to_owned());
                }
                EventKind::Succeeded { behavior: b } => {
                    *event = "succeeded";
                    *behavior = Some(behavior_name(b));
                }
                // Logged above.
                EventKind::Step { .. } => {}
                EventKind::Failed {
                    behavior: b,
                    failure: Failure { node: at, reason },
                } => {
                    *event = "failed";
                    *behavior = Some(behavior_name(b));
                    *node = node_title(b, at);
                    *detail = Some(crate::log::failure_text(description, reason));
                }
                EventKind::Halted {
                    behavior: b,
                    cause: why,
                } => {
                    *event = "halted";
                    *behavior = Some(behavior_name(b));
                    *cause = Some(why.text());
                }
                EventKind::State(state) => {
                    *event = "state";
                    let name = state.and_then(|s| owner.states.get(usize::from(s.0)));
                    *detail = Some(name.map_or("unknown", String::as_str).to_owned());
                }
                EventKind::Command {
                    behavior: b,
                    node: at,
                    device,
                    command: sent,
                    rejected: refusal,
                } => {
                    *event = "command";
                    *target = device_name(device);
                    *behavior = Some(behavior_name(b));
                    *node = node_title(b, at);
                    *command = description
                        .devices
                        .get(device.index())
                        .and_then(|d| vc_api::registry::device_command_id(d.kind, sent));
                    *value = sent.value();
                    *result = Some(match refusal {
                        None => "applied".to_owned(),
                        Some((reason, interlock)) => rejected(device, reason, interlock),
                    });
                }
                // Logged above.
                EventKind::Trip { .. }
                | EventKind::InstrumentLost { .. }
                | EventKind::InstrumentBack { .. } => {}
                EventKind::Aborting {
                    behavior: b,
                    cause: why,
                    failure,
                } => {
                    *event = "aborting";
                    *behavior = Some(behavior_name(b));
                    *cause = Some(why.text());
                    // For a failure, a fault, or a trip: what, and where.
                    if let Some(Failure { node: at, reason }) = failure {
                        *node = node_title(b, at);
                        *detail = Some(crate::log::failure_text(description, reason));
                    }
                }
                EventKind::Aborted { behavior: b } => {
                    *event = "aborted";
                    *behavior = Some(behavior_name(b));
                }
                EventKind::AbortFailed {
                    behavior: b,
                    failure: Failure { node: at, reason },
                } => {
                    *event = "abort_failed";
                    *behavior = Some(behavior_name(b));
                    *node = node_title(b, at);
                    *detail = Some(crate::log::failure_text(description, reason));
                }
                EventKind::Held {
                    behavior: b,
                    held,
                    step: at_step,
                } => {
                    // Where the child failed, and why; a fault or a trip
                    // is at the `hold` node.
                    *event = "held";
                    *behavior = Some(behavior_name(b));
                    *node = node_title(b, held.failure.node);
                    *detail = Some(crate::log::failure_text(description, held.failure.reason));
                    *step = at_step.map(|s| u16::from(s) + 1);
                    *counted_ms = Some(held.counted.as_nanos() / 1_000_000);
                    *retries_left = Some(held.retries_left);
                }
                EventKind::Retried {
                    behavior: b,
                    node: at,
                    retry: n,
                    max_retries,
                } => {
                    *event = "retried";
                    *behavior = Some(behavior_name(b));
                    *node = node_title(b, at);
                    *retry = Some((n, max_retries));
                }
            }
        }
        if matches!(
            e.kind,
            EventKind::Succeeded { .. }
                | EventKind::Failed { .. }
                | EventKind::Halted { .. }
                | EventKind::Aborted { .. }
                | EventKind::AbortFailed { .. }
        ) {
            self.started_by[o].1 = false;
        }
        self.write(body, time);
    }

    /// Whether [`Gateway::submit`] would send `command` now, without
    /// sending or recording it. A button is enabled exactly when this is
    /// `Ok`. A full queue is found only by sending. The tab plays no part
    /// (D61); it is here so `check` and `submit` are called alike.
    pub fn check(
        &self,
        session: &Session,
        _tab: Option<Tab>,
        command: &Command,
    ) -> Result<(), Denial> {
        Self::no_recipe_key(command)?;
        self.decide(session, command).map(|_| ())
    }

    /// A start a client sends names no recipe table: only
    /// [`Gateway::start_recipe`] puts one in a start, after reading the
    /// file again, checking it, and loading its table, so that the log
    /// has its name, hash, and values (D99, D101). A client that named a
    /// table still in a slot would run it with none of that.
    fn no_recipe_key(command: &Command) -> Result<(), Denial> {
        match command {
            Command::Behavior {
                action: BehaviorAction::Start,
                recipe: Some(_),
                ..
            } => Err(Denial::Refused(RECIPE_BY_NAME)),
            _ => Ok(()),
        }
    }

    /// Check `command` as [`Gateway::check`] does, record it, and put it on
    /// the queue if allowed. Returns its sequence number when sent.
    pub fn submit(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        command: Command,
    ) -> Result<u32, Denial> {
        self.send_as(session, tab, command, None)
    }

    /// The overrides that are on, in the order of the device file, with who set
    /// each and since when (D252).
    pub fn overrides(&self) -> Vec<OverrideOn> {
        let latches = self.snapshot.interlocks.iter().enumerate();
        latches
            .filter(|(_, status)| status.overridden)
            .filter_map(|(n, _)| {
                Some(OverrideOn {
                    device: DeviceId(u16::try_from(n).ok()?),
                    by: self.overridden_by.get(n).cloned().flatten(),
                })
            })
            .collect()
    }

    /// The task applied record `n` in `cycle`: remember who set an override, and
    /// forget those that ended.
    fn note_override(&mut self, n: usize, cycle: u64) {
        let Some(record) = self.records.get(n) else {
            return;
        };
        let device = |target: &str| {
            let mut devices = self.description.devices.iter();
            devices.position(|d| d.name == target)
        };
        match record.command {
            Some(INTERLOCK_OVERRIDE) => {
                let by = OverrideBy {
                    user: record.user.clone(),
                    since: record.time.into(),
                    cycle,
                };
                if let Some(slot) =
                    device(&record.target).and_then(|d| self.overridden_by.get_mut(d))
                {
                    // Set again while it is on: still the first one's.
                    slot.get_or_insert(by);
                }
            }
            Some(INTERLOCK_RELEASE) => {
                if let Some(slot) =
                    device(&record.target).and_then(|d| self.overridden_by.get_mut(d))
                {
                    *slot = None;
                }
            }
            Some(CommandId::ALL_OFF) => self.overridden_by.fill(None),
            _ => {}
        }
    }

    /// Check, record, and send; with `screen`, as `run.start`, `run.abort`, or
    /// `run.retry` (see [`Gateway::decide_as`]).
    fn send_as(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        command: Command,
        screen: Option<Option<&str>>,
    ) -> Result<u32, Denial> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let decided =
            Self::no_recipe_key(&command).and_then(|()| self.decide_as(session, &command, screen));
        let result = match decided {
            Err(denial) => Err(denial),
            Ok(_) => {
                // Before it is on the queue, so the drain has it first.
                self.note_sent(seq, &command, session.user(), session.level(), None);
                let request = self.request(seq, command);
                let sent = self.client.send(request).map_err(|_| Denial::QueueFull);
                if command == Command::AllOff {
                    self.drop_waiting_starts();
                }
                sent
            }
        };
        let record = Record {
            seq,
            time: SystemTime::now(),
            user: session.user().to_owned(),
            level: session.level(),
            source: self.source,
            tab,
            target: self.target_name(&command),
            command: match screen {
                Some(_) => Self::run_id(&command),
                None => id_of(&command, self.description()),
            },
            value: self.value(&command),
            result: match result {
                Ok(()) => {
                    self.waiting += 1;
                    RecordResult::Sent {
                        cycle: self.snapshot.cycle,
                    }
                }
                Err(denial) => RecordResult::Denied(denial),
            },
            recipe: None,
            changes: Vec::new(),
            detail: None,
        };
        let denied = matches!(record.result, RecordResult::Denied(_));
        self.push(record);
        if denied {
            self.write_record(self.records.len() - 1);
        }
        result.map(|()| seq)
    }

    fn push(&mut self, record: Record) {
        if self.records.len() == MAX_RECORDS
            && let Some(old) = self.records.pop_front()
            && matches!(old.result, RecordResult::Sent { .. })
        {
            self.waiting -= 1;
        }
        self.records.push_back(record);
    }

    /// The checks, in order: resolve, level, mode, state, interlock. All
    /// off skips all but the first; the gateway's own requests skip the
    /// level (`level` false). The tab is recorded, never checked (D61).
    /// Each check after the level is what the cyclic task would decide,
    /// as of the latest snapshot.
    fn decide(&self, session: &Session, command: &Command) -> Result<CommandId, Denial> {
        self.decide_as(session, command, None)
    }

    /// The Run tab's id of a behavior command; none for a Halt.
    fn run_id(command: &Command) -> Option<CommandId> {
        match command {
            Command::Behavior { action, .. } => match action {
                BehaviorAction::Start => Some(RUN_START),
                BehaviorAction::Abort => Some(RUN_ABORT),
                BehaviorAction::Retry => Some(RUN_RETRY),
                BehaviorAction::Halt => None,
            },
            _ => None,
        }
    }

    /// [`Gateway::decide`]. With `screen`, a behavior command is decided
    /// as `run.start`, `run.abort`, or `run.retry` (Goal 10, D109): at
    /// that command's level, and only for what is on the saved run screen,
    /// a start with the recipe `screen` names. An abort or a retry is only
    /// of the behavior running or held.
    fn decide_as(
        &self,
        session: &Session,
        command: &Command,
        screen: Option<Option<&str>>,
    ) -> Result<CommandId, Denial> {
        let id = id_of(command, self.description()).ok_or(Denial::Unknown)?;
        let id = match screen {
            Some(_) => Self::run_id(command).ok_or(Denial::Unknown)?,
            None => id,
        };
        if id == CommandId::ALL_OFF {
            return Ok(id);
        }
        let description = self.description();
        let place = match *command {
            Command::Device { device, .. } | Command::Interlock { device, .. } => {
                Place::Device(device)
            }
            Command::System { system, .. } => Place::Owner(Owner::System(system)),
            Command::Behavior {
                owner,
                behavior,
                action: BehaviorAction::Start,
                ..
            } => description
                .owner(owner)
                .and_then(|(_, o)| o.behaviors.get(usize::from(behavior.0)))
                .map_or(Place::Owner(owner), |b| Place::Behavior(owner, &b.name)),
            Command::Behavior { owner, .. } => Place::Owner(owner),
            _ => Place::None,
        };
        let needs = self.policy.required_at(id, place);
        if session.level() < needs {
            return Err(Denial::Level(needs));
        }
        if let (
            Some(recipe),
            Command::Behavior {
                owner,
                behavior,
                action,
                ..
            },
        ) = (screen, command)
        {
            if !self.on_run_screen(*owner, *behavior, *action, recipe)
                && !self.held_under_screen_tool(*owner, *behavior, *action)
            {
                return Err(Denial::Refused(NOT_ON_RUN_SCREEN));
            }
            if *action != BehaviorAction::Start {
                let running = description
                    .owner(*owner)
                    .and_then(|(n, _)| self.snapshot.owners.get(n))
                    .is_some_and(|s| s.run.is_active() && s.behavior == Some(*behavior));
                if !running {
                    return Err(Denial::Refused(NOT_RUNNING));
                }
            }
        }
        self.mode_allows(command)?;
        if let Command::Device { device, command } = command {
            if let Some(status) = self.snapshot.devices.get(device.index())
                && let Some(reason) = status.refusal(*command)
            {
                return Err(Denial::Refused(reason));
            }
            if let Some(reason) = self.interlocked(*device, *command) {
                return Err(Denial::Interlocked(reason));
            }
        }
        Ok(id)
    }

    /// The mode check (D75), as the cyclic task makes it.
    fn mode_allows(&self, command: &Command) -> Result<(), Denial> {
        let description = self.description();
        // The status of the system at `system` of the device file, if it
        // can run behaviors.
        let status = |system: u16| {
            let (n, _) = description.owner(Owner::System(system))?;
            self.snapshot.owners.get(n)
        };
        let text = |system: u16, mode: Mode| {
            let texts = self.modes.get(usize::from(system));
            texts.map_or("", |t| t[usize::from(mode == Mode::Manual)])
        };
        match *command {
            // In Behavior mode the system's trees command its devices,
            // and an override stays a decision made in Manual.
            Command::Device { device, .. } | Command::Interlock { device, .. } => {
                let system = description
                    .systems
                    .iter()
                    .position(|s| s.devices.contains(&device))
                    .and_then(|n| u16::try_from(n).ok());
                if let Some(system) = system
                    && status(system).is_some_and(|s| s.mode == Mode::Behavior)
                {
                    return Err(Denial::Mode(text(system, Mode::Behavior)));
                }
            }
            Command::System {
                system,
                mode: Mode::Behavior,
            } => {
                let overridden = description
                    .systems
                    .get(usize::from(system))
                    .is_some_and(|s| {
                        s.devices.iter().any(|d| {
                            let latch = self.snapshot.interlocks.get(d.index());
                            latch.is_some_and(|i| i.overridden)
                        })
                    });
                if overridden {
                    return Err(Denial::Refused("an interlock override is on"));
                }
            }
            Command::Behavior {
                owner,
                behavior,
                action: BehaviorAction::Start,
                recipe,
            } => {
                // A behavior with a recipe shape starts only on a recipe
                // (Goal 9); its parameters are named in the description.
                // So does a tool behavior that passes one on.
                let needs = description
                    .owner(owner)
                    .and_then(|(_, o)| o.behaviors.get(usize::from(behavior.0)))
                    .is_some_and(|b| !b.params.is_empty() || b.passes.is_some());
                if needs && recipe.is_none() {
                    return Err(Denial::NeedsRecipe);
                }
                let running = description
                    .owner(owner)
                    .and_then(|(n, _)| self.snapshot.owners.get(n))
                    .is_some_and(|s| s.run == RunStatus::Running);
                if let Owner::System(system) = owner
                    && status(system).is_some_and(|s| s.mode == Mode::Manual)
                {
                    return Err(Denial::Mode(text(system, Mode::Manual)));
                }
                if running {
                    return Err(Denial::Refused("a behavior is running"));
                }
            }
            // An Abort, a Retry, or a Halt names the behavior running,
            // held, or aborting, as the task requires (Goal 11 step
            // 11.13): a button of another behavior is greyed.
            Command::Behavior {
                owner,
                behavior,
                action: BehaviorAction::Halt | BehaviorAction::Abort | BehaviorAction::Retry,
                ..
            } if self
                .running(owner)
                .is_some_and(|(s, _)| s.run.is_active() && s.behavior != Some(behavior)) =>
            {
                return Err(Denial::Refused(NOT_RUNNING));
            }
            Command::Behavior {
                owner,
                action: BehaviorAction::Halt,
                ..
            } => {
                let active = description
                    .owner(owner)
                    .and_then(|(n, _)| self.snapshot.owners.get(n))
                    .is_some_and(|s| s.run.is_active());
                if !active {
                    return Err(Denial::Refused("no behavior is running"));
                }
            }
            Command::Behavior {
                owner,
                action: BehaviorAction::Abort,
                ..
            } => self.abort_allows(owner)?,
            Command::Behavior {
                owner,
                action: BehaviorAction::Retry,
                ..
            } => self.retry_allows(owner)?,
            _ => {}
        }
        Ok(())
    }

    /// The status of `owner` and the description of the behavior it runs
    /// or ran last.
    fn running(
        &self,
        owner: Owner,
    ) -> Option<(
        &vc_api::behavior::OwnerStatus,
        &vc_api::behavior::BehaviorDescription,
    )> {
        let (n, o) = self.description().owner(owner)?;
        let status = self.snapshot.owners.get(n)?;
        let behavior = o.behaviors.get(usize::from(status.behavior?.0))?;
        Some((status, behavior))
    }

    /// An abort's checks, as the cyclic task makes them (D116, D122).
    fn abort_allows(&self, owner: Owner) -> Result<(), Denial> {
        let Some((status, behavior)) = self.running(owner) else {
            return Err(Denial::Refused("no behavior is running"));
        };
        match status.run {
            RunStatus::Aborting => Err(Denial::Refused("already aborting")),
            RunStatus::Held => Ok(()),
            RunStatus::Running => {
                // The tool's abort is refused while a system behavior it
                // started cannot be interrupted.
                let child = |o: &vc_api::behavior::OwnerDescription| {
                    o.owner != Owner::Tool
                        && self.running(o.owner).is_some_and(|(s, b)| {
                            s.from_tool && s.run == RunStatus::Running && !b.interruptible
                        })
                };
                let fixed = !behavior.interruptible
                    || (owner == Owner::Tool && self.description().owners.iter().any(child));
                if fixed {
                    Err(Denial::Refused(NOT_INTERRUPTIBLE))
                } else {
                    Ok(())
                }
            }
            _ => Err(Denial::Refused("no behavior is running")),
        }
    }

    /// A retry's checks, as the cyclic task makes them (D117, D118).
    fn retry_allows(&self, owner: Owner) -> Result<(), Denial> {
        let held = self
            .running(owner)
            .filter(|(s, _)| s.run == RunStatus::Held)
            .and_then(|(s, _)| s.held.map(|h| (h, s.retry_blocked)));
        let Some((held, blocked)) = held else {
            return Err(Denial::Refused(NOT_HELD));
        };
        if !held.waiting {
            return Err(Denial::Refused("still bringing to rest"));
        }
        if held.retries_left == 0 {
            return Err(Denial::Refused("no retries left"));
        }
        if let Some((device, k)) = blocked {
            let reason = self
                .reasons
                .get(device.index())
                .and_then(|r| r.get(usize::from(k)).copied())
                .unwrap_or("a trip's conditions are still lost");
            return Err(Denial::Interlocked(reason));
        }
        Ok(())
    }

    /// The reason of the first interlock of `device` that blocks `command`
    /// in the latest snapshot, as the cyclic task would decide it.
    fn interlocked(&self, device: DeviceId, command: DeviceCommand) -> Option<&'static str> {
        let d = self.description().devices.get(device.index())?;
        let status = self.snapshot.interlocks.get(device.index())?;
        d.interlocks
            .iter()
            .enumerate()
            .find(|(k, i)| {
                let bypassed = status.overridden && i.overridable;
                !bypassed && i.blocks(command) && status.is_unmet(*k)
            })
            .and_then(|(k, _)| self.reasons.get(device.index())?.get(k).copied())
    }

    fn target_name(&self, command: &Command) -> String {
        let description = self.description();
        match *command {
            Command::AllOff => "tool".to_owned(),
            Command::SetDigital { signal, .. } | Command::SetAnalog { signal, .. } => description
                .signals
                .get(signal.index())
                .map_or_else(|| format!("signal {}", signal.0), |s| s.name.clone()),
            Command::Device { device, .. } | Command::Interlock { device, .. } => description
                .devices
                .get(device.index())
                .map_or_else(|| format!("device {}", device.0), |d| d.name.clone()),
            Command::System { system, .. } => description
                .systems
                .get(usize::from(system))
                .map_or_else(|| format!("system {system}"), |s| s.name.clone()),
            Command::Behavior {
                owner, behavior, ..
            } => description
                .owners
                .iter()
                .find(|o| o.owner == owner)
                .map_or_else(
                    || "behavior".to_owned(),
                    |o| match o.behaviors.get(usize::from(behavior.0)) {
                        Some(b) => format!("{}.{}", o.name, b.name),
                        None => o.name.clone(),
                    },
                ),
        }
    }

    fn value(&self, command: &Command) -> Option<f32> {
        match *command {
            Command::AllOff => None,
            Command::SetDigital {
                mode: OutputMode::Manual { on },
                ..
            } => Some(if on { 1.0 } else { 0.0 }),
            Command::SetDigital {
                mode: OutputMode::Toggle { half_period_cycles },
                ..
            } => Some(toggle::actual_hz(half_period_cycles, self.cycle_rate_hz) as f32),
            Command::SetAnalog { value, .. } => Some(value),
            Command::Device { command, .. } => command.value(),
            Command::Interlock { .. } | Command::System { .. } | Command::Behavior { .. } => None,
        }
    }
}

/// The tool's names as the run screen check looks them up (D107): its
/// behaviors, recipes, readings, and owners.
struct ToolNames<'a>(&'a Gateway);

impl ToolNames<'_> {
    /// The owner and behavior named `owner.behavior`.
    fn find(
        &self,
        name: &str,
    ) -> Option<(Owner, BehaviorId, &vc_api::behavior::BehaviorDescription)> {
        let (owner, behavior) = name.split_once('.')?;
        let o = self.0.description.owners.iter().find(|o| o.name == owner)?;
        let n = o.behaviors.iter().position(|b| b.name == behavior)?;
        Some((o.owner, BehaviorId(u8::try_from(n).ok()?), &o.behaviors[n]))
    }
}

impl RunContext for ToolNames<'_> {
    fn behavior(&self, behavior: &str) -> Option<bool> {
        let (_, _, b) = self.find(behavior)?;
        Some(!b.params.is_empty() || b.passes.is_some())
    }

    fn recipe_problem(&self, behavior: &str, recipe: &str) -> Option<String> {
        let Some(file) = self.0.recipes.as_ref().and_then(|r| r.get(recipe)) else {
            return Some(format!("there is no recipe `{recipe}`"));
        };
        if !file.is_valid() {
            return Some(file.problem());
        }
        let (owner, id, _) = self.find(behavior)?;
        self.0
            .recipe_for(file, owner, id)
            .err()
            .map(|_| format!("`{recipe}` is for {}", file.behavior().unwrap_or("?")))
    }

    fn has_reading(&self, reading: &str) -> bool {
        self.0.description.variable(reading).is_some()
    }

    fn has_owner(&self, owner: &str) -> bool {
        self.0.description.owners.iter().any(|o| o.name == owner)
    }
}
