use vc_api::BusState;

/// The master's view of the bus, as reported by `ecrt_master_state`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MasterState {
    pub slaves_responding: u32,
    /// Bitwise OR of the AL states of all responding slaves: INIT 1,
    /// PREOP 2, SAFEOP 4, OP 8.
    pub al_states: u8,
    pub link_up: bool,
}

/// How a domain's working counter compares with the expected value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WcState {
    /// No slave exchanged process data.
    #[default]
    Zero,
    /// Some, but not all, slaves exchanged process data.
    Incomplete,
    /// Every registered slave exchanged process data.
    Complete,
}

/// Combine master and domain state into what the panel shows.
pub fn bus_state(master: MasterState, wc: WcState) -> BusState {
    BusState {
        link_up: master.link_up,
        slaves_responding: u16::try_from(master.slaves_responding).unwrap_or(u16::MAX),
        al_states: master.al_states & 0x0f,
        wkc_ok: wc == WcState::Complete,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OP: MasterState = MasterState {
        slaves_responding: 3,
        al_states: 0x08,
        link_up: true,
    };

    #[test]
    fn running_bench_is_operational() {
        let s = bus_state(OP, WcState::Complete);
        assert!(s.is_operational());
        assert_eq!(s.slaves_responding, 3);
        assert_eq!(s.al_states, BusState::AL_OP);
    }

    #[test]
    fn anything_short_of_op_and_complete_is_not() {
        assert!(!bus_state(OP, WcState::Incomplete).is_operational());
        assert!(!bus_state(OP, WcState::Zero).is_operational());
        let preop = MasterState {
            al_states: 0x0a,
            ..OP
        };
        assert!(!bus_state(preop, WcState::Complete).is_operational());
        let unplugged = MasterState {
            link_up: false,
            slaves_responding: 0,
            al_states: 0,
        };
        let s = bus_state(unplugged, WcState::Zero);
        assert!(!s.is_operational());
        assert!(!s.link_up);
    }

    #[test]
    fn large_counts_saturate() {
        let many = MasterState {
            slaves_responding: 70_000,
            ..OP
        };
        assert_eq!(
            bus_state(many, WcState::Complete).slaves_responding,
            u16::MAX
        );
    }
}
