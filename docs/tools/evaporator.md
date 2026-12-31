<!-- Built by `cargo xtask device-docs` from the files of tools/evaporator. Do not edit it: change those and build again. -->

# Evaporator (demo)

|  |  |
| --- | --- |
| Name | `evaporator` |
| Bus file | [tools/evaporator/bus.toml](../../tools/evaporator/bus.toml) |
| Device file | [tools/evaporator/devices.toml](../../tools/evaporator/devices.toml) |
| Cycle | 10 ms |
| VacuumCore | 0.23.0 |

What a kind does with its settings is in its own document, linked from each
device. The interlocks here are software. They protect the equipment and the
process. They are not a safety function: protecting people belongs in
hardwired interlocks and safety relays.

## Chamber (`chamber`)

| Device | Kind | Interlocks |
| --- | --- | --- |
| [`chamber.v_rough`](#chamberv_rough) | [Valve](../devices/valve.md) | 2 |
| [`chamber.v_hivac`](#chamberv_hivac) | [Valve](../devices/valve.md) | 3 |
| [`chamber.v_vent`](#chamberv_vent) | [Valve](../devices/valve.md) | 1 |
| [`chamber.g_chamber`](#chamberg_chamber) | [Gauge](../devices/gauge.md) |  |
| [`chamber.shutter`](#chambershutter) | [Valve](../devices/valve.md) |  |
| [`chamber.crucible`](#chambercrucible) | [Geneva indexer](../devices/geneva_indexer.md) |  |
| [`chamber.k_dome`](#chamberk_dome) | [Contactor](../devices/contactor.md) |  |
| [`chamber.dome`](#chamberdome) | [Rotation drive](../devices/rotation_drive.md) | 2 |
| [`chamber.cryo`](#chambercryo) | [Cryo pump](../devices/cryo_pump.md) | 1 |
| [`chamber.v_purge`](#chamberv_purge) | [Valve](../devices/valve.md) | 1 |
| [`chamber.v_regen`](#chamberv_regen) | [Valve](../devices/valve.md) | 1 |
| [`chamber.g_cryo`](#chamberg_cryo) | [Gauge](../devices/gauge.md) |  |
| [`chamber.g_fore`](#chamberg_fore) | [Gauge](../devices/gauge.md) |  |

### `chamber.v_rough`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_110.rough` | EL2008 at position 10, `ch3` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 500 |
| `close_travel_ms` | 500 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`chamber.v_hivac`](#chamberv_hivac) is `closed`; [`chamber.v_vent`](#chamberv_vent) is `closed` | high-vacuum and vent valves must be closed | nothing is sent | yes |
| 2 | `valve.open` | [`chamber.v_regen`](#chamberv_regen) is `closed` | Regen must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_hivac`](#chamberv_hivac), interlock 2: [`chamber.v_rough`](#chamberv_rough) is `closed`
- [`chamber.v_vent`](#chamberv_vent), interlock 1: [`chamber.v_rough`](#chamberv_rough) is `closed`
- [`chamber.v_regen`](#chamberv_regen), interlock 1: [`chamber.v_rough`](#chamberv_rough) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `valve.open` until `open`; `valve.close` until `closed`; on abort: `valve.close` until `closed` |  |  |
| Vent (`chamber.vent`) | `valve.close` until `closed` |  |  |
| Cool down (`chamber.cool_down`) | `valve.close` until `closed` |  |  |
| Regenerate (`chamber.regenerate`) | `valve.close` until `closed` |  |  |

### `chamber.v_hivac`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_108.hi_vac` | EL2008 at position 8, `ch8` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 500 |
| `close_travel_ms` | 500 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`chamber.cryo`](#chambercryo) is `cold`; [`chamber.g_chamber`](#chamberg_chamber) is below 0.1 Torr | cryo pump cold and chamber below 0.1 Torr | sends `valve.close` | yes |
| 2 | `valve.open` | [`chamber.v_rough`](#chamberv_rough) is `closed`; [`chamber.v_vent`](#chamberv_vent) is `closed` | Rough and vent valves must be closed | nothing is sent | yes |
| 3 | `valve.open` | [`chamber.v_regen`](#chamberv_regen) is `closed`; [`chamber.v_purge`](#chamberv_purge) is `closed` | Regen and Cryo Purge must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_rough`](#chamberv_rough), interlock 1: [`chamber.v_hivac`](#chamberv_hivac) is `closed`
- [`chamber.v_vent`](#chamberv_vent), interlock 1: [`chamber.v_hivac`](#chamberv_hivac) is `closed`
- [`chamber.v_purge`](#chamberv_purge), interlock 1: [`chamber.v_hivac`](#chamberv_hivac) is `closed`
- [`chamber.v_regen`](#chamberv_regen), interlock 1: [`chamber.v_hivac`](#chamberv_hivac) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `valve.close` until `closed`; `valve.open` until `open`; on abort: `valve.close` until `closed` |  |  |
| Vent (`chamber.vent`) | `valve.close` until `closed` |  |  |
| Cool down (`chamber.cool_down`) | `valve.close` until `closed` |  |  |
| Regenerate (`chamber.regenerate`) | `valve.close` until `closed` |  |  |

### `chamber.v_vent`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_109.vent` | EL2008 at position 9, `ch3` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 500 |
| `close_travel_ms` | 500 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`chamber.v_hivac`](#chamberv_hivac) is `closed`; [`chamber.v_rough`](#chamberv_rough) is `closed` | high-vacuum and Rough valves must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_rough`](#chamberv_rough), interlock 1: [`chamber.v_vent`](#chamberv_vent) is `closed`
- [`chamber.v_hivac`](#chamberv_hivac), interlock 2: [`chamber.v_vent`](#chamberv_vent) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) | `valve.close` until `closed` |  |  |
| Vent (`chamber.vent`) | `valve.open` until `open`; on abort: `valve.close` until `closed` |  |  |

### `chamber.g_chamber`

[Gauge](../devices/gauge.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `input` | analog input | `ai_101.chamber_gauge` | EL3064 at position 1, `ch1.value` | 0 to 10 V for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `conversion` | `"log"` |
| `volts_per_decade` | 1 |
| `offset_v` | 6 |
| `min` | 0.0000001 |
| `max` | 1000 |
| `unit` | `"Torr"` |

An `above` or `below` from a recipe or a setting takes 0.0000001 to 1000 Torr.

Named by the interlocks of:

- [`chamber.v_hivac`](#chamberv_hivac), interlock 1: [`chamber.g_chamber`](#chamberg_chamber) is below 0.1 Torr

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) |  | below setting `crossover_pressure`; below setting `base_pressure` | `pressure` |
| Vent (`chamber.vent`) |  | above 700 Torr |  |

### `chamber.shutter`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_108.shutter_1` | EL2008 at position 8, `ch6` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 500 |
| `close_travel_ms` | 500 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Vent (`chamber.vent`) | `valve.close` until `closed` |  |  |

### `chamber.crucible`

[Geneva indexer](../devices/geneva_indexer.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `run` | digital output | `do_110.crucible_on` | EL2008 at position 10, `ch5` |  |
| `reverse` | digital output | not wired |  |  |
| `index_input` | digital input | `di_105.crucible_index` | EL1008 at position 5, `ch7` |  |
| `position_inputs` | digital input | `di_105.crucible_bit_1` | EL1008 at position 5, `ch8` |  |
| `position_inputs` | digital input | `di_106.crucible_bit_2` | EL1008 at position 6, `ch1` |  |
| `position_inputs` | digital input | `di_106.crucible_bit_3` | EL1008 at position 6, `ch2` |  |

| Setting | Value |
| --- | --- |
| `codes` | `[1, 2, 3, 4, 5, 6]` |
| `forward_counts` | `"up"` (default) |
| `step_timeout_ms` | 8000 |
| `leave_ms` | not given |
| `input_filter_ms` | 50 (default) |

`geneva.go` takes 1 to 6.

### `chamber.k_dome`

[Contactor](../devices/contactor.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_108.dome_power` | EL2008 at position 8, `ch4` |  |
| `contact_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `switch_ms` | 200 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` (default) |

Named by the interlocks of:

- [`chamber.dome`](#chamberdome), interlock 1: [`chamber.k_dome`](#chamberk_dome) is `on`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Park the dome (`chamber.park_dome`) | `contactor.on` until `on`; `contactor.off` until `off`; on abort: `contactor.off` until `off` |  |  |

### `chamber.dome`

[Rotation drive](../devices/rotation_drive.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `speed` | analog output | `ao_104.dome_speed` | EL4002 at position 4, `ch1.value` | 0 to 60 rpm for raw 0 to 32767 |
| `turn_input` | digital input | `di_106.dome_prox` | EL1008 at position 6, `ch3` |  |

| Setting | Value |
| --- | --- |
| `min_speed` | 7.5 |
| `start_timeout_ms` | 20000 |
| `turn_timeout_ms` | 12000 |
| `stop_ms` | 3000 |
| `park_speed` | 7.5 |
| `input_filter_ms` | 50 (default) |

`drive.start` takes 7.5 to 60 rpm.

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `drive.start`, `drive.park` | [`chamber.k_dome`](#chamberk_dome) is `on` | the dome's contactor must be on | sends `drive.stop` | yes |
| 2 | `drive.start`, `drive.park` | `di_105.door_closed` is on | the door must be closed | sends `drive.stop` | yes |

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Vent (`chamber.vent`) | `drive.stop` |  |  |
| Park the dome (`chamber.park_dome`) | `drive.park` until `parked`; on abort: `drive.stop` |  |  |

### `chamber.cryo`

[Cryo pump](../devices/cryo_pump.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `compressor` | digital output | `do_108.cryo_compressor` | EL2008 at position 8, `ch2` |  |
| `temperature` | analog input | `ai_102.cryo_sensor` | EL3064 at position 2, `ch4.value` | 0 to 10 V for raw 0 to 32767 |
| `running_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `curve` | `"DT-500DRC-E1"` |
| `cold_below_k` | 20 |
| `warm_above_k` | 25 |
| `cooldown_timeout_ms` | 10800000 |
| `warm_ms` | 5000 |
| `input_filter_ms` | 500 (default) |
| `on_fault` | `"hold"` |

A `temperature_above` or `temperature_below` from a recipe or a setting takes 1.4 to 330 K.

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `cryo.start` | [`chamber.v_purge`](#chamberv_purge) is `closed` | Cryo Purge must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_hivac`](#chamberv_hivac), interlock 1: [`chamber.cryo`](#chambercryo) is `cold`
- [`chamber.v_purge`](#chamberv_purge), interlock 1: [`chamber.cryo`](#chambercryo) is `off`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Pump down (`chamber.pump_down`) |  | `cold` |  |
| Cool down (`chamber.cool_down`) | `cryo.start` until `cold` | `cold` | `temperature` |
| Regenerate (`chamber.regenerate`) | `cryo.stop` until `off`; `cryo.start` until `cold` | above setting `warm_temperature` | `temperature` |

### `chamber.v_purge`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_110.cryo_purge` | EL2008 at position 10, `ch2` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 500 |
| `close_travel_ms` | 500 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`chamber.v_hivac`](#chamberv_hivac) is `closed`; [`chamber.cryo`](#chambercryo) is `off` | high-vacuum valve closed and compressor off | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_hivac`](#chamberv_hivac), interlock 3: [`chamber.v_purge`](#chamberv_purge) is `closed`
- [`chamber.cryo`](#chambercryo), interlock 1: [`chamber.v_purge`](#chamberv_purge) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Cool down (`chamber.cool_down`) | `valve.close` until `closed` |  |  |
| Regenerate (`chamber.regenerate`) | `valve.open` until `open`; `valve.close` until `closed`; on abort: `valve.close` until `closed` |  |  |

### `chamber.v_regen`

[Valve](../devices/valve.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `output` | digital output | `do_108.regen` | EL2008 at position 8, `ch7` |  |
| `open_input` | digital input | not wired |  |  |
| `closed_input` | digital input | not wired |  |  |

| Setting | Value |
| --- | --- |
| `normally` | `"closed"` |
| `open_travel_ms` | 500 |
| `close_travel_ms` | 500 |
| `input_filter_ms` | 50 (default) |
| `on_fault` | `"off"` |

Its interlocks. All that one requires must hold, or it blocks.

|  | Blocks | Requires | Reason shown | When lost | Can be overridden |
| --- | --- | --- | --- | --- | --- |
| 1 | `valve.open` | [`chamber.v_rough`](#chamberv_rough) is `closed`; [`chamber.v_hivac`](#chamberv_hivac) is `closed` | Rough and high-vacuum valves must be closed | nothing is sent | yes |

Named by the interlocks of:

- [`chamber.v_rough`](#chamberv_rough), interlock 2: [`chamber.v_regen`](#chamberv_regen) is `closed`
- [`chamber.v_hivac`](#chamberv_hivac), interlock 3: [`chamber.v_regen`](#chamberv_regen) is `closed`

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Cool down (`chamber.cool_down`) | `valve.open` until `open`; `valve.close` until `closed`; on abort: `valve.close` until `closed` |  |  |
| Regenerate (`chamber.regenerate`) | `valve.close` until `closed`; `valve.open` until `open`; on abort: `valve.close` until `closed` |  |  |

### `chamber.g_cryo`

[Gauge](../devices/gauge.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `input` | analog input | `ai_101.cryo_gauge` | EL3064 at position 1, `ch3.value` | 0 to 10 V for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `conversion` | `"log"` |
| `volts_per_decade` | 1 |
| `offset_v` | 6 |
| `min` | 0.0000001 |
| `max` | 1000 |
| `unit` | `"Torr"` |

An `above` or `below` from a recipe or a setting takes 0.0000001 to 1000 Torr.

In the behaviors:

| Behavior | Commands | Waits for or checks | Records |
| --- | --- | --- | --- |
| Cool down (`chamber.cool_down`) |  | below setting `cryo_rough_pressure` | `pressure` |
| Regenerate (`chamber.regenerate`) |  | below setting `cryo_rough_pressure`; below setting `rise_max_pressure` | `pressure`; result `rise_rate` from `pressure` |

### `chamber.g_fore`

[Gauge](../devices/gauge.md).

| Signal | Is a | On the bus | Terminal | Scale |
| --- | --- | --- | --- | --- |
| `input` | analog input | `ai_101.foreline_gauge` | EL3064 at position 1, `ch2.value` | 0 to 10 V for raw 0 to 32767 |

| Setting | Value |
| --- | --- |
| `conversion` | `"log"` |
| `volts_per_decade` | 1 |
| `offset_v` | 6 |
| `min` | 0.0001 |
| `max` | 1000 |
| `unit` | `"Torr"` |

An `above` or `below` from a recipe or a setting takes 0.0001 to 1000 Torr.
