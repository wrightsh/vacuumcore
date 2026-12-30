//! A trial that a person goes on with (step 23.9, D226): the tool as the trial
//! has it just before its fault, for an application to start from.

use vc_api::{Command, Snapshot};
use vc_rt::CyclicTask;
use vc_sim::{SimBackend, TimedFault};

use crate::authored::Plan;
use crate::judge::Judge;

/// The task stands one cycle before the first fault. Its next cycle is the one
/// the fault is in force in.
pub struct Replay {
    /// `chamber.pump_down / chamber.v_rough:stuck @ n4+50%`.
    pub cell: String,
    pub task: CyclicTask<SimBackend>,
    /// Of the last cycle that ran.
    pub now: Snapshot,
    /// The trial's faults, by bus time. The simulator has them already.
    pub faults: Vec<TimedFault>,
    /// The start of the behavior, by the number of its cycle, where that is
    /// still to come. Its recipe is with the task.
    pub commands: Vec<(u64, Command)>,
    /// The bus time of the behavior's start, in seconds: what the times in
    /// `text` are from.
    pub starts_s: f64,
    /// The cell as the document has it, with its timeline.
    pub text: String,
}

impl Judge<'_> {
    /// The trial that `id` names, run up to its first fault. `id`, `tool`, and
    /// `threads` are as [`by_id`](Self::by_id) has them.
    pub fn replay(
        &self,
        plan: &Plan,
        id: &str,
        tool: &str,
        threads: usize,
    ) -> Result<Replay, String> {
        let found = self.find(plan, id, threads)?;
        let text = self.found_text(&found, tool)?;
        let point = &found.tried.reference.points[found.point];
        let mut rig = found.tried.copy_at(self.bench, found.point);
        let next = rig.next_cycle();
        // The number of a cycle that is given from the behavior's start. None
        // of these is before the point's.
        let cycle = |from_start: i64| next + (from_start - point.cycle).unsigned_abs();
        let cycle_ms = u64::from(self.bench.bus.cycle_ms);
        let faults = found.faults.iter().map(|(at, fault, _)| TimedFault {
            after_ms: cycle(*at) * cycle_ms,
            fault: *fault,
        });
        let faults: Vec<_> = faults.collect();
        let mut commands = Vec::new();
        if point.cycle <= 0 {
            let start = rig.start_command(self.bench, &found.tried.case.run);
            commands.push((cycle(0), start.map_err(|e| e.to_string())?));
        }
        // No run is as long as an i64 of cycles.
        let starts = i64::try_from(next).unwrap_or(i64::MAX) - point.cycle;
        let (mut task, now) = rig.into_task();
        let sim = task.backend_mut();
        sim.set_later(faults.clone()).map_err(|e| e.to_string())?;
        Ok(Replay {
            cell: found.id,
            task,
            now,
            faults,
            commands,
            starts_s: starts as f64 * self.bench.seconds(1),
            text,
        })
    }
}
