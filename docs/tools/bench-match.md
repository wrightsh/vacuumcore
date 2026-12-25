<!-- Built by `cargo xtask device-docs` from the files of tools/bench/match. Do not edit it: change those and build again. -->

# Bench: RF match

|  |  |
| --- | --- |
| Name | `bench-match` |
| Bus file | [tools/bench/match/bus.toml](../../tools/bench/match/bus.toml) |
| Device file | [tools/bench/match/devices.toml](../../tools/bench/match/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.16.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`match1`](#match1) | [RF match](../devices/rf_match.md) |  |

### `match1`

[RF match](../devices/rf_match.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `hold` | digital output | `relay.ch1` | EL2624 at position 5, `ch1` |  |
| `load_setpoint` | analog output | `ao.load` | EL4002 at position 4, `ch1.value` | 0 to 100 % for raw 0 to 32767 |
| `tune_setpoint` | analog output | `ao.tune` | EL4002 at position 4, `ch2.value` | 0 to 100 % for raw 0 to 32767 |
| `load_position` | analog input | `ai.load` | EL3062 at position 3, `ch1.value` | 0 to 100 % for raw 0 to 32767 |
| `tune_position` | analog input | `ai.tune` | EL3062 at position 3, `ch2.value` | 0 to 100 % for raw 0 to 32767 |
| `tuning` | digital input | `di.ch3` | EL1008 at position 2, `ch3` |  |
| `failed` | digital input | `di.ch2` | EL1008 at position 2, `ch2` |  |
| `dc_bias` | analog input | not wired |  |  |
| `mag_error` | analog input | not wired |  |  |
| `phase_error` | analog input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `active_low` | not given |
| `load_preset` | 40 |
| `tune_preset` | 60 |
| `tolerance` | 2 |
| `move_timeout_ms` | 5000 |
| `deviation_ms` | 1000 |
| `input_filter_ms` | 50 (default) |

`match.set_load` takes 0 to 100 %.
`match.set_tune` takes 0 to 100 %.
