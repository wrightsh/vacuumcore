use crate::Error;
use crate::terminal::{EK1100, EL1008, EL2008, Terminal};

/// What a slave reports about itself in its SII.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlaveIdentity {
    /// Ring position, counting from 0 at the master.
    pub position: u16,
    pub vendor_id: u32,
    pub product_code: u32,
}

impl SlaveIdentity {
    pub fn is(&self, terminal: &Terminal) -> bool {
        self.vendor_id == terminal.vendor_id && self.product_code == terminal.product_code
    }
}

/// Where the Goal 1 terminals sit on the bus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusLayout {
    pub el1008: u16,
    pub el2008: u16,
    /// Slaves that are neither a coupler nor one of the two terminals.
    /// They are left unconfigured.
    pub unknown: Vec<SlaveIdentity>,
}

/// Find the EL1008 and EL2008 by product code. Goal 1 requires exactly one
/// of each.
pub fn discover(slaves: &[SlaveIdentity]) -> Result<BusLayout, Error> {
    let known = [&EK1100, &EL1008, &EL2008];
    Ok(BusLayout {
        el1008: find_unique(slaves, &EL1008)?,
        el2008: find_unique(slaves, &EL2008)?,
        unknown: slaves
            .iter()
            .filter(|s| !known.iter().any(|t| s.is(t)))
            .copied()
            .collect(),
    })
}

fn find_unique(slaves: &[SlaveIdentity], terminal: &Terminal) -> Result<u16, Error> {
    let found: Vec<u16> = slaves
        .iter()
        .filter(|s| s.is(terminal))
        .map(|s| s.position)
        .collect();
    match found[..] {
        [position] => Ok(position),
        _ => Err(Error::TerminalCount {
            terminal: terminal.name,
            positions: found,
            slaves: slaves.len(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slave(position: u16, t: &Terminal) -> SlaveIdentity {
        SlaveIdentity {
            position,
            vendor_id: t.vendor_id,
            product_code: t.product_code,
        }
    }

    #[test]
    fn bench_layout() {
        let bus = [slave(0, &EK1100), slave(1, &EL1008), slave(2, &EL2008)];
        assert_eq!(
            discover(&bus).unwrap(),
            BusLayout {
                el1008: 1,
                el2008: 2,
                unknown: vec![],
            }
        );
    }

    #[test]
    fn order_does_not_matter_and_unknowns_are_listed() {
        let other = SlaveIdentity {
            position: 1,
            vendor_id: 0x99,
            product_code: 0x1234,
        };
        let bus = [slave(0, &EL2008), other, slave(2, &EL1008)];
        let layout = discover(&bus).unwrap();
        assert_eq!((layout.el1008, layout.el2008), (2, 0));
        assert_eq!(layout.unknown, [other]);
    }

    #[test]
    fn product_code_from_another_vendor_is_not_a_match() {
        let mut fake = slave(1, &EL1008);
        fake.vendor_id = 0x99;
        let bus = [slave(0, &EK1100), fake, slave(2, &EL2008)];
        assert!(matches!(
            discover(&bus),
            Err(Error::TerminalCount {
                terminal: "EL1008",
                ..
            })
        ));
    }

    #[test]
    fn missing_or_duplicate_terminals_are_errors() {
        let missing = [slave(0, &EK1100), slave(1, &EL2008)];
        let err = discover(&missing).unwrap_err();
        assert_eq!(
            err.to_string(),
            "expected exactly one EL1008 on the bus, found none (2 slaves on the bus)"
        );

        let twice = [slave(0, &EL1008), slave(1, &EL2008), slave(2, &EL2008)];
        let err = discover(&twice).unwrap_err();
        assert_eq!(
            err.to_string(),
            "expected exactly one EL2008 on the bus, found 2 at positions [1, 2] \
             (3 slaves on the bus)"
        );

        assert!(discover(&[]).is_err());
    }
}
