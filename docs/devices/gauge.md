<!-- Built by `cargo xtask device-docs` from the code, docs/devices/gauge.toml, and docs/devices/gauge.scenarios.toml. Do not edit it: change those and build again. -->

# Gauge

|  |  |
| --- | --- |
| In a device file | `type = "gauge"` |
| State machine | [crates/vc-device/src/gauge.rs](../../crates/vc-device/src/gauge.rs) |
| VacuumCore | 0.16.0 |
| [Assumptions](#assumptions) | approved 2026-12-23 |

## What it is

A pressure gauge with one analog output. VacuumCore turns its signal into a pressure, says whether that is within the gauge's range, and offers it to interlocks, behaviors, the screens, and the run files. It commands nothing, and it has no fault.

It stands for:

- A gauge or its controller that gives 0 to 10 V, linear in pressure, such as a capacitance manometer.
- A gauge or its controller that gives a voltage within 0 to 10 V that rises by a fixed number of volts for each decade of pressure, such as a wide-range gauge with a logarithmic output.

## Not a safety function

This document describes equipment protection and process correctness. It is
not a safety case. Nothing here protects people: that belongs in hardwired
interlocks and safety relays.

## Signals

Each is a key of the device file that names a signal of the bus file. Input and output
are as VacuumCore sees them. One signal belongs to one device.

| Key | Direction | Kind | Required | Meaning |
| --- | --- | --- | --- | --- |
| `input` | input | analog | yes | The analog input that reads the gauge's output. With `conversion = "log"` the bus file must scale it in V; with `"linear"` its scale must give the pressure itself, which is not checked. |

## Device-file keys

Beside the signals above, and the keys of every device: `name`, `system`, `type`, and
`[[device.interlock]]`.

| Key | Value | Required | Default | Meaning |
| --- | --- | --- | --- | --- |
| `conversion` | `"linear"`, `"log"` | no | `"linear"` | How the input becomes a pressure. `linear` takes the scaled input as the pressure. `log` takes it as volts: the pressure is 10 to the power of (volts - `offset_v`) / `volts_per_decade`. |
| `volts_per_decade` | number | with `conversion = "log"`; refused otherwise |  | How many volts the output rises when the pressure is ten times higher. It must be above zero, so an output that falls as the pressure rises cannot be used. |
| `offset_v` | number | with `conversion = "log"`; refused otherwise |  | The output at a pressure of 1 in the gauge's `unit`, in volts. It is not the output at zero pressure, and it changes with the unit: a curve given in mbar has another one in Torr. |
| `min` | number | yes |  | The lowest pressure the gauge can report, in its `unit`; below it the gauge is `under_range`. It must be above zero for a log conversion. It is not compared with what the input can carry. |
| `max` | number | yes |  | The highest pressure the gauge can report, in its `unit`; above it the gauge is `over_range`. It must be above `min`. It is not compared with what the input can carry. |
| `unit` | unit | no | the unit its signals are scaled in, or `Torr` | The unit the gauge's curve, or the scale of a linear one, is written in: Torr, mTorr, mbar, or Pa. It converts nothing. For a log conversion the default is always Torr; for a linear one it is the unit of the scale if that is a pressure, and Torr if not. |

From [tools/bench/gauge/devices.toml](../../tools/bench/gauge/devices.toml):

```toml
[[device]]
name = "g1"
type = "gauge"
input = "ai.ch2.value"
conversion = "log"
volts_per_decade = 1.0
offset_v = 6.0
min = 1e-4
max = 100.0
unit = "mbar"
```

## States

None is settled: an interlock's condition or a behavior compares its reading instead.

| State | Settled | Meaning |
| --- | --- | --- |
| `ok` | no | The input is valid and its pressure is from `min` to `max`, both included. It does not mean that the gauge works: see the assumptions. |
| `under_range` | no | The input is valid and its pressure is below `min`. The reading is held at `min`, and is `ok` again as soon as the pressure is in range. |
| `over_range` | no | The input is valid and its pressure is above `max`. The reading is held at `max`, and is `ok` again as soon as the pressure is in range. |
| `invalid` | no | There is no pressure: the terminal flags the input, the bus is lost, or no valid input has come yet since the start. It is listed under Alarms while it lasts, is not a fault, and ends by itself. |

```mermaid
stateDiagram-v2
    [*] --> invalid
    ok --> under_range : input
    ok --> over_range : input
    ok --> invalid : inputs invalid
    ok --> invalid : bus lost
    under_range --> ok : input
    over_range --> ok : input
    invalid --> ok : input
    invalid --> ok : inputs valid
    invalid --> ok : bus back
```

Drawn from the scenarios below. An edge that is not drawn is not shown by a scenario; it is
not proved impossible. An edge names the command given or the input that changed in the
cycle the state changed, or "time" when neither did, and the fault it leads to.

| From | To | On | Shown by |
| --- | --- | --- | --- |
| `ok` | `under_range` | input | `out_of_range`, `no_signal`, `linear` |
| `ok` | `over_range` | input | `out_of_range`, `linear` |
| `ok` | `invalid` | inputs invalid | `invalid_input` |
| `ok` | `invalid` | bus lost | `bus_lost` |
| `under_range` | `ok` | input | `out_of_range`, `linear` |
| `over_range` | `ok` | input | `out_of_range` |
| `invalid` | `ok` | input | `follows`, `out_of_range`, `invalid_input`, and 6 more |
| `invalid` | `ok` | inputs valid | `invalid_input`, `invalid_from_the_start` |
| `invalid` | `ok` | bus back | `bus_lost` |

## Commands

None: it only reads.

## Faults

None: it has no state that needs a Reset.

## Readings

For the run screen, a log shape, and a result, as `system.device.reading`.

| Reading | Title | Unit | What it is | Meaning |
| --- | --- | --- | --- | --- |
| `pressure` | Pressure | the device's | measurement | The pressure in the gauge's `unit`. Out of range it is the limit, `min` or `max`: the screens mark it with `<` or `>`, a run file does not. There is none while the gauge is `invalid`. When process data is missing for a cycle or two, too short for a lost bus, the last pressure stays. |

## Interlocks and trips

What an interlock of another device can require of this one: its reading `above` or `below` a value, in its unit.

## In behaviors and recipes

- A `command` node has nothing to send to it.
- A recipe parameter or a system setting can be an `above` or `below` it is compared with: `min` to `max`, in the device's unit.

## Scenarios

Each is run through the state machine alone, every 10 ms of bus time: no bus, no
simulator, and none of the scaling and interlocks the cyclic task adds. There is a row for
each cycle in which something changed, and one for the last. The inputs start at 0, or off,
and valid.

### `follows`

The input rises, and each `volts_per_decade` of it is a pressure ten times higher.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 3 |  | `ok` | 0.001 |  |
| 1000 | `input` 4 |  | `ok` | 0.01 |  |
| 2000 | `input` 6 |  | `ok` | 1 |  |
| 3000 | `input` 7 |  | `ok` | 10 |  |
| 4000 |  |  | `ok` | 10 |  |

### `out_of_range`

Beyond its range the gauge holds the limit it passed, and reads again by itself when it is back.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 3 |  | `ok` | 0.001 |  |
| 1000 | `input` 1.5 |  | `under_range` | 0.0001 |  |
| 2000 | `input` 1 |  | `under_range` | 0.0001 |  |
| 3000 | `input` 3 |  | `ok` | 0.001 |  |
| 4000 | `input` 9 |  | `over_range` | 100 |  |
| 5000 | `input` 7 |  | `ok` | 10 |  |
| 6000 |  |  | `ok` | 10 |  |

### `invalid_input`

An invalid input leaves no pressure at all, and the gauge reads again when it is valid, with no Reset.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 6 |  | `ok` | 1 |  |
| 1000 | inputs invalid |  | `invalid` | none |  |
| 2000 | inputs valid |  | `ok` | 1 |  |
| 3000 |  |  | `ok` | 1 |  |

### `invalid_from_the_start`

Until its first valid input the gauge has no pressure.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 6, inputs invalid |  | `invalid` | none |  |
| 1000 | inputs valid |  | `ok` | 1 |  |
| 2000 |  |  | `ok` | 1 |  |

### `bus_lost`

The bus is lost and comes back; the gauge reads again by itself.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 6 |  | `ok` | 1 |  |
| 1000 | bus lost |  | `invalid` | none |  |
| 2000 | bus back |  | `ok` | 1 |  |
| 3000 |  |  | `ok` | 1 |  |

### `all_off`

All off does nothing to a gauge.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 6 |  | `ok` | 1 |  |
| 1000 |  | `all_off` | `ok` | 1 |  |
| 2000 |  |  | `ok` | 1 |  |

### `one_cycle`

An input that jumps for one cycle is a pressure for that cycle.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 3 |  | `ok` | 0.001 |  |
| 1000 | `input` 7 |  | `ok` | 10 |  |
| 1010 | `input` 3 |  | `ok` | 0.001 |  |
| 2000 |  |  | `ok` | 0.001 |  |

### `no_signal`

A gauge that gives no signal, 0 V, reads as a pressure under its range.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 7 |  | `ok` | 10 |  |
| 1000 | `input` 0 |  | `under_range` | 0.0001 |  |
| 2000 |  |  | `under_range` | 0.0001 |  |

### `no_signal_in_range`

Where `min` is the pressure of 0 V, a gauge that gives no signal reads `ok`, at its lowest pressure.

With `min = 0.000001`.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 7 |  | `ok` | 10 |  |
| 1000 | `input` 0 |  | `ok` | 0.000001 |  |
| 2000 |  |  | `ok` | 0.000001 |  |

### `linear`

With a linear conversion the input is the pressure, and a gauge that gives no signal reads 0.

With `conversion = "linear"`, with `max = 1.0`, with `min = 0.0`, without `offset_v`, without `volts_per_decade`.

| t (ms) | Input | Command | State | `pressure` read | Fault |
| --- | --- | --- | --- | --- | --- |
| 0 | `input` 0.5 |  | `ok` | 0.5 |  |
| 1000 | `input` 0 |  | `ok` | 0 |  |
| 2000 | `input` -0.01 |  | `under_range` | 0 |  |
| 3000 | `input` 1 |  | `ok` | 1 |  |
| 4000 | `input` 1.01 |  | `over_range` | 1 |  |
| 5000 |  |  | `over_range` | 1 |  |

## Assumptions

What it takes to be true and cannot see for itself. An id is kept for good. One that is not
checked rests on the hardware, the wiring, or the process alone.

About the hardware:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| GAUGE-A1 | The gauge's signal is the pressure in the volume it is used for. One that has drifted, is dirty, is stuck, or is shut off from that volume by a valve reads wrong and looks healthy. | [goal-04](../goals/goal-04-operator-application.md) | **not checked.** The device has one input and nothing to compare it with. Only another gauge on the same volume shows it. |
| GAUGE-A2 | The output is one straight line over the whole range from `min` to `max`: in pressure for `linear`, in volts per decade for `log`. A gauge whose curve bends, or changes where it goes from one sensor to another, reads wrong there and is still `ok`. | [goal-02](../goals/goal-02-analog-io-and-catalogue.md), [goal-04](../goals/goal-04-operator-application.md), [D40](../decisions.md) | **not checked.** Two numbers describe the curve, and nothing measures it. |

About the wiring:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| GAUGE-A4 | A low signal is a low pressure. A gauge without its supply, or with a broken wire, that leaves the input at 0 V reads as its best vacuum: `under_range`, or `ok` where `min` is no higher than the pressure of 0 V, as it is for a linear gauge from 0. Either meets a condition that asks for a pressure `below` a value. | [D40](../decisions.md), [goal-06](../goals/goal-06-software-interlocks.md) | **not checked.** The input is valid, and 0 V is a value it may have. A gauge's own status output is not read. |
| GAUGE-A5 | `min` and `max` lie inside what the input can carry, with room to go past them. Where the input ends at `max`, as for a 0 to 10 V gauge read at 0 to 10 V, a gauge at the end of its scale is `ok` at `max` and never `over_range`, however high the pressure is. | [D40](../decisions.md), [D150](../decisions.md) | **not checked.** Neither is compared with the scale of the input. A device file with a range the signal can never reach, or never leave, is taken. |
| GAUGE-A6 | The scale in the bus file, `volts_per_decade`, and `offset_v` are those of the gauge on the line, as its signal arrives at the terminal. With wrong ones it shows another pressure, and that is `ok` as long as it is in range. | [goal-02](../goals/goal-02-analog-io-and-catalogue.md), [D40](../decisions.md) | **not checked.** Nothing reads the gauge's type. Of the numbers, only that `volts_per_decade` is above zero is checked. |
| GAUGE-A7 | `unit` is the unit the gauge's curve or scale is written in. A linear gauge scaled in mTorr with `unit = "Torr"` reads a thousand times too high, and one whose input is scaled in volts or in percent, with no `unit`, shows that number as Torr. | [D42](../decisions.md) | **not checked.** The unit of the scale is used only when `unit` is left out, and is never compared with it. The device file takes both mistakes. |

About the process:

| Id | Assumption | Source | Checked by |
| --- | --- | --- | --- |
| GAUGE-A3 | The gas is the one the gauge's curve is written for. A gauge whose signal depends on the gas reads another gas wrong, and a threshold on it is then at another pressure than the number says. | [D150](../decisions.md) | **not checked.** The device does not know which gas is in the volume, or which kind of sensor the gauge has. |
| GAUGE-A8 | After the terminal flagged the input as invalid, or the bus was lost, the reading can be used again as soon as the input is valid. The gauge then reads on by itself, with no Reset, and nothing in the device shows that there was a gap. | [D40](../decisions.md) | scenario [`invalid_input`](#invalid_input), scenario [`bus_lost`](#bus_lost), test [`a_lost_bus_makes_it_invalid_and_it_recovers_by_itself`](../../crates/vc-rt/tests/gauge.rs) |
| GAUGE-A9 | The signal is steady enough to be used as it is. There is no filter: a jump that lasts one cycle is the pressure for that cycle, also for a condition that is compared with it. | [goal-04](../goals/goal-04-operator-application.md), [goal-08](../goals/goal-08-interlock-trips.md) | **not checked.** Nothing judges how fast a pressure may change. The scenario `one_cycle` shows that a jump is taken as it is. |

## What it does not do

- It has no commands: it does not switch a gauge on or off, start its emission, degas it, or set its zero.
- It has no digital interface to the gauge, and no input for a gauge's own status or error output.
- It does not filter, average, or delay the reading. An interlock's `on_lost_delay_ms` delays a trip, and nothing else.
- It does not read a table of points, a curve that bends, or an output that falls as the pressure rises.
- It does not correct the reading for the gas or for temperature.
- It does not join two gauges into one reading, or compare one with another.
- Being out of range is no alarm and no fault. It is shown by the icon, and by the `<` or `>` at the number.
- Its state cannot be asked for by an interlock or a behavior, only its pressure: a gauge that is `under_range` meets a condition that has only a `below`.

## For the tool builder

- Take the curve from the gauge's manual, in the unit the manual gives it in, and put that unit in `unit`. For a log gauge, `offset_v` is the output at a pressure of 1 in that unit.
- For a linear gauge, scale the input in pressure in the bus file and leave `unit` out, so that the unit of the scale is used.
- Set `min` above the pressure that 0 V stands for, where the gauge allows it, so that a gauge without a signal is at least `under_range` and not `ok`.
- Where a condition asks for a pressure `below` a value and a dead gauge must not meet it, give the condition an `above` as well: `under_range` fails every `above`, and one just over `min` also fails a gauge that sits at `min`. The condition then also fails when the pressure is truly that low.
- Keep every `above` and `below` well between `min` and `max`. The device file takes one that is at a limit or outside them, and it may then never be met, or always.
- At the bench, put known voltages on the input, one of them past each end of the range, and compare the pressures with the manual's table. Then unplug the gauge, and see what it reads.

## Where it was decided

- [D40](../decisions.md): Pressure gauge (Goal 4 step 4.7)
- [D42](../decisions.md): Torr is the default pressure unit (Goal 4 step 4.7)
- [D150](../decisions.md): The demo tool's checks (Goal 13)
- [Goal 2 — Analog I/O and a terminal catalogue](../goals/goal-02-analog-io-and-catalogue.md)
- [Goal 4 — Operator application](../goals/goal-04-operator-application.md)
- [Goal 6 — Software interlocks](../goals/goal-06-software-interlocks.md)
- [Goal 8 — Interlock trips](../goals/goal-08-interlock-trips.md)
