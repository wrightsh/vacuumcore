<!-- Built by `cargo xtask device-docs` from the files of tools/rie. Do not edit it: change those and build again. -->

# RIE (demo)

|  |  |
| --- | --- |
| Name | `rie` |
| Bus file | [tools/rie/bus.toml](../../tools/rie/bus.toml) |
| Device file | [tools/rie/devices.toml](../../tools/rie/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.22.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Chamber (`chamber`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`chamber.v_rough`](#chamberv_rough) | [Valve](../devices/valve.md) | 1 |
| [`chamber.v_gate`](#chamberv_gate) | [Valve](../devices/valve.md) | 2 |
| [`chamber.v_ar`](#chamberv_ar) | [Valve](../devices/valve.md) |  |
| [`chamber.v_o2`](#chamberv_o2) | [Valve](../devices/valve.md) | 1 |
| [`chamber.v_h2`](#chamberv_h2) | [Valve](../devices/valve.md) | 1 |
| [`chamber.g_chamber`](#chamberg_chamber) | [Gauge](../devices/gauge.md) |  |
| [`chamber.g_baratron`](#chamberg_baratron) | [Gauge](../devices/gauge.md) |  |
| [`chamber.mfc_ar`](#chambermfc_ar) | [Mass flow controller (MFC)](../devices/mfc.md) | 1 |
| [`chamber.mfc_o2`](#chambermfc_o2) | [Mass flow controller (MFC)](../devices/mfc.md) | 1 |
| [`chamber.tmp`](#chambertmp) | [Turbo pump](../devices/turbo_pump.md) | 1 |
| [`chamber.match`](#chambermatch) | [RF match](../devices/rf_match.md) |  |
| [`chamber.rf`](#chamberrf) | [RF generator](../devices/rf_generator.md) | 2 |
| [`chamber.v_vent`](#chamberv_vent) | [Valve](../devices/valve.md) |  |
| [`chamber.v_fore`](#chamberv_fore) | [Valve](../devices/valve.md) | 1 |
| [`chamber.g_fore`](#chamberg_fore) | [Gauge](../devices/gauge.md) |  |
| [`chamber.apc`](#chamberapc) | [Throttle valve](../devices/throttle_valve.md) |  |

### `chamber.v_rough`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch1` | EL2008 at position 1, `ch1` |  |
| `open_input` | digital input | `di.ch1` | EL1008 at position 2, `ch1` |  |
| `closed_input` | digital input | `di.ch2` | EL1008 at position 2, `ch2` |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_timeout_ms` | 2000 |
| `close_timeout_ms` | 2000 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`chamber.v_fore`](#chamberv_fore) is `closed` | foreline valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_fore`](#chamberv_fore), interlock 1: [`chamber.v_rough`](#chamberv_rough) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `valve.open` until `open`; `valve.close` until `closed` |  |  |
| Vent (`chamber.vent`) | `valve.close` until `closed` |  |  |
| Argon flow check (`chamber.flow_check_ar`) | `valve.open` until `open`; `valve.close` until `closed` |  |  |
| Oxygen flow check (`chamber.flow_check_o2`) | `valve.open` until `open`; `valve.close` until `closed` |  |  |

### `chamber.v_gate`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch2` | EL2008 at position 1, `ch2` |  |
| `open_input` | digital input | `di.ch3` | EL1008 at position 2, `ch3` |  |
| `closed_input` | digital input | `di.ch4` | EL1008 at position 2, `ch4` |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_timeout_ms` | 3000 |
| `close_timeout_ms` | 3000 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`chamber.g_chamber`](#chamberg_chamber) is below 0.1 Torr | chamber below 0.1 Torr | sends `valve.close` | yes |
| 2 | `valve.close` | `di_rf.arm_home` is on | robot arm must be home | nothing is sent | no |

Named by the interlocks of:

- [`chamber.rf`](#chamberrf), interlock 1: [`chamber.v_gate`](#chamberv_gate) is `open`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `valve.close` until `closed`; `valve.open` until `open` |  |  |
| Vent (`chamber.vent`) | `valve.close` until `closed` |  |  |
| Gases off (`chamber.gas_off`) |  | `open` |  |
| Leak-up check (`chamber.leak_check`) | `valve.close` until `closed`; `valve.open` until `open`; on abort: `valve.open` until `open` | `open` |  |
| Argon flow check (`chamber.flow_check_ar`) | `valve.close` until `closed`; `valve.open` until `open` |  |  |
| Oxygen flow check (`chamber.flow_check_o2`) | `valve.close` until `closed`; `valve.open` until `open` |  |  |

### `chamber.v_ar`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch3` | EL2008 at position 1, `ch3` |  |
| `open_input` | digital input | `di.ch5` | EL1008 at position 2, `ch5` |  |
| `closed_input` | digital input | `di.ch6` | EL1008 at position 2, `ch6` |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_timeout_ms` | 1000 |
| `close_timeout_ms` | 1000 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Argon and oxygen on (`chamber.argon_oxygen`) | `valve.open` until `open` |  |  |
| Gases off (`chamber.gas_off`) | `valve.close` until `closed` |  |  |
| Run process (`chamber.process`) | `valve.open` until `open`; `valve.close` until `closed`; on abort: `valve.close` until `closed` |  |  |
| Argon flow check (`chamber.flow_check_ar`) | `valve.open` until `open`; `valve.close` until `closed`; on abort: `valve.close` until `closed` |  |  |

### `chamber.v_o2`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch4` | EL2008 at position 1, `ch4` |  |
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
| 1 | `valve.open` | [`chamber.v_h2`](#chamberv_h2) is `closed` | H2 valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_h2`](#chamberv_h2), interlock 1: [`chamber.v_o2`](#chamberv_o2) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Argon and oxygen on (`chamber.argon_oxygen`) | `valve.open` until `open` |  |  |
| Gases off (`chamber.gas_off`) | `valve.close` until `closed` |  |  |
| Run process (`chamber.process`) | `valve.open` until `open`; `valve.close` until `closed`; on abort: `valve.close` until `closed` |  |  |
| Oxygen flow check (`chamber.flow_check_o2`) | `valve.open` until `open`; `valve.close` until `closed`; on abort: `valve.close` until `closed` |  |  |

### `chamber.v_h2`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_h2.ch1` | EL2008 at position 9, `ch1` |  |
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
| 1 | `valve.open` | [`chamber.v_o2`](#chamberv_o2) is `closed` | O2 valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_o2`](#chamberv_o2), interlock 1: [`chamber.v_h2`](#chamberv_h2) is `closed`

### `chamber.g_chamber`

[Gauge](../devices/gauge.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `input` | analog input | `ai.ch1.value` | EL3062 at position 3, `ch1.value` | 0 to 10 V for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `conversion` | `"log"` |
| `volts_per_decade` | 1 |
| `offset_v` | 6 |
| `min` | 0.000001 |
| `max` | 1000 |
| `unit` | `"Torr"` |

An `above` or `below` from a recipe or a setting takes 0.000001 to 1000 Torr.

Named by the interlocks of:

- [`chamber.v_gate`](#chamberv_gate), interlock 1: [`chamber.g_chamber`](#chamberg_chamber) is below 0.1 Torr

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) |  | below setting `crossover_pressure` | `pressure` |
| Vent (`chamber.vent`) |  | above 700 Torr |  |
| Run process (`chamber.process`) |  | below recipe `base_pressure` | `pressure` |
| Leak-up check (`chamber.leak_check`) |  | below setting `base_pressure`; below setting `leak_max_pressure` | `pressure`; result `leak_rate` from `pressure` |
| Argon flow check (`chamber.flow_check_ar`) |  | below setting `base_pressure`; below setting `leak_max_pressure`; below setting `crossover_pressure` | `pressure`; result `leak_rate` from `pressure` |
| Oxygen flow check (`chamber.flow_check_o2`) |  | below setting `base_pressure`; below setting `leak_max_pressure`; below setting `crossover_pressure` | `pressure`; result `leak_rate` from `pressure` |

### `chamber.g_baratron`

[Gauge](../devices/gauge.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `input` | analog input | `ai_ll.ch2.value` | EL3062 at position 10, `ch2.value` | 0 to 1 Torr for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `conversion` | `"linear"` (default) |
| `min` | 0 |
| `max` | 1 |
| `unit` | `"Torr"` |

An `above` or `below` from a recipe or a setting takes 0 to 1 Torr.

Named by the interlocks of:

- [`chamber.mfc_ar`](#chambermfc_ar), interlock 1: [`chamber.g_baratron`](#chamberg_baratron) is below 0.9 Torr
- [`chamber.mfc_o2`](#chambermfc_o2), interlock 1: [`chamber.g_baratron`](#chamberg_baratron) is below 0.9 Torr

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Argon flow check (`chamber.flow_check_ar`) |  |  | `pressure`; result `flow` from `pressure`; result `hold_rate` from `pressure` |
| Oxygen flow check (`chamber.flow_check_o2`) |  |  | `pressure`; result `flow` from `pressure`; result `hold_rate` from `pressure` |

### `chamber.mfc_ar`

[Mass flow controller (MFC)](../devices/mfc.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `setpoint` | analog output | `ao.ar_setpoint` | EL4002 at position 4, `ch1.value` | 0 to 200 sccm for raw 0 to 32767 |
| `flow` | analog input | `ai_mfc.ar_flow` | EL3062 at position 5, `ch1.value` | 0 to 200 sccm for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `full_scale` | 200 |
| `tolerance_pct` | 2 |
| `settle_ms` | 300 |
| `settle_timeout_ms` | 5000 |
| `deviation_ms` | 1000 |
| `on_fault` | `"zero"` |
| `unit` | `"sccm"` (default) |

`mfc.set_flow` takes 0 to 200 sccm.

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `mfc.set_flow` above zero | [`chamber.g_baratron`](#chamberg_baratron) is below 0.9 Torr | chamber below 0.9 Torr | sends `mfc.set_flow` 0 | yes |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Argon and oxygen on (`chamber.argon_oxygen`) | `mfc.set_flow` 100 sccm until `controlling` |  |  |
| Gases off (`chamber.gas_off`) | `mfc.set_flow` 0 sccm until `idle` |  |  |
| Run process (`chamber.process`) | `mfc.set_flow` recipe `ar_flow` until `controlling`; `mfc.set_flow` 0 sccm until `idle`; on abort: `mfc.set_flow` 0 sccm until `idle` | `controlling` | `setpoint`; `flow` |
| Argon flow check (`chamber.flow_check_ar`) | `mfc.set_flow` recipe `flow` until `controlling`; `mfc.set_flow` 0 sccm until `idle`; on abort: `mfc.set_flow` 0 sccm until `idle` | `controlling` | `setpoint`; `flow` |

### `chamber.mfc_o2`

[Mass flow controller (MFC)](../devices/mfc.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `setpoint` | analog output | `ao.o2_setpoint` | EL4002 at position 4, `ch2.value` | 0 to 50 sccm for raw 0 to 32767 |
| `flow` | analog input | `ai_mfc.o2_flow` | EL3062 at position 5, `ch2.value` | 0 to 50 sccm for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `full_scale` | 50 |
| `tolerance_pct` | 2 |
| `settle_ms` | 300 |
| `settle_timeout_ms` | 5000 |
| `deviation_ms` | 1000 |
| `on_fault` | `"zero"` |
| `unit` | `"sccm"` (default) |

`mfc.set_flow` takes 0 to 50 sccm.

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `mfc.set_flow` above zero | [`chamber.g_baratron`](#chamberg_baratron) is below 0.9 Torr | chamber below 0.9 Torr | sends `mfc.set_flow` 0 | yes |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Argon and oxygen on (`chamber.argon_oxygen`) | `mfc.set_flow` 20 sccm until `controlling` |  |  |
| Gases off (`chamber.gas_off`) | `mfc.set_flow` 0 sccm until `idle` |  |  |
| Run process (`chamber.process`) | `mfc.set_flow` recipe `o2_flow` until `controlling`; `mfc.set_flow` 0 sccm until `idle`; on abort: `mfc.set_flow` 0 sccm until `idle` | `controlling` | `setpoint`; `flow` |
| Oxygen flow check (`chamber.flow_check_o2`) | `mfc.set_flow` recipe `flow` until `controlling`; `mfc.set_flow` 0 sccm until `idle`; on abort: `mfc.set_flow` 0 sccm until `idle` | `controlling` | `setpoint`; `flow` |

### `chamber.tmp`

[Turbo pump](../devices/turbo_pump.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do.ch5` | EL2008 at position 1, `ch5` |  |
| `at_speed_input` | digital input | `di.ch7` | EL1008 at position 2, `ch7` |  |
| `accelerating_input` | digital input | `di.ch8` | EL1008 at position 2, `ch8` |  |

| Setting | Value |
| --- | --- |
| `accel_timeout_ms` | 15000 |
| `rundown_ms` | 5000 |
| `on_fault` | `"off"` |
| `input_filter_ms` | 50 (default) |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `turbo.start` | [`chamber.g_fore`](#chamberg_fore) is below 1 Torr | foreline below 1 Torr | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.rf`](#chamberrf), interlock 1: [`chamber.tmp`](#chambertmp) is `at_speed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `turbo.start` until `at_speed` |  |  |
| Vent (`chamber.vent`) | `turbo.stop` until `stopped` |  |  |
| Gases off (`chamber.gas_off`) |  | `at_speed` |  |
| Leak-up check (`chamber.leak_check`) |  | `at_speed` |  |

### `chamber.match`

[RF match](../devices/rf_match.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `hold` | digital output | `relay_m.ch1` | EL2624 at position 12, `ch1` |  |
| `load_setpoint` | analog output | `ao_m.load` | EL4002 at position 13, `ch1.value` | 0 to 100 % for raw 0 to 32767 |
| `tune_setpoint` | analog output | `ao_m.tune` | EL4002 at position 13, `ch2.value` | 0 to 100 % for raw 0 to 32767 |
| `load_position` | analog input | `ai_m.load` | EL3062 at position 14, `ch1.value` | 0 to 100 % for raw 0 to 32767 |
| `tune_position` | analog input | `ai_m.tune` | EL3062 at position 14, `ch2.value` | 0 to 100 % for raw 0 to 32767 |
| `tuning` | digital input | `di_rf.match_tuning` | EL1008 at position 8, `ch8` |  |
| `failed` | digital input | not wired |  |  |
| `dc_bias` | analog input | not wired |  |  |
| `mag_error` | analog input | not wired |  |  |
| `phase_error` | analog input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `active_low` | not given |
| `load_preset` | 50 |
| `tune_preset` | 50 |
| `tolerance` | 2 |
| `move_timeout_ms` | 5000 |
| `deviation_ms` | 1000 |
| `input_filter_ms` | 50 (default) |

`match.set_load` takes 0 to 100 %.
`match.set_tune` takes 0 to 100 %.

Named by the interlocks of:

- [`chamber.rf`](#chamberrf), interlock 2: [`chamber.match`](#chambermatch) is `ready`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Run process (`chamber.process`) | `match.auto` until `auto`; `match.set_load` recipe `strike_load`; `match.set_tune` recipe `strike_tune`; `match.hold` until `holding`; on abort: `match.auto` until `auto` | `auto`; `holding` | `load_position`; `tune_position` |

### `chamber.rf`

[RF generator](../devices/rf_generator.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `rf_on` | digital output | `do.ch6` | EL2008 at position 1, `ch6` |  |
| `setpoint` | analog output | `ao_rf.setpoint` | EL4002 at position 6, `ch1.value` | 0 to 1250 W for raw 0 to 32767 |
| `forward` | analog input | `ai_rf.forward` | EL3062 at position 7, `ch1.value` | 0 to 1250 W for raw 0 to 32767 |
| `reflected` | analog input | `ai_rf.reflected` | EL3062 at position 7, `ch2.value` | 0 to 1250 W for raw 0 to 32767 |
| `rf_status` | digital input | `di_rf.ch1` | EL1008 at position 8, `ch1` |  |
| `ac_on` | digital input | `di_rf.ch2` | EL1008 at position 8, `ch2` |  |
| `overtemp` | digital input | `di_rf.ch3` | EL1008 at position 8, `ch3` |  |
| `at_limit` | digital input | `di_rf.ch4` | EL1008 at position 8, `ch4` |  |
| `regulation_output` | digital output | `do.ch7` | EL2008 at position 1, `ch7` |  |

| Setting | Value |
| --- | --- |
| `active_low` | not given |
| `min_power` | 6.25 |
| `max_power` | 1250 |
| `tolerance_pct` | 2 |
| `min_tolerance_w` | 5 |
| `ramp_timeout_ms` | 3000 |
| `deviation_ms` | 1000 |
| `reflected_limit_w` | 100 |
| `reflected_ms` | 500 |
| `input_filter_ms` | 50 (default) |
| `unit` | `"W"` (default) |
| `regulation` | `"selectable"` |
| `regulation_load_level` | `"on"` (default) |

`rf.set_power` takes 0 to 1250 W.

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `rf.on` | [`chamber.tmp`](#chambertmp) is `at_speed`; [`chamber.v_gate`](#chamberv_gate) is `open` | turbo at speed and gate valve open | sends `rf.off` | yes |
| 2 | `rf.on` | [`chamber.match`](#chambermatch) is `ready` | match in auto or holding | sends `rf.off` | yes |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Vent (`chamber.vent`) | `rf.off` until `off` |  |  |
| Run process (`chamber.process`) | `rf.regulate_load`; `rf.regulate_forward`; `rf.set_power` recipe `rf_power`; `rf.on` until `on`; `rf.off` until `off`; on abort: `rf.off` until `off` | `off` | `setpoint`; `forward`; `reflected` |

### `chamber.v_vent`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_h2.ch2` | EL2008 at position 9, `ch2` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 250 |
| `close_travel_ms` | 250 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `valve.close` until `closed` |  |  |
| Vent (`chamber.vent`) | `valve.open` until `open`; on abort: `valve.close` until `closed` |  |  |

### `chamber.v_fore`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_h2.ch3` | EL2008 at position 9, `ch3` |  |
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
| 1 | `valve.open` | [`chamber.v_rough`](#chamberv_rough) is `closed` | roughing valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_rough`](#chamberv_rough), interlock 1: [`chamber.v_fore`](#chamberv_fore) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `valve.close` until `closed`; `valve.open` until `open` |  |  |
| Vent (`chamber.vent`) | `valve.close` until `closed` |  |  |
| Argon flow check (`chamber.flow_check_ar`) | `valve.close` until `closed`; `valve.open` until `open` |  |  |
| Oxygen flow check (`chamber.flow_check_o2`) | `valve.close` until `closed`; `valve.open` until `open` |  |  |

### `chamber.g_fore`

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
| `max` | 1000 |
| `unit` | `"Torr"` |

An `above` or `below` from a recipe or a setting takes 0.0001 to 1000 Torr.

Named by the interlocks of:

- [`chamber.tmp`](#chambertmp), interlock 1: [`chamber.g_fore`](#chamberg_fore) is below 1 Torr

### `chamber.apc`

[Throttle valve](../devices/throttle_valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `setpoint` | analog output | `ao_rf.apc_setpoint` | EL4002 at position 6, `ch2.value` | 0 to 1000 mTorr for raw 0 to 32767 |
| `pressure` | analog input | `ai_apc.pressure` | EL3062 at position 11, `ch1.value` | 0 to 1000 mTorr for raw 0 to 32767 |
| `position` | analog input | `ai_apc.position` | EL3062 at position 11, `ch2.value` | 0 to 100 % for raw 0 to 32767 |
| `open_output` | digital output | `do_h2.apc_open` | EL2008 at position 9, `ch6` |  |
| `close_output` | digital output | `do_h2.apc_close` | EL2008 at position 9, `ch7` |  |
| `open_input` | digital input | `di_rf.apc_open` | EL1008 at position 8, `ch6` |  |
| `closed_input` | digital input | `di_rf.apc_closed` | EL1008 at position 8, `ch7` |  |

| Setting | Value |
| --- | --- |
| `full_scale` | 1000 |
| `tolerance_pct` | 5 |
| `min_tolerance` | 1 |
| `settle_ms` | 500 |
| `settle_timeout_ms` | 10000 |
| `deviation_ms` | 2000 |
| `travel_timeout_ms` | 3000 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` (default) |

`apc.set_pressure` takes 0 to 1000 mTorr.

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Run process (`chamber.process`) | `apc.set_pressure` recipe `strike_pressure` until `controlling`; `apc.set_pressure` recipe `pressure` until `controlling`; `apc.open` until `open`; on abort: `apc.open` until `open` | `controlling` | `setpoint`; `pressure`; `position` |

## Load lock (`loadlock`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`loadlock.g_lock`](#loadlockg_lock) | [Gauge](../devices/gauge.md) |  |
| [`loadlock.v_vent`](#loadlockv_vent) | [Valve](../devices/valve.md) | 1 |
| [`loadlock.v_rough`](#loadlockv_rough) | [Valve](../devices/valve.md) | 1 |

### `loadlock.g_lock`

[Gauge](../devices/gauge.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `input` | analog input | `ai_ll.ch1.value` | EL3062 at position 10, `ch1.value` | 0 to 10 V for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `conversion` | `"log"` |
| `volts_per_decade` | 1 |
| `offset_v` | 6 |
| `min` | 0.0001 |
| `max` | 1000 |
| `unit` | `"Torr"` |

An `above` or `below` from a recipe or a setting takes 0.0001 to 1000 Torr.

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`loadlock.pump_down`) |  | below 0.1 Torr |  |
| Vent (`loadlock.vent`) |  | above 700 Torr |  |

### `loadlock.v_vent`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_h2.ch4` | EL2008 at position 9, `ch4` |  |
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
| 1 | `valve.open` | [`loadlock.v_rough`](#loadlockv_rough) is `closed` | roughing valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`loadlock.v_rough`](#loadlockv_rough), interlock 1: [`loadlock.v_vent`](#loadlockv_vent) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`loadlock.pump_down`) | `valve.close` until `closed` |  |  |
| Vent (`loadlock.vent`) | `valve.open` until `open` |  |  |

### `loadlock.v_rough`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_h2.ch5` | EL2008 at position 9, `ch5` |  |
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
| 1 | `valve.open` | [`loadlock.v_vent`](#loadlockv_vent) is `closed` | vent valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`loadlock.v_vent`](#loadlockv_vent), interlock 1: [`loadlock.v_rough`](#loadlockv_rough) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`loadlock.pump_down`) | `valve.open` until `open` |  |  |
| Vent (`loadlock.vent`) | `valve.close` until `closed` |  |  |
