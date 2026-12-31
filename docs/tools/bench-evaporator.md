<!-- Built by `cargo xtask device-docs` from the files of tools/bench/evaporator. Do not edit it: change those and build again. -->

# Bench: evaporator devices

|  |  |
| --- | --- |
| Name | `bench-evaporator` |
| Bus file | [tools/bench/evaporator/bus.toml](../../tools/bench/evaporator/bus.toml) |
| Device file | [tools/bench/evaporator/devices.toml](../../tools/bench/evaporator/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.21.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`cryo`](#cryo) | [Cryo pump](../devices/cryo_pump.md) |  |
| [`crucible`](#crucible) | [Geneva indexer](../devices/geneva_indexer.md) |  |
| [`dome`](#dome) | [Rotation drive](../devices/rotation_drive.md) |  |

### `cryo`

[Cryo pump](../devices/cryo_pump.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `compressor` | digital output | `do.ch6` | EL2008 at position 1, `ch6` |  |
| `temperature` | analog input | `ai.ch1.value` | EL3062 at position 3, `ch1.value` | 0 to 10 V for raw 0 to 32767 |
| `running_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `curve` | `"DT-500DRC-E1"` |
| `cold_below_k` | 20 |
| `warm_above_k` | 25 |
| `cooldown_timeout_ms` | 10800000 |
| `warm_ms` | 3000 |
| `input_filter_ms` | 500 (default) |
| `on_fault` | `"hold"` |

A `temperature_above` or `temperature_below` from a recipe or a setting takes 1.4 to 330 K.

### `crucible`

[Geneva indexer](../devices/geneva_indexer.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `run` | digital output | `do.ch4` | EL2008 at position 1, `ch4` |  |
| `reverse` | digital output | `do.ch5` | EL2008 at position 1, `ch5` |  |
| `index_input` | digital input | `di.ch5` | EL1008 at position 2, `ch5` |  |
| `position_inputs` | digital input | `di.ch6` | EL1008 at position 2, `ch6` |  |
| `position_inputs` | digital input | `di.ch7` | EL1008 at position 2, `ch7` |  |
| `position_inputs` | digital input | `di.ch8` | EL1008 at position 2, `ch8` |  |

| Setting | Value |
| --- | --- |
| `codes` | `[1, 2, 3, 4, 5, 6]` |
| `forward_counts` | `"up"` (default) |
| `step_timeout_ms` | 10800000 |
| `leave_ms` | not given |
| `reverse_wait_ms` | 500 |
| `shortest` | `true` |
| `input_filter_ms` | 50 (default) |

`geneva.go` takes 1 to 6.

### `dome`

[Rotation drive](../devices/rotation_drive.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `speed` | analog output | `ao.speed` | EL4002 at position 4, `ch2.value` | 0 to 60 rpm for raw 0 to 32767 |
| `turn_input` | digital input | `di.ch1` | EL1008 at position 2, `ch1` |  |

| Setting | Value |
| --- | --- |
| `min_speed` | 7.5 |
| `start_timeout_ms` | 10800000 |
| `turn_timeout_ms` | 12000 |
| `stop_ms` | 3000 |
| `park_speed` | 7.5 |
| `input_filter_ms` | 50 (default) |

`drive.start` takes 7.5 to 60 rpm.
