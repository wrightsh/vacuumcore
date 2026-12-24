<!-- Built by `cargo xtask device-docs` from the files of tools/bench/small-tool. Do not edit it: change those and build again. -->

# Bench as a small tool

|  |  |
| --- | --- |
| Name | `bench-small-tool` |
| Bus file | [tools/bench/mfc/bus.toml](../../tools/bench/mfc/bus.toml) |
| Device file | [tools/bench/small-tool/devices.toml](../../tools/bench/small-tool/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.16.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Bench (`bench`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`bench.v1`](#benchv1) | [Valve](../devices/valve.md) |  |
| [`bench.v2`](#benchv2) | [Valve](../devices/valve.md) |  |
| [`bench.g1`](#benchg1) | [Gauge](../devices/gauge.md) |  |
| [`bench.mfc1`](#benchmfc1) | [Mass flow controller (MFC)](../devices/mfc.md) |  |
| [`bench.tmp1`](#benchtmp1) | [Turbo pump](../devices/turbo_pump.md) |  |

### `bench.v1`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch1` | EL2008 at position 1, `ch1` |  |
| `open_input` | digital input | `di.ch2` | EL1008 at position 2, `ch2` |  |
| `closed_input` | digital input | `di.ch3` | EL1008 at position 2, `ch3` |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_timeout_ms` | 2000 |
| `close_timeout_ms` | 2000 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

### `bench.v2`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch5` | EL2008 at position 1, `ch5` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 300 |
| `close_travel_ms` | 300 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Exercise once (`bench.exercise`) | `valve.open` until `open`; `valve.close` until `closed` |  |  |
| Cycle forever (`bench.cycle`) | `valve.open` until `open`; `valve.close` until `closed` |  |  |
| Flow off, v2 closed (`bench.rest`) | `valve.close` until `closed` |  |  |
| Recipe, repeating (`bench.recipe`) | `valve.open` until `open`; `valve.close` until `closed` |  |  |
| Hold every 10 s (`bench.hold_cycle`) | `valve.open` until `open`; `valve.close` until `closed`; on abort: `valve.close` until `closed` |  |  |
| Flow check (`bench.flow_check`) | `valve.open` until `open`; `valve.close` until `closed` |  |  |

### `bench.g1`

[Gauge](../devices/gauge.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `input` | analog input | `ai.ch2.value` | EL3062 at position 3, `ch2.value` | 0 to 10 V for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `conversion` | `"log"` |
| `volts_per_decade` | 1 |
| `offset_v` | 6 |
| `min` | 0.0001 |
| `max` | 100 |
| `unit` | `"mbar"` |

An `above` or `below` from a recipe or a setting takes 0.0001 to 100 mbar.

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Recipe, repeating (`bench.recipe`) |  |  | `pressure` |
| Flow check (`bench.flow_check`) |  |  | `pressure`; result `pressure_rate` from `pressure` |

### `bench.mfc1`

[Mass flow controller (MFC)](../devices/mfc.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `setpoint` | analog output | `ao.flow` | EL4002 at position 4, `ch1.value` | 0 to 500 sccm for raw 0 to 32767 |
| `flow` | analog input | `ai.flow` | EL3062 at position 3, `ch1.value` | 0 to 500 sccm for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `full_scale` | 500 |
| `tolerance_pct` | 2 |
| `settle_ms` | 200 |
| `settle_timeout_ms` | 3000 |
| `deviation_ms` | 1000 |
| `on_fault` | `"zero"` |
| `unit` | `"sccm"` (default) |

`mfc.set_flow` takes 0 to 500 sccm.

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Exercise once (`bench.exercise`) | `mfc.set_flow` 100 sccm until `controlling`; `mfc.set_flow` 0 sccm until `idle` |  |  |
| Cycle forever (`bench.cycle`) | `mfc.set_flow` 100 sccm until `controlling`; `mfc.set_flow` 200 sccm until `controlling` |  |  |
| Flow off, v2 closed (`bench.rest`) | `mfc.set_flow` 0 sccm until `idle` |  |  |
| Recipe, repeating (`bench.recipe`) | `mfc.set_flow` recipe `flow` until `controlling` |  | `setpoint`; `flow` |
| Hold every 10 s (`bench.hold_cycle`) | `mfc.set_flow` 100 sccm until `controlling`; `mfc.set_flow` 0 sccm until `idle`; on abort: `mfc.set_flow` 0 sccm until `idle` | `controlling` |  |
| Flow check (`bench.flow_check`) | `mfc.set_flow` setting `check_flow` until `controlling`; `mfc.set_flow` 0 sccm until `idle` |  | `setpoint`; `flow`; result `flow_drift` from `flow` |

### `bench.tmp1`

[Turbo pump](../devices/turbo_pump.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch4` | EL2008 at position 1, `ch4` |  |
| `at_speed_input` | digital input | `di.ch6` | EL1008 at position 2, `ch6` |  |
| `accelerating_input` | digital input | `di.ch7` | EL1008 at position 2, `ch7` |  |

| Setting | Value |
| --- | --- |
| `accel_timeout_ms` | 5000 |
| `rundown_ms` | 2000 |
| `on_fault` | `"off"` |
| `input_filter_ms` | 50 (default) |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Turbo up and down (`bench.spin`) | `turbo.start` until `at_speed`; `turbo.stop` until `stopped` |  |  |
