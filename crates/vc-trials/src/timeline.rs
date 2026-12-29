//! What happened in one trial, in words: for a cell that fails, and for
//! `--cell`.

use vc_api::Reading;
use vc_api::behavior::{BehaviorEvent, BehaviorId, EventKind, Failure, Owner};
use vc_api::registry::device_command_id;
use vc_gateway::log::{failure_text, rejected_text};
use vc_sim::Fault;

use crate::actual::full_name;
use crate::bench::Rig;
use crate::judge::{Judge, Tried, behind};
use crate::results::Timeline;
use crate::{Class, three};

/// So many events as with no fault are written out.
const FEW: usize = 3;

impl Judge<'_> {
    /// `faults`, each with its cycle and its name, the first of them at the
    /// point at `point`.
    pub(crate) fn timeline(
        &self,
        tried: &Tried,
        point: usize,
        faults: &[(i64, Fault, String)],
    ) -> Result<Timeline, String> {
        let set: Vec<(i64, Fault)> = faults.iter().map(|(at, f, _)| (*at, *f)).collect();
        let mut events = Vec::new();
        let mut last = 0;
        let (seen, rig) = self
            .trial_seen(tried, point, &set, |cycle, rig| {
                events.extend(self.events_of(cycle, rig));
                last = cycle;
            })
            .map_err(|e| e.to_string())?;
        let mut lines = Vec::new();
        let mut found = Vec::new();
        let class = seen.class();
        let mut why: Vec<(String, Vec<String>)> = Vec::new();
        for (at, _, name) in faults {
            match *at <= last {
                true => lines.push((*at, format!("fault: {name}"))),
                false => found.push(format!("{name} was not set: the run was over before it")),
            }
        }
        // What went as with no fault is one line: the document has that run.
        let first = set.first().map_or(0, |(at, _)| *at);
        let then = tried.events.iter().filter(|(cycle, _)| *cycle >= first);
        let alike = events.iter().zip(then).take_while(|(a, b)| a == b).count();
        if alike > FEW {
            let to = events[alike - 1].0;
            let text = format!("as with no fault up to here, {alike} events");
            events.splice(..alike, [(to, text)]);
        }
        lines.extend(events);
        for finding in self.findings(&seen) {
            // A run that nothing noticed is Silent by its hazards too.
            let counts = |c: Class| c == class || (class, c) == (Class::Silent, Class::Hazard);
            if let Some((_, what, of)) = finding.why.filter(|(c, ..)| counts(*c)) {
                match why.iter_mut().find(|(w, _)| *w == what) {
                    Some((_, all)) if all.contains(&of) => {}
                    Some((_, all)) => all.push(of),
                    None => why.push((what, vec![of])),
                }
            }
            match finding.cycle {
                Some(_) if finding.is_event => {}
                Some(cycle) => lines.push((cycle, finding.text)),
                None => found.push(finding.text),
            }
        }
        // What is in one cycle stays in this order.
        lines.sort_by_key(|(cycle, _)| *cycle);
        // What is as it is with no fault says nothing.
        let mut left = self.left(tried.case.run.owner, &rig);
        left.retain(|line| !tried.left.contains(line));
        Ok(Timeline {
            class,
            why: why
                .into_iter()
                .map(|(what, of)| format!("{what} {}", of.join(", ")).trim_end().to_owned())
                .collect(),
            lines,
            found,
            left,
        })
    }

    /// The events of one cycle, in words.
    pub(crate) fn events_of(&self, cycle: i64, rig: &Rig) -> Vec<(i64, String)> {
        let texts = rig.events.iter().filter_map(|e| self.event_text(e));
        texts.map(|text| (cycle, text)).collect()
    }

    /// An event, in the words of the command log. `None` for a mode, which is
    /// no part of a trial.
    fn event_text(&self, event: &BehaviorEvent) -> Option<String> {
        let bench = self.bench;
        let mut owners = bench.behaviors.owners.iter();
        let owner = owners.find(|o| o.owner == event.owner)?;
        let of = |b: BehaviorId| &owner.behaviors[usize::from(b.0)];
        let name = |b: BehaviorId| format!("{}.{}", owner.name, of(b).name);
        let node = |b: BehaviorId, n: u16| {
            let title = of(b).titles.get(usize::from(n));
            title.map_or(String::new(), |t| format!("n{n} \"{t}\""))
        };
        let failure = |b: BehaviorId, f: Failure| {
            let why = failure_text(&bench.description, f.reason);
            format!("at {}: {why}", node(b, f.node))
        };
        let device = |n: usize| full_name(&bench.devices.devices[n]);
        Some(match event.kind {
            EventKind::Mode(_) | EventKind::Retried { .. } => return None,
            EventKind::Started { behavior, .. } => format!("{} starts", name(behavior)),
            EventKind::Succeeded { behavior } => format!("{} succeeds", name(behavior)),
            EventKind::Step { behavior, step, of } => {
                format!("{}: step {} of {of}", name(behavior), step + 1)
            }
            EventKind::Failed {
                behavior,
                failure: f,
            } => {
                format!("{} failed {}", name(behavior), failure(behavior, f))
            }
            EventKind::Halted { behavior, cause } => {
                format!("{} was halted: {}", name(behavior), cause.text())
            }
            EventKind::Aborting {
                behavior,
                cause,
                failure: f,
            } => {
                let at = f.map_or(String::new(), |f| format!(" {}", failure(behavior, f)));
                format!("{} aborts, {}{at}", name(behavior), cause.text())
            }
            EventKind::Aborted { behavior } => format!("{} was aborted", name(behavior)),
            EventKind::AbortFailed {
                behavior,
                failure: f,
            } => {
                let at = failure(behavior, f);
                format!("{}: its on_abort failed {at}", name(behavior))
            }
            EventKind::Held { behavior, held, .. } => {
                let at = failure(behavior, held.failure);
                format!("{} is held {at}", name(behavior))
            }
            EventKind::State(state) => {
                let state = state.map(|s| owner.states[usize::from(s.0)].as_str());
                format!("{} is {}", owner.name, state.unwrap_or("unknown"))
            }
            EventKind::Command {
                device: d,
                command,
                rejected,
                ..
            } => {
                let kind = bench.description.devices.get(d.index())?.kind;
                let word = device_command_id(kind, command).map_or("?", |id| id.as_str());
                let value = command.value();
                let value = value.map_or(String::new(), |v| format!(" {}", three(v.into())));
                let refused = rejected.map_or(String::new(), |(reason, interlock)| {
                    let why = rejected_text(&bench.description, d, reason, interlock);
                    format!(", refused: {why}")
                });
                format!("{} {word}{value}{refused}", device(d.index()))
            }
            EventKind::Trip {
                device: d,
                interlock,
                held_by,
                ..
            } => {
                let device_here = bench.description.devices.get(d.index());
                let why = device_here.and_then(|d| d.interlocks.get(usize::from(interlock)));
                let why = why.map_or("", |i| i.reason.as_str());
                let what = match held_by {
                    None => "tripped",
                    Some(_) => "would trip, and another interlock holds it",
                };
                format!("{} {what}: {why}", device(d.index()))
            }
            EventKind::InstrumentLost { instrument, .. } => {
                format!("{} is lost", self.instrument(instrument.into()))
            }
            EventKind::InstrumentBack { instrument, .. } => {
                format!("{} is back", self.instrument(instrument.into()))
            }
        })
    }

    pub(crate) fn instrument(&self, n: usize) -> &str {
        let mut all = self.bench.bus.instruments();
        all.nth(n).map_or("an instrument", |i| i.name.as_str())
    }

    /// Each device of the behavior's system, or for the tool's of every one:
    /// its state, what is true behind it, and what the tool reads of that.
    pub(crate) fn left(&self, owner: usize, rig: &Rig) -> Vec<String> {
        let bench = self.bench;
        let system = match bench.behaviors.owners[owner].owner {
            Owner::System(n) => Some(usize::from(n)),
            Owner::Tool => None,
        };
        let mut out = Vec::new();
        for (n, device) in bench.devices.devices.iter().enumerate() {
            let of_system = |s: usize| bench.devices.systems[s].devices.contains(&n);
            if !system.is_none_or(of_system) {
                continue;
            }
            let status = &rig.snapshot.devices[n];
            let state = match status.fault_name() {
                Some(fault) => format!("{} ({fault})", status.state_name()),
                None => status.state_name().to_owned(),
            };
            let truths = bench.actuals.of(n).iter().map(|actual| {
                let mut all = Reading::ALL.into_iter();
                let reads = all.find(|r| behind(*r) == Some(actual.name));
                let reads = reads.and_then(|r| {
                    let v = three(status.reading(r)?.into());
                    let unit = r.unit().or(device.unit()).unwrap_or_default();
                    Some(format!(", reads {v}{}", spaced(unit)))
                });
                let reads = reads.unwrap_or_default();
                let unit = spaced(&actual.unit);
                let v = three(actual.of(&rig.plant));
                format!("{} {v}{unit}{reads}", actual.name)
            });
            let truths: Vec<String> = truths.collect();
            let truths = match truths.is_empty() {
                true => "nothing is simulated behind it".to_owned(),
                false => truths.join("; "),
            };
            out.push(format!("{} {state}: {truths}", full_name(device)));
        }
        out
    }
}

fn spaced(unit: &str) -> String {
    match unit.is_empty() {
        true => String::new(),
        false => format!(" {unit}"),
    }
}
