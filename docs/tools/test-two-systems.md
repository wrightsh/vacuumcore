<!-- Built by `cargo xtask device-docs` from the files of tools/test-two-systems. Do not edit it: change those and build again. -->

# Two systems (test)

|  |  |
| --- | --- |
| Name | `test-two-systems` |
| Bus file | [tools/rie/bus.toml](../../tools/rie/bus.toml) |
| Device file | [tools/test-two-systems/devices.toml](../../tools/test-two-systems/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.16.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Chamber (`chamber`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`chamber.v_rough`](#chamberv_rough) | [Valve](../devices/valve.md) | 1 |
| [`chamber.v_gate`](#chamberv_gate) | [Valve](../devices/valve.md) | 2 |
| [`chamber.g_chamber`](#chamberg_chamber) | [Gauge](../devices/gauge.md) |  |
| [`chamber.tmp`](#chambertmp) | [Turbo pump](../devices/turbo_pump.md) | 1 |
| [`chamber.rf`](#chamberrf) | [RF generator](../devices/rf_generator.md) |  |
| [`chamber.v_vent`](#chamberv_vent) | [Valve](../devices/valve.md) |  |
| [`chamber.v_fore`](#chamberv_fore) | [Valve](../devices/valve.md) | 1 |
| [`chamber.g_fore`](#chamberg_fore) | [Gauge](../devices/gauge.md) |  |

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

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `valve.close` until `closed`; `valve.open` until `open` |  |  |
| Vent (`chamber.vent`) | `valve.close` until `closed` |  |  |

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
| Pump down (`chamber.pump_down`) |  | below 0.05 Torr |  |
| Vent (`chamber.vent`) |  | above 700 Torr |  |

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

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `turbo.start` until `at_speed` |  |  |
| Vent (`chamber.vent`) | `turbo.stop` until `stopped` |  |  |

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

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Vent (`chamber.vent`) | `rf.off` until `off` |  |  |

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
| Vent (`chamber.vent`) | `valve.open` until `open` |  |  |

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

## Gas box (`gasbox`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`gasbox.v_ar`](#gasboxv_ar) | [Valve](../devices/valve.md) |  |
| [`gasbox.v_o2`](#gasboxv_o2) | [Valve](../devices/valve.md) | 1 |
| [`gasbox.v_h2`](#gasboxv_h2) | [Valve](../devices/valve.md) | 1 |
| [`gasbox.mfc_ar`](#gasboxmfc_ar) | [Mass flow controller (MFC)](../devices/mfc.md) |  |
| [`gasbox.mfc_o2`](#gasboxmfc_o2) | [Mass flow controller (MFC)](../devices/mfc.md) |  |

### `gasbox.v_ar`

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
| Argon and oxygen on (`gasbox.argon_oxygen`) | `valve.open` until `open` |  |  |
| Gases off (`gasbox.gas_off`) | `valve.close` until `closed` |  |  |

### `gasbox.v_o2`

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
| 1 | `valve.open` | [`gasbox.v_h2`](#gasboxv_h2) is `closed` | H2 valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`gasbox.v_h2`](#gasboxv_h2), interlock 1: [`gasbox.v_o2`](#gasboxv_o2) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Argon and oxygen on (`gasbox.argon_oxygen`) | `valve.open` until `open` |  |  |
| Gases off (`gasbox.gas_off`) | `valve.close` until `closed` |  |  |

### `gasbox.v_h2`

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
| 1 | `valve.open` | [`gasbox.v_o2`](#gasboxv_o2) is `closed` | O2 valve must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`gasbox.v_o2`](#gasboxv_o2), interlock 1: [`gasbox.v_h2`](#gasboxv_h2) is `closed`

### `gasbox.mfc_ar`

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

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Argon and oxygen on (`gasbox.argon_oxygen`) | `mfc.set_flow` 100 sccm until `controlling` |  |  |
| Gases off (`gasbox.gas_off`) | `mfc.set_flow` 0 sccm until `idle` |  |  |

### `gasbox.mfc_o2`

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

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Argon and oxygen on (`gasbox.argon_oxygen`) | `mfc.set_flow` 20 sccm until `controlling` |  |  |
| Gases off (`gasbox.gas_off`) | `mfc.set_flow` 0 sccm until `idle` |  |  |
