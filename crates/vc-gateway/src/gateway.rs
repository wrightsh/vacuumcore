use std::collections::VecDeque;
use std::time::SystemTime;

use vc_api::local::ClientEnd;
use vc_api::{
    Command, CommandId, IoDescription, Level, Outcome, OutputMode, Request, Snapshot, id_of, toggle,
};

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
    /// The tab it came from needs this level to open.
    #[error("tab needs {0}")]
    Tab(Level),
    /// The command needs this level.
    #[error("needs {0}")]
    Level(Level),
    /// The device refuses it in its current state, as of the latest
    /// snapshot.
    #[error("{0}")]
    Refused(&'static str),
    /// The command queue was full.
    #[error("command queue full")]
    QueueFull,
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
        Self {
            client,
            policy,
            source,
            cycle_rate_hz,
            snapshot,
            next_seq: 1,
            records: VecDeque::new(),
            waiting: 0,
        }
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
        for outcome in self.client.outcomes() {
            let sent =
                self.records.iter_mut().rev().find(|r| {
                    r.seq == outcome.seq && matches!(r.result, RecordResult::Sent { .. })
                });
            if let Some(record) = sent {
                record.result = RecordResult::Done(outcome);
                self.waiting -= 1;
            }
        }
        if self.waiting > 0 {
            let now = self.snapshot.cycle;
            for record in self.records.iter_mut().rev() {
                if let RecordResult::Sent { cycle } = record.result
                    && now > cycle.saturating_add(NO_OUTCOME_CYCLES)
                {
                    record.result = RecordResult::NoOutcome;
                    self.waiting -= 1;
                }
            }
        }
    }

    /// Whether [`Gateway::submit`] would send `command` now, without
    /// sending or recording it. A button is enabled exactly when this is
    /// `Ok`. A full queue is found only by sending.
    pub fn check(
        &self,
        session: &Session,
        tab: Option<Tab>,
        command: &Command,
    ) -> Result<(), Denial> {
        self.decide(session, tab, command).map(|_| ())
    }

    /// Check `command` as [`Gateway::check`] does, record it, and put it on
    /// the queue if allowed. Returns its sequence number when sent.
    pub fn submit(
        &mut self,
        session: &Session,
        tab: Option<Tab>,
        command: Command,
    ) -> Result<u32, Denial> {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        let decided = self.decide(session, tab, &command);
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
        };
        self.push(record);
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

    /// The four checks, in order: resolve, tab, level, state. All off
    /// skips all but the first.
    fn decide(
        &self,
        session: &Session,
        tab: Option<Tab>,
        command: &Command,
    ) -> Result<CommandId, Denial> {
        let id = id_of(command, self.description()).ok_or(Denial::Unknown)?;
        if id == CommandId::ALL_OFF {
            return Ok(id);
        }
        if let Some(tab) = tab {
            let needs = self.policy.tab_level(tab);
            if session.level() < needs {
                return Err(Denial::Tab(needs));
            }
        }
        let device = match command {
            Command::Device { device, .. } => Some(*device),
            _ => None,
        };
        let needs = self.policy.required(id, device);
        if session.level() < needs {
            return Err(Denial::Level(needs));
        }
        if let Command::Device { device, command } = command
            && let Some(status) = self.snapshot.devices.get(device.index())
            && let Some(reason) = status.refusal(*command)
        {
            return Err(Denial::Refused(reason));
        }
        Ok(id)
    }

    fn target_name(&self, command: &Command) -> String {
        let description = self.description();
        match *command {
            Command::AllOff => "tool".to_owned(),
            Command::SetDigital { signal, .. } | Command::SetAnalog { signal, .. } => description
                .signals
                .get(signal.index())
                .map_or_else(|| format!("signal {}", signal.0), |s| s.name.clone()),
            Command::Device { device, .. } => description
                .devices
                .get(device.index())
                .map_or_else(|| format!("device {}", device.0), |d| d.name.clone()),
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
        }
    }
}
