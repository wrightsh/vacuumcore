//! Pressure units.

/// A unit a gauge reports in, or that a screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PressureUnit {
    #[default]
    Torr,
    MilliTorr,
    Mbar,
    Pa,
}

impl PressureUnit {
    pub const ALL: [PressureUnit; 4] = [
        PressureUnit::Torr,
        PressureUnit::MilliTorr,
        PressureUnit::Mbar,
        PressureUnit::Pa,
    ];

    /// The unit as written in files and on screen.
    pub fn name(self) -> &'static str {
        match self {
            PressureUnit::Torr => "Torr",
            PressureUnit::MilliTorr => "mTorr",
            PressureUnit::Mbar => "mbar",
            PressureUnit::Pa => "Pa",
        }
    }

    /// The unit named `text`, ignoring case.
    pub fn parse(text: &str) -> Option<PressureUnit> {
        Self::ALL
            .into_iter()
            .find(|u| u.name().eq_ignore_ascii_case(text))
    }

    /// Torr in one of this unit. 1 Torr is 101325 / 760 Pa exactly.
    pub fn in_torr(self) -> f32 {
        const PA: f32 = 760.0 / 101_325.0;
        match self {
            PressureUnit::Torr => 1.0,
            PressureUnit::MilliTorr => 1e-3,
            PressureUnit::Mbar => 100.0 * PA,
            PressureUnit::Pa => PA,
        }
    }

    /// `value` in this unit, expressed in `to`.
    pub fn convert(self, value: f32, to: PressureUnit) -> f32 {
        if self == to {
            value
        } else {
            value * self.in_torr() / to.in_torr()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() <= b.abs() * 1e-5
    }

    #[test]
    fn names_round_trip_and_ignore_case() {
        for unit in PressureUnit::ALL {
            assert_eq!(PressureUnit::parse(unit.name()), Some(unit));
        }
        assert_eq!(PressureUnit::parse("torr"), Some(PressureUnit::Torr));
        assert_eq!(PressureUnit::parse("MBAR"), Some(PressureUnit::Mbar));
        assert_eq!(PressureUnit::parse("psi"), None);
        assert_eq!(PressureUnit::parse(""), None);
    }

    #[test]
    fn conversions_at_known_points() {
        use PressureUnit::*;
        assert!(close(Torr.convert(760.0, Pa), 101_325.0));
        assert!(close(Mbar.convert(1013.25, Torr), 760.0));
        assert!(close(Torr.convert(1.0, MilliTorr), 1000.0));
        assert!(close(Mbar.convert(1e-3, Torr), 7.500_617e-4));
        assert_eq!(Mbar.convert(2.5, Mbar), 2.5);
    }
}
