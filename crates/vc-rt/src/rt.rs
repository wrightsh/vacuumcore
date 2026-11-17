//! Real-time setup for the cyclic thread, and the clock it sleeps on.
//!
//! This is the one module of `vc-rt` that uses `unsafe`: the Linux calls
//! for memory locking, scheduling, CPU affinity, and absolute sleeps have
//! no safe wrapper in `std`. On other systems the clock falls back to
//! `std` and asking for any real-time setting is an error.

use std::fmt;
use std::io;

/// What to ask the operating system for. The default asks for nothing, so
/// development machines and tests run as ordinary threads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RtConfig {
    /// Run the cyclic thread under `SCHED_FIFO` at this priority (1–99).
    pub priority: Option<u8>,
    /// Pin the cyclic thread to this CPU, normally an isolated one.
    pub cpu: Option<usize>,
    /// Lock all current and future memory of the process (`mlockall`).
    pub lock_memory: bool,
    /// Hold `/dev/cpu_dma_latency` at 0 so CPUs stay out of deep idle
    /// states. Unlike the others, failing to get this is a warning.
    pub cpu_dma_latency: bool,
}

impl RtConfig {
    /// Priority used on the target. Above the kernel's threaded interrupt
    /// handlers (50), below the `cyclictest` baseline (90).
    pub const TARGET_PRIORITY: u8 = 80;

    /// Everything on, for the target machine, pinned to `cpu`.
    pub fn target(cpu: usize) -> Self {
        Self {
            priority: Some(Self::TARGET_PRIORITY),
            cpu: Some(cpu),
            lock_memory: true,
            cpu_dma_latency: true,
        }
    }
}

/// What was actually set up, for the status bar and logs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RtStatus {
    pub priority: Option<u8>,
    pub cpu: Option<usize>,
    pub memory_locked: bool,
    pub cpu_dma_latency: bool,
    /// Settings that were asked for and not obtained, with the reason.
    pub warnings: Vec<String>,
}

impl fmt::Display for RtStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        if let Some(priority) = self.priority {
            parts.push(format!("FIFO {priority}"));
        }
        if let Some(cpu) = self.cpu {
            parts.push(format!("CPU {cpu}"));
        }
        if self.memory_locked {
            parts.push("memory locked".to_owned());
        }
        if self.cpu_dma_latency {
            parts.push("C-states held".to_owned());
        }
        if parts.is_empty() {
            f.write_str("not real-time")
        } else {
            f.write_str(&parts.join(", "))
        }
    }
}

/// Keeps `/dev/cpu_dma_latency` at 0 for as long as it lives.
#[derive(Debug)]
pub(crate) struct DmaLatency(#[allow(dead_code)] std::fs::File);

impl DmaLatency {
    pub(crate) fn request() -> io::Result<Self> {
        use std::io::Write;

        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/cpu_dma_latency")?;
        // The kernel reads a native-endian i32 of microseconds and holds
        // the request until the file is closed.
        file.write_all(&0i32.to_ne_bytes())?;
        Ok(Self(file))
    }
}

/// Touch every page of a stretch of stack below the caller, so the cyclic
/// loop does not take its first page faults while running.
#[inline(never)]
pub(crate) fn prefault_stack() {
    const BYTES: usize = 256 * 1024;
    const PAGE: usize = 4096;
    let mut stack = [0u8; BYTES];
    for byte in stack.iter_mut().step_by(PAGE) {
        *byte = 1;
    }
    std::hint::black_box(&mut stack);
}

fn context(what: impl fmt::Display, hint: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{what}: {e} ({hint})"))
}

/// Lock all current and future memory of the process.
pub(crate) fn lock_memory() -> io::Result<()> {
    os::lock_memory().map_err(|e| {
        context(
            "locking memory",
            "is `memlock unlimited` set for group vacuumcore?",
            e,
        )
    })
}

/// Apply `config`'s per-thread settings to the calling thread: affinity
/// first, then scheduling class, then pre-fault the stack.
pub(crate) fn enter(config: &RtConfig) -> io::Result<()> {
    if let Some(cpu) = config.cpu {
        os::pin_to_cpu(cpu)
            .map_err(|e| context(format!("pinning to CPU {cpu}"), "does that CPU exist?", e))?;
    }
    if let Some(priority) = config.priority {
        os::set_fifo(priority).map_err(|e| {
            context(
                format!("setting SCHED_FIFO priority {priority}"),
                "is `rtprio` set for group vacuumcore?",
                e,
            )
        })?;
    }
    prefault_stack();
    Ok(())
}

pub(crate) use os::{now_ns, sleep_until};

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod os {
    use std::io;

    fn check(rc: libc::c_int) -> io::Result<()> {
        if rc == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub(super) fn lock_memory() -> io::Result<()> {
        // SAFETY: `mlockall` takes only flags and touches no memory of ours.
        check(unsafe { libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) })
    }

    pub(super) fn pin_to_cpu(cpu: usize) -> io::Result<()> {
        if cpu >= libc::CPU_SETSIZE as usize {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // SAFETY: `cpu_set_t` is a plain bit mask for which all-zero is a
        // valid (empty) value.
        let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        // SAFETY: `cpu` is below `CPU_SETSIZE`, checked above, so the bit
        // is inside `set`.
        unsafe { libc::CPU_SET(cpu, &mut set) };
        // SAFETY: `set` is a valid mask of the size passed. Thread id 0 is
        // the calling thread.
        check(unsafe { libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &set) })
    }

    pub(super) fn set_fifo(priority: u8) -> io::Result<()> {
        let param = libc::sched_param {
            sched_priority: priority.into(),
        };
        // SAFETY: `param` is a valid `sched_param`. On Linux, pid 0 is the
        // calling thread, not the whole process.
        check(unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO, &param) })
    }

    /// Nanoseconds on `CLOCK_MONOTONIC`.
    pub(crate) fn now_ns() -> u64 {
        // SAFETY: all-zero is a valid `timespec`.
        let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
        // SAFETY: `ts` is a valid place to write one `timespec`.
        // `CLOCK_MONOTONIC` always exists, so the call cannot fail.
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
        (ts.tv_sec as u64) * 1_000_000_000 + ts.tv_nsec as u64
    }

    /// Sleep until `deadline_ns` on `CLOCK_MONOTONIC`. Returns at once if
    /// it has passed. Does not allocate.
    pub(crate) fn sleep_until(deadline_ns: u64) {
        // SAFETY: all-zero is a valid `timespec`.
        let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
        ts.tv_sec = (deadline_ns / 1_000_000_000) as libc::time_t;
        ts.tv_nsec = (deadline_ns % 1_000_000_000) as libc::c_long;
        loop {
            // SAFETY: `ts` is a valid `timespec`; with `TIMER_ABSTIME` the
            // remaining-time pointer is unused and may be null.
            let rc = unsafe {
                libc::clock_nanosleep(
                    libc::CLOCK_MONOTONIC,
                    libc::TIMER_ABSTIME,
                    &ts,
                    std::ptr::null_mut(),
                )
            };
            // A signal interrupted the sleep: the deadline is absolute, so
            // just sleep again. Any other result ends the wait.
            if rc != libc::EINTR {
                break;
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod os {
    use std::io;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    fn unsupported() -> io::Error {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "real-time setup is implemented for Linux only",
        )
    }

    pub(super) fn lock_memory() -> io::Result<()> {
        Err(unsupported())
    }

    pub(super) fn pin_to_cpu(_cpu: usize) -> io::Result<()> {
        Err(unsupported())
    }

    pub(super) fn set_fifo(_priority: u8) -> io::Result<()> {
        Err(unsupported())
    }

    fn epoch() -> Instant {
        static EPOCH: OnceLock<Instant> = OnceLock::new();
        *EPOCH.get_or_init(Instant::now)
    }

    /// Nanoseconds on a monotonic clock.
    pub(crate) fn now_ns() -> u64 {
        u64::try_from(epoch().elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    /// Sleep until `deadline_ns` on the clock of [`now_ns`].
    pub(crate) fn sleep_until(deadline_ns: u64) {
        let now = now_ns();
        if deadline_ns > now {
            std::thread::sleep(Duration::from_nanos(deadline_ns - now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_is_monotonic_and_sleep_reaches_the_deadline() {
        let start = now_ns();
        let deadline = start + 5_000_000;
        sleep_until(deadline);
        let woke = now_ns();
        assert!(woke >= deadline, "woke {} ns early", deadline - woke);
        // A deadline in the past returns at once.
        sleep_until(start);
        assert!(now_ns() - woke < 5_000_000);
    }

    #[test]
    fn nothing_asked_nothing_done() {
        assert_eq!(RtConfig::default().priority, None);
        enter(&RtConfig::default()).unwrap();
        assert_eq!(RtStatus::default().to_string(), "not real-time");
    }

    #[test]
    fn target_config_and_status_text() {
        let config = RtConfig::target(3);
        assert_eq!((config.priority, config.cpu), (Some(80), Some(3)));
        assert!(config.lock_memory && config.cpu_dma_latency);
        let status = RtStatus {
            priority: Some(80),
            cpu: Some(3),
            memory_locked: true,
            cpu_dma_latency: false,
            warnings: Vec::new(),
        };
        assert_eq!(status.to_string(), "FIFO 80, CPU 3, memory locked");
    }

    #[test]
    fn a_cpu_that_does_not_exist_is_an_error_with_a_hint() {
        let config = RtConfig {
            cpu: Some(100_000),
            ..RtConfig::default()
        };
        let err = enter(&config).unwrap_err().to_string();
        assert!(err.starts_with("pinning to CPU 100000"), "{err}");
    }
}
