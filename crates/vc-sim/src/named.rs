//! Faults by name, as a bus file and a command line give them (Goal 18,
//! D188): found in what the simulator has, or refused with what there is.

use thiserror::Error;
use vc_config::{ResolvedBus, SimFault};

use crate::fault::{Fault, FaultError, FaultKind, Target};
use crate::sim::{SimBackend, TimedFault};

/// Why a named fault cannot be set.
#[derive(Clone, Debug, PartialEq, Error)]
pub enum NamedFaultError {
    #[error(
        "`{target}` is nothing the simulator models of this tool; there is {known}, and `force` for any input"
    )]
    NoTarget { target: String, known: String },
    #[error("`{target}` has no fault `{fault}`; it has {known}")]
    NoFault {
        target: String,
        fault: String,
        known: String,
    },
    #[error("`{target}`: {why}")]
    Refused { target: String, why: FaultError },
}

impl SimBackend {
    /// Set `faults`, in order: those of no time now, and the others in the
    /// cycle whose bus time reaches theirs. Call it once, before the first
    /// cycle: it allocates. What is set later is returned, as it is in no
    /// snapshot until then.
    pub fn set_named(
        &mut self,
        bus: &ResolvedBus,
        faults: &[SimFault],
    ) -> Result<Vec<TimedFault>, NamedFaultError> {
        let mut timed = Vec::new();
        for named in faults {
            let fault = self.find(bus, named)?;
            let refused = |why| NamedFaultError::Refused {
                target: named.target.clone(),
                why,
            };
            if named.after_s > 0.0 {
                self.check_fault(fault).map_err(refused)?;
                let after_ms = (named.after_s * 1000.0).round() as u64;
                timed.push(TimedFault { after_ms, fault });
            } else {
                self.set_fault(fault).map_err(refused)?;
            }
        }
        self.set_timed(timed.clone());
        Ok(timed)
    }

    /// The fault that `named` means. A name can be two targets, such as an
    /// instrument called `bus`; the one that has the fault is meant.
    fn find(&self, bus: &ResolvedBus, named: &SimFault) -> Result<Fault, NamedFaultError> {
        let name = named.target.as_str();
        let targets: Vec<Target> = [("bus", Target::Bus), ("plant", Target::Plant)]
            .into_iter()
            .filter(|(word, _)| *word == name)
            .map(|(_, target)| target)
            .chain(bus.signal(name).map(Target::Signal))
            .chain(
                bus.instruments()
                    .position(|i| i.name == name)
                    .map(Target::Instrument),
            )
            .filter(|target| self.faults_of(*target).next().is_some())
            .collect();
        if targets.is_empty() {
            let plant = self.describe(bus);
            let mut known = Vec::new();
            let whole = plant.whole.iter().map(|(target, _)| match target {
                Target::Bus => "bus",
                _ => "plant",
            });
            for name in plant.parts.iter().map(|p| p.name.as_str()).chain(whole) {
                if !known.contains(&name) {
                    known.push(name);
                }
            }
            return Err(NamedFaultError::NoTarget {
                target: name.to_owned(),
                known: known.join(", "),
            });
        }
        let kind = FaultKind::named(&named.fault);
        let has = |target: &Target| self.faults_of(*target).any(|row| Some(row.kind) == kind);
        match (targets.iter().copied().find(has), kind) {
            (Some(target), Some(kind)) => Ok(Fault {
                target,
                kind,
                value: named.value,
            }),
            _ => {
                let rows = targets.iter().flat_map(|t| self.faults_of(*t));
                let known: Vec<&str> = rows.map(|row| row.kind.name()).collect();
                Err(NamedFaultError::NoFault {
                    target: name.to_owned(),
                    fault: named.fault.clone(),
                    known: known.join(", "),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use vc_config::{Catalogue, DEMO_BUS, resolve};
    use vc_io::IoBackend;

    use super::*;

    fn demo() -> (ResolvedBus, SimBackend) {
        let bus = resolve("bus.toml", DEMO_BUS, &Catalogue::builtin().unwrap()).unwrap();
        let sim = SimBackend::new(&bus, true);
        (bus, sim)
    }

    fn named(texts: &[&str]) -> Vec<SimFault> {
        let parse = |t: &&str| SimFault::parse(t).unwrap();
        texts.iter().map(parse).collect()
    }

    /// Each fault in force, by kind, and since when, after `cycles`.
    fn in_force(sim: &SimBackend, bus: &ResolvedBus) -> Vec<(FaultKind, u64)> {
        let mut now = sim.describe(bus).snapshot();
        sim.plant(&mut now);
        let all = now.faults.iter().flatten();
        all.map(|f| (f.fault.kind, f.since)).collect()
    }

    #[test]
    fn a_fault_with_a_time_is_set_in_the_cycle_that_reaches_it() {
        let (bus, mut sim) = demo();
        let faults = named(&[
            "plant:air_lost@0.105",
            "do.ch1:stuck",
            "ai.ch1.value:leak=5@0.05",
            "ai.ch1.value:dead@0.05",
        ]);
        sim.set_named(&bus, &faults).unwrap();
        let mut seen = Vec::new();
        for _ in 0..12 {
            sim.receive();
            sim.send();
            seen.push(in_force(&sim, &bus));
        }
        // Cycle n is at n times 10 ms; 105 ms is reached at 110.
        let at_start = vec![(FaultKind::Stuck, 0)];
        assert!(seen[..5].iter().all(|s| *s == at_start), "{seen:?}");
        let then = [&at_start[..], &[(FaultKind::Leak, 5), (FaultKind::Dead, 5)]].concat();
        assert!(seen[5..11].iter().all(|s| *s == then), "{seen:?}");
        assert_eq!(seen[11], [&then[..], &[(FaultKind::AirLost, 11)]].concat());
    }

    #[test]
    fn a_name_that_is_not_there_is_refused_with_what_there_is() {
        let (bus, mut sim) = demo();
        let mut why = |text: &str| {
            let refused = sim.set_named(&bus, &named(&[text]));
            refused.unwrap_err().to_string()
        };
        let no_target = why("v_rough:stuck");
        for name in [
            "`v_rough` is nothing",
            "ai.ch1.value, ",
            "do.ch1, ",
            "bus, plant, and",
        ] {
            assert!(no_target.contains(name), "{no_target}");
        }
        assert_eq!(
            why("do.ch4:slow=2"),
            "`do.ch4` has no fault `slow`; it has stuck, leaks_by"
        );
        assert_eq!(
            why("bus:asleep"),
            "`bus` has no fault `asleep`; it has lost"
        );
        // Also when it is for later.
        assert_eq!(
            why("ai.ch1.value:leak=-1@30"),
            "`ai.ch1.value`: `leak` must be 0 to 1000 Torr·l/s"
        );
        assert_eq!(
            why("ai.ch1.value:leak@30"),
            "`ai.ch1.value`: `leak` needs a value"
        );
        // An output that nothing follows takes none.
        assert!(why("do.ch8:stuck").contains("is nothing the simulator models"));
    }
}
