<!-- Built by `cargo xtask device-docs` from the code, docs/devices/geneva_indexer.toml, and docs/devices/geneva_indexer.scenarios.toml. Do not edit it: change those and build again. -->

# Geneva indexer

|  |  |
| --- | --- |
| In a device file | `type = "geneva_indexer"` |
| State machine | [crates/vc-device/src/geneva.rs](../../crates/vc-device/src/geneva.rs) |
| VacuumCore | 0.18.0 |
| [Assumptions](#assumptions) | approved 2026-12-27 |

## What it is

A turntable of pockets, such as the crucible of an e-beam evaporator, turned by a Geneva mechanism: each turn of the motor's drive moves it on by one pocket and holds it there. One digital output runs the motor, a second may turn it back, an index sensor on the drive says that it is at rest in a pocket, and up to five sensors give the pocket as a code. VacuumCore is told a pocket, runs the motor, counts the pockets that pass, compares each with its code, and switches the motor off at the index of the one that was asked for.

It stands for:

- A crucible indexer with a geared synchronous motor on a relay, an index sensor on the drive, and pocket sensors that read a code.
- The same with a second relay for the direction.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `run` | output | digital | yes | The digital output that runs the motor: on for as long as it is to turn. |
| `reverse` | output | digital | no | The digital output that turns the motor the other way while it is on. It is on only for a move back, and off at rest. Without it the indexer turns forward only. |
| `index_input` | input | digital | yes | The input that is on while the drive is at rest in a pocket and off while it turns. The motor is switched off in the cycle it comes on. No key inverts it. |
| `position_inputs` | input | digital | yes | The pocket sensors, 1 to 5 of them, the lowest bit first: with three, they read a number from 0 to 7. They are looked at only while the index is on. No key inverts them; a sensor that is on where another is off is a matter of `codes`. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `codes` | a list of whole numbers | yes |  | What the pocket sensors read at pocket 1, pocket 2, and so on. How many there are is how many pockets it has, 2 to 16. Each code is used once. |
| `forward_counts` | `"up"`, `"down"` | no | `"up"` | Whether the pocket numbers go `up` or `down` as the motor turns forward. With the wrong one a move ends at its first index with `wrong_position`. |
| `step_timeout_ms` | milliseconds | yes |  | The longest that one pocket may take, from the motor's start to the first index and from each index to the next. It is also how long after the motor went off a lost pocket is called `overran`. |
| `leave_ms` | milliseconds | no |  | The longest that the index may stay on after the motor starts, `input_filter_ms` included. It shows a dead motor sooner than `step_timeout_ms`, which is the limit without it. |
| `reverse_wait_ms` | milliseconds | with `reverse`; refused otherwise |  | How long the motor is off before the direction changes, and how long after it before the motor starts. It is waited for before a move back, and again before a move forward that comes right after one. |
| `shortest` | true or false | no; only with `reverse` | false | Go the shorter way round, and forward when both are as long. Without it the indexer always turns forward, and `reverse` is never switched on. |
| `input_filter_ms` | milliseconds | no | 50 | How long the inputs must be the same at rest to be believed, and how long the index must be off for the motor to have left a pocket. The index that ends a move is not filtered. At least two cycles. |

From [tools/bench/geneva/devices.toml](../../tools/bench/geneva/devices.toml):

```toml
[[device]]
name = "crucible"
type = "geneva_indexer"
run = "do.ch4"
reverse = "do.ch5"
index_input = "di.ch5"
position_inputs = ["di.ch6", "di.ch7", "di.ch8"]
codes = [1, 2, 3, 4, 5, 6]
step_timeout_ms = 30000
reverse_wait_ms = 500
shortest = true
```

## States

An interlock's condition or a behavior can require a settled state, and no other.

| State | Settled | Meaning |
| --- | --- | --- |
| `unknown` | no | The motor is off and the pocket is not known: it is between two, the inputs are not valid, or they have not yet been the same for `input_filter_ms`. The program starts here, and so does the time after Stop, All off, or Reset. Go is taken. |
| `moving` | no | It was sent to a pocket and is not yet at rest there. The motor runs, or is off while the direction changes, or has just been switched off at the wanted index. It leaves when the index and the code have stayed for `input_filter_ms`, on Stop, on All off, or on a fault. |
| `at_position` | yes | The motor is off, the index is on, and the code is a pocket's; which one is the reading `pocket`. It leaves on a Go to another pocket, or when the index goes off or the code changes for `input_filter_ms`, which is a fault. |
| `fault` | no | A move did not go as counted, the pocket was lost, or an input cannot be believed. The motor is off, and the pocket is not known. Only Reset is taken. |

```mermaid
stateDiagram-v2
    [*] --> unknown
    unknown --> moving : geneva.go
    unknown --> at_position : time
    unknown --> fault : time, no_position
    unknown --> fault : geneva.go, io_invalid
    moving --> unknown : geneva.stop
    moving --> unknown : all_off
    moving --> at_position : time
    moving --> fault : time, move_timeout
    moving --> fault : index_input on, wrong_position
    moving --> fault : index_input on, no_position
    moving --> fault : inputs invalid, io_invalid
    moving --> fault : bus lost, io_invalid
    at_position --> unknown : inputs invalid
    at_position --> unknown : bus lost
    at_position --> moving : geneva.go
    at_position --> fault : time, overran
    at_position --> fault : time, position_lost
    fault --> unknown : geneva.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `unknown` | `moving` | geneva.go | `stopped_between_pockets` |
| `unknown` | `at_position` | time | `one_pocket`, `past_a_pocket`, `shorter_way`, and 17 more |
| `unknown` | `fault` | time, no_position | `no_pocket_at_rest` |
| `unknown` | `fault` | geneva.go, io_invalid | `started_with_an_invalid_input` |
| `moving` | `unknown` | geneva.stop | `stopped_between_pockets` |
| `moving` | `unknown` | all_off | `all_off` |
| `moving` | `at_position` | time | `one_pocket`, `past_a_pocket`, `shorter_way`, and 4 more |
| `moving` | `fault` | time, move_timeout | `never_leaves`, `never_arrives`, `refused` |
| `moving` | `fault` | index_input on, wrong_position | `wrong_direction`, `missed_index` |
| `moving` | `fault` | index_input on, no_position | `late_code` |
| `moving` | `fault` | inputs invalid, io_invalid | `invalid_input` |
| `moving` | `fault` | bus lost, io_invalid | `bus_lost` |
| `at_position` | `unknown` | inputs invalid | `invalid_input`, `started_with_an_invalid_input` |
| `at_position` | `unknown` | bus lost | `bus_lost_at_rest` |
| `at_position` | `moving` | geneva.go | `one_pocket`, `past_a_pocket`, `shorter_way`, and 13 more |
| `at_position` | `fault` | time, overran | `motor_runs_on` |
| `at_position` | `fault` | time, position_lost | `moved_at_rest` |
| `fault` | `unknown` | geneva.reset | `never_leaves`, `no_pocket_at_rest`, `bus_lost` |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `geneva.go` | Go | 1 to how many `codes` there are | Service | Goes to the pocket given, a whole number from 1. At that pocket already, nothing moves. From between two pockets it runs forward to the next index first, reads where it is, and goes on forward. In a move it is refused: wait, or Stop first. |
| `geneva.stop` | Stop |  | Service | Switches the motor off where it is, which is most likely between two pockets. At rest it is taken and moves nothing. It is refused in a fault, where the motor is off. |
| `geneva.reset` | Reset |  | Service | Clears a fault. Nothing moves: the state is then what the inputs show, `at_position` or `unknown`, and the same fault again if the code is still no pocket's. |

### What each state refuses

| State | `geneva.go` | `geneva.stop` | `geneva.reset` |
| --- | --- | --- | --- |
| `unknown` | refused: "not one of its pockets" | accepted | refused: "not in fault" |
| `moving` | refused: "moving: wait for it, or stop it first" | accepted | refused: "not in fault" |
| `at_position` | refused: "not one of its pockets" | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

A value of `geneva.go` that is not a finite number is refused: "not one of its pockets".

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `move_timeout` | The index did not go off within `leave_ms` of the motor's start, or the next one did not come on within `step_timeout_ms`: a motor without power, a drive that is stuck, a broken index sensor, or too short a time. |
| `wrong_position` | At an index the code was a pocket's, and not the one that the count says: a direction that did not change, a wrong `forward_counts`, an index that was missed, or a pocket sensor that failed. |
| `no_position` | At an index, in a move or at rest, the code was no pocket's: a pocket sensor that failed or is out of place, or a wrong line in `codes`. |
| `overran` | The motor was switched off less than `step_timeout_ms` before, and it went on out of its pocket: a relay that is welded, or a drive that coasts past the index. |
| `position_lost` | At rest in a pocket for longer than that, the index went off or the code changed for `input_filter_ms`: it was turned by hand, or a sensor or its wire failed. |
| `io_invalid` | An input was invalid in a move, or when Go was given, or the bus was lost in a move. It faults at once, with no filter. The EL1008, the one digital input terminal in the catalogue, flags nothing: with it this is always a lost bus. |

What each leaves on the outputs, from the scenario named:

| Fault | On | Outputs | Scenario |
| --- | --- | --- | --- |
| `move_timeout` | time | `run` off, was on | `never_leaves` |
| `wrong_position` | index_input on | `run` off, was on | `wrong_direction` |
| `no_position` | index_input on | `run` off, was on | `late_code` |
| `no_position` | time | `run` off, was off | `no_pocket_at_rest` |
| `overran` | time | `run` off, was off | `motor_runs_on` |
| `position_lost` | time | `run` off, was off | `moved_at_rest` |
| `io_invalid` | inputs invalid | `run` off, was on | `invalid_input` |
| `io_invalid` | geneva.go | `run` off, was off | `started_with_an_invalid_input` |
| `io_invalid` | bus lost | `run` off, was on | `bus_lost` |

## Readings

For the run screen, a log shape, and a result, as `system.device.reading`.

| Reading | Title | Unit | What it is | Meaning |
| --- | --- | --- | --- | --- |
| `setpoint` | Setpoint | the device's | setpoint | The pocket last asked for. There is none before the first Go and after Stop, All off, and Reset; in a fault it is where the move was going. |
| `pocket` | Pocket | the device's | measurement | The pocket it is at. There is none in any state but `at_position`. |

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `geneva.go` | yes |
| `geneva.stop` | no |
| `geneva.reset` | no |

What an interlock of another device can require of this one: the states `at_position`.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `geneva.stop` | `geneva.go` | `unknown`, `at_position` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `at_position`.
- A recipe parameter or a system setting can be the value of `geneva.go`: 1 to how many `codes` there are, in the device's unit.
- A `command` node fails when the device is in `fault`.
- Retry sends `geneva.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `one_pocket`

The next pocket: the motor goes off in the cycle the index comes on, and it is at the pocket once the inputs have stayed so.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 2 | `moving` | on | 2 | none |  |
| 200 | `index_input` off |  | `moving` | on | 2 | none |  |
| 500 | `position_inputs` 0 |  | `moving` | on | 2 | none |  |
| 900 | `position_inputs` 2 |  | `moving` | on | 2 | none |  |
| 1100 | `index_input` on |  | `moving` | off | 2 | none |  |
| 1150 |  |  | `at_position` | off | 2 | 2 |  |
| 1500 |  |  | `at_position` | off | 2 | 2 |  |

### `past_a_pocket`

Two pockets on: at the index of the one between, the code is as counted and the motor runs on.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 3 | `moving` | on | 3 | none |  |
| 200 | `index_input` off |  | `moving` | on | 3 | none |  |
| 900 | `position_inputs` 2 |  | `moving` | on | 3 | none |  |
| 1100 | `index_input` on |  | `moving` | on | 3 | none |  |
| 1200 | `index_input` off |  | `moving` | on | 3 | none |  |
| 1900 | `position_inputs` 3 |  | `moving` | on | 3 | none |  |
| 2100 | `index_input` on |  | `moving` | off | 3 | none |  |
| 2150 |  |  | `at_position` | off | 3 | 3 |  |
| 2500 |  |  | `at_position` | off | 3 | 3 |  |

### `shorter_way`

With `reverse` and `shortest`, from pocket 1 to 6 it turns back: the direction changes only while the motor has been off for `reverse_wait_ms`, before and after.

With `reverse`, with `reverse_wait_ms = 300`, with `shortest`.

| t (ms) | Input | Command | State | `run` out | `reverse` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | off | none | none |  |
| 50 |  |  | `at_position` | off | off | none | 1 |  |
| 1000 |  | `geneva.go` 6 | `moving` | off | on | 6 | none |  |
| 1300 |  |  | `moving` | on | on | 6 | none |  |
| 1400 | `index_input` off |  | `moving` | on | on | 6 | none |  |
| 2100 | `position_inputs` 6 |  | `moving` | on | on | 6 | none |  |
| 2300 | `index_input` on |  | `moving` | off | on | 6 | none |  |
| 2350 |  |  | `at_position` | off | on | 6 | 6 |  |
| 2600 |  |  | `at_position` | off | off | 6 | 6 |  |
| 3000 |  |  | `at_position` | off | off | 6 | 6 |  |

### `already_there`

Go to the pocket it is at: nothing moves.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 500 |  | `geneva.go` 1 | `at_position` | off | 1 | 1 |  |
| 1000 |  |  | `at_position` | off | 1 | 1 |  |

### `counts_down`

With `forward_counts = "down"` the pocket after 1 is 6.

With `forward_counts = "down"`.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 6 | `moving` | on | 6 | none |  |
| 200 | `index_input` off |  | `moving` | on | 6 | none |  |
| 900 | `position_inputs` 6 |  | `moving` | on | 6 | none |  |
| 1100 | `index_input` on |  | `moving` | off | 6 | none |  |
| 1150 |  |  | `at_position` | off | 6 | 6 |  |
| 1500 |  |  | `at_position` | off | 6 | 6 |  |

### `stopped_between_pockets`

Stop in a move leaves it between two pockets, and it does not know which; Go runs forward to the next index, reads where it is, and goes on from there.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 2 | `moving` | on | 2 | none |  |
| 200 | `index_input` off |  | `moving` | on | 2 | none |  |
| 500 | `position_inputs` 0 |  | `moving` | on | 2 | none |  |
| 600 |  | `geneva.stop` | `unknown` | off | none | none |  |
| 1000 |  | `geneva.go` 3 | `moving` | on | 3 | none |  |
| 1300 | `position_inputs` 2 |  | `moving` | on | 3 | none |  |
| 1500 | `index_input` on |  | `moving` | on | 3 | none |  |
| 1600 | `index_input` off |  | `moving` | on | 3 | none |  |
| 2300 | `position_inputs` 3 |  | `moving` | on | 3 | none |  |
| 2500 | `index_input` on |  | `moving` | off | 3 | none |  |
| 2550 |  |  | `at_position` | off | 3 | 3 |  |
| 3000 |  |  | `at_position` | off | 3 | 3 |  |

### `never_leaves`

The motor does not turn: the index stays on for `leave_ms`, and it is a fault; Reset shows it where it still is.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 2 | `moving` | on | 2 | none |  |
| 600 |  |  | `fault` | off | 2 | none | `move_timeout` |
| 1000 |  | `geneva.reset` | `unknown` | off | none | none |  |
| 1050 |  |  | `at_position` | off | none | 1 |  |
| 1500 |  |  | `at_position` | off | none | 1 |  |

### `never_arrives`

The next index does not come on within `step_timeout_ms`: the motor goes off.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 2 | `moving` | on | 2 | none |  |
| 200 | `index_input` off |  | `moving` | on | 2 | none |  |
| 2100 |  |  | `fault` | off | 2 | none | `move_timeout` |
| 2500 |  |  | `fault` | off | 2 | none | `move_timeout` |

### `wrong_direction`

It turns the other way than it is told, or `forward_counts` is wrong: the first index has another pocket's code.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 3 | `moving` | on | 3 | none |  |
| 200 | `index_input` off |  | `moving` | on | 3 | none |  |
| 900 | `position_inputs` 6 |  | `moving` | on | 3 | none |  |
| 1100 | `index_input` on |  | `fault` | off | 3 | none | `wrong_position` |
| 1500 |  |  | `fault` | off | 3 | none | `wrong_position` |

### `missed_index`

An index that is too short to be seen: the count is one behind, and the next index has another pocket's code.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 3 | `moving` | on | 3 | none |  |
| 200 | `index_input` off |  | `moving` | on | 3 | none |  |
| 900 | `position_inputs` 2 |  | `moving` | on | 3 | none |  |
| 1700 | `position_inputs` 3 |  | `moving` | on | 3 | none |  |
| 1900 | `index_input` on |  | `fault` | off | 3 | none | `wrong_position` |
| 2300 |  |  | `fault` | off | 3 | none | `wrong_position` |

### `late_code`

The pocket sensors change 20 ms after the index comes on: the code is read in the first cycle of the index, and is no pocket's.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 2 | `moving` | on | 2 | none |  |
| 200 | `index_input` off |  | `moving` | on | 2 | none |  |
| 500 | `position_inputs` 0 |  | `moving` | on | 2 | none |  |
| 1100 | `index_input` on |  | `fault` | off | 2 | none | `no_position` |
| 1120 | `position_inputs` 2 |  | `fault` | off | 2 | none | `no_position` |
| 1500 |  |  | `fault` | off | 2 | none | `no_position` |

### `no_pocket_at_rest`

At the start the index is on with a code that is no pocket's: a fault, and Reset with it still so faults again.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 7 |  | `unknown` | off | none | none |  |
| 50 |  |  | `fault` | off | none | none | `no_position` |
| 500 |  | `geneva.reset` | `unknown` | off | none | none |  |
| 550 |  |  | `fault` | off | none | none | `no_position` |
| 1000 |  |  | `fault` | off | none | none | `no_position` |

### `motor_runs_on`

The motor does not stop, as with a welded relay: it counts as at the pocket until the index goes off, and then it is a fault.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 2 | `moving` | on | 2 | none |  |
| 200 | `index_input` off |  | `moving` | on | 2 | none |  |
| 900 | `position_inputs` 2 |  | `moving` | on | 2 | none |  |
| 1100 | `index_input` on |  | `moving` | off | 2 | none |  |
| 1150 |  |  | `at_position` | off | 2 | 2 |  |
| 1300 | `index_input` off |  | `at_position` | off | 2 | 2 |  |
| 1350 |  |  | `fault` | off | 2 | none | `overran` |
| 1700 |  |  | `fault` | off | 2 | none | `overran` |

### `moved_at_rest`

At rest for longer than `step_timeout_ms`, the index drops out for less than the filter, which is nothing, and then goes off: the pocket is lost.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 3000 | `index_input` off |  | `at_position` | off | none | 1 |  |
| 3040 | `index_input` on |  | `at_position` | off | none | 1 |  |
| 4000 | `index_input` off |  | `at_position` | off | none | 1 |  |
| 4050 |  |  | `fault` | off | none | none | `position_lost` |
| 4500 |  |  | `fault` | off | none | none | `position_lost` |

### `contact_bounces`

The index drops out for 30 ms while the motor runs past it: it is one pocket, not two.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 3 | `moving` | on | 3 | none |  |
| 200 | `index_input` off |  | `moving` | on | 3 | none |  |
| 900 | `position_inputs` 2 |  | `moving` | on | 3 | none |  |
| 1100 | `index_input` on |  | `moving` | on | 3 | none |  |
| 1130 | `index_input` off |  | `moving` | on | 3 | none |  |
| 1160 | `index_input` on |  | `moving` | on | 3 | none |  |
| 1300 | `index_input` off |  | `moving` | on | 3 | none |  |
| 1900 | `position_inputs` 3 |  | `moving` | on | 3 | none |  |
| 2100 | `index_input` on |  | `moving` | off | 3 | none |  |
| 2150 |  |  | `at_position` | off | 3 | 3 |  |
| 2500 |  |  | `at_position` | off | 3 | 3 |  |

### `invalid_input`

An invalid input at rest is not a fault, but the pocket is not known meanwhile; in a move it is a fault at once.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 500 | inputs invalid |  | `unknown` | off | none | none |  |
| 1000 | inputs valid |  | `unknown` | off | none | none |  |
| 1050 |  |  | `at_position` | off | none | 1 |  |
| 1500 |  | `geneva.go` 2 | `moving` | on | 2 | none |  |
| 1600 | `index_input` off |  | `moving` | on | 2 | none |  |
| 2000 | inputs invalid |  | `fault` | off | 2 | none | `io_invalid` |
| 2500 |  |  | `fault` | off | 2 | none | `io_invalid` |

### `started_with_an_invalid_input`

Go while an input is invalid faults in the same cycle, and the motor is never switched on.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 500 | inputs invalid |  | `unknown` | off | none | none |  |
| 1000 |  | `geneva.go` 2 | `fault` | off | 2 | none | `io_invalid` |
| 1500 |  |  | `fault` | off | 2 | none | `io_invalid` |

### `bus_lost`

The bus is lost in a move and comes back: the motor stays off, and after Reset it is between two pockets.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 2 | `moving` | on | 2 | none |  |
| 200 | `index_input` off, `position_inputs` 0 |  | `moving` | on | 2 | none |  |
| 500 | bus lost |  | `fault` | off | 2 | none | `io_invalid` |
| 1000 | bus back |  | `fault` | off | 2 | none | `io_invalid` |
| 1500 |  | `geneva.reset` | `unknown` | off | none | none |  |
| 2000 |  |  | `unknown` | off | none | none |  |

### `bus_lost_at_rest`

The bus is lost at rest and comes back: no fault, and the pocket is known again after the filter.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 500 | bus lost |  | `unknown` | off | none | none |  |
| 1000 | bus back |  | `unknown` | off | none | none |  |
| 1050 |  |  | `at_position` | off | none | 1 |  |
| 1500 |  |  | `at_position` | off | none | 1 |  |

### `all_off`

All off in a move switches the motor and the direction off at once, and leaves it between two pockets.

With `reverse`, with `reverse_wait_ms = 300`, with `shortest`.

| t (ms) | Input | Command | State | `run` out | `reverse` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | off | none | none |  |
| 50 |  |  | `at_position` | off | off | none | 1 |  |
| 1000 |  | `geneva.go` 6 | `moving` | off | on | 6 | none |  |
| 1300 |  |  | `moving` | on | on | 6 | none |  |
| 1400 | `index_input` off |  | `moving` | on | on | 6 | none |  |
| 1600 | `position_inputs` 0 |  | `moving` | on | on | 6 | none |  |
| 1800 |  | `all_off` | `unknown` | off | off | none | none |  |
| 2500 |  |  | `unknown` | off | off | none | none |  |

### `refused`

What is refused changes nothing: a pocket it does not have, a second Go in a move, Reset with no fault, and Stop in one.

| t (ms) | Input | Command | State | `run` out | `setpoint` read | `pocket` read | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `index_input` on, `position_inputs` 1 |  | `unknown` | off | none | none |  |
| 50 |  |  | `at_position` | off | none | 1 |  |
| 100 |  | `geneva.go` 7, refused: "not one of its pockets" | `at_position` | off | none | 1 |  |
| 200 |  | `geneva.go` 2.5, refused: "not one of its pockets" | `at_position` | off | none | 1 |  |
| 300 |  | `geneva.reset`, refused: "not in fault" | `at_position` | off | none | 1 |  |
| 400 |  | `geneva.stop` | `at_position` | off | none | 1 |  |
| 500 |  | `geneva.go` 2 | `moving` | on | 2 | none |  |
| 600 |  | `geneva.go` 5, refused: "moving: wait for it, or stop it first" | `moving` | on | 2 | none |  |
| 1000 |  |  | `fault` | off | 2 | none | `move_timeout` |
| 1500 |  | `geneva.stop`, refused: "in fault: reset it first" | `fault` | off | 2 | none | `move_timeout` |
| 2000 |  |  | `fault` | off | 2 | none | `move_timeout` |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| GENEVA-A1 | One turn of the drive is one pocket, and the mechanism holds the pocket while the index is on. An indexer that is not held, or whose index is on the turntable itself, may stand anywhere while the index is on. | [D205](../decisions.md) | **not checked.** The index is all that says that it is at rest. Where the pocket is under the beam is not measured. |
| GENEVA-A2 | The motor stops while the index is still on. Nothing is added for coasting: one that coasts further is `overran`, and lies between two pockets. | [D205](../decisions.md) | scenario [`motor_runs_on`](#motor_runs_on), test [`a_motor_that_runs_on_overran`](../../crates/vc-device/src/geneva.rs) |
| GENEVA-A3 | The relay of the motor opens when the output goes off. Nothing in VacuumCore can stop a motor whose relay is welded. Until the index goes off the indexer counts as `at_position`, and an interlock that requires that, or that pocket, is met; then it is `overran`, while the motor turns on. | [D205](../decisions.md), [D209](../decisions.md) | scenario [`motor_runs_on`](#motor_runs_on), test [`a_motor_that_does_not_stop_overran`](../../crates/vc-rt/tests/geneva.rs) |
| GENEVA-A4 | The index is on for at least two cycles as it is passed, 20 ms at the usual 10 ms, and off for longer than `input_filter_ms` between two pockets. One that is missed leaves the count behind, and the next index is `wrong_position`, or `move_timeout` if none comes in time. | [D205](../decisions.md) | scenario [`missed_index`](#missed_index) |
| GENEVA-A11 | The motor may be switched on again at any time, and turned the other way once it has been off for `reverse_wait_ms`. One that needs longer may start backwards, or not at all. | [D205](../decisions.md) | **not checked.** It is a number in the device file, with nothing to compare it with. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| GENEVA-A5 | The pocket sensors read the pocket's code from before the index comes on until after it goes off. The code is read in the first cycle of the index, and one that comes later is a fault, though the pocket is right. | [D205](../decisions.md) | scenario [`late_code`](#late_code) |
| GENEVA-A6 | `codes` has each pocket under its own number. A table whose pockets are all one further on is taken, every move ends as counted, and each pocket is called by its neighbour's number: the wrong material is under the beam. | [D205](../decisions.md) | **not checked.** The count and the codes agree with each other. Only a look at the crucible shows which pocket is which. |
| GENEVA-A7 | `forward_counts` is how the numbers go as the motor turns forward. With the wrong one a move stops at its first index with `wrong_position`, and no pocket is taken for another. | [D209](../decisions.md) | scenario [`wrong_direction`](#wrong_direction), test [`a_crucible_whose_numbers_go_down_forward`](../../crates/vc-rt/tests/geneva.rs) |
| GENEVA-A12 | The output's terminal switches off by itself when process data stops, so a crash of the program stops the motor. | [D24](../decisions.md), bench: docs/target-setup.md, Fault and shutdown checks (step 1.8) and Fault checks with the analog and relay outputs (Goal 2 step 2.7) | **not checked.** It is the terminal's own watchdog, which the device file does not look at. The bench showed it for an EL2008 and an EL2624. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| GENEVA-A8 | Turning does no harm by itself. What must be off while it turns, such as an electron beam, is off before Go and stays off until `at_position`. | [D209](../decisions.md) | **not checked.** The device knows nothing of what is over the pocket. An interlock on `geneva.go`, and one on the beam that requires `at_position` or a `position`, say it. |
| GENEVA-A9 | Stopping between two pockets is right on All off, on Stop, on a lost interlock with `on_lost`, on a lost bus, and when the program ends. The pocket is not known then, and the next Go runs forward to the next index to find it, also with `shortest`. | [D24](../decisions.md), [D205](../decisions.md), [D209](../decisions.md) | scenario [`all_off`](#all_off), scenario [`stopped_between_pockets`](#stopped_between_pockets), scenario [`bus_lost`](#bus_lost), test [`stop_all_off_a_lost_bus_and_the_end_stop_the_motor`](../../crates/vc-rt/tests/geneva.rs) |
| GENEVA-A10 | What the inputs show at rest is where it is. After the program starts, after Reset, and after the bus was lost, the pocket is read and not remembered: one that was turned meanwhile is in its new pocket, and that is no fault. | [D205](../decisions.md), [D209](../decisions.md) | scenario [`bus_lost_at_rest`](#bus_lost_at_rest), test [`at_the_start_it_is_what_the_inputs_show`](../../crates/vc-device/src/geneva.rs) |

## What it does not do

- It does not know what is in a pocket, how much is left of it, or that a pocket is under the beam. It knows a number.
- It does not sweep or rock a pocket, or stop anywhere but at an index.
- It does not set a speed, and it does not drive a stepper, a servo, or an indexer that is told its pocket over select lines.
- It does not go on by itself with a move that Stop, All off, an interlock, or a lost bus ended.
- It does not turn back from between two pockets: it goes forward to the next index first.
- It does not invert an input. A sensor that is off in a pocket cannot be the index as it is.
- It does not see that a motor turns with the output off, but by the index and the pocket sensors.

## For the tool builder

- Turn it by hand or from the Maintenance tab, and write down what the pocket sensors read at each pocket and which way the numbers go. Fill in `codes` and `forward_counts` from that, then look at the crucible and check that pocket 1 is pocket 1.
- Time a turn. Set `step_timeout_ms` with room over it, and `leave_ms` a little over the time for which the index stays on once the motor starts.
- Interlock `geneva.go` on whatever must be off while it turns, with `on_lost = "geneva.stop"` if the move is to stop when that comes back on.
- Interlock what works on a pocket, such as a beam, on `at_position`, or on one pocket with `position = 3`. A `state` is any pocket; a `position` is that one.
- In a behavior give `geneva.go` an `until` of `at_position`, with a time-out longer than the longest way round. An abort then leaves the move to end in its pocket, unless `on_abort` sends `geneva.stop`.
- At the bench, send it to every pocket and compare; pull the index wire in a move to see `move_timeout`, and a pocket sensor's to see `wrong_position` or `no_position`; and pull the bus cable in a move to see the motor stop.

## Where it was decided

- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D205](../decisions.md): The Geneva indexer (Goal 21)
- [D209](../decisions.md): How the Geneva indexer behaves (Goal 21)
