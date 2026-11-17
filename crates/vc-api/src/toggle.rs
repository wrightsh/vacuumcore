//! Conversion between a requested toggle frequency and whole cycles.
//!
//! Toggling is quantised to the cycle: a half period is a whole number of
//! cycles, at least one. At a 100 Hz cycle the achievable frequencies are
//! 50 / n Hz.

use crate::OutputMode;

/// Lowest frequency a client may request, in Hz.
pub const MIN_HZ: f64 = 0.01;

/// Highest achievable toggle frequency at the given cycle rate.
pub fn max_hz(cycle_rate_hz: f64) -> f64 {
    cycle_rate_hz / 2.0
}

/// The result of converting a requested frequency.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToggleSetting {
    pub half_period_cycles: u32,
    /// The frequency the output will actually toggle at.
    pub actual_hz: f64,
    /// The request was outside `MIN_HZ ..= max_hz` (or not a number) and
    /// was clamped before rounding.
    pub clamped: bool,
}

impl ToggleSetting {
    pub fn mode(&self) -> OutputMode {
        OutputMode::Toggle {
            half_period_cycles: self.half_period_cycles,
        }
    }
}

/// `half_period_cycles = round(cycle_rate / (2 × f))`, minimum 1, with `f`
/// clamped to `MIN_HZ ..= max_hz(cycle_rate_hz)`.
pub fn setting(requested_hz: f64, cycle_rate_hz: f64) -> ToggleSetting {
    let max = max_hz(cycle_rate_hz);
    let (hz, clamped) = if requested_hz.is_nan() || requested_hz < MIN_HZ {
        (MIN_HZ, true)
    } else if requested_hz > max {
        (max, true)
    } else {
        (requested_hz, false)
    };
    // `as` saturates for out-of-range floats; `max(1)` enforces the floor.
    let half_period_cycles = ((cycle_rate_hz / (2.0 * hz)).round() as u32).max(1);
    ToggleSetting {
        half_period_cycles,
        actual_hz: actual_hz(half_period_cycles, cycle_rate_hz),
        clamped,
    }
}

/// [`setting`] for an output that must not toggle faster than `limit_hz`
/// (see [`min_half_period_cycles`]). The cyclic task applies the same
/// limit, so this is what the output will actually do.
pub fn setting_limited(
    requested_hz: f64,
    cycle_rate_hz: f64,
    limit_hz: Option<f64>,
) -> ToggleSetting {
    let unlimited = setting(requested_hz, cycle_rate_hz);
    let Some(limit) = limit_hz else {
        return unlimited;
    };
    let floor = min_half_period_cycles(limit, cycle_rate_hz);
    if unlimited.half_period_cycles >= floor {
        return unlimited;
    }
    ToggleSetting {
        half_period_cycles: floor,
        actual_hz: actual_hz(floor, cycle_rate_hz),
        clamped: true,
    }
}

/// The shortest half period, in cycles, that keeps a toggle at or below
/// `max_hz`: `ceil(cycle_rate / (2 × max_hz))`, minimum 1.
pub fn min_half_period_cycles(max_hz: f64, cycle_rate_hz: f64) -> u32 {
    if max_hz.is_nan() || max_hz <= 0.0 {
        return u32::MAX;
    }
    // `as` saturates for out-of-range floats.
    ((cycle_rate_hz / (2.0 * max_hz)).ceil() as u32).max(1)
}

/// The frequency produced by a half period of `half_period_cycles`.
pub fn actual_hz(half_period_cycles: u32, cycle_rate_hz: f64) -> f64 {
    cycle_rate_hz / (2.0 * f64::from(half_period_cycles.max(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 100.0;

    fn half(hz: f64) -> u32 {
        setting(hz, RATE).half_period_cycles
    }

    #[test]
    fn exact_frequencies() {
        assert_eq!(half(50.0), 1);
        assert_eq!(half(25.0), 2);
        assert_eq!(half(10.0), 5);
        assert_eq!(half(1.0), 50);
        assert_eq!(half(0.01), 5000);
    }

    #[test]
    fn rounds_to_nearest_achievable() {
        // 100 / (2 × 16.7) = 2.994 → 3 → 16.67 Hz
        let s = setting(16.7, RATE);
        assert_eq!(s.half_period_cycles, 3);
        assert!((s.actual_hz - 50.0 / 3.0).abs() < 1e-9);
        assert!(!s.clamped);
        // 100 / 60 = 1.67 → 2 → 25 Hz
        assert_eq!(half(30.0), 2);
        // 100 / 80 = 1.25 → 1 → 50 Hz
        assert_eq!(half(40.0), 1);
    }

    #[test]
    fn clamps_out_of_range() {
        let high = setting(1000.0, RATE);
        assert_eq!(high.half_period_cycles, 1);
        assert_eq!(high.actual_hz, 50.0);
        assert!(high.clamped);

        for low in [0.0, -5.0, 0.001, f64::NAN] {
            let s = setting(low, RATE);
            assert_eq!(s.half_period_cycles, 5000, "{low}");
            assert!(s.clamped, "{low}");
        }
        assert!(setting(f64::INFINITY, RATE).clamped);
    }

    #[test]
    fn min_half_period_keeps_the_toggle_at_or_below_the_limit() {
        assert_eq!(min_half_period_cycles(1.0, RATE), 50);
        assert_eq!(min_half_period_cycles(50.0, RATE), 1);
        assert_eq!(min_half_period_cycles(1000.0, RATE), 1);
        // 100 / 6 = 16.7 → 17 cycles → 2.94 Hz, not 16 → 3.125 Hz.
        assert_eq!(min_half_period_cycles(3.0, RATE), 17);
        assert_eq!(min_half_period_cycles(0.0, RATE), u32::MAX);
    }

    #[test]
    fn limited_setting() {
        // No limit, or a request under the limit: unchanged.
        assert_eq!(setting_limited(10.0, RATE, None), setting(10.0, RATE));
        assert_eq!(setting_limited(0.5, RATE, Some(1.0)), setting(0.5, RATE));
        // Over the limit: slowed to it and marked.
        let s = setting_limited(50.0, RATE, Some(1.0));
        assert_eq!(
            (s.half_period_cycles, s.actual_hz, s.clamped),
            (50, 1.0, true)
        );
        // A limit above what the cycle allows changes nothing.
        assert_eq!(
            setting_limited(500.0, RATE, Some(1000.0)),
            setting(500.0, RATE)
        );
    }

    #[test]
    fn actual_hz_treats_zero_as_one() {
        assert_eq!(actual_hz(0, RATE), 50.0);
    }
}
