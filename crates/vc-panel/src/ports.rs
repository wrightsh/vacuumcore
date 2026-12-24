//! The serial ports and the instruments on them (Goal 17), in words: for
//! each, whether it answers, and what has gone wrong since the start.

use vc_api::{InstrumentLink, InstrumentStatus, IoDescription, PortCounters, Snapshot};

/// What a port's row says of the instruments behind it, and whether all is
/// well.
pub(crate) fn port_state(
    description: &IoDescription,
    snapshot: &Snapshot,
    port: usize,
) -> (String, bool) {
    let slave = description.ports.get(port).map(|p| p.slave);
    let slave = slave.and_then(|s| snapshot.slaves.get(s));
    if !slave.is_some_and(|s| s.operational) {
        return ("Terminal not operational".to_owned(), false);
    }
    if snapshot.ports.get(port).is_none_or(|c| c.inits == 0) {
        return ("Starting".to_owned(), false);
    }
    let links = description.instruments.iter().zip(&snapshot.instruments);
    let (mut answering, mut all) = (0, 0);
    for (_, status) in links.filter(|(i, _)| i.port == port) {
        all += 1;
        answering += usize::from(status.link == InstrumentLink::Answering);
    }
    (format!("{answering} of {all} answering"), answering == all)
}

pub(crate) fn link_text(link: InstrumentLink) -> &'static str {
    match link {
        InstrumentLink::Starting => "Starting",
        InstrumentLink::Answering => "Answering",
        InstrumentLink::Lost => "Lost",
    }
}

/// The time between the last two answers. Nothing for an instrument that
/// does not answer, where it would be an old one.
pub(crate) fn round_text(status: &InstrumentStatus) -> String {
    if status.link != InstrumentLink::Answering || status.round.as_nanos() == 0 {
        return "—".to_owned();
    }
    format!("{} ms", status.round.as_nanos() / 1_000_000)
}

/// "3 (address 2, other 1)": the requests it refused, by the reason it gave.
pub(crate) fn refused_text(exceptions: &[u32; 5]) -> String {
    let names = ["function", "address", "value", "failure", "other"];
    let total = exceptions.iter().fold(0u32, |a, n| a.saturating_add(*n));
    if total == 0 {
        return "0".to_owned();
    }
    let given: Vec<String> = names
        .iter()
        .zip(exceptions)
        .filter(|(_, n)| **n > 0)
        .map(|(name, n)| format!("{name} {n}"))
        .collect();
    format!("{total} ({})", given.join(", "))
}

/// The errors a port has counted, under their titles.
pub(crate) fn port_errors(c: &PortCounters) -> [(&'static str, u32); 6] {
    [
        ("Terminal timeouts", c.timeouts),
        ("Parity", c.parity),
        ("Framing", c.framing),
        ("Overrun", c.overrun),
        ("Buffer full", c.buffer_full),
        ("Bad length", c.bad_length),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_requests_are_told_apart_by_reason() {
        assert_eq!(refused_text(&[0; 5]), "0");
        assert_eq!(refused_text(&[0, 2, 0, 0, 1]), "3 (address 2, other 1)");
    }

    #[test]
    fn the_round_of_a_lost_instrument_is_not_shown() {
        let mut s = InstrumentStatus {
            link: InstrumentLink::Answering,
            round: vc_device::BusDuration::from_millis(120),
            ..InstrumentStatus::default()
        };
        assert_eq!(round_text(&s), "120 ms");
        s.link = InstrumentLink::Lost;
        assert_eq!(round_text(&s), "—");
    }
}
