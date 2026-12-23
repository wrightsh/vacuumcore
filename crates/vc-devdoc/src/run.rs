//! Running a scenario through a kind's real `step`, and what the runs of
//! a kind show together: transitions, what a fault leaves on the outputs,
//! and what no scenario reaches (Goal 16, D168).
//!
//! There is no bus, simulator, thread, or clock here: bus time is counted
//! from 0 in cycles of [`CYCLE_MS`].

use std::collections::BTreeSet;

use vc_api::{DeviceCommand, DeviceKind, DeviceStatus, registry};
use vc_config::{DeviceSpec, KeyType, device_keys};
use vc_device::{
    BusDuration, BusTime, Mfc, MfcCommand, MfcInputs, Valve, ValveCommand, ValveInputs,
};

use crate::markdown::{code, number};
use crate::scenario::{Action, CYCLE_MS, Input, Scenario};

/// What a scenario did: a row for each cycle in which something changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    pub name: String,
    pub title: String,
    pub changes: Vec<(String, String)>,
    /// The device's output signals, in the order of [`Row::outputs`].
    pub outputs: Vec<&'static str>,
    pub rows: Vec<Row>,
    pub transitions: Vec<Transition>,
    /// The state before the first cycle.
    initial: &'static str,
    accepted: Vec<&'static str>,
    all_off: bool,
    bus_lost: bool,
    on_fault: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub t_ms: u64,
    /// The inputs that changed, in words.
    pub input: String,
    /// The command given, and why it was refused if it was.
    pub command: String,
    pub state: &'static str,
    pub outputs: Vec<String>,
    pub fault: Option<&'static str>,
}

/// A change of state in one cycle.
#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    pub from: &'static str,
    pub to: &'static str,
    /// The command given in that cycle, or the input that changed, or
    /// "time".
    pub on: String,
    pub fault: Option<&'static str>,
    /// The outputs before and after.
    pub before: Vec<String>,
    pub after: Vec<String>,
}

/// The inputs as they stand, one value for each of the device's.
struct Inputs {
    values: Vec<(&'static str, f32)>,
    valid: bool,
    bus_lost: bool,
}

impl Inputs {
    fn set(&mut self, input: Input) {
        let (role, value) = match input {
            Input::Digital(role, on) => (role, f32::from(u8::from(on))),
            Input::Analog(role, value) => (role, value),
            Input::Valid(valid) => {
                self.valid = valid;
                return;
            }
            Input::BusLost(lost) => {
                self.bus_lost = lost;
                return;
            }
        };
        for (r, v) in &mut self.values {
            if *r == role {
                *v = value;
            }
        }
    }

    fn analog(&self, role: &str) -> f32 {
        let value = self.values.iter().find(|(r, _)| *r == role);
        value.map_or(f32::NAN, |(_, v)| *v)
    }

    /// A digital input, asserted or not; off when it is not wired, as in
    /// the cyclic task.
    fn digital(&self, role: &str) -> bool {
        self.values.iter().any(|(r, v)| *r == role && *v != 0.0)
    }

    /// As in the cyclic task, no input is valid while the bus is lost.
    fn valid(&self) -> bool {
        self.valid && !self.bus_lost
    }
}

/// A kind's state machine under its device-file and registry words: the
/// one place here that a new kind is added to.
enum Machine {
    Mfc(Mfc),
    Valve(Valve),
}

impl Machine {
    fn new(spec: &DeviceSpec) -> Result<Self, String> {
        match spec {
            DeviceSpec::Mfc { config, .. } => Ok(Machine::Mfc(Mfc::new(*config))),
            DeviceSpec::Valve { config, .. } => Ok(Machine::Valve(Valve::new(*config))),
            DeviceSpec::TwoPosition { .. }
            | DeviceSpec::Gauge { .. }
            | DeviceSpec::TurboPump { .. }
            | DeviceSpec::RfGenerator { .. }
            | DeviceSpec::ThrottleValve { .. } => {
                Err("scenarios cannot be run for this type yet (Goal 16 step 16.9)".into())
            }
        }
    }

    /// The device's output signals.
    fn outputs(&self) -> Vec<&'static str> {
        match self {
            Machine::Mfc(_) => vec!["setpoint"],
            Machine::Valve(_) => vec!["output"],
        }
    }

    /// One cycle, as the cyclic task makes it: All off clears the outputs
    /// at once and asks the device to go to rest in the same cycle. Returns
    /// the values written to [`outputs`](Self::outputs).
    fn step(&mut self, now: BusTime, inputs: &Inputs, action: Option<Action>) -> Vec<String> {
        match self {
            Machine::Mfc(m) => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(MfcCommand::SetFlow(0.0))
                    }
                    Some(Action::Command(DeviceCommand::SetFlow(v))) => {
                        Some(MfcCommand::SetFlow(v))
                    }
                    Some(Action::Command(DeviceCommand::Reset)) => Some(MfcCommand::Reset),
                    // A scenario file has only its kind's commands.
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = MfcInputs {
                    flow: inputs.analog("flow"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                vec![number(m.step(now, inputs, command).output)]
            }
            Machine::Valve(m) => {
                let command = match action {
                    Some(Action::AllOff) => {
                        m.clear_output();
                        Some(m.rest_command())
                    }
                    Some(Action::Command(DeviceCommand::Open)) => Some(ValveCommand::Open),
                    Some(Action::Command(DeviceCommand::Close)) => Some(ValveCommand::Close),
                    Some(Action::Command(DeviceCommand::Reset)) => Some(ValveCommand::Reset),
                    Some(Action::Command(_)) | None => None,
                };
                let inputs = ValveInputs {
                    open: inputs.digital("open_input"),
                    closed: inputs.digital("closed_input"),
                    valid: inputs.valid(),
                    bus_lost: inputs.bus_lost,
                };
                vec![on_off(m.step(now, inputs, command).output)]
            }
        }
    }

    fn status(&self, now: BusTime) -> DeviceStatus {
        match self {
            Machine::Mfc(m) => DeviceStatus::Mfc(m.status(now)),
            Machine::Valve(m) => DeviceStatus::Valve(m.status(now)),
        }
    }
}

/// A digital output's level in a timeline.
fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.into()
}

fn command_text(kind: DeviceKind, action: Action) -> String {
    match action {
        Action::AllOff => code("all_off"),
        Action::Command(c) => {
            let id = registry::device_command_id(kind, c).map_or("", |i| i.as_str());
            match c.value() {
                Some(v) => format!("{} {}", code(id), number(v)),
                None => code(id),
            }
        }
    }
}

fn input_text(input: Input) -> String {
    match input {
        Input::Digital(role, on) => format!("{} {}", code(role), if on { "on" } else { "off" }),
        Input::Analog(role, v) => format!("{} {}", code(role), number(v)),
        Input::Valid(true) => "inputs valid".into(),
        Input::Valid(false) => "inputs invalid".into(),
        Input::BusLost(true) => "bus lost".into(),
        Input::BusLost(false) => "bus back".into(),
    }
}

/// What a transition is put down to, in the words of a diagram's label.
fn trigger(kind: DeviceKind, inputs: &[Input], action: Option<Action>) -> String {
    match action {
        Some(Action::AllOff) => return "all_off".into(),
        Some(Action::Command(c)) => {
            let id = registry::device_command_id(kind, c).map_or("", |i| i.as_str());
            // Zero is a different command in all but name: it is off.
            return match c.value() {
                Some(0.0) => format!("{id} 0"),
                _ => id.into(),
            };
        }
        None => {}
    }
    if inputs.is_empty() {
        return "time".into();
    }
    let words: Vec<String> = inputs
        .iter()
        .map(|i| match i {
            Input::Digital(..) => input_text(*i).replace('`', ""),
            Input::Analog(role, _) => (*role).to_owned(),
            Input::Valid(_) | Input::BusLost(_) => input_text(*i),
        })
        .collect();
    words.join(", ")
}

/// Run one scenario.
pub fn run(kind: DeviceKind, scenario: &Scenario) -> Result<Timeline, String> {
    let mut machine = Machine::new(&scenario.spec)
        .map_err(|problem| format!("scenario `{}`: {problem}", scenario.name))?;
    let mut inputs = Inputs {
        values: scenario.inputs.iter().map(|(r, _)| (*r, 0.0)).collect(),
        valid: true,
        bus_lost: false,
    };
    let mut before = machine.status(BusTime::default());
    let mut out = Timeline {
        name: scenario.name.clone(),
        title: scenario.title.clone(),
        changes: scenario.changes.clone(),
        outputs: machine.outputs(),
        rows: Vec::new(),
        transitions: Vec::new(),
        initial: before.state_name(),
        accepted: Vec::new(),
        all_off: false,
        bus_lost: false,
        on_fault: scenario.on_fault(kind),
    };
    let mut steps = scenario.steps.iter().peekable();
    let mut last: Option<(&'static str, Option<&'static str>, Vec<String>)> = None;
    for cycle in 0..=scenario.until_ms / CYCLE_MS {
        let t_ms = cycle * CYCLE_MS;
        let now = BusTime(BusDuration::from_millis(t_ms).as_nanos());
        let step = steps.next_if(|s| s.at_ms == t_ms);
        let changed: &[Input] = step.map_or(&[], |s| &s.inputs);
        let action = step.and_then(|s| s.action);
        for input in changed {
            inputs.set(*input);
        }
        out.bus_lost |= inputs.bus_lost;
        let mut command = String::new();
        if let Some(action) = action {
            command = command_text(kind, action);
            match action {
                Action::AllOff => out.all_off = true,
                Action::Command(c) => match before.refusal(c) {
                    Some(why) => command.push_str(&format!(", refused: \"{why}\"")),
                    None => out
                        .accepted
                        .extend(registry::device_command_id(kind, c).map(|i| i.as_str())),
                },
            }
        }
        let outputs = machine.step(now, &inputs, action);
        let status = machine.status(now);
        let shown = (status.state_name(), status.fault_name(), outputs);
        if before.state_name() != shown.0 {
            out.transitions.push(Transition {
                from: before.state_name(),
                to: shown.0,
                on: trigger(kind, changed, action),
                fault: shown.1,
                before: last.as_ref().map_or_else(Vec::new, |l| l.2.clone()),
                after: shown.2.clone(),
            });
        }
        if step.is_some() || last.as_ref() != Some(&shown) || t_ms == scenario.until_ms {
            let input: Vec<String> = changed.iter().map(|i| input_text(*i)).collect();
            out.rows.push(Row {
                t_ms,
                input: input.join(", "),
                command,
                state: shown.0,
                outputs: shown.2.clone(),
                fault: shown.1,
            });
        }
        last = Some(shown);
        before = status;
    }
    Ok(out)
}

/// The runs of a kind's scenarios.
#[derive(Clone, Debug, PartialEq)]
pub struct Runs {
    pub kind: DeviceKind,
    pub timelines: Vec<Timeline>,
    pub reactions: Vec<Reaction>,
}

/// What a fault leaves on the outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub fault: &'static str,
    pub on: String,
    pub scenario: String,
    /// For each word of `on_fault`, or once for a kind with no such key:
    /// the outputs before the fault and in it.
    pub outputs: Vec<(Option<&'static str>, Vec<String>, Vec<String>)>,
}

/// An edge of the state diagram, with the scenarios that show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: &'static str,
    pub to: &'static str,
    pub on: String,
    pub shown_by: Vec<String>,
}

fn on_fault_words(kind: DeviceKind) -> &'static [&'static str] {
    let key = device_keys(kind).iter().find(|k| k.name == "on_fault");
    match key.map(|k| k.ty) {
        Some(KeyType::Choice(words)) => words,
        _ => &[],
    }
}

impl Runs {
    pub fn of(kind: DeviceKind, scenarios: &[Scenario]) -> Result<Self, String> {
        let timelines = scenarios
            .iter()
            .map(|s| run(kind, s))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Runs {
            kind,
            reactions: reactions(kind, scenarios, &timelines)?,
            timelines,
        })
    }

    /// The states the machine starts in, before its first cycle. It may
    /// depend on how the device is set up.
    pub fn initial(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for t in &self.timelines {
            if !out.contains(&t.initial) {
                out.push(t.initial);
            }
        }
        out
    }

    /// Every transition shown, in the order of the kind's states.
    pub fn edges(&self) -> Vec<Edge> {
        let mut edges: Vec<Edge> = Vec::new();
        for timeline in &self.timelines {
            for t in &timeline.transitions {
                let on = match t.fault {
                    Some(fault) => format!("{}, {fault}", t.on),
                    None => t.on.clone(),
                };
                let edge = edges
                    .iter_mut()
                    .find(|e| (e.from, e.to, &e.on) == (t.from, t.to, &on));
                match edge {
                    Some(edge) if edge.shown_by.contains(&timeline.name) => {}
                    Some(edge) => edge.shown_by.push(timeline.name.clone()),
                    None => edges.push(Edge {
                        from: t.from,
                        to: t.to,
                        on,
                        shown_by: vec![timeline.name.clone()],
                    }),
                }
            }
        }
        let place = |name: &str| self.kind.states().iter().position(|s| *s == name);
        edges.sort_by_key(|e| (place(e.from), place(e.to)));
        edges
    }

    /// What no scenario reaches, each a line that names it.
    pub fn uncovered(&self) -> Vec<String> {
        let kind = self.kind;
        let mut out = Vec::new();
        let mut need = |reached: bool, what: String| {
            if !reached {
                out.push(format!("{}: no scenario {what}", kind.word()));
            }
        };
        let rows = || self.timelines.iter().flat_map(|t| &t.rows);
        let states: BTreeSet<&str> = rows().map(|r| r.state).collect();
        let faults: BTreeSet<&str> = rows().filter_map(|r| r.fault).collect();
        for state in kind.states() {
            need(states.contains(state), format!("reaches `{state}`"));
        }
        for fault in kind.faults() {
            need(
                faults.contains(fault),
                format!("reaches the fault `{fault}`"),
            );
        }
        for command in kind.commands() {
            let id = registry::device_command_id(kind, *command).map_or("", |i| i.as_str());
            let accepted = self.timelines.iter().any(|t| t.accepted.contains(&id));
            // A Reset is accepted only in fault, so this is a Reset too.
            need(accepted, format!("has `{id}` accepted"));
        }
        for word in on_fault_words(kind) {
            let shown = self.timelines.iter().any(|t| {
                t.on_fault.as_deref() == Some(*word) && t.rows.iter().any(|r| r.fault.is_some())
            });
            need(
                shown,
                format!("reaches a fault with `on_fault = \"{word}\"`"),
            );
        }
        need(
            self.timelines.iter().any(|t| t.bus_lost),
            "loses the bus".into(),
        );
        need(
            self.timelines.iter().any(|t| t.all_off),
            "has All off".into(),
        );
        out
    }
}

/// Each fault the scenarios show, by what brought it, with the outputs it
/// leaves for each `on_fault`: the first scenario that shows it is run
/// again with each word.
fn reactions(
    kind: DeviceKind,
    scenarios: &[Scenario],
    timelines: &[Timeline],
) -> Result<Vec<Reaction>, String> {
    let mut out: Vec<Reaction> = Vec::new();
    for (scenario, timeline) in scenarios.iter().zip(timelines) {
        for shown in &timeline.transitions {
            let Some(fault) = shown.fault else { continue };
            if out.iter().any(|r| r.fault == fault && r.on == shown.on) {
                continue;
            }
            let same = |t: &&Transition| t.fault == shown.fault && t.on == shown.on;
            let mut outputs = Vec::new();
            for word in on_fault_words(kind) {
                let again = run(kind, &scenario.with_on_fault(kind, word)?)?;
                if let Some(t) = again.transitions.iter().find(same) {
                    outputs.push((Some(*word), t.before.clone(), t.after.clone()));
                }
            }
            if on_fault_words(kind).is_empty() {
                outputs.push((None, shown.before.clone(), shown.after.clone()));
            }
            out.push(Reaction {
                fault,
                on: shown.on.clone(),
                scenario: timeline.name.clone(),
                outputs,
            });
        }
    }
    let place = |name: &str| kind.faults().iter().position(|f| *f == name);
    out.sort_by_key(|r| place(r.fault));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenario::parse_scenarios;

    const MFC: &str = include_str!("../../../docs/devices/mfc.scenarios.toml");

    fn runs(text: &str) -> Runs {
        let scenarios = parse_scenarios(DeviceKind::Mfc, text).unwrap();
        Runs::of(DeviceKind::Mfc, &scenarios).unwrap()
    }

    /// `(t, state, output, fault)` of each row of a scenario.
    fn rows<'r>(runs: &'r Runs, name: &str) -> Vec<(u64, &'r str, &'r str, Option<&'r str>)> {
        let timeline = runs.timelines.iter().find(|t| t.name == name).unwrap();
        timeline
            .rows
            .iter()
            .map(|r| (r.t_ms, r.state, r.outputs[0].as_str(), r.fault))
            .collect()
    }

    #[test]
    fn a_scenario_run_twice_is_the_same() {
        assert_eq!(runs(MFC), runs(MFC));
    }

    #[test]
    fn the_mfcs_scenarios_reach_everything() {
        assert_eq!(runs(MFC).uncovered(), Vec::<String>::new());
    }

    /// The question the goal's acceptance asks of the document: the output
    /// after a deviation held, and after a bus loss in that state.
    #[test]
    fn a_held_deviation_then_a_lost_bus() {
        let runs = runs(MFC);
        let deviation = Some("deviation");
        assert_eq!(
            rows(&runs, "deviation_held_then_bus_lost")[3..5],
            [
                (4000, "fault", "100", deviation),
                (5000, "fault", "0", deviation)
            ]
        );
    }

    const VALVE: &str = include_str!("../../../docs/devices/valve.scenarios.toml");

    fn valve_runs() -> Runs {
        let scenarios = parse_scenarios(DeviceKind::Valve, VALVE).unwrap();
        Runs::of(DeviceKind::Valve, &scenarios).unwrap()
    }

    #[test]
    fn the_valves_scenarios_reach_everything() {
        assert_eq!(valve_runs().uncovered(), Vec::<String>::new());
    }

    /// A valve starts on its way to the end it rests at.
    #[test]
    fn a_kind_starts_where_its_machine_does() {
        assert_eq!(runs(MFC).initial(), ["idle"]);
        assert_eq!(valve_runs().initial(), ["closing", "opening"]);
    }

    /// All off is the command that takes a valve to rest, as in the cyclic
    /// task: it closes one that is normally closed and opens the other.
    #[test]
    fn all_off_takes_a_valve_to_rest() {
        let runs = valve_runs();
        for (name, state) in [("all_off", "closing"), ("normally_open", "opening")] {
            let row = rows(&runs, name).into_iter().find(|r| r.0 == 2000);
            assert_eq!(row, Some((2000, state, "off", None)), "{name}");
        }
    }

    #[test]
    fn a_reaction_is_shown_for_each_on_fault() {
        let runs = runs(MFC);
        let after = |fault: &str, on: &str| {
            let r = runs
                .reactions
                .iter()
                .find(|r| r.fault == fault && r.on == on);
            let outputs = &r.unwrap().outputs;
            outputs
                .iter()
                .map(|(word, _, after)| (word.unwrap(), after[0].clone()))
                .collect::<Vec<_>>()
        };
        let both = |zero: &str, hold: &str| vec![("zero", zero.into()), ("hold", hold.into())];
        assert_eq!(after("deviation", "time"), both("0", "100"));
        assert_eq!(after("io_invalid", "bus lost"), both("0", "0"));
    }

    /// A row for the first cycle, each change, and the last cycle, and none
    /// between.
    #[test]
    fn a_row_is_a_change() {
        let runs = runs(MFC);
        let times: Vec<u64> = rows(&runs, "settle").iter().map(|r| r.0).collect();
        assert_eq!(times, [0, 100, 300, 500, 1500, 3000, 3100]);
    }

    /// What is taken away is named.
    #[test]
    fn what_no_scenario_reaches_is_named() {
        let (head, _) = MFC.split_once("[[scenario]]").unwrap();
        let one = |steps: &str| {
            runs(&format!(
                "{head}[[scenario]]\nname = \"a\"\ntitle = \"A\"\nsteps = [{steps}]"
            ))
            .uncovered()
        };
        assert_eq!(
            one("{ until_ms = 100 }"),
            [
                "mfc: no scenario reaches `settling`",
                "mfc: no scenario reaches `controlling`",
                "mfc: no scenario reaches `fault`",
                "mfc: no scenario reaches the fault `settle_timeout`",
                "mfc: no scenario reaches the fault `deviation`",
                "mfc: no scenario reaches the fault `io_invalid`",
                "mfc: no scenario has `mfc.set_flow` accepted",
                "mfc: no scenario has `mfc.reset` accepted",
                "mfc: no scenario reaches a fault with `on_fault = \"zero\"`",
                "mfc: no scenario reaches a fault with `on_fault = \"hold\"`",
                "mfc: no scenario loses the bus",
                "mfc: no scenario has All off",
            ]
        );
        // A command that was refused does not count.
        let refused = one("{ at_ms = 0, command = \"mfc.reset\" }, { until_ms = 100 }");
        assert!(refused.iter().any(|p| p.contains("`mfc.reset` accepted")));
    }

    #[test]
    fn an_edge_is_one_line_with_all_that_show_it() {
        let edges = runs(MFC).edges();
        let edge = |from, on: &str| {
            edges
                .iter()
                .filter(|e| e.from == from && e.on == on)
                .count()
        };
        assert_eq!(edge("idle", "mfc.set_flow"), 1);
        assert_eq!(edge("controlling", "mfc.set_flow 0"), 1);
        assert_eq!(edge("controlling", "time, deviation"), 1);
        let first = &edges[0];
        assert!(first.from == "idle" && first.shown_by.len() > 3);
    }
}
