use vc_api::goal1::local::CoreEnd;
use vc_io::goal1::IoBackend;

use super::CyclicTask;
pub use crate::runner::RunnerHandle;
use crate::runner::{RunnerConfig, spawn_loop};

/// Start the Goal 1 cyclic task on its own thread.
pub fn spawn<B>(
    backend: B,
    mut link: CoreEnd,
    config: RunnerConfig,
) -> std::io::Result<RunnerHandle>
where
    B: IoBackend + Send + 'static,
{
    let mut task = CyclicTask::new(backend);
    spawn_loop(config, move |shutdown, timing| {
        let snapshot = if shutdown {
            task.shutdown_step(timing)
        } else {
            task.step(std::iter::from_fn(|| link.try_recv()), timing)
        };
        link.publish(snapshot);
    })
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use vc_api::OutputMode;
    use vc_api::goal1::{Command, Snapshot, local};
    use vc_io::goal1::{SimBackend, SimConfig};

    use crate::RunnerConfig;

    use super::*;

    fn wait_for(client: &mut local::ClientEnd, what: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let give_up = Instant::now() + Duration::from_secs(5);
        loop {
            let s = client.latest();
            if what(&s) {
                return s;
            }
            assert!(Instant::now() < give_up, "timed out; last snapshot {s:?}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn runs_commands_and_shuts_outputs_off() {
        let (mut client, core) = local::link(16);
        let sim = SimBackend::new(SimConfig {
            loopback: true,
            ..SimConfig::default()
        });
        let config = RunnerConfig {
            period: Duration::from_millis(1),
            shutdown_cycles: 2,
        };
        let runner = spawn(sim, core, config).unwrap();

        client
            .send(Command::SetOutputMode {
                channel: 2,
                mode: OutputMode::Manual { on: true },
            })
            .unwrap();
        let s = wait_for(&mut client, |s| s.inputs == 0b100);
        assert_eq!(s.outputs, 0b100);
        assert_eq!(s.timing.nominal_period_ns, 1_000_000);
        assert!(s.bus.is_operational());

        let before_stop = client.latest().cycle;
        runner.stop().unwrap();
        let last = client.latest();
        assert_eq!(last.outputs, 0);
        assert_eq!(last.modes, [OutputMode::Manual { on: false }; 8]);
        assert!(last.cycle >= before_stop + 2);
    }

    #[test]
    fn dropping_the_handle_stops_the_thread() {
        let (mut client, core) = local::link(4);
        let runner = spawn(
            SimBackend::new(SimConfig::default()),
            core,
            RunnerConfig {
                period: Duration::from_millis(1),
                shutdown_cycles: 1,
            },
        )
        .unwrap();
        client
            .send(Command::SetOutputMode {
                channel: 0,
                mode: OutputMode::Manual { on: true },
            })
            .unwrap();
        wait_for(&mut client, |s| s.outputs == 1);
        drop(runner);
        assert_eq!(client.latest().outputs, 0);
    }
}
