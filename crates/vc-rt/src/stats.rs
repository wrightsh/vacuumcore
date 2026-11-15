use vc_api::CycleStats;

/// Accumulates cycle timing from wake-up times. Fixed size, no allocation.
///
/// Times are nanoseconds on a monotonic clock from any fixed origin.
#[derive(Clone, Debug)]
pub struct StatsAccumulator {
    nominal_period_ns: u64,
    last_wake_ns: Option<u64>,
    period_min_ns: u64,
    period_max_ns: u64,
    period_sum_ns: u128,
    periods: u64,
    latency_max_ns: u64,
    overruns: u64,
}

impl StatsAccumulator {
    pub fn new(nominal_period_ns: u64) -> Self {
        Self {
            nominal_period_ns,
            last_wake_ns: None,
            period_min_ns: u64::MAX,
            period_max_ns: 0,
            period_sum_ns: 0,
            periods: 0,
            latency_max_ns: 0,
            overruns: 0,
        }
    }

    /// The task woke at `wake_ns`, scheduled for `deadline_ns`.
    pub fn record_wake(&mut self, wake_ns: u64, deadline_ns: u64) {
        self.latency_max_ns = self.latency_max_ns.max(wake_ns.saturating_sub(deadline_ns));
        if let Some(last) = self.last_wake_ns {
            let period = wake_ns.saturating_sub(last);
            self.period_min_ns = self.period_min_ns.min(period);
            self.period_max_ns = self.period_max_ns.max(period);
            self.period_sum_ns += u128::from(period);
            self.periods += 1;
        }
        self.last_wake_ns = Some(wake_ns);
    }

    /// `missed` whole cycle deadlines passed before the cycle's work ended.
    pub fn record_overruns(&mut self, missed: u64) {
        self.overruns += missed;
    }

    pub fn current(&self) -> CycleStats {
        let (min, mean) = if self.periods == 0 {
            (0, 0)
        } else {
            let mean = self.period_sum_ns / u128::from(self.periods);
            (self.period_min_ns, u64::try_from(mean).unwrap_or(u64::MAX))
        };
        CycleStats {
            nominal_period_ns: self.nominal_period_ns,
            period_min_ns: min,
            period_max_ns: self.period_max_ns,
            period_mean_ns: mean,
            latency_max_ns: self.latency_max_ns,
            overruns: self.overruns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty() {
        let s = StatsAccumulator::new(10_000_000).current();
        assert_eq!(
            s,
            CycleStats {
                nominal_period_ns: 10_000_000,
                ..CycleStats::default()
            }
        );
    }

    #[test]
    fn periods_latency_overruns() {
        let mut acc = StatsAccumulator::new(1000);
        // Deadlines 0, 1000, 2000, 3000; wake late by 5, 50, 0, 20.
        for (wake, deadline) in [(5, 0), (1050, 1000), (2000, 2000), (3020, 3000)] {
            acc.record_wake(wake, deadline);
        }
        acc.record_overruns(2);
        let s = acc.current();
        assert_eq!(s.period_min_ns, 950);
        assert_eq!(s.period_max_ns, 1045);
        assert_eq!(s.period_mean_ns, (1045 + 950 + 1020) / 3);
        assert_eq!(s.latency_max_ns, 50);
        assert_eq!(s.overruns, 2);
    }

    #[test]
    fn early_wake_is_zero_latency() {
        let mut acc = StatsAccumulator::new(1000);
        acc.record_wake(990, 1000);
        assert_eq!(acc.current().latency_max_ns, 0);
    }
}
