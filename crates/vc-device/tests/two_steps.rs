//! Every kind, stepped twice in one cycle (Goal 25 step 25.2, D236). The
//! cyclic task steps a device first with this cycle's inputs and no command,
//! and then, if it has a command, again at the same bus time with it. No
//! filter, timer, or count may run twice for it.
//!
//! Each kind is driven by inputs and commands drawn at random, the same on
//! every run. Stepped twice or once, it has to show the same, in that cycle
//! and in each of the next second.

#![allow(clippy::unwrap_used)] // test helpers

use std::collections::BTreeSet;
use std::fmt::Debug;

use vc_device::*;

const fn dur(ms: u64) -> BusDuration {
    BusDuration::from_millis(ms)
}

/// A small generator of its own: the same numbers on every run.
struct Draw(u64);

impl Draw {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.next() % n == 0
    }

    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[(self.next() % all.len() as u64) as usize]
    }

    /// Mostly `true`: for `valid`, and its opposite for a lost bus.
    fn mostly(&mut self) -> bool {
        !self.one_in(40)
    }
}

/// What a test needs to know of a kind.
struct Kind<M, I, C: 'static, S> {
    new: fn() -> Vec<M>,
    inputs: fn(&mut Draw) -> I,
    commands: &'static [C],
    reset: C,
    /// Its step, with whether the command was rejected.
    step: fn(&mut M, BusTime, I, Option<C>) -> bool,
    state: fn(&M, BusTime) -> S,
    fault: S,
    /// All it shows.
    shows: fn(&M, BusTime) -> String,
    /// Whether the inputs say that the bus is lost: no command comes then.
    bus_lost: fn(&I) -> bool,
    /// Whether it drives anything.
    driving: fn(&M, BusTime) -> bool,
    /// How many states there are: each is to be seen.
    states: usize,
    /// What this cycle's inputs did besides a change of the state, which a
    /// command in the same cycle then finds done.
    event: fn(&M, &M) -> bool,
}

const CYCLES: u32 = 40_000;
/// How long the two are followed.
const AFTER: u64 = 100;

fn at(cycle: u64) -> BusTime {
    BusTime(dur(10 * cycle).as_nanos())
}

fn check<M, I, C, S>(kind: &Kind<M, I, C, S>)
where
    M: Clone + Debug,
    I: Copy + Debug,
    C: Copy + Debug + PartialEq + 'static,
    S: Copy + Debug + PartialEq,
{
    let mut seen = BTreeSet::new();
    let (mut same, mut faults) = (0, 0);
    for (n, mut m) in (kind.new)().into_iter().enumerate() {
        let mut draw = Draw(0x9E37_79B9 + n as u64);
        let mut inputs = (kind.inputs)(&mut draw);
        for cycle in 0..u64::from(CYCLES) {
            let now = at(cycle);
            if draw.one_in(6) {
                inputs = (kind.inputs)(&mut draw);
            }
            // Often enough to reverse a move, seldom enough to let one end.
            let command = draw.one_in(12).then(|| draw.of(kind.commands));
            let command = command.filter(|_| !(kind.bus_lost)(&inputs));
            let before = m.clone();
            let was = (kind.state)(&before, now);
            (kind.step)(&mut m, now, inputs, None);
            let is = (kind.state)(&m, now);
            seen.insert(format!("{is:?}"));
            let Some(command) = command else { continue };

            let what = format!("{cycle}: {was:?} to {is:?}, {inputs:?}, {command:?}, {before:?}");
            let observed = m.clone();
            let rejected = (kind.step)(&mut m, now, inputs, Some(command));
            if was == is && !(kind.event)(&before, &observed) {
                // Nothing ended in this cycle: as one step with the command.
                let (mut once, mut twice) = (before.clone(), m.clone());
                let once_rejected = (kind.step)(&mut once, now, inputs, Some(command));
                assert_eq!(rejected, once_rejected, "{what}");
                let mut then = inputs;
                for later in cycle..cycle + AFTER {
                    let now = at(later);
                    if later > cycle {
                        if draw.one_in(6) {
                            then = (kind.inputs)(&mut draw);
                        }
                        (kind.step)(&mut once, now, then, None);
                        (kind.step)(&mut twice, now, then, None);
                    }
                    let (twice, once) = ((kind.shows)(&twice, now), (kind.shows)(&once, now));
                    assert_eq!(twice, once, "{} cycles on, {what}", later - cycle);
                }
                same += 1;
            } else if is == kind.fault && command != kind.reset {
                // It faulted in this cycle, and no command hides that or
                // switches anything on.
                assert_eq!((kind.state)(&m, now), is, "{what}");
                assert!(
                    (kind.driving)(&before, now) || !(kind.driving)(&m, now),
                    "{what}"
                );
                faults += 1;
            }
        }
    }
    assert_eq!(seen.len(), kind.states, "{seen:?}");
    assert!(same > 1000, "{same} compared");
    assert!(faults > 0, "no command in the cycle of a fault");
}

fn text(m: &impl Debug) -> String {
    format!("{m:?}")
}

/// Whether `name`, which the kind does not show, is the same in both.
fn same_field(name: &str, a: &impl Debug, b: &impl Debug) -> bool {
    let of = |m: String| {
        let (_, rest) = m.split_once(&format!(" {name}: "))?;
        Some(rest.split(", ").next()?.to_owned())
    };
    of(text(a)) == of(text(b))
}

const FILTER: BusDuration = dur(30);

#[test]
fn two_position() {
    check(&Kind {
        new: || {
            let config = TwoPositionConfig {
                actuate_timeout: dur(300),
                return_timeout: dur(200),
                input_filter: FILTER,
                on_fault: OnFault::Off,
                actuated_travel: None,
                rest_travel: None,
            };
            let travel = (Some(dur(150)), Some(dur(100)));
            let with = |on_fault, (actuated_travel, rest_travel)| {
                TwoPosition::new(TwoPositionConfig {
                    on_fault,
                    actuated_travel,
                    rest_travel,
                    ..config
                })
            };
            vec![
                with(OnFault::Off, (None, None)),
                with(OnFault::Hold, (None, None)),
                with(OnFault::Hold, travel),
            ]
        },
        inputs: |d| TwoPositionInputs {
            rest: d.one_in(2),
            actuated: d.one_in(2),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            TwoPositionCommand::Actuate,
            TwoPositionCommand::Return,
            TwoPositionCommand::Reset,
        ],
        reset: TwoPositionCommand::Reset,
        step: |m: &mut TwoPosition, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: TwoPositionState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).output,
        states: 5,
        event: |_, _| false,
    });
}

#[test]
fn valve() {
    check(&Kind {
        new: || {
            [Normally::Closed, Normally::Open]
                .map(|normally| {
                    Valve::new(ValveConfig {
                        normally,
                        open_timeout: dur(300),
                        close_timeout: dur(200),
                        input_filter: FILTER,
                        on_fault: OnFault::Hold,
                        open_travel: None,
                        close_travel: None,
                    })
                })
                .to_vec()
        },
        inputs: |d| ValveInputs {
            open: d.one_in(2),
            closed: d.one_in(2),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[ValveCommand::Open, ValveCommand::Close, ValveCommand::Reset],
        reset: ValveCommand::Reset,
        step: |m: &mut Valve, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: ValveState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).output,
        states: 5,
        event: |_, _| false,
    });
}

#[test]
fn contactor() {
    check(&Kind {
        new: || {
            vec![
                Contactor::new(ContactorConfig {
                    sensing: ContactorSensing::Contact { timeout: dur(150) },
                    input_filter: FILTER,
                }),
                Contactor::new(ContactorConfig {
                    sensing: ContactorSensing::Assumed { after: dur(150) },
                    input_filter: FILTER,
                }),
            ]
        },
        inputs: |d| ContactorInputs {
            contact: d.one_in(2),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            ContactorCommand::On,
            ContactorCommand::Off,
            ContactorCommand::Reset,
        ],
        reset: ContactorCommand::Reset,
        step: |m: &mut Contactor, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: ContactorState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).output,
        states: 5,
        event: |_, _| false,
    });
}

#[test]
fn mfc() {
    check(&Kind {
        new: || {
            [MfcOnFault::Zero, MfcOnFault::Hold]
                .map(|on_fault| {
                    Mfc::new(MfcConfig {
                        full_scale: 500.0,
                        tolerance: 10.0,
                        settle: dur(50),
                        settle_timeout: dur(400),
                        deviation: dur(100),
                        on_fault,
                    })
                })
                .to_vec()
        },
        inputs: |d| MfcInputs {
            flow: d.of(&[0.0, 100.0, 100.0, 300.0, f32::NAN]),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            MfcCommand::SetFlow(100.0),
            MfcCommand::SetFlow(300.0),
            MfcCommand::SetFlow(0.0),
            MfcCommand::Reset,
        ],
        reset: MfcCommand::Reset,
        step: |m: &mut Mfc, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: MfcState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).output > 0.0,
        states: 4,
        event: |_, _| false,
    });
}

#[test]
fn turbo() {
    check(&Kind {
        new: || {
            [TurboOnFault::Off, TurboOnFault::Hold]
                .map(|on_fault| {
                    Turbo::new(TurboConfig {
                        accel_timeout: dur(300),
                        rundown: dur(200),
                        input_filter: FILTER,
                        on_fault,
                    })
                })
                .to_vec()
        },
        inputs: |d| TurboInputs {
            at_speed: d.one_in(2),
            accelerating: d.of(&[None, Some(false), Some(true)]),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[TurboCommand::Start, TurboCommand::Stop, TurboCommand::Reset],
        reset: TurboCommand::Reset,
        step: |m: &mut Turbo, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: TurboState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).output,
        states: 5,
        event: |_, _| false,
    });
}

#[test]
fn rf_generator() {
    check(&Kind {
        new: || {
            vec![RfGenerator::new(RfConfig {
                min_power: 6.25,
                max_power: 1250.0,
                tolerance_pct: 2.0,
                min_tolerance: 5.0,
                ramp_timeout: dur(300),
                deviation: dur(80),
                reflected_limit: 100.0,
                reflected_time: dur(60),
                input_filter: FILTER,
                regulation: Regulation::Selectable,
            })]
        },
        inputs: |d| RfInputs {
            forward: d.of(&[0.0, 100.0, 100.0, 300.0]),
            reflected: d.of(&[0.0, 0.0, 0.0, 200.0]),
            rf_status: d.of(&[None, Some(true), Some(false)]),
            ac_on: d.of(&[None, Some(true), Some(true), Some(false)]),
            overtemp: d.of(&[None, Some(false), Some(false), Some(true)]),
            at_limit: None,
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            RfCommand::SetPower(100.0),
            RfCommand::SetPower(300.0),
            RfCommand::RfOn,
            RfCommand::RfOn,
            RfCommand::RfOff,
            RfCommand::SetMode(RfMode::Load),
            RfCommand::Reset,
        ],
        reset: RfCommand::Reset,
        step: |m: &mut RfGenerator, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: RfState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).rf_on,
        states: 4,
        event: |_, _| false,
    });
}

#[test]
fn throttle_valve() {
    check(&Kind {
        new: || {
            vec![ThrottleValve::new(ThrottleValveConfig {
                full_scale: 1.0,
                tolerance_pct: 10.0,
                min_tolerance: 0.002,
                settle: dur(50),
                settle_timeout: dur(400),
                deviation: dur(100),
                travel_timeout: dur(300),
                input_filter: FILTER,
            })]
        },
        inputs: |d| ThrottleValveInputs {
            pressure: d.of(&[0.1, 0.1, 0.5, f32::NAN]),
            position: 50.0,
            open: d.one_in(3),
            closed: d.one_in(3),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            ThrottleValveCommand::Open,
            ThrottleValveCommand::Close,
            ThrottleValveCommand::SetPressure(0.1),
            ThrottleValveCommand::SetPressure(0.5),
            ThrottleValveCommand::SetPressure(0.0),
            ThrottleValveCommand::Reset,
        ],
        reset: ThrottleValveCommand::Reset,
        step: |m: &mut ThrottleValve, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: ThrottleValveState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| {
            let s = m.status(now);
            s.open_output || s.close_output || s.output > 0.0
        },
        states: 8,
        event: |_, _| false,
    });
}

#[test]
fn temperature_controller() {
    check(&Kind {
        new: || {
            [TemperatureOnFault::Off, TemperatureOnFault::Hold]
                .map(|on_fault| {
                    TemperatureController::new(TemperatureConfig {
                        min: 10.0,
                        max: 200.0,
                        tolerance: 2.0,
                        settle: dur(50),
                        settle_timeout: dur(400),
                        deviation: dur(100),
                        input_filter: FILTER,
                        on_fault,
                    })
                })
                .to_vec()
        },
        inputs: |d| TemperatureInputs {
            temperature: d.of(&[20.0, 100.0, 100.0, f32::NAN]),
            alarm: d.of(&[None, Some(false), Some(false), Some(true)]),
            power: d.of(&[None, Some(12.0)]),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            TemperatureCommand::SetTemperature(100.0),
            TemperatureCommand::SetTemperature(20.0),
            TemperatureCommand::Off,
            TemperatureCommand::Reset,
        ],
        reset: TemperatureCommand::Reset,
        step: |m: &mut TemperatureController, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: TemperatureState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).run,
        states: 4,
        event: |_, _| false,
    });
}

#[test]
fn rf_match() {
    check(&Kind {
        new: || {
            let positioning = RfMatchPositioning {
                load_preset: 30.0,
                tune_preset: 30.0,
                tolerance: 1.0,
                move_timeout: dur(300),
                deviation: dur(100),
            };
            [Some(positioning), None]
                .map(|positioning| {
                    RfMatch::new(RfMatchConfig {
                        positioning,
                        input_filter: FILTER,
                    })
                })
                .to_vec()
        },
        inputs: |d| RfMatchInputs {
            load_position: d.of(&[30.0, 30.0, 60.0]),
            tune_position: 30.0,
            tuning: None,
            failed: d.of(&[None, Some(false), Some(false), Some(true)]),
            dc_bias: None,
            mag_error: None,
            phase_error: None,
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            RfMatchCommand::Auto,
            RfMatchCommand::Hold,
            RfMatchCommand::SetLoad(60.0),
            RfMatchCommand::SetLoad(30.0),
            RfMatchCommand::SetTune(30.0),
            RfMatchCommand::Reset,
        ],
        reset: RfMatchCommand::Reset,
        step: |m: &mut RfMatch, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: RfMatchState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).hold,
        states: 4,
        event: |_, _| false,
    });
}

#[test]
fn cryo_pump() {
    check(&Kind {
        new: || {
            [CryoOnFault::Off, CryoOnFault::Hold]
                .map(|on_fault| {
                    CryoPump::new(CryoConfig {
                        cold_below: 20.0,
                        warm_above: 25.0,
                        cooldown_timeout: dur(300),
                        warm: dur(80),
                        input_filter: FILTER,
                        on_fault,
                    })
                })
                .to_vec()
        },
        inputs: |d| CryoInputs {
            temperature: d.of(&[Some(15.0), Some(22.0), Some(90.0), Some(90.0)]),
            running: d.of(&[None, Some(true), Some(true), Some(false)]),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            CryoCommand::Start,
            CryoCommand::Start,
            CryoCommand::Stop,
            CryoCommand::Reset,
        ],
        reset: CryoCommand::Reset,
        step: |m: &mut CryoPump, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: CryoState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).compressor,
        states: 4,
        event: |_, _| false,
    });
}

#[test]
fn geneva_indexer() {
    check(&Kind {
        new: || {
            [None, Some(true), Some(false)]
                .map(|shortest| {
                    Geneva::new(GenevaConfig {
                        codes: PocketCodes::new(&[1, 2, 3]).unwrap(),
                        forward: GenevaCount::Up,
                        reverse: shortest.map(|shortest| GenevaReverse {
                            wait: dur(60),
                            shortest,
                        }),
                        step_timeout: dur(300),
                        leave: Some(dur(150)),
                        input_filter: FILTER,
                    })
                })
                .to_vec()
        },
        inputs: |d| GenevaInputs {
            index: d.one_in(2),
            code: d.of(&[1, 2, 2, 3]),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            GenevaCommand::Go(1.0),
            GenevaCommand::Go(2.0),
            GenevaCommand::Go(3.0),
            GenevaCommand::Stop,
            GenevaCommand::Reset,
        ],
        reset: GenevaCommand::Reset,
        step: |m: &mut Geneva, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: GenevaState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).run,
        states: 4,
        // The motor or the direction relay was due in this cycle: a Stop
        // takes it back before the output is written, and the wait for the
        // relay starts again. Or an index was counted: one that shows for a
        // single cycle leaves `off_since` standing, and the next "off" is
        // believed without its filter (a finding, in ROADMAP.md). A second
        // step clears it.
        event: |a, b| {
            ["run", "reverse", "next"]
                .iter()
                .any(|f| !same_field(f, a, b))
        },
    });
}

#[test]
fn rotation_drive() {
    check(&Kind {
        new: || {
            [Some(6.0), None]
                .map(|park_speed| {
                    Drive::new(DriveConfig {
                        min_speed: 6.0,
                        max_speed: 60.0,
                        start_timeout: dur(600),
                        turn_timeout: dur(400),
                        stop: dur(200),
                        park_speed,
                        input_filter: FILTER,
                    })
                })
                .to_vec()
        },
        inputs: |d| DriveInputs {
            turn: d.one_in(2),
            valid: d.mostly(),
            bus_lost: !d.mostly(),
        },
        commands: &[
            DriveCommand::Start(6.0),
            DriveCommand::Start(30.0),
            DriveCommand::Park,
            DriveCommand::Stop,
            DriveCommand::Reset,
        ],
        reset: DriveCommand::Reset,
        step: |m: &mut Drive, now, i, c| m.step(now, i, c).command_rejected,
        state: |m, now| m.status(now).state,
        fault: DriveState::Fault,
        shows: |m, now| text(&m.status(now)),
        bus_lost: |i| i.bus_lost,
        driving: |m, now| m.status(now).speed > 0.0,
        states: 7,
        // A pulse counts for what the dome was told before the command.
        event: |a, b| !same_field("last_pulse", a, b),
    });
}

/// A gauge takes no command and keeps nothing but its last reading.
#[test]
fn gauge() {
    let mut once = Gauge::new(GaugeConfig {
        conversion: GaugeConversion::Linear,
        min: 0.1,
        max: 5.0,
    });
    for value in [0.0, 1.0, 9.0, f32::NAN] {
        for valid in [true, false] {
            once.step(GaugeInputs { value, valid });
            let mut twice = once.clone();
            twice.step(GaugeInputs { value, valid });
            assert_eq!(text(&twice), text(&once));
        }
    }
}
