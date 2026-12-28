use vc_api::{CycleStats, LATE_NS};

/// Delays are counted by the µs up to this, and those above it together.
const BUCKETS: usize = 1000;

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
    wakes: u64,
    latency_sum_ns: u128,
    late: [u64; LATE_NS.len()],
    /// How many delays there were of each µs.
    latencies: [u32; BUCKETS],
    /// The least bucket that no more than one wake-up in 1000 is above, and
    /// how many are. Kept from wake-up to wake-up, so that nothing has to
    /// look through the buckets.
    p999: usize,
    above: u64,
    works: u64,
    work_sum_ns: u128,
    work_max_ns: u64,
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
            wakes: 0,
            latency_sum_ns: 0,
            late: [0; LATE_NS.len()],
            latencies: [0; BUCKETS],
            p999: 0,
            above: 0,
            works: 0,
            work_sum_ns: 0,
            work_max_ns: 0,
        }
    }

    /// The task woke at `wake_ns`, scheduled for `deadline_ns`.
    pub fn record_wake(&mut self, wake_ns: u64, deadline_ns: u64) {
        self.record_latency(wake_ns.saturating_sub(deadline_ns));
        if let Some(last) = self.last_wake_ns {
            let period = wake_ns.saturating_sub(last);
            self.period_min_ns = self.period_min_ns.min(period);
            self.period_max_ns = self.period_max_ns.max(period);
            self.period_sum_ns += u128::from(period);
            self.periods += 1;
        }
        self.last_wake_ns = Some(wake_ns);
    }

    /// The deadlines since the last wake-up went by on purpose, so the next
    /// one does not end a period. Only the simulator's loop does that (D220).
    pub(crate) fn stood_still(&mut self) {
        self.last_wake_ns = None;
    }

    fn record_latency(&mut self, ns: u64) {
        self.latency_max_ns = self.latency_max_ns.max(ns);
        self.latency_sum_ns += u128::from(ns);
        self.wakes += 1;
        for (count, limit) in self.late.iter_mut().zip(LATE_NS) {
            *count += u64::from(ns > limit);
        }
        let bucket = usize::try_from(ns / 1000).map_or(BUCKETS - 1, |b| b.min(BUCKETS - 1));
        self.latencies[bucket] = self.latencies[bucket].saturating_add(1);
        self.above += u64::from(bucket > self.p999);
        let allowed = self.wakes / 1000;
        while self.above > allowed && self.p999 < BUCKETS - 1 {
            self.p999 += 1;
            self.above -= u64::from(self.latencies[self.p999]);
        }
        while self.p999 > 0 && self.above + u64::from(self.latencies[self.p999]) <= allowed {
            self.above += u64::from(self.latencies[self.p999]);
            self.p999 -= 1;
        }
    }

    /// The work of the cycle that woke last ended at `end_ns`.
    pub fn record_work(&mut self, end_ns: u64) {
        let Some(wake) = self.last_wake_ns else {
            return;
        };
        let work = end_ns.saturating_sub(wake);
        self.works += 1;
        self.work_sum_ns += u128::from(work);
        self.work_max_ns = self.work_max_ns.max(work);
    }

    /// `missed` whole cycle deadlines passed before the cycle's work ended.
    pub fn record_overruns(&mut self, missed: u64) {
        self.overruns += missed;
    }

    pub fn current(&self) -> CycleStats {
        let mean_of = |sum: u128, n: u64| {
            let mean = sum.checked_div(u128::from(n)).unwrap_or(0);
            u64::try_from(mean).unwrap_or(u64::MAX)
        };
        let (min, mean) = if self.periods == 0 {
            (0, 0)
        } else {
            let mean = mean_of(self.period_sum_ns, self.periods);
            (self.period_min_ns, mean)
        };
        CycleStats {
            nominal_period_ns: self.nominal_period_ns,
            period_min_ns: min,
            period_max_ns: self.period_max_ns,
            period_mean_ns: mean,
            latency_max_ns: self.latency_max_ns,
            overruns: self.overruns,
            latency_mean_ns: mean_of(self.latency_sum_ns, self.wakes),
            latency_p999_ns: match self.wakes {
                0 => 0,
                _ => (self.p999 as u64 + 1) * 1000,
            },
            late: self.late,
            work_mean_ns: mean_of(self.work_sum_ns, self.works),
            work_max_ns: self.work_max_ns,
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

    /// The spread, against sorting every delay: ones that grow, ones that
    /// shrink, and a few that are late or above the buckets.
    #[test]
    fn the_spread_of_the_delays() {
        let mut acc = StatsAccumulator::new(10_000_000);
        let mut all: Vec<u64> = Vec::new();
        for n in 0..20_000_u64 {
            let ns = match n {
                _ if n % 4001 == 4000 => 2_000_000,
                _ if n % 900 == 899 => 160_000 + n,
                ..8000 => 5_000 + n * 11,
                _ => 30_000 + (n * 7919) % 40_000,
            };
            let deadline = n * 10_000_000;
            acc.record_wake(deadline + ns, deadline);
            all.push(ns);
            if n % 1733 != 0 && n != 19_999 {
                continue;
            }
            let mut sorted = all.clone();
            sorted.sort_unstable();
            // At most one in 1000 is above it, and it is the least such µs.
            let at = sorted[sorted.len() - 1 - sorted.len() / 1000].min(999_999);
            let s = acc.current();
            assert_eq!(s.latency_p999_ns, (at / 1000 + 1) * 1000, "{n}");
            assert_eq!(
                s.latency_mean_ns,
                all.iter().sum::<u64>() / all.len() as u64
            );
            for (count, limit) in s.late.iter().zip(LATE_NS) {
                let over = all.iter().filter(|ns| **ns > limit).count();
                assert_eq!(*count, over as u64);
            }
        }
    }

    #[test]
    fn the_work_of_a_cycle() {
        let mut acc = StatsAccumulator::new(1000);
        acc.record_work(10);
        assert_eq!(acc.current().work_max_ns, 0, "no cycle has woken");
        for (wake, end) in [(5, 25), (1000, 1100), (2000, 2030)] {
            acc.record_wake(wake, wake);
            acc.record_work(end);
        }
        let s = acc.current();
        assert_eq!((s.work_mean_ns, s.work_max_ns), (50, 100));
    }

    #[test]
    fn early_wake_is_zero_latency() {
        let mut acc = StatsAccumulator::new(1000);
        acc.record_wake(990, 1000);
        assert_eq!(acc.current().latency_max_ns, 0);
    }
}
