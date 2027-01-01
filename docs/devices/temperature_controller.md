<!-- Built by `cargo xtask device-docs` from the code, docs/devices/temperature_controller.toml, and docs/devices/temperature_controller.scenarios.toml. Do not edit it: change those and build again. -->

# Temperature controller

|  |  |
| --- | --- |
| In a device file | `type = "temperature_controller"` |
| State machine | [crates/vc-device/src/temperature.rs](../../crates/vc-device/src/temperature.rs) |
| VacuumCore | 0.24.0 |
| [Assumptions](#assumptions) | approved 2026-12-31 |

## What it is

A temperature controller that closes its own loop, such as one on a serial line. VacuumCore gives it a set point, tells it to run or to stop, waits for the temperature to settle, and faults when it does not get there, does not stay, or cannot be read. What gives the heater its power is a device of its own.

It stands for:

- An Omron E5CC on an EL6021, by Modbus RTU (catalog/omron/e5cc.toml). Tried on a real one with a small heater.
- An Omega Platinum series controller (CNPT) on an EL6021, by Modbus RTU (catalog/omega/cnpt.toml). Tried on a real CN16DPT-305-C24 with a small heater; no other model has been.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `setpoint` | output | analog | yes | The analog output that carries the set point, scaled in °C. It holds the last one given, also in `off` and after All off. After the program starts it carries 0 °C until the first `temp.set`, whatever `min` is; the controller is told to stop then. |
| `temperature` | input | analog | yes | The analog input that reads the temperature, scaled in °C. It is judged only while settling and at temperature. |
| `run_output` | output | digital | yes | The digital output that says run or stop: on for as long as the controller is to run. On an instrument on a serial line it is a message, which takes about a tenth of a second and can be lost. |
| `alarm_input` | input | digital | no | An alarm of the controller: a status bit it reports, or a relay on a digital input. On means alarm, and no key inverts it. |
| `power` | input | analog | no | The analog input that reads the power the controller gives, in %. It is shown, and nothing is compared with it; when it is not valid nothing happens. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `min` | number | yes |  | The lowest set point. A lower one, zero too, is held to it and runs; it is not Off. |
| `max` | number | yes |  | The highest set point. A higher one is held to it; a recipe with a higher one is refused. It bounds what is asked for, not what the heater reaches. It must be a value that the set point's signal can carry. |
| `tolerance` | number | yes |  | How far the temperature may be from the set point, in °C either side. Exactly on the limit is within. |
| `settle_ms` | milliseconds | yes |  | How long the temperature must stay within tolerance to have settled. Leaving the tolerance starts it again, and so does each `temp.set`. |
| `settle_timeout_ms` | milliseconds | yes |  | How long settling may take, counted from the last `temp.set`, also one of the same temperature, so setting it again puts the fault off. It must be longer than `settle_ms`. It is the same for heating a little and a lot, and for cooling down. |
| `deviation_ms` | milliseconds | yes |  | How long the temperature may be out of tolerance once settled. Coming back within tolerance starts it again, and `temp.set` goes back to settling. At least two cycles. |
| `input_filter_ms` | milliseconds | no | 50 | How long the alarm must be on to be a fault. It delays nothing else. At least two cycles. |
| `on_fault` | `"off"`, `"hold"` | no | `"off"` | What a fault tells the controller. `off` is stop. `hold` leaves it running at the set point it had, for a part that must not cool; it runs on also when its temperature or its alarm cannot be read. The alarm and a lost bus are always stop, and so is Reset. |

From [tools/bench/heater/devices.toml](../../tools/bench/heater/devices.toml):

```toml
[[device]]
name = "tc_heater"
system = "heater"
type = "temperature_controller"
setpoint = "e5cc.sp"
temperature = "e5cc.pv"
run_output = "e5cc.run"
alarm_input = "e5cc.status.alarm_2"
power = "e5cc.mv"
min = 20.0
max = 60.0 # also the highest set point on the E5CC itself
tolerance = 2.0
settle_ms = 10000
settle_timeout_ms = 1800000
deviation_ms = 30000
```

## States

An interlock's condition or a behavior can require a settled state, or compare its reading
(`temperature_above` or `temperature_below`).

| State | Settled | Meaning |
| --- | --- | --- |
| `off` | yes | The controller is told to stop. It does not mean cool: the temperature is shown and not watched, and an interlock or a behavior that needs a cool part must ask for `temperature_below`. It starts here, and Off, Reset, and All off lead here. Only the alarm is watched. |
| `settling` | no | A set point was given and the controller is told to run. The temperature has not yet stayed within `tolerance` for `settle_ms`. It leaves when it has, on Off or All off, or on a fault. |
| `at_temperature` | yes | The temperature settled on the set point. It may be out of tolerance for up to `deviation_ms` while this state still holds, also for an interlock that requires it. |
| `fault` | no | The temperature did not settle or stay, cannot be read, or the alarm came on. With `on_fault` `off` the controller is told to stop; with `hold` it runs on at the set point it had, but for the alarm, which always stops it. Only Reset is taken; All off, or an interlock with `on_lost` that is lost, stops the controller and leaves the fault. |

```mermaid
stateDiagram-v2
    [*] --> off
    off --> settling : temp.set
    off --> fault : time, alarm
    settling --> at_temperature : time
    settling --> fault : time, settle_timeout
    at_temperature --> off : temp.off
    at_temperature --> off : all_off
    at_temperature --> settling : temp.set 0
    at_temperature --> fault : time, deviation
    at_temperature --> fault : inputs invalid, io_invalid
    at_temperature --> fault : time, alarm
    at_temperature --> fault : temp.set, io_invalid
    at_temperature --> fault : bus lost, io_invalid
    fault --> off : temp.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `off` | `settling` | temp.set | `settle`, `settle_starts_again`, `settle_timeout`, and 12 more |
| `off` | `fault` | time, alarm | `alarm_while_off` |
| `settling` | `at_temperature` | time | `settle`, `settle_starts_again`, `deviation`, and 10 more |
| `settling` | `fault` | time, settle_timeout | `settle_timeout`, `refused` |
| `at_temperature` | `off` | temp.off | `settle` |
| `at_temperature` | `off` | all_off | `all_off` |
| `at_temperature` | `settling` | temp.set 0 | `set_point_changes` |
| `at_temperature` | `fault` | time, deviation | `deviation`, `held_then_bus_lost`, `alarm_in_a_held_fault` |
| `at_temperature` | `fault` | inputs invalid, io_invalid | `invalid_temperature`, `all_off_in_a_held_fault` |
| `at_temperature` | `fault` | time, alarm | `alarm_at_temperature` |
| `at_temperature` | `fault` | temp.set, io_invalid | `set_point_in_the_cycle_of_a_fault` |
| `at_temperature` | `fault` | bus lost, io_invalid | `bus_lost` |
| `fault` | `off` | temp.reset | `settle_timeout`, `alarm_while_off`, `all_off_in_a_held_fault`, and 1 more |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `temp.set` | Set temperature | `min` to `max` | Service | Gives the set point, tells the controller to run, and starts settling, also at the temperature that is set already. In the cycle of a fault it is not sent. |
| `temp.off` | Off |  | Service | Tells the controller to stop. The set point stays where it is. It is taken in `off` and changes nothing. In a fault it is refused: Reset stops the controller, and so does All off. |
| `temp.reset` | Reset |  | Service | Clears a fault and leaves the controller in `off`, told to stop, also after a held fault. |

### What each state refuses

| State | `temp.set` | `temp.off` | `temp.reset` |
| --- | --- | --- | --- |
| `off` | accepted | accepted | refused: "not in fault" |
| `settling` | accepted | accepted | refused: "not in fault" |
| `at_temperature` | accepted | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

A value of `temp.set` that is not a finite number is refused: "not a number".

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `settle_timeout` | The temperature did not settle within `settle_timeout_ms` of the last `temp.set`: no power to the heater, a heater that is broken or too weak, a sensor that is not on the part, or too short a time. |
| `deviation` | Once settled, the temperature was out of tolerance for `deviation_ms` without a break: the heater lost its power, or the load changed by more than the controller can make up for. |
| `alarm` | `alarm_input` was on for `input_filter_ms` without a break. It is the one fault that also comes in `off`, and it comes again after a Reset for as long as the input is on. It always stops the controller, also with `on_fault` `hold`, and also when it comes on in another fault in which the controller runs on, whose place it takes. What the alarm means is set on the instrument. |
| `io_invalid` | The temperature or the alarm could not be believed while the controller was told to run, or the bus was lost: an instrument that does not answer, a sensor it reports as open, or a cut line. It faults at once, but an instrument on a serial line is called stale only after its own limit, 1 s unless the bus file says otherwise. |

What each leaves on the outputs, from the scenario named, run with each `on_fault`:

| Fault | On | `on_fault = "off"` | `on_fault = "hold"` | Scenario |
| --- | --- | --- | --- | --- |
| `settle_timeout` | time | `setpoint` 80, was 80; `run_output` off, was on | `setpoint` 80, was 80; `run_output` on, was on | `settle_timeout` |
| `deviation` | time | `setpoint` 80, was 80; `run_output` off, was on | `setpoint` 80, was 80; `run_output` on, was on | `deviation` |
| `alarm` | time | `setpoint` 80, was 80; `run_output` off, was on | `setpoint` 80, was 80; `run_output` off, was on | `alarm_at_temperature` |
| `io_invalid` | inputs invalid | `setpoint` 80, was 80; `run_output` off, was on | `setpoint` 80, was 80; `run_output` on, was on | `invalid_temperature` |
| `io_invalid` | temp.set | `setpoint` 80, was 80; `run_output` off, was on | `setpoint` 80, was 80; `run_output` on, was on | `set_point_in_the_cycle_of_a_fault` |
| `io_invalid` | bus lost | `setpoint` 80, was 80; `run_output` off, was on | `setpoint` 80, was 80; `run_output` off, was on | `bus_lost` |

## Readings

For the run screen, a log shape, and a result, as `system.device.reading`.

| Reading | Title | Unit | What it is | Meaning |
| --- | --- | --- | --- | --- |
| `setpoint` | Setpoint | the device's | setpoint | The last set point asked for, held to `min` and `max`. It stays in `off` and in a fault, where it still shows one that was refused by the fault. There is none before the first. |
| `temperature` | Temperature | the device's | measurement | The temperature the controller reports. There is none while it is not valid. |
| `power` | Heating power | % | measurement | The power the controller gives, in %. With its contactor open it may give power that goes nowhere. |

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `temp.set` | yes |
| `temp.off` | no |
| `temp.reset` | no |

What an interlock of another device can require of this one: the states `off`, `at_temperature`; or its reading `temperature_above` or `temperature_below` a value, in its unit.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `temp.off` | `temp.set` | `off` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `off`, `at_temperature`.
- A recipe parameter or a system setting can be the value of `temp.set`: `min` to `max`, in the device's unit.
- A recipe parameter or a system setting can be a `temperature_above` or `temperature_below` it is compared with: `min` to `max`, in the device's unit.
- A `command` node fails when the device is in `fault`.
- Retry sends `temp.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `settle`

A set point is given, the temperature settles on it, and Off stops the controller and leaves the set point.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 22 |  | `off` | 0 | off |  |
| 100 |  | `temp.set` 80 | `settling` | 80 | on |  |
| 3000 | `temperature` 79 |  | `settling` | 80 | on |  |
| 4000 |  |  | `at_temperature` | 80 | on |  |
| 5000 |  | `temp.off` | `off` | 80 | off |  |
| 5100 |  |  | `off` | 80 | off |  |

### `settle_starts_again`

The temperature overshoots while settling, and the settle time starts again.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `temp.set` 80 | `settling` | 80 | on |  |
| 2000 | `temperature` 79 |  | `settling` | 80 | on |  |
| 2500 | `temperature` 85 |  | `settling` | 80 | on |  |
| 4000 | `temperature` 81 |  | `settling` | 80 | on |  |
| 5000 |  |  | `at_temperature` | 80 | on |  |
| 5500 |  |  | `at_temperature` | 80 | on |  |

### `settle_timeout`

The temperature never reaches the set point; Reset leaves the controller off.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 22 | `temp.set` 80 | `settling` | 80 | on |  |
| 10000 |  |  | `fault` | 80 | off | `settle_timeout` |
| 11000 |  | `temp.reset` | `off` | 80 | off |  |
| 11100 |  |  | `off` | 80 | off |  |

### `deviation`

A short deviation is nothing; one of the deviation time is a fault.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 80 | `temp.set` 80 | `settling` | 80 | on |  |
| 1000 |  |  | `at_temperature` | 80 | on |  |
| 2000 | `temperature` 70 |  | `at_temperature` | 80 | on |  |
| 3900 | `temperature` 80 |  | `at_temperature` | 80 | on |  |
| 5000 | `temperature` 70 |  | `at_temperature` | 80 | on |  |
| 7000 |  |  | `fault` | 80 | off | `deviation` |
| 7500 |  |  | `fault` | 80 | off | `deviation` |

### `invalid_temperature`

A temperature that is not valid is nothing while off, and a fault at once while running.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | inputs invalid |  | `off` | 0 | off |  |
| 500 | `temperature` 80, inputs valid |  | `off` | 0 | off |  |
| 600 |  | `temp.set` 80 | `settling` | 80 | on |  |
| 1600 |  |  | `at_temperature` | 80 | on |  |
| 2000 | inputs invalid |  | `fault` | 80 | off | `io_invalid` |
| 2500 | inputs valid |  | `fault` | 80 | off | `io_invalid` |
| 3000 |  |  | `fault` | 80 | off | `io_invalid` |

### `alarm_at_temperature`

The alarm comes on at temperature: a flicker is nothing, and one that stays is a fault.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 80 | `temp.set` 80 | `settling` | 80 | on |  |
| 1000 |  |  | `at_temperature` | 80 | on |  |
| 2000 | `alarm_input` on |  | `at_temperature` | 80 | on |  |
| 2030 | `alarm_input` off |  | `at_temperature` | 80 | on |  |
| 3000 | `alarm_input` on |  | `at_temperature` | 80 | on |  |
| 3050 |  |  | `fault` | 80 | off | `alarm` |
| 3500 |  |  | `fault` | 80 | off | `alarm` |

### `alarm_while_off`

The alarm is a fault while off too, and again after a Reset while it is still on.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `alarm_input` on |  | `off` | 0 | off |  |
| 50 |  |  | `fault` | 0 | off | `alarm` |
| 1000 |  | `temp.reset` | `off` | 0 | off |  |
| 1050 |  |  | `fault` | 0 | off | `alarm` |
| 2000 | `alarm_input` off |  | `fault` | 0 | off | `alarm` |
| 2100 |  | `temp.reset` | `off` | 0 | off |  |
| 2500 |  |  | `off` | 0 | off |  |

### `held_then_bus_lost`

With `on_fault = "hold"` a deviation leaves the controller running; losing the bus asks for stop.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 80 | `temp.set` 80 | `settling` | 80 | on |  |
| 1000 |  |  | `at_temperature` | 80 | on |  |
| 2000 | `temperature` 70 |  | `at_temperature` | 80 | on |  |
| 4000 |  |  | `fault` | 80 | on | `deviation` |
| 5000 | bus lost |  | `fault` | 80 | off | `deviation` |
| 6000 | bus back |  | `fault` | 80 | off | `deviation` |
| 6500 |  |  | `fault` | 80 | off | `deviation` |

### `alarm_in_a_held_fault`

With `on_fault = "hold"` a deviation leaves the controller running; the alarm then stops it.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 80 | `temp.set` 80 | `settling` | 80 | on |  |
| 1000 |  |  | `at_temperature` | 80 | on |  |
| 2000 | `temperature` 90 |  | `at_temperature` | 80 | on |  |
| 4000 |  |  | `fault` | 80 | on | `deviation` |
| 5000 | `alarm_input` on |  | `fault` | 80 | on | `deviation` |
| 5050 |  |  | `fault` | 80 | off | `alarm` |
| 6000 | `alarm_input` off |  | `fault` | 80 | off | `alarm` |
| 6500 |  |  | `fault` | 80 | off | `alarm` |

### `all_off_in_a_held_fault`

All off in a held fault stops the controller; the fault stays until Reset.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 80 | `temp.set` 80 | `settling` | 80 | on |  |
| 1000 |  |  | `at_temperature` | 80 | on |  |
| 2000 | inputs invalid |  | `fault` | 80 | on | `io_invalid` |
| 3000 |  | `all_off` | `fault` | 80 | off | `io_invalid` |
| 4000 | inputs valid | `temp.reset` | `off` | 80 | off |  |
| 4100 |  |  | `off` | 80 | off |  |

### `set_point_in_the_cycle_of_a_fault`

With `on_fault = "hold"`, a set point given while the temperature is invalid is not sent.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 80 | `temp.set` 80 | `settling` | 80 | on |  |
| 1000 |  |  | `at_temperature` | 80 | on |  |
| 2000 | inputs invalid | `temp.set` 150 | `fault` | 80 | on | `io_invalid` |
| 2500 |  |  | `fault` | 80 | on | `io_invalid` |

### `bus_lost`

The bus is lost at temperature and comes back; the controller stays off until it is given a set point.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 80 | `temp.set` 80 | `settling` | 80 | on |  |
| 1000 |  |  | `at_temperature` | 80 | on |  |
| 2000 | bus lost |  | `fault` | 80 | off | `io_invalid` |
| 2500 | bus back |  | `fault` | 80 | off | `io_invalid` |
| 3000 |  | `temp.reset` | `off` | 80 | off |  |
| 3500 |  |  | `off` | 80 | off |  |

### `all_off`

All off at temperature.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 80 | `temp.set` 80 | `settling` | 80 | on |  |
| 1000 |  |  | `at_temperature` | 80 | on |  |
| 2000 |  | `all_off` | `off` | 80 | off |  |
| 2100 |  |  | `off` | 80 | off |  |

### `set_point_changes`

A new set point settles again, zero is held to `min` and does not switch off, and one above `max` is held to it.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 80 | `temp.set` 80 | `settling` | 80 | on |  |
| 1000 |  |  | `at_temperature` | 80 | on |  |
| 2000 |  | `temp.set` 0 | `settling` | 20 | on |  |
| 3000 |  | `temp.set` 500 | `settling` | 200 | on |  |
| 3500 |  |  | `settling` | 200 | on |  |

### `refused`

What is refused changes nothing.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `temp.reset`, refused: "not in fault" | `off` | 0 | off |  |
| 100 |  | `temp.set` NaN, refused: "not a number" | `off` | 0 | off |  |
| 200 |  | `temp.set` 80 | `settling` | 80 | on |  |
| 10200 |  |  | `fault` | 80 | off | `settle_timeout` |
| 11000 |  | `temp.off`, refused: "in fault: reset it first" | `fault` | 80 | off | `settle_timeout` |
| 11100 |  |  | `fault` | 80 | off | `settle_timeout` |

### `already_there`

A set point at the temperature it already has settles with no heat at all.

| t (ms) | Input | Command | State | `setpoint` out | `run_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 22 |  | `off` | 0 | off |  |
| 100 |  | `temp.set` 22 | `settling` | 22 | on |  |
| 1100 |  |  | `at_temperature` | 22 | on |  |
| 1500 |  |  | `at_temperature` | 22 | on |  |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| TEMP-A1 | The instrument holds the temperature with its own control loop. VacuumCore writes the set point and never corrects it; one that does not reach it or keep it faults. | [goal-17](../goals/goal-17-serial-instruments.md), [D180](../decisions.md) | scenario [`settle_timeout`](#settle_timeout), scenario [`deviation`](#deviation) |
| TEMP-A2 | The sensor is on the part that is heated, and reads it right. A sensor that has come off reads low, and the controller then heats without limit while the temperature looks low. | [goal-17](../goals/goal-17-serial-instruments.md), [D177](../decisions.md) | **not checked.** There is no second measurement. It ends in a settle timeout or a deviation, which stops the controller unless `on_fault` is `hold`; a cut-out on the heater is what protects it. |
| TEMP-A3 | The controller stops heating when it is told to stop. That it did is not watched. | [D177](../decisions.md) | **not checked.** The device does not read back whether the instrument runs. The heater's contactor is what is relied on. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| TEMP-A4 | The heater's power goes through a contactor on an output of its own, which another device switches. An instrument on a serial line keeps its last command when the line is cut, the bus is lost, or the program ends, and runs on. | [D177](../decisions.md) | **not checked.** The device does not know what gives the heater its power, and nothing refuses a device file without a contactor. |
| TEMP-A5 | The set point and the temperature are in °C, with the instrument's decimal point as the bus file says. With a wrong one, 80.0 °C is sent as 800 or as 8. | [goal-17](../goals/goal-17-serial-instruments.md), [D180](../decisions.md) | **not checked.** A signal scaled in another unit is refused, but one with no unit is taken as °C, and the decimal point is not compared with the instrument's. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| TEMP-A6 | Off is not cool. A part may be at its set point when the state becomes `off`, and the state holds at any temperature. | [D180](../decisions.md) | scenario [`settle`](#settle), test [`heats_settles_and_goes_off`](../../crates/vc-rt/tests/temperature.rs) |
| TEMP-A7 | The set point may stay in the instrument while it is off. One that is started from its own panel, or that starts by itself after a power cut, heats to the last set point, or to one stored in it, which may be higher, if its heater has power. | [D181](../decisions.md) | **not checked.** Whether the instrument runs while it is told to stop is not watched. Stop is sent again at each refresh. |
| TEMP-A8 | Asking for stop is right whenever the bus is lost, also for a tool that chose `hold`. A controller that was running stays off until Reset and a new set point. | [D70](../decisions.md), [D181](../decisions.md) | test [`a_lost_bus_stops_it_whatever_on_fault_says`](../../crates/vc-device/src/temperature.rs), test [`a_lost_bus_is_a_fault_and_nothing_starts_when_it_is_back`](../../crates/vc-rt/tests/temperature.rs), scenario [`bus_lost`](#bus_lost) |
| TEMP-A9 | While off, a temperature that is not valid is no fault. | [D181](../decisions.md) | test [`off_stops_and_leaves_the_set_point`](../../crates/vc-device/src/temperature.rs), scenario [`invalid_temperature`](#invalid_temperature) |
| TEMP-A10 | A set point that is at the temperature the part already has counts as reached with no heat at all. | [D180](../decisions.md) | scenario [`already_there`](#already_there) |

## What it does not do

- It does not protect against over-temperature, and is no safety function. That is a cut-out on the heater, in hardware.
- It does not switch the heater's power, and does not know whether the heater has any.
- It does not ramp. The set point goes to its new value at once; an instrument may have a ramp of its own, and `settle_timeout_ms` must then allow for it.
- It does not tune the instrument, and does not set its alarms, its input type, or its limits.
- It cannot cool. Going down it waits for the part to lose its heat, and that too ends in a settle timeout.

## For the tool builder

- Put the heater's power through a contactor on a digital output of a terminal with a watchdog, and make it a `contactor` device. Protect the heater with a thermal cut-out.
- Tie the two with an interlock on `temp.set` that requires the contactor `on`, with `on_lost = "temp.off"`, as tools/bench/heater/devices.toml does. Tie the contactor to the temperature with one on `contactor.on` that requires a `temperature_below`, with `on_lost = "contactor.off"`: a temperature that is too high, or not known, then cuts the power, also with `on_fault` `hold`.
- Set the input type on the instrument, and give the same decimal places in the bus file. Compare the temperature on the screen with the instrument's own display before the heater has power.
- Find out what the instrument does when its power comes back: it may run again by itself, and to a set point stored in it, not the last one VacuumCore gave. Set it to wait or to stay stopped, and its stored set point low.
- Pull the thermocouple, and see that the temperature is then not valid. An instrument may report a number for an open sensor and call it good.
- Take `settle_timeout_ms` from the longest heating and the longest cooling down the process asks for, with room, and `deviation_ms` from the longest disturbance that does no harm.
- With the heater on, open the contactor and see the controller go off; pull the serial line and see the fault.

## Where it was decided

- [D70](../decisions.md): A lost bus faults every device, including one with no inputs
- [D177](../decisions.md): A register is not an output, and a heater is two devices (Goal 17)
- [D180](../decisions.md): A temperature controller kind and a temperature condition (Goal 17)
- [D181](../decisions.md): How the temperature controller behaves (Goal 17)
- [Goal 17 — Serial instruments](../goals/goal-17-serial-instruments.md)
