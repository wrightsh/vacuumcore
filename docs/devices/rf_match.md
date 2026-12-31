<!-- Built by `cargo xtask device-docs` from the code, docs/devices/rf_match.toml, and docs/devices/rf_match.scenarios.toml. Do not edit it: change those and build again. -->

# RF match

|  |  |
| --- | --- |
| In a device file | `type = "rf_match"` |
| State machine | [crates/vc-device/src/rf_match.rs](../../crates/vc-device/src/rf_match.rs) |
| VacuumCore | 0.19.0 |
| [Assumptions](#assumptions) | approved 2026-12-25 |

## What it is

An RF matching network that tunes by itself, from its own magnitude and phase detector. One digital output holds it, and two analog inputs read where its load and tune capacitors are. Two analog outputs, which may be left out together, say where it is held. VacuumCore leaves it to tune, or holds it and waits for the capacitors to arrive, and lets it go in every fault.

It stands for:

- The ENI (MKS) MW-5D and MWH-5 in analog remote mode: one contact for auto or manual, and positions in and out at 0 to 10 V.
- The RFPP (Advanced Energy) AM series with the AMN PS-2A controller, its switches in REM, both remote lines on one relay each, and positions in and out at 0 to 5 V.
- The Seren MC2 with its presets from outside and its trigger set to analog, both preset lines driven together.
- Without set positions, the Advanced Energy Navio and VarioMatch on their 15-pin port, whose raise and lower lines are not wired. None of these has been tried yet.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `hold` | output | digital | yes | The digital output that holds the match: on to hold, off to leave it to tune. Switch the match's line with a relay contact. With both a load and a tune line, it switches both. |
| `load_setpoint` | output | analog | no | The analog output of the load position to hold, scaled in % of travel in the bus file. Given with `tune_setpoint` or not at all. It is 0 until the first hold, and keeps its value in `auto` after it. |
| `tune_setpoint` | output | analog | with `load_setpoint`; refused otherwise | The same for the tune capacitor. |
| `load_position` | input | analog | yes | The analog input that reads where the load capacitor is, scaled in % of travel in the bus file. Which end is 0 is the match's: least capacitance on one, not meshed on another. |
| `tune_position` | input | analog | yes | The same for the tune capacitor. |
| `tuning` | input | digital | no | The input that is on while the match moves its capacitors. It is shown, and nothing acts on it. Off does not mean matched: it is off with no supply too, and with no RF once the match is where it waits. On does not mean that it tunes: it is on while the match goes to a set position, or with RF off to where it waits. |
| `failed` | input | digital | no | The input that is on while the match reports a failure. |
| `dc_bias` | input | analog | no | The analog input of the match's DC bias output, in volts at the connector. The match divides the bias, and may drop its sign; what 1 V stands for is in its manual. |
| `mag_error` | input | analog | no | An analog input tapped from the magnitude detector, in volts. It takes both signs, so it needs a terminal that reads them. Shown and logged only. |
| `phase_error` | input | analog | no | The same from the phase detector. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `active_low` | a list of `tuning`, `failed` | no |  | The status inputs that read 0 when they are asserted, by key: `active_low = ["failed"]`. One that is not wired is refused; whether the list is right is not checked. |
| `load_preset` | number | with `load_setpoint`; refused otherwise |  | The load position that is held until another is set, in % of travel. It is VacuumCore's, not a preset stored in the match. |
| `tune_preset` | number | with `load_setpoint`; refused otherwise |  | The same for the tune capacitor. |
| `tolerance` | number | no; only with `load_setpoint` | 2 | How far a capacitor may be from its set position, in % of travel, the same everywhere. Exactly on the limit is within. Any number above zero is taken, also above 100. |
| `move_timeout_ms` | milliseconds | with `load_setpoint`; refused otherwise |  | How long the capacitors may take to arrive, counted from `match.hold`, and again from each new set position while held. At least two cycles. |
| `deviation_ms` | milliseconds | with `load_setpoint`; refused otherwise |  | How long a capacitor may be out of tolerance once held. Coming back within tolerance starts it again. At least two cycles. |
| `input_filter_ms` | milliseconds | no | 50 | How long `failed` may be on, or an input invalid while held, before it is a fault. A lost bus does not wait for it. At least two cycles. |

From [tools/bench/match/devices.toml](../../tools/bench/match/devices.toml):

```toml
[[device]]
name = "match1"
type = "rf_match"
hold = "relay.ch1"
load_setpoint = "ao.load"
tune_setpoint = "ao.tune"
load_position = "ai.load"
tune_position = "ai.tune"
failed = "di.ch2"
tuning = "di.ch3"
load_preset = 40.0
tune_preset = 60.0
tolerance = 2.0
move_timeout_ms = 5000
deviation_ms = 1000
```

## States

An interlock's condition or a behavior can require a settled state, or `ready`, which is `auto` or `holding`.

| State | Settled | Meaning |
| --- | --- | --- |
| `auto` | yes | The `hold` output is off and the match tunes by itself. Where the capacitors are is shown and not judged, and that it is here does not say that it is matched. It starts here, and `match.auto`, Reset, All off, and a lost bus lead here. It leaves on `match.hold` or on `match_failed`. |
| `moving` | no | The `hold` output is on, and a capacitor has not yet been within `tolerance` of its set position. It leaves in the first cycle in which both are, on `match.auto`, on All off, or on a fault. A match without set positions is never in it. |
| `holding` | yes | The `hold` output is on, and both capacitors came within `tolerance` of their set positions, where the motors may still run for the rest of the way; without set positions, they stay where they were. A capacitor may be out of tolerance for up to `deviation_ms` while this state still holds, also for an interlock that requires it. |
| `fault` | no | A capacitor did not arrive or did not stay, the match reports a failure, or the inputs cannot be believed. `hold` is off and both set positions are 0, so the match tunes by itself as in `auto`. Only Reset is taken. |

```mermaid
stateDiagram-v2
    [*] --> auto
    auto --> moving : match.hold
    auto --> holding : match.hold
    auto --> fault : time, match_failed
    moving --> holding : load_position
    moving --> holding : tune_position
    moving --> fault : time, move_timeout
    holding --> auto : match.auto
    holding --> auto : all_off
    holding --> moving : match.set_tune
    holding --> fault : time, position_lost
    holding --> fault : time, match_failed
    holding --> fault : time, io_invalid
    holding --> fault : bus lost, io_invalid
    fault --> auto : match.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `auto` | `moving` | match.hold | `hold`, `move_timeout`, `passes_through` |
| `auto` | `holding` | match.hold | `strike`, `move_timeout`, `position_lost`, and 8 more |
| `auto` | `fault` | time, match_failed | `match_failed_in_auto` |
| `moving` | `holding` | load_position | `hold` |
| `moving` | `holding` | tune_position | `hold`, `passes_through` |
| `moving` | `fault` | time, move_timeout | `move_timeout` |
| `holding` | `auto` | match.auto | `strike`, `bus_lost_in_auto`, `without_set_positions` |
| `holding` | `auto` | all_off | `all_off` |
| `holding` | `moving` | match.set_tune | `hold` |
| `holding` | `fault` | time, position_lost | `position_lost`, `passes_through` |
| `holding` | `fault` | time, match_failed | `match_failed`, `refused` |
| `holding` | `fault` | time, io_invalid | `invalid_input` |
| `holding` | `fault` | bus lost, io_invalid | `bus_lost` |
| `fault` | `auto` | match.reset | `move_timeout`, `match_failed_in_auto`, `bus_lost` |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `match.auto` | Auto |  | Service | Lets go: `hold` goes off and the match tunes by itself. In `auto` it is taken and changes nothing. |
| `match.hold` | Hold |  | Service | Holds the match, at its set positions, or where it is if it has none. While it is held already it is taken and changes nothing, and no time starts again. |
| `match.set_load` | Set load | 0 to 100 | Service | Sets the load position to hold, 0 to 100 %; one outside is held to the nearer end. In `auto` it is kept for the next hold. While held the capacitor moves at once, the state is `moving`, and an interlock that requires `ready` is not met until it has arrived. Refused by a match without set positions. |
| `match.set_tune` | Set tune | 0 to 100 | Service | The same for the tune capacitor. To move both while held takes two commands, one after the other. |
| `match.reset` | Reset |  | Service | Clears a fault and leaves the match in `auto`. The set positions are kept for the next hold. A failure that is still reported faults again after a whole filter. |

### What each state refuses

With set positions wired:

| State | `match.auto` | `match.hold` | `match.set_load` | `match.set_tune` | `match.reset` |
| --- | --- | --- | --- | --- | --- |
| `auto` | accepted | accepted | accepted | accepted | refused: "not in fault" |
| `moving` | accepted | accepted | accepted | accepted | refused: "not in fault" |
| `holding` | accepted | accepted | accepted | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

Without set positions:

| State | `match.auto` | `match.hold` | `match.set_load` | `match.set_tune` | `match.reset` |
| --- | --- | --- | --- | --- | --- |
| `auto` | accepted | accepted | refused: "this match has no set positions" | refused: "this match has no set positions" | refused: "not in fault" |
| `moving` | accepted | accepted | refused: "this match has no set positions" | refused: "this match has no set positions" | refused: "not in fault" |
| `holding` | accepted | accepted | refused: "this match has no set positions" | refused: "this match has no set positions" | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "this match has no set positions" | refused: "this match has no set positions" | accepted |

A value of `match.set_load` that is not a finite number is refused: "not a number".

A value of `match.set_tune` that is not a finite number is refused: "not a number".

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `move_timeout` | A capacitor was not within `tolerance` of its set position `move_timeout_ms` after the hold, or after a new set position: a match without its supply or not in its remote mode, one that is stuck, one that did not see the hold line, or set and read positions in different scales. |
| `position_lost` | Once held, a capacitor was out of tolerance for `deviation_ms` without a break: a match that went on tuning, one that was moved from its own panel, or a wire that came off. |
| `match_failed` | The `failed` input was on for `input_filter_ms` without a break, held or not: what the match counts as a failure is in its manual. |
| `io_invalid` | While held, a terminal flagged a position or `failed` as invalid for `input_filter_ms`, or the bus was lost, which faults at once. In `auto` neither is a fault. |

What each leaves on the outputs, from the scenario named:

| Fault | On | Outputs | Scenario |
| --- | --- | --- | --- |
| `move_timeout` | time | `hold` off, was on; `load_setpoint` 0, was 40; `tune_setpoint` 0, was 60 | `move_timeout` |
| `position_lost` | time | `hold` off, was on; `load_setpoint` 0, was 40; `tune_setpoint` 0, was 60 | `position_lost` |
| `match_failed` | time | `hold` off, was on; `load_setpoint` 0, was 40; `tune_setpoint` 0, was 60 | `match_failed` |
| `io_invalid` | time | `hold` off, was on; `load_setpoint` 0, was 40; `tune_setpoint` 0, was 60 | `invalid_input` |
| `io_invalid` | bus lost | `hold` off, was on; `load_setpoint` 0, was 40; `tune_setpoint` 0, was 60 | `bus_lost` |

## Readings

For the run screen, a log shape, and a result, as `system.device.reading`.

| Reading | Title | Unit | What it is | Meaning |
| --- | --- | --- | --- | --- |
| `load_setpoint` | Load setpoint | % | setpoint | The load position that is set, in every state, also while the output is 0. None for a match without set positions. |
| `tune_setpoint` | Tune setpoint | % | setpoint | The same for the tune capacitor. |
| `load_position` | Load position | % | measurement | Where the load capacitor reads to be, in every state. None while a position or `failed` is invalid. |
| `tune_position` | Tune position | % | measurement | The same for the tune capacitor. |
| `dc_bias` | DC bias | V | measurement | The voltage of the match's DC bias output, not the bias itself. None when it is not wired, or while it or a position is invalid. |
| `mag_error` | Magnitude error | V | measurement | The magnitude detector's voltage. Near zero with no RF, so near zero does not mean matched. None as for the DC bias. |
| `phase_error` | Phase error | V | measurement | The phase detector's voltage, as for the magnitude. |

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `match.auto` | no |
| `match.hold` | no |
| `match.set_load` | no |
| `match.set_tune` | no |
| `match.reset` | no |

What an interlock of another device can require of this one: the states `auto`, `holding`, `ready`.

An interlock of this device cannot send a command (`on_lost`).

## In behaviors and recipes

- A `command` node can wait (`until`) for `auto`, `holding`, `ready`.
- A recipe parameter or a system setting can be the value of `match.set_load`: 0 to 100, in the device's unit.
- A recipe parameter or a system setting can be the value of `match.set_tune`: 0 to 100, in the device's unit.
- A `command` node fails when the device is in `fault`.
- Retry sends `match.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `hold`

The match is held: the capacitors go to their set positions, both have to be there, and a new one moves again.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 10, `tune_position` 60 |  | `auto` | off | 0 | 0 |  |
| 100 |  | `match.hold` | `moving` | on | 40 | 60 |  |
| 1500 | `load_position` 41 |  | `holding` | on | 40 | 60 |  |
| 3000 |  | `match.set_tune` 30 | `moving` | on | 40 | 30 |  |
| 4000 | `tune_position` 30 |  | `holding` | on | 40 | 30 |  |
| 4500 |  |  | `holding` | on | 40 | 30 |  |

### `strike`

A strike: held at its presets, then let go, and the match tunes to where it likes with the set positions left on the outputs.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 60 | `match.hold` | `holding` | on | 40 | 60 |  |
| 2000 |  | `match.auto` | `auto` | off | 40 | 60 |  |
| 2100 | `load_position` 55, `tune_position` 20, `tuning` on |  | `auto` | off | 40 | 60 |  |
| 4000 | `tuning` off |  | `auto` | off | 40 | 60 |  |
| 9000 |  |  | `auto` | off | 40 | 60 |  |

### `move_timeout`

A capacitor does not arrive; Reset leaves the match in auto, and the next hold goes to the same set positions.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 10 | `match.hold` | `moving` | on | 40 | 60 |  |
| 5000 |  |  | `fault` | off | 0 | 0 | `move_timeout` |
| 6000 |  | `match.reset` | `auto` | off | 0 | 0 |  |
| 6500 | `tune_position` 60 |  | `auto` | off | 0 | 0 |  |
| 7000 |  | `match.hold` | `holding` | on | 40 | 60 |  |
| 7500 |  |  | `holding` | on | 40 | 60 |  |

### `position_lost`

A short time out of tolerance is nothing; one of the deviation time is a fault.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 60 | `match.hold` | `holding` | on | 40 | 60 |  |
| 1000 | `load_position` 45 |  | `holding` | on | 40 | 60 |  |
| 1900 | `load_position` 40 |  | `holding` | on | 40 | 60 |  |
| 3000 | `load_position` 45 |  | `holding` | on | 40 | 60 |  |
| 4000 |  |  | `fault` | off | 0 | 0 | `position_lost` |
| 4500 |  |  | `fault` | off | 0 | 0 | `position_lost` |

### `match_failed`

The match reports a failure while held: a flicker is nothing, and one that stays is a fault.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 60 | `match.hold` | `holding` | on | 40 | 60 |  |
| 1000 | `failed` on |  | `holding` | on | 40 | 60 |  |
| 1030 | `failed` off |  | `holding` | on | 40 | 60 |  |
| 2000 | `failed` on |  | `holding` | on | 40 | 60 |  |
| 2050 |  |  | `fault` | off | 0 | 0 | `match_failed` |
| 2500 |  |  | `fault` | off | 0 | 0 | `match_failed` |

### `match_failed_in_auto`

A failure is a fault in auto too, and again after a Reset while it is still there.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `failed` on |  | `auto` | off | 0 | 0 |  |
| 50 |  |  | `fault` | off | 0 | 0 | `match_failed` |
| 1000 |  | `match.reset` | `auto` | off | 0 | 0 |  |
| 1050 |  |  | `fault` | off | 0 | 0 | `match_failed` |
| 2000 | `failed` off |  | `fault` | off | 0 | 0 | `match_failed` |
| 2100 |  | `match.reset` | `auto` | off | 0 | 0 |  |
| 2500 |  |  | `auto` | off | 0 | 0 |  |

### `invalid_input`

An input that is not valid is nothing in auto, and a fault after the filter while held.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 60, inputs invalid |  | `auto` | off | 0 | 0 |  |
| 1000 | inputs valid | `match.hold` | `holding` | on | 40 | 60 |  |
| 2000 | inputs invalid |  | `holding` | on | 40 | 60 |  |
| 2030 | inputs valid |  | `holding` | on | 40 | 60 |  |
| 3000 | inputs invalid |  | `holding` | on | 40 | 60 |  |
| 3050 |  |  | `fault` | off | 0 | 0 | `io_invalid` |
| 3500 |  |  | `fault` | off | 0 | 0 | `io_invalid` |

### `bus_lost`

The bus is lost while held, a fault at once.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 60 | `match.hold` | `holding` | on | 40 | 60 |  |
| 1000 | bus lost |  | `fault` | off | 0 | 0 | `io_invalid` |
| 2000 | bus back |  | `fault` | off | 0 | 0 | `io_invalid` |
| 2500 |  | `match.reset` | `auto` | off | 0 | 0 |  |
| 3000 |  |  | `auto` | off | 0 | 0 |  |

### `bus_lost_in_auto`

The bus is lost in auto: no fault, and the set positions left on the outputs are 0 from then on.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 60 | `match.hold` | `holding` | on | 40 | 60 |  |
| 1000 |  | `match.auto` | `auto` | off | 40 | 60 |  |
| 2000 | bus lost |  | `auto` | off | 0 | 0 |  |
| 3000 | bus back |  | `auto` | off | 0 | 0 |  |
| 3500 |  |  | `auto` | off | 0 | 0 |  |

### `all_off`

All off while held lets go at once, with the set positions at 0.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 60 | `match.hold` | `holding` | on | 40 | 60 |  |
| 1000 |  | `all_off` | `auto` | off | 0 | 0 |  |
| 1500 |  |  | `auto` | off | 0 | 0 |  |

### `set_in_auto`

A set position given in auto is kept for the next hold; one above 100 is held to 100.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `match.set_load` 25 | `auto` | off | 0 | 0 |  |
| 100 |  | `match.set_tune` 120 | `auto` | off | 0 | 0 |  |
| 1000 | `load_position` 25, `tune_position` 100 | `match.hold` | `holding` | on | 25 | 100 |  |
| 1500 |  |  | `holding` | on | 25 | 100 |  |

### `passes_through`

A capacitor that only passes its set position counts as there, until the deviation time is over.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 10 | `match.hold` | `moving` | on | 40 | 60 |  |
| 1000 | `tune_position` 60 |  | `holding` | on | 40 | 60 |  |
| 1010 | `tune_position` 90 |  | `holding` | on | 40 | 60 |  |
| 2010 |  |  | `fault` | off | 0 | 0 | `position_lost` |
| 2500 |  |  | `fault` | off | 0 | 0 | `position_lost` |

### `refused`

What is refused changes nothing.

| t (ms) | Input | Command | State | `hold` out | `load_setpoint` out | `tune_setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 40, `tune_position` 60 | `match.reset`, refused: "not in fault" | `auto` | off | 0 | 0 |  |
| 100 |  | `match.set_load` NaN, refused: "not a number" | `auto` | off | 0 | 0 |  |
| 200 |  | `match.hold` | `holding` | on | 40 | 60 |  |
| 1000 | `failed` on |  | `holding` | on | 40 | 60 |  |
| 1050 |  |  | `fault` | off | 0 | 0 | `match_failed` |
| 2000 |  | `match.auto`, refused: "in fault: reset it first" | `fault` | off | 0 | 0 | `match_failed` |
| 2100 |  |  | `fault` | off | 0 | 0 | `match_failed` |

### `without_set_positions`

A match without set positions holds where it is, and a capacitor that then moves is no fault.

Without `deviation_ms`, without `load_preset`, without `load_setpoint`, without `move_timeout_ms`, without `tolerance`, without `tune_preset`, without `tune_setpoint`.

| t (ms) | Input | Command | State | `hold` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `load_position` 33, `tune_position` 71 | `match.hold` | `holding` | on |  |
| 1000 | `load_position` 90 |  | `holding` | on |  |
| 5000 |  | `match.set_load` 50, refused: "this match has no set positions" | `holding` | on |  |
| 6000 |  | `match.auto` | `auto` | off |  |
| 6500 |  |  | `auto` | off |  |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| MATCH-A1 | With `hold` off the match tunes by itself whenever it sees enough RF. One that does nothing then, as after a mode was changed at its panel, is in `auto` and looks healthy. | [D193](../decisions.md) | **not checked.** In `auto` no input is judged but `failed`. A match that does not tune shows only as reflected power at the generator, and as a fault only above the generator's `reflected_limit_w`. Near enough to the matched point, a whole process runs with no fault. |
| MATCH-A2 | While held it does not tune, and goes to the positions it is given, or stays where it is. With set positions, one that goes on tuning is `position_lost` or a `move_timeout`; without them nothing shows it. | [D192](../decisions.md), [D193](../decisions.md) | **not checked.** Without set positions there is nothing to compare a position with. The scenario `without_set_positions` shows one that moves with no fault. |
| MATCH-A3 | It limits its own travel: a set position of 0 or 100 % does it no harm, also when it is held there for long. | [goal-19](../goals/goal-19-rf-auto-match.md) | **not checked.** End stops and limit outputs are the match's own and are not read. |
| MATCH-A4 | Moving a capacitor does no harm, with RF off or on, at the speed the match has. | [goal-19](../goals/goal-19-rf-auto-match.md) | **not checked.** The device does not know whether RF is on, and takes a new set position in either case. |
| MATCH-A5 | The position signals say where the capacitors are, not where they were told to go. One that repeats its set position is `holding` at once, wherever the capacitors are. | [goal-19](../goals/goal-19-rf-auto-match.md) | **not checked.** There is no second measurement of a position. |
| MATCH-A11 | While the relay of `hold` opens, the match sees its set positions for as long as the line is closed. After `match.auto` they are still there; on All off, in a fault, and on a lost bus they go to 0 in the same cycle, and a capacitor may start towards 0 for the milliseconds the relay takes. | [D24](../decisions.md), [D195](../decisions.md) | **not checked.** No input shows so short a move. The scenarios `strike` and `all_off` show what the outputs do. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| MATCH-A6 | Load and tune are not swapped. With the set positions swapped and the readings swapped too, each capacitor goes where the other was meant to, and all looks well. | [goal-19](../goals/goal-19-rf-auto-match.md) | **not checked.** Swapped on one side only, a match whose two set positions differ by more than the tolerance is a `move_timeout`. |
| MATCH-A7 | A position of 0 V is a position. A broken wire reads the same: held at a set position away from 0 it is a fault, and in `auto`, or without set positions, a capacitor at its end. | [goal-19](../goals/goal-19-rf-auto-match.md) | **not checked.** Nothing tells a broken wire from a capacitor at 0. |
| MATCH-A8 | The `hold` output closes a contact in the match's own circuit, and the contact opens by itself when process data stops, so a crash of the program lets the match go. | [D24](../decisions.md), [D193](../decisions.md), bench: docs/target-setup.md, Fault checks with the analog and relay outputs (Goal 2 step 2.7) | **not checked.** It is the terminal's own watchdog, which the device file does not look at. The bench showed it for an EL2624. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| MATCH-A9 | Letting go is right in every fault, on All off, and when the bus is lost, also with RF on: the match then tunes from wherever it is. Taking RF off is an interlock's to do. | [D24](../decisions.md), [D195](../decisions.md) | scenario [`all_off`](#all_off), scenario [`bus_lost`](#bus_lost), test [`all_off_lets_go_with_every_output_off`](../../crates/vc-rt/tests/rf_match.rs), test [`a_lost_bus_faults_a_held_match_and_leaves_one_in_auto`](../../crates/vc-rt/tests/rf_match.rs) |
| MATCH-A10 | A strike is long enough once its time is over. Whether the plasma lit is not known here: the generator's reflected power is all that shows it, and a strike at a power below the generator's `reflected_limit_w` may be reflected whole with no fault. | [D192](../decisions.md), [D194](../decisions.md) | **not checked.** The device has no input that says so. |
| MATCH-A12 | Two capacitors that are within tolerance for one cycle have arrived. There is no time to settle: one that only passes its set position counts as `holding`, and what waits for that state, such as RF on, goes on. | [D195](../decisions.md) | scenario [`passes_through`](#passes_through) |

## What it does not do

- It does not tune. The match closes its own loop, and VacuumCore corrects no position from an error or from reflected power.
- It does not say whether the match is tuned. That is judged where reflected power is read, by the generator.
- It does not know whether RF is on. What must be true of the match before RF comes on, or while it is on, is an interlock's to say on the generator.
- It does not drive raise and lower lines, or hold one capacitor and leave the other to tune.
- It does not know where the match goes with RF off. Its own presets, or none, decide that.
- It has no digital interface to the match: no serial or fieldbus link, and no way to clear a failure in it. Reset clears the fault in VacuumCore only.
- It is not the match's cover interlock and has no part in it. That belongs in the generator's interlock chain, which is hardwired.

## For the tool builder

- Wire the match's cover interlock into the generator's own interlock chain, not through VacuumCore.
- Switch the hold line with a relay contact, such as an EL2624's. The lines of an ENI, an RFPP, or an AE match are pulled to ground; a Seren's takes 5 V. Never put 24 V on one.
- Set the match to take its commands from its analog connector, and see at the bench that it tunes with the hold line open and stops with it closed. For an RFPP PS-2A in REM the manual does not say what an open line does.
- Scale the set positions and the readings in % of travel in the bus file, from the voltages in the manual: 5 V or 10 V for all of it, and for a Navio about 0.3 to 9.7 V. Signals left in volts are refused.
- Set the set positions' channels to drive zero when process data stops, as tools/bench/match/bus.toml does.
- Take `move_timeout_ms` from the slowest move end to end, with room, and `deviation_ms` longer than the capacitors need to come to rest. Keep `deviation_ms` shorter than a strike, or a match that tunes although it is held is not seen in it.
- Interlock `rf.on` of the generator on this device being `ready`, with `on_lost = "rf.off"`: a match in fault then takes RF off, and going from a hold to auto does not. A new set position with RF on does.
- To strike, as the `process` behavior of tools/rie does: with RF off, set both positions while in `auto`, hold, wait for `holding`, turn RF on, wait the strike time, and send `match.auto`. Give the wait for `holding` longer than `move_timeout_ms`, so that the match's own fault says why. On hold and on abort, turn RF off first and then send `match.auto`. Let every step that may be retried strike when it finds RF off, at a pressure the plasma lights at, or Retry has nothing to light it.
- Strike at a power above the generator's `reflected_limit_w`, and longer than its `reflected_ms`, if a plasma that does not light is to stop the process there. Below it, the first step with more power finds it.
- Before the match is there, try the tool against a simulated one: a `[[sim.match]]` in the bus file, as tools/rie/bus.toml has. `--sim-fault` keeps it from tuning (`no_auto` on the `hold` signal), sticks a capacitor or moves its matched point (`stuck`, `matched_pct` on a position), or spoils a reading (`dead`, `frozen`, `offset_v`). With a `[[sim.plasma]]` as well it has to be struck: at a pressure, a power, and a position. It is no plasma model: all of these are numbers you give it, so take no strike position, pressure, or time from it.
- At the bench, hold at two positions and compare them with the match's own display; let go and see it tune; then pull the bus cable while it is held.

## Where it was decided

- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D192](../decisions.md): Goal 19 is the RF auto match, on analog and digital lines
- [D193](../decisions.md): A match is told to hold, not to tune (Goal 19)
- [D194](../decisions.md): A match's magnitude and phase errors are readings only (Goal 19)
- [D195](../decisions.md): What the match kind does (Goal 19)
- [Goal 19 — RF auto match](../goals/goal-19-rf-auto-match.md)
