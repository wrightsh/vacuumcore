use std::io::Write;
use std::time::Duration;

use anyhow::{Context, Result};
use vc_rt::Stopper;

/// On SIGINT (Ctrl-C), SIGTERM, SIGHUP, or SIGQUIT: run the shutdown
/// cycles so the last frames carry safe outputs, then exit. Without this
/// the process would die with outputs as they were, and only the terminal
/// watchdog would switch them off. SIGKILL cannot be caught; that case is
/// the watchdog's.
pub fn exit_on_signal(stopper: Stopper) -> Result<()> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM};

    let mut signals = signal_hook::iterator::Signals::new([SIGINT, SIGTERM, SIGHUP, SIGQUIT])
        .context("installing signal handlers")?;
    std::thread::Builder::new()
        .name("vc-signals".into())
        .spawn(move || {
            if let Some(number) = signals.forever().next() {
                let signal = signal_hook::low_level::signal_name(number).unwrap_or("signal");
                let message = if stopper.stop_and_wait(Duration::from_secs(1)) {
                    format!("signal {signal}: outputs switched off, exiting")
                } else {
                    format!(
                        "signal {signal}: the cyclic thread did not stop within 1 s; exiting, \
                         the terminal watchdog switches the outputs off"
                    )
                };
                // Not `eprintln!`: it panics when stderr is closed (a pipe
                // whose reader has gone), and this thread must reach `exit`.
                let _ = writeln!(std::io::stderr(), "{message}");
                std::process::exit(128 + number);
            }
        })
        .context("starting the signal thread")?;
    Ok(())
}
