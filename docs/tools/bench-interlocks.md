<!-- Built by `cargo xtask device-docs` from the files of tools/bench/interlocks. Do not edit it: change those and build again. -->

# Bench: interlocks

|  |  |
| --- | --- |
| Name | `bench-interlocks` |
| Bus file | [tools/bench/bus.toml](../../tools/bench/bus.toml) |
| Device file | [tools/bench/interlocks/devices.toml](../../tools/bench/interlocks/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.16.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Gas box (`gasbox`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`gasbox.v_o2`](#gasboxv_o2) | [Valve](../devices/valve.md) | 1 |
| [`gasbox.v_h2`](#gasboxv_h2) | [Valve](../devices/valve.md) | 1 |

### `gasbox.v_o2`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch2` | EL2008 at position 1, `ch2` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 250 |
| `close_travel_ms` | 250 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`gasbox.v_h2`](#gasboxv_h2) is `closed` | H2 valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`gasbox.v_h2`](#gasboxv_h2), interlock 1: [`gasbox.v_o2`](#gasboxv_o2) is `closed`

### `gasbox.v_h2`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch3` | EL2008 at position 1, `ch3` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 250 |
| `close_travel_ms` | 250 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`gasbox.v_o2`](#gasboxv_o2) is `closed` | O2 valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`gasbox.v_o2`](#gasboxv_o2), interlock 1: [`gasbox.v_h2`](#gasboxv_h2) is `closed`

## Chamber (`chamber`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`chamber.g1`](#chamberg1) | [Gauge](../devices/gauge.md) |  |
| [`chamber.v_gate`](#chamberv_gate) | [Valve](../devices/valve.md) | 2 |

### `chamber.g1`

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

Named by the interlocks of:

- [`chamber.v_gate`](#chamberv_gate), interlock 1: [`chamber.g1`](#chamberg1) is below 0.1 mbar

### `chamber.v_gate`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch5` | EL2008 at position 1, `ch5` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 800 |
| `close_travel_ms` | 800 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`chamber.g1`](#chamberg1) is below 0.1 mbar | chamber below 0.1 mbar | sends `valve.close` | yes |
| 2 | `valve.close` | `di.ch8` is on | robot arm must be home | nothing is sent | no |
