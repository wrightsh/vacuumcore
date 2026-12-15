//! The test bench of the system tests: two valves that open the cycle
//! after they are told to, and an input, as a few variables.

#![allow(dead_code)]

use vc_api::behavior::{Condition, Leaf, MAX_COMMANDS, NodeCommand, OwnerStatus, Tree};
use vc_api::{ConditionState, DeviceCommand, DeviceId, DeviceStatus, RejectReason, SignalId};
use vc_bt::Spec;
use vc_device::{BusDuration, BusTime, ValveState};
use vc_system::{Behavior, Devices, System, Taken};

/// Two valves that open the cycle after they are told to, unless a test
/// says otherwise.
#[derive(Default)]
pub struct Bench {
    pub open: [bool; 2],
    pub fault: [bool; 2],
    /// What each takes this cycle.
    pub pending: [Option<DeviceCommand>; 2],
    pub taken: [Option<Taken>; 2],
    /// Refuse the next command to valve 1 with this.
    pub refuse: Option<RejectReason>,
    pub input: Option<bool>,
    /// Each valve's tripped bits (Goal 8).
    pub tripped: [u16; 2],
    /// Each valve's trips whose conditions are lost (Goal 11).
    pub lost: [u16; 2],
    /// Reset commands each valve has taken.
    pub resets: [u32; 2],
}

impl Bench {
    /// The device loop: every valve takes its command.
    pub fn step(&mut self) {
        for n in 0..2 {
            let Some(command) = self.pending[n].take() else {
                continue;
            };
            if n == 1
                && let Some(reason) = self.refuse.take()
            {
                self.taken[n] = Some(Taken::Rejected {
                    reason,
                    interlock: Some(0),
                });
                continue;
            }
            if command == DeviceCommand::Reset {
                self.fault[n] = false;
                self.resets[n] += 1;
            } else {
                self.open[n] = command == DeviceCommand::Open;
            }
            self.taken[n] = Some(Taken::Applied);
        }
    }
}

impl Devices for Bench {
    fn status(&self, device: DeviceId) -> Option<DeviceStatus> {
        let n = device.index();
        let mut status = match DeviceStatus::initial(vc_api::DeviceKind::Valve) {
            DeviceStatus::Valve(v) => v,
            _ => return None,
        };
        let fault = *self.fault.get(n)?;
        status.fault = fault.then_some(vc_device::ValveFault::PositionLost);
        status.state = match (fault, self.open[n]) {
            (true, _) => ValveState::Fault,
            (false, true) => ValveState::Open,
            (false, false) => ValveState::Closed,
        };
        Some(DeviceStatus::Valve(status))
    }

    fn input(&self, _: SignalId) -> Option<bool> {
        self.input
    }

    fn command(&mut self, device: DeviceId, command: DeviceCommand) -> Result<(), RejectReason> {
        let slot = self
            .pending
            .get_mut(device.index())
            .ok_or(RejectReason::UnknownTarget)?;
        if slot.is_some() {
            return Err(RejectReason::AlreadyPending);
        }
        *slot = Some(command);
        self.taken[device.index()] = None;
        Ok(())
    }

    fn taken(&self, device: DeviceId) -> Option<Taken> {
        self.taken.get(device.index()).copied().flatten()
    }

    fn tripped(&self, device: DeviceId) -> u16 {
        self.tripped.get(device.index()).copied().unwrap_or(0)
    }

    fn trip_lost(&self, device: DeviceId) -> u16 {
        self.lost.get(device.index()).copied().unwrap_or(0)
    }
}

pub fn open(devices: &[u16], timeout_ms: Option<u64>) -> Spec<Leaf, Condition> {
    let mut commands = [None; MAX_COMMANDS];
    for (slot, device) in commands.iter_mut().zip(devices) {
        *slot = Some(NodeCommand {
            device: DeviceId(*device),
            command: DeviceCommand::Open,
            param: None,
            setting: None,
            until: Some(ConditionState::Open),
        });
    }
    Spec::Leaf(Leaf::Command {
        commands,
        timeout: timeout_ms.map(|ms| BusDuration::from_millis(ms).into()),
    })
}

pub fn behavior(spec: Spec<Leaf, Condition>, ignore_device_faults: bool) -> Behavior {
    Behavior {
        tree: Tree::build(spec).expect("the tree builds"),
        ignore_device_faults,
        interruptible: true,
        recipe: None,
        passes: None,
        log: None,
    }
}

pub fn ms(n: u64) -> BusTime {
    BusTime(BusDuration::from_millis(n).as_nanos())
}

/// One cycle at `t` ms: the system ticks, then the devices step.
pub fn cycle(system: &mut System, bench: &mut Bench, t: u64) -> OwnerStatus {
    system.tick(ms(t), bench);
    bench.step();
    let mut status = OwnerStatus::default();
    system.fill(&mut status);
    status
}
