//! A mass flow controller: an analog setpoint out, an analog flow readback
//! in.
//!
//! A setpoint of zero is off (`Idle`). Any other setpoint starts `Settling`,
//! which ends in `Controlling` once the flow has stayed within tolerance for
//! the settle time, or in a `SettleTimeout` fault. In `Controlling`, flow out
//! of tolerance for longer than the deviation time is a `Deviation` fault.

use crate::{BusDuration, BusTime};

/// What the setpoint does in fault. Bus loss always drives it to zero, and
/// Reset always leaves the MFC `Idle` at zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MfcOnFault {
    #[default]
    Zero,
    /// The setpoint output stays as it was before the cycle of the fault: a
    /// higher one sent in that cycle does not reach it (D174).
    Hold,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MfcConfig {
    /// The largest setpoint; a setpoint is clamped to 0..=`full_scale`.
    pub full_scale: f32,
    /// How far the flow may be from the setpoint and still count as on it,
    /// in flow units.
    pub tolerance: f32,
    /// How long the flow must stay within tolerance to have settled.
    pub settle: BusDuration,
    /// How long `Settling` may last.
    pub settle_timeout: BusDuration,
    /// How long the flow may be out of tolerance in `Controlling`.
    pub deviation: BusDuration,
    pub on_fault: MfcOnFault,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MfcCommand {
    /// Flow in the MFC's unit. Zero is off. Not a finite number: rejected.
    SetFlow(f32),
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MfcState {
    Idle,
    Settling,
    Controlling,
    Fault,
}

impl MfcState {
    /// Why this state refuses `command`, or `None` if it accepts it.
    pub fn refusal(self, command: MfcCommand) -> Option<&'static str> {
        match (self, command) {
            (_, MfcCommand::SetFlow(v)) if !v.is_finite() => Some("not a number"),
            (Self::Fault, MfcCommand::SetFlow(_)) => Some("in fault: reset it first"),
            (Self::Fault, MfcCommand::Reset) => None,
            (_, MfcCommand::Reset) => Some("not in fault"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MfcFault {
    SettleTimeout,
    Deviation,
    /// The readback was invalid while flowing, or the bus was lost.
    IoInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MfcInputs {
    /// The flow readback in the MFC's unit.
    pub flow: f32,
    /// False when the bus is lost or the terminal flags the channel.
    pub valid: bool,
    /// The bus is lost: the setpoint goes to zero whatever `on_fault` says.
    pub bus_lost: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MfcStep {
    /// The setpoint to write, in flow units.
    pub output: f32,
    pub command_rejected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MfcStatus {
    pub state: MfcState,
    pub fault: Option<MfcFault>,
    /// The setpoint asked for; zero when idle.
    pub setpoint: f32,
    /// The setpoint being written; zero in fault unless `on_fault` holds.
    pub output: f32,
    /// The last valid readback; `None` when it is invalid.
    pub flow: Option<f32>,
    /// Time spent so far in `Settling`. After a settle timeout, the time it
    /// had run when it fired.
    pub elapsed: Option<BusDuration>,
    /// The settle timeout, while settling.
    pub timeout: Option<BusDuration>,
    /// From the last setpoint to the start of the stretch within tolerance
    /// that completed settling.
    pub last_settle: Option<BusDuration>,
}

#[derive(Debug, Clone)]
pub struct Mfc {
    config: MfcConfig,
    state: MfcState,
    fault: Option<MfcFault>,
    setpoint: f32,
    output: f32,
    flow: Option<f32>,
    /// When the current setpoint was given.
    started: BusTime,
    /// Since when the flow has been within tolerance (`Settling`) or out of
    /// it (`Controlling`).
    since: Option<BusTime>,
    /// How long `Settling` had run when it timed out.
    timed_out_after: Option<BusDuration>,
    last_settle: Option<BusDuration>,
}

impl Mfc {
    pub fn new(config: MfcConfig) -> Self {
        Mfc {
            config,
            state: MfcState::Idle,
            fault: None,
            setpoint: 0.0,
            output: 0.0,
            flow: None,
            started: BusTime::default(),
            since: None,
            timed_out_after: None,
            last_settle: None,
        }
    }

    /// Drive the setpoint to zero now, as "All off" does; the state follows
    /// at the next step through [`MfcCommand::SetFlow`] of zero.
    pub fn clear_output(&mut self) {
        self.output = 0.0;
    }

    fn idle(&mut self) {
        self.state = MfcState::Idle;
        self.fault = None;
        self.setpoint = 0.0;
        self.output = 0.0;
        self.since = None;
        self.timed_out_after = None;
    }

    fn fail(&mut self, cause: MfcFault, bus_lost: bool) {
        self.state = MfcState::Fault;
        self.fault = Some(cause);
        self.since = None;
        if bus_lost || self.config.on_fault == MfcOnFault::Zero {
            self.output = 0.0;
        }
    }

    fn within(&self, flow: f32) -> bool {
        (flow - self.setpoint).abs() <= self.config.tolerance
    }

    pub fn step(
        &mut self,
        now: BusTime,
        inputs: MfcInputs,
        command: Option<MfcCommand>,
    ) -> MfcStep {
        let before = self.output;
        let was_fault = self.state == MfcState::Fault;
        let mut rejected = false;
        if let Some(command) = command {
            if self.state.refusal(command).is_some() {
                rejected = true;
            } else {
                match command {
                    MfcCommand::Reset => self.idle(),
                    MfcCommand::SetFlow(v) => {
                        let v = v.clamp(0.0, self.config.full_scale);
                        if v == 0.0 {
                            self.idle();
                        } else {
                            self.state = MfcState::Settling;
                            self.setpoint = v;
                            self.output = v;
                            self.started = now;
                            self.since = None;
                            self.timed_out_after = None;
                        }
                    }
                }
            }
        }

        let readable = inputs.valid && inputs.flow.is_finite();
        self.flow = readable.then_some(inputs.flow);
        let flowing = matches!(self.state, MfcState::Settling | MfcState::Controlling);
        if inputs.bus_lost {
            if flowing {
                self.fail(MfcFault::IoInvalid, true);
            }
            // Bus loss zeroes the output in every state, `Hold` included.
            self.output = 0.0;
        } else if !readable {
            if flowing {
                self.fail(MfcFault::IoInvalid, false);
            }
        } else {
            let flow = inputs.flow;
            match self.state {
                MfcState::Settling => {
                    if self.within(flow) {
                        let since = *self.since.get_or_insert(now);
                        if now.since(since) >= self.config.settle {
                            self.state = MfcState::Controlling;
                            self.last_settle = Some(since.since(self.started));
                            self.since = None;
                        }
                    } else {
                        self.since = None;
                    }
                    let elapsed = now.since(self.started);
                    if self.state == MfcState::Settling && elapsed >= self.config.settle_timeout {
                        self.timed_out_after = Some(elapsed);
                        self.fail(MfcFault::SettleTimeout, false);
                    }
                }
                MfcState::Controlling => {
                    if self.within(flow) {
                        self.since = None;
                    } else {
                        let since = *self.since.get_or_insert(now);
                        if now.since(since) >= self.config.deviation {
                            self.fail(MfcFault::Deviation, false);
                        }
                    }
                }
                MfcState::Idle | MfcState::Fault => {}
            }
        }
        if self.state == MfcState::Fault && !was_fault {
            // A setpoint sent in the cycle of the fault does not raise the
            // output, also with `Hold` (D174).
            self.output = self.output.min(before);
        }
        MfcStep {
            output: self.output,
            command_rejected: rejected,
        }
    }

    pub fn status(&self, now: BusTime) -> MfcStatus {
        let (elapsed, timeout) = match (self.state, self.fault) {
            (MfcState::Settling, _) => (
                Some(now.since(self.started)),
                Some(self.config.settle_timeout),
            ),
            (MfcState::Fault, Some(MfcFault::SettleTimeout)) => {
                (self.timed_out_after, Some(self.config.settle_timeout))
            }
            _ => (None, None),
        };
        MfcStatus {
            state: self.state,
            fault: self.fault,
            setpoint: self.setpoint,
            output: self.output,
            flow: self.flow,
            elapsed,
            timeout,
            last_settle: self.last_settle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: MfcConfig = MfcConfig {
        full_scale: 500.0,
        tolerance: 10.0,
        settle: BusDuration::from_millis(200),
        settle_timeout: BusDuration::from_millis(2000),
        deviation: BusDuration::from_millis(500),
        on_fault: MfcOnFault::Zero,
    };

    fn ms(n: u64) -> BusTime {
        BusTime(BusDuration::from_millis(n).as_nanos())
    }

    fn flow(flow: f32) -> MfcInputs {
        MfcInputs {
            flow,
            valid: true,
            bus_lost: false,
        }
    }

    /// An MFC commanded to `setpoint` at 0 ms, stepped every 10 ms up to and
    /// including `until`, with the flow `readback(t)`.
    fn run(
        mfc: &mut Mfc,
        from: u64,
        until: u64,
        readback: impl Fn(u64) -> f32,
        mut command: Option<MfcCommand>,
    ) -> MfcStep {
        let mut last = None;
        let mut t = from;
        while t <= until {
            last = Some(mfc.step(ms(t), flow(readback(t)), command.take()));
            t += 10;
        }
        last.unwrap()
    }

    fn controlling(config: MfcConfig) -> Mfc {
        let mut mfc = Mfc::new(config);
        run(
            &mut mfc,
            0,
            300,
            |_| 100.0,
            Some(MfcCommand::SetFlow(100.0)),
        );
        assert_eq!(mfc.status(ms(300)).state, MfcState::Controlling);
        mfc
    }

    #[test]
    fn starts_idle_at_zero() {
        let mut mfc = Mfc::new(CONFIG);
        let r = mfc.step(ms(0), flow(0.0), None);
        let s = mfc.status(ms(0));
        assert_eq!((s.state, s.setpoint, r.output), (MfcState::Idle, 0.0, 0.0));
        assert_eq!(s.flow, Some(0.0));
    }

    #[test]
    fn settles_and_reports_the_settling_time() {
        let mut mfc = Mfc::new(CONFIG);
        // Flow reaches the band at 350 ms and stays: settled at 550 ms.
        let ramp = |t: u64| if t < 350 { 0.0 } else { 100.0 };
        let r = run(&mut mfc, 0, 540, ramp, Some(MfcCommand::SetFlow(100.0)));
        assert_eq!(r.output, 100.0);
        let s = mfc.status(ms(540));
        assert_eq!(s.state, MfcState::Settling);
        assert_eq!(s.elapsed, Some(BusDuration::from_millis(540)));
        assert_eq!(s.timeout, Some(CONFIG.settle_timeout));
        run(&mut mfc, 550, 550, ramp, None);
        let s = mfc.status(ms(550));
        assert_eq!(s.state, MfcState::Controlling);
        assert_eq!(s.last_settle, Some(BusDuration::from_millis(350)));
        assert_eq!((s.elapsed, s.timeout), (None, None));
    }

    #[test]
    fn leaving_the_band_while_settling_starts_the_settle_time_again() {
        let mut mfc = Mfc::new(CONFIG);
        // In the band from 100 ms, out at 250 ms, back from 260 ms.
        let bumpy = |t: u64| if t < 100 || t == 250 { 0.0 } else { 100.0 };
        run(&mut mfc, 0, 450, bumpy, Some(MfcCommand::SetFlow(100.0)));
        assert_eq!(mfc.status(ms(450)).state, MfcState::Settling);
        run(&mut mfc, 460, 460, bumpy, None);
        let s = mfc.status(ms(460));
        assert_eq!(s.state, MfcState::Controlling);
        assert_eq!(s.last_settle, Some(BusDuration::from_millis(260)));
    }

    #[test]
    fn the_tolerance_band_is_inclusive() {
        let mut mfc = Mfc::new(CONFIG);
        run(
            &mut mfc,
            0,
            200,
            |_| 110.0,
            Some(MfcCommand::SetFlow(100.0)),
        );
        assert_eq!(mfc.status(ms(200)).state, MfcState::Controlling);
    }

    #[test]
    fn never_settling_is_a_settle_timeout() {
        for (on_fault, output) in [(MfcOnFault::Zero, 0.0), (MfcOnFault::Hold, 100.0)] {
            let mut mfc = Mfc::new(MfcConfig { on_fault, ..CONFIG });
            let r = run(
                &mut mfc,
                0,
                1990,
                |_| 50.0,
                Some(MfcCommand::SetFlow(100.0)),
            );
            assert_eq!(r.output, 100.0);
            let r = run(&mut mfc, 2000, 2000, |_| 50.0, None);
            let s = mfc.status(ms(2100));
            assert_eq!(
                (s.state, s.fault),
                (MfcState::Fault, Some(MfcFault::SettleTimeout))
            );
            assert_eq!((r.output, s.output), (output, output), "{on_fault:?}");
            assert_eq!(s.elapsed, Some(BusDuration::from_millis(2000)));
            assert_eq!(s.timeout, Some(CONFIG.settle_timeout));
            assert_eq!(s.setpoint, 100.0, "what was asked is still shown");
        }
    }

    #[test]
    fn drifting_out_while_controlling_is_a_deviation() {
        for (on_fault, output) in [(MfcOnFault::Zero, 0.0), (MfcOnFault::Hold, 100.0)] {
            let mut mfc = controlling(MfcConfig { on_fault, ..CONFIG });
            // A short excursion is ridden out.
            run(
                &mut mfc,
                310,
                700,
                |t| if t < 790 { 150.0 } else { 100.0 },
                None,
            );
            run(&mut mfc, 710, 1000, |_| 100.0, None);
            assert_eq!(mfc.status(ms(1000)).state, MfcState::Controlling);
            // A long one is not: out from 1010 ms, a fault at 1510 ms.
            let r = run(&mut mfc, 1010, 1500, |_| 150.0, None);
            assert_eq!(r.output, 100.0);
            let r = run(&mut mfc, 1510, 1510, |_| 150.0, None);
            let s = mfc.status(ms(1510));
            assert_eq!(
                (s.state, s.fault),
                (MfcState::Fault, Some(MfcFault::Deviation))
            );
            assert_eq!(r.output, output, "{on_fault:?}");
        }
    }

    #[test]
    fn a_new_setpoint_while_controlling_settles_again() {
        let mut mfc = controlling(CONFIG);
        run(
            &mut mfc,
            310,
            310,
            |_| 100.0,
            Some(MfcCommand::SetFlow(200.0)),
        );
        let s = mfc.status(ms(310));
        assert_eq!(
            (s.state, s.setpoint, s.output),
            (MfcState::Settling, 200.0, 200.0)
        );
        assert_eq!(s.elapsed, Some(BusDuration::ZERO));
        run(
            &mut mfc,
            320,
            600,
            |t| if t < 400 { 100.0 } else { 200.0 },
            None,
        );
        let s = mfc.status(ms(600));
        assert_eq!(s.state, MfcState::Controlling);
        assert_eq!(s.last_settle, Some(BusDuration::from_millis(90)));
    }

    #[test]
    fn zero_is_off_and_setpoints_are_clamped() {
        let mut mfc = controlling(CONFIG);
        let r = run(
            &mut mfc,
            310,
            310,
            |_| 100.0,
            Some(MfcCommand::SetFlow(0.0)),
        );
        assert_eq!((mfc.status(ms(310)).state, r.output), (MfcState::Idle, 0.0));
        let r = run(
            &mut mfc,
            320,
            320,
            |_| 0.0,
            Some(MfcCommand::SetFlow(9000.0)),
        );
        assert_eq!(r.output, 500.0);
        let r = run(&mut mfc, 330, 330, |_| 0.0, Some(MfcCommand::SetFlow(-5.0)));
        assert_eq!((mfc.status(ms(330)).state, r.output), (MfcState::Idle, 0.0));
    }

    #[test]
    fn not_a_number_is_rejected_and_changes_nothing() {
        let mut mfc = controlling(CONFIG);
        for v in [f32::NAN, f32::INFINITY] {
            let r = run(&mut mfc, 310, 310, |_| 100.0, Some(MfcCommand::SetFlow(v)));
            assert!(r.command_rejected);
            assert_eq!(r.output, 100.0);
            assert_eq!(mfc.status(ms(310)).state, MfcState::Controlling);
        }
    }

    #[test]
    fn in_fault_only_reset_is_accepted_and_it_leaves_the_mfc_idle_at_zero() {
        let mut mfc = Mfc::new(MfcConfig {
            on_fault: MfcOnFault::Hold,
            ..CONFIG
        });
        run(&mut mfc, 0, 2000, |_| 0.0, Some(MfcCommand::SetFlow(100.0)));
        assert_eq!(mfc.status(ms(2000)).state, MfcState::Fault);
        let r = run(
            &mut mfc,
            2010,
            2010,
            |_| 0.0,
            Some(MfcCommand::SetFlow(50.0)),
        );
        assert!(r.command_rejected);
        assert_eq!(r.output, 100.0, "held");
        let r = run(&mut mfc, 2020, 2020, |_| 0.0, Some(MfcCommand::Reset));
        assert!(!r.command_rejected);
        let s = mfc.status(ms(2020));
        assert_eq!(
            (s.state, s.fault, s.setpoint, r.output),
            (MfcState::Idle, None, 0.0, 0.0)
        );
        // Reset outside fault is refused.
        let r = run(&mut mfc, 2030, 2030, |_| 0.0, Some(MfcCommand::Reset));
        assert!(r.command_rejected);
    }

    #[test]
    fn an_invalid_readback_faults_only_while_flowing() {
        let mut mfc = Mfc::new(CONFIG);
        let invalid = MfcInputs {
            flow: 0.0,
            valid: false,
            bus_lost: false,
        };
        mfc.step(ms(0), invalid, None);
        let s = mfc.status(ms(0));
        assert_eq!((s.state, s.flow), (MfcState::Idle, None));

        for on_fault in [MfcOnFault::Zero, MfcOnFault::Hold] {
            let mut mfc = controlling(MfcConfig { on_fault, ..CONFIG });
            let r = mfc.step(ms(310), invalid, None);
            let s = mfc.status(ms(310));
            assert_eq!(
                (s.state, s.fault),
                (MfcState::Fault, Some(MfcFault::IoInvalid))
            );
            let held = if on_fault == MfcOnFault::Hold {
                100.0
            } else {
                0.0
            };
            assert_eq!(r.output, held, "{on_fault:?}");
        }
    }

    #[test]
    fn a_setpoint_in_the_cycle_of_a_fault_does_not_raise_the_output() {
        let invalid = MfcInputs {
            flow: 0.0,
            valid: false,
            bus_lost: false,
        };
        let hold = MfcConfig {
            on_fault: MfcOnFault::Hold,
            ..CONFIG
        };
        let faulted = |mfc: &mut Mfc, t, flow| {
            let r = mfc.step(ms(t), invalid, Some(MfcCommand::SetFlow(flow)));
            assert_eq!(mfc.status(ms(t)).fault, Some(MfcFault::IoInvalid));
            let after = mfc.step(ms(t + 10), invalid, None);
            assert_eq!(after.output, r.output, "it stays there");
            r.output
        };
        for config in [CONFIG, hold] {
            assert_eq!(faulted(&mut Mfc::new(config), 0, 250.0), 0.0);
        }
        // From 100: no higher than it was, or than was asked for.
        assert_eq!(faulted(&mut controlling(hold), 310, 250.0), 100.0);
        assert_eq!(faulted(&mut controlling(hold), 310, 50.0), 50.0);
        assert_eq!(faulted(&mut controlling(CONFIG), 310, 250.0), 0.0);
    }

    #[test]
    fn bus_loss_zeroes_the_setpoint_even_when_holding() {
        let lost = MfcInputs {
            flow: 0.0,
            valid: false,
            bus_lost: true,
        };
        let mut mfc = controlling(MfcConfig {
            on_fault: MfcOnFault::Hold,
            ..CONFIG
        });
        let r = mfc.step(ms(310), lost, None);
        let s = mfc.status(ms(310));
        assert_eq!(
            (s.state, s.fault, r.output),
            (MfcState::Fault, Some(MfcFault::IoInvalid), 0.0)
        );
        // An idle MFC stays idle.
        let mut idle = Mfc::new(CONFIG);
        let r = idle.step(ms(0), lost, None);
        assert_eq!((idle.status(ms(0)).state, r.output), (MfcState::Idle, 0.0));
    }

    #[test]
    fn clear_output_zeroes_now_and_zero_flow_follows() {
        let mut mfc = controlling(CONFIG);
        mfc.clear_output();
        assert_eq!(mfc.status(ms(305)).output, 0.0);
        run(&mut mfc, 310, 310, |_| 0.0, Some(MfcCommand::SetFlow(0.0)));
        assert_eq!(mfc.status(ms(310)).state, MfcState::Idle);
    }
}
