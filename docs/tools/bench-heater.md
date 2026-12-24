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

## Serial port `com`

EL6021 at position 6, Modbus RTU.

| Line |  |
| --- | --- |
| Baud rate | 9600 |
| Data frame | 8E1 |
| Duplex | half |
| Waits for an answer | 200 ms |
| Silence after an answer | 5 ms |

The terminal stores the baud rate, the data frame, and the duplex. VacuumCore
checks them at the start, and does not start when they differ from these.

What is written to an instrument is a message, not an output: the instrument
keeps what it was last told when the line is cut, the bus is lost, or the
program ends. What must be off then is switched by an output of a terminal.

The times between reads are the shortest: one request is on the line at a
time, so a line with much on it takes longer. The Maintenance tab shows what
it takes.

### `e5cc`

Omron E5CC digital temperature controller, Modbus RTU (`E5CC`), at address 1.

| Decimal places |  |
| --- | --- |
| `decimals` | 1 |

It is lost after 1000 ms without a good answer. A value is stale, and not valid, after the same time or three of its read periods, whichever is longer.

Written first, at the start and whenever it comes back: `0x0001` to register `0x0000`, then `0x0401` to register `0x0000`.

| Signal | Is a | Register | On the line | Scale | Used by |
| --- | --- | --- | --- | --- | --- |
| `e5cc.run` | digital output | `0x0000` | written on a change and every 5000 ms, `0x0100` for on and `0x0101` for off |  | [`heater.tc_heater`](#heatertc_heater), `run_output` |
| `e5cc.sp` | analog output | `0x2103` | written on a change and every 5000 ms | -3276.8 to 3276.7 °C for raw -32768 to 32767 | [`heater.tc_heater`](#heatertc_heater), `setpoint` |
| `e5cc.decimal_point` | analog input | `0x2410` | read every 5000 ms |  |  |
| `e5cc.heater_current` | analog input | `0x2003` | read every 100 ms | 0 to 1 A for raw 0 to 10 |  |
| `e5cc.internal_sp` | analog input | `0x2002` | read every 100 ms | 0 to 1 °C for raw 0 to 10 |  |
| `e5cc.mv` | analog input | `0x2004` | read every 100 ms | 0 to 1 % for raw 0 to 10 | [`heater.tc_heater`](#heatertc_heater), `power` |
| `e5cc.pv` | analog input | `0x2000` | read every 100 ms | 0 to 1 °C for raw 0 to 10 | [`heater.tc_heater`](#heatertc_heater), `temperature` |
| `e5cc.status.ad_error` | digital input | `0x2001` bit 2 | read every 100 ms |  |  |
| `e5cc.status.alarm_1` | digital input | `0x2001` bit 12 | read every 100 ms |  | [`heater.tc_heater`](#heatertc_heater), `alarm_input` |
| `e5cc.status.alarm_2` | digital input | `0x2001` bit 13 | read every 100 ms |  |  |
| `e5cc.status.heater_burnout` | digital input | `0x2001` bit 10 | read every 100 ms |  |  |
| `e5cc.status.input_error` | digital input | `0x2001` bit 6 | read every 100 ms |  |  |
| `e5cc.status.output_on` | digital input | `0x2001` bit 8 | read every 100 ms |  |  |
| `e5cc.status.ram_mode` | digital input | `0x2407` bit 4 | read every 1000 ms |  |  |
| `e5cc.status.stopped` | digital input | `0x2407` bit 8 | read every 1000 ms |  |  |
| `e5cc.status.writing_on` | digital input | `0x2407` bit 9 | read every 1000 ms |  |  |
