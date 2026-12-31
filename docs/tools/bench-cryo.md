<!-- Built by `cargo xtask device-docs` from the files of tools/bench/cryo. Do not edit it: change those and build again. -->

# Bench: cryo pump

|  |  |
| --- | --- |
| Name | `bench-cryo` |
| Bus file | [tools/bench/cryo/bus.toml](../../tools/bench/cryo/bus.toml) |
| Device file | [tools/bench/cryo/devices.toml](../../tools/bench/cryo/devices.toml) |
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

### `cryo`

[Cryo pump](../devices/cryo_pump.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `compressor` | digital output | `do.ch4` | EL2008 at position 1, `ch4` |  |
| `temperature` | analog input | `ai.ch1.value` | EL3062 at position 3, `ch1.value` | 0 to 10 V for raw 0 to 32767 |
| `running_input` | digital input | `di.ch6` | EL1008 at position 2, `ch6` |  |

| Setting | Value |
| --- | --- |
| `curve` | `"DT-500DRC-E1"` |
| `cold_below_k` | 20 |
| `warm_above_k` | 25 |
| `cooldown_timeout_ms` | 90000 |
| `warm_ms` | 3000 |
| `input_filter_ms` | 500 (default) |
| `on_fault` | `"hold"` |

A `temperature_above` or `temperature_below` from a recipe or a setting takes 1.4 to 330 K.
