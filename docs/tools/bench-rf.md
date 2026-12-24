<!-- Built by `cargo xtask device-docs` from the files of tools/bench/rf. Do not edit it: change those and build again. -->

# Bench: RF generator

|  |  |
| --- | --- |
| Name | `bench-rf` |
| Bus file | [tools/bench/rf/bus.toml](../../tools/bench/rf/bus.toml) |
| Device file | [tools/bench/rf/devices.toml](../../tools/bench/rf/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.15.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`rf1`](#rf1) | [RF generator](../devices/rf_generator.md) |  |

### `rf1`

[RF generator](../devices/rf_generator.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `rf_on` | digital output | `do.ch5` | EL2008 at position 1, `ch5` |  |
| `setpoint` | analog output | `ao.setpoint` | EL4002 at position 4, `ch1.value` | 0 to 1250 W for raw 0 to 32767 |
| `forward` | analog input | `ai.forward` | EL3062 at position 3, `ch1.value` | 0 to 1250 W for raw 0 to 32767 |
| `reflected` | analog input | `ai.reflected` | EL3062 at position 3, `ch2.value` | 0 to 1250 W for raw 0 to 32767 |
| `rf_status` | digital input | `di.ch5` | EL1008 at position 2, `ch5` |  |
| `ac_on` | digital input | `di.ch6` | EL1008 at position 2, `ch6` |  |
| `overtemp` | digital input | `di.ch7` | EL1008 at position 2, `ch7` |  |
| `at_limit` | digital input | `di.ch8` | EL1008 at position 2, `ch8` |  |
| `regulation_output` | digital output | `do.ch6` | EL2008 at position 1, `ch6` |  |

| Setting | Value |
| --- | --- |
| `active_low` | not given |
| `min_power` | 6.25 |
| `max_power` | 1250 |
| `tolerance_pct` | 2 |
| `min_tolerance_w` | 5 |
| `ramp_timeout_ms` | 3000 |
| `deviation_ms` | 1000 |
| `reflected_limit_w` | 100 |
| `reflected_ms` | 500 |
| `input_filter_ms` | 50 (default) |
| `unit` | `"W"` (default) |
| `regulation` | `"selectable"` |
| `regulation_load_level` | `"on"` (default) |

`rf.set_power` takes 0 to 1250 W.
