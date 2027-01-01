<!-- Built by `cargo xtask device-docs` from the files of tools/bench/geneva. Do not edit it: change those and build again. -->

# Bench: Geneva indexer

|  |  |
| --- | --- |
| Name | `bench-geneva` |
| Bus file | [tools/bench/geneva/bus.toml](../../tools/bench/geneva/bus.toml) |
| Device file | [tools/bench/geneva/devices.toml](../../tools/bench/geneva/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.24.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`crucible`](#crucible) | [Geneva indexer](../devices/geneva_indexer.md) |  |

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
| `step_timeout_ms` | 30000 |
| `leave_ms` | not given |
| `reverse_wait_ms` | 500 |
| `shortest` | `true` |
| `input_filter_ms` | 50 (default) |

`geneva.go` takes 1 to 6.
