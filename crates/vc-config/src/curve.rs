//! A sensor's curve, as data (Goal 21, D204): what a sensor's volts are in
//! kelvin. A silicon diode's voltage rises as it gets colder, and is not a
//! straight line, so a [`Scale`](crate::Scale) cannot say it.

use std::sync::Arc;

use serde::Deserialize;

use crate::Error;

/// The unit of every curve.
pub const CURVE_UNIT: &str = "K";

/// Volts against kelvin, from a file of the catalogue.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub name: String,
    pub description: String,
    /// The public document it is from.
    pub source: String,
    /// `[volts, kelvin]`, the volts falling and the kelvin rising: two at
    /// least. Shared, so that a device's copy costs nothing.
    points: Arc<[[f32; 2]]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCurve {
    name: String,
    #[serde(default)]
    description: String,
    source: String,
    unit: String,
    curve: Vec<[f32; 2]>,
}

impl Curve {
    pub(crate) fn parse(file: &str, text: &str) -> Result<Self, Error> {
        let err = |problem: String| Error::Catalogue {
            file: file.to_owned(),
            problem,
        };
        let raw: RawCurve = toml::from_str(text).map_err(|e| err(e.to_string()))?;
        if raw.name.is_empty() {
            return Err(err("`name` is empty".into()));
        }
        if raw.unit != CURVE_UNIT {
            return Err(err(format!(
                "`unit`: `{}` is not \"{CURVE_UNIT}\", the unit of every curve",
                raw.unit
            )));
        }
        if raw.curve.len() < 2 {
            return Err(err("`curve`: needs at least two points".into()));
        }
        for (n, [v, k]) in raw.curve.iter().enumerate() {
            if !(v.is_finite() && k.is_finite()) {
                return Err(err(format!(
                    "`curve`: point {} is not two finite numbers",
                    n + 1
                )));
            }
        }
        for (n, pair) in raw.curve.windows(2).enumerate() {
            let ([v0, k0], [v1, k1]) = (pair[0], pair[1]);
            if v1 >= v0 {
                return Err(err(format!(
                    "`curve`: the volts must fall from each point to the next; point {} has \
                     {v1} V after {v0} V",
                    n + 2
                )));
            }
            if k1 <= k0 {
                return Err(err(format!(
                    "`curve`: the kelvin must rise from each point to the next; point {} has \
                     {k1} K after {k0} K",
                    n + 2
                )));
            }
        }
        Ok(Curve {
            name: raw.name,
            description: raw.description,
            source: raw.source,
            points: raw.curve.into(),
        })
    }

    /// The temperature at `volts`, on the straight line between the points
    /// on either side. `None` off either end: nothing is carried on past
    /// the table. A search in a fixed array, for the cyclic task.
    pub fn kelvin(&self, volts: f32) -> Option<f32> {
        // Points `..n` are at or above `volts`. A NaN is above none.
        let n = self.points.partition_point(|[v, _]| *v >= volts);
        let [v0, k0] = *self.points.get(n.checked_sub(1)?)?;
        if v0 == volts {
            return Some(k0);
        }
        let [v1, k1] = *self.points.get(n)?;
        Some(k0 + (volts - v0) / (v1 - v0) * (k1 - k0))
    }

    /// The volts at `kelvin`, for the simulator's sensor: the other way
    /// along the same lines, and an end's volts off that end.
    pub fn volts(&self, kelvin: f32) -> f32 {
        let n = self.points.partition_point(|[_, k]| *k < kelvin);
        let end = |p: Option<&[f32; 2]>| p.map_or(0.0, |[v, _]| *v);
        let (Some([v0, k0]), Some([v1, k1])) = (
            n.checked_sub(1).and_then(|n| self.points.get(n)),
            self.points.get(n),
        ) else {
            return end(if n == 0 {
                self.points.first()
            } else {
                self.points.last()
            });
        };
        v0 + (kelvin - k0) / (k1 - k0) * (v1 - v0)
    }

    /// The coldest and the warmest temperature it goes to.
    pub fn range(&self) -> (f32, f32) {
        let k = |p: Option<&[f32; 2]>| p.map_or(0.0, |[_, k]| *k);
        (k(self.points.first()), k(self.points.last()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Catalogue;

    const SMALL: &str = r#"
        name = "S"
        source = "a test"
        unit = "K"
        curve = [[2.0, 10.0], [1.0, 30.0], [0.5, 300.0]]
    "#;

    fn problem(from: &str, to: &str) -> String {
        assert!(SMALL.contains(from), "{from}");
        match Curve::parse("s.toml", &SMALL.replace(from, to)) {
            Err(Error::Catalogue { file, problem }) => {
                assert_eq!(file, "s.toml");
                problem
            }
            other => panic!("expected a catalogue error, got {other:?}"),
        }
    }

    #[test]
    fn a_point_a_line_between_and_nothing_off_the_ends() {
        let c = Curve::parse("s.toml", SMALL).unwrap();
        assert_eq!(c.kelvin(2.0), Some(10.0));
        assert_eq!(c.kelvin(1.0), Some(30.0));
        assert_eq!(c.kelvin(0.5), Some(300.0));
        assert_eq!(c.kelvin(1.5), Some(20.0));
        assert_eq!(c.kelvin(0.75), Some(165.0));
        // A wire that is off reads 0 V: hotter than the table's end.
        for off in [0.0, 0.499, 2.001, 10.0, -1.0] {
            assert_eq!(c.kelvin(off), None, "{off}");
        }
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(c.kelvin(bad), None, "{bad}");
        }
        assert_eq!(c.range(), (10.0, 300.0));
        assert_eq!((c.volts(20.0), c.volts(165.0)), (1.5, 0.75));
        assert_eq!((c.volts(4.0), c.volts(400.0)), (2.0, 0.5));
    }

    #[test]
    fn a_bad_file_is_refused_by_name() {
        for (from, to, want) in [
            ("[1.0, 30.0], [0.5, 300.0]", "", "at least two points"),
            ("[1.0, 30.0]", "[2.0, 30.0]", "point 2 has 2 V after 2 V"),
            ("[0.5, 300.0]", "[1.5, 300.0]", "point 3 has 1.5 V after 1"),
            ("[1.0, 30.0]", "[1.0, 9.0]", "point 2 has 9 K after 10 K"),
            ("[1.0, 30.0]", "[nan, 30.0]", "point 2 is not two finite"),
            ("[1.0, 30.0]", "[1.0, inf]", "point 2 is not two finite"),
            ("unit = \"K\"", "unit = \"°C\"", "`unit`: `°C` is not"),
            ("source = \"a test\"", "", "missing field `source`"),
            ("source", "sauce", "unknown field `sauce`"),
        ] {
            let p = problem(from, to);
            assert!(p.contains(want), "{to}: {p}");
        }
    }

    /// Each point of each built-in curve gives its own temperature, and a
    /// value half way between two is half way between theirs.
    #[test]
    fn the_built_in_curves_give_their_own_points() {
        let catalogue = Catalogue::builtin().unwrap();
        for (name, points, range) in [
            ("DT-500DRC-D", 125, (1.4, 380.0)),
            ("DT-500DRC-E1", 116, (1.4, 330.0)),
        ] {
            let c = catalogue.curve(name).unwrap();
            assert_eq!((c.points.len(), c.range()), (points, range), "{name}");
            for [v, k] in c.points.iter() {
                assert_eq!(c.kelvin(*v), Some(*k), "{name}");
                assert_eq!(c.volts(*k), *v, "{name}");
            }
            // There and back, between the points too.
            for tenths in 14..3300 {
                let k = tenths as f32 / 10.0;
                let back = c.kelvin(c.volts(k)).unwrap();
                assert!((back - k).abs() < 0.02, "{name}: {k} K, {back} K");
            }
            for p in c.points.windows(2) {
                let got = c.kelvin((p[0][0] + p[1][0]) / 2.0).unwrap();
                assert!(
                    (got - (p[0][1] + p[1][1]) / 2.0).abs() < 0.02,
                    "{name} {p:?}"
                );
            }
        }
        // As printed in the DRC-80's manual, table 3.2.
        let at = |name: &str, v| catalogue.curve(name).unwrap().kelvin(v);
        assert_eq!(at("DT-500DRC-E1", 1.8390), Some(15.0));
        assert_eq!(at("DT-500DRC-E1", 1.4922), Some(20.0));
        assert_eq!(at("DT-500DRC-E1", 0.9849), Some(77.35));
        assert_eq!(at("DT-500DRC-D", 1.7610), Some(15.0));
        assert_eq!(at("DT-500DRC-D", 1.4219), Some(20.0));
        assert_eq!(at("DT-500DRC-D", 0.37802), Some(300.0));
    }
}
