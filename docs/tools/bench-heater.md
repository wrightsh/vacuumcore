<!-- Built by `cargo xtask device-docs` from the files of tools/bench/heater. Do not edit it: change those and build again. -->

# Bench: heater

|  |  |
| --- | --- |
| Name | `bench-heater` |
| Bus file | [tools/bench/heater/bus.toml](../../tools/bench/heater/bus.toml) |
| Device file | [tools/bench/heater/devices.toml](../../tools/bench/heater/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.16.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Devices

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`k_heater`](#k_heater) | [Two-position device](../devices/two_position.md) |  |
| [`tc_heater`](#tc_heater) | [Temperature controller](../devices/temperature_controller.md) | 1 |

### `k_heater`

[Two-position device](../devices/two_position.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch6` | EL2008 at position 1, `ch6` |  |
| `actuated_input` | digital input | not wired |  |  |
| `rest_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `actuated_travel_ms` | 100 |
| `rest_travel_ms` | 100 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Named by the interlocks of:

- [`tc_heater`](#tc_heater), interlock 1: [`k_heater`](#k_heater) is `actuated`

### `tc_heater`

[Temperature controller](../devices/temperature_controller.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `setpoint` | analog output | `e5cc.sp` | E5CC at address 1 on port `com` | -3276.8 to 3276.7 °C for raw -32768 to 32767 |
| `temperature` | analog input | `e5cc.pv` | E5CC at address 1 on port `com` | 0 to 1 °C for raw 0 to 10 |
| `run_output` | digital output | `e5cc.run` | E5CC at address 1 on port `com` |  |
| `alarm_input` | digital input | `e5cc.status.alarm_1` | E5CC at address 1 on port `com` |  |
| `power` | analog input | `e5cc.mv` | E5CC at address 1 on port `com` | 0 to 1 % for raw 0 to 10 |

| Setting | Value |
| --- | --- |
| `min` | 20 |
| `max` | 150 |
| `tolerance` | 2 |
| `settle_ms` | 10000 |
| `settle_timeout_ms` | 1800000 |
| `deviation_ms` | 30000 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` (default) |

`temp.set` takes 20 to 150 °C.

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `temp.set` | [`k_heater`](#k_heater) is `actuated` | the heater's contactor must be closed | sends `temp.off` | yes |
