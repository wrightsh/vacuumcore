<!-- Built by `cargo xtask device-docs` from the code, docs/devices/cryo_pump.toml, and docs/devices/cryo_pump.scenarios.toml. Do not edit it: change those and build again. -->

# Cryo pump

|  |  |
| --- | --- |
| In a device file | `type = "cryo_pump"` |
| State machine | [crates/vc-device/src/cryo.rs](../../crates/vc-device/src/cryo.rs) |
| VacuumCore | 0.25.0 |
| [Assumptions](#assumptions) | approved 2026-12-27 |

## What it is

A cryo pump: one digital output runs its helium compressor, and one analog input reads the temperature of its cold head, in kelvin or as the volts of a sensor whose curve is in the catalogue. A digital input may say that the compressor runs. VacuumCore starts the compressor, waits hours for the pump to get cold, and faults when it does not get cold or does not stay so. Regenerating it is a behavior's work.

It stands for:

- A cryo pump with a helium compressor that runs for as long as a contactor or a start contact is closed, and a silicon diode whose monitor gives out the sensor's voltage.
- The same with a monitor whose analog output is scaled in kelvin.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `compressor` | output | digital | yes | The digital output that runs the compressor: on for as long as it is to run, off to stop it. It is a level, not a pulse. |
| `temperature` | input | analog | yes | The analog input that reads the cold head: scaled in V with a `curve`, in K without one. An input with no unit is taken to be in K. |
| `running_input` | input | digital | no | The input that is on while the compressor runs, from its contactor or its own status contact. Without it a compressor that stops shows only when the pump warms. No key inverts it. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `curve` | a sensor curve in `catalog/` | no |  | The name of the sensor's curve in the catalogue, which turns its volts into kelvin along straight lines between the points. Volts off either end of the table are no temperature. |
| `cold_below_k` | number | yes |  | At or below this the pump is cold. It is what ends the cooling, and what a pump must get back to after Reset. |
| `warm_above_k` | number | yes |  | Above this a cold pump is too warm. It must be higher than `cold_below_k`, so that a pump at the edge does not go in and out of `cold`. |
| `cooldown_timeout_ms` | milliseconds | yes |  | How long the pump may take to get cold, in milliseconds: three hours are 10800000. It is counted from Start, and again from Reset; a second Start does not start it again. At least two cycles, and nothing says that a time is too short for a real pump. |
| `warm_ms` | milliseconds | yes |  | How long a cold pump may be above `warm_above_k`. Coming back to it or below starts the time again. At least two cycles. |
| `input_filter_ms` | milliseconds | no | 500 | How long the running input may be off while the compressor is told to run, also right after Start: longer than its contactor takes to close and its contact to come on. It does not delay an invalid input. At least two cycles. |
| `on_fault` | `"hold"`, `"off"` | no | `"hold"` | What a fault does to the compressor: `hold` leaves it as it was before that cycle, so that one that was running goes on, and `off` stops it, and the pump warms. A lost bus stops it either way. With either, the pump is no longer `cold`. |

From [tools/bench/cryo/devices.toml](../../tools/bench/cryo/devices.toml):

```toml
[[device]]
name = "cryo"
type = "cryo_pump"
compressor = "do.ch4"
temperature = "ai.ch1.value"
curve = "DT-500DRC-E1"
running_input = "di.ch6"
cold_below_k = 20.0
warm_above_k = 25.0
cooldown_timeout_ms = 90000
warm_ms = 3000
on_fault = "hold"
```

## States

An interlock's condition or a behavior can require a settled state, or compare its reading
(`temperature_above` or `temperature_below`).

| State | Settled | Meaning |
| --- | --- | --- |
| `off` | yes | The compressor is told to stop. The temperature is shown and not judged: a pump that has just been stopped is still cold, and one at rest may be at room temperature or on its way there. The program starts here. |
| `cooling` | no | The compressor is told to run and the pump has not been at or below `cold_below_k` since Start or Reset. It leaves when it is, on Stop, on All off, or on a fault. A pump that is still cold leaves it in the cycle it is started. |
| `cold` | yes | The compressor is told to run and the pump got to `cold_below_k`. It may since have warmed up to `warm_above_k` for good, or above it for less than `warm_ms`, while this state still holds, also for an interlock that requires it. It leaves on Stop, All off, or a fault. |
| `fault` | no | The pump did not get cold, did not stay so, its compressor does not run, or its temperature cannot be believed. The compressor is as `on_fault` says. Only Reset is taken; All off, or an interlock with `on_lost` that is lost, stops the compressor and leaves the fault. A held pump that gets cold again stays in the fault until Reset. |

```mermaid
stateDiagram-v2
    [*] --> off
    off --> cooling : cryo.start
    off --> cold : cryo.start
    off --> fault : cryo.start, io_invalid
    cooling --> off : cryo.stop
    cooling --> cold : temperature
    cooling --> fault : time, cooldown_timeout
    cooling --> fault : inputs invalid, io_invalid
    cooling --> fault : temperature, io_invalid
    cold --> off : cryo.stop
    cold --> off : all_off
    cold --> fault : time, warm
    cold --> fault : temperature, io_invalid
    cold --> fault : time, compressor_lost
    cold --> fault : inputs invalid, io_invalid
    cold --> fault : bus lost, io_invalid
    fault --> off : cryo.reset
    fault --> cooling : cryo.reset
    fault --> cold : cryo.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `off` | `cooling` | cryo.start | `cool_and_stop`, `no_running_input`, `curve`, and 4 more |
| `off` | `cold` | cryo.start | `warm`, `short_warming`, `compressor_lost`, and 8 more |
| `off` | `fault` | cryo.start, io_invalid | `started_with_an_invalid_input` |
| `cooling` | `off` | cryo.stop | `stop_after_a_held_fault` |
| `cooling` | `cold` | temperature | `cool_and_stop`, `no_running_input`, `curve`, and 3 more |
| `cooling` | `fault` | time, cooldown_timeout | `cooldown_timeout` |
| `cooling` | `fault` | inputs invalid, io_invalid | `invalid_input` |
| `cooling` | `fault` | temperature, io_invalid | `wire_off_in_kelvin` |
| `cold` | `off` | cryo.stop | `cool_and_stop` |
| `cold` | `off` | all_off | `all_off` |
| `cold` | `fault` | time, warm | `no_running_input`, `warm`, `held_fault_then_bus_lost`, and 3 more |
| `cold` | `fault` | temperature, io_invalid | `curve` |
| `cold` | `fault` | time, compressor_lost | `compressor_lost`, `compressor_never_runs` |
| `cold` | `fault` | inputs invalid, io_invalid | `reset_with_an_invalid_input` |
| `cold` | `fault` | bus lost, io_invalid | `bus_lost` |
| `fault` | `off` | cryo.reset | `started_with_an_invalid_input`, `bus_lost`, `all_off_in_a_held_fault`, and 1 more |
| `fault` | `cooling` | cryo.reset | `cooldown_timeout`, `warm`, `stop_after_a_held_fault` |
| `fault` | `cold` | cryo.reset | `reset_with_an_invalid_input` |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `cryo.start` | Start |  | Service | Runs the compressor and waits for the pump to get cold. If there is no believable temperature it faults in the same cycle and the compressor stays off. While the compressor is running it is taken and changes nothing. |
| `cryo.stop` | Stop |  | Service | Stops the compressor, and the pump warms: getting it cold again takes hours. While the pump is off it is taken and changes nothing. It is refused in a fault, also when `hold` left the compressor on: Reset first, or All off. |
| `cryo.reset` | Reset |  | Service | Clears a fault. It does not stop a compressor that runs: the pump is then `cooling`, with the whole `cooldown_timeout_ms` again, and `cold` at once if it is. One that is off stays off. |

### What each state refuses

| State | `cryo.start` | `cryo.stop` | `cryo.reset` |
| --- | --- | --- | --- |
| `off` | accepted | accepted | refused: "not in fault" |
| `cooling` | accepted | accepted | refused: "not in fault" |
| `cold` | accepted | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `cooldown_timeout` | The pump did not get to `cold_below_k` within `cooldown_timeout_ms` of Start or Reset: a poor insulating vacuum, a heat load, a compressor that is off or low on helium, a worn cold head, or too short a time. |
| `warm` | A cold pump was above `warm_above_k` for `warm_ms` without a break: too much gas, a pump that is full, heat from the chamber, or a compressor that failed. |
| `compressor_lost` | The running input was off for `input_filter_ms` while the compressor was told to run: it never started, it stopped by itself, or its contact or wire failed. Only a pump with a `running_input` has it. |
| `io_invalid` | There was no believable temperature while the compressor was told to run: a terminal flagged an input, the volts are off the sensor's curve, or the reading is below 1 K. Or the bus was lost. It faults at once, with no filter. |

What each leaves on the outputs, from the scenario named, run with each `on_fault`:

| Fault | On | `on_fault = "hold"` | `on_fault = "off"` | Scenario |
| --- | --- | --- | --- | --- |
| `cooldown_timeout` | time | `compressor` on, was on | `compressor` off, was on | `cooldown_timeout` |
| `warm` | time | `compressor` on, was on | `compressor` off, was on | `no_running_input` |
| `compressor_lost` | time | `compressor` on, was on | `compressor` off, was on | `compressor_lost` |
| `io_invalid` | temperature | `compressor` on, was on | `compressor` off, was on | `curve` |
| `io_invalid` | inputs invalid | `compressor` on, was on | `compressor` off, was on | `invalid_input` |
| `io_invalid` | cryo.start | `compressor` off, was off | `compressor` off, was off | `started_with_an_invalid_input` |
| `io_invalid` | bus lost | `compressor` off, was on | `compressor` off, was on | `bus_lost` |

## Readings

For the run screen, a log shape, and a result, as `system.device.reading`.

| Reading | Title | Unit | What it is | Meaning |
| --- | --- | --- | --- | --- |
| `temperature` | Temperature | the device's | measurement | The temperature of the cold head in kelvin, in every state. There is none while the bus is lost, a terminal flags an input, the volts are off the curve, or the reading is below 1 K. |

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `cryo.start` | yes |
| `cryo.stop` | no |
| `cryo.reset` | no |

What an interlock of another device can require of this one: the states `off`, `cold`; or its reading `temperature_above` or `temperature_below` a value, in its unit.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `cryo.stop` | `cryo.start` | `off` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `off`, `cold`.
- A recipe parameter or a system setting can be a `temperature_above` or `temperature_below` it is compared with: the coldest its `curve` has, or 1 K to the warmest, or 400 K, in the device's unit.
- A `command` node fails when the device is in `fault`.
- Retry sends `cryo.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `cool_and_stop`

The pump is started, gets cold in time, and is stopped; what the temperature does after that is not judged.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 290 |  | `off` | off |  |
| 1000 |  | `cryo.start` | `cooling` | on |  |
| 1200 | `running_input` on |  | `cooling` | on |  |
| 4000 | `temperature` 60 |  | `cooling` | on |  |
| 6000 | `temperature` 15 |  | `cold` | on |  |
| 8000 |  | `cryo.stop` | `off` | off |  |
| 8100 | `running_input` off |  | `off` | off |  |
| 9000 | `temperature` 100 |  | `off` | off |  |
| 9500 |  |  | `off` | off |  |

### `no_running_input`

A pump with no running input works the same, and a compressor that is not running shows only in the temperature.

Without `running_input`.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 290 |  | `off` | off |  |
| 100 |  | `cryo.start` | `cooling` | on |  |
| 3000 | `temperature` 15 |  | `cold` | on |  |
| 5000 | `temperature` 30 |  | `cold` | on |  |
| 6000 |  |  | `fault` | on | `warm` |
| 6500 |  |  | `fault` | on | `warm` |

### `curve`

With a curve the input is the sensor's volts: 0.4045 V is 290 K and 1.839 V is 15 K; 0 V, from a wire that is off, is no temperature.

With `curve = "DT-500DRC-E1"`.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 0.4045 |  | `off` | off |  |
| 100 |  | `cryo.start` | `cooling` | on |  |
| 200 | `running_input` on |  | `cooling` | on |  |
| 3000 | `temperature` 1.839 |  | `cold` | on |  |
| 5000 | `temperature` 0 |  | `fault` | on | `io_invalid` |
| 5500 |  |  | `fault` | on | `io_invalid` |

### `cooldown_timeout`

The pump does not get cold in time; its compressor runs on, and Reset gives it the whole time again.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 290 | `cryo.start` | `cooling` | on |  |
| 100 | `running_input` on |  | `cooling` | on |  |
| 5000 | `temperature` 40 |  | `cooling` | on |  |
| 7000 |  | `cryo.start` | `cooling` | on |  |
| 10000 |  |  | `fault` | on | `cooldown_timeout` |
| 12000 |  | `cryo.reset` | `cooling` | on |  |
| 20000 | `temperature` 18 |  | `cold` | on |  |
| 20500 |  |  | `cold` | on |  |

### `warm`

A cold pump is too warm for `warm_ms`; Reset leaves its compressor running, and it is cooling until it is cold again.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 2000 | `temperature` 30 |  | `cold` | on |  |
| 3000 |  |  | `fault` | on | `warm` |
| 4000 | `temperature` 22 |  | `fault` | on | `warm` |
| 5000 |  | `cryo.reset` | `cooling` | on |  |
| 6000 | `temperature` 19 |  | `cold` | on |  |
| 6500 |  |  | `cold` | on |  |

### `short_warming`

A cold pump is too warm for less than `warm_ms`, twice, and then stays between the two limits: it counts as cold throughout.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 2000 | `temperature` 30 |  | `cold` | on |  |
| 2900 | `temperature` 25 |  | `cold` | on |  |
| 3000 | `temperature` 30 |  | `cold` | on |  |
| 3900 | `temperature` 24 |  | `cold` | on |  |
| 8000 |  |  | `cold` | on |  |

### `compressor_lost`

The compressor stops by itself while the pump is cold: a fault after the filter, long before the pump is warm.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 2000 | `running_input` off |  | `cold` | on |  |
| 2400 | `running_input` on |  | `cold` | on |  |
| 3000 | `running_input` off |  | `cold` | on |  |
| 3500 |  |  | `fault` | on | `compressor_lost` |
| 4000 |  |  | `fault` | on | `compressor_lost` |

### `compressor_never_runs`

The compressor does not start, and the pump is still cold from before: it counts as cold until the filter is over.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 15 |  | `off` | off |  |
| 1000 |  | `cryo.start` | `cold` | on |  |
| 1500 |  |  | `fault` | on | `compressor_lost` |
| 2000 |  |  | `fault` | on | `compressor_lost` |

### `invalid_input`

An invalid input is nothing while the pump is off, and a fault at once while it runs.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 290, inputs invalid |  | `off` | off |  |
| 500 | inputs valid |  | `off` | off |  |
| 1000 |  | `cryo.start` | `cooling` | on |  |
| 1100 | `running_input` on |  | `cooling` | on |  |
| 3000 | inputs invalid |  | `fault` | on | `io_invalid` |
| 3500 | inputs valid |  | `fault` | on | `io_invalid` |
| 4000 |  |  | `fault` | on | `io_invalid` |

### `wire_off_in_kelvin`

An input in kelvin whose wire comes off reads 0 K, which is no temperature: a fault, not a cold pump.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 290 | `cryo.start` | `cooling` | on |  |
| 2000 | `temperature` 0 |  | `fault` | on | `io_invalid` |
| 2500 |  |  | `fault` | on | `io_invalid` |

### `started_with_an_invalid_input`

A Start while there is no valid temperature faults in the same cycle, and the compressor is never switched on.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 290, inputs invalid |  | `off` | off |  |
| 1000 |  | `cryo.start` | `fault` | off | `io_invalid` |
| 2000 | inputs valid |  | `fault` | off | `io_invalid` |
| 2500 |  | `cryo.reset` | `off` | off |  |
| 3000 |  |  | `off` | off |  |

### `reset_with_an_invalid_input`

Reset while there is still no valid temperature faults again in the same cycle, and the compressor runs on.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 1000 | inputs invalid |  | `fault` | on | `io_invalid` |
| 2000 |  | `cryo.reset` | `fault` | on | `io_invalid` |
| 3000 | inputs valid |  | `fault` | on | `io_invalid` |
| 3500 |  | `cryo.reset` | `cold` | on |  |
| 4000 |  |  | `cold` | on |  |

### `bus_lost`

The bus is lost with the pump cold and comes back; the compressor stays off until Reset and a new Start.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 2000 | bus lost |  | `fault` | off | `io_invalid` |
| 2500 | bus back, `running_input` off |  | `fault` | off | `io_invalid` |
| 3500 |  | `cryo.reset` | `off` | off |  |
| 4500 |  | `cryo.start` | `cold` | on |  |
| 4600 | `running_input` on |  | `cold` | on |  |
| 5500 |  |  | `cold` | on |  |

### `bus_lost_while_off`

The bus is lost while the pump is off, and nothing happens.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `temperature` 290 |  | `off` | off |  |
| 1000 | bus lost |  | `off` | off |  |
| 2000 | bus back |  | `off` | off |  |
| 2500 |  |  | `off` | off |  |

### `held_fault_then_bus_lost`

A fault leaves the compressor running; losing the bus switches it off, and it stays off when the bus is back.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 1000 | `temperature` 30 |  | `cold` | on |  |
| 2000 |  |  | `fault` | on | `warm` |
| 4000 | bus lost |  | `fault` | off | `warm` |
| 5000 | bus back |  | `fault` | off | `warm` |
| 5500 |  |  | `fault` | off | `warm` |

### `all_off`

All off stops the compressor of a cold pump, which then warms.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 2000 |  | `all_off` | `off` | off |  |
| 2100 | `running_input` off |  | `off` | off |  |
| 3000 | `temperature` 30 |  | `off` | off |  |
| 4500 |  |  | `off` | off |  |

### `all_off_in_a_held_fault`

All off in a held fault stops the compressor; the fault stays, and Reset then leads to off.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 1000 | `temperature` 30 |  | `cold` | on |  |
| 2000 |  |  | `fault` | on | `warm` |
| 3000 |  | `all_off` | `fault` | off | `warm` |
| 4000 |  | `cryo.reset` | `off` | off |  |
| 4500 |  |  | `off` | off |  |

### `stop_after_a_held_fault`

Stop is refused in a fault, with the compressor running on; after Reset it is taken.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 1000 | `temperature` 30 |  | `cold` | on |  |
| 2000 |  |  | `fault` | on | `warm` |
| 3000 |  | `cryo.stop`, refused: "in fault: reset it first" | `fault` | on | `warm` |
| 4000 |  | `cryo.reset` | `cooling` | on |  |
| 5000 |  | `cryo.stop` | `off` | off |  |
| 5500 |  |  | `off` | off |  |

### `off_in_a_fault`

With `on_fault = "off"` a pump that is too warm loses its compressor as well, and Reset leads to off.

With `on_fault = "off"`.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 15 | `cryo.start` | `cold` | on |  |
| 1000 | `temperature` 30 |  | `cold` | on |  |
| 2000 |  |  | `fault` | off | `warm` |
| 2100 | `running_input` off |  | `fault` | off | `warm` |
| 3000 |  | `cryo.reset` | `off` | off |  |
| 3500 |  |  | `off` | off |  |

### `refused`

What is refused changes nothing, and neither does a Start or Stop that asks for what is so already.

| t (ms) | Input | Command | State | `compressor` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `running_input` on, `temperature` 290 | `cryo.reset`, refused: "not in fault" | `off` | off |  |
| 100 |  | `cryo.stop` | `off` | off |  |
| 200 |  | `cryo.start` | `cooling` | on |  |
| 1000 |  | `cryo.start` | `cooling` | on |  |
| 2000 | `temperature` 15 |  | `cold` | on |  |
| 3000 |  | `cryo.start` | `cold` | on |  |
| 3500 |  |  | `cold` | on |  |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| CRYO-A1 | The compressor runs for as long as the output is on and stops when it is off. One that is started by a pulse, or that can be run from its own panel as well, may go on running while the device says `off`. | [D202](../decisions.md) | **not checked.** The running input is looked at only while the compressor is told to run. One that stays on after Stop is shown and is no fault. |
| CRYO-A2 | The compressor may be started again right after it was stopped, and as often as it is told to. | [D202](../decisions.md) | **not checked.** The device takes Start in every state but `fault`, and keeps no time off. The Helix 9600 of the SJ-26 needs none, by its user (2026-12-27). Another compressor may. |
| CRYO-A4 | One temperature stands for the whole pump. The first stage and its radiation shield may be too warm while the cold head is cold. | [D202](../decisions.md) | **not checked.** There is one temperature input. |
| CRYO-A12 | The pump has a relief valve of its own. As it warms, the gas it holds comes back, and with its valves shut the pressure in it goes far above atmosphere. | [D202](../decisions.md) | **not checked.** The device has no pressure of the pump, and stops the compressor on All off whatever the valves are doing. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| CRYO-A5 | `curve` is the curve of the sensor, and what the input reads is the sensor's own voltage. With the wrong curve the temperature is wrong and looks good. | [D204](../decisions.md) | **not checked.** The volts are not compared with anything. The Lake Shore DRC-80 was made with either of two curves, D and E1, and which one a monitor has is on its PROM U13. |
| CRYO-A6 | A sensor or a wire that fails reads as no temperature: 0 V is off the curve, and an input in kelvin then reads below 1 K. It is a fault at once, not a cold pump. One that fails to a value in between is believed. | [D204](../decisions.md), [D208](../decisions.md) | scenario [`curve`](#curve), scenario [`wire_off_in_kelvin`](#wire_off_in_kelvin), test [`a_reading_near_0_k_is_no_temperature`](../../crates/vc-device/src/cryo.rs), test [`a_dead_sensor_and_a_stopped_compressor_are_faults`](../../crates/vc-rt/tests/cryo.rs) |
| CRYO-A13 | The output's terminal switches off by itself when process data stops, so a crash of the program stops the compressor. | [D24](../decisions.md), bench: docs/target-setup.md, Fault and shutdown checks (step 1.8) and Fault checks with the analog and relay outputs (Goal 2 step 2.7) | **not checked.** It is the terminal's own watchdog, which the device file does not look at. The bench showed it for an EL2008 and an EL2624. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| CRYO-A3 | Cold means that it pumps. A pump that is full, or whose reading is stuck at a cold value, still says `cold`, and an interlock that requires `cold` keeps its valve open. | [D207](../decisions.md) | **not checked.** The device has the temperature and nothing else. Only the chamber's pressure shows it. |
| CRYO-A7 | `cooldown_timeout_ms` is longer than the slowest cool-down. One that is too short faults a good pump every time; with `hold` its compressor runs on, and with `off` the pump never gets cold. | [D202](../decisions.md), [D208](../decisions.md) | **not checked.** It is not compared with anything: a device file with 5 s is taken, as the bench needs one. |
| CRYO-A8 | Until `warm_ms` and `input_filter_ms` are over, a pump that is too warm or whose compressor is off may still count as `cold`. A pump that is still cold from before counts as cold in the cycle it is started, before anything shows that its compressor runs. | [D202](../decisions.md) | scenario [`short_warming`](#short_warming), scenario [`compressor_never_runs`](#compressor_never_runs), test [`a_pump_still_cold_is_cold_at_once`](../../crates/vc-device/src/cryo.rs), test [`the_running_input_must_follow_the_compressor`](../../crates/vc-device/src/cryo.rs) |
| CRYO-A9 | A Reset never warms the pump: it leaves a running compressor running, unlike every other kind's. Each Reset gives the pump the whole cool-down time again, so one that is reset again and again never gets cold and is never given up. | [D202](../decisions.md) | scenario [`warm`](#warm), scenario [`cooldown_timeout`](#cooldown_timeout), test [`reset_leaves_a_running_compressor_running`](../../crates/vc-device/src/cryo.rs), test [`a_cold_pump_that_warms_faults_and_reset_cools_it_again`](../../crates/vc-rt/tests/cryo.rs) |
| CRYO-A10 | Stopping the compressor is right on All off, whenever the bus is lost, and when the program ends, also for a tool that chose `hold` and a pump held in a fault, though the pump then warms and is lost for hours. It stays off until it is started again, after a fault only once it is Reset. | [D24](../decisions.md), [D68](../decisions.md), [D70](../decisions.md), [D202](../decisions.md) | scenario [`all_off`](#all_off), scenario [`all_off_in_a_held_fault`](#all_off_in_a_held_fault), scenario [`bus_lost`](#bus_lost), scenario [`held_fault_then_bus_lost`](#held_fault_then_bus_lost), test [`a_lost_bus_stops_the_compressor_whatever_on_fault_says`](../../crates/vc-device/src/cryo.rs), test [`all_off_a_lost_bus_and_the_end_stop_the_compressor`](../../crates/vc-rt/tests/cryo.rs) |
| CRYO-A11 | Off is not warm. A pump that was stopped gives off its gas as it warms, for hours, and the state does not say when it is done. What needs a warm pump, such as roughing it, must ask for `temperature_above`. | [D202](../decisions.md), [D203](../decisions.md) | scenario [`cool_and_stop`](#cool_and_stop), test [`starts_off_and_does_not_judge_the_temperature`](../../crates/vc-device/src/cryo.rs) |

## What it does not do

- It does not regenerate the pump: no purge, no heater, no roughing, and no count of the gas it has taken. That is for behaviors, with the valves and heaters as devices of their own.
- It does not switch the high-vacuum valve. Closing it when the pump is no longer cold is an interlock's work.
- It does not know that a pump is full, or that a reading is frozen.
- It does not read the helium pressure, the compressor's own faults, its water, or a second temperature.
- It does not drive a compressor that needs a pulse, or one contact to start and another to stop, and does not invert the running input.
- It does not start the compressor again after a fault that stopped it, All off, or a lost bus, however cold the pump still is.
- It does not count the hours since the last regeneration, or warn of a pump that takes longer and longer to get cold.

## For the tool builder

- Read the volts at the monitor's output beside the monitor's own display, at room temperature and cold, and compare the kelvin on the screen with it. That is what tells the curves apart.
- Interlock the high-vacuum valve's `valve.open` on the pump being `cold`, with `on_lost = "valve.close"`: a fault, Stop, and All off then shut it.
- Wire `running_input`. A compressor that stops is then a fault within a second, not when the pump has warmed past `warm_above_k`.
- Time a cool-down from room temperature and set `cooldown_timeout_ms` with room over the slowest. Take `warm_above_k` and `warm_ms` from the warmest the pump gets in a good run, as when the chamber is opened to it.
- Leave `on_fault` at `hold` unless a compressor that runs on in a fault does harm. Set it to `off` and any short loss of the reading costs a cool-down.
- Check whether the compressor needs a time off before it is started again. If it does, the operator or a behavior has to keep it: the device does not.
- At the bench, start and stop it and see the contact follow; pull the sensor's wire with the compressor running to see `io_invalid`; and pull the bus cable to see the compressor stop.

## Where it was decided

- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D68](../decisions.md): All off and fault reactions are never interlocked (Goal 6)
- [D70](../decisions.md): A lost bus faults every device, including one with no inputs
- [D202](../decisions.md): What a cryo pump is (Goal 21)
- [D203](../decisions.md): A temperature in kelvin in a condition (Goal 21)
- [D204](../decisions.md): A sensor's curve is a file (Goal 21)
- [D207](../decisions.md): The simulated cryo pump and its faults (Goal 21)
- [D208](../decisions.md): What a cryo pump does not believe, and what it leaves to the builder (Goal 21)
