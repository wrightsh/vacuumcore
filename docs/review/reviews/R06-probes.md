# R06 diagnostics

Codex, 2026-12-31. Reproduction on a disposable copy of `54914ed` with R01 Linux tools. Use only the instrumentation below in a separate copy. Append the first test to the end of its file. Add each other test just before the closing brace of that file's inline tests module. Run `cargo test --locked -p vc-device -p vc-api --lib review_ -- --nocapture`. The shared diagnostic copy also reran R04's iterator test. These are observation probes. Their success only establishes execution.

| Probe | Input | Observed result |
|---|---|---|
| Zero volts | RIE log scales, valid | Ok 1e-6 below 0.1 true. UnderRange 0.0001 below 1 true |
| Zero volts | Same scales, invalid | Invalid, None, both false |
| Limits | Open at 400 ms, closed switch alone from 410 to 5000 ms | Open, position 0.0, no fault, open output true |
| Flow | One request at zero vs repeated every second, zero flow | At 12 s, SettleTimeout and zero output vs Settling with output 100 |
| Heat | Same cadence, PV 20, request 50, alarm false | At 12 s, SettleTimeout and RUN false vs Settling with RUN true |

All four diagnostics completed. The pressure test directly evaluates the predicate. The others use embedded test helpers, at 10 ms intervals. No physical diagnosis, full recipe or automatic retry source was assumed. See [R06](R06.md) and [F021–F023](../findings.md#f021).

## crates/vc-api/src/interlock.rs

```rust
#[test]
fn review_zero() {
    use vc_device::{Gauge, GaugeConfig, GaugeConversion, GaugeInputs};
    for (min, below) in [(1e-6, 0.1), (1e-4, 1.0)] {
        let mut g = Gauge::new(GaugeConfig {
            conversion: GaugeConversion::Log { volts_per_decade: 1.0, offset_v: 6.0 },
            min, max: 1000.0,
        });
        for valid in [true, false] {
            g.step(GaugeInputs { value: 0.0, valid });
            println!("{:?} below {below}: {}", g.status(), pressure_holds(&g.status(), None, Some(below)));
        }
    }
}
```

## crates/vc-device/src/throttle_valve.rs

```rust
#[test]
fn review_limits() {
    let mut v = ThrottleValve::new(CONFIG);
    run(&mut v, 0, 390, |_| mid(0.1), Some(C::Open));
    run(&mut v, 400, 400, |_| at(0.1,true,false), None);
    run(&mut v, 410, 5000, |_| at(0.1,false,true), None);
    println!("{:?}", v.status(ms(5000)));
}
```

## crates/vc-device/src/mfc.rs

```rust
#[test]
fn review_repeat() {
    for repeat in [false,true] {
        let mut device = Mfc::new(CONFIG);
        for t in (0..=12000).step_by(10) {
            let command = (t == 0 || (repeat && t % 1000 == 0)).then_some(MfcCommand::SetFlow(100.0));
            device.step(ms(t), flow(0.0), command);
        }
        println!("Mfc repeat={repeat} {:?}", device.status(ms(12000)));
    }
}
```

## crates/vc-device/src/temperature.rs

```rust
#[test]
fn review_repeat() {
    for repeat in [false,true] {
        let mut device = TemperatureController::new(CONFIG);
        for t in (0..=12000).step_by(10) {
            let command = (t == 0 || (repeat && t % 1000 == 0)).then_some(C::SetTemperature(50.0));
            device.step(ms(t), at(20.0), command);
        }
        println!("Temperature repeat={repeat} {:?}", device.status(ms(12000)));
    }
}
```
