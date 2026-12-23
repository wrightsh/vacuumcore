<!-- Built by `cargo xtask device-docs` from the code, docs/devices/mfc.toml, and docs/devices/mfc.scenarios.toml. Do not edit it: change those and build again. -->

# Mass flow controller (MFC)

|  |  |
| --- | --- |
| In a device file | `type = "mfc"` |
| State machine | [crates/vc-device/src/mfc.rs](../../crates/vc-device/src/mfc.rs) |
| VacuumCore | 0.15.0 |
| [Assumptions](#assumptions) | approved 2026-12-22 |

## What it is

A mass flow controller with an analog setpoint and an analog flow readback. VacuumCore gives the setpoint, waits for the flow to settle on it, and faults when it does not get there or does not stay.

It stands for:

- An MFC that controls the flow itself, takes its setpoint as a voltage and gives its flow as one, such as 0 to 5 V or 0 to 10 V.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `setpoint` | output | analog | yes | The analog output the MFC takes its setpoint from, scaled in flow units in the bus file. |
| `flow` | input | analog | yes | The analog input that reads the MFC's flow, scaled in the same unit as the setpoint. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `full_scale` | number | yes |  | The largest setpoint, in the flow unit. A larger one is held to it; a recipe with a larger one is refused. |
| `tolerance_pct` | number | yes |  | How far the flow may be from the setpoint and still count as on it, in % of `full_scale`, not of the setpoint. Exactly on the limit is within. |
| `settle_ms` | milliseconds | yes |  | How long the flow must stay within tolerance to have settled. Leaving the tolerance starts it again. |
| `settle_timeout_ms` | milliseconds | yes |  | How long settling may take, counted from the last setpoint. Must be longer than `settle_ms`. |
| `deviation_ms` | milliseconds | yes |  | How long the flow may be out of tolerance once settled. Coming back within tolerance starts it again. |
| `on_fault` | `"zero"`, `"hold"` | no | `"zero"` | What a fault does to the setpoint: `zero` stops the gas, `hold` leaves the setpoint as it was. A lost bus zeroes it either way. |
| `unit` | unit | no | the unit its signals are scaled in, or none | The flow unit to show. It converts nothing, and it is not compared with the unit of the signals. |

From [tools/bench/mfc/devices.toml](../../tools/bench/mfc/devices.toml):

```toml
[[device]]
name = "mfc1"
type = "mfc"
setpoint = "ao.flow"
flow = "ai.flow"
full_scale = 500.0
tolerance_pct = 2.0
settle_ms = 200
settle_timeout_ms = 3000
deviation_ms = 1000
on_fault = "zero"
```

## States

An interlock's condition or a behavior can require a settled state, and no other.

| State | Settled | Meaning |
| --- | --- | --- |
| `idle` | yes | The setpoint is zero: off. The flow is shown and not watched. |
| `settling` | no | A setpoint above zero was given, and the flow has not yet stayed within tolerance for `settle_ms`. |
| `controlling` | yes | The flow settled on the setpoint, and has not been out of tolerance for as long as `deviation_ms` since. |
| `fault` | no | The flow did not settle, did not stay, or could not be read. Only Reset is taken, and it leaves the MFC idle at zero. |

```mermaid
stateDiagram-v2
    [*] --> idle
    idle --> settling : mfc.set_flow
    settling --> controlling : time
    settling --> fault : time, settle_timeout
    controlling --> idle : mfc.set_flow 0
    controlling --> idle : all_off
    controlling --> settling : mfc.set_flow
    controlling --> fault : time, deviation
    controlling --> fault : inputs invalid, io_invalid
    controlling --> fault : bus lost, io_invalid
    fault --> idle : mfc.reset
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `idle` | `settling` | mfc.set_flow | `settle`, `settle_starts_again`, `settle_timeout`, and 10 more |
| `settling` | `controlling` | time | `settle`, `settle_starts_again`, `short_deviation`, and 7 more |
| `settling` | `fault` | time, settle_timeout | `settle_timeout`, `all_off_in_a_held_fault`, `refused` |
| `controlling` | `idle` | mfc.set_flow 0 | `settle` |
| `controlling` | `idle` | all_off | `all_off` |
| `controlling` | `settling` | mfc.set_flow | `setpoint_changes` |
| `controlling` | `fault` | time, deviation | `deviation`, `deviation_held_then_bus_lost` |
| `controlling` | `fault` | inputs invalid, io_invalid | `invalid_readback` |
| `controlling` | `fault` | bus lost, io_invalid | `bus_lost` |
| `fault` | `idle` | mfc.reset | `settle_timeout`, `bus_lost`, `all_off_in_a_held_fault` |

## Commands

The level is the lowest that may send it when `access.toml` says nothing about it.

| Command | Button | Value | Level | Meaning |
| --- | --- | --- | --- | --- |
| `mfc.set_flow` | Set flow | 0 to `full_scale` | Service | Gives the setpoint. Zero, or less, is off. Any other value starts settling, also when the MFC is already controlling. |
| `mfc.reset` | Reset |  | Service | Clears a fault and leaves the MFC idle at zero. It does not bring the old setpoint back. |

### What each state refuses

| State | `mfc.set_flow` | `mfc.reset` |
| --- | --- | --- |
| `idle` | accepted | refused: "not in fault" |
| `settling` | accepted | refused: "not in fault" |
| `controlling` | accepted | refused: "not in fault" |
| `fault` | refused: "in fault: reset it first" | accepted |

A value of `mfc.set_flow` that is not a finite number is refused: "not a number".

## Faults

Each takes the device to `fault`.

| Fault | Meaning |
| --- | --- |
| `settle_timeout` | The flow did not settle within `settle_timeout_ms` of the setpoint: no gas, a closed valve upstream, or an MFC that is off. |
| `deviation` | Once settled, the flow was out of tolerance for `deviation_ms` without a break. |
| `io_invalid` | The readback was invalid while settling or controlling, or the bus was lost then. It faults at once, with no delay. |

What each leaves on the outputs, from the scenario named, run with each `on_fault`:

| Fault | On | `on_fault = "zero"` | `on_fault = "hold"` | Scenario |
| --- | --- | --- | --- | --- |
| `settle_timeout` | time | `setpoint` 0, was 100 | `setpoint` 100, was 100 | `settle_timeout` |
| `deviation` | time | `setpoint` 0, was 100 | `setpoint` 100, was 100 | `deviation` |
| `io_invalid` | inputs invalid | `setpoint` 0, was 100 | `setpoint` 100, was 100 | `invalid_readback` |
| `io_invalid` | bus lost | `setpoint` 0, was 100 | `setpoint` 0, was 100 | `bus_lost` |

## Readings

For the run screen, a log shape, and a result, as `system.device.reading`.

| Reading | Title | Unit | What it is | Meaning |
| --- | --- | --- | --- | --- |
| `setpoint` | Setpoint | the device's | setpoint | The setpoint asked for. In a fault it still shows what was asked, also when the output is zero. |
| `flow` | Flow | the device's | measurement | The flow the MFC reports, in every state; none while the readback is invalid. |

## Interlocks and trips

What an interlock of this device can block:

| Command | Can be blocked |
| --- | --- |
| `mfc.set_flow` | yes, a value above zero |
| `mfc.reset` | no |

What an interlock of another device can require of this one: the states `idle`, `controlling`.

What an interlock of this device can send when its conditions are lost (`on_lost`).
The device file refuses one that would switch an output on. A device in `fault` takes no
command; an output its fault left on is switched off instead.

| Sends | Undoes | Nothing to send in |
| --- | --- | --- |
| `mfc.set_flow` at 0 | `mfc.set_flow` above 0 | `idle` |

## In behaviors and recipes

- A `command` node can wait (`until`) for `idle`, `controlling`.
- A recipe parameter or a system setting can be the value of `mfc.set_flow`: 0 to `full_scale`, in the device's unit.
- A `command` node fails when the device is in `fault`.
- Retry sends `mfc.reset` to the device if it is in `fault`.
- In `on_abort` and `on_hold`, a `command` node passes over the device while it is
  in `fault`.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `settle`

A setpoint is given, the flow settles on it, and a setpoint of zero switches it off.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  |  | `idle` | 0 |  |
| 100 |  | `mfc.set_flow` 100 | `settling` | 100 |  |
| 300 | `flow` 60 |  | `settling` | 100 |  |
| 500 | `flow` 98 |  | `settling` | 100 |  |
| 1500 |  |  | `controlling` | 100 |  |
| 3000 |  | `mfc.set_flow` 0 | `idle` | 0 |  |
| 3100 |  |  | `idle` | 0 |  |

### `settle_starts_again`

The flow leaves the tolerance while settling, and the settle time starts again.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `mfc.set_flow` 100 | `settling` | 100 |  |
| 200 | `flow` 100 |  | `settling` | 100 |  |
| 1000 | `flow` 110 |  | `settling` | 100 |  |
| 1200 | `flow` 101 |  | `settling` | 100 |  |
| 2200 |  |  | `controlling` | 100 |  |
| 2500 |  |  | `controlling` | 100 |  |

### `settle_timeout`

The flow never reaches the setpoint; Reset leaves the MFC idle at zero.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `mfc.set_flow` 100 | `settling` | 100 |  |
| 200 | `flow` 60 |  | `settling` | 100 |  |
| 5000 |  |  | `fault` | 0 | `settle_timeout` |
| 6000 |  | `mfc.reset` | `idle` | 0 |  |
| 6100 |  |  | `idle` | 0 |  |

### `short_deviation`

The flow is out of tolerance for less than the deviation time, twice, and nothing happens.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `flow` 100 | `mfc.set_flow` 100 | `settling` | 100 |  |
| 1000 |  |  | `controlling` | 100 |  |
| 2000 | `flow` 80 |  | `controlling` | 100 |  |
| 3900 | `flow` 100 |  | `controlling` | 100 |  |
| 4000 | `flow` 80 |  | `controlling` | 100 |  |
| 5900 | `flow` 100 |  | `controlling` | 100 |  |
| 7000 |  |  | `controlling` | 100 |  |

### `deviation`

The flow stays out of tolerance for the deviation time.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `flow` 100 | `mfc.set_flow` 100 | `settling` | 100 |  |
| 1000 |  |  | `controlling` | 100 |  |
| 2000 | `flow` 80 |  | `controlling` | 100 |  |
| 4000 |  |  | `fault` | 0 | `deviation` |
| 4500 |  |  | `fault` | 0 | `deviation` |

### `deviation_held_then_bus_lost`

With `on_fault = "hold"` a deviation leaves the setpoint on; losing the bus zeroes it.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `flow` 100 | `mfc.set_flow` 100 | `settling` | 100 |  |
| 1000 |  |  | `controlling` | 100 |  |
| 2000 | `flow` 80 |  | `controlling` | 100 |  |
| 4000 |  |  | `fault` | 100 | `deviation` |
| 5000 | bus lost |  | `fault` | 0 | `deviation` |
| 6000 | bus back |  | `fault` | 0 | `deviation` |
| 6500 |  |  | `fault` | 0 | `deviation` |

### `invalid_readback`

An invalid readback is nothing at rest, and a fault at once while flowing.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | inputs invalid |  | `idle` | 0 |  |
| 500 | `flow` 100, inputs valid |  | `idle` | 0 |  |
| 600 |  | `mfc.set_flow` 100 | `settling` | 100 |  |
| 1600 |  |  | `controlling` | 100 |  |
| 2000 | inputs invalid |  | `fault` | 0 | `io_invalid` |
| 2500 | inputs valid |  | `fault` | 0 | `io_invalid` |
| 3000 |  |  | `fault` | 0 | `io_invalid` |

### `bus_lost`

The bus is lost while flowing and comes back; the flow stays off until a new setpoint.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `flow` 100 | `mfc.set_flow` 100 | `settling` | 100 |  |
| 1000 |  |  | `controlling` | 100 |  |
| 2000 | bus lost |  | `fault` | 0 | `io_invalid` |
| 2500 | bus back |  | `fault` | 0 | `io_invalid` |
| 3000 |  | `mfc.reset` | `idle` | 0 |  |
| 3500 |  |  | `idle` | 0 |  |

### `all_off`

All off while flowing.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `flow` 100 | `mfc.set_flow` 100 | `settling` | 100 |  |
| 1000 |  |  | `controlling` | 100 |  |
| 2000 |  | `all_off` | `idle` | 0 |  |
| 2100 |  |  | `idle` | 0 |  |

### `all_off_in_a_held_fault`

All off in a held fault zeroes the setpoint; the fault stays until Reset.

With `on_fault = "hold"`.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `mfc.set_flow` 100 | `settling` | 100 |  |
| 5000 |  |  | `fault` | 100 | `settle_timeout` |
| 5500 |  | `all_off` | `fault` | 0 | `settle_timeout` |
| 6000 |  | `mfc.reset` | `idle` | 0 |  |
| 6100 |  |  | `idle` | 0 |  |

### `setpoint_changes`

A new setpoint while controlling settles again, and one above full scale is held to it.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `flow` 100 | `mfc.set_flow` 100 | `settling` | 100 |  |
| 1000 |  |  | `controlling` | 100 |  |
| 2000 |  | `mfc.set_flow` 500 | `settling` | 200 |  |
| 2100 | `flow` 200 |  | `settling` | 200 |  |
| 3100 |  |  | `controlling` | 200 |  |
| 3500 |  |  | `controlling` | 200 |  |

### `refused`

What is refused changes nothing.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `mfc.reset`, refused: "not in fault" | `idle` | 0 |  |
| 100 |  | `mfc.set_flow` NaN, refused: "not a number" | `idle` | 0 |  |
| 200 |  | `mfc.set_flow` 100 | `settling` | 100 |  |
| 5200 |  |  | `fault` | 0 | `settle_timeout` |
| 6000 |  | `mfc.set_flow` 50, refused: "in fault: reset it first" | `fault` | 0 | `settle_timeout` |
| 6100 |  |  | `fault` | 0 | `settle_timeout` |

### `setpoint_inside_the_tolerance`

A setpoint no larger than the tolerance counts as reached with no flow at all.

| t (ms) | Input | Command | State | `setpoint` out | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 |  | `mfc.set_flow` 3 | `settling` | 3 |  |
| 1000 |  |  | `controlling` | 3 |  |
| 6000 |  |  | `controlling` | 3 |  |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| MFC-A1 | The MFC holds the flow with its own control loop. VacuumCore writes the setpoint and never corrects it from the readback; an MFC that does not reach it or keep it faults. | [goal-04](../goals/goal-04-operator-application.md), [D43](../decisions.md) | scenario [`settle_timeout`](#settle_timeout), scenario [`deviation`](#deviation) |
| MFC-A2 | The readback is the flow that is delivered. An MFC that reads right and delivers wrong looks healthy. | [goal-13](../goals/goal-13-system-settings-and-check-results.md), [D150](../decisions.md) | **not checked.** The device has no second measurement of the flow. A flow check by rate of rise, as the demo tool has, is what finds it. |
| MFC-A3 | A setpoint of zero stops the flow. Gas that passes an idle MFC is not a fault. | [goal-13](../goals/goal-13-system-settings-and-check-results.md), [D43](../decisions.md) | **not checked.** The flow is not watched in `idle`, and an MFC that lets gas by may read zero. |
| MFC-A4 | Setpoint and readback are linear in flow, so two points in the bus file scale each. | [D21](../decisions.md), [D43](../decisions.md) | **not checked.** A curve in either shows only as an error of the flow, and only when it is larger than the tolerance. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| MFC-A5 | Setpoint and readback are scaled in the same unit. A device file whose two signals have different units is refused. | [D43](../decisions.md) | test [`bad_mfcs_say_what_is_wrong`](../../crates/vc-config/src/devices.rs) |
| MFC-A6 | The two scales and `full_scale` are those of the MFC on the line, for the gas it carries. | [D21](../decisions.md), [D43](../decisions.md) | **not checked.** Nothing reads the MFC's range or its gas, and `full_scale` is not compared with the scale of either signal. |
| MFC-A7 | The setpoint's terminal drives zero by itself when process data stops, so a crash of the program stops the gas. | [goal-02](../goals/goal-02-analog-io-and-catalogue.md), [D24](../decisions.md) | **not checked.** It is a setting of the terminal in the bus file, which the device file does not look at. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| MFC-A8 | A setpoint smaller than the tolerance is accepted, and counts as reached with no flow at all. | [D43](../decisions.md) | scenario [`setpoint_inside_the_tolerance`](#setpoint_inside_the_tolerance) |
| MFC-A9 | An MFC at rest needs no readback, so an invalid one is not a fault until gas is asked for. | [D43](../decisions.md) | test [`an_invalid_readback_faults_only_while_flowing`](../../crates/vc-device/src/mfc.rs), scenario [`invalid_readback`](#invalid_readback) |
| MFC-A10 | Stopping the gas is right whenever the bus is lost, also for a tool that chose `hold`; an MFC that was flowing stays off until Reset and a new setpoint. | [D43](../decisions.md), [D70](../decisions.md) | test [`bus_loss_zeroes_the_setpoint_even_when_holding`](../../crates/vc-device/src/mfc.rs), test [`bus_loss_zeroes_the_setpoint_and_faults_a_flowing_mfc`](../../crates/vc-rt/tests/mfc.rs), scenario [`bus_lost`](#bus_lost) |

## What it does not do

- It has no digital interface to the MFC: no gas selection, no zeroing, no alarm or status input.
- It does not ramp. The setpoint goes to its new value in one cycle.
- It applies no gas correction factor. The numbers are in the unit the bus file scales them in.
- It does not switch the valves of its gas line, and does not know whether they are open.
- It has no command to drive the MFC's own valve fully open or shut.

## For the tool builder

- Scale both signals in flow units in the bus file, from the MFC's data sheet, and give `full_scale` in the same unit.
- Set the setpoint's channel to drive zero when process data stops, as tools/bench/mfc/bus.toml does.
- Take `settle_timeout_ms` from the slowest settling seen on the tool, with room, and `deviation_ms` from the longest dip that does no harm.
- Where a setpoint has to be no larger than `tolerance_pct` of `full_scale`, do not take `controlling` as a sign that gas flows.
- At the bench, set three flows and measure the setpoint with a meter; then close the gas supply and see the fault.

## Where it was decided

- [D21](../decisions.md): Process image, snapshot shape, and where scaling runs (Goal 2 step 2.3)
- [D24](../decisions.md): Fault and shutdown behaviour (Goal 1 step 1.8)
- [D43](../decisions.md): Mass flow controller (Goal 4 step 4.8)
- [D70](../decisions.md): A lost bus faults every device, including one with no inputs
- [D150](../decisions.md): The demo tool's checks (Goal 13)
- [Goal 2 — Analog I/O and a terminal catalogue](../goals/goal-02-analog-io-and-catalogue.md)
- [Goal 4 — Operator application](../goals/goal-04-operator-application.md)
- [Goal 13 — System settings and check results](../goals/goal-13-system-settings-and-check-results.md)
