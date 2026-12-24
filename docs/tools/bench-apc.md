<!-- Built by `cargo xtask device-docs` from the files of tools/bench/apc. Do not edit it: change those and build again. -->

# Bench: throttle valve

|  |  |
| --- | --- |
| Name | `bench-apc` |
| Bus file | [tools/bench/apc/bus.toml](../../tools/bench/apc/bus.toml) |
| Device file | [tools/bench/apc/devices.toml](../../tools/bench/apc/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.16.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`apc1`](#apc1) | [Throttle valve](../devices/throttle_valve.md) |  |

### `apc1`

[Throttle valve](../devices/throttle_valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `setpoint` | analog output | `ao.setpoint` | EL4002 at position 4, `ch1.value` | 0 to 1000 mTorr for raw 0 to 32767 |
| `pressure` | analog input | `ai.pressure` | EL3062 at position 3, `ch1.value` | 0 to 1000 mTorr for raw 0 to 32767 |
| `position` | analog input | `ai.position` | EL3062 at position 3, `ch2.value` | 0 to 100 % for raw 0 to 32767 |
| `open_output` | digital output | `relay.ch1` | EL2624 at position 5, `ch1` |  |
| `close_output` | digital output | `relay.ch2` | EL2624 at position 5, `ch2` |  |
| `open_input` | digital input | `di.ch2` | EL1008 at position 2, `ch2` |  |
| `closed_input` | digital input | `di.ch3` | EL1008 at position 2, `ch3` |  |

| Setting | Value |
| --- | --- |
| `full_scale` | 1000 |
| `tolerance_pct` | 5 |
| `min_tolerance` | 2 |
| `settle_ms` | 200 |
| `settle_timeout_ms` | 3000 |
| `deviation_ms` | 1000 |
| `travel_timeout_ms` | 1000 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` (default) |

`apc.set_pressure` takes 0 to 1000 mTorr.
