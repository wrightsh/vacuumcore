//! Process data on the ring drain's side (Goal 12, D135): what turns the
//! cyclic task's rows and behavior events into the recorder's starts,
//! rows, and ends.
//!
//! It runs on the ring drain's thread, so a run is recorded whether or
//! not the window is drawn (D114). What the task does not know of a start
//! (who asked, the recipe and its values) the gateway puts in a
//! [`StartBook`] as it sends the start; the drain takes it once the
//! task's outcome says the start was applied.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use chrono::{DateTime, Local, SecondsFormat};
use vc_api::behavior::{
    AbortCause, BehaviorEvent, BehaviorId, EventKind, Failure, HaltCause, Owner,
};
use vc_api::process_data::Row;
use vc_api::{CommandResult, IoDescription, Level, Outcome};
use vc_config::ResolvedBehaviors;

use crate::RecipeRun;
use crate::recorder::{Ending, Msg, Opening, RecorderLink};
use crate::run_file::{
    self, Column, Header, RecipeHeader, ResultHeader, SettingHeader, SpecNumber, Started, ToolRun,
};

/// A behavior's log shape, as a run file's header has it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LogShape {
    pub period_ms: u64,
    pub held_period_ms: u64,
    pub columns: Vec<Column>,
    /// The behavior's windows and results (Goal 13).
    pub windows: Vec<String>,
    pub results: Vec<vc_config::ResolvedResult>,
}

/// Who started a behavior and with what, as the gateway sent it.
#[derive(Clone, Debug)]
pub(crate) struct StartInfo {
    pub behavior: BehaviorId,
    pub user: String,
    pub level: Level,
    pub recipe: Option<RecipeRun>,
}

#[derive(Clone, Debug)]
enum Act {
    Start(StartInfo),
    /// An abort or a halt: who asked.
    Stop {
        user: String,
    },
}

/// Starts sent and not yet answered, kept for the drain.
const MAX_PENDING: usize = 256;

/// What the gateway knows that the task does not: each behavior's log
/// shape as saved, and who started what. Shared by the gateway and the
/// ring drain.
#[derive(Debug, Default)]
pub(crate) struct StartBook {
    /// Per system (an index into the device file's systems) and behavior.
    pub shapes: HashMap<(u16, u8), Arc<LogShape>>,
    /// Each owner's behaviors' names and titles, as saved now: a behavior
    /// saved after startup is not in the drain's description.
    names: HashMap<(Owner, u8), (String, Option<String>)>,
    pending: VecDeque<(u32, Owner, Act)>,
    /// Each owner's start that was applied last.
    current: HashMap<Owner, StartInfo>,
    /// Who last aborted or halted each owner's behavior.
    stopped_by: HashMap<Owner, String>,
    /// Per system, its settings as the task holds them (Goal 13), for a
    /// run's header.
    settings: HashMap<u16, Vec<SettingHeader>>,
}

impl StartBook {
    /// The log shapes of `behaviors`, as saved now. A save is loaded
    /// before any start sent after it, so a run's header matches its rows.
    pub fn set_shapes(&mut self, behaviors: &ResolvedBehaviors) {
        self.shapes.clear();
        self.names.clear();
        for owner in &behaviors.owners {
            for (n, b) in owner.behaviors.iter().enumerate() {
                if let Ok(slot) = u8::try_from(n) {
                    self.names
                        .insert((owner.owner, slot), (b.name.clone(), b.title.clone()));
                }
            }
            let Owner::System(system) = owner.owner else {
                continue;
            };
            for (n, b) in owner.behaviors.iter().enumerate() {
                let (Some(log), Ok(slot)) = (&b.log, u8::try_from(n)) else {
                    continue;
                };
                self.shapes.insert(
                    (system, slot),
                    Arc::new(LogShape {
                        period_ms: log.period_ms,
                        held_period_ms: log.held_period_ms,
                        columns: columns(log),
                        windows: b.windows.clone(),
                        results: b.results.clone(),
                    }),
                );
            }
        }
    }

    /// Every system's settings from now on (Goal 13). A save is refused
    /// while its system runs (D142), so a run's header has what it ran
    /// with.
    pub fn set_settings(&mut self, settings: HashMap<u16, Vec<SettingHeader>>) {
        self.settings = settings;
    }

    /// The gateway sent request `seq`, a start of `info.behavior` of
    /// `owner`.
    pub fn start_sent(&mut self, seq: u32, owner: Owner, info: StartInfo) {
        self.push(seq, owner, Act::Start(info));
    }

    /// The gateway sent request `seq`, an abort or a halt of `owner`'s
    /// behavior, for `user`.
    pub fn stop_sent(&mut self, seq: u32, owner: Owner, user: String) {
        self.push(seq, owner, Act::Stop { user });
    }

    fn push(&mut self, seq: u32, owner: Owner, act: Act) {
        if self.pending.len() >= MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending.push_back((seq, owner, act));
    }

    /// The task's outcome of a request.
    fn outcome(&mut self, outcome: &Outcome) {
        let Some(n) = self
            .pending
            .iter()
            .position(|(seq, ..)| *seq == outcome.seq)
        else {
            return;
        };
        let Some((_, owner, act)) = self.pending.remove(n) else {
            return;
        };
        if outcome.result != CommandResult::Applied {
            return;
        }
        match act {
            Act::Start(info) => {
                self.current.insert(owner, info);
            }
            Act::Stop { user } => {
                self.stopped_by.insert(owner, user);
            }
        }
    }
}

/// The book, shared.
#[derive(Clone, Debug, Default)]
pub(crate) struct SharedBook(pub Arc<Mutex<StartBook>>);

impl SharedBook {
    pub fn lock(&self) -> MutexGuard<'_, StartBook> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A run being recorded, per system.
#[derive(Clone, Debug)]
struct Open {
    run: u32,
    /// Why `on_abort` runs, in words, once it does.
    aborting: Option<String>,
}

/// The ring drain's part of process data.
pub(crate) struct Process {
    recorder: RecorderLink,
    book: SharedBook,
    description: IoDescription,
    cycle_ms: u64,
    /// Per system index.
    open: HashMap<u16, Open>,
    /// The tool's run, when it started one: its behavior and its start.
    tool_run: Option<ToolRun>,
    /// Ids given in this process, to tell two in one second apart.
    ids: HashMap<String, u32>,
    /// The task's count of dropped rows as last seen.
    rows_lost: u64,
}

fn rfc3339(t: &DateTime<Local>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, false)
}

impl Process {
    pub fn new(
        recorder: RecorderLink,
        book: SharedBook,
        description: IoDescription,
        cycle_rate_hz: f64,
    ) -> Self {
        let cycle_ms = if cycle_rate_hz.is_finite() && cycle_rate_hz > 0.0 {
            (1000.0 / cycle_rate_hz).round() as u64
        } else {
            0
        };
        Self {
            recorder,
            book,
            description,
            cycle_ms,
            open: HashMap::new(),
            tool_run: None,
            ids: HashMap::new(),
            rows_lost: 0,
        }
    }

    /// An outcome the drain took: a start or a stop it answers.
    pub fn outcome(&mut self, outcome: &Outcome) {
        self.book.lock().outcome(outcome);
    }

    /// Rows the drain took, and the task's count of rows it dropped.
    pub fn rows(&mut self, rows: Vec<Row>, task_lost: u64) {
        if !rows.is_empty() {
            self.recorder.send(Msg::Rows(rows));
        }
        let lost = task_lost.saturating_sub(self.rows_lost);
        self.rows_lost = self.rows_lost.max(task_lost);
        if lost > 0 {
            self.recorder.send(Msg::TaskLost(lost));
        }
    }

    /// An event the drain took, run at `time`. For the start of a run
    /// that is recorded, its id, for the command log's entry.
    pub fn event(&mut self, event: &BehaviorEvent, time: SystemTime) -> Option<String> {
        let time: DateTime<Local> = time.into();
        let system = match event.owner {
            Owner::Tool => {
                if let EventKind::Started { behavior, .. } = event.kind {
                    let name = self.behavior_name(Owner::Tool, behavior);
                    self.tool_run = Some(ToolRun {
                        behavior: format!("tool.{name}"),
                        started: Some(rfc3339(&time)),
                    });
                }
                return None;
            }
            Owner::System(n) => n,
        };
        match event.kind {
            EventKind::Started {
                behavior,
                by_tool,
                run,
            } => self.started(system, behavior, by_tool, run, event.cycle, time),
            EventKind::Aborting { cause, failure, .. } => {
                let text = self.abort_text(event.owner, cause, failure);
                if let Some(open) = self.open.get_mut(&system) {
                    open.aborting = Some(text);
                }
                None
            }
            EventKind::Succeeded { .. } => self.end(system, time, "succeeded", None),
            EventKind::Failed { failure, .. } => {
                let text = crate::log::failure_text(&self.description, failure.reason);
                self.end(system, time, "failed", Some(text))
            }
            EventKind::AbortFailed { failure, .. } => {
                let text = crate::log::failure_text(&self.description, failure.reason);
                self.end(
                    system,
                    time,
                    "failed",
                    Some(format!("on_abort failed: {text}")),
                )
            }
            EventKind::Aborted { .. } => {
                let cause = self.open.get(&system).and_then(|o| o.aborting.clone());
                self.end(system, time, "aborted", cause)
            }
            EventKind::Halted { cause, .. } => {
                let text = match cause {
                    HaltCause::Person => self.by(event.owner, cause.text()),
                    _ => cause.text().to_owned(),
                };
                self.end(system, time, "halted", Some(text))
            }
            _ => None,
        }
    }

    /// `what`, and who asked for it when known: `abort by operator`.
    fn by(&self, owner: Owner, what: &str) -> String {
        match self.book.lock().stopped_by.get(&owner) {
            Some(user) => format!("{what} by {user}"),
            None => what.to_owned(),
        }
    }

    fn abort_text(&self, owner: Owner, cause: AbortCause, failure: Option<Failure>) -> String {
        match (cause, failure) {
            (AbortCause::Person, _) => self.by(owner, cause.text()),
            (_, Some(f)) => format!(
                "{}: {}",
                cause.text(),
                crate::log::failure_text(&self.description, f.reason)
            ),
            (_, None) => cause.text().to_owned(),
        }
    }

    /// A behavior's name and title: as saved now, or as at startup.
    fn behavior_names(&self, owner: Owner, behavior: BehaviorId) -> (String, Option<String>) {
        if let Some(named) = self.book.lock().names.get(&(owner, behavior.0)) {
            return named.clone();
        }
        self.description
            .owner(owner)
            .and_then(|(_, o)| o.behaviors.get(usize::from(behavior.0)))
            .map_or_else(
                || (format!("behavior {}", behavior.0), None),
                |b| (b.name.clone(), b.title.clone()),
            )
    }

    fn behavior_name(&self, owner: Owner, behavior: BehaviorId) -> String {
        self.behavior_names(owner, behavior).0
    }

    fn started(
        &mut self,
        system: u16,
        behavior: BehaviorId,
        by_tool: bool,
        run: u32,
        cycle: u64,
        time: DateTime<Local>,
    ) -> Option<String> {
        // One that was still open was never ended here: it is cut short.
        self.open.remove(&system);
        let (shape, info, settings) = {
            let book = self.book.lock();
            let shape = book.shapes.get(&(system, behavior.0)).cloned()?;
            let owner = if by_tool {
                Owner::Tool
            } else {
                Owner::System(system)
            };
            let info = book
                .current
                .get(&owner)
                .filter(|i| by_tool || i.behavior == behavior)
                .cloned();
            let settings = book.settings.get(&system).cloned().unwrap_or_default();
            (shape, info, settings)
        };
        let owner = Owner::System(system);
        let system_name = match self.description.owner(owner) {
            Some((_, o)) => o.name.clone(),
            None => format!("system {system}"),
        };
        let (behavior_name, behavior_title) = self.behavior_names(owner, behavior);
        let base = run_file::run_id(&time, &system_name, &behavior_name);
        let seen = self.ids.entry(base.clone()).or_insert(0);
        *seen += 1;
        let id = match *seen {
            1 => base,
            n => format!("{base}-{n}"),
        };
        let recipe = info.as_ref().and_then(|i| i.recipe.as_ref());
        let header = Header {
            run: id.clone(),
            system: system_name,
            behavior: behavior_name,
            behavior_title,
            started: Started {
                local: rfc3339(&time),
                cycle,
            },
            user: info.as_ref().map(|i| i.user.clone()),
            level: info.as_ref().map(|i| i.level.name().to_owned()),
            tool_run: if by_tool { self.tool_run.clone() } else { None },
            recipe: recipe.map(|r| RecipeHeader {
                name: r.name.clone(),
                hash: r.hash.clone(),
                values: r.values.clone().unwrap_or_default(),
                asked: crate::log::asked_json(r),
            }),
            steps: recipe.map(|r| r.steps.clone()).unwrap_or_default(),
            settings: settings.clone(),
            windows: shape.windows.clone(),
            results: result_headers(
                &shape.results,
                &settings,
                recipe.and_then(|r| r.values.as_ref()),
            ),
            period_ms: shape.period_ms,
            held_period_ms: shape.held_period_ms,
            cycle_ms: self.cycle_ms,
            columns: shape.columns.clone(),
            encoding: "raw".to_owned(),
            row_bytes: run_file::row_bytes(shape.columns.len()),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        };
        self.open.insert(
            system,
            Open {
                run,
                aborting: None,
            },
        );
        self.recorder.send(Msg::Open(Box::new(Opening {
            system,
            run,
            started: time,
            header,
        })));
        Some(id)
    }

    fn end(
        &mut self,
        system: u16,
        time: DateTime<Local>,
        outcome: &'static str,
        cause: Option<String>,
    ) -> Option<String> {
        let open = self.open.remove(&system)?;
        self.recorder.send(Msg::End(Box::new(Ending {
            system,
            run: open.run,
            ended: time,
            outcome,
            cause,
        })));
        None
    }
}

/// The columns of a run file, from the log shape.
pub(crate) fn columns(log: &vc_config::ResolvedLog) -> Vec<Column> {
    let entries = log.entries.iter();
    entries
        .map(|e| Column {
            name: e.name.clone(),
            title: e.title.clone(),
            unit: e.unit.clone(),
            device: e
                .name
                .rsplit_once('.')
                .map_or_else(String::new, |(d, _)| d.to_owned()),
            reading: e.reading.name().to_owned(),
        })
        .collect()
}

/// Each result as the run starts with it: every setting and recipe
/// parameter made a number (Goal 13, D144).
pub(crate) fn result_headers(
    results: &[vc_config::ResolvedResult],
    settings: &[SettingHeader],
    values: Option<&serde_json::Value>,
) -> Vec<ResultHeader> {
    use vc_config::{ResultKind, Source};
    let number = |source: &Source| -> SpecNumber {
        match source {
            Source::Number(v) => SpecNumber::Number(*v),
            Source::Setting(name) => SpecNumber::Setting {
                setting: name.clone(),
                value: settings.iter().find(|s| s.name == *name).map(|s| s.value),
            },
            Source::Param(name) => {
                let run = values
                    .and_then(|v| v.get("run"))
                    .and_then(|run| run.get(name))
                    .and_then(serde_json::Value::as_f64);
                let steps = match run {
                    Some(_) => Vec::new(),
                    None => values
                        .and_then(|v| v.get("steps"))
                        .and_then(serde_json::Value::as_array)
                        .map(|steps| {
                            steps
                                .iter()
                                .map(|s| s.get(name).and_then(serde_json::Value::as_f64))
                                .collect()
                        })
                        .unwrap_or_default(),
                };
                SpecNumber::Param {
                    param: name.clone(),
                    value: run,
                    steps,
                }
            }
        }
    };
    results
        .iter()
        .map(|r| {
            let mut h = ResultHeader {
                name: r.name.clone(),
                title: r.title.clone(),
                kind: r.kind_name().to_owned(),
                variable: r.variable.clone(),
                column: r.column,
                window: r.window.clone(),
                window_number: r.window_number,
                per_step: r.per_step,
                unit: r.unit.clone(),
                min: None,
                max: None,
                subtract: None,
                volume: None,
                temperature: None,
                reference_c: None,
                expected: None,
                tolerance_pct: None,
            };
            match &r.kind {
                ResultKind::Rate { min, max } => {
                    h.min = min.as_ref().map(number);
                    h.max = max.as_ref().map(number);
                }
                ResultKind::Flow {
                    subtract,
                    volume,
                    temperature,
                    reference_c,
                    expected,
                    tolerance_pct,
                } => {
                    h.subtract = subtract.clone();
                    h.volume = Some(number(volume));
                    h.temperature = Some(number(temperature));
                    h.reference_c = Some(*reference_c);
                    h.expected = expected.as_ref().map(number);
                    h.tolerance_pct = tolerance_pct.as_ref().map(number);
                }
            }
            h
        })
        .collect()
}

#[cfg(test)]
mod result_header_tests {
    use super::*;
    use vc_config::{ResolvedResult, ResultKind, Source};

    fn result(name: &str, kind: ResultKind, per_step: bool) -> ResolvedResult {
        ResolvedResult {
            name: name.into(),
            title: None,
            kind,
            variable: "g.pressure".into(),
            column: 2,
            variable_unit: Some("Torr".into()),
            window: "fill".into(),
            window_number: 2,
            per_step,
            unit: "sccm".into(),
        }
    }

    #[test]
    fn settings_and_parameters_are_numbers_in_the_header() {
        let flow = result(
            "flow",
            ResultKind::Flow {
                subtract: Some("leak".into()),
                volume: Source::Setting("volume".into()),
                temperature: Source::Param("temperature".into()),
                reference_c: 20.0,
                expected: Some(Source::Param("flow".into())),
                tolerance_pct: Some(Source::Number(2.0)),
            },
            true,
        );
        let rate = result(
            "leak",
            ResultKind::Rate {
                min: None,
                max: Some(Source::Setting("missing".into())),
            },
            false,
        );
        let settings = [SettingHeader {
            name: "volume".into(),
            title: None,
            value: 48.5,
            unit: Some("l".into()),
            default: false,
        }];
        let recipe = RecipeRun {
            name: "ar_points".into(),
            hash: "x".into(),
            values: Some(serde_json::json!({
                "run": { "temperature": 21.5 },
                "steps": [ { "name": "a", "flow": 20 }, { "name": "b", "flow": 50 } ] })),
            asked: Vec::new(),
            steps: vec!["a".into(), "b".into()],
        };
        let headers = result_headers(&[rate, flow], &settings, recipe.values.as_ref());
        let flow = &headers[1];
        assert_eq!(
            flow.volume,
            Some(SpecNumber::Setting {
                setting: "volume".into(),
                value: Some(48.5)
            })
        );
        assert_eq!(
            flow.temperature.as_ref().and_then(|t| t.at(Some(1))),
            Some(21.5)
        );
        let expected = flow.expected.as_ref().unwrap();
        assert_eq!(
            (expected.at(Some(0)), expected.at(Some(1))),
            (Some(20.0), Some(50.0))
        );
        assert_eq!(expected.at(None), None);
        assert_eq!(flow.tolerance_pct, Some(SpecNumber::Number(2.0)));
        assert_eq!(flow.reference_c, Some(20.0));
        assert_eq!(flow.subtract.as_deref(), Some("leak"));
        assert!(flow.per_step && flow.min.is_none());
        // A setting with no value known says so: no number is made up.
        assert_eq!(headers[0].max.as_ref().and_then(|m| m.at(None)), None);

        // As JSON, and read back.
        let text = serde_json::to_string(&headers).unwrap();
        assert!(
            text.contains(r#""volume":{"setting":"volume","value":48.5}"#),
            "{text}"
        );
        assert!(
            text.contains(r#""expected":{"param":"flow","steps":[20.0,50.0]}"#),
            "{text}"
        );
        let back: Vec<ResultHeader> = serde_json::from_str(&text).unwrap();
        assert_eq!(back, headers);

        // With no recipe, a parameter has no value.
        let none = result_headers(&headers_source(), &settings, None);
        assert_eq!(
            none[0].temperature.as_ref().and_then(|t| t.at(Some(0))),
            None
        );
    }

    fn headers_source() -> Vec<ResolvedResult> {
        vec![result(
            "flow",
            ResultKind::Flow {
                subtract: None,
                volume: Source::Number(20.0),
                temperature: Source::Param("temperature".into()),
                reference_c: 0.0,
                expected: None,
                tolerance_pct: None,
            },
            false,
        )]
    }
}
