//! The command log (D57): one JSON line per entry, one file per day,
//! written by a thread of its own so the UI and the cyclic task never wait
//! for the disk.
//!
//! When the log cannot be written (disk full, permissions), commands and
//! All off keep working: entries wait in memory up to a bound, are then
//! counted as lost, and [`CommandLog::problem`] says what is wrong.
//! Stopping control because a disk is full would be worse than a gap in
//! the log. The log is not tamper-evident.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveDate};
use serde_json::{Map, Value, json};
use vc_api::behavior::{
    AbortCause, BehaviorDescription, FailReason, Failure, OwnerStatus, RunStatus,
};
use vc_api::{CommandId, CommandResult, DeviceId, IoDescription, Level, RejectReason};

use crate::{Denial, Lowering, RecipeRun, RecordResult, Tab};

/// Something that happened to a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEvent {
    Login,
    Logout,
    AutoLogout,
    /// The name tried is the entry's user; never the password.
    LoginFailed,
    /// Admin set a level's password; the detail names the level.
    PasswordChanged,
    /// Admin set a level's idle logout; the detail says to what.
    IdleLogoutChanged,
}

impl SessionEvent {
    pub fn text(self) -> &'static str {
        match self {
            SessionEvent::Login => "login",
            SessionEvent::Logout => "logout",
            SessionEvent::AutoLogout => "auto-logout",
            SessionEvent::LoginFailed => "login failed",
            SessionEvent::PasswordChanged => "password changed",
            SessionEvent::IdleLogoutChanged => "idle logout changed",
        }
    }
}

/// One line of the log.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub time: DateTime<Local>,
    /// The application, such as `vc-operator`.
    pub source: &'static str,
    pub body: Body,
}

/// Something a person did to the simulator, or a fault it was started with
/// (Goal 22, D219). Never written on the real bus.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SimEntry {
    /// `at_start`, `set`, `cleared`, `cleared_all`, `power_cycle`,
    /// `refused`, `paused`, `resumed`, `stepped`, or `replay`.
    pub event: &'static str,
    /// What it was done to, as `--sim-fault` names it; for `replay` the cell.
    pub target: Option<String>,
    /// The device that has that signal.
    pub device: Option<String>,
    pub fault: Option<&'static str>,
    pub value: Option<f64>,
    /// For a fault with a time: how long after the first cycle.
    pub after_s: Option<f64>,
    /// How many, for an event that is about several.
    pub count: Option<u64>,
    /// The first cycle it can act in; for `paused` the last one before it.
    pub cycle: Option<u64>,
    /// What else has to be said of it.
    pub note: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// A request, with what finally became of it.
    Command {
        seq: u32,
        user: String,
        level: Level,
        tab: Option<Tab>,
        target: String,
        command: Option<CommandId>,
        value: Option<f32>,
        result: RecordResult,
        /// Why the gateway sent it itself (`logout`), for its own requests.
        cause: Option<&'static str>,
        /// A recipe's save, or a start with one (Goal 9, D101).
        recipe: Option<RecipeRun>,
        /// What a denial does not say on its own.
        detail: Option<String>,
        /// A save of a system's settings: each that changed (Goal 13).
        settings: Vec<crate::settings::SettingChange>,
    },
    /// A step of a recipe began (Goal 9, D101).
    Step {
        /// `chamber.process`.
        target: String,
        /// From 1.
        step: u16,
        of: u16,
        /// The step's name in the recipe the run started with.
        name: Option<String>,
        recipe: Option<String>,
        cycle: u64,
    },
    Session {
        user: String,
        level: Level,
        event: SessionEvent,
        detail: Option<String>,
    },
    /// An `access.toml` entry that lowers a level, written at startup.
    Policy(Lowering),
    /// What of a device's interlocks can be bypassed, and by whom, written
    /// at startup (Goal 6): an interlock that cannot be overridden, or an
    /// override level other than the default.
    InterlockPolicy {
        device: String,
        key: String,
        detail: String,
    },
    /// Something a behavior did, as the cyclic task reported it (Goal 7).
    Behavior {
        /// `started`, `succeeded`, `failed`, `halted`, `aborting`,
        /// `aborted`, `abort_failed`, `held`, `retried`, `command`,
        /// `state`, or `mode`.
        event: &'static str,
        /// The owner; for `command`, the device.
        target: String,
        /// `chamber.pump_down`.
        behavior: Option<String>,
        /// The node's title.
        node: Option<String>,
        /// For `command`: the device command and its value.
        command: Option<CommandId>,
        value: Option<f32>,
        /// For `command`: `applied`, or why the device did not take it.
        result: Option<String>,
        /// The state or the mode it went to, why it failed, or who
        /// started it when that was the tool.
        detail: Option<String>,
        /// For `halted`: `halt`, `abort with no on_abort`, `manual`,
        /// `all off`, `bus lost`, `parent`. For `aborting`: `abort`,
        /// `tool aborted`, `failure`, `device fault`, `trip`.
        cause: Option<&'static str>,
        /// For `held`: the recipe step running, from 1, and the time its
        /// counting `wait` had counted (Goal 11).
        step: Option<u16>,
        counted_ms: Option<u64>,
        /// For `held`: the retries left; for `retried`, this retry and
        /// the most there can be.
        retries_left: Option<u8>,
        retry: Option<(u8, u8)>,
        /// The session that started the behavior; for one the tool
        /// started, the one that started the tool's.
        user: Option<String>,
        /// For `started` of a behavior that records process data: the
        /// run's id, its file's name (Goal 12).
        run: Option<String>,
        cycle: u64,
    },
    /// An interlock lost its conditions and sent its `on_lost` command,
    /// or was kept from it by another interlock (Goal 8).
    Trip {
        device: String,
        command: Option<CommandId>,
        /// `applied`, or `held: ` and the other interlock's reason.
        result: String,
        /// `interlock: ` and the interlock's reason.
        cause: String,
        cycle: u64,
    },
    /// An instrument on a serial port stopped answering, or answers again
    /// (Goal 17).
    Instrument {
        /// `lost` or `back`.
        event: &'static str,
        instrument: String,
        /// The port's slave.
        port: String,
        /// Its counters since the start.
        status: vc_api::InstrumentStatus,
        cycle: u64,
    },
    Sim {
        entry: SimEntry,
        /// Who was logged in at the station, empty for nobody. `None` for
        /// what no person did.
        user: Option<String>,
    },
    /// The application closed.
    Shutdown,
    /// Entries that could not be kept.
    Lost { count: u64 },
    /// Behavior events and command outcomes the cyclic task reported
    /// that never reached the log, noticed by `cycle` (D114). The log
    /// has a gap here.
    Dropped {
        events: u64,
        outcomes: u64,
        cycle: u64,
    },
}

/// Why a behavior failed, in words, as the log and the screen say it.
pub fn failure_text(description: &IoDescription, reason: FailReason) -> String {
    let device_name = |d: DeviceId| {
        description
            .devices
            .get(d.index())
            .map_or_else(|| format!("device {}", d.0), |d| d.name.clone())
    };
    let system_name = |s: u16| {
        description
            .systems
            .get(usize::from(s))
            .map_or_else(|| format!("system {s}"), |s| s.name.clone())
    };
    match reason {
        FailReason::Node => "the node failed".to_owned(),
        FailReason::TimedOut => "timed out".to_owned(),
        FailReason::Rejected {
            device,
            reason,
            interlock,
        } => format!(
            "{} {}",
            device_name(device),
            rejected_text(description, device, reason, interlock)
        ),
        FailReason::DeviceFault { device } => format!("device fault: {}", device_name(device)),
        FailReason::Tripped { device, interlock } => {
            let why = description
                .devices
                .get(device.index())
                .and_then(|d| d.interlocks.get(usize::from(interlock)))
                .map(|i| format!(": {}", i.reason))
                .unwrap_or_default();
            format!("tripped: {}{why}", device_name(device))
        }
        FailReason::NotStarted { system, reason } => {
            format!("{} not started: {}", system_name(system), reason.text())
        }
        FailReason::Child { system } => {
            format!("{}'s behavior failed or was stopped", system_name(system))
        }
    }
}

/// What a behavior that is Held, Aborting, Aborted, or Halted is waiting
/// on or ended by, in words, as the screens say it after its status
/// (Goal 11): `Open gate: timed out · 2 of 3 retries left · 23.4 s
/// counted`, `failure at Open gate: timed out`, `abort`. `None` for the
/// other statuses.
pub fn run_detail(
    description: &IoDescription,
    behavior: &BehaviorDescription,
    status: &OwnerStatus,
) -> Option<String> {
    let at = |failure: Failure| {
        let why = failure_text(description, failure.reason);
        match behavior.nodes.get(usize::from(failure.node)) {
            Some(node) => format!("{node}: {why}"),
            None => why,
        }
    };
    match status.run {
        RunStatus::Held => {
            let held = status.held?;
            let mut text = at(held.failure);
            text.push_str(&format!(
                " · {} of {} retries left · {:.1} s counted",
                held.retries_left,
                held.max_retries,
                held.counted.as_secs_f32()
            ));
            if !held.waiting {
                text.push_str(" · bringing to rest");
            } else if let Some((device, interlock)) = status.retry_blocked {
                let tripped = FailReason::Tripped { device, interlock };
                text.push_str(&format!(
                    " · Retry waits: {}",
                    failure_text(description, tripped)
                ));
            }
            Some(text)
        }
        RunStatus::Aborting | RunStatus::Aborted => {
            let cause = status.aborted_by?;
            let mut text = cause.text().to_owned();
            if let (AbortCause::Failure, Some(failure)) = (cause, status.failure) {
                text.push_str(&format!(" at {}", at(failure)));
            }
            Some(text)
        }
        RunStatus::Halted => Some(status.halted_by?.text().to_owned()),
        _ => None,
    }
}

/// A device command a behavior sent that `device` did not take: the
/// reason, and for an interlock what it requires.
pub fn rejected_text(
    description: &IoDescription,
    device: DeviceId,
    reason: RejectReason,
    interlock: Option<u8>,
) -> String {
    let why = interlock
        .and_then(|k| {
            let d = description.devices.get(device.index())?;
            d.interlocks.get(usize::from(k))
        })
        .map(|i| format!(": {}", i.reason))
        .unwrap_or_default();
    format!("rejected: {}{why}", reason.text())
}

/// What a result reads as in the log and on screen.
pub fn result_text(result: &RecordResult) -> String {
    match result {
        RecordResult::Denied(Denial::Level(level)) => format!("denied: needs {}", level.name()),
        RecordResult::Denied(Denial::Unknown) => "denied: unknown".to_owned(),
        RecordResult::Denied(Denial::QueueFull) => "denied: queue full".to_owned(),
        RecordResult::Denied(Denial::Refused(reason)) => format!("refused: {reason}"),
        RecordResult::Denied(Denial::Interlocked(reason)) => {
            format!("refused: interlocked: {reason}")
        }
        RecordResult::Denied(Denial::Mode(text)) => format!("refused: {text}"),
        RecordResult::Denied(Denial::NeedsRecipe) => "refused: needs a recipe".to_owned(),
        RecordResult::Denied(Denial::RecipeInvalid) => "refused: recipe invalid".to_owned(),
        RecordResult::Denied(Denial::AskedInvalid) => "refused: asked value not allowed".to_owned(),
        RecordResult::Sent { .. } => "sent".to_owned(),
        RecordResult::Done(outcome) => match outcome.result {
            CommandResult::Applied => "applied".to_owned(),
            CommandResult::Rejected(reason) => format!("rejected: {}", reason.text()),
        },
        RecordResult::NoOutcome => "no outcome".to_owned(),
    }
}

impl Entry {
    /// The entry as one line of JSON, without the newline.
    pub fn to_json(&self) -> String {
        let mut line = Map::new();
        line.insert(
            "time".into(),
            json!(self.time.format("%Y-%m-%dT%H:%M:%S%.3f%:z").to_string()),
        );
        let mut put = |key: &str, value: Value| {
            line.insert(key.to_owned(), value);
        };
        match &self.body {
            Body::Command {
                seq,
                user,
                level,
                tab,
                target,
                command,
                value,
                result,
                cause,
                recipe,
                detail,
                settings,
            } => {
                put("kind", json!("command"));
                if let Some(cause) = cause {
                    put("cause", json!(cause));
                }
                put("seq", json!(seq));
                put("user", json!(user));
                put("level", json!(level.name()));
                put("source", json!(self.source));
                put("tab", json!(tab.map(Tab::name)));
                put("target", json!(target));
                put("command", json!(command.map(CommandId::as_str)));
                put("value", json!(value));
                // An invalid recipe says what is wrong: "refused: recipe
                // invalid: step 2 (Etch): rf_power 800 W is above 600 W".
                let mut text = result_text(result);
                if let Some(detail) = detail {
                    text = format!("{text}: {detail}");
                }
                put("result", json!(text));
                if let RecordResult::Done(outcome) = result {
                    put("cycle", json!(outcome.cycle));
                }
                if !settings.is_empty() {
                    let changed: Vec<Value> = settings
                        .iter()
                        .map(|c| {
                            json!({
                                "name": c.name,
                                "old": c.old,
                                "new": c.new,
                                "old_default": c.old_default,
                                "new_default": c.new_default,
                                "unit": c.unit,
                            })
                        })
                        .collect();
                    put("settings", json!(changed));
                }
                if let Some(recipe) = recipe {
                    put("recipe", json!(recipe.name));
                    put("hash", json!(recipe.hash));
                    if let Some(values) = &recipe.values {
                        put("values", values.clone());
                        put("asked", asked_json(recipe));
                    }
                }
            }
            Body::Step {
                target,
                step,
                of,
                name,
                recipe,
                cycle,
            } => {
                put("kind", json!("step"));
                put("source", json!(self.source));
                put("target", json!(target));
                put("step", json!(step));
                put("of", json!(of));
                if let Some(name) = name {
                    put("name", json!(name));
                }
                if let Some(recipe) = recipe {
                    put("recipe", json!(recipe));
                }
                put("cycle", json!(cycle));
            }
            Body::Session {
                user,
                level,
                event,
                detail,
            } => {
                put("kind", json!("session"));
                put("user", json!(user));
                put("level", json!(level.name()));
                put("source", json!(self.source));
                put("event", json!(event.text()));
                if let Some(detail) = detail {
                    put("detail", json!(detail));
                }
            }
            Body::Policy(l) => {
                put("kind", json!("policy"));
                put("source", json!(self.source));
                put("line", json!(l.line));
                put("scope", json!(l.scope));
                put("key", json!(l.key));
                put("from", json!(l.from.name()));
                put("level", json!(l.level.name()));
                put("reason", json!(l.reason));
            }
            Body::InterlockPolicy {
                device,
                key,
                detail,
            } => {
                put("kind", json!("policy"));
                put("source", json!(self.source));
                put("scope", json!(format!("device.\"{device}\"")));
                put("key", json!(key));
                put("detail", json!(detail));
            }
            Body::Behavior {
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
                run,
                cycle,
            } => {
                put("kind", json!("behavior"));
                put("source", json!(self.source));
                put("event", json!(event));
                put("target", json!(target));
                if let Some(behavior) = behavior {
                    put("behavior", json!(behavior));
                }
                if let Some(node) = node {
                    put("node", json!(node));
                }
                if let Some(command) = command {
                    put("command", json!(command.as_str()));
                    put("value", json!(value));
                }
                if let Some(result) = result {
                    put("result", json!(result));
                }
                if let Some(detail) = detail {
                    put("detail", json!(detail));
                }
                if let Some(cause) = cause {
                    put("cause", json!(cause));
                }
                if let Some(step) = step {
                    put("step", json!(step));
                }
                if let Some(ms) = counted_ms {
                    put("counted_ms", json!(ms));
                }
                if let Some(left) = retries_left {
                    put("retries_left", json!(left));
                }
                if let Some((n, of)) = retry {
                    put("retry", json!(n));
                    put("max_retries", json!(of));
                }
                if let Some(user) = user {
                    put("user", json!(user));
                }
                if let Some(run) = run {
                    put("run", json!(run));
                }
                put("cycle", json!(cycle));
            }
            Body::Trip {
                device,
                command,
                result,
                cause,
                cycle,
            } => {
                put("kind", json!("trip"));
                put("source", json!(self.source));
                put("target", json!(device));
                put("command", json!(command.map(CommandId::as_str)));
                put("result", json!(result));
                put("cause", json!(cause));
                put("cycle", json!(cycle));
            }
            Body::Instrument {
                event,
                instrument,
                port,
                status,
                cycle,
            } => {
                put("kind", json!("instrument"));
                put("source", json!(self.source));
                put("event", json!(event));
                put("target", json!(instrument));
                put("port", json!(port));
                put("polls", json!(status.polls));
                put("timeouts", json!(status.timeouts));
                put("crc_errors", json!(status.crc_errors));
                put("malformed", json!(status.malformed));
                put("exceptions", json!(status.exceptions.iter().sum::<u32>()));
                put("cycle", json!(cycle));
            }
            Body::Sim { entry, user } => {
                put("kind", json!("sim"));
                put("source", json!(self.source));
                put("event", json!(entry.event));
                if let Some(target) = &entry.target {
                    put("target", json!(target));
                }
                if let Some(device) = &entry.device {
                    put("device", json!(device));
                }
                if let Some(fault) = entry.fault {
                    put("fault", json!(fault));
                }
                if let Some(value) = entry.value {
                    put("value", json!(value));
                }
                if let Some(after) = entry.after_s {
                    put("after_s", json!(after));
                }
                if let Some(count) = entry.count {
                    put("count", json!(count));
                }
                if let Some(note) = entry.note {
                    put("note", json!(note));
                }
                if let Some(user) = user {
                    put("user", json!(user));
                }
                if let Some(cycle) = entry.cycle {
                    put("cycle", json!(cycle));
                }
            }
            Body::Shutdown => {
                put("kind", json!("shutdown"));
                put("source", json!(self.source));
            }
            Body::Lost { count } => {
                put("kind", json!("lost"));
                put("count", json!(count));
            }
            Body::Dropped {
                events,
                outcomes,
                cycle,
            } => {
                put("kind", json!("lost"));
                put("source", json!(self.source));
                put("events", json!(events));
                put("outcomes", json!(outcomes));
                put("cycle", json!(cycle));
            }
        }
        Value::Object(line).to_string()
    }
}

/// The asked values a run used (D111), as the start entry and a run
/// file's header give them: each cell, its value, and whether a person
/// typed it (`"from": "operator"`) or it was the default.
pub(crate) fn asked_json(recipe: &RecipeRun) -> Value {
    let asked: Vec<Value> = recipe
        .asked
        .iter()
        .map(|run| {
            let a = &run.asked;
            let value = match &a.value {
                vc_config::RecipeCell::Number(v) => json!(v),
                other => json!(other.to_string()),
            };
            let mut cell = Map::new();
            if let Some(step) = a.step {
                cell.insert("step".into(), json!(step));
            }
            cell.insert("param".into(), json!(a.param));
            cell.insert("value".into(), value);
            let from = if run.typed { "operator" } else { "default" };
            cell.insert("from".into(), json!(from));
            Value::Object(cell)
        })
        .collect();
    Value::Array(asked)
}

/// The file for `day` in `dir`: `commands-2026-11-26.jsonl`.
pub fn day_file(dir: &Path, day: NaiveDate) -> PathBuf {
    dir.join(format!("commands-{}.jsonl", day.format("%Y-%m-%d")))
}

/// How much the log holds while it cannot keep up or cannot write.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Entries between the gateway and the writer thread.
    pub channel: usize,
    /// Entries the writer holds while the disk refuses them.
    pub waiting: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            channel: 4096,
            waiting: 10_000,
        }
    }
}

/// How often the files are synced to disk, and a failing write retried.
const SYNC_EVERY: Duration = Duration::from_secs(1);

/// The writer thread and the way to it. Dropping it, or [`CommandLog::close`],
/// writes what is left and syncs the file.
pub struct CommandLog {
    dir: PathBuf,
    tx: Option<SyncSender<Entry>>,
    /// Entries the channel had no room for, not yet reported.
    lost: Arc<AtomicU64>,
    problem: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl CommandLog {
    /// Start writing to `dir`, which is created if needed. A directory
    /// that cannot be written is not an error here: the log reports it
    /// through [`CommandLog::problem`] and keeps trying.
    pub fn start(dir: impl Into<PathBuf>) -> std::io::Result<Self> {
        Self::start_with(dir, Limits::default())
    }

    pub fn start_with(dir: impl Into<PathBuf>, limits: Limits) -> std::io::Result<Self> {
        let dir = dir.into();
        let (tx, rx) = std::sync::mpsc::sync_channel(limits.channel.max(1));
        let problem = Arc::new(Mutex::new(None));
        let writer = Writer {
            dir: dir.clone(),
            problem: Arc::clone(&problem),
            waiting: VecDeque::new(),
            limit: limits.waiting.max(1),
            lost: 0,
            file: None,
            unsynced: false,
            last_sync: Instant::now(),
            retry_at: Instant::now(),
        };
        let thread = std::thread::Builder::new()
            .name("vc-command-log".into())
            .spawn(move || writer.run(&rx))?;
        Ok(Self {
            dir,
            tx: Some(tx),
            lost: Arc::new(AtomicU64::new(0)),
            problem,
            thread: Some(thread),
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Hand `entry` to the writer. Never blocks: with no room, the entry
    /// is counted, and a `lost` entry says how many when there is room
    /// again.
    pub fn send(&self, entry: Entry) {
        let Some(tx) = &self.tx else { return };
        let lost = self.lost.load(Ordering::Relaxed);
        if lost > 0 {
            let report = Entry {
                time: Local::now(),
                source: entry.source,
                body: Body::Lost { count: lost },
            };
            if tx.try_send(report).is_err() {
                self.lost.fetch_add(1, Ordering::Relaxed);
                return;
            }
            self.lost.fetch_sub(lost, Ordering::Relaxed);
        }
        if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) = tx.try_send(entry) {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// What stops the log being written, or `None` while it is.
    pub fn problem(&self) -> Option<String> {
        self.problem
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Write what is left, sync, and stop the thread.
    pub fn close(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.tx = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for CommandLog {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Writer {
    dir: PathBuf,
    problem: Arc<Mutex<Option<String>>>,
    /// Entries not yet on disk, oldest first.
    waiting: VecDeque<Entry>,
    limit: usize,
    /// Entries dropped because `waiting` was full, not yet reported.
    lost: u64,
    file: Option<(NaiveDate, File)>,
    unsynced: bool,
    last_sync: Instant,
    /// After a failed write, no new attempt before this.
    retry_at: Instant,
}

impl Writer {
    fn run(mut self, rx: &Receiver<Entry>) {
        loop {
            match rx.recv_timeout(SYNC_EVERY) {
                Ok(entry) => self.keep(entry),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            while let Ok(entry) = rx.try_recv() {
                self.keep(entry);
            }
            if Instant::now() >= self.retry_at {
                self.write_waiting();
            }
            if self.unsynced && self.last_sync.elapsed() >= SYNC_EVERY {
                self.sync();
            }
        }
        // Closing: one last try, then sync.
        self.write_waiting();
        self.sync();
    }

    fn keep(&mut self, entry: Entry) {
        if self.waiting.len() >= self.limit {
            self.lost += 1;
        } else {
            self.waiting.push_back(entry);
        }
    }

    fn write_waiting(&mut self) {
        let result = (|| -> std::io::Result<()> {
            if self.lost > 0 {
                let time = self.waiting.front().map_or_else(Local::now, |e| e.time);
                let source = self.waiting.front().map_or("", |e| e.source);
                let report = Entry {
                    time,
                    source,
                    body: Body::Lost { count: self.lost },
                };
                self.write(&report)?;
                self.lost = 0;
            }
            while let Some(entry) = self.waiting.front() {
                let entry = entry.clone();
                self.write(&entry)?;
                self.waiting.pop_front();
            }
            Ok(())
        })();
        let problem = match result {
            Ok(()) => None,
            Err(e) => {
                // Let go of the file; the next try opens it again.
                self.file = None;
                self.retry_at = Instant::now() + SYNC_EVERY;
                Some(format!("{}: {e}", self.dir.display()))
            }
        };
        *self.problem.lock().unwrap_or_else(PoisonError::into_inner) = problem;
    }

    fn write(&mut self, entry: &Entry) -> std::io::Result<()> {
        let day = entry.time.date_naive();
        if self.file.as_ref().is_none_or(|(d, _)| *d != day) {
            self.sync();
            std::fs::create_dir_all(&self.dir)?;
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(day_file(&self.dir, day))?;
            self.file = Some((day, file));
        }
        let Some((_, file)) = &mut self.file else {
            return Ok(());
        };
        let mut line = entry.to_json();
        line.push('\n');
        file.write_all(line.as_bytes())?;
        file.flush()?;
        self.unsynced = true;
        Ok(())
    }

    fn sync(&mut self) {
        if let Some((_, file)) = &self.file
            && self.unsynced
        {
            // A failed sync shows up as a failed write soon enough.
            let _ = file.sync_data();
        }
        self.unsynced = false;
        self.last_sync = Instant::now();
    }
}
