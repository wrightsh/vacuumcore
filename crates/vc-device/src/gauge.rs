//! A pressure gauge: one analog input, no commands, no output.

/// How the input becomes a pressure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GaugeConversion {
    /// The input is already a pressure, through the bus file's scale.
    Linear,
    /// The input is volts: `pressure = 10 ^ ((volts - offset_v) / volts_per_decade)`.
    Log {
        volts_per_decade: f32,
        offset_v: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugeConfig {
    pub conversion: GaugeConversion,
    /// The lowest pressure the gauge can report.
    pub min: f32,
    /// The highest pressure the gauge can report.
    pub max: f32,
}

impl GaugeConfig {
    /// The pressure for an input value, before the range is applied.
    pub fn pressure(&self, input: f32) -> f32 {
        match self.conversion {
            GaugeConversion::Linear => input,
            GaugeConversion::Log {
                volts_per_decade,
                offset_v,
            } => 10.0_f32.powf((input - offset_v) / volts_per_decade),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugeInputs {
    /// The input in engineering units.
    pub value: f32,
    /// False when the bus is lost or the terminal flags the channel.
    pub valid: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GaugeState {
    Ok,
    UnderRange,
    OverRange,
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugeStatus {
    pub state: GaugeState,
    /// The pressure, held to the range when out of it. `None` when invalid.
    pub pressure: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct Gauge {
    config: GaugeConfig,
    status: GaugeStatus,
}

impl Gauge {
    /// A gauge that reads `Invalid` until its first valid input.
    pub fn new(config: GaugeConfig) -> Self {
        Gauge {
            config,
            status: GaugeStatus {
                state: GaugeState::Invalid,
                pressure: None,
            },
        }
    }

    /// One cycle. A gauge has no latched state: it follows its input, and
    /// recovers by itself when the input is valid again.
    pub fn step(&mut self, inputs: GaugeInputs) {
        self.status = if !inputs.valid || !inputs.value.is_finite() {
            GaugeStatus {
                state: GaugeState::Invalid,
                pressure: None,
            }
        } else {
            let pressure = self.config.pressure(inputs.value);
            let (state, shown) = if pressure.is_nan() {
                (GaugeState::Invalid, None)
            } else if pressure < self.config.min {
                (GaugeState::UnderRange, Some(self.config.min))
            } else if pressure > self.config.max {
                (GaugeState::OverRange, Some(self.config.max))
            } else {
                (GaugeState::Ok, Some(pressure))
            };
            GaugeStatus {
                state,
                pressure: shown,
            }
        };
    }

    pub fn status(&self) -> GaugeStatus {
        self.status
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: GaugeConfig = GaugeConfig {
        conversion: GaugeConversion::Log {
            volts_per_decade: 1.0,
            offset_v: 6.0,
        },
        min: 1e-4,
        max: 100.0,
    };

    fn read(config: GaugeConfig, value: f32) -> GaugeStatus {
        let mut gauge = Gauge::new(config);
        gauge.step(GaugeInputs { value, valid: true });
        gauge.status()
    }

    fn close(a: f32, b: f32) -> bool {
        (a / b - 1.0).abs() < 1e-4
    }

    #[test]
    fn the_log_conversion_at_known_points() {
        for (volts, pressure) in [
            (2.0, 1e-4),
            (3.0, 1e-3),
            (5.0, 0.1),
            (6.0, 1.0),
            (8.0, 100.0),
        ] {
            assert!(close(LOG.pressure(volts), pressure), "{volts} V");
        }
        let other = GaugeConfig {
            conversion: GaugeConversion::Log {
                volts_per_decade: 0.6,
                offset_v: 6.8,
            },
            ..LOG
        };
        assert!(close(other.pressure(6.8), 1.0));
        assert!(close(other.pressure(7.4), 10.0));
        assert!(close(other.pressure(5.0), 1e-3));
    }

    #[test]
    fn linear_is_the_input() {
        let linear = GaugeConfig {
            conversion: GaugeConversion::Linear,
            min: 0.0,
            max: 10.0,
        };
        let s = read(linear, 2.5);
        assert_eq!((s.state, s.pressure), (GaugeState::Ok, Some(2.5)));
        assert_eq!(read(linear, -0.1).state, GaugeState::UnderRange);
        assert_eq!(read(linear, 10.1).state, GaugeState::OverRange);
    }

    #[test]
    fn out_of_range_holds_the_limit_and_the_limits_are_in_range() {
        let s = read(LOG, 1.0);
        assert_eq!((s.state, s.pressure), (GaugeState::UnderRange, Some(1e-4)));
        let s = read(LOG, 9.0);
        assert_eq!((s.state, s.pressure), (GaugeState::OverRange, Some(100.0)));
        let exact = GaugeConfig {
            conversion: GaugeConversion::Linear,
            min: 1.0,
            max: 2.0,
        };
        assert_eq!(read(exact, 1.0).state, GaugeState::Ok);
        assert_eq!(read(exact, 2.0).state, GaugeState::Ok);
    }

    #[test]
    fn a_huge_input_is_over_range_not_a_crash() {
        let s = read(LOG, 1e6);
        assert_eq!((s.state, s.pressure), (GaugeState::OverRange, Some(100.0)));
        assert_eq!(read(LOG, -1e6).state, GaugeState::UnderRange);
    }

    #[test]
    fn invalid_until_the_first_input_and_on_a_bad_one_then_recovers() {
        let mut gauge = Gauge::new(LOG);
        assert_eq!(gauge.status().state, GaugeState::Invalid);
        for (value, valid) in [(3.0, false), (f32::NAN, true), (f32::INFINITY, true)] {
            gauge.step(GaugeInputs {
                value: 3.0,
                valid: true,
            });
            assert_eq!(gauge.status().state, GaugeState::Ok);
            gauge.step(GaugeInputs { value, valid });
            let s = gauge.status();
            assert_eq!(
                (s.state, s.pressure),
                (GaugeState::Invalid, None),
                "{value} {valid}"
            );
        }
    }
}
