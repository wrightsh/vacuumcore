<!-- Built by `cargo xtask device-docs` from the files of tools/bench/drive. Do not edit it: change those and build again. -->

# Bench: rotation drive

|  |  |
| --- | --- |
| Name | `bench-drive` |
| Bus file | [tools/bench/drive/bus.toml](../../tools/bench/drive/bus.toml) |
| Device file | [tools/bench/drive/devices.toml](../../tools/bench/drive/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.18.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`dome`](#dome) | [Rotation drive](../devices/rotation_drive.md) |  |

### `dome`

[Rotation drive](../devices/rotation_drive.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `speed` | analog output | `ao.speed` | EL4002 at position 4, `ch1.value` | 0 to 60 rpm for raw 0 to 32767 |
| `turn_input` | digital input | `di.ch6` | EL1008 at position 2, `ch6` |  |

| Setting | Value |
| --- | --- |
| `min_speed` | 7.5 |
| `start_timeout_ms` | 20000 |
| `turn_timeout_ms` | 12000 |
| `stop_ms` | 3000 |
| `park_speed` | 7.5 |
| `input_filter_ms` | 50 (default) |

`drive.start` takes 7.5 to 60 rpm.
