//! A tool made ready for its trials, and one task of it that is stepped with
//! no pacing (step 23.3).

use thiserror::Error;
use vc_api::behavior::{
    BehaviorAction, BehaviorEvent, BehaviorId, Load, Mode, Owner, OwnerStatus, RecipeEntry,
    RecipeKey, RunStatus, SettingsEntry,
};
use vc_api::local::{self, Feed};
use vc_api::process_data::Row;
use vc_api::{
    Command, CommandResult, CycleStats, IoDescription, Outcome, RejectReason, Request, Snapshot,
};
use vc_config::{CheckedRecipe, OwnerBehaviors, ResolvedBehaviors, ResolvedBus, ResolvedDevices};
use vc_io::describe_tool;
use vc_rt::CyclicTask;
use vc_sim::{Fault, FaultError, PlantDescription, PlantSnapshot, SimBackend};

use crate::Actuals;

/// Cycles stepped before anything is asked of a tool, as an application's
/// first moments: every input has its value.
const SETTLE_MS: u32 = 500;

/// One behavior to start, with the recipe it runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    /// Its owner's place in [`ResolvedBehaviors::owners`].
    pub owner: usize,
    pub behavior: BehaviorId,
    /// Of this behavior, or of the one a tool behavior passes it to.
    pub recipe: Option<CheckedRecipe>,
}

/// What a trial runs: one behavior, from where others have left the tool.
#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    /// Run before it, in order, each to success.
    pub from: Vec<Start>,
    pub run: Start,
}

#[derive(Clone, Debug, PartialEq, Error)]
pub enum TrialError {
    #[error("there is no behavior `{0}`")]
    NoBehavior(String),
    #[error("`{0}` needs a recipe")]
    NeedsRecipe(String),
    #[error("`{behavior}` did not start: {why:?}")]
    NotStarted {
        behavior: String,
        why: Option<RejectReason>,
    },
    #[error("`{behavior}` did not succeed with no fault set: {how:?}")]
    NoReference { behavior: String, how: RunStatus },
    #[error("the fault was refused: {0}")]
    Fault(#[from] FaultError),
}

/// A tool's files, resolved, and all that every trial of it reads.
#[derive(Clone, Debug)]
pub struct Bench {
    pub bus: ResolvedBus,
    pub devices: ResolvedDevices,
    pub behaviors: ResolvedBehaviors,
    /// The settings as saved; empty for every one at its default.
    pub settings: Vec<SettingsEntry>,
    pub description: IoDescription,
    pub plant: PlantDescription,
    pub actuals: Actuals,
}

impl Bench {
    pub fn new(
        bus: ResolvedBus,
        devices: ResolvedDevices,
        behaviors: ResolvedBehaviors,
        settings: Vec<SettingsEntry>,
    ) -> Self {
        let plant = SimBackend::new(&bus, true).describe(&bus);
        Self {
            description: describe_tool(&bus, &devices, &behaviors),
            actuals: Actuals::new(&bus, &devices, &plant),
            plant,
            bus,
            devices,
            behaviors,
            settings,
        }
    }

    /// `chamber.pump_down`, with `recipe` if it takes one.
    pub fn start(&self, name: &str, recipe: Option<CheckedRecipe>) -> Result<Start, TrialError> {
        let unknown = || TrialError::NoBehavior(name.to_owned());
        let (owner, behavior) = name.split_once('.').ok_or_else(unknown)?;
        let mut owners = self.behaviors.owners.iter();
        let place = owners.position(|o| o.name == owner).ok_or_else(unknown)?;
        let owner = &self.behaviors.owners[place];
        let id = owner.behavior(behavior).ok_or_else(unknown)?;
        let def = &owner.behaviors[usize::from(id.0)];
        if recipe.is_none() && (def.recipe.is_some() || def.passes.is_some()) {
            return Err(TrialError::NeedsRecipe(name.to_owned()));
        }
        Ok(Start {
            owner: place,
            behavior: id,
            recipe,
        })
    }

    /// `chamber.pump_down`.
    pub fn name(&self, start: &Start) -> String {
        let owner = self.owner(start);
        let behavior = &owner.behaviors[usize::from(start.behavior.0)];
        format!("{}.{}", owner.name, behavior.name)
    }

    pub(crate) fn owner(&self, start: &Start) -> &OwnerBehaviors {
        &self.behaviors.owners[start.owner]
    }

    pub fn cycles(&self, ms: u64) -> u64 {
        ms.div_ceil(u64::from(self.bus.cycle_ms.max(1)))
    }

    pub fn seconds(&self, cycles: u64) -> f64 {
        cycles as f64 * f64::from(self.bus.cycle_ms) / 1000.0
    }

    /// The tool as it starts, every system in Behavior.
    pub fn rig(&self) -> Result<Rig, TrialError> {
        let sim = SimBackend::new(&self.bus, true);
        let rate = 1000.0 / f64::from(self.bus.cycle_ms.max(1));
        let (bus, devices) = (&self.bus, &self.devices);
        let mut task = CyclicTask::with_behaviors(sim, bus, devices, &self.behaviors, rate);
        let mut load = Load {
            version: 0,
            entries: Vec::new(),
            states: Vec::new(),
            recipes: Vec::new(),
            settings: self.settings.clone(),
            result: None,
        };
        task.load(&mut load);
        let feed = rings(&mut task, &self.description);
        let mut rig = Rig {
            task,
            feed,
            snapshot: Snapshot::for_description(&self.description),
            plant: self.plant.snapshot(),
            events: Vec::new(),
            rows: Vec::new(),
            outcomes: Vec::new(),
            key: 0,
        };
        for _ in 0..self.cycles(SETTLE_MS.into()) {
            rig.step(None);
        }
        for owner in &self.behaviors.owners {
            if let Owner::System(system) = owner.owner {
                let mode = Mode::Behavior;
                rig.step(Some(Command::System { system, mode }));
            }
        }
        Ok(rig)
    }

    /// The tool as `case.from` leaves it.
    pub fn ready(&self, case: &Case) -> Result<Rig, TrialError> {
        let mut rig = self.rig()?;
        for start in &case.from {
            rig.start(self, start)?;
            while rig.status(start).run.is_active() {
                rig.step(None);
            }
            let how = rig.status(start).run;
            if how != RunStatus::Succeeded {
                let behavior = self.name(start);
                return Err(TrialError::NoReference { behavior, how });
            }
        }
        Ok(rig)
    }
}

/// Rings of its own for `task`.
fn rings(task: &mut CyclicTask<SimBackend>, description: &IoDescription) -> Feed {
    let (mut client, mut core) = local::link(description.clone(), 1);
    if let Some(events) = core.take_events() {
        task.set_events(events);
    }
    if let Some(rows) = core.take_rows() {
        task.set_rows(rows);
    }
    // Just made, so it has its feed.
    #[allow(clippy::expect_used)]
    client.take_feed().expect("a new link has its feed")
}

/// A task on the simulator with what its last cycle left. Nothing paces it.
pub struct Rig {
    task: CyclicTask<SimBackend>,
    feed: Feed,
    pub snapshot: Snapshot,
    pub plant: PlantSnapshot,
    /// Those of the last cycle.
    pub events: Vec<BehaviorEvent>,
    pub rows: Vec<Row>,
    outcomes: Vec<Outcome>,
    /// The last recipe's.
    key: u32,
}

impl Rig {
    /// One that goes on from where this one is.
    pub fn copy(&self, bench: &Bench) -> Self {
        let mut task = self.task.copy();
        Self {
            feed: rings(&mut task, &bench.description),
            task,
            snapshot: self.snapshot.clone(),
            plant: self.plant.clone(),
            events: self.events.clone(),
            rows: self.rows.clone(),
            outcomes: Vec::new(),
            key: self.key,
        }
    }

    /// One cycle, with `command` if there is one.
    pub fn step(&mut self, command: Option<Command>) {
        let requests = command.map(|c| Request::new(1, c));
        let timing = CycleStats::default();
        self.outcomes.clear();
        self.task
            .step(requests, timing, &mut self.snapshot, &mut self.outcomes);
        self.task.backend().plant(&mut self.plant);
        self.events.clear();
        self.events.extend(self.feed.events());
        self.rows.clear();
        self.rows.extend(self.feed.rows());
    }

    /// The number of the cycle that the next step runs.
    pub fn next_cycle(&self) -> u64 {
        self.task.next_cycle()
    }

    /// The task alone, and the snapshot of its last cycle.
    pub(crate) fn into_task(self) -> (CyclicTask<SimBackend>, Snapshot) {
        (self.task, self.snapshot)
    }

    /// Set `fault`, from the next cycle on.
    pub fn fault(&mut self, fault: Fault) -> Result<(), FaultError> {
        self.task.backend_mut().set_fault(fault)
    }

    /// Hand `start` to the task and step the cycle that starts it.
    pub fn start(&mut self, bench: &Bench, start: &Start) -> Result<(), TrialError> {
        let command = self.start_command(bench, start)?;
        self.step(Some(command));
        match self.outcomes.first().map(|o| o.result) {
            Some(CommandResult::Applied) => Ok(()),
            other => Err(TrialError::NotStarted {
                behavior: bench.name(start),
                why: match other {
                    Some(CommandResult::Rejected(why)) => Some(why),
                    _ => None,
                },
            }),
        }
    }

    /// The command that starts it, its recipe loaded.
    pub(crate) fn start_command(
        &mut self,
        bench: &Bench,
        start: &Start,
    ) -> Result<Command, TrialError> {
        let recipe = match &start.recipe {
            None => None,
            Some(recipe) => {
                self.key += 1;
                let key = RecipeKey(self.key);
                let needs = || TrialError::NeedsRecipe(bench.name(start));
                let mut load = Load {
                    version: 0,
                    entries: Vec::new(),
                    states: Vec::new(),
                    recipes: vec![RecipeEntry {
                        system: recipe.system,
                        table: Some(recipe.table(key).ok_or_else(needs)?),
                    }],
                    settings: Vec::new(),
                    result: None,
                };
                self.task.load(&mut load);
                if let Some(Err(why)) = load.result {
                    return Err(TrialError::NotStarted {
                        behavior: bench.name(start),
                        why: Some(why),
                    });
                }
                Some(key)
            }
        };
        Ok(Command::Behavior {
            owner: bench.owner(start).owner,
            behavior: start.behavior,
            action: BehaviorAction::Start,
            recipe,
        })
    }

    pub fn status(&self, start: &Start) -> &OwnerStatus {
        &self.snapshot.owners[start.owner]
    }

    /// An Abort of whatever is held, as from an operator who gives up: of the
    /// system behavior itself, also when the tool started it.
    pub(crate) fn abort_held(&self, bench: &Bench) -> Option<Command> {
        let owners = bench.behaviors.owners.iter().zip(&self.snapshot.owners);
        let mut held = owners.filter(|(_, status)| status.run == RunStatus::Held);
        held.find_map(|(owner, status)| {
            Some(Command::Behavior {
                owner: owner.owner,
                behavior: status.behavior?,
                action: BehaviorAction::Abort,
                recipe: None,
            })
        })
    }
}
