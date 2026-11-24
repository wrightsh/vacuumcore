/// Time on the EtherCAT bus, in nanoseconds since the cyclic task started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct BusTime(pub u64);

/// A span of bus time, in nanoseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Hash)]
pub struct BusDuration(pub u64);

impl BusTime {
    /// Time elapsed from `earlier` to `self`; zero if `earlier` is later.
    pub fn since(self, earlier: BusTime) -> BusDuration {
        BusDuration(self.0.saturating_sub(earlier.0))
    }
}

impl BusDuration {
    pub const ZERO: BusDuration = BusDuration(0);

    pub const fn from_millis(ms: u64) -> Self {
        BusDuration(ms.saturating_mul(1_000_000))
    }

    pub const fn as_nanos(self) -> u64 {
        self.0
    }

    pub fn as_secs_f32(self) -> f32 {
        self.0 as f32 / 1e9
    }
}
