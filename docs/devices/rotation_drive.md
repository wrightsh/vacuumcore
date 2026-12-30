<!-- Built by `cargo xtask device-docs` from the code, docs/devices/rotation_drive.toml, and docs/devices/rotation_drive.scenarios.toml. Do not edit it: change those and build again. -->

# Rotation drive

|  |  |
| --- | --- |
| In a device file | `type = "rotation_drive"` |
| State machine | [crates/vc-device/src/drive.rs](../../crates/vc-device/src/drive.rs) |
| VacuumCore | 0.17.0 |
| [Assumptions](#assumptions) | approved 2026-12-27 |

## What it is

Something that turns at a speed and has a sensor that is on once a turn, such as the substrate dome of an evaporator. One analog output sets the speed, and zero is stopped. VacuumCore sees by the pulses of the sensor that it turns, measures its speed from them, and stops it with a fault when they do not come in time. It can park it: turn it slowly to its sensor and stop there.

It stands for:

- A dome drive with a speed input of 0 to 10 V, that stands still at 0 V, and a proximity switch that sees one target a turn.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `speed` | output | analog | yes | The analog output that sets the speed, in the unit it is scaled to in the bus file. The top of that scale is the highest speed, and the scale must reach zero, which is stopped. |
| `turn_input` | input | digital | yes | The input that comes on once a turn. Only its coming on counts, after it has been off for `input_filter_ms`; how long it stays on does not. No key inverts it. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `min_speed` | number | yes |  | The lowest speed at which the drive turns, in the output's unit. A lower one is refused, and so is zero: use Stop. |
| `start_timeout_ms` | milliseconds | yes |  | The longest from a standstill to the first pulse. A whole turn may pass before that, so it may not be shorter than `turn_timeout_ms`. |
| `turn_timeout_ms` | milliseconds | yes |  | The longest a turn may take at `min_speed`. At twice that speed it is half as long, and so on, but never under a second. The two turns after a new speed have all of it. |
| `stop_ms` | milliseconds | yes |  | How long after its speed goes to zero it counts as standing still, from any speed. Nothing measures it. |
| `park_speed` | number | no |  | The speed it parks at. With it the drive takes `drive.park`. The slower it is, the less it coasts past its sensor. |
| `input_filter_ms` | milliseconds | no | 50 | How long the sensor must be off before it can come on as a new pulse, so that a contact that bounces is one. At least two cycles. |

From [tools/bench/drive/devices.toml](../../tools/bench/drive/devices.toml):

```toml
[[device]]
name = "dome"
type = "rotation_drive"
speed = "ao.speed"
turn_input = "di.ch6"
min_speed = 7.5
start_timeout_ms = 20000
turn_timeout_ms = 12000
stop_ms = 3000
park_speed = 7.5
```

## States

An interlock's condition or a behavior can require a settled state, and no other.

| State | Settled | Meaning |
| --- | --- | --- |
| `stopped` | yes | The speed is zero, and `stop_ms` is over since it went there. The sensor is watched only for pulses that go on coming. Nothing else says that it stands still. |
| `starting` | no | A speed is set, and no pulse has come since. It leaves for `running` at the first pulse, on Park, on Stop, on All off, or on a fault. |
| `running` | yes | A speed is set and the pulses come in time. It says that it turns, not that it turns at the speed it was told: that is the reading `rpm`. |
| `stopping` | no | The speed is zero and `stop_ms` is not over. A program start begins here, as it may still turn from the last run. Start is taken here. It ends in `parked` when a pulse stopped it, and otherwise in `stopped`. |
| `parking` | no | It turns at `park_speed` to a pulse. From a standstill that is the first one; when it may have been turning, the first is passed while it slows down, and it is the second. |
| `parked` | yes | Its speed went to zero at a pulse, and `stop_ms` is over. It says where it was told to stop. It has coasted a little further, and the sensor may be on or off. |
| `fault` | no | It did not start, stopped turning, turns when it should not, or its input cannot be believed. The speed is zero. Only Reset is taken. |

```mermaid
stateDiagram-v2
    [*] --> stopping
    stopped --> starting : drive.start
    stopped --> parking : drive.park
    stopped --> fault : turn_input on, turns_when_stopped
    stopped --> fault : drive.start, io_invalid
    starting --> running : turn_input on
    starting --> stopping : all_off
    starting --> fault : time, start_timeout
    starting --> fault : inputs invalid, io_invalid
    starting --> fault : bus lost, io_invalid
    running --> stopping : drive.stop
    running --> parking : drive.park
    running --> fault : time, stalled
    stopping --> stopped : time
    stopping --> starting : drive.start
    stopping --> parked : time
    parking --> stopping : turn_input on
    parking --> stopping : drive.stop
    parking --> fault : time, stalled
    fault --> stopping : drive.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `stopped` | `starting` | drive.start | `start_and_stop`, `invalid_input`, `bus_lost`, and 1 more |
| `stopped` | `parking` | drive.park | `parks_from_rest`, `parks_on_its_sensor`, `stopped_while_parking`, and 1 more |
| `stopped` | `fault` | turn_input on, turns_when_stopped | `goes_on_turning` |
| `stopped` | `fault` | drive.start, io_invalid | `started_with_an_invalid_input` |
| `starting` | `running` | turn_input on | `start_and_stop`, `new_speed`, `stalls`, and 4 more |
| `starting` | `stopping` | all_off | `all_off` |
| `starting` | `fault` | time, start_timeout | `never_turns`, `refused` |
| `starting` | `fault` | inputs invalid, io_invalid | `invalid_input` |
| `starting` | `fault` | bus lost, io_invalid | `bus_lost` |
| `running` | `stopping` | drive.stop | `start_and_stop`, `goes_on_turning` |
| `running` | `parking` | drive.park | `parks_from_running`, `stalls_while_parking`, `contact_bounces` |
| `running` | `fault` | time, stalled | `stalls` |
| `stopping` | `stopped` | time | `start_and_stop`, `never_turns`, `parks_from_rest`, and 9 more |
| `stopping` | `starting` | drive.start | `new_speed`, `never_turns`, `stalls`, and 6 more |
| `stopping` | `parked` | time | `parks_from_rest`, `parks_from_running`, `parks_on_its_sensor`, and 1 more |
| `parking` | `stopping` | turn_input on | `parks_from_rest`, `parks_from_running`, `parks_on_its_sensor`, and 1 more |
| `parking` | `stopping` | drive.stop | `stopped_while_parking` |
| `parking` | `fault` | time, stalled | `stalls_while_parking` |
| `fault` | `stopping` | drive.reset | `never_turns`, `bus_lost` |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `drive.start` | Start | `min_speed` to the top of the scale of `speed` | Service | Turns it at the speed given, `min_speed` to the top of the output's scale; any other is refused. While it runs, a new speed is taken at once and it stays `running`. While it parks, it ends the parking. |
| `drive.stop` | Stop |  | Service | Sets the speed to zero, wherever it is. At rest, parked too, it is taken and changes nothing. It is refused in a fault, where the speed is zero. |
| `drive.park` | Park |  | Service | Turns it at `park_speed` to a pulse and stops there. When it is parked already, or on its way, nothing happens. A drive without a `park_speed` refuses it. |
| `drive.reset` | Reset |  | Service | Clears a fault and counts the whole of `stop_ms` from now, as nothing shows how it turns. Nothing moves. |

### What each state refuses

| State | `drive.start` | `drive.stop` | `drive.park` | `drive.reset` |
| --- | --- | --- | --- | --- |
| `stopped` | accepted | accepted | accepted | refused: "not in fault" |
| `starting` | accepted | accepted | accepted | refused: "not in fault" |
| `running` | accepted | accepted | accepted | refused: "not in fault" |
| `stopping` | accepted | accepted | accepted | refused: "not in fault" |
| `parking` | accepted | accepted | accepted | refused: "not in fault" |
| `parked` | accepted | accepted | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

A value of `drive.start` that is not a finite number is refused: "not a speed it turns at".

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `start_timeout` | No pulse came within `start_timeout_ms` of Start or Park: no power to the drive, its contactor open, a speed that is too low to turn it, or a sensor that does not see its target. |
| `stalled` | It was turning, and the next pulse did not come in the time that a turn may take: a drive that tripped, a dome that is caught, or a sensor that failed. |
| `turns_when_stopped` | At rest two pulses came, no further apart than `turn_timeout_ms`: a drive that does not follow its speed to zero, or a dome that someone turns by hand all the way round. |
| `io_invalid` | The input was invalid while it turned or when it was started, or the bus was lost while it turned. It faults at once, with no filter. The EL1008, the one digital input terminal in the catalogue, flags nothing: with it this is always a lost bus. |

What each leaves on the outputs, from the scenario named:

| Fault | On | Outputs | Scenario |
| --- | --- | --- | --- |
| `start_timeout` | time | `speed` 0, was 30 | `never_turns` |
| `stalled` | time | `speed` 0, was 30 | `stalls` |
| `turns_when_stopped` | turn_input on | `speed` 0, was 0 | `goes_on_turning` |
| `io_invalid` | inputs invalid | `speed` 0, was 30 | `invalid_input` |
| `io_invalid` | drive.start | `speed` 0, was 0 | `started_with_an_invalid_input` |
| `io_invalid` | bus lost | `speed` 0, was 30 | `bus_lost` |

## Readings

For the run screen, a log shape, and a result, as `system.device.reading`.

| Reading | Title | Unit | What it is | Meaning |
| --- | --- | --- | --- | --- |
| `setpoint` | Setpoint | the device's | setpoint | The speed it is told now, in the output's unit: 0 at rest and in a fault, and `park_speed` while it parks. |
| `rpm` | Measured speed | rpm | measurement | The speed measured from the last two pulses, in turns a minute whatever the output's unit is. As a pulse becomes late it falls. There is none before two pulses, once it is stopped, or after an invalid input. |

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `drive.start` | yes |
| `drive.stop` | no |
| `drive.park` | yes |
| `drive.reset` | no |

What an interlock of another device can require of this one: the states `stopped`, `running`, `parked`.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `drive.stop` | `drive.start`, `drive.park` | `stopped`, `stopping`, `parked` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `stopped`, `running`, `parked`.
- A recipe parameter or a system setting can be the value of `drive.start`: `min_speed` to the top of the scale of `speed`, in the device's unit.
- A `command` node fails when the device is in `fault`.
- Retry sends `drive.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `start_and_stop`

It is started, runs from the first pulse, and is stopped; it counts as stopped after `stop_ms`.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `stopping` | 0 |  |
| 1000 |  |  | `stopped` | 0 |  |
| 1500 |  | `drive.start` 30 | `starting` | 30 |  |
| 3000 | `turn_input` on |  | `running` | 30 |  |
| 3100 | `turn_input` off |  | `running` | 30 |  |
| 5000 | `turn_input` on |  | `running` | 30 |  |
| 5100 | `turn_input` off |  | `running` | 30 |  |
| 6000 |  | `drive.stop` | `stopping` | 0 |  |
| 7000 |  |  | `stopped` | 0 |  |
| 7500 |  |  | `stopped` | 0 |  |

### `new_speed`

A new speed while it runs: it stays `running`, and has the whole `turn_timeout_ms` for each of the next two turns.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `drive.start` 60 | `starting` | 60 |  |
| 1000 | `turn_input` on |  | `running` | 60 |  |
| 1100 | `turn_input` off |  | `running` | 60 |  |
| 2000 | `turn_input` on |  | `running` | 60 |  |
| 2100 | `turn_input` off |  | `running` | 60 |  |
| 2500 |  | `drive.start` 10 | `running` | 10 |  |
| 7000 | `turn_input` on |  | `running` | 10 |  |
| 7300 | `turn_input` off |  | `running` | 10 |  |
| 8000 |  |  | `running` | 10 |  |

### `never_turns`

It is started and no pulse comes: the speed goes to zero after `start_timeout_ms`, and Reset counts `stop_ms` again.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `drive.start` 30 | `starting` | 30 |  |
| 10000 |  |  | `fault` | 0 | `start_timeout` |
| 11000 |  | `drive.reset` | `stopping` | 0 |  |
| 12000 |  |  | `stopped` | 0 |  |
| 12500 |  |  | `stopped` | 0 |  |

### `stalls`

At 30 turns a minute, three times the lowest speed, the pulses stop: a fault after a third of `turn_timeout_ms`.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `drive.start` 30 | `starting` | 30 |  |
| 1000 | `turn_input` on |  | `running` | 30 |  |
| 1100 | `turn_input` off |  | `running` | 30 |  |
| 3000 | `turn_input` on |  | `running` | 30 |  |
| 3100 | `turn_input` off |  | `running` | 30 |  |
| 6000 |  |  | `fault` | 0 | `stalled` |
| 6500 |  |  | `fault` | 0 | `stalled` |

### `parks_from_rest`

Park from a standstill: it turns at `park_speed`, the speed goes to zero at the first pulse, and it is parked after `stop_ms`, also when it coasts off its sensor.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `stopping` | 0 |  |
| 1000 |  |  | `stopped` | 0 |  |
| 1500 |  | `drive.park` | `parking` | 10 |  |
| 4000 | `turn_input` on |  | `stopping` | 0 |  |
| 4300 | `turn_input` off |  | `stopping` | 0 |  |
| 5000 |  |  | `parked` | 0 |  |
| 5500 |  |  | `parked` | 0 |  |

### `parks_from_running`

Park while it runs: it slows down over the first pulse and stops at the second.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `drive.start` 60 | `starting` | 60 |  |
| 1000 | `turn_input` on |  | `running` | 60 |  |
| 1100 | `turn_input` off |  | `running` | 60 |  |
| 1500 |  | `drive.park` | `parking` | 10 |  |
| 2100 | `turn_input` on |  | `parking` | 10 |  |
| 2200 | `turn_input` off |  | `parking` | 10 |  |
| 7500 | `turn_input` on |  | `stopping` | 0 |  |
| 8500 |  |  | `parked` | 0 |  |
| 9000 |  |  | `parked` | 0 |  |

### `parks_on_its_sensor`

Park from a standstill with the sensor on: it goes round once, since only a sensor that comes on is a pulse.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `turn_input` on |  | `stopping` | 0 |  |
| 1000 |  |  | `stopped` | 0 |  |
| 1500 |  | `drive.park` | `parking` | 10 |  |
| 2000 | `turn_input` off |  | `parking` | 10 |  |
| 8000 | `turn_input` on |  | `stopping` | 0 |  |
| 9000 |  |  | `parked` | 0 |  |
| 9500 |  |  | `parked` | 0 |  |

### `stopped_while_parking`

Stop while it parks: it is `stopped`, not `parked`.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `stopping` | 0 |  |
| 1000 |  |  | `stopped` | 0 |  |
| 1500 |  | `drive.park` | `parking` | 10 |  |
| 2500 |  | `drive.stop` | `stopping` | 0 |  |
| 3500 |  |  | `stopped` | 0 |  |
| 4000 |  |  | `stopped` | 0 |  |

### `stalls_while_parking`

It stops turning on the way to its second pulse.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `drive.start` 60 | `starting` | 60 |  |
| 1000 | `turn_input` on |  | `running` | 60 |  |
| 1100 | `turn_input` off |  | `running` | 60 |  |
| 1500 |  | `drive.park` | `parking` | 10 |  |
| 10500 |  |  | `fault` | 0 | `stalled` |
| 11000 |  |  | `fault` | 0 | `stalled` |

### `goes_on_turning`

It turns on with its speed at zero: two pulses after `stop_ms`, no further apart than `turn_timeout_ms`, are a fault.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `drive.start` 30 | `starting` | 30 |  |
| 1000 | `turn_input` on |  | `running` | 30 |  |
| 1100 | `turn_input` off |  | `running` | 30 |  |
| 2000 |  | `drive.stop` | `stopping` | 0 |  |
| 3000 |  |  | `stopped` | 0 |  |
| 3500 | `turn_input` on |  | `stopped` | 0 |  |
| 3600 | `turn_input` off |  | `stopped` | 0 |  |
| 5500 | `turn_input` on |  | `fault` | 0 | `turns_when_stopped` |
| 6000 |  |  | `fault` | 0 | `turns_when_stopped` |

### `one_pulse_at_rest`

One pulse at rest, as from a hand on the dome, is nothing.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `stopping` | 0 |  |
| 1000 |  |  | `stopped` | 0 |  |
| 2000 | `turn_input` on |  | `stopped` | 0 |  |
| 3000 | `turn_input` off |  | `stopped` | 0 |  |
| 13000 |  |  | `stopped` | 0 |  |

### `contact_bounces`

The sensor drops out for less than `input_filter_ms` as it is passed: it is one pulse, and parking goes on to the second.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `drive.start` 60 | `starting` | 60 |  |
| 1000 | `turn_input` on |  | `running` | 60 |  |
| 1100 | `turn_input` off |  | `running` | 60 |  |
| 1500 |  | `drive.park` | `parking` | 10 |  |
| 2100 | `turn_input` on |  | `parking` | 10 |  |
| 2130 | `turn_input` off |  | `parking` | 10 |  |
| 2160 | `turn_input` on |  | `parking` | 10 |  |
| 2200 | `turn_input` off |  | `parking` | 10 |  |
| 3000 |  |  | `parking` | 10 |  |

### `invalid_input`

An invalid input is nothing at rest, and a fault at once while it turns.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `stopping` | 0 |  |
| 1000 |  |  | `stopped` | 0 |  |
| 1500 | inputs invalid |  | `stopped` | 0 |  |
| 2000 | inputs valid |  | `stopped` | 0 |  |
| 2500 |  | `drive.start` 30 | `starting` | 30 |  |
| 3500 | inputs invalid |  | `fault` | 0 | `io_invalid` |
| 4000 |  |  | `fault` | 0 | `io_invalid` |

### `started_with_an_invalid_input`

Start while the input is invalid faults in the same cycle, and no speed is set.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `stopping` | 0 |  |
| 1000 |  |  | `stopped` | 0 |  |
| 1500 | inputs invalid |  | `stopped` | 0 |  |
| 2000 |  | `drive.start` 30 | `fault` | 0 | `io_invalid` |
| 2500 |  |  | `fault` | 0 | `io_invalid` |

### `bus_lost`

The bus is lost while it turns and comes back: the speed stays at zero until Reset and a new Start.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `drive.start` 30 | `starting` | 30 |  |
| 1000 | bus lost |  | `fault` | 0 | `io_invalid` |
| 1500 | bus back |  | `fault` | 0 | `io_invalid` |
| 2000 |  | `drive.reset` | `stopping` | 0 |  |
| 3000 |  |  | `stopped` | 0 |  |
| 3500 |  | `drive.start` 30 | `starting` | 30 |  |
| 4000 |  |  | `starting` | 30 |  |

### `all_off`

All off sets the speed to zero at once; parked already, it stays so.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `drive.start` 30 | `starting` | 30 |  |
| 1000 |  | `all_off` | `stopping` | 0 |  |
| 2000 |  |  | `stopped` | 0 |  |
| 2500 |  | `drive.park` | `parking` | 10 |  |
| 4000 | `turn_input` on |  | `stopping` | 0 |  |
| 5000 |  |  | `parked` | 0 |  |
| 5500 |  | `all_off` | `parked` | 0 |  |
| 6000 |  |  | `parked` | 0 |  |

### `refused`

What is refused changes nothing: a speed below `min_speed` or above the output's scale, zero, Reset with no fault, and anything but Reset in one.

| t (ms) | Input | Command | State | `speed` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `stopping` | 0 |  |
| 1000 |  |  | `stopped` | 0 |  |
| 1500 |  | `drive.start` 5, refused: "not a speed it turns at" | `stopped` | 0 |  |
| 1600 |  | `drive.start` 61, refused: "not a speed it turns at" | `stopped` | 0 |  |
| 1700 |  | `drive.start` 0, refused: "not a speed it turns at" | `stopped` | 0 |  |
| 1800 |  | `drive.reset`, refused: "not in fault" | `stopped` | 0 |  |
| 1900 |  | `drive.stop` | `stopped` | 0 |  |
| 2000 |  | `drive.start` 30 | `starting` | 30 |  |
| 12000 |  |  | `fault` | 0 | `start_timeout` |
| 12500 |  | `drive.stop`, refused: "in fault: reset it first" | `fault` | 0 | `start_timeout` |
| 12600 |  | `drive.start` 30, refused: "in fault: reset it first" | `fault` | 0 | `start_timeout` |
| 13000 |  |  | `fault` | 0 | `start_timeout` |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| DRIVE-A1 | Zero on the output is a standstill. A drive that creeps at zero, or that is started from its own panel, turns with nothing to stop it; it is `turns_when_stopped` only once two pulses have come. | [D206](../decisions.md) | scenario [`goes_on_turning`](#goes_on_turning), test [`what_the_device_says_of_each_fault`](../../crates/vc-rt/tests/drive.rs) |
| DRIVE-A2 | It stands still when `stop_ms` is over, from any speed. One that takes longer counts as `stopped` or `parked` while it still turns, and an interlock or a behavior that waits for that goes on. | [D206](../decisions.md), [D210](../decisions.md) | **not checked.** Nothing says that it stands still. Pulses show it only when it still goes all the way round. |
| DRIVE-A7 | The speed of the drive is in proportion to its output from `min_speed` up. One that turns much slower than that at a high output is `stalled` while it turns. | [D206](../decisions.md) | **not checked.** The time a turn may take is worked out from the speed that is set. Room in `turn_timeout_ms` covers what is not in proportion. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| DRIVE-A5 | The sensor comes on once a turn, for at least two cycles at the highest speed, 20 ms at the usual 10 ms, and is off for longer than `input_filter_ms`. With two targets a turn the measured speed is twice the real one. A pulse that is missed is half the speed, or `stalled`. | [D206](../decisions.md) | **not checked.** One pulse is all that a turn is counted by. The measured speed beside the one that was set shows it, to a person. |
| DRIVE-A6 | The output's scale is the speed that the drive makes of it. One that is wrong shows only as a measured speed that differs from the setpoint, and is never a fault. | [D206](../decisions.md), [D210](../decisions.md) | **not checked.** `running` asks for pulses in time and not for a speed. |
| DRIVE-A11 | The output's terminal goes to 0 V by itself when process data stops, so a crash of the program stops the drive. | [D24](../decisions.md), bench: docs/target-setup.md, Fault checks with the analog and relay outputs (Goal 2 step 2.7) | **not checked.** It is the terminal's own watchdog, which the bus file sets and the device file does not look at. An EL4002 set to hold its last value goes on turning it. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| DRIVE-A3 | Parked is near enough to its sensor. It is told to stop when the sensor comes on and coasts from there: how far depends on `park_speed` and the load, and is not measured. `parked` holds with the sensor off, and when it is turned by hand afterwards. | [D206](../decisions.md), [D210](../decisions.md) | scenario [`parks_from_rest`](#parks_from_rest), test [`it_parks_a_little_past_its_sensor`](../../crates/vc-rt/tests/drive.rs) |
| DRIVE-A4 | From any speed it has slowed down to `park_speed` within the turn between the first pulse and the second. One that has not coasts further past its sensor. | [D210](../decisions.md) | **not checked.** The speed at the second pulse is measured and shown, and not compared with anything. |
| DRIVE-A8 | Stopping it anywhere is right on All off, on Stop, on a lost interlock with `on_lost`, on a lost bus, on any fault, and when the program ends. The substrates over the source are then not evenly coated. | [D24](../decisions.md), [D206](../decisions.md) | scenario [`all_off`](#all_off), scenario [`bus_lost`](#bus_lost), test [`stop_all_off_a_lost_bus_and_the_end_set_the_speed_to_zero`](../../crates/vc-rt/tests/drive.rs) |
| DRIVE-A9 | After a program start it may still turn from the last run, so it is `stopping` for a whole `stop_ms`. Start and Park are taken meanwhile. | [D174](../decisions.md), [D210](../decisions.md) | scenario [`start_and_stop`](#start_and_stop), test [`begins_with_the_time_a_dome_takes_to_stand_still`](../../crates/vc-device/src/drive.rs) |
| DRIVE-A10 | It may be turned by hand at rest, as for loading, by less than a whole turn in `turn_timeout_ms`. A quicker one is a fault, which needs a Reset. | [D210](../decisions.md) | scenario [`one_pulse_at_rest`](#one_pulse_at_rest), test [`a_dome_that_goes_on_turning_is_a_fault`](../../crates/vc-device/src/drive.rs) |

## What it does not do

- It does not protect a person at the dome. Use a guard, a door switch in hardware, or the drive's own power switch before a hand goes near it.
- It does not control the speed: it sets the output and shows what the pulses say.
- It does not know where it is between two pulses, and does not stop at an angle.
- It does not turn the other way.
- It does not switch the drive's power. A contactor is a device of its own, tied to it by interlocks.
- It does not jog. A behavior does that: `drive.start`, a `wait`, and `drive.stop`.
- It does not count turns, and does not tell a behavior that so many have gone by.
- It does not start again after a fault, All off, or a lost bus.

## For the tool builder

- Raise the output until it just turns, and set `min_speed` a little above that. Time a turn at a few speeds and scale the output in the bus file to turns a minute.
- Set `turn_timeout_ms` with room over a turn at `min_speed`, and `start_timeout_ms` over that and the time it takes to get going. Take `stop_ms` from the longest stop seen, from full speed and with the heaviest load, with room.
- Park it from full speed and look how far past its sensor it comes to rest. Lower `park_speed` if that is too far. Put the sensor's target so that where it comes to rest is the place to load.
- Make the target long enough: at the highest speed the sensor must be on for two cycles or more. At 60 turns a minute that is 8 degrees at 10 ms, and 15 leaves room.
- Tie it to its contactor with an interlock that requires it `on`, with `on_lost = "drive.stop"`: Start and Park are then both blocked without power, and power that comes back does not turn it.
- Interlock what needs it still, such as a vent, on `stopped` or `parked`: a condition names one of them, so give the state in which the tool leaves it.
- At the bench, start it at the lowest and the highest speed and compare the measured speed with a watch; hold the sensor off to see `stalled`; and pull the bus cable to see it stop.

## Where it was decided

- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D174](../decisions.md): A turbo pump begins with a rundown, and a command in the cycle of a fault switches nothing on
- [D206](../decisions.md): The dome drive (Goal 21)
- [D210](../decisions.md): How the rotation drive behaves (Goal 21)
