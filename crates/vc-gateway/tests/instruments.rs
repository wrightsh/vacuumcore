//! An instrument lost and back, from the cyclic task to the command log
//! (Goal 17 step 17.7).

#![allow(clippy::unwrap_used)] // test helpers

use serde_json::Value;
use vc_api::{CycleStats, local};
use vc_config::{Catalogue, resolve};
use vc_gateway::log::Body;
use vc_gateway::{Gateway, Policy};
use vc_io::describe;
use vc_rt::CyclicTask;
use vc_sim::{InstrumentFault, SimBackend};

const BUS: &str = r#"
[[slave]]
position = 0
type = "EL6021"
name = "com"
port = { protocol = "modbus-rtu", baud = 9600, frame = "8E1" }

[[instrument]]
name = "tc_chuck"
port = "com"
address = 1
type = "E5CC"
param = { decimals = 1 }
"#;

#[test]
fn an_instrument_lost_and_back_is_logged() {
    let bus = resolve("bus.toml", BUS, &Catalogue::builtin().unwrap()).unwrap();
    let (client, mut core) = local::link(describe(&bus), 64);
    let mut task = CyclicTask::new(SimBackend::new(&bus, true), &bus, 100.0);
    task.set_events(core.take_events().unwrap());
    let mut gateway = Gateway::new(client, Policy::defaults(), "test", 100.0);
    let mut run = |task: &mut CyclicTask<SimBackend>, cycles: u32| {
        for _ in 0..cycles {
            core.exchange(|requests, snapshot, mut outcomes| {
                task.step(requests, CycleStats::default(), snapshot, &mut outcomes);
            });
        }
        gateway.poll();
        let entries = gateway.entries().iter();
        let lines = entries.filter(|e| matches!(e.body, Body::Instrument { .. }));
        lines
            .map(|e| serde_json::from_str(&e.to_json()).unwrap())
            .collect::<Vec<Value>>()
    };
    let silent = InstrumentFault {
        silent: true,
        ..InstrumentFault::default()
    };
    assert_eq!(run(&mut task, 300).len(), 0);
    task.backend_mut().set_instrument_fault(0, silent);
    assert_eq!(run(&mut task, 300).len(), 1);
    task.backend_mut()
        .set_instrument_fault(0, InstrumentFault::default());
    let lines = run(&mut task, 300);
    assert_eq!(lines.len(), 2);
    for (line, event) in lines.iter().zip(["lost", "back"]) {
        assert_eq!(line["kind"], "instrument");
        assert_eq!(line["event"], event);
        assert_eq!(line["target"], "tc_chuck");
        assert_eq!(line["port"], "com");
        assert!(line["timeouts"].as_u64().unwrap() >= 2);
    }
}
