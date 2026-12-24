<!-- Built by `cargo xtask device-docs` from the code, docs/devices/two_position.toml, and docs/devices/two_position.scenarios.toml. Do not edit it: change those and build again. -->

# Two-position device

|  |  |
| --- | --- |
| In a device file | `type = "two_position"` |
| State machine | [crates/vc-device/src/two_position.rs](../../crates/vc-device/src/two_position.rs) |
| VacuumCore | 0.15.0 |
| [Assumptions](#assumptions) | approved 2026-12-23 |

## What it is

Something that is at one of two ends, moved by one digital output, with a position input or a travel time at each end. `rest` is the end it takes with the output off, `actuated` the end it takes with the output on. VacuumCore switches the output, waits for the device to arrive, and faults when an input says that it did not arrive or did not stay.

It stands for:

- An actuator that one output moves and that goes back by itself when the output is off, such as a pneumatic cylinder with a spring return and a single solenoid pilot, for lift pins or a shutter.
- The same with a position switch at both ends, at one end, or at neither.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `output` | output | digital | yes | The digital output that moves the device: on towards `actuated`, off towards `rest`. |
| `actuated_input` | input | digital | this or `actuated_travel_ms` | The input that is on when the device is at the end it takes with the output on. Leave it out, and give `actuated_travel_ms`, if there is none. No key inverts it. |
| `rest_input` | input | digital | this or `rest_travel_ms` | The input that is on when the device is at the end it takes with the output off. Leave it out, and give `rest_travel_ms`, if there is none. No key inverts it. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `actuate_timeout_ms` | milliseconds | with `actuated_input`; refused otherwise |  | How long actuating may take, counted from the command, or from a Reset with the output on. Turning round starts it again; a second Actuate does not. At least two cycles. |
| `return_timeout_ms` | milliseconds | with `rest_input`; refused otherwise |  | How long returning may take, counted from the command, from the first cycle, or from a Reset with the output off. Turning round starts it again; a second Return does not. At least two cycles. |
| `actuated_travel_ms` | milliseconds | this or `actuated_input` |  | How long after the command the device counts as actuated, with nothing to see that it is. Turning round counts the whole time again. At least two cycles. |
| `rest_travel_ms` | milliseconds | this or `rest_input` |  | How long after the command, or the first cycle, the device counts as at rest, with nothing to see that it is. Turning round counts the whole time again. At least two cycles. |
| `input_filter_ms` | milliseconds | no | 50 | How long both inputs may be on, or the input of the end it is at off, before it is a fault; one time for the two together. It does not delay arrival or an invalid input. Any value is taken, also 0 and one longer than the time-outs, and also with no inputs, where it does nothing. |
| `on_fault` | `"off"`, `"hold"` | yes |  | What a fault does to the output, not to the device: `off` sends it to rest, `hold` leaves the output as it was. A fault never switches it on, and a lost bus switches it off either way. |

No tool in the repository has one to show.

## States

An interlock's condition or a behavior can require a settled state, and no other.

| State | Settled | Meaning |
| --- | --- | --- |
| `rest` | yes | The device arrived at the end it takes with the output off, by `rest_input` or by `rest_travel_ms`. It leaves on Actuate or a fault. Only the inputs it has are watched. |
| `actuating` | no | The output is on and the device has not arrived. It leaves on arrival, on Return, All off, or on a fault. |
| `actuated` | yes | The device arrived at the end it takes with the output on, by `actuated_input` or by `actuated_travel_ms`. It leaves on Return, All off, or a fault. Only the inputs it has are watched. |
| `returning` | no | The output is off and the device has not arrived. It also starts here, unless `rest_input` is on, and `actuated_input` is not, in the first cycle. |
| `fault` | no | The device did not arrive, did not stay, or its inputs cannot be believed. The output is as `on_fault` says and the position is not known. Only Reset is taken; All off, or an interlock with `on_lost` that is lost, switches the output off and leaves the fault. |

```mermaid
stateDiagram-v2
    [*] --> returning
    rest --> actuating : two_position.actuate
    rest --> actuated : two_position.actuate
    rest --> fault : time, position_lost
    rest --> fault : inputs invalid, io_invalid
    actuating --> rest : two_position.return
    actuating --> actuated : actuated_input on
    actuating --> actuated : time
    actuating --> returning : two_position.return
    actuating --> fault : time, actuate_timeout
    actuating --> fault : time, both_inputs
    actuated --> returning : two_position.return
    actuated --> returning : all_off
    actuated --> fault : time, position_lost
    actuated --> fault : bus lost, io_invalid
    returning --> rest : rest_input on
    returning --> rest : time
    returning --> actuating : two_position.actuate
    returning --> actuated : two_position.actuate
    returning --> fault : time, return_timeout
    fault --> rest : two_position.reset
    fault --> actuating : two_position.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `rest` | `actuating` | two_position.actuate | `actuate_and_return`, `reversed`, `reversed_at_once`, and 10 more |
| `rest` | `actuated` | two_position.actuate | `one_input_stays_on`, `one_input_at_the_wrong_end` |
| `rest` | `fault` | time, position_lost | `one_filter_for_both`, `refused` |
| `rest` | `fault` | inputs invalid, io_invalid | `invalid_input` |
| `actuating` | `rest` | two_position.return | `reversed_at_once` |
| `actuating` | `actuated` | actuated_input on | `actuate_and_return`, `reversed`, `reversed_at_once`, and 5 more |
| `actuating` | `actuated` | time | `no_inputs` |
| `actuating` | `returning` | two_position.return | `reversed`, `reset_with_the_output_on` |
| `actuating` | `fault` | time, actuate_timeout | `actuate_timeout`, `all_off_in_a_held_fault`, `reset_with_the_output_on` |
| `actuating` | `fault` | time, both_inputs | `both_inputs` |
| `actuated` | `returning` | two_position.return | `actuate_and_return`, `reversed_at_once`, `return_timeout`, and 2 more |
| `actuated` | `returning` | all_off | `all_off` |
| `actuated` | `fault` | time, position_lost | `position_lost`, `held_fault_then_bus_lost`, `one_input_at_the_wrong_end` |
| `actuated` | `fault` | bus lost, io_invalid | `bus_lost` |
| `returning` | `rest` | rest_input on | `actuate_and_return`, `reversed`, `reversed_at_once`, and 14 more |
| `returning` | `rest` | time | `no_inputs`, `one_input_stays_on`, `one_input_at_the_wrong_end` |
| `returning` | `actuating` | two_position.actuate | `reversed` |
| `returning` | `actuated` | two_position.actuate | `reversed_at_once` |
| `returning` | `fault` | time, return_timeout | `return_timeout`, `inputs_swapped` |
| `fault` | `rest` | two_position.reset | `actuate_timeout`, `invalid_input`, `bus_lost`, and 1 more |
| `fault` | `actuating` | two_position.reset | `reset_with_the_output_on` |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `two_position.actuate` | Actuate |  | Service | Switches the output on, also while the device is returning. When it is actuated or actuating it is taken and changes nothing. |
| `two_position.return` | Return |  | Service | Switches the output off, also while the device is actuating. When it is at rest or returning it is taken and changes nothing. It is refused in a fault, also when `hold` left the output on. |
| `two_position.reset` | Reset |  | Service | Clears a fault and leaves the output as it is; the device is then on its way to the end that output drives it to, or there. If an input is still invalid it faults again in the same cycle. |

### What each state refuses

| State | `two_position.actuate` | `two_position.return` | `two_position.reset` |
| --- | --- | --- | --- |
| `rest` | accepted | accepted | refused: "not in fault" |
| `actuating` | accepted | accepted | refused: "not in fault" |
| `actuated` | accepted | accepted | refused: "not in fault" |
| `returning` | accepted | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `actuate_timeout` | The device did not arrive within `actuate_timeout_ms`: no air, a stuck actuator, or a switch out of place. A device with `actuated_travel_ms` never has it. |
| `return_timeout` | The device did not arrive within `return_timeout_ms`: a stuck actuator, air that does not vent, a switch out of place, or the two inputs swapped. A device with `rest_travel_ms` never has it. |
| `both_inputs` | Both inputs were on for longer than `input_filter_ms`, moving or at an end: a stuck switch, or a short in the wiring. Only a device with both inputs has it. |
| `position_lost` | The input of the end the device was at went off for longer than `input_filter_ms`, with no command: the device moved, the air failed, or the switch or its wire did. Time just before it with both inputs on counts towards the filter. |
| `io_invalid` | A terminal flagged one of its inputs as invalid, or the bus was lost. It faults at once, in any state, with no filter. The EL1008, the one digital input terminal in the catalogue, flags nothing: with it this is always a lost bus. |

What each leaves on the outputs, from the scenario named, run with each `on_fault`:

| Fault | On | `on_fault = "off"` | `on_fault = "hold"` | Scenario |
| --- | --- | --- | --- | --- |
| `actuate_timeout` | time | `output` off, was on | `output` on, was on | `actuate_timeout` |
| `return_timeout` | time | `output` off, was off | `output` off, was off | `return_timeout` |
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
| `two_position.actuate` | yes |
| `two_position.return` | yes |
| `two_position.reset` | no |

What an interlock of another device can require of this one: the states `rest`, `actuated`.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `two_position.return` | `two_position.actuate` | `rest`, `returning` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `rest`, `actuated`.
- No recipe parameter or system setting can be bound to it.
- A `command` node fails when the device is in `fault`.
- Retry sends `two_position.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `actuate_and_return`

The device is actuated and returned, and each input comes on in time.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 600 | `actuated_input` on |  | `actuated` | on |  |
| 2000 |  | `two_position.return` | `returning` | off |  |
| 2100 | `actuated_input` off |  | `returning` | off |  |
| 2500 | `rest_input` on |  | `rest` | off |  |
| 2600 |  |  | `rest` | off |  |

### `reversed`

The device is told to return while actuating and to actuate while returning; each time it turns round, with a full time-out again.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 1000 |  | `two_position.return` | `returning` | off |  |
| 1500 |  | `two_position.actuate` | `actuating` | on |  |
| 3400 | `actuated_input` on |  | `actuated` | on |  |
| 3500 |  |  | `actuated` | on |  |

### `reversed_at_once`

The device is called back before it has left its input: it counts as there in the same cycle, at either end.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 |  | `two_position.return` | `rest` | off |  |
| 1000 |  | `two_position.actuate` | `actuating` | on |  |
| 1100 | `rest_input` off |  | `actuating` | on |  |
| 1500 | `actuated_input` on |  | `actuated` | on |  |
| 2000 |  | `two_position.return` | `returning` | off |  |
| 2100 |  | `two_position.actuate` | `actuated` | on |  |
| 2500 |  |  | `actuated` | on |  |

### `actuate_timeout`

The actuated input never comes on; a second Actuate does not start the time-out again, and Reset leaves the device at rest.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 1500 |  | `two_position.actuate` | `actuating` | on |  |
| 2100 |  |  | `fault` | off | `actuate_timeout` |
| 2500 | `rest_input` on |  | `fault` | off | `actuate_timeout` |
| 3000 |  | `two_position.reset` | `rest` | off |  |
| 3100 |  |  | `rest` | off |  |

### `return_timeout`

The device is told to return and stays actuated.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 600 | `actuated_input` on |  | `actuated` | on |  |
| 1000 |  | `two_position.return` | `returning` | off |  |
| 4000 |  |  | `fault` | off | `return_timeout` |
| 4500 |  |  | `fault` | off | `return_timeout` |

### `both_inputs`

The rest input sticks on while the device actuates: both inputs are on, and it never counts as actuated.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 500 | `actuated_input` on |  | `actuating` | on |  |
| 610 |  |  | `fault` | off | `both_inputs` |
| 1000 |  |  | `fault` | off | `both_inputs` |

### `short_loss`

An input drops out for no longer than the filter, twice, and nothing happens.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 1000 | `rest_input` off |  | `rest` | off |  |
| 1100 | `rest_input` on |  | `rest` | off |  |
| 1200 | `rest_input` off |  | `rest` | off |  |
| 1300 | `rest_input` on |  | `rest` | off |  |
| 2000 |  |  | `rest` | off |  |

### `position_lost`

The actuated input of an actuated device goes off for longer than the filter.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 600 | `actuated_input` on |  | `actuated` | on |  |
| 2000 | `actuated_input` off |  | `actuated` | on |  |
| 2110 |  |  | `fault` | off | `position_lost` |
| 2500 |  |  | `fault` | off | `position_lost` |

### `one_filter_for_both`

Both inputs are on for 80 ms and then only the wrong one: the filter runs on, and the fault is the one seen last.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 1000 | `actuated_input` on |  | `rest` | off |  |
| 1080 | `rest_input` off |  | `rest` | off |  |
| 1110 |  |  | `fault` | off | `position_lost` |
| 1500 |  |  | `fault` | off | `position_lost` |

### `invalid_input`

An invalid input is a fault at once, also at rest, and a Reset while it is still invalid faults again in the same cycle.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 1000 | inputs invalid |  | `fault` | off | `io_invalid` |
| 1200 |  | `two_position.reset` | `fault` | off | `io_invalid` |
| 1500 | inputs valid |  | `fault` | off | `io_invalid` |
| 2000 |  | `two_position.reset` | `rest` | off |  |
| 2100 |  |  | `rest` | off |  |

### `bus_lost`

The bus is lost with the device actuated and comes back; the device goes to rest and stays there until it is told to actuate.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 600 | `actuated_input` on |  | `actuated` | on |  |
| 2000 | bus lost |  | `fault` | off | `io_invalid` |
| 2500 | `actuated_input` off, bus back, `rest_input` on |  | `fault` | off | `io_invalid` |
| 3000 |  | `two_position.reset` | `rest` | off |  |
| 3100 |  |  | `rest` | off |  |

### `held_fault_then_bus_lost`

With `on_fault = "hold"` a fault leaves the output on; losing the bus switches it off, and it stays off when the bus is back.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 600 | `actuated_input` on |  | `actuated` | on |  |
| 1000 | `actuated_input` off |  | `actuated` | on |  |
| 1110 |  |  | `fault` | on | `position_lost` |
| 3000 | bus lost |  | `fault` | off | `position_lost` |
| 4000 | bus back |  | `fault` | off | `position_lost` |
| 4500 |  |  | `fault` | off | `position_lost` |

### `all_off`

All off with the device actuated.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 600 | `actuated_input` on |  | `actuated` | on |  |
| 2000 |  | `all_off` | `returning` | off |  |
| 2100 | `actuated_input` off |  | `returning` | off |  |
| 2500 | `rest_input` on |  | `rest` | off |  |
| 2600 |  |  | `rest` | off |  |

### `all_off_in_a_held_fault`

All off in a held fault switches the output off; the fault stays until Reset.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 2100 |  |  | `fault` | on | `actuate_timeout` |
| 3000 |  | `all_off` | `fault` | off | `actuate_timeout` |
| 3500 | `rest_input` on |  | `fault` | off | `actuate_timeout` |
| 4000 |  | `two_position.reset` | `rest` | off |  |
| 4100 |  |  | `rest` | off |  |

### `reset_with_the_output_on`

With `on_fault = "hold"` Return is refused in the fault and the output stays on, through Reset too; the Return after it switches the output off.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.actuate` | `actuating` | on |  |
| 200 | `rest_input` off |  | `actuating` | on |  |
| 2100 |  |  | `fault` | on | `actuate_timeout` |
| 2500 |  | `two_position.return`, refused: "in fault: reset it first" | `fault` | on | `actuate_timeout` |
| 3000 |  | `two_position.reset` | `actuating` | on |  |
| 4500 |  | `two_position.return` | `returning` | off |  |
| 5000 | `rest_input` on |  | `rest` | off |  |
| 5100 |  |  | `rest` | off |  |

### `starts_actuated`

The program starts with the device still actuated: it returns, without a command.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `actuated_input` on |  | `returning` | off |  |
| 200 | `actuated_input` off |  | `returning` | off |  |
| 700 | `rest_input` on |  | `rest` | off |  |
| 1000 |  |  | `rest` | off |  |

### `inputs_swapped`

The two inputs are swapped: the device is at rest with its actuated input on, and faults the first time the program runs.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `actuated_input` on |  | `returning` | off |  |
| 3000 |  |  | `fault` | off | `return_timeout` |
| 3500 |  |  | `fault` | off | `return_timeout` |

### `no_inputs`

With no inputs the position is counted from the travel times, at the start as well.

Without `actuate_timeout_ms`, with `actuated_travel_ms = 500`, with `rest_travel_ms = 800`, without `return_timeout_ms`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `returning` | off |  |
| 800 |  |  | `rest` | off |  |
| 1000 |  | `two_position.actuate` | `actuating` | on |  |
| 1500 |  |  | `actuated` | on |  |
| 2000 |  | `two_position.return` | `returning` | off |  |
| 2800 |  |  | `rest` | off |  |
| 3000 |  |  | `rest` | off |  |

### `one_input_stays_on`

With no rest input, an actuated input that stays on is not noticed: the device counts as at rest after its travel time, and as actuated in the cycle it is told to.

With `rest_travel_ms = 800`, without `return_timeout_ms`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `actuated_input` on |  | `returning` | off |  |
| 800 |  |  | `rest` | off |  |
| 1000 |  | `two_position.actuate` | `actuated` | on |  |
| 2000 |  | `two_position.return` | `returning` | off |  |
| 2800 |  |  | `rest` | off |  |
| 3000 |  |  | `rest` | off |  |

### `one_input_at_the_wrong_end`

The only input is the actuated one, wired to the switch at rest: the device counts as actuated in the cycle it is told to, and faults when it leaves rest.

With `rest_travel_ms = 800`, without `return_timeout_ms`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `actuated_input` on |  | `returning` | off |  |
| 800 |  |  | `rest` | off |  |
| 1000 |  | `two_position.actuate` | `actuated` | on |  |
| 1100 | `actuated_input` off |  | `actuated` | on |  |
| 1210 |  |  | `fault` | off | `position_lost` |
| 1500 |  |  | `fault` | off | `position_lost` |

### `refused`

What is refused changes nothing, and neither does a command to go where the device is.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `rest_input` on |  | `rest` | off |  |
| 100 |  | `two_position.reset`, refused: "not in fault" | `rest` | off |  |
| 200 |  | `two_position.return` | `rest` | off |  |
| 1000 | `rest_input` off |  | `rest` | off |  |
| 1110 |  |  | `fault` | off | `position_lost` |
| 2000 |  | `two_position.actuate`, refused: "in fault: reset it first" | `fault` | off | `position_lost` |
| 2100 |  | `two_position.return`, refused: "in fault: reset it first" | `fault` | off | `position_lost` |
| 2500 |  |  | `fault` | off | `position_lost` |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| TWO-A1 | The device goes to its rest end by itself when the output is off, and stays there. One that stays where it was left, such as a cylinder with two solenoids, does not return when VacuumCore says so. | [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** Only a `rest_input` shows it, as a time-out. Without that input nothing does. |
| TWO-A3 | With no input at an end, the device is there when the travel time is over. One that is slower, stuck, or without air counts as there all the same, and an interlock that requires that state is met. | [D31](../decisions.md), [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** The travel time is a number in the device file; there is no input to compare it with. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| TWO-A2 | Each input is wired to its own key. The device file takes them swapped; a device with both inputs then never arrives at rest, and faults with `return_timeout` the first time the program runs. | [goal-03](../goals/goal-03-device-state-machines.md) | scenario [`inputs_swapped`](#inputs_swapped) |
| TWO-A4 | The input at one end is not used to judge the other. A device with an `actuated_input` and `rest_travel_ms` counts as at rest after that time, also with its actuated input still on. | [D31](../decisions.md), [goal-03](../goals/goal-03-device-state-machines.md) | scenario [`one_input_stays_on`](#one_input_stays_on) |
| TWO-A5 | An input that is on means the device is at that end now. It need not have gone off first: a device called back before it left its input counts as there in the same cycle, and so does one whose only input is stuck on, or is wired to the other end. | [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** Only the input of the other end shows a stuck one, as `both_inputs`, once the device gets there. With one input, one that is stuck on shows nothing. |
| TWO-A6 | An input that is off means the device is not at that end. A broken wire or a switch without its supply reads the same, so it shows as `position_lost` or a time-out, and for the end the device is not at only when it next goes there. | [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** A digital input is on or off, and the one digital input terminal in the catalogue reports no broken wire. |
| TWO-A10 | The output's terminal switches off by itself when process data stops, so a crash of the program sends the device to rest. | [D24](../decisions.md), bench: docs/target-setup.md, Fault and shutdown checks (step 1.8) and Fault checks with the analog and relay outputs (Goal 2 step 2.7) | **not checked.** It is the terminal's own watchdog, which the device file does not look at. The bench showed it for an EL2008 and an EL2624. |
| TWO-A11 | `input_filter_ms` is longer than the bounce of the switches and shorter than any loss of position that matters. A long one hides both `position_lost` and `both_inputs`. | [D31](../decisions.md), [goal-03](../goals/goal-03-device-state-machines.md) | **not checked.** It is not compared with anything: a device file with 0 or with 60000 is taken. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| TWO-A7 | Rest is the right place to be when the program starts, on All off, and when the bus is lost: the output is off, the device returns, and no interlock stops it. | [D24](../decisions.md), [D33](../decisions.md), [D68](../decisions.md) | scenario [`starts_actuated`](#starts_actuated), scenario [`all_off`](#all_off), scenario [`bus_lost`](#bus_lost), test [`bus_loss_forces_output_off_whatever_on_fault_says`](../../crates/vc-device/src/two_position.rs) |
| TWO-A8 | Switching the output off is right whenever the bus is lost, also for a tool that chose `hold` and a device held in a fault; it stays off until Reset and a new command. | [D24](../decisions.md), [D70](../decisions.md), [D172](../decisions.md) | test [`bus_loss_switches_off_an_output_held_in_a_fault`](../../crates/vc-device/src/two_position.rs), scenario [`bus_lost`](#bus_lost), scenario [`held_fault_then_bus_lost`](#held_fault_then_bus_lost) |
| TWO-A9 | An invalid input is a fault also for a device at rest, so a terminal that flags its inputs for a moment leaves its devices in fault until each is reset. | [goal-03](../goals/goal-03-device-state-machines.md) | scenario [`invalid_input`](#invalid_input), test [`io_invalid_faults_from_any_state`](../../crates/vc-device/src/two_position.rs) |
| TWO-A12 | Whoever writes an interlock or a behavior knows which end of the hardware is `rest`. The words say only whether the output is off or on, not up or down, or open or shut; one that names the wrong end is taken. | [goal-03](../goals/goal-03-device-state-machines.md), [D66](../decisions.md) | **not checked.** Nothing in the device file says what the two ends are on the tool. |

## What it does not do

- It does not drive an actuator with an output for each direction, or one that stays where it was left.
- It has no position between its two ends, and no speed.
- It has no words for open and closed, and no `normally`. For a valve use the valve, which is this device with those words.
- It does not invert an input: a switch that is off at its end cannot be used as it is.
- It does not look at the air supply, or at what is in the way. What must be true before it moves is an interlock's to say.
- It does not try again after a time-out, and it does not go back to where it was.
- It has no readings: its state and its travel times cannot be put in a log shape or on the run screen as a value.
- It does not count cycles or warn of an actuator that is getting slower.

## For the tool builder

- Find out where the device goes with its output off: that end is `rest`. Write down which end that is on the tool, for whoever writes the interlocks and behaviors.
- Fit a switch at the end that matters most to an interlock, and at both if you can: the second is what shows that the first is stuck. A travel time says how long ago the device was told, not where it is.
- Wire each switch so that it is on at its own end.
- Set `on_fault` from what the output does to this device, not from the word. With `hold` an output stays on in a fault, and Return is refused: All off switches it off, or Reset and then Return. So does an interlock that is lost, but only one with `on_lost`.
- Take the time-outs and travel times from the slowest move seen on the tool, at the lowest air pressure it runs on, with room. Leave `input_filter_ms` out unless a switch bounces for longer.
- Where a move could hit something, interlock that command, and protect against All off, a fault, and a lost bus with hardware.
- At the bench, actuate and return it and compare each input with the device; then hold a switch off to see the time-out, and pull the bus cable with the device actuated.

## Where it was decided

- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D31](../decisions.md): `vc-device` shape (Goal 3 steps 3.2 and 3.3)
- [D33](../decisions.md): Devices in the cyclic task (Goal 3 step 3.5)
- [D66](../decisions.md): Which commands can be interlocked, and which states a condition can name (Goal 6)
- [D68](../decisions.md): All off and fault reactions are never interlocked (Goal 6)
- [D70](../decisions.md): A lost bus faults every device, including one with no inputs
- [D172](../decisions.md): A fault never switches an output on, and a lost bus switches off one that was held
- [Goal 3 — Device state machines](../goals/goal-03-device-state-machines.md)
