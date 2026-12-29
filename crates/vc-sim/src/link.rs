//! The way into and out of a running simulator (Goal 18, D191): commands go
//! in on a bounded wait-free ring, and the plant as it is comes out through a
//! triple buffer. Nothing in control is given either.

use thiserror::Error;
use vc_config::ResolvedBus;

use crate::fault::{Fault, FaultError, FaultKind, FaultRow, Target};
use crate::sim::{PlantDescription, PlantSnapshot, SimBackend};

/// How many commands can wait for the next cycle.
pub const COMMAND_CAPACITY: usize = 64;

/// What a [`SimHandle`] can ask of the simulator. A forced input is the
/// fault [`FaultKind::Force`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SimCommand {
    Set(Fault),
    Clear(Target, FaultKind),
    ClearAll,
    /// Turn an instrument off and on, by its place in
    /// [`ResolvedBus::instruments`]: what it holds in RAM is gone.
    PowerCycle(usize),
}

/// Why a command was not sent.
#[derive(Clone, Copy, Debug, PartialEq, Error)]
pub enum SimError {
    #[error(transparent)]
    Fault(#[from] FaultError),
    #[error("there is no such instrument")]
    NoInstrument,
    /// More came than the simulator has taken yet. Nothing waits for it.
    #[error("{COMMAND_CAPACITY} commands are waiting for the simulator already")]
    Full,
}

/// What `target` takes, and the raw values its input can carry.
#[derive(Debug)]
struct Takes {
    target: Target,
    row: &'static FaultRow,
    raw: (i32, i32),
}

/// The other end of a simulator that runs in the cyclic task. It can be on
/// any thread; the simulator goes on when it is dropped.
#[derive(Debug)]
pub struct SimHandle {
    description: PlantDescription,
    takes: Box<[Takes]>,
    instruments: usize,
    commands: rtrb::Producer<SimCommand>,
    plant: triple_buffer::Output<PlantSnapshot>,
}

/// The simulator's end.
#[derive(Debug)]
pub(crate) struct SimEnd {
    pub(crate) commands: rtrb::Consumer<SimCommand>,
    pub(crate) plant: triple_buffer::Input<PlantSnapshot>,
}

/// A simulator of `bus` as [`SimBackend::new`] makes it, and its handle.
/// Everything is allocated here.
pub fn link(bus: &ResolvedBus, loopback: bool) -> (SimHandle, SimBackend) {
    let mut sim = SimBackend::new(bus, loopback);
    // Nothing is known of the plant until the first cycle.
    let handle = attach(&mut sim, bus, |_, _| ());
    (handle, sim)
}

/// A handle for `sim`, a simulator of `bus` that may have run already: for a
/// trial that a person goes on with (Goal 23, D226). One it had is cut off.
/// The handle has the plant as it is now. Everything is allocated here.
pub fn link_to(sim: &mut SimBackend, bus: &ResolvedBus) -> SimHandle {
    attach(sim, bus, SimBackend::plant)
}

/// A handle whose first plant is what `fill` writes into an empty one.
fn attach(
    sim: &mut SimBackend,
    bus: &ResolvedBus,
    fill: impl FnOnce(&SimBackend, &mut PlantSnapshot),
) -> SimHandle {
    let description = sim.describe(bus);
    let signals = bus.signals.iter().enumerate();
    let instruments = bus.instruments().count();
    let targets = signals
        .map(|(n, s)| (Target::Signal(n), s.raw_type.range()))
        .chain((0..instruments).map(|n| (Target::Instrument(n), (0, 0))))
        .chain([(Target::Bus, (0, 0)), (Target::Plant, (0, 0))]);
    let takes = targets
        .flat_map(|(target, raw)| {
            let rows = sim.faults_of(target);
            rows.map(move |row| Takes { target, row, raw })
        })
        .collect();
    let (sender, commands) = rtrb::RingBuffer::new(COMMAND_CAPACITY);
    let mut now = description.snapshot();
    fill(sim, &mut now);
    let (plant, latest) = triple_buffer::triple_buffer(&now);
    sim.attach(SimEnd { commands, plant });
    SimHandle {
        description,
        takes,
        instruments,
        commands: sender,
        plant: latest,
    }
}

impl SimHandle {
    /// What is modelled, and where each true value is in a snapshot.
    pub fn description(&self) -> &PlantDescription {
        &self.description
    }

    /// Every fault that can be set, with what it is set on and the raw values
    /// that one's input can carry.
    pub fn faults(&self) -> impl Iterator<Item = (Target, &'static FaultRow, (i32, i32))> + '_ {
        self.takes.iter().map(|t| (t.target, t.row, t.raw))
    }

    /// Ask for `command` from the next cycle on. It is checked here against
    /// the table, so only one thing can still go wrong in the simulator: a
    /// fault for which no slot is free, which
    /// [`PlantSnapshot::refused`] counts. Never waits.
    pub fn send(&mut self, command: SimCommand) -> Result<(), SimError> {
        match command {
            SimCommand::Set(fault) => {
                let takes = self.takes(fault.target, fault.kind)?;
                takes.row.check(fault.value, takes.raw)?;
            }
            SimCommand::Clear(target, kind) => {
                self.takes(target, kind)?;
            }
            SimCommand::PowerCycle(n) if n >= self.instruments => {
                return Err(SimError::NoInstrument);
            }
            SimCommand::PowerCycle(_) | SimCommand::ClearAll => {}
        }
        let sent = self.commands.push(command);
        sent.map_err(|rtrb::PushError::Full(_)| SimError::Full)
    }

    /// The plant as it was after the latest cycle.
    pub fn plant(&mut self) -> &PlantSnapshot {
        self.plant.read()
    }

    fn takes(&self, target: Target, kind: FaultKind) -> Result<&Takes, FaultError> {
        let mut all = self.takes.iter();
        all.find(|t| t.target == target && t.row.kind == kind)
            .ok_or(FaultError::NotHere(kind))
    }
}

#[cfg(test)]
mod tests {
    use vc_config::{Catalogue, DEMO_BUS, resolve};
    use vc_io::IoBackend;

    use super::*;
    use crate::{MAX_FAULTS, PartKind};

    fn bus(text: &str) -> ResolvedBus {
        resolve("bus.toml", text, &Catalogue::builtin().unwrap()).unwrap()
    }

    fn cycle(sim: &mut SimBackend) {
        sim.receive();
        sim.send();
    }

    #[test]
    fn a_fault_sent_is_in_force_the_next_cycle_and_in_the_snapshot() {
        let bus = bus(DEMO_BUS);
        let (mut handle, mut sim) = link(&bus, true);
        assert_eq!(handle.plant().faults, [None; MAX_FAULTS]);
        cycle(&mut sim);
        cycle(&mut sim);
        assert_eq!(handle.plant().cycle, 1);
        let gauge = bus.signal("ai.ch1.value").unwrap();
        let leak = Fault::on(gauge, FaultKind::Leak, Some(500.0));
        handle.send(SimCommand::Set(leak)).unwrap();
        // Not before the cycle takes it.
        let place = handle
            .description()
            .value(PartKind::Chamber, "ai.ch1.value", "pressure");
        let before = handle.plant().values[place.unwrap()];
        assert_eq!(handle.plant().faults.iter().flatten().count(), 0);
        cycle(&mut sim);
        let now = handle.plant();
        let in_force: Vec<_> = now.faults.iter().flatten().collect();
        assert_eq!((in_force[0].fault, in_force[0].since), (leak, 2));
        // 500 Torr·l/s for 10 ms into 20 l.
        let risen = now.values[place.unwrap()] - before;
        assert!((risen - 0.25).abs() < 0.01, "{risen}");

        let clear = SimCommand::Clear(Target::Signal(gauge), FaultKind::Leak);
        handle.send(clear).unwrap();
        cycle(&mut sim);
        assert_eq!(handle.plant().faults, [None; MAX_FAULTS]);
    }

    /// The handle knows what the simulator would say, for every fault.
    #[test]
    fn the_handle_refuses_what_the_simulator_would() {
        let heater = include_str!("../../../tools/bench/heater/bus.toml");
        for text in [DEMO_BUS, heater] {
            let bus = bus(text);
            let (mut handle, mut sim) = link(&bus, true);
            let instruments = (0..=bus.instruments().count()).map(Target::Instrument);
            let signals = (0..=bus.signals.len()).map(Target::Signal);
            let targets = signals
                .chain(instruments)
                .chain([Target::Bus, Target::Plant]);
            for target in targets {
                for kind in crate::FAULTS.iter().map(|row| row.kind) {
                    for value in [None, Some(1.0), Some(0.5), Some(-1.0), Some(1e9)] {
                        let fault = Fault {
                            target,
                            kind,
                            value,
                        };
                        let sent = handle.send(SimCommand::Set(fault));
                        let set = sim.set_fault(fault).map_err(SimError::Fault);
                        assert_eq!(sent, set, "{fault:?}");
                    }
                    cycle(&mut sim);
                    sim.clear_faults();
                }
            }
        }
        let (mut handle, _sim) = link(&bus(DEMO_BUS), true);
        let sent = handle.send(SimCommand::PowerCycle(0));
        assert_eq!(sent, Err(SimError::NoInstrument));
    }

    #[test]
    fn a_full_ring_refuses_and_every_command_taken_acts_in_one_cycle() {
        let bus = bus(DEMO_BUS);
        let (mut handle, mut sim) = link(&bus, true);
        let input = bus.signal("ai.ch1.value").unwrap();
        for raw in 0..COMMAND_CAPACITY {
            let force = Fault::on(input, FaultKind::Force, Some(raw as f64));
            handle.send(SimCommand::Set(force)).unwrap();
        }
        assert_eq!(handle.send(SimCommand::ClearAll), Err(SimError::Full));
        cycle(&mut sim);
        let mut image = vec![0; bus.signals.len()];
        sim.read_inputs(&mut image);
        assert_eq!(image[input], COMMAND_CAPACITY as i32 - 1);
        handle.send(SimCommand::ClearAll).unwrap();
        cycle(&mut sim);
        assert_eq!(handle.plant().faults, [None; MAX_FAULTS]);
        sim.read_inputs(&mut image);
        assert!(image[input] > 1000, "the gauge again: {}", image[input]);
    }

    #[test]
    fn a_fault_with_no_slot_is_counted() {
        let bus = bus(DEMO_BUS);
        let (mut handle, mut sim) = link(&bus, true);
        let mut sent = 0;
        for signal in 0..bus.signals.len() {
            let force = Fault::on(signal, FaultKind::Force, Some(0.0));
            if sent <= MAX_FAULTS && handle.send(SimCommand::Set(force)).is_ok() {
                sent += 1;
            }
        }
        assert_eq!(sent, MAX_FAULTS + 1);
        cycle(&mut sim);
        let now = handle.plant();
        assert_eq!(
            (now.faults.iter().flatten().count(), now.refused),
            (MAX_FAULTS, 1)
        );
    }

    #[test]
    fn the_simulator_goes_on_without_its_handle() {
        let (handle, mut sim) = link(&bus(DEMO_BUS), true);
        drop(handle);
        (0..10).for_each(|_| cycle(&mut sim));
        assert!(sim.bus_state().is_operational());
        // The handle can be on another thread.
        fn sends<T: Send>() {}
        sends::<SimHandle>();
        sends::<SimBackend>();
    }
}
