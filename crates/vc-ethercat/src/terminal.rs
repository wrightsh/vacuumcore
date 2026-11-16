//! The terminals Goal 1 knows, as plain data.
//!
//! Values from Beckhoff public documentation, confirmed on the bench with
//! `ethercat slaves -v` and `ethercat cstruct` (see `docs/target-setup.md`).
//! Goal 2 replaces these constants with a data-driven catalogue.

/// Beckhoff Automation's EtherCAT vendor ID.
pub const BECKHOFF: u32 = 0x0000_0002;

/// Direction of a sync manager, seen from the master.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Slave to master.
    Input,
    /// Master to slave.
    Output,
}

/// One object mapped into a PDO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PdoEntry {
    pub index: u16,
    pub subindex: u8,
    pub bit_length: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pdo {
    pub index: u16,
    pub entries: &'static [PdoEntry],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncManager {
    pub index: u8,
    pub direction: Direction,
    /// Enable the sync-manager watchdog. On output terminals this switches
    /// the outputs off when process data stops arriving.
    pub watchdog: bool,
    pub pdos: &'static [Pdo],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub name: &'static str,
    pub vendor_id: u32,
    pub product_code: u32,
    /// Process-data layout. Empty for terminals without process data.
    pub syncs: &'static [SyncManager],
}

impl Terminal {
    /// Every PDO entry in sync manager, PDO, entry order. For the 8-channel
    /// digital terminals this is channel 0 to channel 7.
    pub fn entries(&self) -> impl Iterator<Item = &'static PdoEntry> + use<> {
        self.syncs
            .iter()
            .flat_map(|sm| sm.pdos.iter())
            .flat_map(|pdo| pdo.entries.iter())
    }
}

/// EtherCAT coupler. No process data of its own.
pub static EK1100: Terminal = Terminal {
    name: "EK1100",
    vendor_id: BECKHOFF,
    product_code: 0x044c_2c52,
    syncs: &[],
};

/// 8-channel digital input, 24 V DC, 3 ms filter.
pub static EL1008: Terminal = Terminal {
    name: "EL1008",
    vendor_id: BECKHOFF,
    product_code: 0x03f0_3052,
    syncs: &EL1008_SYNCS,
};

/// 8-channel digital output, 24 V DC, 0.5 A.
pub static EL2008: Terminal = Terminal {
    name: "EL2008",
    vendor_id: BECKHOFF,
    product_code: 0x07d8_3052,
    syncs: &EL2008_SYNCS,
};

static EL1008_ENTRIES: [PdoEntry; 8] = channel_entries(0x6000);
static EL1008_PDOS: [Pdo; 8] = channel_pdos(0x1a00, &EL1008_ENTRIES);
static EL1008_SYNCS: [SyncManager; 1] = [SyncManager {
    index: 0,
    direction: Direction::Input,
    watchdog: false,
    pdos: &EL1008_PDOS,
}];

static EL2008_ENTRIES: [PdoEntry; 8] = channel_entries(0x7000);
static EL2008_PDOS: [Pdo; 8] = channel_pdos(0x1600, &EL2008_ENTRIES);
static EL2008_SYNCS: [SyncManager; 1] = [SyncManager {
    index: 0,
    direction: Direction::Output,
    watchdog: true,
    pdos: &EL2008_PDOS,
}];

/// One-bit entries `first + 0x10 * n`, subindex 1, for channels 0 to 7.
const fn channel_entries(first: u16) -> [PdoEntry; 8] {
    let mut entries = [PdoEntry {
        index: 0,
        subindex: 0,
        bit_length: 0,
    }; 8];
    let mut n = 0;
    while n < 8 {
        entries[n] = PdoEntry {
            index: first + 0x10 * n as u16,
            subindex: 1,
            bit_length: 1,
        };
        n += 1;
    }
    entries
}

/// PDOs `first + n`, each mapping the entry for channel n.
const fn channel_pdos(first: u16, entries: &'static [PdoEntry; 8]) -> [Pdo; 8] {
    let mut pdos = [Pdo {
        index: 0,
        entries: &[],
    }; 8];
    let mut n = 0;
    while n < 8 {
        pdos[n] = Pdo {
            index: first + n as u16,
            entries: std::slice::from_ref(&entries[n]),
        };
        n += 1;
    }
    pdos
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indices(t: &Terminal) -> Vec<(u16, u8, u8)> {
        t.entries()
            .map(|e| (e.index, e.subindex, e.bit_length))
            .collect()
    }

    #[test]
    fn el1008_layout_matches_cstruct() {
        assert_eq!(EL1008.syncs.len(), 1);
        let sm = EL1008.syncs[0];
        assert_eq!(
            (sm.index, sm.direction, sm.watchdog),
            (0, Direction::Input, false)
        );
        let pdos: Vec<u16> = sm.pdos.iter().map(|p| p.index).collect();
        assert_eq!(pdos, (0x1a00..=0x1a07).collect::<Vec<_>>());
        assert_eq!(
            indices(&EL1008),
            (0..8)
                .map(|n| (0x6000 + 0x10 * n, 1, 1))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn el2008_layout_matches_cstruct() {
        assert_eq!(EL2008.syncs.len(), 1);
        let sm = EL2008.syncs[0];
        assert_eq!(
            (sm.index, sm.direction, sm.watchdog),
            (0, Direction::Output, true)
        );
        let pdos: Vec<u16> = sm.pdos.iter().map(|p| p.index).collect();
        assert_eq!(pdos, (0x1600..=0x1607).collect::<Vec<_>>());
        assert_eq!(
            indices(&EL2008),
            (0..8)
                .map(|n| (0x7000 + 0x10 * n, 1, 1))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn identities() {
        for (t, code) in [
            (&EK1100, 0x044c_2c52),
            (&EL1008, 0x03f0_3052),
            (&EL2008, 0x07d8_3052),
        ] {
            assert_eq!(
                (t.vendor_id, t.product_code),
                (BECKHOFF, code),
                "{}",
                t.name
            );
        }
        assert_eq!(EK1100.entries().count(), 0);
    }
}
