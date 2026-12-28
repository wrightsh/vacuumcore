//! The plant's true values in words.

use vc_sim::{Part, PartKind, PlantDescription, PlantSnapshot, Seat, Truth};

/// A share from 0 to 1 that is one end, the other, or on its way.
fn between(share: f64, at_0: &str, at_1: &str, on_the_way: &str) -> String {
    if share <= 0.0 {
        at_0.to_owned()
    } else if share >= 1.0 {
        at_1.to_owned()
    } else {
        // Never "0 %" or "100 %": it is at neither end.
        let percent = (share * 100.0).round().clamp(1.0, 99.0);
        format!("{percent} % {on_the_way}")
    }
}

/// Three figures, and a power of ten for what is very small or large.
pub fn number(v: f64) -> String {
    let size = v.abs();
    if size == 0.0 {
        "0".to_owned()
    } else if !(1e-2..1e5).contains(&size) {
        format!("{v:.2e}")
    } else if size >= 99.95 {
        format!("{v:.0}")
    } else if size >= 9.995 {
        format!("{v:.1}")
    } else if size >= 0.9995 {
        format!("{v:.2}")
    } else if size >= 0.09995 {
        format!("{v:.3}")
    } else {
        format!("{v:.4}")
    }
}

fn with_unit(v: f64, unit: &str) -> String {
    format!("{} {unit}", number(v)).trim_end().to_owned()
}

/// A true value under its own name: `temperature 15.0 K`.
fn plain(truth: &Truth, v: f64) -> String {
    let text = with_unit(v, &truth.unit);
    format!("{} {text}", truth.name)
}

/// How part `n` really is, a line for each thing there is to say. Empty for a
/// part with no true value of its own.
pub fn truth(plant: &PlantDescription, now: &PlantSnapshot, n: usize) -> Vec<String> {
    let part = &plant.parts[n];
    let v = |k: usize| now.values.get(part.values.start + k).copied();
    let first = v(0).unwrap_or(0.0);
    match part.kind {
        PartKind::Valve => vec![between(first, "shut", "open", "open")],
        PartKind::Contactor => vec![between(first, "open", "closed", "closed")],
        PartKind::Actuator => vec![between(first, "at rest", "actuated", "of its way")],
        PartKind::Pump => vec![between(first, "stopped", "at full speed", "of full speed")],
        PartKind::ThrottleValve => vec![format!("{first:.0} % open")],
        PartKind::MatchCapacitor => vec![
            format!("at {first:.1} %"),
            format!("matched at {:.1} %", v(1).unwrap_or(0.0)),
        ],
        PartKind::Plasma if first > 0.0 => vec!["lit".to_owned()],
        PartKind::Plasma => match v(1) {
            Some(ms) if ms > 0.0 => vec![format!("dark, striking for {ms:.0} ms")],
            _ => vec!["dark".to_owned()],
        },
        PartKind::Gauge => measured(plant, now, n).into_iter().collect(),
        _ => {
            let truths = part.truths.iter().enumerate();
            truths
                .map(|(k, truth)| plain(truth, v(k).unwrap_or(0.0)))
                .collect()
        }
    }
}

/// The true pressure where gauge `n` is.
fn measured(plant: &PlantDescription, now: &PlantSnapshot, n: usize) -> Option<String> {
    let (owner, seat) = plant.parts[n].belongs_to?;
    let what = match seat {
        Seat::ForelineGauge => "foreline",
        _ => "pressure",
    };
    value(&plant.parts[owner], now, what)
}

/// The true value of `part` named `name`, with its unit.
pub fn value(part: &Part, now: &PlantSnapshot, name: &str) -> Option<String> {
    let k = part.truths.iter().position(|t| t.name == name)?;
    let v = now.values.get(part.values.start + k)?;
    Some(with_unit(*v, &part.truths[k].unit))
}

/// How much of a part's symbol is filled: the share that it is open, turning,
/// or on.
pub fn share(part: &Part, now: &PlantSnapshot) -> f32 {
    let values = now.values.get(part.values.clone()).unwrap_or(&[]);
    let first = values.first().copied().unwrap_or(0.0);
    let share = match part.kind {
        PartKind::ThrottleValve | PartKind::MatchCapacitor => first / 100.0,
        PartKind::Valve
        | PartKind::Contactor
        | PartKind::Actuator
        | PartKind::Pump
        | PartKind::Plasma => first,
        // Pumping, which it does only while it is cold.
        PartKind::CryoPump => f64::from(values.get(1).is_some_and(|speed| *speed > 0.0)),
        PartKind::Mfc | PartKind::GasLine | PartKind::Rf | PartKind::Drive => {
            f64::from(first > 0.0)
        }
        _ => 0.0,
    };
    share.clamp(0.0, 1.0) as f32
}

/// What a part of `kind` is called, one of them.
pub fn kind(kind: PartKind) -> &'static str {
    match kind {
        PartKind::Chamber => "Chamber",
        PartKind::Valve => "Valve",
        PartKind::Pump => "Turbo pump",
        PartKind::CryoPump => "Cryo pump",
        PartKind::Geneva => "Geneva indexer",
        PartKind::Drive => "Rotation drive",
        PartKind::ThrottleValve => "Throttle valve",
        PartKind::Mfc => "MFC",
        PartKind::GasLine => "Gas line",
        PartKind::Rf => "RF generator",
        PartKind::Match => "RF match",
        PartKind::MatchCapacitor => "Capacitor",
        PartKind::Plasma => "Plasma",
        PartKind::Gauge => "Gauge",
        PartKind::Contactor => "Contactor",
        PartKind::Instrument => "Serial instrument",
        PartKind::Actuator => "Actuator",
        PartKind::Link => "Linked input",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_never_said_to_be_at_an_end_it_has_not_reached() {
        let valve = |share| between(share, "shut", "open", "open");
        assert_eq!(valve(0.0), "shut");
        assert_eq!(valve(0.001), "1 % open");
        assert_eq!(valve(0.45), "45 % open");
        assert_eq!(valve(0.999), "99 % open");
        assert_eq!(valve(1.0), "open");
    }

    #[test]
    fn a_number_has_three_figures() {
        let texts = [0.0, 760.0, 12.34, 1.5, 0.0123, 1.23e-6, 1e6].map(number);
        assert_eq!(
            texts,
            ["0", "760", "12.3", "1.50", "0.0123", "1.23e-6", "1.00e6"]
        );
    }
}
