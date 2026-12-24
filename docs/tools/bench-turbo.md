<!-- Built by `cargo xtask device-docs` from the files of tools/bench/turbo. Do not edit it: change those and build again. -->

# Bench: turbo pump

|  |  |
| --- | --- |
| Name | `bench-turbo` |
| Bus file | [tools/bench/bus.toml](../../tools/bench/bus.toml) |
| Device file | [tools/bench/turbo/devices.toml](../../tools/bench/turbo/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.15.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`tmp1`](#tmp1) | [Turbo pump](../devices/turbo_pump.md) |  |

### `tmp1`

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
