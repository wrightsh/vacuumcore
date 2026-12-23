<!-- Built by `cargo xtask device-docs` from the code, docs/devices/valve.toml, and docs/devices/valve.scenarios.toml. Do not edit it: change those and build again. -->

# Valve

|  |  |
| --- | --- |
| In a device file | `type = "valve"` |
| State machine | [crates/vc-device/src/valve.rs](../../crates/vc-device/src/valve.rs) |
| VacuumCore | 0.15.0 |
| [Assumptions](#assumptions) | approved 2026-12-22 |

## What it is

A valve that is open or closed, moved by one digital output, with a position switch or a travel time at each end. VacuumCore switches the output, waits for the valve to arrive, and faults when a switch says that it did not arrive or did not stay.

It stands for:

- A valve that one output moves and that goes back by itself when the output is off, such as a pneumatic valve with a spring return and a single solenoid pilot, normally closed or normally open.
- The same with a switch at both ends, at one end, or at neither.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `output` | output | digital | yes | The digital output that moves the valve. On opens a normally closed valve and closes a normally open one. |
| `open_input` | input | digital | this or `open_travel_ms` | The switch that is on when the valve is open. Leave it out, and give `open_travel_ms`, if there is none. |
| `closed_input` | input | digital | this or `close_travel_ms` | The switch that is on when the valve is closed. Leave it out, and give `close_travel_ms`, if there is none. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `normally` | `"closed"`, `"open"` | yes |  | Where the valve is with its output off. It decides which command switches the output on, and nothing compares it with the valve. |
| `open_timeout_ms` | milliseconds | with `open_input`; refused otherwise |  | How long opening may take, counted from the command; at the `normally` end also from the first cycle, and from a Reset. Turning round starts it again; a second Open does not. At least two cycles. |
| `close_timeout_ms` | milliseconds | with `closed_input`; refused otherwise |  | How long closing may take, counted from the command; at the `normally` end also from the first cycle, and from a Reset. Turning round starts it again; a second Close does not. At least two cycles. |
| `open_travel_ms` | milliseconds | this or `open_input` |  | How long after the command the valve counts as open, with nothing to see that it is. Turning round counts the whole time again. At least two cycles. |
| `close_travel_ms` | milliseconds | this or `closed_input` |  | How long after the command the valve counts as closed, with nothing to see that it is. Turning round counts the whole time again. At least two cycles. |
| `input_filter_ms` | milliseconds | no | 50 | How long both switches may be on, or the switch of the end it is at off, before it is a fault. It does not delay arrival or an invalid input. Any value is taken, also 0 and one longer than the time-outs. |
| `on_fault` | `"off"`, `"hold"` | yes |  | What a fault does to the output, not to the valve: `off` sends the valve to its `normally` end, `hold` leaves the output as it was. A fault never switches it on, and a lost bus switches it off either way. |

From [tools/bench/devices.toml](../../tools/bench/devices.toml):

```toml
[[device]]
name = "v1"
type = "valve"
normally = "closed"
output = "do.ch1"
open_input = "di.ch2"
closed_input = "di.ch3"
open_timeout_ms = 2000
close_timeout_ms = 2000
on_fault = "off"
```

## States

An interlock's condition or a behavior can require a settled state, and no other.

| State | Settled | Meaning |
| --- | --- | --- |
| `open` | yes | The valve arrived at its open end, by its open switch or by `open_travel_ms`. Only the switches it has are watched. |
| `closed` | yes | The valve arrived at its closed end, by its closed switch or by `close_travel_ms`. Only the switches it has are watched. |
| `opening` | no | The valve was sent to open and has not arrived. A normally open valve also starts here, unless its open switch is on in the first cycle. |
| `closing` | no | The valve was sent to close and has not arrived. A normally closed valve also starts here, unless its closed switch is on in the first cycle. |
| `fault` | no | The valve did not arrive, did not stay, or its switches cannot be believed. The output is as `on_fault` says and the position is not known. Only Reset is taken. |

```mermaid
stateDiagram-v2
    [*] --> closing
    [*] --> opening
    open --> closing : valve.close
    open --> closing : all_off
    open --> fault : time, position_lost
    open --> fault : bus lost, io_invalid
    closed --> opening : valve.open
    closed --> opening : all_off
    closed --> fault : inputs invalid, io_invalid
    closed --> fault : time, position_lost
    opening --> open : open_input on
    opening --> open : time
    opening --> closing : valve.close
    opening --> fault : time, open_timeout
    opening --> fault : time, both_inputs
    closing --> closed : closed_input on
    closing --> closed : time
    closing --> opening : valve.open
    closing --> fault : time, close_timeout
    fault --> closed : valve.reset
    fault --> opening : valve.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `open` | `closing` | valve.close | `open_and_close`, `normally_open`, `close_timeout`, and 2 more |
| `open` | `closing` | all_off | `all_off` |
| `open` | `fault` | time, position_lost | `position_lost`, `held_fault_then_bus_lost` |
| `open` | `fault` | bus lost, io_invalid | `bus_lost` |
| `closed` | `opening` | valve.open | `open_and_close`, `reversed`, `open_timeout`, and 10 more |
| `closed` | `opening` | all_off | `normally_open` |
| `closed` | `fault` | inputs invalid, io_invalid | `invalid_input` |
| `closed` | `fault` | time, position_lost | `refused` |
| `opening` | `open` | open_input on | `open_and_close`, `normally_open`, `reversed`, and 7 more |
| `opening` | `open` | time | `no_switches` |
| `opening` | `closing` | valve.close | `reversed` |
| `opening` | `fault` | time, open_timeout | `open_timeout`, `all_off_in_a_held_fault`, `reset_with_the_output_on` |
| `opening` | `fault` | time, both_inputs | `both_inputs` |
| `closing` | `closed` | closed_input on | `open_and_close`, `normally_open`, `reversed`, and 13 more |
| `closing` | `closed` | time | `no_switches`, `one_switch_stays_on` |
| `closing` | `opening` | valve.open | `reversed` |
| `closing` | `fault` | time, close_timeout | `close_timeout`, `wrong_way_round` |
| `fault` | `closed` | valve.reset | `open_timeout`, `invalid_input`, `bus_lost`, and 1 more |
| `fault` | `opening` | valve.reset | `reset_with_the_output_on` |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `valve.open` | Open |  | Service | Sends the valve to open, also while it is closing. When it is open or opening it is taken and changes nothing. |
| `valve.close` | Close |  | Service | Sends the valve to close, also while it is opening. When it is closed or closing it is taken and changes nothing. |
| `valve.reset` | Reset |  | Service | Clears a fault and leaves the output as it is; the valve is then on its way to the end that output drives it to, or there. If an input is still invalid it faults again in the same cycle. |

### What each state refuses

| State | `valve.open` | `valve.close` | `valve.reset` |
| --- | --- | --- | --- |
| `open` | accepted | accepted | refused: "not in fault" |
| `closed` | accepted | accepted | refused: "not in fault" |
| `opening` | accepted | accepted | refused: "not in fault" |
| `closing` | accepted | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `open_timeout` | The open switch did not come on within `open_timeout_ms`: no air, a stuck valve, or a switch out of place. A valve with `open_travel_ms` never has it. |
| `close_timeout` | The closed switch did not come on within `close_timeout_ms`: a stuck valve, air that does not vent, or a switch out of place. A valve with `close_travel_ms` never has it. |
| `both_inputs` | Both switches were on for longer than `input_filter_ms`, moving or at rest: a stuck switch, or a short in the wiring. Only a valve with both switches has it. |
| `position_lost` | The switch of the end the valve was at went off for longer than `input_filter_ms`, with no command: the valve moved, the air failed, or the switch or its wire did. |
| `io_invalid` | A terminal flagged one of its switches as invalid, or the bus was lost. It faults at once, in any state, with no filter. The EL1008, the one digital input terminal in the catalogue, flags nothing: with it this is always a lost bus. |

What each leaves on the outputs, from the scenario named, run with each `on_fault`:

| Fault | On | `on_fault = "off"` | `on_fault = "hold"` | Scenario |
| --- | --- | --- | --- | --- |
| `open_timeout` | time | `output` off, was on | `output` on, was on | `open_timeout` |
| `close_timeout` | time | `output` off, was off | `output` off, was off | `close_timeout` |
| `both_inputs` | time | `output` off, was on | `output` on, was on | `both_inputs` |
| `position_lost` | time | `output` off, was on | `output` on, was on | `position_lost` |
| `io_invalid` | inputs invalid | `output` off, was off | `output` off, was off | `invalid_input` |
| `io_invalid` | bus lost | `output` off, was on | `output` off, was on | `bus_lost` |

## Readings

None.

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `valve.open` | yes |
| `valve.close` | yes |
| `valve.reset` | no |

What an interlock of another device can require of this one: the states `open`, `closed`.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `valve.close` | `valve.open` | `closed`, `closing` |
| `valve.open` | `valve.close` | `open`, `opening` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `open`, `closed`.
- No recipe parameter or system setting can be bound to it.
- A `command` node fails when the device is in `fault`.
- Retry sends `valve.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `open_and_close`

The valve is opened and closed, and each switch comes on in time.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 600 | `open_input` on |  | `open` | on |  |
| 2000 |  | `valve.close` | `closing` | off |  |
| 2100 | `open_input` off |  | `closing` | off |  |
| 2500 | `closed_input` on |  | `closed` | off |  |
| 2600 |  |  | `closed` | off |  |

### `normally_open`

A normally open valve is closed by its output, and All off opens it.

With `normally = "open"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `open_input` on |  | `open` | off |  |
| 100 |  | `valve.close` | `closing` | on |  |
| 200 | `open_input` off |  | `closing` | on |  |
| 600 | `closed_input` on |  | `closed` | on |  |
| 2000 |  | `all_off` | `opening` | off |  |
| 2100 | `closed_input` off |  | `opening` | off |  |
| 2500 | `open_input` on |  | `open` | off |  |
| 2600 |  |  | `open` | off |  |

### `reversed`

The valve is told to close while opening and to open while closing; each time it turns round, with a full time-out again.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 1000 |  | `valve.close` | `closing` | off |  |
| 1500 |  | `valve.open` | `opening` | on |  |
| 3400 | `open_input` on |  | `open` | on |  |
| 3500 |  |  | `open` | on |  |

### `open_timeout`

The open switch never comes on; a second Open does not start the time-out again, and Reset leaves the valve closed.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 1500 |  | `valve.open` | `opening` | on |  |
| 2100 |  |  | `fault` | off | `open_timeout` |
| 2500 | `closed_input` on |  | `fault` | off | `open_timeout` |
| 3000 |  | `valve.reset` | `closed` | off |  |
| 3100 |  |  | `closed` | off |  |

### `close_timeout`

The valve is told to close and stays open.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 600 | `open_input` on |  | `open` | on |  |
| 1000 |  | `valve.close` | `closing` | off |  |
| 4000 |  |  | `fault` | off | `close_timeout` |
| 4500 |  |  | `fault` | off | `close_timeout` |

### `both_inputs`

The closed switch sticks on while the valve opens: both switches are on, and it never counts as open.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 500 | `open_input` on |  | `opening` | on |  |
| 610 |  |  | `fault` | off | `both_inputs` |
| 1000 |  |  | `fault` | off | `both_inputs` |

### `short_loss`

A switch drops out for no longer than the filter, twice, and nothing happens.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 1000 | `closed_input` off |  | `closed` | off |  |
| 1100 | `closed_input` on |  | `closed` | off |  |
| 1200 | `closed_input` off |  | `closed` | off |  |
| 1300 | `closed_input` on |  | `closed` | off |  |
| 2000 |  |  | `closed` | off |  |

### `position_lost`

The open switch of an open valve goes off for longer than the filter.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 600 | `open_input` on |  | `open` | on |  |
| 2000 | `open_input` off |  | `open` | on |  |
| 2110 |  |  | `fault` | off | `position_lost` |
| 2500 |  |  | `fault` | off | `position_lost` |

### `invalid_input`

An invalid input is a fault at once, also for a closed valve that nobody has asked to move.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 1000 | inputs invalid |  | `fault` | off | `io_invalid` |
| 1500 | inputs valid |  | `fault` | off | `io_invalid` |
| 2000 |  | `valve.reset` | `closed` | off |  |
| 2100 |  |  | `closed` | off |  |

### `bus_lost`

The bus is lost with the valve open and comes back; the valve closes and stays closed until it is told to open.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 600 | `open_input` on |  | `open` | on |  |
| 2000 | bus lost |  | `fault` | off | `io_invalid` |
| 2500 | bus back, `closed_input` on, `open_input` off |  | `fault` | off | `io_invalid` |
| 3000 |  | `valve.reset` | `closed` | off |  |
| 3100 |  |  | `closed` | off |  |

### `held_fault_then_bus_lost`

With `on_fault = "hold"` a fault leaves the output on; losing the bus switches it off, and it stays off when the bus is back.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 600 | `open_input` on |  | `open` | on |  |
| 1000 | `open_input` off |  | `open` | on |  |
| 1110 |  |  | `fault` | on | `position_lost` |
| 3000 | bus lost |  | `fault` | off | `position_lost` |
| 4000 | bus back |  | `fault` | off | `position_lost` |
| 4500 |  |  | `fault` | off | `position_lost` |

### `all_off`

All off with the valve open.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 600 | `open_input` on |  | `open` | on |  |
| 2000 |  | `all_off` | `closing` | off |  |
| 2100 | `open_input` off |  | `closing` | off |  |
| 2500 | `closed_input` on |  | `closed` | off |  |
| 2600 |  |  | `closed` | off |  |

### `all_off_in_a_held_fault`

All off in a held fault switches the output off; the fault stays until Reset.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 2100 |  |  | `fault` | on | `open_timeout` |
| 3000 |  | `all_off` | `fault` | off | `open_timeout` |
| 3500 | `closed_input` on |  | `fault` | off | `open_timeout` |
| 4000 |  | `valve.reset` | `closed` | off |  |
| 4100 |  |  | `closed` | off |  |

### `reset_with_the_output_on`

With `on_fault = "hold"` the output is still on in the fault, and Reset leaves it on: the valve goes on opening, with a full time-out again.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.open` | `opening` | on |  |
| 200 | `closed_input` off |  | `opening` | on |  |
| 2100 |  |  | `fault` | on | `open_timeout` |
| 3000 |  | `valve.reset` | `opening` | on |  |
| 3400 | `open_input` on |  | `open` | on |  |
| 3500 |  |  | `open` | on |  |

### `starts_open`

The program starts with the valve still open: it closes, without a command.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `open_input` on |  | `closing` | off |  |
| 200 | `open_input` off |  | `closing` | off |  |
| 700 | `closed_input` on |  | `closed` | off |  |
| 1000 |  |  | `closed` | off |  |

### `wrong_way_round`

A normally open valve is given as normally closed: it faults the first time the program runs.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `open_input` on |  | `closing` | off |  |
| 3000 |  |  | `fault` | off | `close_timeout` |
| 3500 |  |  | `fault` | off | `close_timeout` |

### `no_switches`

With no switches the position is counted from the travel times, at the start as well.

Without `close_timeout_ms`, with `close_travel_ms = 800`, without `open_timeout_ms`, with `open_travel_ms = 500`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `closing` | off |  |
| 800 |  |  | `closed` | off |  |
| 1000 |  | `valve.open` | `opening` | on |  |
| 1500 |  |  | `open` | on |  |
| 2000 |  | `valve.close` | `closing` | off |  |
| 2800 |  |  | `closed` | off |  |
| 3000 |  |  | `closed` | off |  |

### `one_switch_stays_on`

With no closed switch, a valve that does not close counts as closed after its travel time, with its open switch still on.

Without `close_timeout_ms`, with `close_travel_ms = 800`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `closing` | off |  |
| 800 |  |  | `closed` | off |  |
| 1000 |  | `valve.open` | `opening` | on |  |
| 1400 | `open_input` on |  | `open` | on |  |
| 2000 |  | `valve.close` | `closing` | off |  |
| 2800 |  |  | `closed` | off |  |
| 4000 |  |  | `closed` | off |  |

### `refused`

What is refused changes nothing, and neither does a command to go where the valve is.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `closed_input` on |  | `closed` | off |  |
| 100 |  | `valve.reset`, refused: "not in fault" | `closed` | off |  |
| 200 |  | `valve.close` | `closed` | off |  |
| 1000 | `closed_input` off |  | `closed` | off |  |
| 1110 |  |  | `fault` | off | `position_lost` |
| 2000 |  | `valve.open`, refused: "in fault: reset it first" | `fault` | off | `position_lost` |
| 2100 |  | `valve.close`, refused: "in fault: reset it first" | `fault` | off | `position_lost` |
| 2500 |  |  | `fault` | off | `position_lost` |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| VALVE-A1 | The valve goes to its `normally` end by itself when the output is off, and stays there. A valve that stays where it was left, such as one with two solenoids, does not close or open when VacuumCore says so. | [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** Only a switch at the `normally` end shows it, as a time-out. Without that switch nothing does. |
| VALVE-A3 | With no switch at an end, the valve is there when the travel time is over. One that is slower, stuck, without air, or given the wrong `normally` counts as there all the same, and an interlock that requires that state is met. | [D31](../decisions.md), [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** The travel time is a number in the device file; there is no input to compare it with. |
| VALVE-A5 | A switch that is on means the valve is at that end. It does not mean that the valve seals, or that gas can pass. | [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** The switches are all the device reads. A leak past a closed valve shows only in a pressure. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| VALVE-A2 | `normally` is that of the valve, and each switch is wired to its own key. The device file takes either mistake; a valve with both switches then never arrives at its `normally` end, and faults on that time-out the first time the program runs. | [goal-03](../goals/goal-03-device-state-machines.md) | scenario [`wrong_way_round`](#wrong_way_round) |
| VALVE-A4 | The switch at one end is not used to judge the other. A valve with an open switch and `close_travel_ms` counts as closed after that time, also with its open switch still on. | [D31](../decisions.md), [goal-03](../goals/goal-03-device-state-machines.md) | scenario [`one_switch_stays_on`](#one_switch_stays_on) |
| VALVE-A6 | A switch input that is off means the valve is not at that end. A broken wire or a switch without its supply reads the same, so it shows as `position_lost` or a time-out, and for the end the valve is not at only when it next goes there. | [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** A digital input is on or off, and the terminals catalogued for switches report no broken wire. |
| VALVE-A10 | The output's terminal switches off by itself when process data stops, so a crash of the program sends the valve to its `normally` end. | [D24](../decisions.md), bench: docs/target-setup.md, Fault and shutdown checks (step 1.8) and Bench valve (Goal 3 step 3.7) | **not checked.** It is the terminal's own watchdog, which the device file does not look at. The bench showed it for an EL2008. |
| VALVE-A11 | `input_filter_ms` is longer than the bounce of the switches and shorter than any loss of position that matters. A long one hides both `position_lost` and `both_inputs`. | [D31](../decisions.md), [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** It is not compared with anything: a device file with 0 or with 60000 is taken. |
| VALVE-A12 | `normally` and the two switches are not both wrong. Together the two mistakes hide each other: the valve works without a fault, shows open as closed, and opens when it is told to close. | [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** The switches then agree with the output. Only looking at the valve, or at a pressure, shows it. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| VALVE-A7 | The `normally` end is the right place to be when the program starts, on All off, and when the bus is lost: a normally open valve opens. No interlock stops it. | [D24](../decisions.md), [D33](../decisions.md), [D68](../decisions.md) | scenario [`normally_open`](#normally_open), scenario [`starts_open`](#starts_open), scenario [`bus_lost`](#bus_lost), test [`bus_loss_faults_the_device_with_its_output_off`](../../crates/vc-rt/tests/devices.rs) |
| VALVE-A8 | Switching the output off is right whenever the bus is lost, also for a tool that chose `hold` and a valve held in a fault; it stays off until Reset and a new command. | [D24](../decisions.md), [D70](../decisions.md), [D172](../decisions.md) | test [`bus_loss_switches_off_an_output_held_in_a_fault`](../../crates/vc-device/src/two_position.rs), test [`an_output_held_in_a_fault_stays_off_after_a_lost_bus`](../../crates/vc-rt/tests/devices.rs), scenario [`bus_lost`](#bus_lost), scenario [`held_fault_then_bus_lost`](#held_fault_then_bus_lost) |
| VALVE-A9 | An invalid switch input is a fault also for a valve at rest, so a terminal that flags its inputs for a moment leaves its valves in fault until each is reset. | [goal-03](../goals/goal-03-device-state-machines.md) | scenario [`invalid_input`](#invalid_input), test [`io_invalid_faults_from_any_state`](../../crates/vc-device/src/two_position.rs) |

## What it does not do

- It does not drive a valve with an output for each direction, or one that stays where it was left.
- It has no position between open and closed, and no speed. For a valve that controls pressure see the throttle valve.
- It does not look at pressure, flow, or the air supply. What must be true before it moves is an interlock's to say.
- It does not try again after a time-out, and it does not go back to where it was.
- It has no readings: its state and its travel times cannot be put in a log shape or on the run screen as a value.
- It does not count cycles or warn of a valve that is getting slower.

## For the tool builder

- Find out where the valve goes with its solenoid off, and give that as `normally`. Without switches, look at the valve itself: nothing else will show it.
- Fit a switch at the end that matters most to an interlock. A travel time says how long ago the valve was told, not where it is.
- Set `on_fault` from what the output does to this valve, not from the word. `hold` keeps an open valve open through a bad switch; what must open when things go wrong is a normally open valve.
- Take the time-outs and travel times from the slowest move seen on the tool, at the lowest air pressure it runs on, with room. Leave `input_filter_ms` out unless a switch bounces for longer.
- Where closing or opening could hit something, interlock that command, and protect against All off, a fault, and a lost bus with hardware.
- At the bench, open and close it and compare each switch with the valve; then hold a switch off to see the time-out, and pull the bus cable with the valve open.

## Where it was decided

- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D31](../decisions.md): `vc-device` shape (Goal 3 steps 3.2 and 3.3)
- [D33](../decisions.md): Devices in the cyclic task (Goal 3 step 3.5)
- [D68](../decisions.md): All off and fault reactions are never interlocked (Goal 6)
- [D70](../decisions.md): A lost bus faults every device, including one with no inputs
- [D172](../decisions.md): A fault never switches an output on, and a lost bus switches off one that was held
- [Goal 3 — Device state machines](../goals/goal-03-device-state-machines.md)
