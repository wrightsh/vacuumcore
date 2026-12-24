<!-- Built by `cargo xtask device-docs` from the code, docs/devices/rf_generator.toml, and docs/devices/rf_generator.scenarios.toml. Do not edit it: change those and build again. -->

# RF generator

|  |  |
| --- | --- |
| In a device file | `type = "rf_generator"` |
| State machine | [crates/vc-device/src/rf.rs](../../crates/vc-device/src/rf.rs) |
| VacuumCore | 0.15.0 |
| [Assumptions](#assumptions) | approved 2026-12-23 |

## What it is

An RF generator with an analog interface: a digital output switches RF on, an analog output gives the power setpoint, and two analog inputs read forward and reflected power. Four status inputs, and an output that selects forward or load regulation, may be left out. VacuumCore sets the power, switches RF on, waits for forward power to reach the setpoint, and switches RF off when it does not get there, does not stay, or too much is reflected.

It stands for:

- The Advanced Energy RFG 1250 and generators with the same 25-pin "RFG type" analog interface: RF on as a level, setpoint and power monitors at 0 to 10 V.
- A generator that a contact switches between forward and load regulation, as an Advanced Energy Paramount allows.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `rf_on` | output | digital | yes | The digital output that switches RF on: on for as long as RF is to be on, off to stop it. It is a level, not a pulse. |
| `setpoint` | output | analog | yes | The analog output the generator takes its power setpoint from, scaled in watts in the bus file. It is zero whenever RF is off. A power above the end of its scale is written as the end. |
| `forward` | input | analog | yes | The analog input that reads forward power, scaled in the unit of the setpoint. In load regulation the generator puts load power on it, and that is what is then compared with the setpoint. |
| `reflected` | input | analog | yes | The analog input that reads reflected power, scaled in the unit of the setpoint. It is compared with `reflected_limit_w` only while RF is on. |
| `rf_status` | input | digital | no | The input that is on while the generator gives RF power. The ramp then waits for it, and losing it is `rf_lost`. It is looked at only with RF on and above 0 W. |
| `ac_on` | input | digital | no | The input that is on when the generator has its supply. It is judged only with RF on. |
| `overtemp` | input | digital | no | The input that is on when the generator is too hot. It is the one input that faults with RF off as well. |
| `at_limit` | input | digital | no | The input that is on while the generator limits its own power. It is shown, and nothing acts on it. |
| `regulation_output` | output | digital | with `regulation = "selectable"`; refused otherwise | The digital output that selects load regulation. It is switched to load with RF off only; a fault, Reset, All off, and a lost bus put it back to forward, and it stays there until load is selected again. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `active_low` | a list of `rf_status`, `ac_on`, `overtemp`, `at_limit` | no |  | The status inputs that read 0 when they are asserted, by key: `active_low = ["overtemp"]`. One that is not wired is refused; whether the list is right is not checked. |
| `min_power` | number | no | 0 | The smallest power above 0 W the generator can give. A smaller one is raised to it without a word, also one from a recipe, whose check takes 0 to `max_power`. |
| `max_power` | number | yes |  | The largest setpoint. A larger one is held to it; a recipe with a larger one is refused. It is not compared with the scale of the setpoint. |
| `tolerance_pct` | number | yes |  | How far forward power may be from the setpoint, in % of the setpoint, not of `max_power`. Exactly on the limit is within. Any number above zero is taken, also above 100. |
| `min_tolerance_w` | number | yes |  | The tolerance is never smaller than this, so that it can be met at a low power. A setpoint no larger than this is within tolerance with no power at all. It is in the unit of the signals. |
| `ramp_timeout_ms` | milliseconds | yes |  | How long the ramp may take, counted from RF on, and again from each `rf.set_power` with RF on. A second RF on does not start it again. At least two cycles. |
| `deviation_ms` | milliseconds | yes |  | How long forward power may be out of tolerance once RF is `on`. Coming back within tolerance starts it again, and so does `rf.set_power`. At least two cycles. |
| `reflected_limit_w` | number | yes |  | The reflected power above which RF may not stay on. Exactly on it is allowed. It is one number for every setpoint, in the unit of the signals, and it is not compared with `max_power`. |
| `reflected_ms` | milliseconds | yes |  | How long reflected power may be above its limit. Falling back to the limit starts it again, and so does RF off; the end of the ramp and `rf.set_power` do not. At least two cycles. |
| `input_filter_ms` | milliseconds | no | 50 | How long `overtemp` may be on, or `ac_on` or `rf_status` off, before it is a fault; a fault comes when the time is reached. It does not delay an invalid input. Any value is taken, also 0 and one longer than the other times. |
| `unit` | unit | no | the unit its signals are scaled in, or `W` | The unit to show. It converts nothing, and it is not compared with the unit of the signals. |
| `regulation` | `"forward"`, `"load"`, `"selectable"` | no | `"forward"` | What the generator regulates: `forward` or `load` where it is wired for one, which only labels the forward reading in the tray; `selectable` where an output of VacuumCore selects it. |
| `regulation_load_level` | `"on"`, `"off"` | no; only with `regulation = "selectable"` | `"on"` | The level of `regulation_output` that selects load. With `off`, the output is on for forward, from the first cycle on, and also in a fault, on All off, and after a lost bus. |

From [tools/bench/rf/devices.toml](../../tools/bench/rf/devices.toml):

```toml
[[device]]
name = "rf1"
type = "rf_generator"
rf_on = "do.ch5"
setpoint = "ao.setpoint"
forward = "ai.forward"
reflected = "ai.reflected"
rf_status = "di.ch5"
ac_on = "di.ch6"
overtemp = "di.ch7"
at_limit = "di.ch8"
regulation = "selectable"
regulation_output = "do.ch6"
min_power = 6.25
max_power = 1250.0
tolerance_pct = 2.0
min_tolerance_w = 5.0
ramp_timeout_ms = 3000
deviation_ms = 1000
reflected_limit_w = 100.0
reflected_ms = 500
```

## States

An interlock's condition or a behavior can require a settled state, and no other.

| State | Settled | Meaning |
| --- | --- | --- |
| `off` | yes | RF is off and the setpoint output is zero. The power that was set is kept, and shown, for the next RF on. Of the inputs only `overtemp` is judged; forward and reflected power are shown and not watched. |
| `ramping` | no | RF is on, and forward power has not yet been within tolerance of the setpoint. It leaves in the first cycle in which it is, with `rf_status` on if that is wired and the setpoint is above 0 W; or on RF off, on All off, or on a fault. |
| `on` | yes | RF is on, and forward power reached the setpoint. At a setpoint of 0 W it is `on` too, with no power. It leaves on RF off, All off, a fault, or a new power that forward power is not already within tolerance of. Forward power may be out of tolerance for up to `deviation_ms` while this state still holds, also for an interlock that requires it. |
| `fault` | no | RF is off, the setpoint is 0 W, and a selectable regulation is back at forward, whatever the fault. The first fault stays the one shown. Only Reset is taken. |

```mermaid
stateDiagram-v2
    [*] --> off
    off --> ramping : rf.on
    off --> on : rf.on
    off --> fault : time, overtemp
    off --> fault : bus back, overtemp
    off --> fault : rf.on, io_invalid
    ramping --> on : forward
    ramping --> on : rf_status on
    ramping --> on : forward, rf_status on
    ramping --> on : forward, rf_status off
    ramping --> on : forward, reflected, rf_status on
    ramping --> fault : time, ramp_timeout
    ramping --> fault : time, not_ready
    ramping --> fault : time, reflected_high
    on --> off : rf.off
    on --> off : all_off
    on --> ramping : rf.set_power
    on --> ramping : rf.set_power 0
    on --> fault : time, power_deviation
    on --> fault : time, reflected_high
    on --> fault : time, rf_lost
    on --> fault : time, overtemp
    on --> fault : inputs invalid, io_invalid
    on --> fault : bus lost, io_invalid
    fault --> off : rf.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `off` | `ramping` | rf.on | `on_and_off`, `ramp_waits_for_rf_status`, `ramp_timeout`, and 21 more |
| `off` | `on` | rf.on | `ramp_timeout`, `zero_watts`, `no_power_within_the_tolerance`, and 3 more |
| `off` | `fault` | time, overtemp | `overtemp_with_rf_off` |
| `off` | `fault` | bus back, overtemp | `overtemp_across_a_lost_bus` |
| `off` | `fault` | rf.on, io_invalid | `switched_on_with_an_invalid_input` |
| `ramping` | `on` | forward | `on_and_off`, `new_setpoint`, `reflected_through_the_ramp` |
| `ramping` | `on` | rf_status on | `ramp_waits_for_rf_status` |
| `ramping` | `on` | forward, rf_status on | `passes_through_the_tolerance`, `short_deviation`, `power_deviation`, and 13 more |
| `ramping` | `on` | forward, rf_status off | `zero_watts` |
| `ramping` | `on` | forward, reflected, rf_status on | `all_power_reflected` |
| `ramping` | `fault` | time, ramp_timeout | `ramp_timeout`, `refused` |
| `ramping` | `fault` | time, not_ready | `not_ready` |
| `ramping` | `fault` | time, reflected_high | `powers_swapped` |
| `on` | `off` | rf.off | `on_and_off` |
| `on` | `off` | all_off | `all_off`, `all_off_in_load_regulation` |
| `on` | `ramping` | rf.set_power | `new_setpoint`, `zero_watts` |
| `on` | `ramping` | rf.set_power 0 | `zero_watts` |
| `on` | `fault` | time, power_deviation | `passes_through_the_tolerance`, `power_deviation`, `at_limit` |
| `on` | `fault` | time, reflected_high | `reflected_high`, `reflected_through_the_ramp`, `reflected_with_new_setpoints` |
| `on` | `fault` | time, rf_lost | `rf_lost`, `regulation`, `regulation_load_level_off` |
| `on` | `fault` | time, overtemp | `overtemp` |
| `on` | `fault` | inputs invalid, io_invalid | `invalid_input` |
| `on` | `fault` | bus lost, io_invalid | `bus_lost` |
| `fault` | `off` | rf.reset | `ramp_timeout`, `overtemp`, `overtemp_with_rf_off`, and 1 more |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `rf.set_power` | Set power | 0 to `max_power` | Service | Sets the power. With RF off it is only kept. With RF on it goes to the output in the same cycle, and the ramp and every time but those of `overtemp` and reflected power start again, also for the power that is set already. A power between 0 and `min_power` is raised to `min_power`; zero, or less, is 0 W and leaves RF on. No interlock can block it. |
| `rf.on` | RF on |  | Service | Switches RF on at the power that was set last, or at 0 W after a program start, a fault, or a Reset. While RF is on it is taken and changes nothing. |
| `rf.off` | RF off |  | Service | Switches RF off and the setpoint output to zero. The power that was set is kept, and the next RF on goes back to it. It is refused in a fault, where RF is off already. |
| `rf.regulate_forward` | Regulate forward |  | Service | Selects forward regulation, with RF off and `regulation = "selectable"` only. Asking for the one it is in is taken and changes nothing. |
| `rf.regulate_load` | Regulate load |  | Service | Selects load regulation, with RF off and `regulation = "selectable"` only. It stays selected through RF off. A fault, Reset, All off, and a lost bus go back to forward. |
| `rf.reset` | Reset |  | Service | Clears a fault and leaves RF off, at 0 W, in forward regulation if that is selectable. The power has to be set again. An `overtemp` input that is still on faults again after a whole filter, and RF on is taken in between. |

### What each state refuses

With `regulation` `forward` or `load`:

| State | `rf.set_power` | `rf.on` | `rf.off` | `rf.regulate_forward` | `rf.regulate_load` | `rf.reset` |
| --- | --- | --- | --- | --- | --- | --- |
| `off` | accepted | accepted | accepted | refused: "the regulation mode is fixed" | refused: "the regulation mode is fixed" | refused: "not in fault" |
| `ramping` | accepted | accepted | accepted | refused: "the regulation mode is fixed" | refused: "the regulation mode is fixed" | refused: "not in fault" |
| `on` | accepted | accepted | accepted | refused: "the regulation mode is fixed" | refused: "the regulation mode is fixed" | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "the regulation mode is fixed" | refused: "the regulation mode is fixed" | accepted |

With `regulation` `selectable`:

| State | `rf.set_power` | `rf.on` | `rf.off` | `rf.regulate_forward` | `rf.regulate_load` | `rf.reset` |
| --- | --- | --- | --- | --- | --- | --- |
| `off` | accepted | accepted | accepted | accepted | accepted | refused: "not in fault" |
| `ramping` | accepted | accepted | accepted | refused: "switch RF off first" | refused: "switch RF off first" | refused: "not in fault" |
| `on` | accepted | accepted | accepted | refused: "switch RF off first" | refused: "switch RF off first" | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

A value of `rf.set_power` that is not a finite number is refused: "not a number".

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `ramp_timeout` | Forward power did not come within tolerance within `ramp_timeout_ms`, or `rf_status` did not come on: a generator that is off, in an error of its own, or stopped by its interlock loop, a load it cannot deliver into, or a broken wire. |
| `power_deviation` | With RF `on`, forward power was out of tolerance for `deviation_ms` without a break: a generator that limits its power, or one that went off with no `rf_status` wired to say so. |
| `reflected_high` | Reflected power was above `reflected_limit_w` for `reflected_ms` without a break, while ramping or on: a matching network that did not tune, or a plasma that did not light or went out. The end of the ramp and a new power do not start the time again. |
| `overtemp` | The `overtemp` input was on for `input_filter_ms`, with RF on or off: too little cooling, or an input that should be in `active_low`. Time in between without valid inputs or without the bus counts towards it while RF is off. |
| `not_ready` | The `ac_on` input was off for `input_filter_ms` with RF on. With RF off it shows nothing: RF on then switches the output on, and the fault follows after the filter. |
| `rf_lost` | The `rf_status` input was off for `input_filter_ms` with RF `on` above 0 W: the generator switched itself off, or its interlock loop opened. |
| `io_invalid` | A terminal flagged one of the generator's inputs as invalid with RF on or in the cycle it was switched on, or the bus was lost with RF on. It faults at once, with no filter. |

What each leaves on the outputs, from the scenario named:

| Fault | On | Outputs | Scenario |
| --- | --- | --- | --- |
| `ramp_timeout` | time | `rf_on` off, was on; `setpoint` 0, was 500 | `ramp_timeout` |
| `power_deviation` | time | `rf_on` off, was on; `setpoint` 0, was 500 | `passes_through_the_tolerance` |
| `reflected_high` | time | `rf_on` off, was on; `setpoint` 0, was 500 | `reflected_high` |
| `overtemp` | time | `rf_on` off, was on; `setpoint` 0, was 500 | `overtemp` |
| `overtemp` | bus back | `rf_on` off, was off; `setpoint` 0, was 0 | `overtemp_across_a_lost_bus` |
| `not_ready` | time | `rf_on` off, was on; `setpoint` 0, was 500 | `not_ready` |
| `rf_lost` | time | `rf_on` off, was on; `setpoint` 0, was 500 | `rf_lost` |
| `io_invalid` | inputs invalid | `rf_on` off, was on; `setpoint` 0, was 500 | `invalid_input` |
| `io_invalid` | rf.on | `rf_on` off, was off; `setpoint` 0, was 0 | `switched_on_with_an_invalid_input` |
| `io_invalid` | bus lost | `rf_on` off, was on; `setpoint` 0, was 500 | `bus_lost` |

## Readings

For the run screen, a log shape, and a result, as `system.device.reading`.

| Reading | Title | Unit | What it is | Meaning |
| --- | --- | --- | --- | --- |
| `setpoint` | Setpoint | the device's | setpoint | The power that was set, after `min_power` and `max_power`. With RF off it still shows it, while the output is zero; in a fault it is 0. |
| `forward` | Forward power | the device's | measurement | What the forward input reads, in every state; in load regulation that is load power, under the same name. None while any input of the generator is invalid. |
| `reflected` | Reflected power | the device's | measurement | What the reflected input reads, in every state. None while any input of the generator is invalid. |

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `rf.set_power` | no |
| `rf.on` | yes |
| `rf.off` | no |
| `rf.regulate_forward` | no |
| `rf.regulate_load` | no |
| `rf.reset` | no |

What an interlock of another device can require of this one: the states `off`, `on`.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `rf.off` | `rf.on` | `off` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `off`, `on`.
- A recipe parameter or a system setting can be the value of `rf.set_power`: 0 to `max_power`, in the device's unit.
- A `command` node fails when the device is in `fault`.
- Retry sends `rf.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `on_and_off`

The power is set with RF off, RF is switched on and ramps to it, and off again; the setpoint is kept, and RF on goes back to it.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off | 0 |  |
| 100 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 500 |  | `rf.on` | `ramping` | on | 500 |  |
| 700 | `forward` 300, `rf_status` on |  | `ramping` | on | 500 |  |
| 900 | `forward` 495 |  | `on` | on | 500 |  |
| 2000 |  | `rf.off` | `off` | off | 0 |  |
| 2100 | `forward` 0, `rf_status` off |  | `off` | off | 0 |  |
| 3000 |  | `rf.on` | `ramping` | on | 500 |  |
| 3200 |  |  | `ramping` | on | 500 |  |

### `ramp_waits_for_rf_status`

Forward power is within tolerance, and the ramp ends only when RF status is on too.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500 |  | `ramping` | on | 500 |  |
| 1000 | `rf_status` on |  | `on` | on | 500 |  |
| 1500 |  |  | `on` | on | 500 |  |

### `ramp_timeout`

Forward power never reaches the setpoint; a second RF on does not start the time-out again, and Reset leaves RF off at 0 W.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 400, `rf_status` on |  | `ramping` | on | 500 |  |
| 2000 |  | `rf.on` | `ramping` | on | 500 |  |
| 3100 |  |  | `fault` | off | 0 | `ramp_timeout` |
| 3300 | `forward` 0, `rf_status` off |  | `fault` | off | 0 | `ramp_timeout` |
| 4000 |  | `rf.reset` | `off` | off | 0 |  |
| 4500 |  | `rf.on` | `on` | on | 0 |  |
| 5000 |  |  | `on` | on | 0 |  |

### `passes_through_the_tolerance`

Forward power only passes through the tolerance on its way up: RF counts as on in that cycle, and faults after the deviation time.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 310 | `forward` 600 |  | `on` | on | 500 |  |
| 1310 |  |  | `fault` | off | 0 | `power_deviation` |
| 1500 |  |  | `fault` | off | 0 | `power_deviation` |

### `short_deviation`

Forward power is out of tolerance for less than the deviation time, twice, and nothing happens.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 1000 | `forward` 450 |  | `on` | on | 500 |  |
| 1900 | `forward` 500 |  | `on` | on | 500 |  |
| 2000 | `forward` 450 |  | `on` | on | 500 |  |
| 2900 | `forward` 500 |  | `on` | on | 500 |  |
| 3500 |  |  | `on` | on | 500 |  |

### `power_deviation`

Forward power stays out of tolerance for the deviation time.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 1000 | `forward` 450 |  | `on` | on | 500 |  |
| 2000 |  |  | `fault` | off | 0 | `power_deviation` |
| 2500 |  |  | `fault` | off | 0 | `power_deviation` |

### `new_setpoint`

A new power with RF on ramps again with a whole time-out; one within the tolerance of the forward power is reached in the same cycle, and one above `max_power` is held to it.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 1000 |  | `rf.set_power` 505 | `on` | on | 505 |  |
| 2000 |  | `rf.set_power` 5000 | `ramping` | on | 1000 |  |
| 4900 | `forward` 1000 |  | `on` | on | 1000 |  |
| 5000 |  |  | `on` | on | 1000 |  |

### `zero_watts`

RF on at 0 W is on at once with nothing to see; a power between 0 and `min_power` is raised to it, and setting 0 W with RF on leaves RF on.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.on` | `on` | on | 0 |  |
| 1000 |  | `rf.set_power` 3 | `ramping` | on | 10 |  |
| 1200 | `forward` 10, `rf_status` on |  | `on` | on | 10 |  |
| 2000 |  | `rf.set_power` 0 | `ramping` | on | 0 |  |
| 2200 | `forward` 0, `rf_status` off |  | `on` | on | 0 |  |
| 3000 |  |  | `on` | on | 0 |  |

### `no_power_within_the_tolerance`

With no RF status wired and a setpoint no larger than `min_tolerance_w`, RF counts as on with no power at all.

With `min_power = 0.0`, without `rf_status`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 5 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `on` | on | 5 |  |
| 2000 |  |  | `on` | on | 5 |  |

### `reflected_high`

Reflected power is above its limit for less than its time, exactly on it, and then above it for as long: RF goes off.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 1000 | `reflected` 150 |  | `on` | on | 500 |  |
| 1400 | `reflected` 100 |  | `on` | on | 500 |  |
| 2000 | `reflected` 150 |  | `on` | on | 500 |  |
| 2500 |  |  | `fault` | off | 0 | `reflected_high` |
| 3000 |  |  | `fault` | off | 0 | `reflected_high` |

### `reflected_through_the_ramp`

Reflected power is above its limit before the ramp ends: its time runs on into `on`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 200 | `reflected` 150, `rf_status` on |  | `ramping` | on | 500 |  |
| 600 | `forward` 500 |  | `on` | on | 500 |  |
| 700 |  |  | `fault` | off | 0 | `reflected_high` |
| 1500 |  |  | `fault` | off | 0 | `reflected_high` |

### `reflected_with_new_setpoints`

The same power is set again twice with reflected power above its limit: the fault comes on time all the same.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 1000 | `reflected` 150 |  | `on` | on | 500 |  |
| 1200 |  | `rf.set_power` 500 | `on` | on | 500 |  |
| 1400 |  | `rf.set_power` 500 | `on` | on | 500 |  |
| 1500 |  |  | `fault` | off | 0 | `reflected_high` |
| 2000 |  |  | `fault` | off | 0 | `reflected_high` |

### `rf_lost`

RF status drops out for less than the filter, and then for as long: RF goes off, with forward power still right.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 1000 | `rf_status` off |  | `on` | on | 500 |  |
| 1090 | `rf_status` on |  | `on` | on | 500 |  |
| 2000 | `rf_status` off |  | `on` | on | 500 |  |
| 2100 |  |  | `fault` | off | 0 | `rf_lost` |
| 2500 |  |  | `fault` | off | 0 | `rf_lost` |

### `overtemp`

Overtemperature with RF on faults after the filter; a Reset with it still on faults again after a whole filter, and RF comes on in between if it is told to.

With `overtemp`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 1000 | `overtemp` on |  | `on` | on | 500 |  |
| 1100 |  |  | `fault` | off | 0 | `overtemp` |
| 1200 | `forward` 0, `rf_status` off |  | `fault` | off | 0 | `overtemp` |
| 2000 |  | `rf.reset` | `off` | off | 0 |  |
| 2050 |  | `rf.on` | `on` | on | 0 |  |
| 2100 |  |  | `fault` | off | 0 | `overtemp` |
| 2500 |  |  | `fault` | off | 0 | `overtemp` |

### `overtemp_with_rf_off`

Overtemperature faults with RF off too, and the power that was set is gone.

With `overtemp`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 1000 | `overtemp` on |  | `off` | off | 0 |  |
| 1100 |  |  | `fault` | off | 0 | `overtemp` |
| 2000 | `overtemp` off |  | `fault` | off | 0 | `overtemp` |
| 2500 |  | `rf.reset` | `off` | off | 0 |  |
| 3000 |  | `rf.on` | `on` | on | 0 |  |
| 3500 |  |  | `on` | on | 0 |  |

### `overtemp_across_a_lost_bus`

Overtemperature is on for less than the filter when the bus is lost with RF off, and still on when it is back: the time without the bus counts, and it is a fault at once.

With `overtemp`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off | 0 |  |
| 1000 | `overtemp` on |  | `off` | off | 0 |  |
| 1050 | bus lost |  | `off` | off | 0 |  |
| 2000 | bus back |  | `fault` | off | 0 | `overtemp` |
| 2500 |  |  | `fault` | off | 0 | `overtemp` |

### `not_ready`

Without AC on nothing shows with RF off; RF on switches the output on for the length of the filter, and then faults.

With `ac_on`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 1000 |  | `rf.on` | `ramping` | on | 500 |  |
| 1100 |  |  | `fault` | off | 0 | `not_ready` |
| 1500 |  |  | `fault` | off | 0 | `not_ready` |

### `at_limit`

The generator limits its own power and says so with `at_limit`: that changes nothing, and the forward power it cannot reach is the fault.

With `at_limit`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 1000 | `at_limit` on |  | `on` | on | 500 |  |
| 2000 | `forward` 450 |  | `on` | on | 500 |  |
| 3000 |  |  | `fault` | off | 0 | `power_deviation` |
| 3500 |  |  | `fault` | off | 0 | `power_deviation` |

### `invalid_input`

An invalid input is nothing with RF off, and a fault at once with RF on.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | inputs invalid |  | `off` | off | 0 |  |
| 100 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 500 | inputs valid |  | `off` | off | 0 |  |
| 1000 |  | `rf.on` | `ramping` | on | 500 |  |
| 1200 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 2000 | inputs invalid |  | `fault` | off | 0 | `io_invalid` |
| 2500 | inputs valid |  | `fault` | off | 0 | `io_invalid` |
| 3000 |  |  | `fault` | off | 0 | `io_invalid` |

### `switched_on_with_an_invalid_input`

RF on while an input is invalid faults in the same cycle, and the outputs are never switched on.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 500 | inputs invalid |  | `off` | off | 0 |  |
| 1000 |  | `rf.on` | `fault` | off | 0 | `io_invalid` |
| 1500 |  |  | `fault` | off | 0 | `io_invalid` |

### `bus_lost`

The bus is lost with RF on and comes back: RF stays off until Reset and RF on, which is then at 0 W.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 2000 | bus lost |  | `fault` | off | 0 | `io_invalid` |
| 2100 | `forward` 0, `rf_status` off |  | `fault` | off | 0 | `io_invalid` |
| 2500 | bus back |  | `fault` | off | 0 | `io_invalid` |
| 3000 |  | `rf.reset` | `off` | off | 0 |  |
| 3500 |  | `rf.on` | `on` | on | 0 |  |
| 4000 |  |  | `on` | on | 0 |  |

### `bus_lost_with_rf_off`

The bus is lost with RF off: it is no fault, the power that was set is kept, and the regulation goes back to forward and stays there.

With `regulation = "selectable"`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | `regulation_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 | off |  |
| 100 |  | `rf.regulate_load` | `off` | off | 0 | on |  |
| 1000 | bus lost |  | `off` | off | 0 | off |  |
| 2000 | bus back |  | `off` | off | 0 | off |  |
| 3000 |  | `rf.on` | `ramping` | on | 500 | off |  |
| 3100 |  |  | `ramping` | on | 500 | off |  |

### `all_off`

All off with RF on; the power that was set is kept, and RF on goes back to it.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `forward` 500, `rf_status` on |  | `on` | on | 500 |  |
| 2000 |  | `all_off` | `off` | off | 0 |  |
| 2100 | `forward` 0, `rf_status` off |  | `off` | off | 0 |  |
| 3000 |  | `rf.on` | `ramping` | on | 500 |  |
| 3100 |  |  | `ramping` | on | 500 |  |

### `all_off_in_load_regulation`

All off switches RF off and returns the regulation to forward in the same cycle.

With `regulation = "selectable"`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | `regulation_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.regulate_load` | `off` | off | 0 | on |  |
| 100 |  | `rf.set_power` 500 | `off` | off | 0 | on |  |
| 200 |  | `rf.on` | `ramping` | on | 500 | on |  |
| 400 | `forward` 500, `rf_status` on |  | `on` | on | 500 | on |  |
| 2000 |  | `all_off` | `off` | off | 0 | off |  |
| 2500 |  |  | `off` | off | 0 | off |  |

### `regulation`

The regulation is switched with RF off only, and a fault returns it to forward in the cycle that switches RF off.

With `regulation = "selectable"`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | `regulation_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.regulate_forward` | `off` | off | 0 | off |  |
| 100 |  | `rf.regulate_load` | `off` | off | 0 | on |  |
| 200 |  | `rf.set_power` 500 | `off` | off | 0 | on |  |
| 300 |  | `rf.on` | `ramping` | on | 500 | on |  |
| 500 | `forward` 500, `rf_status` on |  | `on` | on | 500 | on |  |
| 1000 |  | `rf.regulate_forward`, refused: "switch RF off first" | `on` | on | 500 | on |  |
| 2000 | `rf_status` off |  | `on` | on | 500 | on |  |
| 2100 |  |  | `fault` | off | 0 | off | `rf_lost` |
| 2500 |  |  | `fault` | off | 0 | off | `rf_lost` |

### `regulation_load_level_off`

With `regulation_load_level = "off"` the regulation output is on for forward from the first cycle, on All off, and in a fault.

With `regulation = "selectable"`, with `regulation_load_level = "off"`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | `regulation_output` out | Fault |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off | 0 | on |  |
| 100 |  | `rf.regulate_load` | `off` | off | 0 | off |  |
| 200 |  | `rf.set_power` 500 | `off` | off | 0 | off |  |
| 300 |  | `rf.on` | `ramping` | on | 500 | off |  |
| 500 | `forward` 500, `rf_status` on |  | `on` | on | 500 | off |  |
| 1000 | `rf_status` off |  | `on` | on | 500 | off |  |
| 1100 |  |  | `fault` | off | 0 | on | `rf_lost` |
| 2000 |  | `all_off` | `fault` | off | 0 | on | `rf_lost` |
| 2500 |  |  | `fault` | off | 0 | on | `rf_lost` |

### `all_power_reflected`

A small power is reflected whole and stays below `reflected_limit_w`: RF counts as on, with nothing delivered.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 50 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 50 |  |
| 300 | `forward` 50, `reflected` 50, `rf_status` on |  | `on` | on | 50 |  |
| 5000 |  |  | `on` | on | 50 |  |

### `power_with_rf_off`

The generator gives power, and says so, with RF off: nothing in the device notices.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off | 0 |  |
| 1000 | `forward` 500, `reflected` 200, `rf_status` on |  | `off` | off | 0 |  |
| 5000 |  |  | `off` | off | 0 |  |

### `powers_swapped`

Forward and reflected power are swapped: a generator that works faults with `reflected_high`.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 100 |  | `rf.on` | `ramping` | on | 500 |  |
| 300 | `reflected` 500, `rf_status` on |  | `ramping` | on | 500 |  |
| 800 |  |  | `fault` | off | 0 | `reflected_high` |
| 1500 |  |  | `fault` | off | 0 | `reflected_high` |

### `refused`

What is refused changes nothing: a fixed regulation cannot be switched, and a fault takes only Reset.

| t (ms) | Input | Command | State | `rf_on` out | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- | --- |
| 0 |  | `rf.reset`, refused: "not in fault" | `off` | off | 0 |  |
| 100 |  | `rf.set_power` NaN, refused: "not a number" | `off` | off | 0 |  |
| 200 |  | `rf.regulate_load`, refused: "the regulation mode is fixed" | `off` | off | 0 |  |
| 300 |  | `rf.set_power` 500 | `off` | off | 0 |  |
| 400 |  | `rf.on` | `ramping` | on | 500 |  |
| 3400 |  |  | `fault` | off | 0 | `ramp_timeout` |
| 3500 |  | `rf.off`, refused: "in fault: reset it first" | `fault` | off | 0 | `ramp_timeout` |
| 3600 |  | `rf.set_power` 100, refused: "in fault: reset it first" | `fault` | off | 0 | `ramp_timeout` |
| 3700 |  | `rf.on`, refused: "in fault: reset it first" | `fault` | off | 0 | `ramp_timeout` |
| 4000 |  |  | `fault` | off | 0 | `ramp_timeout` |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| RF-A1 | The generator holds its power with its own control loop. VacuumCore writes the setpoint and never corrects it from the readings; a generator that does not reach it or keep it faults. | [goal-04](../goals/goal-04-operator-application.md), [D47](../decisions.md) | scenario [`ramp_timeout`](#ramp_timeout), scenario [`power_deviation`](#power_deviation) |
| RF-A2 | The two power readings are the power at the generator's output. One that reads right and delivers wrong looks healthy, and so does one whose power is lost between it and the plasma. | [goal-04](../goals/goal-04-operator-application.md) | **not checked.** The device has no second measurement of the power. |
| RF-A3 | RF is off when the output `rf_on` is off or the setpoint is zero. A generator that goes on giving power, or that is run from its own panel, is not a fault, also where `rf_status` says so. | [goal-04](../goals/goal-04-operator-application.md), [D47](../decisions.md) | **not checked.** With RF off only `overtemp` is judged. The scenario `power_with_rf_off` shows that the other inputs change nothing. |
| RF-A4 | The setpoint and both readings are linear in power, so two points in the bus file scale each. | [goal-04](../goals/goal-04-operator-application.md), [D21](../decisions.md) | **not checked.** A curve in the setpoint or in forward power shows only when it is larger than the tolerance, and one in reflected power not at all. |
| RF-A10 | The contact on `rf_status` comes on at every power above 0 W that is set. One that stays off at a low power leaves the generator `ramping`, and it faults with `ramp_timeout`. | [D47](../decisions.md), [D48](../decisions.md) | scenario [`ramp_waits_for_rf_status`](#ramp_waits_for_rf_status), test [`no_rf_status_is_a_ramp_timeout`](../../crates/vc-rt/tests/rf.rs) |
| RF-A15 | The generator may be switched from load to forward regulation in the moment RF goes off, while its power still falls: a fault, and All off, do both in one cycle. | [D48](../decisions.md) | **not checked.** The scenarios `regulation` and `all_off_in_load_regulation` show the two outputs changing together. What the generator makes of it nothing sees. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| RF-A5 | The three power signals are scaled in one unit, and `min_power`, `max_power`, `min_tolerance_w`, and `reflected_limit_w` are given in it. Signals left in volts, as a terminal has them by default, are taken with powers in watts: a setpoint of 50 then drives a 0 to 10 V output to its end, the generator's full power, until the ramp times out. | [goal-04](../goals/goal-04-operator-application.md), [D47](../decisions.md) | **not checked.** Signals in two different units are refused, but a scale without a unit is not compared, and nothing compares the unit or the scale with the powers in the device file. |
| RF-A6 | The three scales and `max_power` are those of the generator on the line. With setpoint and forward power scaled wrong in the same way, it gives another power than it shows, with no fault. | [goal-04](../goals/goal-04-operator-application.md), [D21](../decisions.md) | **not checked.** Nothing reads the generator's rated power, and `max_power` is not compared with the scale of any signal. |
| RF-A7 | Forward and reflected power are each wired to their own key. The device file takes them swapped; a generator that works then faults with `reflected_high` at a power above `reflected_limit_w`. | [goal-04](../goals/goal-04-operator-application.md) | scenario [`powers_swapped`](#powers_swapped) |
| RF-A8 | Each status input is wired to its own key, and `active_low` names those that read 0 when asserted. With `overtemp` wired to another contact, or its level the wrong way round, a hot generator is not noticed, or a cool one faults. | [goal-04](../goals/goal-04-operator-application.md), [D47](../decisions.md) | **not checked.** The device file takes any order and any list. An input that never changes looks like one that has nothing to say. |
| RF-A9 | An input at 0 V, or off, means just that. A broken wire reads the same: on `reflected` it is no reflected power, and on `overtemp` it is a cool generator, unless that is `active_low`; neither then ever faults. | [goal-04](../goals/goal-04-operator-application.md) | **not checked.** 0 V is a value a power may have, and a digital input is on or off. Only a break in `forward`, `ac_on`, or `rf_status` shows, and only with RF on. |
| RF-A14 | The generator regulates what `regulation`, or the output that selects it, says. With another mode at the generator it holds another power at the plasma than the one that was meant, and reads as if all were well. | [D48](../decisions.md) | **not checked.** Nothing reads the mode back, and the same input is compared with the setpoint in both. |
| RF-A18 | The terminals of `rf_on` and `setpoint` switch off and drive zero by themselves when process data stops, so a crash of the program stops RF. | [D24](../decisions.md), [goal-02](../goals/goal-02-analog-io-and-catalogue.md), bench: docs/target-setup.md, RF generator (Goal 4 step 4.10) | **not checked.** It is the terminals' own watchdog, and for the analog one a setting in the bus file, which the device file does not look at. The bench showed it for an EL2008 and an EL4002. |
| RF-A19 | `input_filter_ms` is longer than the bounce of the status contacts and shorter than any change of them that matters. It is one time for all of them: a long one hides `overtemp`, `not_ready`, and `rf_lost`. | [D47](../decisions.md) | **not checked.** It is not compared with anything: a device file with 0 or with 60000 is taken. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| RF-A11 | Forward power that is within tolerance for one cycle has reached the setpoint. There is no time to settle: one that only passes through on its way up counts as `on`, and what waits for that state goes on. | [D47](../decisions.md) | scenario [`passes_through_the_tolerance`](#passes_through_the_tolerance) |
| RF-A12 | `on` does not mean that there is power. At 0 W it is met with none, and so it is at a setpoint no larger than its tolerance where no `rf_status` is wired. | [D47](../decisions.md), [D48](../decisions.md) | scenario [`zero_watts`](#zero_watts), scenario [`no_power_within_the_tolerance`](#no_power_within_the_tolerance), test [`zero_watts_is_a_real_setpoint_and_needs_no_rf_status`](../../crates/vc-device/src/rf.rs) |
| RF-A13 | One `reflected_limit_w` is right for every setpoint. A setpoint below it may be reflected whole, with nothing delivered, and the generator is `on` with no fault. | [goal-04](../goals/goal-04-operator-application.md), [D47](../decisions.md) | **not checked.** Reflected power is compared with that number only, never with forward power. The scenario `all_power_reflected` shows it. |
| RF-A16 | Switching RF off is right in every fault, on All off, and when the bus is lost with RF on. There is no `hold`, and no interlock stops it. RF stays off until it is switched on again, after a fault only once it is Reset. | [D24](../decisions.md), [D47](../decisions.md), [D68](../decisions.md) | scenario [`all_off`](#all_off), scenario [`bus_lost`](#bus_lost), test [`all_off_switches_rf_off`](../../crates/vc-rt/tests/rf.rs), test [`bus_loss_faults_it_with_rf_off`](../../crates/vc-rt/tests/rf.rs), test [`the_bench_rf_interlock_blocks_rf_on_and_never_rf_off`](../../crates/vc-rt/tests/rf.rs) |
| RF-A17 | A generator with RF off needs no inputs, so an invalid one is not a fault until RF is switched on. | [D47](../decisions.md) | scenario [`invalid_input`](#invalid_input), scenario [`switched_on_with_an_invalid_input`](#switched_on_with_an_invalid_input), test [`invalid_inputs_fault_only_with_rf_on_and_bus_loss_too`](../../crates/vc-device/src/rf.rs) |

## What it does not do

- It is not the generator's interlock loop and has no part in it. That loop is hardwired and belongs to the machine's safety circuit.
- It has no digital interface to the generator: no serial or fieldbus link, no error codes, and no way to clear an error in the generator. Reset clears the fault in VacuumCore only.
- It does not ramp the setpoint. The output goes to its new value in one cycle; how fast the power follows is the generator's.
- It does not tune or read a matching network, or a DC bias.
- It does not calculate load power as forward less reflected, and does not limit it.
- It does not pulse RF, set a frequency, or take part in the phase of two generators.
- It does not know whether there is a plasma. Reflected power and the generator's own status are all it sees.
- It does not act on `at_limit`.
- It does not look at pressure, gas, or cooling water. What must be true before RF comes on, or while it is on, is an interlock's to say.

## For the tool builder

- Wire the generator's interlock loop through the machine's safety circuit, not through VacuumCore.
- Scale all three power signals in watts in the bus file, from the generator's manual, and give `max_power` no higher than the end of the setpoint's scale. With all three left in volts the file is taken, and the generator is driven to full power.
- Set the setpoint's channel to drive zero when process data stops, as tools/bench/rf/bus.toml does.
- Wire `rf_status` if the generator has it: without it a small setpoint counts as reached with no power. Wire `overtemp` so that a broken wire reads as hot, with `active_low`, where the contact allows it.
- Measure at the terminal which level each status contact has when it is asserted, and put those that read 0 into `active_low`.
- Take `reflected_limit_w` and `reflected_ms` from what the generator stands and from how long the matching network needs to tune. Keep the limit below the smallest power that is used, or that power may be reflected whole unseen.
- Keep `min_tolerance_w` below `min_power`, and take `ramp_timeout_ms` from the slowest ramp seen on the tool, with room.
- Interlock `rf.on` on what the plasma needs, with `on_lost = "rf.off"`. Without `on_lost` a lost interlock leaves RF on, and `rf.set_power` can still raise it, also from 0 W.
- After RF off or All off the next RF on goes back to the last power. Let a behavior set the power before each RF on, and select load regulation again where it is used: All off, a fault, and a lost bus go back to forward.
- At the bench, set two powers and measure the setpoint with a meter; compare forward power with the generator's display; then play each status contact, and pull the bus cable, and see RF go off.

## Where it was decided

- [D21](../decisions.md): Process image, snapshot shape, and where scaling runs (Goal 2 step 2.3)
- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D47](../decisions.md): RF generator (Goal 4 step 4.10)
- [D48](../decisions.md): RF generator: 0 W and the regulation mode (Goal 4 step 4.10)
- [D68](../decisions.md): All off and fault reactions are never interlocked (Goal 6)
- [Goal 2 — Analog I/O and a terminal catalogue](../goals/goal-02-analog-io-and-catalogue.md)
- [Goal 4 — Operator application](../goals/goal-04-operator-application.md)
