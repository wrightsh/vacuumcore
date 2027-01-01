# R03 simulator observations

Codex, 2026-12-31. [R03](R03.md) · [F013](../findings.md#f013) · [F014](../findings.md#f014)

Only in a disposable copy of `54914ed`, append the following instrumentation to [the gateway interlock test module](../../../crates/vc-gateway/tests/interlocks.rs). Run `cargo test --locked -p vc-gateway --test interlocks -- --nocapture --test-threads 1` with disposable HOME and separate target output. This rig uses SimBackend, a 64-entry local link, the demo device definition and manually stepped 100 Hz cycles. No GUI, live master, wall-clock scheduling or physical equipment is involved. The additional tests print observations so a successful exit means they ran. Compare the observations with the required properties below.

## Observations

All 14 existing tests and three probes completed, 3.23 s test time. The existing logout trip test has no intervening bus fault. For the first probe the release was sequence 2, cycle 33. Each row of the last probe started afresh with the gate already open, pressure high and a service override active.

| Consecutive missing exchanges starting on the release cycle | Release outcome in first probe | Override after 100 good cycles | Gate after 200 good cycles in trip probe | Trip count |
|---|---|---|---|---|
| 0 | Applied | Cleared | Closed | 1 |
| 1 | Rejected, NotExchanging | Active | Open | 0 |
| 2 | Rejected, NotExchanging | Active | Open | 0 |
| 3 | Rejected, NotExchanging | Cleared | Fault | 0 |

In the separate admission probe, automatic release was Denied(QueueFull), All off returned Err(QueueFull) and the latch was still active 100 cycles after draining began. Filling the ring without advancing the consumer establishes the boundary behaviour. It does not measure how often a person could reach that condition. No evidence of a field occurrence.

**Regression expectation.** The latch must cease to suppress eligible trips on loss of authority, including after brief communication gaps and queue pressure. Preserve the independent close interlock and distinguish Fault from physically closed. Define the required All off delivery bound separately. Convert these observations into assertions against the agreed behaviour when remediating.

## Instrumentation

```rust
#[test]
fn review_logout_exchange_boundary() {
    use vc_sim::{Fault, FaultKind, Target};
    for missed in 0..=3 {
        let mut r = rig("");
        let device = "chamber.v_gate";
        let on = r.latch(device, InterlockAction::Override);
        assert!(applied(r.run(&service(), on)));
        assert!(r.overridden(device));
        r.gateway.session_changed(&Session::nobody(), "logout");
        if missed > 0 {
            r.task
                .backend_mut()
                .set_fault(Fault {
                    target: Target::Bus,
                    kind: FaultKind::Lost,
                    value: None,
                })
                .unwrap();
            r.cycles(missed);
            r.task.backend_mut().clear_faults();
        }
        for _ in 0..100 {
            r.cycles(1);
        }
        eprintln!(
            "missed={missed} release={:?} active={}",
            r.gateway.records().back().unwrap().result,
            r.overridden(device)
        );
    }
}

#[test]
fn review_logout_admission() {
    let mut r = rig("");
    let device = "chamber.v_gate";
    let on = r.latch(device, InterlockAction::Override);
    assert!(applied(r.run(&service(), on)));
    for _ in 0..64 {
        let c = r.device("chamber.v_o2", DeviceCommand::Close);
        r.gateway.submit(&service(), None, c).unwrap();
    }
    r.gateway.session_changed(&Session::nobody(), "logout");
    eprintln!(
        "automatic release: {:?}",
        r.gateway.records().back().unwrap().result
    );
    eprintln!(
        "all off: {:?}",
        r.gateway.submit(&Session::nobody(), None, Command::AllOff)
    );
    for _ in 0..100 {
        r.cycles(1);
    }
    eprintln!("active after drain: {}", r.overridden(device));
}

#[test]
fn review_logout_trip() {
    use vc_sim::{Fault, FaultKind, Target};
    for missed in 0..=3 {
        let mut r = tripping("");
        r.open_and_wait(GATE);
        let on = r.latch(GATE, InterlockAction::Override);
        assert!(applied(r.run(&service(), on)));
        r.chamber(HIGH);
        r.cycles(20);
        assert_eq!(r.valve(GATE), ValveState::Open);
        r.gateway.session_changed(&Session::nobody(), "logout");
        if missed > 0 {
            r.task
                .backend_mut()
                .set_fault(Fault {
                    target: Target::Bus,
                    kind: FaultKind::Lost,
                    value: None,
                })
                .unwrap();
            r.cycles(missed);
            r.task.backend_mut().clear_faults();
        }
        for _ in 0..200 {
            r.cycles(1);
        }
        eprintln!(
            "missed={missed} active={} state={:?} trips={}",
            r.overridden(GATE),
            r.valve(GATE),
            r.trips().len()
        );
    }
}
```
