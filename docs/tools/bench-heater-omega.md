<!-- Built by `cargo xtask device-docs` from the files of tools/bench/heater-omega. Do not edit it: change those and build again. -->

# Bench: heater on an Omega

|  |  |
| --- | --- |
| Name | `bench-heater-omega` |
| Bus file | [tools/bench/heater-omega/bus.toml](../../tools/bench/heater-omega/bus.toml) |
| Device file | [tools/bench/heater-omega/devices.toml](../../tools/bench/heater-omega/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.23.0 |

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
| 1 | `contactor.on` | [`heater.tc_heater`](#heatertc_heater) is below 70 °C | heater temperature known and below 70 °C | sends `contactor.off` | no |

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
| `setpoint` | analog output | `cnpt.sp` | CNPT at address 1 on port `com` | -10000 to 10000 °C for raw -1000000 to 1000000 |
| `temperature` | analog input | `cnpt.pv` | CNPT at address 1 on port `com` | 0 to 10000 °C for raw 0 to 1000000 |
| `run_output` | digital output | `cnpt.run` | CNPT at address 1 on port `com` |  |
| `alarm_input` | digital input | `cnpt.status.alarm_1` | CNPT at address 1 on port `com` |  |
| `power` | analog input | `cnpt.mv` | CNPT at address 1 on port `com` | 0 to 10000 % for raw 0 to 1000000 |

| Setting | Value |
| --- | --- |
| `min` | 20 |
| `max` | 60 |
| `tolerance` | 2 |
| `settle_ms` | 10000 |
| `settle_timeout_ms` | 1800000 |
| `deviation_ms` | 30000 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` (default) |

`temp.set` takes 20 to 60 °C.
A `temperature_above` or `temperature_below` from a recipe or a setting takes 20 to 60 °C.

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `temp.set` | [`heater.k_heater`](#heaterk_heater) is `on` | the heater's contactor must be on | sends `temp.off` | yes |

Named by the interlocks of:

- [`heater.k_heater`](#heaterk_heater), interlock 1: [`heater.tc_heater`](#heatertc_heater) is below 70 °C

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

### `cnpt`

Omega Platinum series temperature and process controller, Modbus RTU (`CNPT`), at address 1.

It is lost after 1000 ms without a good answer. A value is stale, and not valid, after the same time or three of its read periods, whichever is longer.

| Signal | Is a | Register | On the line | Scale | Used by |
| --- | --- | --- | --- | --- | --- |
| `cnpt.run` | digital output | `0x0240` | written on a change and every 5000 ms, `0x0006` for on and `0x0008` for off |  | [`heater.tc_heater`](#heatertc_heater), `run_output` |
| `cnpt.sp` | analog output | `0x0224` and the next, `f32` | written on a change and every 5000 ms | -10000 to 10000 °C for raw -1000000 to 1000000 | [`heater.tc_heater`](#heatertc_heater), `setpoint` |
| `cnpt.alarm_state` | analog input | `0x022d` | read every 500 ms |  |  |
| `cnpt.internal_sp` | analog input | `0x0224` and the next, `f32` | read every 500 ms | 0 to 10000 °C for raw 0 to 1000000 |  |
| `cnpt.mv` | analog input | `0x022a` and the next, `f32` | read every 500 ms | 0 to 10000 % for raw 0 to 1000000 | [`heater.tc_heater`](#heatertc_heater), `power` |
| `cnpt.pv` | analog input | `0x0210` and the next, `f32` | read every 250 ms | 0 to 10000 °C for raw 0 to 1000000 | [`heater.tc_heater`](#heatertc_heater), `temperature` |
| `cnpt.run_mode` | analog input | `0x0240` | read every 500 ms |  |  |
| `cnpt.status.alarm_1` | digital input | `0x0500` bit 0 | read every 1000 ms |  | [`heater.tc_heater`](#heatertc_heater), `alarm_input` |
| `cnpt.status.autotune` | digital input | `0x0240` is 12 | read every 500 ms |  |  |
| `cnpt.status.fault` | digital input | `0x0240` is 10 | read every 500 ms |  |  |
| `cnpt.status.input_invalid` | digital input | `0x022c` is 0 | read every 500 ms |  |  |
| `cnpt.status.running` | digital input | `0x0240` is 6 | read every 500 ms |  |  |
| `cnpt.status.stopped` | digital input | `0x0240` is 8 | read every 500 ms |  |  |
