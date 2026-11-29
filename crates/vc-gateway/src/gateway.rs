use std::collections::VecDeque;
use std::time::SystemTime;

use vc_api::local::ClientEnd;
use vc_api::registry::{INTERLOCK_OVERRIDE, INTERLOCK_RELEASE};
use vc_api::{
    Command, CommandId, DeviceCommand, DeviceId, InterlockAction, IoDescription, Level, Outcome,
    OutputMode, Request, Snapshot, id_of, toggle,
};

use crate::log::{Body, CommandLog, Entry, SessionEvent};
use crate::{Policy, Session, Tab};

/// Records kept in memory, oldest dropped first. The command log on disk
/// (step 5.7) keeps everything.
pub const MAX_RECORDS: usize = 10_000;

/// Cycles after sending with no outcome before a request is marked
/// [`RecordResult::NoOutcome`]. The cyclic task answers in the cycle it
/// takes the request, so this is far more than a queue's worth.
pub const NO_OUTCOME_CYCLES: u64 = 100;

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
    /// Why the gateway sent it itself, such as `logout` for an override
    /// released when the level dropped; `None` for a client's request.
    pub cause: Option<&'static str>,
}

/// The gateway in front of one link to the cyclic task. Never blocks.
pub struct Gateway {
    client: ClientEnd,
    policy: Policy,
    source: &'static str,
    cycle_rate_hz: f64,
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
}

impl Gateway {
    /// A gateway for `client`. `source` names the application in the
    /// records; `cycle_rate_hz` turns toggle settings into frequencies.
    pub fn new(
        client: ClientEnd,
        policy: Policy,
        source: &'static str,
        cycle_rate_hz: f64,
    ) -> Self {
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
        Self {
            client,
            policy,
            source,
            cycle_rate_hz,
            snapshot,
            next_seq: 1,
            records: VecDeque::new(),
            waiting: 0,
            log: None,
            entries: VecDeque::new(),
            written: 0,
            reasons,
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
    /// whose it was (for a failed login, the name tried, at Viewer).
    pub fn session_event(
        &mut self,
        user: &str,
        level: Level,
        event: SessionEvent,
        detail: Option<String>,
    ) {
        let body = Body::Session {
            user: user.to_owned(),
            level,
            event,
            detail,
        };
        self.write(body, chrono::Local::now());
    }

    /// The application is closing: requests still waiting get no outcome,
    /// a `shutdown` entry is written, and the log is synced and closed.
    pub fn shutdown(&mut self) {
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
            cause: r.cause,
        };
        let time = chrono::DateTime::<chrono::Local>::from(r.time);
        self.write(body, time);
    }

    /// The bus this gateway's link was made for.
    pub fn description(&self) -> &IoDescription {
        self.client.description()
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

    /// Take the latest snapshot and the outcomes reported since the last
    /// call. Call once a frame.
    pub fn poll(&mut self) {
        self.snapshot.clone_from(self.client.latest());
        let mut done = Vec::new();
        for outcome in self.client.outcomes() {
            let sent = self.records.iter().rposition(|r| {
                r.seq == outcome.seq && matches!(r.result, RecordResult::Sent { .. })
            });
            if let Some(n) = sent {
                self.records[n].result = RecordResult::Done(outcome);
                self.waiting -= 1;
                done.push(n);
            }
        }
        if self.waiting > 0 {
            let now = self.snapshot.cycle;
            for (n, record) in self.records.iter_mut().enumerate().rev() {
                if let RecordResult::Sent { cycle } = record.result
                    && now > cycle.saturating_add(NO_OUTCOME_CYCLES)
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
        self.decide(session, command, true).map(|_| ())
    }

    /// Check `command` as [`Gateway::check`] does, record it, and put it on
    /// the queue if allowed. Returns its sequence number when sent.
    pub fn submit(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        command: Command,
    ) -> Result<u32, Denial> {
        self.send(session, tab, command, None)
    }

    /// The session is now `session`, after `cause` (`login`, `logout`,
    /// `auto-logout`). Release every override the new level could not have
    /// set (D67): an override lasts at most as long as a session at its
    /// level. The releases are the gateway's own, sent whatever the level
    /// and logged with `cause`.
    pub fn session_changed(&mut self, session: &Session, cause: &'static str) {
        let description = self.description();
        let devices: Vec<DeviceId> = (0..description.devices.len())
            .filter_map(|n| u16::try_from(n).ok().map(DeviceId))
            .filter(|d| {
                let overridden = self
                    .snapshot
                    .interlocks
                    .get(d.index())
                    .is_some_and(|s| s.overridden);
                // An override sent but not yet in the snapshot counts too.
                let on_its_way = self.records.iter().any(|r| {
                    r.command == Some(INTERLOCK_OVERRIDE)
                        && matches!(r.result, RecordResult::Sent { .. })
                        && r.target == description.devices[d.index()].name
                });
                (overridden || on_its_way)
                    && session.level() < self.policy.required(INTERLOCK_OVERRIDE, Some(*d))
            })
            .collect();
        for device in devices {
            let release = Command::Interlock {
                device,
                action: InterlockAction::Release,
            };
            // Only a full queue can stop it; the log says so.
            let _ = self.send(session, None, release, Some(cause));
        }
    }

    /// Check, record, and send. A request of the gateway's own (`cause`)
    /// skips the level check.
    fn send(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        command: Command,
        cause: Option<&'static str>,
    ) -> Result<u32, Denial> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let decided = self.decide(session, &command, cause.is_none());
        let result = match decided {
            Err(denial) => Err(denial),
            Ok(_) => self
                .client
                .send(Request::new(seq, command))
                .map_err(|_| Denial::QueueFull),
        };
        let record = Record {
            seq,
            time: SystemTime::now(),
            user: session.user().to_owned(),
            level: session.level(),
            source: self.source,
            tab,
            target: self.target_name(&command),
            command: id_of(&command, self.description()),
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
            cause,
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

    /// The checks, in order: resolve, level, state, interlock. All off
    /// skips all but the first; the gateway's own requests skip the level
    /// (`level` false). The tab is recorded, never checked (D61).
    fn decide(
        &self,
        session: &Session,
        command: &Command,
        level: bool,
    ) -> Result<CommandId, Denial> {
        let id = id_of(command, self.description()).ok_or(Denial::Unknown)?;
        if id == CommandId::ALL_OFF {
            return Ok(id);
        }
        let device = match command {
            Command::Device { device, .. } | Command::Interlock { device, .. } => Some(*device),
            _ => None,
        };
        let needs = self.policy.required(id, device);
        if level && session.level() < needs {
            return Err(Denial::Level(needs));
        }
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
