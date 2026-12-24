<!-- Built by `cargo xtask device-docs` from the code, docs/devices/turbo_pump.toml, and docs/devices/turbo_pump.scenarios.toml. Do not edit it: change those and build again. -->

# Turbo pump

|  |  |
| --- | --- |
| In a device file | `type = "turbo_pump"` |
| State machine | [crates/vc-device/src/turbo.rs](../../crates/vc-device/src/turbo.rs) |
| VacuumCore | 0.16.0 |
| [Assumptions](#assumptions) | approved 2026-12-23 |

## What it is

A turbo pump run by its own controller: one digital output starts and stops it, one digital input says that it is at speed, and a second, which may be left out, that it is accelerating. VacuumCore switches the output, waits for the pump to come to speed, and faults when it does not get there or does not stay. Nothing says that the pump has stopped: that is counted from a rundown time.

It stands for:

- A turbo pump with a controller that runs it for as long as a start contact is closed, and that has a 24 V output or a relay contact for at speed.
- The same with a second contact for accelerating.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `output` | output | digital | yes | The digital output that runs the pump: on for as long as it is to run, off to stop it. It is a level, not a pulse. |
| `at_speed_input` | input | digital | yes | The input that is on when the pump is at speed. It alone ends the acceleration. No key inverts it. |
| `accelerating_input` | input | digital | no | The input that is on while the pump accelerates. It is shown, and it is a fault when it is on together with the at-speed input; it need never come on. No key inverts it. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `accel_timeout_ms` | milliseconds | yes |  | How long the pump may take to come to speed, counted from Start. A Start in the rundown counts the whole time again; a second Start while it accelerates does not. At least two cycles. |
| `rundown_ms` | milliseconds | yes |  | How long after Stop, All off, Reset, or a program start the pump counts as stopped, with nothing to see that it is. It is the same from any speed, and a second Stop or All off does not start it again. At least two cycles. |
| `on_fault` | `"off"`, `"hold"` | no | `"off"` | What a fault does to the output: `off` stops the pump, `hold` leaves the output as it was before that cycle, so a pump that was running goes on, and one that was off stays off. A lost bus switches it off either way, and so does Reset. |
| `input_filter_ms` | milliseconds | no | 50 | How long the at-speed input may be off at speed, or both inputs be on, before it is a fault; a fault comes when the time is reached. It does not delay an invalid input. Any value is taken, also 0 and one longer than the other times. |

From [tools/bench/turbo/devices.toml](../../tools/bench/turbo/devices.toml):

```toml
[[device]]
name = "tmp1"
type = "turbo_pump"
output = "do.ch4"
at_speed_input = "di.ch6"
accelerating_input = "di.ch7"
accel_timeout_ms = 5000
rundown_ms = 2000
on_fault = "off"
```

## States

An interlock's condition or a behavior can require a settled state, and no other.

| State | Settled | Meaning |
| --- | --- | --- |
| `stopped` | yes | The output is off, and `rundown_ms` is over since the pump was last switched off by Stop, All off, or Reset, or since the program started. The at-speed input is shown and not judged. |
| `accelerating` | no | The output is on and the pump has not come to speed. It leaves when `at_speed_input` comes on with `accelerating_input` off, on Stop, on All off, or on a fault. |
| `at_speed` | yes | The output is on and the at-speed input came on. It leaves on Stop, All off, or a fault. The input may be off for up to `input_filter_ms` while this state still holds, also for an interlock that requires it. |
| `decelerating` | no | The output is off and `rundown_ms` is not over. A program start begins here, as the pump may still turn from the last run. It ends on time whatever the inputs say. Start is taken here, and the pump accelerates again. |
| `fault` | no | The pump did not come to speed, did not stay there, or its inputs cannot be believed. The output is as `on_fault` says. Only Reset is taken; All off, or an interlock with `on_lost` that is lost, switches the output off and leaves the fault. |

```mermaid
stateDiagram-v2
    [*] --> decelerating
    stopped --> accelerating : turbo.start
    stopped --> at_speed : turbo.start
    stopped --> fault : time, input_conflict
    stopped --> fault : turbo.start, io_invalid
    stopped --> fault : bus back, input_conflict
    accelerating --> at_speed : accelerating_input off, at_speed_input on
    accelerating --> at_speed : at_speed_input on
    accelerating --> at_speed : accelerating_input off
    accelerating --> decelerating : turbo.stop
    accelerating --> fault : time, accel_timeout
    at_speed --> decelerating : turbo.stop
    at_speed --> decelerating : all_off
    at_speed --> fault : time, speed_lost
    at_speed --> fault : time, input_conflict
    at_speed --> fault : inputs invalid, io_invalid
    at_speed --> fault : bus lost, io_invalid
    decelerating --> stopped : time
    decelerating --> accelerating : turbo.start
    decelerating --> at_speed : turbo.start
    decelerating --> fault : time, input_conflict
    fault --> decelerating : turbo.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `stopped` | `accelerating` | turbo.start | `start_and_stop`, `invalid_input`, `bus_lost` |
| `stopped` | `at_speed` | turbo.start | `at_speed_stuck_on`, `at_speed_stuck_on_unseen` |
| `stopped` | `fault` | time, input_conflict | `input_conflict` |
| `stopped` | `fault` | turbo.start, io_invalid | `started_with_an_invalid_input` |
| `stopped` | `fault` | bus back, input_conflict | `conflict_across_a_lost_bus` |
| `accelerating` | `at_speed` | accelerating_input off, at_speed_input on | `start_and_stop`, `start_during_rundown` |
| `accelerating` | `at_speed` | at_speed_input on | `no_accelerating_input`, `start_while_still_at_speed`, `short_drop`, and 10 more |
| `accelerating` | `at_speed` | accelerating_input off | `inputs_overlap` |
| `accelerating` | `decelerating` | turbo.stop | `stop_while_accelerating` |
| `accelerating` | `fault` | time, accel_timeout | `accel_timeout` |
| `at_speed` | `decelerating` | turbo.stop | `start_and_stop`, `start_during_rundown`, `start_while_still_at_speed`, and 2 more |
| `at_speed` | `decelerating` | all_off | `all_off` |
| `at_speed` | `fault` | time, speed_lost | `speed_lost`, `inputs_swapped`, `held_fault_then_bus_lost`, and 3 more |
| `at_speed` | `fault` | time, input_conflict | `at_speed_stuck_on` |
| `at_speed` | `fault` | inputs invalid, io_invalid | `invalid_input` |
| `at_speed` | `fault` | bus lost, io_invalid | `bus_lost` |
| `decelerating` | `stopped` | time | `start_and_stop`, `stop_while_accelerating`, `accel_timeout`, and 12 more |
| `decelerating` | `accelerating` | turbo.start | `no_accelerating_input`, `stop_while_accelerating`, `start_during_rundown`, and 13 more |
| `decelerating` | `at_speed` | turbo.start | `start_while_still_at_speed` |
| `decelerating` | `fault` | time, input_conflict | `input_conflict` |
| `fault` | `decelerating` | turbo.reset | `accel_timeout`, `input_conflict`, `invalid_input`, and 3 more |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `turbo.start` | Start |  | Service | Switches the output on, also in the rundown. If the at-speed input is on already, the pump counts as at speed in the same cycle. While it is running, Start is taken and changes nothing. |
| `turbo.stop` | Stop |  | Service | Switches the output off and starts the rundown. While the pump is stopped or in its rundown it is taken and changes nothing. It is refused in a fault, also when `hold` left the output on. |
| `turbo.reset` | Reset |  | Service | Clears a fault, switches the output off, and counts the whole rundown from now, also when the output went off long before. It needs no valid input. |

### What each state refuses

| State | `turbo.start` | `turbo.stop` | `turbo.reset` |
| --- | --- | --- | --- |
| `stopped` | accepted | accepted | refused: "not in fault" |
| `accelerating` | accepted | accepted | refused: "not in fault" |
| `at_speed` | accepted | accepted | refused: "not in fault" |
| `decelerating` | accepted | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `accel_timeout` | The pump did not come to speed within `accel_timeout_ms`: too much gas, a failed foreline, a controller that is off or in an error of its own, or a broken at-speed wire. |
| `speed_lost` | The at-speed input was off for `input_filter_ms` while the pump was at speed: a rush of gas, a controller that switched the pump off by itself, or a contact or wire that failed. |
| `input_conflict` | Both inputs were on for `input_filter_ms`, running or not: a contact that is stuck, or a short in the wiring. Time in between without valid inputs or without the bus counts towards it. Only a pump with an `accelerating_input` has it. |
| `io_invalid` | A terminal flagged one of its inputs as invalid while the pump was running or was told to start, or the bus was lost while it was running. It faults at once, with no filter. The EL1008, the one digital input terminal in the catalogue, flags nothing: with it this is always a lost bus. |

What each leaves on the outputs, from the scenario named, run with each `on_fault`:

| Fault | On | `on_fault = "off"` | `on_fault = "hold"` | Scenario |
| --- | --- | --- | --- | --- |
| `accel_timeout` | time | `output` off, was on | `output` on, was on | `accel_timeout` |
| `speed_lost` | time | `output` off, was on | `output` on, was on | `speed_lost` |
| `input_conflict` | time | `output` off, was on | `output` on, was on | `at_speed_stuck_on` |
| `input_conflict` | bus back | `output` off, was off | `output` off, was off | `conflict_across_a_lost_bus` |
| `io_invalid` | inputs invalid | `output` off, was on | `output` on, was on | `invalid_input` |
| `io_invalid` | turbo.start | `output` off, was off | `output` off, was off | `started_with_an_invalid_input` |
| `io_invalid` | bus lost | `output` off, was on | `output` off, was on | `bus_lost` |

## Readings

None.

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `turbo.start` | yes |
| `turbo.stop` | no |
| `turbo.reset` | no |

What an interlock of another device can require of this one: the states `stopped`, `at_speed`.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `turbo.stop` | `turbo.start` | `stopped`, `decelerating` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `stopped`, `at_speed`.
- No recipe parameter or system setting can be bound to it.
- A `command` node fails when the device is in `fault`.
- Retry sends `turbo.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `start_and_stop`

The pump is started, comes to speed in time, and is stopped; it counts as stopped after the rundown.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `decelerating` | off |  |
| 3000 |  |  | `stopped` | off |  |
| 4000 |  | `turbo.start` | `accelerating` | on |  |
| 4100 | `accelerating_input` on |  | `accelerating` | on |  |
| 6000 | `accelerating_input` off, `at_speed_input` on |  | `at_speed` | on |  |
| 8000 |  | `turbo.stop` | `decelerating` | off |  |
| 8500 | `at_speed_input` off |  | `decelerating` | off |  |
| 11000 |  |  | `stopped` | off |  |
| 11500 |  |  | `stopped` | off |  |

### `no_accelerating_input`

A pump with no accelerating input works the same: only at speed ends the acceleration.

Without `accelerating_input`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `decelerating` | off |  |
| 100 |  | `turbo.start` | `accelerating` | on |  |
| 2000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2500 |  |  | `at_speed` | on |  |

### `stop_while_accelerating`

Stop soon after Start still takes the whole rundown.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `decelerating` | off |  |
| 100 |  | `turbo.start` | `accelerating` | on |  |
| 200 | `accelerating_input` on |  | `accelerating` | on |  |
| 500 |  | `turbo.stop` | `decelerating` | off |  |
| 600 | `accelerating_input` off |  | `decelerating` | off |  |
| 3500 |  |  | `stopped` | off |  |
| 4000 |  |  | `stopped` | off |  |

### `start_during_rundown`

Start during the rundown accelerates again, with a full time-out.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `accelerating_input` on | `turbo.start` | `accelerating` | on |  |
| 1000 | `accelerating_input` off, `at_speed_input` on |  | `at_speed` | on |  |
| 2000 |  | `turbo.stop` | `decelerating` | off |  |
| 2500 | `at_speed_input` off |  | `decelerating` | off |  |
| 4000 |  | `turbo.start` | `accelerating` | on |  |
| 4100 | `accelerating_input` on |  | `accelerating` | on |  |
| 8900 | `accelerating_input` off, `at_speed_input` on |  | `at_speed` | on |  |
| 9000 |  |  | `at_speed` | on |  |

### `start_while_still_at_speed`

Start soon after Stop, with the at-speed input still on: the pump counts as at speed in the same cycle.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 |  | `turbo.stop` | `decelerating` | off |  |
| 2200 |  | `turbo.start` | `at_speed` | on |  |
| 2500 |  |  | `at_speed` | on |  |

### `accel_timeout`

The pump never comes to speed; a second Start does not start the time-out again, and Reset runs down before it is stopped.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 100 | `accelerating_input` on |  | `accelerating` | on |  |
| 3000 |  | `turbo.start` | `accelerating` | on |  |
| 5000 |  |  | `fault` | off | `accel_timeout` |
| 6000 |  | `turbo.reset` | `decelerating` | off |  |
| 6100 | `accelerating_input` off |  | `decelerating` | off |  |
| 9000 |  |  | `stopped` | off |  |
| 9500 |  |  | `stopped` | off |  |

### `short_drop`

At speed drops out for less than the filter, twice, and nothing happens.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 | `at_speed_input` off |  | `at_speed` | on |  |
| 2090 | `at_speed_input` on |  | `at_speed` | on |  |
| 2100 | `at_speed_input` off |  | `at_speed` | on |  |
| 2190 | `at_speed_input` on |  | `at_speed` | on |  |
| 3000 |  |  | `at_speed` | on |  |

### `speed_lost`

At speed goes off for as long as the filter: the pump is switched off, and its input coming back changes nothing.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 | `at_speed_input` off |  | `at_speed` | on |  |
| 2100 |  |  | `fault` | off | `speed_lost` |
| 3000 | `at_speed_input` on |  | `fault` | off | `speed_lost` |
| 3500 |  |  | `fault` | off | `speed_lost` |

### `inputs_overlap`

The two inputs overlap for less than the filter when the pump comes to speed: it counts as at speed when the accelerating input goes off.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 100 | `accelerating_input` on |  | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `accelerating` | on |  |
| 1080 | `accelerating_input` off |  | `at_speed` | on |  |
| 1500 |  |  | `at_speed` | on |  |

### `at_speed_stuck_on`

The at-speed input is stuck on: nothing shows it at rest, the pump counts as at speed in the cycle it is started, and the accelerating input shows it.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `at_speed_input` on |  | `decelerating` | off |  |
| 3000 |  |  | `stopped` | off |  |
| 4000 |  | `turbo.start` | `at_speed` | on |  |
| 4100 | `accelerating_input` on |  | `at_speed` | on |  |
| 4200 |  |  | `fault` | off | `input_conflict` |
| 4500 |  |  | `fault` | off | `input_conflict` |

### `at_speed_stuck_on_unseen`

The same with no accelerating input: the pump counts as at speed as long as it is on, and as stopped after the rundown.

Without `accelerating_input`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `at_speed_input` on |  | `decelerating` | off |  |
| 3000 |  |  | `stopped` | off |  |
| 4000 |  | `turbo.start` | `at_speed` | on |  |
| 7000 |  | `turbo.stop` | `decelerating` | off |  |
| 10000 |  |  | `stopped` | off |  |
| 10500 |  |  | `stopped` | off |  |

### `input_conflict`

Both inputs are on while the pump is stopped; a Reset with both still on faults again after a whole filter.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `decelerating` | off |  |
| 3000 |  |  | `stopped` | off |  |
| 4000 | `accelerating_input` on, `at_speed_input` on |  | `stopped` | off |  |
| 4100 |  |  | `fault` | off | `input_conflict` |
| 5000 |  | `turbo.reset` | `decelerating` | off |  |
| 5100 |  |  | `fault` | off | `input_conflict` |
| 5500 |  |  | `fault` | off | `input_conflict` |

### `inputs_swapped`

The two inputs are swapped: the pump counts as at speed while it accelerates, and faults when it is at speed.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 100 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 | `accelerating_input` on, `at_speed_input` off |  | `at_speed` | on |  |
| 2100 |  |  | `fault` | off | `speed_lost` |
| 2500 |  |  | `fault` | off | `speed_lost` |

### `invalid_input`

An invalid input is nothing at rest or in the rundown, and a fault at once while the pump runs.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | inputs invalid |  | `decelerating` | off |  |
| 3000 |  |  | `stopped` | off |  |
| 3500 | inputs valid |  | `stopped` | off |  |
| 4000 |  | `turbo.start` | `accelerating` | on |  |
| 5000 | `at_speed_input` on |  | `at_speed` | on |  |
| 6000 | inputs invalid |  | `fault` | off | `io_invalid` |
| 6500 |  | `turbo.reset` | `decelerating` | off |  |
| 9500 |  |  | `stopped` | off |  |
| 10000 |  |  | `stopped` | off |  |

### `started_with_an_invalid_input`

With `on_fault = "hold"` a Start while an input is invalid faults in the same cycle too, and the output is never switched on.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `decelerating` | off |  |
| 3000 |  |  | `stopped` | off |  |
| 3500 | inputs invalid |  | `stopped` | off |  |
| 4000 |  | `turbo.start` | `fault` | off | `io_invalid` |
| 5000 | inputs valid |  | `fault` | off | `io_invalid` |
| 5500 |  |  | `fault` | off | `io_invalid` |

### `bus_lost`

The bus is lost with the pump at speed and comes back; the pump stays off until Reset and a new Start.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 | bus lost |  | `fault` | off | `io_invalid` |
| 2500 | bus back |  | `fault` | off | `io_invalid` |
| 3000 | `at_speed_input` off |  | `fault` | off | `io_invalid` |
| 3500 |  | `turbo.reset` | `decelerating` | off |  |
| 6500 |  |  | `stopped` | off |  |
| 7000 |  | `turbo.start` | `accelerating` | on |  |
| 7100 |  |  | `accelerating` | on |  |

### `bus_lost_while_not_running`

The bus is lost during the rundown and again at rest: neither is a fault, and the rundown ends on time.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 |  | `turbo.stop` | `decelerating` | off |  |
| 2500 | bus lost |  | `decelerating` | off |  |
| 5000 |  |  | `stopped` | off |  |
| 6000 | `at_speed_input` off, bus back |  | `stopped` | off |  |
| 7000 | bus lost |  | `stopped` | off |  |
| 7500 | bus back |  | `stopped` | off |  |
| 8000 |  |  | `stopped` | off |  |

### `conflict_across_a_lost_bus`

Both inputs are on for less than the filter when the bus is lost, and still on when it is back: the time without the bus counts, and it is a fault at once.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `decelerating` | off |  |
| 3000 |  |  | `stopped` | off |  |
| 4000 | `accelerating_input` on, `at_speed_input` on |  | `stopped` | off |  |
| 4050 | bus lost |  | `stopped` | off |  |
| 6000 | bus back |  | `fault` | off | `input_conflict` |
| 6500 |  |  | `fault` | off | `input_conflict` |

### `held_fault_then_bus_lost`

With `on_fault = "hold"` a fault leaves the pump running; losing the bus switches it off, and it stays off when the bus is back.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 | `at_speed_input` off |  | `at_speed` | on |  |
| 2100 |  |  | `fault` | on | `speed_lost` |
| 4000 | bus lost |  | `fault` | off | `speed_lost` |
| 5000 | bus back |  | `fault` | off | `speed_lost` |
| 5500 |  |  | `fault` | off | `speed_lost` |

### `all_off`

All off with the pump at speed; a second All off does not start the rundown again.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 |  | `all_off` | `decelerating` | off |  |
| 2500 | `at_speed_input` off |  | `decelerating` | off |  |
| 4000 |  | `all_off` | `decelerating` | off |  |
| 5000 |  |  | `stopped` | off |  |
| 5500 |  |  | `stopped` | off |  |

### `all_off_in_a_held_fault`

All off in a held fault switches the pump off; the fault stays, and the rundown is counted only from Reset.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 | `at_speed_input` off |  | `at_speed` | on |  |
| 2100 |  |  | `fault` | on | `speed_lost` |
| 3000 |  | `all_off` | `fault` | off | `speed_lost` |
| 7000 |  | `turbo.reset` | `decelerating` | off |  |
| 10000 |  |  | `stopped` | off |  |
| 10500 |  |  | `stopped` | off |  |

### `reset_of_a_held_fault`

With `on_fault = "hold"` Stop is refused in the fault and the pump runs on, also when it is at speed again; Reset switches it off.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 2000 | `at_speed_input` off |  | `at_speed` | on |  |
| 2100 |  |  | `fault` | on | `speed_lost` |
| 2500 | `at_speed_input` on |  | `fault` | on | `speed_lost` |
| 3000 |  | `turbo.stop`, refused: "in fault: reset it first" | `fault` | on | `speed_lost` |
| 4000 |  | `turbo.reset` | `decelerating` | off |  |
| 7000 |  |  | `stopped` | off |  |
| 7500 |  |  | `stopped` | off |  |

### `starts_while_spinning`

The program starts with the pump still turning from the last run: it counts as stopped only after a whole rundown.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `at_speed_input` on |  | `decelerating` | off |  |
| 1000 | `at_speed_input` off |  | `decelerating` | off |  |
| 3000 |  |  | `stopped` | off |  |
| 3500 |  |  | `stopped` | off |  |

### `refused`

What is refused changes nothing, and neither does a Start or Stop that asks for what is so already.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `turbo.reset`, refused: "not in fault" | `decelerating` | off |  |
| 100 |  | `turbo.stop` | `decelerating` | off |  |
| 200 |  | `turbo.start` | `accelerating` | on |  |
| 1000 | `at_speed_input` on |  | `at_speed` | on |  |
| 1500 |  | `turbo.start` | `at_speed` | on |  |
| 2000 | `at_speed_input` off |  | `at_speed` | on |  |
| 2100 |  |  | `fault` | off | `speed_lost` |
| 2500 |  | `turbo.start`, refused: "in fault: reset it first" | `fault` | off | `speed_lost` |
| 3000 |  |  | `fault` | off | `speed_lost` |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| TURBO-A1 | The pump has a controller of its own, which runs it for as long as the output is on and stops it when the output is off. One that is started by a pulse, or that can be run from its own panel as well, may go on turning while the device counts it as stopped. | [goal-04](../goals/goal-04-operator-application.md) | **not checked.** Nothing reads that the pump turns once the output is off. The at-speed input is not judged in the rundown or at rest. |
| TURBO-A2 | The pump has come to rest when `rundown_ms` is over, from any speed. One that takes longer counts as `stopped` while it still turns, and an interlock or a behavior that waits for that state goes on. | [D46](../decisions.md), [goal-04](../goals/goal-04-operator-application.md) | **not checked.** There is no input for a stopped pump. The rundown is a number in the device file, with nothing to compare it with. |
| TURBO-A7 | The pump is at speed when its controller says so. The contact may come on below full speed, and it does not say that the pump moves any gas. | [goal-04](../goals/goal-04-operator-application.md) | **not checked.** The speed is not read, only the contact. Whether the pump does its work shows only in a pressure. |
| TURBO-A9 | The pump may be started again at any speed, also in the middle of its rundown, and as often as it is told to. | [D46](../decisions.md) | **not checked.** The device takes Start in every state but `fault`, and has no input that says the pump must first come to rest or cool. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| TURBO-A4 | An at-speed input that is on means that the pump is at speed now. It need not have gone off first: with one that is stuck on, or still on soon after Stop, the pump counts as at speed in the cycle it is started, and an interlock that requires that state is met. | [D46](../decisions.md), [goal-04](../goals/goal-04-operator-application.md) | **not checked.** Only an `accelerating_input` that comes on with it shows a stuck one, as `input_conflict`, and only when the pump next runs. Without that input nothing does. |
| TURBO-A5 | Each input is wired to its own key. The device file takes them swapped; the pump then counts as at speed while it accelerates, and faults with `speed_lost` when it comes to speed. | [goal-04](../goals/goal-04-operator-application.md) | scenario [`inputs_swapped`](#inputs_swapped) |
| TURBO-A6 | An at-speed input that is off means that the pump is not at speed. A broken wire or a contact without its supply reads the same: a good pump then faults with `speed_lost` or `accel_timeout`, and with `on_fault = "off"` it is stopped. | [goal-04](../goals/goal-04-operator-application.md), [D46](../decisions.md) | **not checked.** A digital input is on or off, and the one digital input terminal in the catalogue reports no broken wire. |
| TURBO-A8 | `input_filter_ms` is longer than the bounce of the contacts and the time in which both may be on as the pump comes to speed, and shorter than any loss of speed that matters. A long one hides both `speed_lost` and `input_conflict`, and the pump stays `at_speed` meanwhile. | [D46](../decisions.md), [goal-04](../goals/goal-04-operator-application.md) | **not checked.** It is not compared with anything: a device file with 0 or with 60000 is taken. |
| TURBO-A12 | The output's terminal switches off by itself when process data stops, so a crash of the program stops the pump. | [D24](../decisions.md), bench: docs/target-setup.md, Fault and shutdown checks (step 1.8) and Fault checks with the analog and relay outputs (Goal 2 step 2.7) | **not checked.** It is the terminal's own watchdog, which the device file does not look at. The bench showed it for an EL2008 and an EL2624. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| TURBO-A3 | After a program start the pump may still turn from the last run, so it is `decelerating` for a whole `rundown_ms`, whatever its inputs say. One that was at rest all along is not `stopped` before that either, and what waits for `stopped` waits with it. Start is taken meanwhile. | [D174](../decisions.md), [D46](../decisions.md) | scenario [`starts_while_spinning`](#starts_while_spinning), test [`begins_with_a_whole_rundown_and_the_output_off`](../../crates/vc-device/src/turbo.rs), test [`after_a_program_start_stopped_is_not_met_before_the_rundown`](../../crates/vc-rt/tests/turbo.rs) |
| TURBO-A10 | Switching the pump off is right on All off and whenever the bus is lost, also for a tool that chose `hold` and a pump held in a fault. No interlock stops it, and the pump stays off until it is started again, after a fault only once it is Reset. | [D24](../decisions.md), [D46](../decisions.md), [D66](../decisions.md), [D68](../decisions.md) | scenario [`all_off`](#all_off), scenario [`all_off_in_a_held_fault`](#all_off_in_a_held_fault), scenario [`bus_lost`](#bus_lost), scenario [`held_fault_then_bus_lost`](#held_fault_then_bus_lost), test [`bus_loss_switches_off_even_when_holding`](../../crates/vc-device/src/turbo.rs), test [`the_bench_turbo_interlock_blocks_start_and_never_stop`](../../crates/vc-rt/tests/turbo.rs), test [`all_off_stops_it_and_bus_loss_faults_it_with_the_output_off`](../../crates/vc-rt/tests/turbo.rs) |
| TURBO-A11 | A pump that is not running needs no inputs. An invalid one is not a fault at rest or in the rundown, and the rundown ends on time without them. | [D46](../decisions.md) | scenario [`invalid_input`](#invalid_input), test [`invalid_inputs_fault_only_while_running`](../../crates/vc-device/src/turbo.rs) |

## What it does not do

- It does not read or set a speed, a current, or a temperature, and it has no digital interface to the pump's controller.
- It has no input for an error of the pump's controller, and does not clear one. Such an error shows as `speed_lost` or `accel_timeout`, and Reset clears the fault in VacuumCore only.
- It has no input that says the pump has stopped.
- It does not drive a controller that needs a pulse, or one contact to start and another to stop.
- It does not invert an input: a contact that opens at speed cannot be used as it is.
- It does not look at the foreline, the chamber, or the cooling. What must be true before the pump starts, or while it runs, is an interlock's to say.
- It does not switch a vent valve or a brake of the pump.
- It does not start the pump again after a fault, All off, or a lost bus.
- It has no readings: its state and the time it took to come to speed cannot be put in a log shape or on the run screen as a value. The tray shows that time.
- It does not count hours or starts, or warn of a pump that takes longer and longer to come to speed.

## For the tool builder

- Set the pump's controller to follow the start contact as a level, and not to be started from its own panel while VacuumCore runs the tool. The controller's own protection stays in charge of the pump.
- Wire `accelerating_input` if the controller has such a contact: it is what shows an at-speed contact that is stuck on.
- Take `rundown_ms` from the longest rundown seen on the tool, from full speed, with room: `stopped` rests on it alone. Take `accel_timeout_ms` from the slowest start, with room.
- Set `on_fault` from what a stop does to the pump and the process. With `hold` the output stays on in a fault, and Stop is refused: Reset or All off switches it off. So does an interlock that is lost, but only one with `on_lost`.
- Interlock `turbo.start` on the foreline pressure. An interlock without `on_lost` only blocks Start; with `on_lost = "turbo.stop"` it also stops a running pump when the foreline fails.
- At the bench, start and stop it and compare each input with the controller's display; time the rundown from full speed; pull the at-speed wire at speed to see `speed_lost`; and pull the bus cable with the pump running.

## Where it was decided

- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D46](../decisions.md): Turbo pump (Goal 4 step 4.9)
- [D66](../decisions.md): Which commands can be interlocked, and which states a condition can name (Goal 6)
- [D68](../decisions.md): All off and fault reactions are never interlocked (Goal 6)
- [D174](../decisions.md): A turbo pump begins with a rundown, and a command in the cycle of a fault switches nothing on
- [Goal 4 — Operator application](../goals/goal-04-operator-application.md)
