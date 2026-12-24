<!-- Built by `cargo xtask device-docs` from the code, docs/devices/throttle_valve.toml, and docs/devices/throttle_valve.scenarios.toml. Do not edit it: change those and build again. -->

# Throttle valve

|  |  |
| --- | --- |
| In a device file | `type = "throttle_valve"` |
| State machine | [crates/vc-device/src/throttle_valve.rs](../../crates/vc-device/src/throttle_valve.rs) |
| VacuumCore | 0.15.0 |
| [Assumptions](#assumptions) | approved 2026-12-23 |

## What it is

A throttle valve that holds a pressure with its own control loop, from a transducer wired to it. An analog output gives it the pressure set point, two digital outputs drive its manual open and close lines, two analog inputs read pressure and position, and two digital inputs read its limit switches. VacuumCore opens it, closes it, or gives it a set point, waits for it to get there, and switches every output off when it does not get there or the pressure does not stay.

It stands for:

- The MKS 153E on its analog and TTL interface, with set point, pressure, and position at 0 to 10 V. It has not been tried on a real one yet.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `setpoint` | output | analog | yes | The analog output the valve takes its pressure set point from, scaled in pressure in the bus file. It is zero in every state but `settling` and `controlling`. A pressure above the end of its scale is written as the end. |
| `pressure` | input | analog | yes | The analog input that reads the valve's pressure output, scaled in the unit of the set point. It is judged only while settling and controlling, and not at a set point of zero. |
| `position` | input | analog | yes | The analog input that reads the valve's position output, in % open. It is shown, and nothing is compared with it; but when its terminal flags it, that is `io_invalid`, also while the pressure is held. |
| `open_output` | output | digital | yes | The digital output that drives the manual open line: on for as long as the valve is to be open. It is on with a set point of zero too. |
| `close_output` | output | digital | yes | The digital output that drives the manual close line: on for as long as the valve is to be closed. It is never on together with the open line. |
| `open_input` | input | digital | yes | The open limit switch: on when the valve is fully open. It is used to arrive, and for `both_limits`, and no key inverts it. |
| `closed_input` | input | digital | yes | The closed limit switch: on when the valve is fully closed. It is used to arrive, and for `both_limits`, and no key inverts it. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `full_scale` | number | yes |  | The full scale of the valve's transducer, and the largest set point. A larger one is held to it; a recipe with a larger one is refused. It is not compared with the scale of either signal. |
| `tolerance_pct` | number | yes |  | How far the pressure may be from the set point, in % of the set point, not of `full_scale`. Exactly on the limit is within. At most 100. |
| `min_tolerance` | number | yes |  | The tolerance is never smaller than this, so that it can be met at a low set point. A set point no larger than this counts as reached with no pressure at all. It is not compared with `full_scale`. |
| `settle_ms` | milliseconds | yes |  | How long the pressure must stay within tolerance to have settled. Leaving the tolerance starts it again, and so does each `apc.set_pressure`. |
| `settle_timeout_ms` | milliseconds | yes |  | How long settling may take, counted from the last `apc.set_pressure`, also one of the same pressure, so setting it again puts the fault off. Must be longer than `settle_ms`. A set point of zero uses `travel_timeout_ms` instead. |
| `deviation_ms` | milliseconds | yes |  | How long the pressure may be out of tolerance once settled. Coming back within tolerance starts it again, and `apc.set_pressure` goes back to settling. At least two cycles. |
| `travel_timeout_ms` | milliseconds | yes |  | How long the valve may take to reach a limit switch, counted from the command. A second Open or Close on the way does not start it again; the opposite command does, and so does each set point of zero. At least two cycles. |
| `input_filter_ms` | milliseconds | no | 50 | How long both limit switches may be on before it is `both_limits`; the fault comes when the time is reached. It delays nothing else: not arrival, and not an invalid input. At least two cycles, and any longer time is taken. |
| `on_fault` | `"off"` | no | `"off"` | What a fault does to the outputs. `off` is the only choice, and it means the outputs, not the valve: they go off, and the valve is left to itself. |

From [tools/bench/apc/devices.toml](../../tools/bench/apc/devices.toml):

```toml
[[device]]
name = "apc1"
type = "throttle_valve"
setpoint = "ao.setpoint"
pressure = "ai.pressure"
position = "ai.position"
open_output = "relay.ch1"
close_output = "relay.ch2"
open_input = "di.ch2"
closed_input = "di.ch3"
full_scale = 1000.0
tolerance_pct = 5.0
min_tolerance = 2.0
settle_ms = 200
settle_timeout_ms = 3000
deviation_ms = 1000
travel_timeout_ms = 1000
```

## States

An interlock's condition or a behavior can require a settled state, and no other.

| State | Settled | Meaning |
| --- | --- | --- |
| `idle` | no | Every output is off and the valve is left to itself; where it then goes is the valve's own business. It starts here, and Reset and All off lead here. The inputs are shown and not watched, and no interlock or behavior can ask for this state. |
| `opening` | no | The open line is on and the open limit switch has not been reached. It leaves on that switch, on another command, on All off, or on a fault. |
| `open` | yes | The open limit switch was reached, and the open line stays on. That the valve is still there is not watched: it stays `open` when the switch goes off again. It leaves on another command, on All off, or on a fault. |
| `closing` | no | The close line is on and the closed limit switch has not been reached. It leaves on that switch, on another command, on All off, or on a fault. |
| `closed` | yes | The closed limit switch was reached, and the close line stays on. That the valve is still there is not watched: it stays `closed` when the switch goes off again. It leaves on another command, on All off, or on a fault. |
| `settling` | no | A set point was given, and the pressure has not yet stayed within tolerance for `settle_ms`. With a set point of zero the open line is on, and it waits for the open limit switch instead. |
| `controlling` | yes | The pressure settled on the set point. It may be out of tolerance for up to `deviation_ms` while this state still holds, also for an interlock that requires it. At a set point of zero it means only that the open limit switch was reached, and no pressure ends it. |
| `fault` | no | The valve did not arrive, the pressure did not settle or stay, or the inputs cannot be believed. Every output is off, so the valve is left to itself as in `idle`. Only Reset is taken; All off leaves the fault. |

```mermaid
stateDiagram-v2
    [*] --> idle
    idle --> opening : apc.open
    idle --> open : apc.open
    idle --> closing : apc.close
    idle --> closed : apc.close
    idle --> settling : apc.set_pressure
    idle --> settling : apc.set_pressure 0
    idle --> fault : apc.set_pressure, io_invalid
    opening --> open : open_input on, position
    opening --> open : open_input on, position, pressure
    opening --> closing : apc.close
    opening --> fault : time, travel_timeout
    open --> closing : apc.close
    open --> closed : apc.close
    open --> fault : time, both_limits
    closing --> closed : closed_input on, position
    closing --> fault : time, travel_timeout
    closed --> idle : all_off
    closed --> fault : inputs invalid, io_invalid
    closed --> fault : bus lost, io_invalid
    settling --> controlling : time
    settling --> controlling : open_input on, position
    settling --> fault : time, settle_timeout
    settling --> fault : time, travel_timeout
    controlling --> idle : all_off
    controlling --> opening : apc.open
    controlling --> settling : apc.set_pressure
    controlling --> fault : time, deviation
    controlling --> fault : bus lost, io_invalid
    fault --> idle : apc.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `idle` | `opening` | apc.open | `open_and_close`, `zero_put_off`, `direction_changed`, and 5 more |
| `idle` | `open` | apc.open | `both_limits_while_idle`, `limit_switches_swapped` |
| `idle` | `closing` | apc.close | `travel_timeout`, `refused` |
| `idle` | `closed` | apc.close | `invalid_input`, `bus_lost_while_closed`, `all_off_while_closed` |
| `idle` | `settling` | apc.set_pressure | `set_pressure`, `settle_starts_again`, `settle_timeout`, and 7 more |
| `idle` | `settling` | apc.set_pressure 0 | `zero`, `zero_never_opens`, `zero_put_off` |
| `idle` | `fault` | apc.set_pressure, io_invalid | `commanded_with_an_invalid_input` |
| `opening` | `open` | open_input on, position | `open_and_close`, `both_limits`, `leaves_the_limit_switch`, and 1 more |
| `opening` | `open` | open_input on, position, pressure | `set_pressure` |
| `opening` | `closing` | apc.close | `direction_changed` |
| `opening` | `fault` | time, travel_timeout | `zero_put_off`, `all_off_in_a_fault`, `limit_switches_swapped` |
| `open` | `closing` | apc.close | `open_and_close` |
| `open` | `closed` | apc.close | `limit_switches_swapped` |
| `open` | `fault` | time, both_limits | `both_limits`, `both_limits_while_idle` |
| `closing` | `closed` | closed_input on, position | `open_and_close` |
| `closing` | `fault` | time, travel_timeout | `travel_timeout`, `direction_changed`, `refused` |
| `closed` | `idle` | all_off | `all_off_while_closed`, `limit_switches_swapped` |
| `closed` | `fault` | inputs invalid, io_invalid | `invalid_input` |
| `closed` | `fault` | bus lost, io_invalid | `bus_lost_while_closed` |
| `settling` | `controlling` | time | `set_pressure`, `settle_starts_again`, `short_deviation`, and 5 more |
| `settling` | `controlling` | open_input on, position | `zero` |
| `settling` | `fault` | time, settle_timeout | `settle_timeout`, `settle_timeout_put_off` |
| `settling` | `fault` | time, travel_timeout | `zero_never_opens`, `zero_put_off` |
| `controlling` | `idle` | all_off | `all_off` |
| `controlling` | `opening` | apc.open | `set_pressure` |
| `controlling` | `settling` | apc.set_pressure | `new_set_point`, `zero` |
| `controlling` | `fault` | time, deviation | `deviation` |
| `controlling` | `fault` | bus lost, io_invalid | `bus_lost` |
| `fault` | `idle` | apc.reset | `settle_timeout`, `zero_put_off`, `travel_timeout`, and 3 more |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `apc.open` | Open |  | Service | Switches the open line on and the set point to zero, and gives up holding a pressure. When the valve is `open` or `opening` it is taken and changes nothing, also when an open valve has left its switch. |
| `apc.close` | Close |  | Service | Switches the close line on and the set point to zero, and gives up holding a pressure. When the valve is `closed` or `closing` it is taken and changes nothing, also when a closed valve has left its switch. |
| `apc.set_pressure` | Set pressure | 0 to `full_scale` | Service | Switches both lines off and gives the valve the set point, which starts settling, also for the pressure that is set already. Zero, or less, opens the valve: the open line is on as well. An interlock that names it blocks every value, zero too; one that names only `apc.open` does not block it, also not at zero. |
| `apc.reset` | Reset |  | Service | Clears a fault and leaves the valve `idle`, with every output off. It does not bring the old set point back, and does not move the valve. |

### What each state refuses

| State | `apc.open` | `apc.close` | `apc.set_pressure` | `apc.reset` |
| --- | --- | --- | --- | --- |
| `idle` | accepted | accepted | accepted | refused: "not in fault" |
| `opening` | accepted | accepted | accepted | refused: "not in fault" |
| `open` | accepted | accepted | accepted | refused: "not in fault" |
| `closing` | accepted | accepted | accepted | refused: "not in fault" |
| `closed` | accepted | accepted | accepted | refused: "not in fault" |
| `settling` | accepted | accepted | accepted | refused: "not in fault" |
| `controlling` | accepted | accepted | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

A value of `apc.set_pressure` that is not a finite number is refused: "not a number".

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `travel_timeout` | The limit switch was not reached within `travel_timeout_ms`, on Open, on Close, or with a set point of zero: a valve without its supply, one that is stuck, or a switch or a line that is not connected. |
| `settle_timeout` | The pressure did not settle within `settle_timeout_ms` of the last set point: too much or too little gas for the pump, a pump that is not running or is shut off from the valve, or a set point the valve cannot reach. |
| `deviation` | Once settled, the pressure was out of tolerance for `deviation_ms` without a break: the gas flow or the pumping changed by more than the valve can make up for. With a set point of zero it never comes. |
| `both_limits` | Both limit switches were on for `input_filter_ms` without a break, in any state but `idle` and `fault`: a switch that is stuck on, or a short in the wiring. |
| `io_invalid` | A terminal flagged one of the four inputs as invalid, or the bus was lost, in any state but `idle` and `fault`. It faults at once, with no filter, also in the cycle of a command, and then no output is switched on. |

What each leaves on the outputs, from the scenario named, run with each `on_fault`:

| Fault | On | `on_fault = "off"` | Scenario |
| --- | --- | --- | --- |
| `travel_timeout` | time | `setpoint` 0, was 0; `open_output` off, was on; `close_output` off, was off | `zero_never_opens` |
| `settle_timeout` | time | `setpoint` 0, was 100; `open_output` off, was off; `close_output` off, was off | `settle_timeout` |
| `deviation` | time | `setpoint` 0, was 100; `open_output` off, was off; `close_output` off, was off | `deviation` |
| `both_limits` | time | `setpoint` 0, was 0; `open_output` off, was on; `close_output` off, was off | `both_limits` |
| `io_invalid` | inputs invalid | `setpoint` 0, was 0; `open_output` off, was off; `close_output` off, was on | `invalid_input` |
| `io_invalid` | apc.set_pressure | `setpoint` 0, was 0; `open_output` off, was off; `close_output` off, was off | `commanded_with_an_invalid_input` |
| `io_invalid` | bus lost | `setpoint` 0, was 100; `open_output` off, was off; `close_output` off, was off | `bus_lost` |

## Readings

For the run screen, a log shape, and a result, as `system.device.reading`.

| Reading | Title | Unit | What it is | Meaning |
| --- | --- | --- | --- | --- |
| `setpoint` | Setpoint | the device's | setpoint | The pressure asked for, held to `full_scale`. There is none after a start, Open, Close, Reset, or All off. In a fault it still shows what was asked, while the output is zero. |
| `pressure` | Pressure | the device's | measurement | What the pressure input reads, in every state; it may be slightly below zero where the input can carry that. None while any of the four inputs is invalid. |
| `position` | Position | % | measurement | What the position input reads, in % open, in every state. None while any of the four inputs is invalid. |

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `apc.open` | yes |
| `apc.close` | yes |
| `apc.set_pressure` | yes |
| `apc.reset` | no |

What an interlock of another device can require of this one: the states `open`, `closed`, `controlling`.

An interlock of this device cannot send a command (`on_lost`).

## In behaviors and recipes

- A `command` node can wait (`until`) for `open`, `closed`, `controlling`.
- A recipe parameter or a system setting can be the value of `apc.set_pressure`: 0 to `full_scale`, in the device's unit.
- A `command` node fails when the device is in `fault`.
- Retry sends `apc.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `open_and_close`

The valve is opened and closed: each line stays on after the limit switch is reached.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `idle` | 0 | off | off |  |
| 100 |  | `apc.open` | `opening` | 0 | on | off |  |
| 200 | `closed_input` off, `position` 10 |  | `opening` | 0 | on | off |  |
| 1500 | `open_input` on, `position` 100 |  | `open` | 0 | on | off |  |
| 3000 |  | `apc.close` | `closing` | 0 | off | on |  |
| 3100 | `open_input` off, `position` 90 |  | `closing` | 0 | off | on |  |
| 4500 | `closed_input` on, `position` 0 |  | `closed` | 0 | off | on |  |
| 5000 |  |  | `closed` | 0 | off | on |  |

### `set_pressure`

A pressure is set, the valve settles on it, and Open gives up control.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `position` 50 |  | `idle` | 0 | off | off |  |
| 100 |  | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 500 | `pressure` 80 |  | `settling` | 100 | off | off |  |
| 800 | `pressure` 98 |  | `settling` | 100 | off | off |  |
| 1300 |  |  | `controlling` | 100 | off | off |  |
| 3000 |  | `apc.open` | `opening` | 0 | on | off |  |
| 4000 | `open_input` on, `position` 100, `pressure` 20 |  | `open` | 0 | on | off |  |
| 4500 |  |  | `open` | 0 | on | off |  |

### `settle_starts_again`

The pressure leaves the tolerance while settling, and the settle time starts again.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 200 | `pressure` 100 |  | `settling` | 100 | off | off |  |
| 600 | `pressure` 110 |  | `settling` | 100 | off | off |  |
| 800 | `pressure` 105 |  | `settling` | 100 | off | off |  |
| 1300 |  |  | `controlling` | 100 | off | off |  |
| 2000 |  |  | `controlling` | 100 | off | off |  |

### `settle_timeout`

The pressure never reaches the set point: every output goes off, and Reset leaves the valve idle with no set point.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 200 | `pressure` 60 |  | `settling` | 100 | off | off |  |
| 5000 |  |  | `fault` | 0 | off | off | `settle_timeout` |
| 6000 |  | `apc.reset` | `idle` | 0 | off | off |  |
| 6500 |  |  | `idle` | 0 | off | off |  |

### `settle_timeout_put_off`

The same pressure is set again before the settle time-out, twice: the time-out starts again each time.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 4000 |  | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 8000 |  | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 13000 |  |  | `fault` | 0 | off | off | `settle_timeout` |
| 14000 |  |  | `fault` | 0 | off | off | `settle_timeout` |

### `short_deviation`

The pressure is out of tolerance for less than the deviation time, twice, and nothing happens.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `pressure` 100 | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 500 |  |  | `controlling` | 100 | off | off |  |
| 2000 | `pressure` 120 |  | `controlling` | 100 | off | off |  |
| 2900 | `pressure` 100 |  | `controlling` | 100 | off | off |  |
| 3000 | `pressure` 120 |  | `controlling` | 100 | off | off |  |
| 3900 | `pressure` 100 |  | `controlling` | 100 | off | off |  |
| 5000 |  |  | `controlling` | 100 | off | off |  |

### `deviation`

The pressure stays out of tolerance for the deviation time: the valve is no longer told to hold it.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `pressure` 100 | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 500 |  |  | `controlling` | 100 | off | off |  |
| 2000 | `pressure` 120 |  | `controlling` | 100 | off | off |  |
| 3000 |  |  | `fault` | 0 | off | off | `deviation` |
| 3500 |  |  | `fault` | 0 | off | off | `deviation` |

### `new_set_point`

A new set point while controlling settles again, and one above full scale is held to it.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `pressure` 100 | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 500 |  |  | `controlling` | 100 | off | off |  |
| 1000 |  | `apc.set_pressure` 104 | `settling` | 104 | off | off |  |
| 1500 |  |  | `controlling` | 104 | off | off |  |
| 2000 |  | `apc.set_pressure` 5000 | `settling` | 1000 | off | off |  |
| 3000 | `pressure` 1000 |  | `settling` | 1000 | off | off |  |
| 3500 |  |  | `controlling` | 1000 | off | off |  |
| 4000 |  |  | `controlling` | 1000 | off | off |  |

### `zero`

A set point of zero opens the valve and is `controlling` at the open limit switch, at any pressure, also when the valve leaves the switch; one below zero is the same.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.set_pressure` 0 | `settling` | 0 | on | off |  |
| 1500 | `open_input` on, `position` 100 |  | `controlling` | 0 | on | off |  |
| 2000 | `pressure` -1 |  | `controlling` | 0 | on | off |  |
| 3000 | `pressure` 800 |  | `controlling` | 0 | on | off |  |
| 4000 | `open_input` off, `position` 50 |  | `controlling` | 0 | on | off |  |
| 6000 |  | `apc.set_pressure` -10 | `settling` | 0 | on | off |  |
| 7000 |  |  | `settling` | 0 | on | off |  |

### `zero_never_opens`

A set point of zero, and the open limit switch is never reached: it faults after the travel time-out, not the settle time-out.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.set_pressure` 0 | `settling` | 0 | on | off |  |
| 3000 |  |  | `fault` | 0 | off | off | `travel_timeout` |
| 3500 |  |  | `fault` | 0 | off | off | `travel_timeout` |

### `zero_put_off`

Open asked again on the way does not start the travel time-out again; a set point of zero does.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.open` | `opening` | 0 | on | off |  |
| 2000 |  | `apc.open` | `opening` | 0 | on | off |  |
| 3000 |  |  | `fault` | 0 | off | off | `travel_timeout` |
| 4000 |  | `apc.reset` | `idle` | 0 | off | off |  |
| 5000 |  | `apc.set_pressure` 0 | `settling` | 0 | on | off |  |
| 7000 |  | `apc.set_pressure` 0 | `settling` | 0 | on | off |  |
| 10000 |  |  | `fault` | 0 | off | off | `travel_timeout` |
| 10500 |  |  | `fault` | 0 | off | off | `travel_timeout` |

### `set_point_inside_the_tolerance`

A set point no larger than `min_tolerance` counts as reached at zero pressure.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.set_pressure` 2 | `settling` | 2 | off | off |  |
| 500 |  |  | `controlling` | 2 | off | off |  |
| 3000 |  |  | `controlling` | 2 | off | off |  |

### `travel_timeout`

The valve is told to close and never reaches the closed limit switch: the close line goes off.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `open_input` on, `position` 100 |  | `idle` | 0 | off | off |  |
| 100 |  | `apc.close` | `closing` | 0 | off | on |  |
| 300 | `open_input` off, `position` 50 |  | `closing` | 0 | off | on |  |
| 3100 |  |  | `fault` | 0 | off | off | `travel_timeout` |
| 4000 |  | `apc.reset` | `idle` | 0 | off | off |  |
| 4500 |  |  | `idle` | 0 | off | off |  |

### `direction_changed`

Close on the way open: the lines change in one cycle, and the whole travel time-out counts again.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.open` | `opening` | 0 | on | off |  |
| 2000 |  | `apc.close` | `closing` | 0 | off | on |  |
| 5000 |  |  | `fault` | 0 | off | off | `travel_timeout` |
| 5500 |  |  | `fault` | 0 | off | off | `travel_timeout` |

### `both_limits`

Both limit switches are on for less than the filter, and then for as long: a fault.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.open` | `opening` | 0 | on | off |  |
| 1000 | `open_input` on, `position` 100 |  | `open` | 0 | on | off |  |
| 2000 | `closed_input` on |  | `open` | 0 | on | off |  |
| 2090 | `closed_input` off |  | `open` | 0 | on | off |  |
| 3000 | `closed_input` on |  | `open` | 0 | on | off |  |
| 3100 |  |  | `fault` | 0 | off | off | `both_limits` |
| 3500 |  |  | `fault` | 0 | off | off | `both_limits` |

### `both_limits_while_idle`

Both limit switches are on while idle, which shows nothing; Open is then `open` at once, until the filter is over.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on, `open_input` on |  | `idle` | 0 | off | off |  |
| 1000 |  | `apc.open` | `open` | 0 | on | off |  |
| 1100 |  |  | `fault` | 0 | off | off | `both_limits` |
| 1500 |  |  | `fault` | 0 | off | off | `both_limits` |

### `leaves_the_limit_switch`

An open valve leaves its limit switch and goes shut, by its other switch and its position: it stays `open`.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.open` | `opening` | 0 | on | off |  |
| 1000 | `open_input` on, `position` 100 |  | `open` | 0 | on | off |  |
| 2000 | `open_input` off, `position` 50 |  | `open` | 0 | on | off |  |
| 3000 | `closed_input` on, `position` 0 |  | `open` | 0 | on | off |  |
| 6000 |  | `apc.open` | `open` | 0 | on | off |  |
| 10000 |  |  | `open` | 0 | on | off |  |

### `invalid_input`

An invalid input is nothing while idle, and a fault at once while the valve is commanded, also at a limit switch.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | inputs invalid |  | `idle` | 0 | off | off |  |
| 500 | `closed_input` on, inputs valid |  | `idle` | 0 | off | off |  |
| 1000 |  | `apc.close` | `closed` | 0 | off | on |  |
| 2000 | inputs invalid |  | `fault` | 0 | off | off | `io_invalid` |
| 2500 | inputs valid |  | `fault` | 0 | off | off | `io_invalid` |
| 3000 |  |  | `fault` | 0 | off | off | `io_invalid` |

### `commanded_with_an_invalid_input`

A pressure set while an input is invalid faults in the same cycle, and no output is switched on.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | inputs invalid |  | `idle` | 0 | off | off |  |
| 500 |  | `apc.set_pressure` 100 | `fault` | 0 | off | off | `io_invalid` |
| 1000 |  |  | `fault` | 0 | off | off | `io_invalid` |

### `bus_lost`

The bus is lost while controlling and comes back: every output stays off until Reset and a new command.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `pressure` 100 | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 500 |  |  | `controlling` | 100 | off | off |  |
| 2000 | bus lost |  | `fault` | 0 | off | off | `io_invalid` |
| 2500 | bus back |  | `fault` | 0 | off | off | `io_invalid` |
| 3000 |  | `apc.reset` | `idle` | 0 | off | off |  |
| 3500 |  |  | `idle` | 0 | off | off |  |

### `bus_lost_while_closed`

The bus is lost with the valve held closed: the close line goes off. While idle a lost bus is no fault.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on | `apc.close` | `closed` | 0 | off | on |  |
| 1000 | bus lost |  | `fault` | 0 | off | off | `io_invalid` |
| 2000 | bus back |  | `fault` | 0 | off | off | `io_invalid` |
| 2500 |  | `apc.reset` | `idle` | 0 | off | off |  |
| 3000 | bus lost |  | `idle` | 0 | off | off |  |
| 3500 | bus back |  | `idle` | 0 | off | off |  |
| 4000 |  |  | `idle` | 0 | off | off |  |

### `all_off`

All off while controlling: every output off, and idle in the same cycle.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `pressure` 100 | `apc.set_pressure` 100 | `settling` | 100 | off | off |  |
| 500 |  |  | `controlling` | 100 | off | off |  |
| 2000 |  | `all_off` | `idle` | 0 | off | off |  |
| 2500 |  |  | `idle` | 0 | off | off |  |

### `all_off_while_closed`

All off with the valve held closed releases the close line; the valve leaves its limit switch, and nothing in the device notices.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on | `apc.close` | `closed` | 0 | off | on |  |
| 1000 |  | `all_off` | `idle` | 0 | off | off |  |
| 1200 | `closed_input` off, `position` 10 |  | `idle` | 0 | off | off |  |
| 2500 | `open_input` on, `position` 100 |  | `idle` | 0 | off | off |  |
| 5000 |  |  | `idle` | 0 | off | off |  |

### `all_off_in_a_fault`

All off in a fault changes nothing: its outputs are off already, and the fault stays until Reset.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.open` | `opening` | 0 | on | off |  |
| 3000 |  |  | `fault` | 0 | off | off | `travel_timeout` |
| 3500 |  | `all_off` | `fault` | 0 | off | off | `travel_timeout` |
| 4000 |  | `apc.reset` | `idle` | 0 | off | off |  |
| 4500 |  |  | `idle` | 0 | off | off |  |

### `limit_switches_swapped`

The two limit switches are swapped: a valve at one end counts as at the other in the cycle it is told to go there, and only one that starts between its ends faults.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `open_input` on, `position` 0 |  | `idle` | 0 | off | off |  |
| 100 |  | `apc.open` | `open` | 0 | on | off |  |
| 200 | `open_input` off, `position` 10 |  | `open` | 0 | on | off |  |
| 1500 | `closed_input` on, `position` 100 |  | `open` | 0 | on | off |  |
| 3000 |  | `apc.close` | `closed` | 0 | off | on |  |
| 3100 | `closed_input` off, `position` 90 |  | `closed` | 0 | off | on |  |
| 3800 | `position` 50 |  | `closed` | 0 | off | on |  |
| 4000 |  | `all_off` | `idle` | 0 | off | off |  |
| 5000 |  | `apc.open` | `opening` | 0 | on | off |  |
| 5700 | `closed_input` on, `position` 100 |  | `opening` | 0 | on | off |  |
| 8000 |  |  | `fault` | 0 | off | off | `travel_timeout` |
| 8500 |  |  | `fault` | 0 | off | off | `travel_timeout` |

### `lines_and_switches_swapped`

The two lines and the two limit switches are swapped alike: the valve goes shut on Open and is `open`, and only the position says otherwise.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on, `position` 100 |  | `idle` | 0 | off | off |  |
| 100 |  | `apc.open` | `opening` | 0 | on | off |  |
| 200 | `closed_input` off, `position` 90 |  | `opening` | 0 | on | off |  |
| 1500 | `open_input` on, `position` 0 |  | `open` | 0 | on | off |  |
| 5000 |  |  | `open` | 0 | on | off |  |

### `refused`

What is refused changes nothing: Reset with no fault, a set point that is no number, and all but Reset in a fault.

| t (ms) | Input | Command | State | `setpoint` out | `open_output` out | `close_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `apc.reset`, refused: "not in fault" | `idle` | 0 | off | off |  |
| 100 |  | `apc.set_pressure` NaN, refused: "not a number" | `idle` | 0 | off | off |  |
| 200 |  | `apc.close` | `closing` | 0 | off | on |  |
| 3200 |  |  | `fault` | 0 | off | off | `travel_timeout` |
| 3300 |  | `apc.open`, refused: "in fault: reset it first" | `fault` | 0 | off | off | `travel_timeout` |
| 3400 |  | `apc.close`, refused: "in fault: reset it first" | `fault` | 0 | off | off | `travel_timeout` |
| 3500 |  | `apc.set_pressure` 100, refused: "in fault: reset it first" | `fault` | 0 | off | off | `travel_timeout` |
| 4000 |  |  | `fault` | 0 | off | off | `travel_timeout` |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| THROTTLE-A1 | The valve holds the pressure with its own control loop. VacuumCore writes the set point and never corrects it from the reading; a valve that does not reach it or keep it faults. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | scenario [`settle_timeout`](#settle_timeout), scenario [`deviation`](#deviation) |
| THROTTLE-A2 | The pressure the valve reports is the pressure where it matters. The valve controls from the same transducer that VacuumCore reads, so with one that has drifted, or is shut off from the chamber, the pressure is wrong and the valve is `controlling`. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | **not checked.** The device has one pressure reading and nothing to compare it with. Only a gauge on the same volume shows it. |
| THROTTLE-A3 | With every output off, which is a set point of 0 V and both lines released, the valve goes to a place the tool can stand, or stays where it is. The simulated valve then opens, also one that was held closed. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md), bench: docs/target-setup.md, Owed: the throttle valve on a real MKS 153E | **not checked.** What a real MKS 153E does has not been tried. In `idle` and in `fault` the inputs are shown and not watched. |
| THROTTLE-A4 | A line that is on takes the valve to its end and keeps it there, over a set point of 0 V. One that does not arrive faults with `travel_timeout`; one that leaves its end afterwards, or goes to the other one, stays `open` or `closed`, and an interlock that requires that state is met. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | **not checked.** Once the limit switch is reached it is not looked at again, except for both being on. The scenario `leaves_the_limit_switch` shows it. |
| THROTTLE-A5 | A limit switch that is on means the valve is at that end. It does not mean that the valve seals, or that gas can pass. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | **not checked.** The switches and the position are all the device reads of the valve. A leak past a closed one shows only in a pressure. |
| THROTTLE-A6 | The valve may change direction before it has reached its end: when it is told to close while it opens, or to open while it closes, one line goes off and the other on in the same cycle, with no time between. | [D124](../decisions.md) | **not checked.** The scenario `direction_changed` shows the two outputs changing together. What the valve makes of it nothing sees. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| THROTTLE-A7 | An output that is on is what asks the valve to open, or to close, and one that is off releases that line. With the opposite level at the valve, both lines ask at rest, and a command releases its own. | [D124](../decisions.md), bench: docs/target-setup.md, Owed: the throttle valve on a real MKS 153E | **not checked.** No key inverts a line, and the polarity at a real MKS 153E has not been tried. At rest nothing is watched. |
| THROTTLE-A8 | A limit switch that is on means the valve is at that end now. It need not have gone off first: with one that is stuck on, the valve counts as `open` or `closed`, or `controlling` at zero, in the cycle it is told to go there, and an interlock that requires that state is met. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | **not checked.** Only the other switch shows it, as `both_limits`, once the valve gets to that end. |
| THROTTLE-A9 | The two limit switches are each wired to their own key. With them swapped, a valve that goes from end to end never faults: it counts as `closed` while it is still open, and as `open` while it is still closed. One that starts between its ends faults with `travel_timeout`. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | **not checked.** The device file takes them swapped, and the position is not compared with them. The scenario `limit_switches_swapped` shows it. |
| THROTTLE-A10 | The two lines are each wired to their own key, and are not swapped together with the two switches. Together the two mistakes hide each other: the valve works without a fault, shows open as closed, and shuts on Open and on a set point of zero. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | **not checked.** The switches then agree with the lines. Only the position reading, or a look at the valve, shows it; the scenario `lines_and_switches_swapped` does. |
| THROTTLE-A11 | A limit switch that is off means the valve is not at that end. A broken wire or a switch without its supply reads the same: it shows as `travel_timeout` when the valve next goes there, and not at all while it is there. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | **not checked.** A digital input is on or off, and the one digital input terminal in the catalogue reports no broken wire. |
| THROTTLE-A12 | Set point and pressure are scaled in the same pressure unit. A device file whose two signals have different units is refused, and so is one that is scaled in something else, such as volts. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | test [`bad_throttle_valves_say_what_is_wrong`](../../crates/vc-config/src/devices.rs) |
| THROTTLE-A13 | The two scales and `full_scale` are those of the transducer on the valve, and a scale without a unit is in Torr. With both scales wrong in the same way the valve holds another pressure than it shows, with no fault. | [D124](../decisions.md), [D21](../decisions.md) | **not checked.** Nothing reads the transducer's range. `full_scale` is not compared with the scale of either signal, and the two scales are compared only in their unit. |
| THROTTLE-A14 | The terminals of the set point and the two lines drive zero and switch off by themselves when process data stops, so a crash of the program leaves the valve to itself, as All off does. | [D24](../decisions.md), [goal-02](../goals/goal-02-analog-io-and-catalogue.md), bench: docs/target-setup.md, Fault and shutdown checks (step 1.8) and Fault checks with the analog and relay outputs (Goal 2 step 2.7) | **not checked.** It is the terminals' own watchdog, and for the analog one a setting in the bus file, which the device file does not look at. The bench showed it for an EL2008, an EL2624, and an EL4002. |
| THROTTLE-A15 | `input_filter_ms` is longer than the time in which both limit switches may be on as they bounce, and shorter than any that matters. A long one hides `both_limits`, and the valve stays `open`, `closed`, or `controlling` meanwhile. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | **not checked.** Only that it is at least two cycles is checked: a device file with 60000 is taken. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| THROTTLE-A16 | Leaving the valve to itself is right when the program starts, on All off, in every fault, and when the bus is lost, also for a valve that was held closed. There is no `hold`, and no interlock stops it. The valve stays so until it is commanded again, after a fault only once it is Reset. | [D124](../decisions.md), [D24](../decisions.md), [D68](../decisions.md) | scenario [`all_off`](#all_off), scenario [`all_off_while_closed`](#all_off_while_closed), scenario [`bus_lost`](#bus_lost), scenario [`bus_lost_while_closed`](#bus_lost_while_closed), test [`starts_idle_with_every_output_off`](../../crates/vc-device/src/throttle_valve.rs), test [`bus_loss_turns_every_output_off`](../../crates/vc-device/src/throttle_valve.rs), test [`all_off_turns_every_output_off_and_leaves_it_idle`](../../crates/vc-rt/tests/throttle_valve.rs), test [`a_lost_bus_faults_it_with_every_output_off`](../../crates/vc-rt/tests/throttle_valve.rs) |
| THROTTLE-A17 | A set point of zero means open, not no gas. The valve is then `controlling` once its open limit switch was reached, at any pressure, and what waits for that state goes on. | [D124](../decisions.md) | scenario [`zero`](#zero), test [`zero_opens_the_valve_and_controls_there_without_a_deviation`](../../crates/vc-device/src/throttle_valve.rs) |
| THROTTLE-A18 | A set point no larger than `min_tolerance` is accepted, and counts as reached with no gas and no pressure at all. | [D124](../decisions.md) | scenario [`set_point_inside_the_tolerance`](#set_point_inside_the_tolerance) |
| THROTTLE-A19 | A valve that is left to itself needs no inputs, so an invalid one is not a fault until the valve is commanded. In every other state it is one at once, also for a valve that is only held open or closed. | [D124](../decisions.md), [goal-11](../goals/goal-11-abort-hold-retry.md) | scenario [`invalid_input`](#invalid_input), scenario [`commanded_with_an_invalid_input`](#commanded_with_an_invalid_input), test [`invalid_inputs_fault_only_while_commanded`](../../crates/vc-device/src/throttle_valve.rs) |

## What it does not do

- It does not control the pressure itself, tune the valve's loop, or teach the valve its chamber.
- It cannot send the valve to a position: it opens it, closes it, or gives it a pressure.
- It does not use the serial interface of the MKS 153E, and has no input for an alarm of the valve: the faults are all VacuumCore's own, and Reset clears nothing in the valve.
- It does not notice an open or closed valve that leaves its limit switch, and does not compare the switches with the position.
- It does not keep the valve closed through All off, a fault, or a lost bus. Where that matters, use a valve that closes by itself, and an interlock on that one.
- An interlock of this device only blocks its commands. It cannot move the valve when its conditions are lost: there is no `on_lost`, since Open and Close both switch an output on.
- It does not ramp. The set point goes to its new value in one cycle; how fast the pressure follows is the valve's.
- It does not look at the gas flow or the pump, and does not know whether the pressure can be reached.
- It does not count cycles or warn of a valve that is getting slower. The tray shows the last travel and settling times.

## For the tool builder

- Set the valve for an analog set point, pressure control, and 0 to 10 V outputs: on the MKS 153E dipswitches 7, 8, and 9 on.
- Before anything is driven, find out from the manual and at the valve what drives the open and close lines, a contact to ground or a level, and what the valve does with 0 V and both lines released. That is where it goes on All off, in every fault, and when the bus is lost.
- Scale set point and pressure in the bus file in one pressure unit, from 0 to the transducer's full scale, and give that number as `full_scale`. Scale the position in %, with 100 for open.
- Set the set point's channel to drive zero when process data stops, as tools/bench/apc/bus.toml does.
- Open and close the valve, and compare each limit switch and the position with the valve itself. Do it once from the middle of its travel: with the switches swapped, only that faults.
- Take `travel_timeout_ms` from the slowest travel end to end and `settle_timeout_ms` from the slowest settling seen on the tool, with room, and `deviation_ms` from the longest dip that does no harm.
- Give `min_tolerance` from what the transducer can tell apart, and keep it well below the smallest set point that is used: do not take `controlling` at or below it as a sign of gas.
- Where the valve must not open, let the interlock name `apc.set_pressure` beside `apc.open`: a set point opens the valve as well, and zero does it with the same open line.
- Where an interlock must know that the pressure is right, ask a gauge as well. `controlling` allows up to `deviation_ms` out of tolerance, and at a set point of zero any pressure.
- At the bench, hold a limit switch off to see `travel_timeout`; hold a pressure and change the gas flow to see `deviation`; and pull the bus cable with the valve held closed, and see where it goes.

## Where it was decided

- [D21](../decisions.md): Process image, snapshot shape, and where scaling runs (Goal 2 step 2.3)
- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D68](../decisions.md): All off and fault reactions are never interlocked (Goal 6)
- [D124](../decisions.md): A basic throttle valve, on the MKS 153E's analog interface (Goal 11)
- [Goal 2 — Analog I/O and a terminal catalogue](../goals/goal-02-analog-io-and-catalogue.md)
- [Goal 11 — Abort, hold, and retry](../goals/goal-11-abort-hold-retry.md)
