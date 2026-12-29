//! What was seen of a run, and the class it gives (step 23.5, D223). Nothing
//! here runs anything, so each class is tested on lists made by hand.

use vc_api::behavior::{BehaviorId, StateId};

/// What the judge says of a trial. In order from the worst, so that the worst
/// of a cell's points is the least of them: every fail comes before a pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    /// The run did not end in the time allowed.
    Hang,
    /// Noticed, and a hazard held.
    Hazard,
    /// Noticed, with no hazard, and the behavior's rest does not hold.
    NotAtRest,
    /// Not noticed, and something is not as it is said to be.
    Silent,
    /// Noticed, with no hazard, and at rest.
    AtRest,
    /// Not noticed, and nothing is wrong.
    Masked,
}

impl Class {
    pub const ALL: [Class; 6] = [
        Class::Hang,
        Class::Hazard,
        Class::NotAtRest,
        Class::Silent,
        Class::AtRest,
        Class::Masked,
    ];

    pub fn passes(self) -> bool {
        matches!(self, Class::AtRest | Class::Masked)
    }

    pub fn name(self) -> &'static str {
        match self {
            Class::Hang => "Hang",
            Class::Hazard => "Detected, hazard",
            Class::NotAtRest => "Detected, not at rest",
            Class::Silent => "Silent",
            Class::AtRest => "Detected, at rest",
            Class::Masked => "Masked",
        }
    }

    /// For a table, and for the approved file.
    pub fn letter(self) -> char {
        match self {
            Class::Hang => 'X',
            Class::Hazard => 'H',
            Class::NotAtRest => 'R',
            Class::Silent => 'S',
            Class::AtRest => 'D',
            Class::Masked => 'M',
        }
    }

    pub fn of_letter(letter: char) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.letter() == letter)
    }

    /// Of a cell: that of its worst point.
    pub fn worst(points: impl IntoIterator<Item = Class>) -> Option<Class> {
        points.into_iter().min()
    }
}

/// Something that the tool itself shows is wrong.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// The task took no start.
    NotStarted,
    /// By its place in the device file.
    DeviceFault(usize),
    /// An interlock moved its device.
    Trip {
        device: usize,
        interlock: u8,
    },
    /// A behavior of the owner at `owner` did not go through.
    Run {
        owner: usize,
        behavior: BehaviorId,
        how: Stopped,
    },
    BusLost,
    InstrumentLost(usize),
    /// A result out of its limit, or with no value.
    Result {
        owner: usize,
        behavior: BehaviorId,
        name: String,
        step: Option<u8>,
        why: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    Failed,
    /// By the task, on a failure, a device's fault, or a trip.
    Aborted,
    Held,
    Halted,
}

impl Notice {
    /// The same thing, whatever a result's number is.
    pub(crate) fn is_as(&self, other: &Notice) -> bool {
        let of = |n: &Notice| match n {
            Notice::Result {
                owner,
                behavior,
                name,
                step,
                ..
            } => Some((*owner, *behavior, name.clone(), *step)),
            _ => None,
        };
        self == other || (of(self).is_some() && of(self) == of(other))
    }
}

/// A hazard that held for longer than it may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HazardHeld {
    /// Its place in the tool's `trials.toml`.
    pub hazard: usize,
    /// The first cycle it held in, and how many it did.
    pub from: i64,
    pub cycles: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskedOf {
    /// What the tool reads.
    Reading,
    /// What the plant truly is.
    Plant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskedAt {
    /// The cycle the state was set in.
    Set,
    /// The end of the dwell.
    End,
}

/// One condition of a state's definition that does not hold while the owner
/// says that state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Denied {
    pub owner: usize,
    pub state: StateId,
    /// Its place among the definition's conditions.
    pub condition: usize,
    pub of: AskedOf,
    pub at: AskedAt,
    pub cycle: i64,
}

impl Denied {
    /// The same finding, whenever it was.
    pub(crate) fn is_as(&self, other: &Denied) -> bool {
        let alike = Denied {
            cycle: other.cycle,
            ..*self
        };
        alike == *other
    }
}

/// Where a run's true values are compared: the end of a wait, or of the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub owner: usize,
    pub behavior: BehaviorId,
    /// `None` for the end of the run.
    pub node: Option<u16>,
    pub step: Option<u8>,
    /// Which time it is that this node has ended in this step, from 0.
    pub nth: usize,
}

/// A true value that is not the reference's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Differs {
    pub place: Place,
    /// Of the behavior's log shape.
    pub entry: usize,
    pub is: f64,
    pub reference: f64,
}

/// Everything that a class is made of, from the fault's cycle on. What the
/// reference shows too is left out of a trial's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub hang: bool,
    /// Each with its cycle, the first one first.
    pub noticed: Vec<(i64, Notice)>,
    pub hazards: Vec<HazardHeld>,
    /// Whose rest was asked: a system's place, and its behavior. `None` after
    /// a success, and where nothing had started.
    pub rest_of: Option<(usize, BehaviorId)>,
    /// The conditions of that rest that do not hold.
    pub not_at_rest: Vec<usize>,
    /// Those that do not hold and are not counted: they are on the part that
    /// has the fault, and no behavior can move it.
    pub excused: Vec<usize>,
    pub denied: Vec<Denied>,
    pub differs: Vec<Differs>,
    /// Cycles from the start of the run to its end.
    pub cycles: u64,
}

impl Seen {
    /// The first line of the table in D223 that is true of it.
    pub fn class(&self) -> Class {
        let hazard = !self.hazards.is_empty();
        if self.hang {
            Class::Hang
        } else if !self.noticed.is_empty() {
            match (hazard, self.not_at_rest.is_empty()) {
                (true, _) => Class::Hazard,
                (false, false) => Class::NotAtRest,
                (false, true) => Class::AtRest,
            }
        } else if hazard || !self.denied.is_empty() || !self.differs.is_empty() {
            Class::Silent
        } else {
            Class::Masked
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noticed() -> Vec<(i64, Notice)> {
        vec![(5, Notice::DeviceFault(0))]
    }

    fn hazard() -> Vec<HazardHeld> {
        vec![HazardHeld {
            hazard: 0,
            from: 7,
            cycles: 1,
        }]
    }

    fn denied(of: AskedOf) -> Vec<Denied> {
        vec![Denied {
            owner: 1,
            state: StateId(2),
            condition: 0,
            of,
            at: AskedAt::End,
            cycle: 9,
        }]
    }

    fn differs() -> Vec<Differs> {
        let place = Place {
            owner: 1,
            behavior: BehaviorId(0),
            node: None,
            step: None,
            nth: 0,
        };
        vec![Differs {
            place,
            entry: 0,
            is: 40.0,
            reference: 50.0,
        }]
    }

    #[test]
    fn each_class_has_its_run() {
        let none = Seen::default;
        for (seen, class) in [
            (none(), Class::Masked),
            // Longer than the reference, and nothing else.
            (
                Seen {
                    cycles: 1_000_000,
                    ..none()
                },
                Class::Masked,
            ),
            (
                Seen {
                    noticed: noticed(),
                    ..none()
                },
                Class::AtRest,
            ),
            (
                Seen {
                    noticed: noticed(),
                    excused: vec![1],
                    ..none()
                },
                Class::AtRest,
            ),
            (
                Seen {
                    noticed: noticed(),
                    not_at_rest: vec![0],
                    ..none()
                },
                Class::NotAtRest,
            ),
            (
                Seen {
                    noticed: noticed(),
                    hazards: hazard(),
                    ..none()
                },
                Class::Hazard,
            ),
            (
                Seen {
                    hazards: hazard(),
                    ..none()
                },
                Class::Silent,
            ),
            (
                Seen {
                    denied: denied(AskedOf::Reading),
                    ..none()
                },
                Class::Silent,
            ),
            (
                Seen {
                    denied: denied(AskedOf::Plant),
                    ..none()
                },
                Class::Silent,
            ),
            (
                Seen {
                    differs: differs(),
                    ..none()
                },
                Class::Silent,
            ),
            (
                Seen {
                    hang: true,
                    ..none()
                },
                Class::Hang,
            ),
        ] {
            assert_eq!(seen.class(), class, "{seen:?}");
        }
    }

    /// Where two lines of the table are true, the first one counts.
    #[test]
    fn a_tie_goes_to_the_first_line() {
        let all = Seen {
            hang: true,
            noticed: noticed(),
            hazards: hazard(),
            not_at_rest: vec![0],
            denied: denied(AskedOf::Plant),
            differs: differs(),
            ..Seen::default()
        };
        assert_eq!(all.class(), Class::Hang);
        let ended = Seen { hang: false, ..all };
        assert_eq!(ended.class(), Class::Hazard);
        let safe = Seen {
            hazards: Vec::new(),
            ..ended
        };
        assert_eq!(safe.class(), Class::NotAtRest);
        // What is not as it is said to be does not count once it is noticed.
        let rested = Seen {
            not_at_rest: Vec::new(),
            ..safe
        };
        assert_eq!(rested.class(), Class::AtRest);
        let quiet = Seen {
            noticed: Vec::new(),
            ..rested
        };
        assert_eq!(quiet.class(), Class::Silent);
    }

    /// A cell passes only when each of its points does.
    #[test]
    fn a_fail_is_worse_than_any_pass() {
        for class in Class::ALL {
            assert_eq!(Class::of_letter(class.letter()), Some(class));
            for other in Class::ALL {
                let both = Class::worst([class, other]).unwrap();
                assert_eq!(both.passes(), class.passes() && other.passes());
            }
        }
        let cell = [Class::Masked, Class::AtRest, Class::Silent, Class::AtRest];
        assert_eq!(Class::worst(cell), Some(Class::Silent));
        assert_eq!(Class::worst([]), None);
    }
}
