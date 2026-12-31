<!-- Built by `cargo xtask device-docs` from the files of tools/bench/trials. Do not edit it: change those and build again. -->

# Bench: trials by hand

|  |  |
| --- | --- |
| Name | `bench-trials` |
| Bus file | [tools/bench/trials/bus.toml](../../tools/bench/trials/bus.toml) |
| Device file | [tools/bench/trials/devices.toml](../../tools/bench/trials/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.20.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## By hand (`byhand`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`byhand.v1`](#byhandv1) | [Valve](../devices/valve.md) |  |
| [`byhand.mfc1`](#byhandmfc1) | [Mass flow controller (MFC)](../devices/mfc.md) |  |

### `byhand.v1`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch1` | EL2008 at position 1, `ch1` |  |
| `open_input` | digital input | `di.ch1` | EL1008 at position 2, `ch1` |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_timeout_ms` | 2000 |
| `close_travel_ms` | 300 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Flow for 20 s (`byhand.flow`) | `valve.open` until `open`; `valve.close` until `closed`; on abort: `valve.close` until `closed` |  |  |

### `byhand.mfc1`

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
| Flow for 20 s (`byhand.flow`) | `mfc.set_flow` 250 sccm until `controlling`; `mfc.set_flow` 0 sccm until `idle`; on abort: `mfc.set_flow` 0 sccm until `idle` |  | `setpoint`; `flow` |
