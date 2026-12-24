<!-- Built by `cargo xtask device-docs` from the code, docs/devices/contactor.toml, and docs/devices/contactor.scenarios.toml. Do not edit it: change those and build again. -->

# Contactor

|  |  |
| --- | --- |
| In a device file | `type = "contactor"` |
| State machine | [crates/vc-device/src/contactor.rs](../../crates/vc-device/src/contactor.rs) |
| VacuumCore | 0.16.0 |
| [Assumptions](#assumptions) | approved 2026-12-24 |

## What it is

A contactor that switches power, such as a heater's: one digital output closes it, and an auxiliary contact, which may be left out, says whether it is closed. VacuumCore switches the output, waits for the contact to follow, and faults when it does not close, does not open, or moves by itself.

It stands for:

- A contactor or a power relay that is open with its coil off, with or without a normally open auxiliary contact. None has been tried yet.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `output` | output | digital | yes | The digital output of the coil: on closes the contactor. |
| `contact_input` | input | digital | this or `switch_ms` | The auxiliary contact, on while the contactor is closed. Leave it out, and give `switch_ms`, if there is none. No key inverts it, so a normally closed contact cannot be used as it is. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `timeout_ms` | milliseconds | with `contact_input`; refused otherwise |  | How long the contact may take to follow, on and off alike, counted from the command, the first cycle, or a Reset. At least two cycles. |
| `switch_ms` | milliseconds | this or `contact_input` |  | How long after the command, or the first cycle, the contactor counts as switched, with nothing to see that it is. At least two cycles. |
| `input_filter_ms` | milliseconds | no | 50 | How long the contact may be wrong while the contactor is at rest, on or off, before it is a fault. It delays nothing else, and does nothing without a contact. At least two cycles. |
| `on_fault` | `"off"` | no | `"off"` | What a fault does to the output. `off` is the only choice: this is the device that cuts the power. |

From [tools/bench/heater/devices.toml](../../tools/bench/heater/devices.toml):

```toml
[[device]]
name = "k_heater"
system = "heater"
type = "contactor"
output = "do.ch6"
switch_ms = 100
```

## States

An interlock's condition or a behavior can require a settled state, and no other.

| State | Settled | Meaning |
| --- | --- | --- |
| `off` | yes | The output is off and the contactor is open: its contact says so, or `switch_ms` has gone by. It leaves on On, or on a fault. |
| `switching_on` | no | The output is on and the contactor does not yet count as closed. It leaves when it does, on Off, All off, or on a fault. |
| `on` | yes | The output is on and the contactor is closed: its contact says so, or `switch_ms` has gone by. It leaves on Off, All off, or a fault. It does not say that there is power behind it. |
| `switching_off` | no | The output is off and the contactor does not yet count as open. It also starts here, unless its contact is open in the first cycle. |
| `fault` | no | The contactor did not follow, moved by itself, or its input cannot be believed. The output is off, and whether the contactor is open is not known. Only Reset is taken. |

```mermaid
stateDiagram-v2
    [*] --> switching_off
    off --> switching_on : contactor.on
    off --> fault : time, contact_lost
    off --> fault : inputs invalid, io_invalid
    switching_on --> on : contact_input on
    switching_on --> on : time
    switching_on --> fault : time, on_timeout
    on --> switching_off : contactor.off
    on --> switching_off : all_off
    on --> fault : time, contact_lost
    on --> fault : bus lost, io_invalid
    switching_off --> off : time
    switching_off --> off : contact_input off
    switching_off --> off : contactor.reset
    switching_off --> fault : time, off_timeout
    fault --> off : contactor.reset
    fault --> switching_off : contactor.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `off` | `switching_on` | contactor.on | `on_and_off`, `does_not_close`, `welded`, and 5 more |
| `off` | `fault` | time, contact_lost | `closed_by_hand` |
| `off` | `fault` | inputs invalid, io_invalid | `invalid_input` |
| `switching_on` | `on` | contact_input on | `on_and_off`, `welded`, `contact_lost`, and 2 more |
| `switching_on` | `on` | time | `no_contact` |
| `switching_on` | `fault` | time, on_timeout | `does_not_close`, `refused` |
| `on` | `switching_off` | contactor.off | `on_and_off`, `welded`, `no_contact` |
| `on` | `switching_off` | all_off | `all_off` |
| `on` | `fault` | time, contact_lost | `contact_lost` |
| `on` | `fault` | bus lost, io_invalid | `bus_lost` |
| `switching_off` | `off` | time | `on_and_off`, `does_not_close`, `welded`, and 6 more |
| `switching_off` | `off` | contact_input off | `on_and_off`, `all_off` |
| `switching_off` | `off` | contactor.reset | `refused` |
| `switching_off` | `fault` | time, off_timeout | `welded`, `welded_at_the_start` |
| `fault` | `off` | contactor.reset | `does_not_close`, `invalid_input`, `bus_lost` |
| `fault` | `switching_off` | contactor.reset | `welded` |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `contactor.on` | On |  | Service | Switches the output on, also while switching off. When it is on already it is taken and changes nothing. |
| `contactor.off` | Off |  | Service | Switches the output off, also while switching on. No interlock can block it. In a fault it is refused; the output is off then. |
| `contactor.reset` | Reset |  | Service | Clears a fault. The output stays off, and the contactor counts as off when its contact is open or `switch_ms` has gone by. |

### What each state refuses

| State | `contactor.on` | `contactor.off` | `contactor.reset` |
| --- | --- | --- | --- |
| `off` | accepted | accepted | refused: "not in fault" |
| `switching_on` | accepted | accepted | refused: "not in fault" |
| `on` | accepted | accepted | refused: "not in fault" |
| `switching_off` | accepted | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | refused: "in fault: reset it first" | accepted |

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `on_timeout` | The contact did not close within `timeout_ms`: a coil that failed, no supply to it, or a contact that is not wired. A contactor with `switch_ms` never has it. |
| `off_timeout` | The contact did not open within `timeout_ms`, on Off, on All off, or at the start of the program. The contactor may be welded, with the power still on. It comes again after each Reset for as long as the contact is closed. A contactor with `switch_ms` never has it. |
| `contact_lost` | The contact changed with no command, for longer than `input_filter_ms`: it opened while on, as when the coil loses its supply or something else breaks its circuit, or it closed while off. |
| `io_invalid` | A terminal flagged the contact's input as invalid, or the bus was lost. It faults at once, in any state. |

What each leaves on the outputs, from the scenario named, run with each `on_fault`:

| Fault | On | `on_fault = "off"` | Scenario |
| --- | --- | --- | --- |
| `on_timeout` | time | `output` off, was on | `does_not_close` |
| `off_timeout` | time | `output` off, was off | `welded` |
| `contact_lost` | time | `output` off, was on | `contact_lost` |
| `io_invalid` | inputs invalid | `output` off, was off | `invalid_input` |
| `io_invalid` | bus lost | `output` off, was on | `bus_lost` |

## Readings

None.

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `contactor.on` | yes |
| `contactor.off` | no |
| `contactor.reset` | no |

What an interlock of another device can require of this one: the states `off`, `on`.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `contactor.off` | `contactor.on` | `off`, `switching_off` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `off`, `on`.
- No recipe parameter or system setting can be bound to it.
- A `command` node fails when the device is in `fault`.
- Retry sends `contactor.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `on_and_off`

The contactor is switched on and off, and its contact follows each time.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off |  |
| 100 |  | `contactor.on` | `switching_on` | on |  |
| 130 | `contact_input` on |  | `on` | on |  |
| 1000 |  | `contactor.off` | `switching_off` | off |  |
| 1030 | `contact_input` off |  | `off` | off |  |
| 1200 |  |  | `off` | off |  |

### `does_not_close`

The contact does not close: a coil that failed, or no supply to it.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off |  |
| 100 |  | `contactor.on` | `switching_on` | on |  |
| 600 |  |  | `fault` | off | `on_timeout` |
| 1000 |  | `contactor.reset` | `off` | off |  |
| 1100 |  |  | `off` | off |  |

### `welded`

The contact does not open: the output is off, the fault comes again after Reset, and the power may still be on.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off |  |
| 100 |  | `contactor.on` | `switching_on` | on |  |
| 130 | `contact_input` on |  | `on` | on |  |
| 1000 |  | `contactor.off` | `switching_off` | off |  |
| 1500 |  |  | `fault` | off | `off_timeout` |
| 2000 |  | `contactor.reset` | `switching_off` | off |  |
| 2500 |  |  | `fault` | off | `off_timeout` |
| 2700 |  |  | `fault` | off | `off_timeout` |

### `welded_at_the_start`

The program starts with the contact closed, and it does not open.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `contact_input` on |  | `switching_off` | off |  |
| 500 |  |  | `fault` | off | `off_timeout` |
| 700 |  |  | `fault` | off | `off_timeout` |

### `contact_lost`

The contact opens by itself: a bounce is nothing, and one that stays open is a fault.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off |  |
| 100 |  | `contactor.on` | `switching_on` | on |  |
| 130 | `contact_input` on |  | `on` | on |  |
| 1000 | `contact_input` off |  | `on` | on |  |
| 1040 | `contact_input` on |  | `on` | on |  |
| 2000 | `contact_input` off |  | `on` | on |  |
| 2060 |  |  | `fault` | off | `contact_lost` |
| 2200 |  |  | `fault` | off | `contact_lost` |

### `closed_by_hand`

The contact closes while the contactor is off.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off |  |
| 1000 | `contact_input` on |  | `off` | off |  |
| 1060 |  |  | `fault` | off | `contact_lost` |
| 1200 |  |  | `fault` | off | `contact_lost` |

### `invalid_input`

An invalid input is a fault at once, also while off.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off |  |
| 1000 | inputs invalid |  | `fault` | off | `io_invalid` |
| 1500 | inputs valid |  | `fault` | off | `io_invalid` |
| 2000 |  | `contactor.reset` | `off` | off |  |
| 2100 |  |  | `off` | off |  |

### `bus_lost`

The bus is lost while on and comes back; the contactor stays off until it is switched on again.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off |  |
| 100 |  | `contactor.on` | `switching_on` | on |  |
| 130 | `contact_input` on |  | `on` | on |  |
| 1000 | bus lost |  | `fault` | off | `io_invalid` |
| 1500 | bus back, `contact_input` off |  | `fault` | off | `io_invalid` |
| 2000 |  | `contactor.reset` | `off` | off |  |
| 2100 |  |  | `off` | off |  |

### `all_off`

All off while on.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `off` | off |  |
| 100 |  | `contactor.on` | `switching_on` | on |  |
| 130 | `contact_input` on |  | `on` | on |  |
| 1000 |  | `all_off` | `switching_off` | off |  |
| 1030 | `contact_input` off |  | `off` | off |  |
| 1200 |  |  | `off` | off |  |

### `no_contact`

With no auxiliary contact, on and off are assumed after `switch_ms`, at the start as well.

Without `contact_input`, with `switch_ms = 100`, without `timeout_ms`.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `switching_off` | off |  |
| 100 |  |  | `off` | off |  |
| 500 |  | `contactor.on` | `switching_on` | on |  |
| 600 |  |  | `on` | on |  |
| 1000 |  | `contactor.off` | `switching_off` | off |  |
| 1100 |  |  | `off` | off |  |
| 1300 |  |  | `off` | off |  |

### `refused`

What is refused changes nothing, and neither does a command to go where the contactor is.

| t (ms) | Input | Command | State | `output` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `contactor.reset`, refused: "not in fault" | `off` | off |  |
| 100 |  | `contactor.off` | `off` | off |  |
| 200 |  | `contactor.on` | `switching_on` | on |  |
| 700 |  |  | `fault` | off | `on_timeout` |
| 1000 |  | `contactor.on`, refused: "in fault: reset it first" | `fault` | off | `on_timeout` |
| 1100 |  | `contactor.off`, refused: "in fault: reset it first" | `fault` | off | `on_timeout` |
| 1200 |  |  | `fault` | off | `on_timeout` |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| CONTACTOR-A1 | The contactor is open with its coil off, and opens by itself when the coil loses its supply. One that latches stays closed when VacuumCore says off. | [D177](../decisions.md), [D182](../decisions.md) | **not checked.** Only an auxiliary contact shows it, as `off_timeout`. Without one nothing does. |
| CONTACTOR-A2 | With no auxiliary contact, the contactor has switched when `switch_ms` is over. One that is welded counts as off with the power still on, and an interlock that requires that state is met. | [D182](../decisions.md) | **not checked.** There is no input to compare it with. Such a contactor has a ring at its icon, as a valve with no switches does. |
| CONTACTOR-A3 | The auxiliary contact moves with the power contacts. One that does not, as when a power pole welds and the contact still opens, shows the contactor as off. | [D182](../decisions.md) | **not checked.** It is how the contactor is built: one with a mirror contact is made so that this cannot happen. |
| CONTACTOR-A4 | Opening the contactor is enough to take the power away: nothing else feeds the load. | [D177](../decisions.md) | **not checked.** The device sees its own contact, not the load. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| CONTACTOR-A5 | The output's terminal switches off by itself when process data stops, so a crash of the program opens the contactor. | [D24](../decisions.md), bench: docs/target-setup.md, Fault and shutdown checks (step 1.8) and Fault checks with the analog and relay outputs (Goal 2 step 2.7) | **not checked.** It is the terminal's own watchdog, which the device file does not look at. The bench showed it for an EL2008 and an EL2624. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| CONTACTOR-A6 | Off is the right place to be when the program starts, on All off, in every fault, and when the bus is lost. It stays off until it is switched on again. | [D177](../decisions.md), [D182](../decisions.md) | scenario [`all_off`](#all_off), scenario [`bus_lost`](#bus_lost), test [`a_lost_bus_or_an_invalid_input_switches_it_off`](../../crates/vc-device/src/contactor.rs) |
| CONTACTOR-A7 | The load bears being switched off at any moment, also under full current. | [D182](../decisions.md) | **not checked.** Nothing tells the load beforehand. The bench heater's controller is told to stop when its contactor opens, not before. |

## What it does not do

- It is no safety function, and does not take the place of a safety relay, an emergency stop, or a thermal cut-out.
- It does not measure current or voltage, and does not know whether the load has power.
- It cannot open a welded contactor. It reports one, when it has an auxiliary contact.
- It does not count switchings, or keep a least time between them. An On and an Off one after the other are both sent.
- It does not drive a latching contactor, or one with a coil for each direction.

## For the tool builder

- Drive the coil from an output that is rated for it and has a watchdog, with a suppressor across the coil.
- Wire a normally open auxiliary contact where a welded contactor could do harm, and give `contact_input` and `timeout_ms`. A contactor with a mirror contact is made for this.
- Write on it the interlocks for when the power may be on, with `on_lost = "contactor.off"`. Off can never be blocked.
- Put a hardware limit that must work without VacuumCore, such as a thermal cut-out, in series with the coil or the load.
- At the bench, switch it on and off and compare it with the load; then hold the contact closed to see the fault, and pull the bus cable with it on.

## Where it was decided

- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D177](../decisions.md): A register is not an output, and a heater is two devices (Goal 17)
- [D182](../decisions.md): A contactor is a kind of its own (Goal 17)
