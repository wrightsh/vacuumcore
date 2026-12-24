<!-- Built by `cargo xtask device-docs` from the files of tools/bench. Do not edit it: change those and build again. -->

# Bench

|  |  |
| --- | --- |
| Name | `bench` |
| Bus file | [tools/bench/bus.toml](../../tools/bench/bus.toml) |
| Device file | [tools/bench/devices.toml](../../tools/bench/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.16.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`v1`](#v1) | [Valve](../devices/valve.md) |  |

### `v1`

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
