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

## Heater (`heater`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`heater.k_heater`](#heaterk_heater) | [Contactor](../devices/contactor.md) | 1 |
| [`heater.tc_heater`](#heatertc_heater) | [Temperature controller](../devices/temperature_controller.md) | 1 |

### `heater.k_heater`

[Contactor](../devices/contactor.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch6` | EL2008 at position 1, `ch6` |  |
| `contact_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `switch_ms` | 100 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` (default) |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `contactor.on` | [`heater.tc_heater`](#heatertc_heater) is below 160 °C | heater temperature known and below 160 °C | sends `contactor.off` | no |

Named by the interlocks of:

- [`heater.tc_heater`](#heatertc_heater), interlock 1: [`heater.k_heater`](#heaterk_heater) is `on`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Heat, soak, and cool down (`heater.heat`) | `contactor.on` until `on`; `contactor.off` until `off`; on abort: `contactor.off` until `off` |  |  |

### `heater.tc_heater`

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
A `temperature_above` or `temperature_below` from a recipe or a setting takes 20 to 150 °C.

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `temp.set` | [`heater.k_heater`](#heaterk_heater) is `on` | the heater's contactor must be on | sends `temp.off` | yes |

Named by the interlocks of:

- [`heater.k_heater`](#heaterk_heater), interlock 1: [`heater.tc_heater`](#heatertc_heater) is below 160 °C

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Heat, soak, and cool down (`heater.heat`) | `temp.set` setting `heat_temperature` until `at_temperature`; `temp.off` until `off`; on abort: `temp.off` until `off` | below setting `cool_below` |  |
