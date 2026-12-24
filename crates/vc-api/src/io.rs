use crate::behavior::{
    BehaviorAction, BehaviorId, Mode, Owner, OwnerDescription, OwnerStatus, RecipeKey,
};
use crate::{
    BusState, CycleStats, DeviceCommand, DeviceDescription, DeviceId, DeviceStatus, OutputMode,
    SlaveState, SystemDescription, interlock::InterlockStatus,
};
use vc_device::BusTime;
use vc_serial::{Counters as PortCounters, InstrumentStatus};

/// A signal on the bus: an index into [`IoDescription::signals`] and into
/// the per-signal slices of a [`Snapshot`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SignalId(pub u16);

impl SignalId {
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// Direction of a signal, seen from VacuumCore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalKind {
    /// On or off.
    Digital,
    /// A number in engineering units.
    Analog,
}

/// What a client needs to know about one signal to show and command it.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalDescription {
    /// `<slave name>.<signal name>`, unique on the bus.
    pub name: String,
    /// Index into [`IoDescription::slaves`].
    pub slave: usize,
    pub direction: Direction,
    pub kind: SignalKind,
    /// Engineering unit of an analog signal; empty when it has none.
    pub unit: String,
    /// Lowest and highest engineering value an analog output can be set
    /// to; a command outside it is clamped. `None` for every other signal.
    pub range: Option<(f32, f32)>,
    /// Fastest toggle a digital output accepts; faster requests are
    /// slowed to it.
    pub max_toggle_hz: Option<f32>,
    /// Status bits that mark this input invalid while set.
    pub fault: Vec<SignalId>,
    /// The device that owns this signal. Only the device writes an owned
    /// output; a client shows it read-only.
    pub owner: Option<DeviceId>,
    /// Part of a serial port's handshake (Goal 17): only the port writes
    /// it, and a client shows it read-only.
    pub port: bool,
}

/// A terminal that carries a serial line (Goal 17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortDescription {
    /// Index into [`IoDescription::slaves`].
    pub slave: usize,
}

/// An instrument on a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentDescription {
    pub name: String,
    /// Its type in the catalogue, e.g. `E5CC`.
    pub instrument_type: String,
    /// Index into [`IoDescription::ports`].
    pub port: usize,
    /// Its address on the line.
    pub address: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaveDescription {
    /// Ring position, counting from 0 at the master.
    pub position: u16,
    pub name: String,
    /// Terminal type, e.g. `EL3062`.
    pub terminal: String,
}

/// The bus as configured. It does not change while the cyclic task runs,
/// so it crosses to the client once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IoDescription {
    pub slaves: Vec<SlaveDescription>,
    pub signals: Vec<SignalDescription>,
    pub ports: Vec<PortDescription>,
    /// Port by port.
    pub instruments: Vec<InstrumentDescription>,
    pub devices: Vec<DeviceDescription>,
    pub systems: Vec<SystemDescription>,
    /// Who can have behaviors (Goal 7): the tool, then each declared
    /// system. Empty when the task was built without behaviors.
    pub owners: Vec<OwnerDescription>,
}

impl IoDescription {
    /// What `owner` can run, and where it is in [`Snapshot::owners`].
    pub fn owner(&self, owner: Owner) -> Option<(usize, &OwnerDescription)> {
        self.owners
            .iter()
            .enumerate()
            .find(|(_, o)| o.owner == owner)
    }

    /// The signal called `name`.
    pub fn signal(&self, name: &str) -> Option<SignalId> {
        let n = self.signals.iter().position(|s| s.name == name)?;
        u16::try_from(n).ok().map(SignalId)
    }
}

/// A request from a client to the cyclic task. A command that names an
/// unknown signal, an input, or a signal of the wrong kind is ignored and
/// counted in [`Snapshot::rejected_commands`], and so is any command that
/// sets an output while process data is not being exchanged
/// ([`BusState::wkc_ok`] false). [`Command::AllOff`] is always accepted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    /// Set the mode of a digital output. Entering toggle mode always
    /// starts a fresh phase, high first.
    SetDigital { signal: SignalId, mode: OutputMode },
    /// Set an analog output, in engineering units. Clamped to the signal's
    /// range; a value that is not a number is rejected.
    SetAnalog { signal: SignalId, value: f32 },
    /// Every output to its safe value. Every device is told to return, or
    /// has its output cleared if it is in `Fault`.
    AllOff,
    /// Command a device. Rejected and counted if the device does not exist,
    /// does not accept the command, has a command already waiting this
    /// cycle, or process data is not being exchanged.
    Device {
        device: DeviceId,
        command: DeviceCommand,
    },
    /// Set or clear a device's interlock override (Goal 6, D67). While it
    /// is set, the device's interlocks that can be overridden are not
    /// checked. Rejected if the device has none, or process data is not
    /// being exchanged. All off and a lost bus clear it. The device's
    /// state machine never sees it.
    Interlock {
        device: DeviceId,
        action: InterlockAction,
    },
    /// Switch a system between Manual and Behavior (Goal 7, D75).
    /// `system` is an index into [`IoDescription::systems`]. To Manual is
    /// always accepted and stops a running behavior; to Behavior is
    /// rejected while one of its devices has an interlock override on.
    System { system: u16, mode: Mode },
    /// Start a behavior of an owner, or stop the one it is running. Start
    /// is rejected if a system is in Manual or the owner is already
    /// running one. A behavior that needs a recipe starts only with
    /// `recipe`, the key of the table in its system's slot (Goal 9).
    Behavior {
        owner: Owner,
        behavior: BehaviorId,
        action: BehaviorAction,
        recipe: Option<RecipeKey>,
    },
}

/// What [`Command::Interlock`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterlockAction {
    Override,
    Release,
}

/// The state of the I/O at the end of one cycle, published every cycle.
/// Every slice has one element per signal, indexed by [`SignalId`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// Cycle number, counting from 0.
    pub cycle: u64,
    /// The bus time of this cycle (Goal 7): what a behavior's start and a
    /// node's are measured against.
    pub now: BusTime,
    /// Raw value: as read for inputs, as written for outputs. Digital
    /// signals are 0 or 1.
    pub raw: Box<[i32]>,
    /// The value in engineering units. Equal to `raw` for digital signals
    /// and for analog signals without a scale.
    pub eng: Box<[f32]>,
    /// False for an input whose value should not be trusted: process data
    /// was not exchanged this cycle, or the terminal flags the channel.
    /// Always true for outputs.
    pub valid: Box<[bool]>,
    /// The mode in effect for each digital output, after any toggle limit.
    /// `Manual { on: false }` for every other signal.
    pub modes: Box<[OutputMode]>,
    /// Commands ignored since the task started.
    pub rejected_commands: u64,
    /// Outcomes dropped because the outcome ring was full, since the task
    /// started. Their requests never get an outcome.
    pub outcomes_lost: u64,
    /// Times the bus stopped exchanging process data long enough for the
    /// task to switch every output to its safe value. Outputs stay at it
    /// until commanded again.
    pub bus_losses: u64,
    /// Behavior events dropped because their ring was full or an owner
    /// reported too many in one cycle, since the task started. The command
    /// log has a gap there.
    pub events_lost: u64,
    /// Process data rows dropped because their ring was full, since the
    /// task started (Goal 12, D135). The run file has a gap there.
    pub rows_lost: u64,
    pub bus: BusState,
    /// One status per device, indexed like [`IoDescription::devices`].
    pub devices: Box<[DeviceStatus]>,
    /// Which of each device's interlocks do not hold, indexed like
    /// `devices`. For the screens: the check before a command is made
    /// again in the cyclic task and is what decides.
    pub interlocks: Box<[InterlockStatus]>,
    /// One per owner, indexed like [`IoDescription::owners`].
    pub owners: Box<[OwnerStatus]>,
    /// One element per slave, indexed like [`IoDescription::slaves`].
    /// A backend may refresh these less often than every cycle.
    pub slaves: Box<[SlaveState]>,
    /// What has gone wrong on each serial port, indexed like
    /// [`IoDescription::ports`].
    pub ports: Box<[PortCounters]>,
    /// One per instrument, indexed like [`IoDescription::instruments`].
    pub instruments: Box<[InstrumentStatus]>,
    pub timing: CycleStats,
}

impl Snapshot {
    /// An all-zero snapshot for a bus with `signals` signals and `slaves`
    /// slaves. This is the only place the slices are allocated.
    pub fn new(signals: usize, slaves: usize) -> Self {
        Self {
            slaves: vec![SlaveState::default(); slaves].into(),
            raw: vec![0; signals].into(),
            eng: vec![0.0; signals].into(),
            valid: vec![false; signals].into(),
            modes: vec![OutputMode::default(); signals].into(),
            ..Self::default()
        }
    }

    /// A snapshot sized for everything in `description`, with each device
    /// at its initial status.
    pub fn for_description(description: &IoDescription) -> Self {
        let mut s = Self::new(description.signals.len(), description.slaves.len());
        s.devices = description
            .devices
            .iter()
            .map(|d| DeviceStatus::initial(d.kind))
            .collect();
        s.interlocks = vec![InterlockStatus::default(); description.devices.len()].into();
        s.owners = vec![OwnerStatus::default(); description.owners.len()].into();
        s.ports = vec![PortCounters::default(); description.ports.len()].into();
        s.instruments = vec![InstrumentStatus::default(); description.instruments.len()].into();
        s
    }

    /// The signal is a digital signal that is on.
    pub fn is_on(&self, signal: SignalId) -> bool {
        self.raw.get(signal.index()).is_some_and(|raw| *raw != 0)
    }
}
