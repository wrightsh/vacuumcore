<!-- Built by `cargo xtask device-docs` from the files of tools/bench/gauge. Do not edit it: change those and build again. -->

# Bench: gauge

|  |  |
| --- | --- |
| Name | `bench-gauge` |
| Bus file | [tools/bench/bus.toml](../../tools/bench/bus.toml) |
| Device file | [tools/bench/gauge/devices.toml](../../tools/bench/gauge/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.15.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`g1`](#g1) | [Gauge](../devices/gauge.md) |  |

### `g1`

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
