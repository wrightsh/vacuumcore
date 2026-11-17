/// Linear conversion between a raw process value and engineering units,
/// given as two points.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    pub raw: [i32; 2],
    pub eng: [f32; 2],
    pub unit: String,
}

impl Scale {
    /// Why this scale cannot be used, if it cannot.
    pub(crate) fn problem(&self) -> Option<&'static str> {
        if self.raw[0] == self.raw[1] {
            Some("the two raw points are equal")
        } else if !(self.eng[0].is_finite() && self.eng[1].is_finite()) {
            Some("the engineering points must be finite")
        } else if self.eng[0] == self.eng[1] {
            Some("the two engineering points are equal")
        } else {
            None
        }
    }

    fn slope(&self) -> f32 {
        (self.eng[1] - self.eng[0]) / (self.raw[1] - self.raw[0]) as f32
    }

    /// Raw to engineering units. Values outside the two points extrapolate.
    pub fn to_eng(&self, raw: i32) -> f32 {
        self.eng[0] + (raw - self.raw[0]) as f32 * self.slope()
    }

    /// Engineering units to raw, rounded to nearest and clamped to the
    /// range between the two raw points. NaN gives the first raw point.
    pub fn to_raw(&self, eng: f32) -> i32 {
        let (lo, hi) = (self.raw[0].min(self.raw[1]), self.raw[0].max(self.raw[1]));
        if eng.is_nan() {
            return self.raw[0];
        }
        let raw = self.raw[0] as f32 + (eng - self.eng[0]) / self.slope();
        // `as` saturates, so infinities and out-of-range values are safe.
        (raw.round() as i32).clamp(lo, hi)
    }

    /// The engineering values at the two raw points, low first.
    pub fn eng_range(&self) -> (f32, f32) {
        (self.eng[0].min(self.eng[1]), self.eng[0].max(self.eng[1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volts() -> Scale {
        Scale {
            raw: [0, 32767],
            eng: [0.0, 10.0],
            unit: "V".into(),
        }
    }

    #[test]
    fn round_trip_and_end_points() {
        let s = volts();
        assert_eq!(s.to_eng(0), 0.0);
        assert_eq!(s.to_eng(32767), 10.0);
        assert_eq!(s.to_raw(5.0), 16384);
        for raw in [0, 1, 1000, 16384, 32766, 32767] {
            assert_eq!(s.to_raw(s.to_eng(raw)), raw);
        }
    }

    #[test]
    fn to_raw_clamps_and_survives_bad_input() {
        let s = volts();
        assert_eq!(s.to_raw(-1.0), 0);
        assert_eq!(s.to_raw(11.0), 32767);
        assert_eq!(s.to_raw(f32::INFINITY), 32767);
        assert_eq!(s.to_raw(f32::NEG_INFINITY), 0);
        assert_eq!(s.to_raw(f32::NAN), 0);
    }

    #[test]
    fn inputs_extrapolate() {
        let tenths = Scale {
            raw: [0, 10],
            eng: [0.0, 1.0],
            unit: "°C".into(),
        };
        assert!((tenths.to_eng(281) - 28.1).abs() < 1e-4);
        assert!((tenths.to_eng(-55) + 5.5).abs() < 1e-4);
    }

    #[test]
    fn inverted_scale() {
        let s = Scale {
            raw: [0, 100],
            eng: [50.0, 0.0],
            unit: "%".into(),
        };
        assert_eq!(s.to_eng(100), 0.0);
        assert_eq!(s.to_raw(25.0), 50);
        assert_eq!(s.to_raw(75.0), 0);
        assert_eq!(s.eng_range(), (0.0, 50.0));
    }

    #[test]
    fn problems() {
        let mut s = volts();
        assert_eq!(s.problem(), None);
        s.raw = [5, 5];
        assert!(s.problem().is_some());
        s = volts();
        s.eng = [1.0, 1.0];
        assert!(s.problem().is_some());
        s.eng = [0.0, f32::NAN];
        assert!(s.problem().is_some());
    }
}
