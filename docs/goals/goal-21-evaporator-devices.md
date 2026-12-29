# Goal 21 — Evaporator devices: cryo pump, Geneva indexer, dome drive

Status: current. Written 2026-12-26 from the draft of 2026-12-24
(`goal-NN-evaporator-devices.md`, which this takes the place of), the user's
drawings of the SJ-26 evaporator, the manual of its temperature monitor, and
the user's answers of the same day. What the user has answered is under
"Answered" and in the last column of "To settle", all of it accepted. The
decisions are D201 to D216.

Written against the repository at 0.16.0 with Goal 20 done.

## Where this stands (for whoever picks it up)

- **Built, on the simulator and on the bench:** steps 21.1 to 21.9, and the
  documents of 21.10. What each criterion rests on is under "Acceptance
  criteria".
- **Waiting:** the version, 0.21.0, for 0.17.0 to 0.20.0; Goals 17, 18, and 19
  have steps open for the E5CC and for each other.
- **Timing:** the 30-minute pair by D216 was run on 2026-12-28, with Goal 22 in
  run B's program too, and is met (`docs/target-setup.md`, "The simulator
  window's goal on the target").
- **Not known until someone looks at the SJ-26:** questions 1 to 7. Each has a
  stand-in in `tools/evaporator` that says so, and is a value in a file, but
  for question 6: a high-vacuum valve with two coils would change the valve.
- **No real pump, crucible, or dome has been driven.** On the bench its wires
  play their sensors. A pass there and on the simulator shows the logic.
- **Changed on the way** from what is written below: one system in place of
  two, `park_dome` in place of `load`, no jog with the door open (D212), and the
  room inside the cryo pump (D213). Icons have a size of their own (D211).

## Outcome

1. **A kind, `cryo_pump`:** a compressor and a temperature. It is cold or it
   is not, and says so to interlocks and behaviors.
2. **A sensor curve as data:** a table of volts against kelvin in
   `catalog/`, which a cryo pump's temperature input can name.
3. **Regeneration as behaviors,** not inside the kind.
4. **A kind, `geneva_indexer`:** a motor that turns a Geneva mechanism one
   pocket for each turn of its input, an index sensor on that input, and
   sensors that give the pocket as a code. It is told a pocket and says
   when it is there.
5. **A kind, `rotation_drive`:** a drive with a speed and a sensor that
   pulses once a turn. It runs, stops, parks at its sensor, and says
   whether the dome turns.
6. **Simulator models** for all three, in three layers, with their faults
   in the table. A chamber can be pumped by a cryo pump in place of a
   turbo.
7. **A tool folder, `tools/evaporator/`,** on the simulator, with the
   signals of the SJ-26's drawings: vacuum and motion only.
8. **A document for each kind,** and a sheet for the tool.

## Not in this goal

The user, 2026-12-26: a later goal has these four.

- **The Simba e-beam power supply:** gun and high voltage on and off as
  momentary contacts, ready and on inputs, emission current and voltage.
- **The XTC/2 deposition controller,** and with it a deposition recipe.
- **The MKS 290 ion gauge:** degas, tube select, its status input.
- **The substrate heater** (an Omega controller that stands alone, and a
  contactor).

And:

- The thermocouple gauges' own curve (Hastings DV-23 through a Denton
  controller). On the simulator the tool's gauges are of the kind there is.
- The MFCs and gas valves of the SJ-26; they are kinds there are.
- A cryo pump's own controller on a serial line; several pumps on one
  compressor.
- An indexer of another build: a servo axis, a stepper, a drive with select
  lines. The name `geneva_indexer` leaves them room (the user, 2026-12-26).
- A dome that turns both ways, planetary motion, a tilt.
- A valve with two coils, if the SJ-26's high-vacuum valve is one (question
  6). It would be a change to a kind there is.
- The SJ-26's real bus file and a run on the tool (A7).

None of these kinds is a safety function. An evaporator's high voltage and
its hot source are made safe for people by hardware; the SJ-26 has
interlock contacts for vacuum, water, and the tank wired to the supply
itself (drawing 15), and VacuumCore is not in that chain.

## The hardware

The SJ-26, from the user's own drawings ("SJ-26 Drawings 7-20", 2016 to
2017; the user wired it and drew them, and says they should be close). The
drawings are the user's and are not in the repository.

| What | Where it is drawn | What VacuumCore reaches |
|---|---|---|
| Cryo compressor, Helix 9600 | 01, 04 | A three-phase contactor, from EL2008 108x01 through a relay. No contact back |
| Cryo temperature, LakeShore DRC-80, sensor A | 16 | The monitor socket's pins A and B on EL3064 102x03: the sensor's voltage, 0 to 2.5 V |
| Backing pump | 01, 04 | A contactor, from 108x00 |
| Valves by air: Regen, Hi Vac (two lines), Aux, Shutter 1 | 05, 07 | 108x05 to 109x01, to an MKS manifold |
| Valves by solenoid: Foreline Purge, Cryo Purge, Rough | 09 | 110x00 to 110x02, each through a relay |
| Switches: Water Ok, Tank Ok, At Atmo, Door Closed | 09 | EL1008 105x00 to 105x04 |
| Crucible motor | 11 | Crucible On, 110x04: a relay in the mains of a Q Con C-10PN-4A. Forward/Rev, 110x05: a relay at the motor |
| Crucible sensors | 11 | Index, 105x06; Bit 1 to Bit 3, 105x07 to 106x01 |
| Dome drive, Nova B&B SH 125 | 01, 04, 12 | Its mains contactor, 108x03. Speed, EL4002 104x00, 0 to 10 V, made 1 to 5 V by a converter. Forward/Rev, 110x06. Prox, 106x02 |
| The bus | 18 | EK1100, 3 × EL3064, EL4104, EL4002, 3 × EL1008, 4 × EL2008, 2 × EL2624. Every one is in `catalog/` |

What the user added, 2026-12-26:

- The crucible and the dome share a 20 A breaker. Contactor 108x03 is the
  dome's alone.
- The indexer is a Geneva mechanism with a geared synchronous motor on its
  input. The index sensor is on the input, which takes about 5 s a turn.
  There are 6 pockets, and the three sensors show which one it is on.
- The dome's prox gives one pulse a turn.

Where the drawings disagree, to be looked at on the tool:

- Drawing 20 names terminal 0101 "Cryo Pump" and 0102 "Backing Pump".
  Drawings 01 and 04 have them the other way round.
- Drawing 10 says the analog output terminal 103 is an EL4004; drawing 18
  says EL4104.
- Drawing 16 has "Temp −" on pin A and "Temp +" on pin B, with a note that
  the two may be swapped. By the manual, A is the signal and B its ground.

Public documents to list in step 21.1: the manuals of the Helix 9600, the
Q Con C-10PN-4A, and the Nova B&B SH 125, where they can be had. The
DRC-80's manual is the user's own copy (`DRC-80_Manual.pdf`).

### The temperature

The DRC-80's monitor socket has two outputs (its manual, figure 3.2 and
section 3.4). Pin A is the voltage of the sensor on display, 0 to 2.5 V,
and every unit has it. Pin C is a temperature at 10 mV/K, and only a unit
with the option 8025 has it. The SJ-26 is wired to pin A.

So the input is a silicon diode's voltage, which rises as it gets colder
and is not a straight line. From the manual's table for the DT-500DRC
sensor (curve E1):

| K | V |
|---|---|
| 300 | 0.376 |
| 77.35 | 0.985 |
| 30 | 1.108 |
| 20 | 1.492 |
| 15 | 1.839 |
| 10 | 2.125 |

- **It is good where it counts.** Near 20 K the curve is about 80 mV/K.
  An EL3064 counts in steps of about 2.4 mV, so a step is a few hundredths
  of a kelvin. Above 30 K the curve is about 2.5 mV/K and a step is about
  1 K, which is enough to watch a warm-up.
- **A wire that is off reads 0 V, which is hotter than the table's end.**
  It is then not cold, and not valid. That is the right way round.
- **The monitor shows the sensor chosen on its front panel.** If someone
  presses B, VacuumCore reads another sensor, or none. An assumption of
  the kind.
- **Which curve the unit has** is on the unit, not in the drawings. The
  manual says units for the United States have curve D and export units
  curve E, and prints both tables. The unit's PROM U13 says which: "Version
  4" is D and "Version 5" is E (section 3.3). At the same volts the two are
  about 1 K apart near 20 K. Question 2.

**A modern unit in its place** (the user's question). Lake Shore's Model
211 is its single-input monitor of today: it reads silicon diodes, and has
one output of 0 to 10 V or 4 to 20 mA that follows the temperature, as well
as alarms, relays, and a serial interface. With one, the input is a
straight line and needs no curve. The Model 218 is the same with eight
inputs. Whether a 211 can be given the curve of the old DT-500 sensor in
the pump, or the sensor has to be changed too, is to ask Lake Shore. Until
then the curve below is what makes the DRC-80 usable as it is wired.

## Answered

By the user, 2026-12-26. To be written as decisions in step 21.1.

| # | Question | Answer |
|---|---|---|
| A1 | The compressor and All off | The compressor is an output like any other. All off, a lost bus, and any exit stop it |
| A2 | The drawings | Close to the tool; made by the user in 2016 and 2017 |
| A3 | The indexer | A Geneva mechanism, 6 pockets, an index sensor on the input, three sensors for the pocket. Stop when the index comes on; it is slow enough that coasting is no worry |
| A4 | The indexer's name | One that says what it is, to leave room for other builds |
| A5 | The dome | One pulse a turn. No reverse. Stopping at the sensor is wanted. A jog to load is a behavior that runs it for a short time |
| A6 | What is left out | The Simba, the XTC/2, the MKS 290, and the substrate heater are a later goal |
| A7 | The tool folder | A simulated evaporator laid out like the SJ-26 |
| A8 | The valves | Regen: from the cryo pump to the backing pump, to pump the cryo down in a regeneration. Cryo Purge: a nitrogen line into the cryo pump, used in a regeneration. Rough: straight from the chamber to the backing pump. Foreline Purge: nitrogen into the foreline |
| A10 | The backing pump | It is left running all the time, so that it does not go through warm and cold. It is no device in this goal, and there is no foreline system |
| A11 | Foreline Purge | Left alone: it was wired because the hardware was there, and may not be needed |
| A12 | The vent | There is a vent valve, probably on 109x02; the user is checking |
| A13 | The cryo's rate of rise | A thermocouple gauge is good enough |
| A9 | The gauges | Thermocouple gauges on the foreline and on the back of the cryo pump, before the Regen valve |

## First questions

For the user. Questions 1 to 4, 6, and 7 need a look at the tool.

**None of them holds up a kind.** The tool folder is simulated (A7), so
each answer is a value in a file, or one line of an assumption: the
pocket codes, the curve's letter, the dome's speeds, the vent's output.
Until it is answered the file has a stand-in that says so. The last
column says what waits. Two answers could change more than a file: a
high-vacuum valve with two coils (question 6), which is outside this goal
either way, and a prox that is on at the load position (question 3), which
only tightens what `parked` means.

| # | Question | Why it matters |
|---|---|---|
| 1 | Which code do Bit 1 to Bit 3 give at each of the 6 pockets? What do they give between pockets? Is a sensor on at metal or at a gap? | The indexer's `codes` table, and which codes mean "nowhere" |
| 2 | Which sensor curve does the DRC-80 have (D or E; PROM U13 is marked Version 4 or Version 5), and which sensor is in the pump? What does its display say at room temperature and cold, beside the voltage on pins A and B? | The curve file, and the bench check of it |
| 3 | The dome: what is its slowest and its fastest speed in use, in turns a minute, and at what speed output? Is the prox on while the dome rests at the load position, or only passed? How far does the dome coast? *The user, 2026-12-27: to be checked; hardly faster than 60 a minute. A little past the prox is fine* | `turn_timeout_ms`, the unit of the speed, and what `parked` can mean |
| 4 | Which way does the crucible turn with Forward/Rev off, and do the pocket numbers go up that way? May it turn either way to take the shorter path? *Not known yet (the user, 2026-12-27): a key, `forward_counts`* | The indexer's direction |
| 5 | What is Aux Valve for? Which of the four thermocouple gauges is where (two are answered: foreline, cryo)? | The tool folder's signals |
| 6 | Hi Vac has two lines (108x07 and 109x00). Two coils of one valve, open and close? The user is checking | A valve has one output today |
| 7 | Is the vent valve on 109x02 (drawn as a spare)? The user is checking | One line of the tool folder's device file |
| 8 | Does the Helix 9600 need a least time off before it is started again? *No (the user, 2026-12-27)* | A key of the cryo pump |
| 9 | Must anything be off while the crucible turns, before there is a beam to name? *Nothing for now (the user, 2026-12-27)* | The indexer's interlocks in the tool folder |

## Design for this goal

### Where things live

```
crates/vc-device        + cryo_pump.rs, geneva_indexer.rs, rotation_drive.rs
crates/vc-api           + the three kinds; a condition on an indexer's
                          position
crates/vc-config        + their device-file keys; curve files; `[sim]`
                          sections
crates/vc-sim           + the three models and their faults
catalog/lakeshore       new: two sensor curves
apps/                   + three icons and trays
tools/evaporator        new: the tool folder
tools/bench/…           new: a set-up for each kind
docs/devices            + three documents; docs/tools + one sheet
```

### Words

| Word | Meaning |
|---|---|
| Cold | At or below the temperature at which the pump pumps (about 20 K) |
| Regeneration | Warming the pump to drive out what it has frozen, pumping that away, and cooling again |
| High-vacuum valve | The valve between the chamber and the cryo pump |
| Pocket | One place of the crucible; pockets are numbered from 1 |
| Geneva mechanism | A drive whose output moves one place for each turn of its input, and is locked in between |
| Index | The sensor on the Geneva's input. On: the input is at rest and the output is locked in a pocket |
| Code | What the pocket sensors read together, as a number |
| Dome | The holder the substrates sit on, turned during deposition |
| Parked | The dome stopped at its once-a-turn sensor |

### The cryo pump (`cryo_pump`)

| Key | Direction | Kind | Required | Meaning |
|---|---|---|---|---|
| `compressor` | output | digital | yes | Runs the compressor |
| `temperature` | input | analog | yes | The cold head, as kelvin or as a sensor's volts |
| `curve` | | a name | no | A curve file in `catalog/`. With it, `temperature` is in volts |
| `running_input` | input | digital | no | On while the compressor runs. The SJ-26 has none |

| Command | What it does |
|---|---|
| `cryo.start` | Runs the compressor |
| `cryo.stop` | Stops it |
| `cryo.reset` | Clears a fault. A compressor that still runs is left running, and the pump is `cooling` with a new time; otherwise it is `off` |

| State | Settled | Meaning |
|---|---|---|
| `off` | yes | The compressor is off. The temperature is read and not judged |
| `cooling` | no | The compressor runs and the pump is not yet cold |
| `cold` | yes | The compressor runs and the temperature is at or below `cold_below_k` |
| `fault` | no | It did not get cold, did not stay cold, or an input cannot be believed |

| Fault | When |
|---|---|
| `cooldown_timeout` | Not cold after `cooldown_timeout_ms` from Start |
| `warm` | In `cold`, the temperature is above `warm_above_k` for longer than `warm_ms` |
| `compressor_lost` | With `running_input`: it is off while the output is on, past the filter |
| `io_invalid` | The temperature is not valid, or its volts are off the curve |

- **What stops it (A1).** All off, a lost bus, and any exit stop the
  compressor, and the pump starts to warm. The kind's document says so as
  an assumption, with what a warm pump costs.
- Its other keys: `cooldown_timeout_ms`, `warm_ms`, and `input_filter_ms`,
  0.5 s by default, in which a compressor's contactor has to close.
- **It starts `off`,** as every kind does. After a restart of the program a
  pump that was cold is off, and someone starts it again; it is `cold` at
  once if it still is.
- `on_fault`: `hold` or `off`, default `hold`. A pump that is `warm` is not
  helped by stopping its compressor.
- **Reset does not stop a compressor that runs** (the user, 2026-12-26).
  Every other kind is off after a Reset. Here that would warm the pump, and
  so would each Retry of a held behavior.
- **No least time off** (question 8: none is needed): an assumption of the
  kind's document, and a key later if the compressor needs one.
- `cold_below_k` and `warm_above_k` are two numbers so that a pump at the
  edge does not go in and out of `cold`.
- **Interlocks.** `cryo.start` can be interlocked; `cryo.stop` and
  `cryo.reset` never. A condition may require `off` or `cold`. `on_lost`
  may send `cryo.stop`. The temperature takes part through Goal 17's
  conditions, in the kind's own unit: see "To settle", row 5.
- **Readings:** the temperature, in K.
- **A time-out in hours.** A cool-down takes one to three hours. The device
  file's milliseconds carry that.

### The sensor curve

A file of points, from a public manual that the file names with its page,
as an instrument's file is (D176 and after):

```toml
# catalog/lakeshore/dt-500-drc-e1.toml
name = "DT-500DRC-E1"
description = "Lake Shore DT-500DRC silicon diode, curve E1"
source = "Lake Shore DRC-80 manual, table 3.2, pages 10 to 12"
unit = "K"
curve = [             # volts, kelvin; volts falling
  [2.5364, 4.0],
  [1.4922, 20.0],
  # …
  [0.2893, 330.0],
]
```

- A device names it by its `name`, as a bus file names a terminal's type.
  Both of the manual's curves are in `catalog/`, D and E1.
- Between two points the value is on the straight line between them. Off
  either end it is not valid: nothing is carried on past the table.
- The table is loaded before the cyclic task starts. A reading is a search
  in a fixed array: no allocation.
- Refused by name: fewer than two points, volts not falling all the way,
  a point that is not a finite number.
- The simulator uses the same file the other way, to give the volts of its
  true temperature.
- It belongs to the cryo pump in this goal. Whether a gauge may name one
  too (the SJ-26's thermocouple gauges) is for the goal that needs it.

### Regeneration

Behaviors of the system the pump belongs to, with devices of kinds there
are, named as on the SJ-26 (A8, A9). A sketch of `regenerate`:

1. Close the high-vacuum valve. Stop the compressor.
2. Open Cryo Purge; wait until the temperature is above a setting.
3. Close Cryo Purge; open Regen; wait until the cryo's gauge is below a
   setting.
4. Close Regen; a counting wait; check the rate of rise on the cryo's
   gauge against a setting, as the demo's `leak_check` does (Goal 13).
5. Start the compressor; wait for `cold`.

- **Regen and Rough share the backing pump.** They are never open together,
  by an interlock on each, as the demo's roughing and foreline valves are
  (D89). So a chamber cannot be roughed while the cryo is pumped down.
- **The backing pump always runs (A10).** It is no device, as the demo's
  roughing pump is none, and in the simulator it always runs. On the SJ-26
  its contactor is on an output (108x00), which All off would switch off:
  what to do about that is for the goal that puts VacuumCore on the tool.
- **Foreline Purge** is given to no device (A11).
- The rate of rise is read on the cryo's thermocouple gauge (A13).

Its settings are system settings. It is sequencing, and goes through the
interlocks like any behavior. A cryo pump's relief valve is hardware.

### The Geneva indexer (`geneva_indexer`)

The first kind in which VacuumCore itself ends a move: it switches a motor
off when a sensor comes on. One turn of the input is one pocket, so a move
is a count of index pulses, and the code says whether the count was right.

| Key | Direction | Kind | Required | Meaning |
|---|---|---|---|---|
| `run` | output | digital | yes | Runs the motor |
| `reverse` | output | digital | no | On: the motor turns the other way |
| `index_input` | input | digital | yes | On when the input is at rest in a pocket |
| `position_inputs` | inputs | digital, a list | yes | The pocket sensors, lowest bit first |
| `codes` | | whole numbers, a list | yes | The code of pocket 1, pocket 2, …; its length is the number of pockets |
| `step_timeout_ms` | | a time | yes | The longest one pocket may take |
| `forward_counts` | | `up` or `down` | no, `up` | How the pocket numbers go while the motor turns forward (question 4) |
| `leave_ms` | | a time | no | The longest the index may stay on after the motor starts |
| `reverse_wait_ms` | | a time | with `reverse` | How long the motor is off before and after `reverse` changes |
| `shortest` | | yes or no | with `reverse` | Go the shorter way round. Without it, always forward |

For the SJ-26: `codes` has 6 entries, of the 8 that three sensors can
give (question 1); `step_timeout_ms` is some seconds over the 5 s of a
turn.

| Command | Value | What it does |
|---|---|---|
| `geneva.go` | 1 to the number of pockets, whole | Goes to that pocket |
| `geneva.stop` | | Stops the motor where it is |
| `geneva.reset` | | Clears a fault |

| State | Settled | Meaning |
|---|---|---|
| `at_position` | yes | The motor is off, the index is on, and the code is a pocket's |
| `moving` | no | The motor runs towards a pocket |
| `unknown` | no | The motor is off and the index is off: it is between pockets |
| `fault` | no | A move did not end as counted, or the sensors cannot be believed |

A move, step by step:

1. With `reverse`: the way is chosen, `reverse` is set with the motor off,
   and `reverse_wait_ms` passes.
2. `run` goes on. The index goes off within `leave_ms`.
3. Each time the index comes on, one pocket is counted and the code is
   read. If it is the wanted pocket's, `run` goes off in that cycle. If it
   is the next pocket's on the way, the motor runs on. Anything else is a
   fault.
4. With the motor off, the index must still be on after the filter. Then
   it is `at_position`.

| Fault | When |
|---|---|
| `move_timeout` | The index did not go off in `leave_ms`, or did not come on in `step_timeout_ms` |
| `wrong_position` | At an index, the code is a pocket's, and not the one the count says |
| `no_position` | At an index, the code is no pocket's |
| `overran` | The motor was switched off, and within `step_timeout_ms` the index went off again |
| `position_lost` | In `at_position`, the index goes off or the code changes, past the filter |
| `io_invalid` | An input is not valid in a move, or the bus is lost |

- **At the start** nothing moves. The state is what the inputs show:
  `at_position` with the pocket of the code, `unknown` with the index off,
  `fault` (`no_position`) with the index on and a code that is no
  pocket's.
- **From `unknown`,** `geneva.go` runs forward to the next index first,
  reads where it is, and goes on from there. So All off or a stop in the
  middle of a move needs no command of its own to recover.
- **Every fault, All off, and a lost bus switch `run` off.** A Geneva
  holds where it is left. `on_fault` has no other choice.
- **The code is read only at an index.** Between pockets the sensors
  change, and what they give there means nothing.
- **A value that is a whole number.** `geneva.go` refuses 2.5, 0, and 7;
  it is the first value command that is a count.
- **A new condition form:** `{ device = "crucible", position = 3 }`, for
  an interlock or a behavior that needs a certain pocket. It holds only in
  `at_position`.
- **Interlocks, to agree as tables in step 0.** `geneva.go` can be
  interlocked (the beam off before it turns, in the goal that has a beam).
  `geneva.stop` and `geneva.reset` never. A condition may require
  `at_position`, or a position. `on_lost` may send `geneva.stop`.
- **Readings:** the pocket wanted (a setpoint) and the pocket it is at; no
  value while it is not `at_position`.
- **Recipes:** the pocket is a value place, so a recipe step names a pocket
  and the recipe's check knows how many there are.
- **Abort and hold:** an abort lets the move end (the user, 2026-12-27,
  D209). `geneva.stop` is there for a behavior that wants it at once.
- **The cycle.** The motor is switched off in the cycle the index is seen.
  At 5 s a turn, a cycle and a relay's time are a small part of a degree
  of the input (A3). The kind's document gives the fastest input it is
  good for, as an assumption.

### The dome drive (`rotation_drive`)

| Key | Direction | Kind | Required | Meaning |
|---|---|---|---|---|
| `speed` | output | analog | yes | The speed to run at; zero is stopped |
| `turn_input` | input | digital | yes | On once a turn |
| `min_speed` | | a number | yes | The lowest speed at which the drive turns |
| `start_timeout_ms` | | a time | yes | The longest from Start to the first pulse |
| `turn_timeout_ms` | | a time | yes | The longest between two pulses at `min_speed` |
| `stop_ms` | | a time | yes | How long the dome takes to stand still |
| `park_speed` | | a number | no | The speed it parks at. With it, `drive.park` is there |

On the SJ-26 the speed output is made 1 to 5 V by a converter, and the
drawing notes that the drive runs from 1.5 V to 5 V. So it stands still
below 1.25 V at the terminal and at 0 V for certain, and `min_speed` is
what 1.25 V is in the output's unit. The unit is the bus file's, as for
every analog signal: turns a minute once the speeds are measured (question
3), percent until then.

The drive's mains contactor (108x03) is a `contactor` device of its own.
The two are tied by interlocks in the device file, as a heater's are
(D177): `drive.start` needs the contactor `on`, and the drive is stopped
when that is lost. The Forward/Rev output (110x06) is given to no device
and stays off (A5).

| Command | Value | What it does |
|---|---|---|
| `drive.start` | a speed, `min_speed` to the output's full scale | Runs at that speed; while running, changes it |
| `drive.stop` | | Speed zero |
| `drive.park` | | Runs at `park_speed` to the next pulse, or the one after when it was turning, then speed zero |
| `drive.reset` | | Clears a fault |

| State | Settled | Meaning |
|---|---|---|
| `stopped` | yes | The speed is zero and `stop_ms` is over |
| `starting` | no | A speed is set and no pulse has been seen yet |
| `running` | yes | A speed is set and pulses come in time |
| `stopping` | no | The speed is zero and `stop_ms` is not over |
| `parking` | no | It runs at `park_speed` towards the next pulse |
| `parked` | yes | It was stopped at a pulse, and `stop_ms` is over |
| `fault` | no | It did not start turning, stopped turning, or an input cannot be believed |

| Fault | When |
|---|---|
| `start_timeout` | No pulse after `start_timeout_ms` |
| `stalled` | In `running` or `parking`, no pulse for longer than the time a turn may take |
| `turns_when_stopped` | In `stopped` or `parked`, pulses go on coming |
| `invalid_input` | An input is not valid |

- **A pulse is new.** Every digital input so far is judged by its level.
  `turn_input` is judged by when it last came on, which the state machine
  counts in bus time with nothing new in the task. A pulse shorter than a
  cycle is missed: the document says how long the sensor must be on, as an
  assumption, and a test runs at that.
- **The time a turn may take** follows the speed: `turn_timeout_ms` at
  `min_speed`, and less in proportion at a higher one, with a floor. To
  settled in step 0: this, with a floor of a second (D210).
- **`parked` says where it was stopped, not where it is.** The dome coasts.
  Whether the sensor is still on at rest is question 3; if it is, `parked`
  can require it.
- **A jog** is a behavior: `drive.start`, a `wait`, `drive.stop` (A5).
- **Every fault, All off, and a lost bus set the speed to zero.**
- **Interlocks, to agree as tables in step 0.** `drive.start` and
  `drive.park` can be interlocked; `drive.stop` and `drive.reset` never. A
  condition may require `stopped`, `parked`, or `running` (a vent or a
  door that needs the dome still). `on_lost` may send `drive.stop`; never
  `drive.park`, which switches an output on (D95).
- **Readings:** the speed set (a setpoint), and the speed measured from the
  time between the last two pulses, in turns a minute.
- **Abort and hold:** the dome goes on turning through a hold and stops on an
  abort (the user, 2026-12-27, D210).

### The simulator

Each in the three layers (D187). The sections are proposals; step 0 of
each kind shows the user its rows of the fault table before they are
built.

```toml
[sim.chamber.cryo]            # in place of [sim.chamber.turbo]
compressor = "do_108.ch2"
temperature = "ai_102.ch4"
# running_input = "…"         # its contact, if it has one
curve = "DT-500DRC-E1"
valve = "do_108.ch8"          # the high-vacuum valve
speed = 1500.0                # l/s when cold
cold_k = 15.0
warm_k = 290.0
cooldown_s = 60.0             # shortened, as the demo's pump down is
warmup_s = 120.0
pumps_below_k = 20.0

[[sim.geneva]]
run = "do_110.ch5"
reverse = "do_110.ch6"
index_input = "di_105.ch7"
position_inputs = ["di_105.ch8", "di_106.ch1", "di_106.ch2"]
codes = [1, 2, 3, 4, 5, 6]    # until question 1 is answered
turn_ms = 5000                # one turn of the input
index_deg = 20.0              # how much of a turn the index is on for

[[sim.drive]]
speed = "ao_104.ch1"
turn_input = "di_106.ch3"
runs_above = 1.25             # in the output's unit
full_speed_rpm = 20.0
start_ms = 2000
stop_ms = 3000
pulse_deg = 10.0
```

- **Cryo:** the temperature falls towards `cold_k` while the compressor
  runs and rises towards `warm_k` while it does not, each at an even rate. It pumps the chamber
  at `speed` while it is below `pumps_below_k` and its valve is off its
  seat. A warm pump gives back nothing in this goal: no gas burst, no
  capacity.
- **Geneva:** the input's angle moves while the motor runs. The pocket
  changes in the middle of a turn. The index is on near the rest angle, and
  the sensors give the pocket's code there and something else in between.
- **Drive:** a speed that follows the output with a lag, and an angle; the
  sensor is on for `pulse_deg` of each turn.

| Model | Fault | Layer | What it does |
|---|---|---|---|
| Cryo | `compressor_off` | actuation | The compressor does not run, whatever its output |
| Cryo | `saturated` | physics | It is cold and pumps at that share of its speed, 0 to 1 |
| Cryo | `heat_load` | physics | It settles that many K warmer |
| Cryo | temperature `dead`, `frozen` | sensing | As a gauge's |
| Geneva | `motor_dead` | actuation | The motor does not turn |
| Geneva | `runs_on` | actuation | The motor does not stop when `run` goes off (a welded relay) |
| Geneva | `no_reverse` | actuation | It turns forward whatever `reverse` says |
| Geneva | index `dead`, `frozen` | sensing | The index does not come on, or does not change |
| Geneva | bit `dead`, `frozen` | sensing | One pocket sensor, by its input |
| Drive | `stalled` | actuation | A speed is set and the dome does not turn |
| Drive | `runs_on` | actuation | The dome turns with the speed at zero |
| Drive | sensor `dead`, `frozen` | sensing | The dome turns and the input does not pulse |

### The tool folder

`tools/evaporator/`, built in, on the simulator. Its bus file has the
terminals of drawing 18 in their order, and its signals are those of the
drawings, so that the device file is one the SJ-26 could start from. What
the drawings have and this goal does not model (the supply, the deposition
controller, the ion gauge, the MFCs) is left as signals that no device
takes.

*As built (D212):* one system, `chamber`, with all of it and no tool
behavior, and `load` is `chamber.park_dome`. What was planned:

- **Systems:** `chamber` (Rough, the high-vacuum valve, its gauge, the
  crucible, the dome's contactor and drive, the shutter, and the
  vent valve) and `cryo` (the pump, Cryo Purge, Regen, its gauge).
  The foreline's gauge is in `cryo`. There is no foreline system (A10).
- **Behaviors:** `chamber.pump_down`, `chamber.vent`, `chamber.load` (park
  the dome); `cryo.cool_down`, `cryo.regenerate`; a tool behavior that
  pumps down only with the cryo `cold`.
- **Interlocks, shown to the user as tables:** the high-vacuum valve opens
  only with the pump `cold` and the chamber below a crossover pressure,
  and closes when either is lost; Rough and the high-vacuum valve never
  open together; Rough and Regen never open together; Cryo Purge only with the high-vacuum valve closed;
  the dome runs only with its contactor on and the door closed.
- A layout, a run screen, and its sheet in `docs/tools/`.

It is the second tool with a chamber, so it is the first test that the
simulator is not made for the RIE alone.

### Files that change

- The device file gains three `type` words; the bus file gains three
  `[sim]` sections; behaviors and interlocks gain the condition
  `position`; `catalog/` gains a kind of file, the curve.
- New: `tools/evaporator`, three bench set-ups, three documents.
- No shipped file changes its meaning.

### Tests

As the add-device skill lists for every kind, three times. And:

- **The curve:** each point of the file gives its own temperature; a value
  between two points; a value off each end is not valid; each bad file is
  refused by name.
- **A whole number:** `geneva.go` with 2.5, 0, and 7, each refused with the
  reason.
- **The Geneva:** every pocket from every pocket, both ways round; a start
  between pockets; a stop in a move and a go after it; each fault of its
  table from a fault of the plant.
- **The pulse:** a dome that turns, one that stops, a sensor stuck on and
  stuck off, a pulse of two cycles at the highest speed.
- **Park:** from `running` and from `stopped`; refused without
  `park_speed`.
- **The simulator:** a chamber on a cryo pump reaches its base only with
  the pump cold and its valve open; each fault of the table.
- **The tool folder:** every behavior ends as written on the simulator;
  `regenerate` from cold to cold; the high-vacuum valve closes when the
  pump is made `warm`.

## Steps

- [ ] **21.1 The answers, the decisions, the roadmap, this document.**
  *Check:* the user has accepted or changed each row of "To settle"; "First
  questions" 5 to 9 have answers; the decisions are written from D201;
  `ROADMAP.md` names Goal 21 and `goal-NN-evaporator-devices.md` is gone.
  *Result (2026-12-26):* all but the questions. Every row is accepted, and
  D201 to D206 are written. Question 8 is answered "not known". Questions 5,
  6, 7, and 9 are open; they are lines of the tool folder's files (21.8).
- [x] **21.2 The curve file and the cryo pump:** the skill's step 0, then
  the state machine, API, device file, and task.
  *Check:* question 2 is answered, or the file says which curve it is and
  that the unit's has not been checked.
  *Result (2026-12-26):* both curves of the manual are in `catalog/`, each
  saying that it has not been checked on a real unit. The kind runs in the
  task and takes part in interlocks, trips, behaviors, and recipes. Until
  21.4 it has a valve's icon and no document, so `cargo xtask ci` stops at
  the device documents and two tests of `xtask` fail for the same reason.
- [x] **21.3 The cryo pump in the simulator,** and its faults.
  *Result (2026-12-26):* D207. Each fault does what the table says, and the
  device shows what it was expected to; a trip closes the high-vacuum valve
  when the pump is no longer `cold`. The simulated chamber of the tests is
  `CRYO_CHAMBER_BUS`, until the tool folder has one (21.8).
  *Finding, not fixed:* a pump whose input is in kelvin, with no `curve`,
  reads 0 K from a wire that is off, and 0 K is cold. With a curve 0 V is off
  the table and is `io_invalid`. The SJ-26 has a curve. Settled in 21.4
  (D208): a reading below 1 K is no temperature.
- [x] **21.4 The cryo pump on screen, its bench set-up, its document.**
  *Check:* the user looks at it and approves its assumptions. (The goal can
  be cut here.)
  *Result (2026-12-27), looked at and approved by the user:* D208. The SJ-26's
  pump has a relief valve of its own, a small poppet valve (CRYO-A12). The
  icon after OTC_Icons, its times in minutes and hours, `tools/bench/cryo`
  (on the simulator a chamber on a cryo pump, with its faults), and
  `docs/devices/cryo_pump.md`, with 20 scenarios and 13 assumptions. A
  cool-down time-out that is too short is not refused: assumption CRYO-A7.
- [x] **21.5 The Geneva indexer:** step 0, the whole-number value, the
  `position` condition, the kind through every layer.
  *Check:* question 4 is answered. `codes` may wait for question 1: it is
  only a line of a device file.
  *Result (2026-12-27):* D209. Question 4 is a key of the device file until
  the user has looked at the tool. Every pocket is reached from every other,
  forward only, and both ways; each fault of the simulated one does what its
  row says, and the device says what it was expected to. It has a valve's icon
  and no document until 21.6, so `cargo xtask ci` stops at the documents.
- [x] **21.6 The Geneva indexer on screen, its bench set-up, its
  document.** On the bench the relays play the sensors.
  *Result (2026-12-27), looked at and approved by the user:* the icon
  after the OTC_Icons crucible, with the pocket's number; a pocket in the
  condition editor; `tools/bench/geneva`, on the simulator a crucible of six
  pockets with its faults; `docs/devices/geneva_indexer.md`, with 21 scenarios
  and 12 assumptions. A scenario file can wire a list of inputs, and a tool's
  sheet has a row for each. The codes and the direction are stand-ins until
  questions 1 and 4 are answered.
- [x] **21.7 The dome drive:** step 0, the pulse, park, the kind through
  every layer, on screen, its bench set-up, its document.
  *Check:* question 3 is answered.
  *Result (2026-12-27), looked at and approved by the user:* D210. It
  starts, runs, parks a few degrees past its sensor from any speed, and says of
  each fault of the simulated dome what it was expected to. The icon after the
  OTC_Icons dome; `tools/bench/drive`, on the simulator a dome;
  `docs/devices/rotation_drive.md`, with 17 scenarios and 11 assumptions. The
  speeds are stand-ins, 60 turns a minute at 10 V, until question 3 is
  answered.
  *Added (2026-12-27), asked for by the user:* an icon may have a size of its
  own in the layout, in cells (D211), so that the dome is as wide as its
  chamber. `tools/bench/drive/layout.json` shows one.
- [x] **21.8 The tool folder:** bus, devices, interlocks, behaviors,
  layout, run screen, sheet.
  *Check:* the user runs `pump_down`, `regenerate`, `vent`, and `load` on
  the simulator, sends the crucible to each pocket, and sets
  `compressor_off` at high vacuum.
  *Result (2026-12-27), looked at and approved by the user:* D212, with the
  interlocks as approved. `crates/vc-rt/tests/evaporator.rs` runs every
  behavior on the simulator and tries every interlock. Changed by the user the
  same day: one system in place of two, with no tool behavior, and `load` is
  `park_dome`, which may run under vacuum; and a cold pump pumps out its own
  inside, which the gauge on the Regen port reads (D213). The stand-ins are the
  pocket codes, the curve, the dome's speeds, and the vent's output; the Aux
  Valve and the second high-vacuum line are given to no device.
- [x] **21.9 On the bench,** each kind with outputs looped to inputs.
  *Result (2026-12-27):* a script for each kind,
  `apps/vc-bench/tests/bench_evaporator.rs`, passed on the real bus with 0 bus
  losses; it also runs on the simulator with every `cargo test`. With the three
  kinds on at once, `tools/bench/evaporator`, the outputs went off after closing,
  `kill -9`, and a cable pull. The results are in `docs/target-setup.md`, "The
  evaporator's devices on the bench".
  *Timing, accepted by the user for now:* two 30-minute pairs did not meet D165
  (run B 23 and 49 µs above run A, and once over 200 µs). Shorter runs with the
  measurements of D215 show that the new kinds are not the cause, and the
  criterion was changed (D216). A 30-minute
  pair by the new criterion was run on 2026-12-28 and is met: 129 µs against 110.
  *Found on the way:* the raw output's number field sent every digit (D214).
- [ ] **21.10 Documents, the version.**
  *Documents (2026-12-27):* the criteria looked through one by one, the roadmap,
  the architecture, the rules, and the skills. CRYO-A2 no longer says that the
  compressor's time off is not known (question 8). *The version waits* for
  0.17.0 to 0.20.0.

## Acceptance criteria

What each rests on, looked through on 2026-12-27. The tests are in `crates/`.

| Criterion | Rests on | |
|---|---|---|
| Each of the three `type` words loads from a device file; each bad key is refused by name | `vc-config/src/devices.rs`: `a_bad_cryo_pump_is_refused_by_key` and its like for the other two | Met |
| **The curve:** the simulator's cryo pump at 15 K gives 1.839 V with the E1 file, and the device reads 15 K from it | `vc-sim/src/sim.rs`: `a_cryo_pump_cools_and_warms_with_its_compressor`; `vc-rt/tests/cryo.rs`: `volts_become_kelvin_through_the_curve`. On the bench 15 K played read 15.05 K | Met |
| **Cryo pump:** Start to `cold` within the time-out; not cold is `cooldown_timeout`; made warm it is `warm` after its time, the high-vacuum valve closes by its trip, and the system's state is `unknown` | `vc-rt/tests/cryo.rs`; `vc-rt/tests/evaporator.rs`: `the_high_vacuum_valve_closes_when_the_pump_warms` | Met |
| All off, a lost bus, and `kill -9` stop the compressor (A1); the kind's document says so as an assumption | `all_off_a_lost_bus_and_the_end_stop_the_compressor`; the bench, by its LED; CRYO-A10 | Met |
| **Geneva indexer:** each pocket from each other, named in the reading; the motor off in the cycle of the index; `move_timeout`; `wrong_position`; an interlock on pocket 3 met only there | `vc-device/src/geneva.rs`: `every_pocket_from_every_pocket`, `the_motor_is_off_in_the_cycle_of_the_index`; `vc-rt/tests/geneva.rs`: `a_condition_on_a_pocket_is_met_only_at_rest_in_it` | Met |
| **Dome drive:** `running` only while pulses come; `stalled` within its time; `drive.park` ends with the speed at zero in the cycle of the pulse | `vc-device/src/drive.rs`: `a_stall_is_seen_in_a_turns_time_at_its_speed`, `parks_at_the_first_pulse_from_a_standstill` | Met |
| `tools/evaporator` starts with `--tool evaporator`; its behaviors end as written; its sheet is built | `vc-host/src/tool.rs`; `vc-rt/tests/evaporator.rs`; `docs/tools/evaporator.md`. `load` is `park_dome` (D212) | Met |
| Three documents pass `--check`, each with its assumptions approved | `cargo xtask device-docs --check`, in `cargo xtask ci` | Met |
| The simulator stays under 10 µs a cycle on the evaporator | `sim_cost`: 0.65 µs | Met |
| Outputs off after closing, `kill -9`, and a cable pull | The bench, 2026-12-27, by two LEDs; the dome's speed was not metered | Met |
| Timing on the real bus | Two 30-minute pairs did not meet D165; 0 overruns. The pair by D216, 2026-12-28: 0 overruns, at most 168 µs, the 99.9 % level 19 µs above run A | Met |

## To settle

Settled by the user, 2026-12-26: every row is accepted. Rows 4, 7, 9, 15, and
17 were accepted after they were explained.

| # | Question | Proposal | Answer |
|---|---|---|---|
| 1 | One goal or several | One, in the order cryo pump, Geneva indexer, dome drive, tool folder; it can be cut after any kind | Accepted |
| 2 | What a cryo pump is | A small kind (compressor, temperature, cold or not); regeneration is behaviors | Accepted |
| 3 | The diode's voltage | A curve file in `catalog/`, named by the device; straight lines between points; not valid off its ends | Accepted |
| 4 | The cryo pump's `on_fault` | `hold` by default, `off` can be chosen | Accepted |
| 5 | Its temperature in interlocks | Goal 17's `temperature_below` and `temperature_above`, read in the device's own unit, here K. D181 says °C only; this widens it | Accepted |
| 6 | A least time off for the compressor | An optional key, if question 8 says the 9600 needs one; none otherwise | Accepted; none is needed (question 8) |
| 7 | The indexer's name | `geneva_indexer`, commands `geneva.…`. Not `indexer`, which is left for a common word later | Accepted |
| 8 | Who ends a move | VacuumCore, in the cycle the index comes on. No time is added for coasting (A3) | Accepted |
| 9 | How a move is judged | A count of index pulses, checked against the code at every index | Accepted |
| 10 | The indexer's direction | Forward only unless `reverse` is given; with it, the shorter way if `shortest` is on | Accepted |
| 11 | The indexer at the start, and after All off | What the inputs show; `unknown` between pockets, from which Go runs to the next index first | Accepted |
| 12 | A condition on a position | A new form, `position = n` | Accepted |
| 13 | The dome's kind | `rotation_drive`, commands `drive.…`: a speed and a pulse. Its contactor is a `contactor` device, tied by interlocks | Accepted |
| 14 | The dome's reverse | Not in the kind. The SJ-26's output is given to no device | Accepted |
| 15 | Park | A command, `drive.park`, and a settled state, `parked`. A jog is a behavior | Accepted |
| 16 | The dome's speed | The unit of the bus file's signal; the measured speed, from the pulses, in turns a minute | Accepted |
| 17 | The simulator's cryo pump | Cold or not, with a pumping speed; no capacity and no gas given back | Accepted |
| 18 | The tool folder | `tools/evaporator`, built in, on the simulator, with the SJ-26's terminals and signals (A7); vacuum and motion only | Accepted |
| 19 | The curve and other kinds | The cryo pump only in this goal | Accepted |
| 20 | The version | 0.21.0, after 0.17.0 to 0.20.0 | Accepted |

## Risks

| Risk | Mitigation |
|---|---|
| The drawings are ten years old and the tool differs | The three disagreements are listed; questions 1 to 4 are a look at the tool; nothing of the SJ-26 is in a state machine, only in files |
| The curve file is not the unit's curve | Question 2; the bench check compares the monitor's display with VacuumCore's reading, warm and cold; the file says what was checked |
| Someone selects sensor B on the monitor | An assumption of the cryo pump's document, approved by the user |
| All off warms the pump and costs hours | Accepted by the user (A1); said in the document and on the tool's sheet |
| The crucible's motor runs on, with a welded relay or a program that has stopped | The output is off on every exit, as all are. A relay that does not open is `overran`, and nothing in VacuumCore can stop that motor: the document says so |
| The pocket sensors read something between pockets that looks like a pocket | The code is read only at an index |
| A pulse shorter than a cycle is missed | An assumption with the shortest pulse allowed; a test at that length |
| Regeneration as a behavior is taken for a safety function | The fixed words; a cryo pump's relief valve is hardware |
| Hours in milliseconds are mistyped | Step 0 asks whether the device file should refuse a cool-down time-out too short for any real pump, and how the simulated tool's short one is then allowed |
| An evaporator that cannot evaporate disappoints | Said under "Not in this goal" and in the roadmap; the supply and the deposition controller are the next goal |
| Three new `[sim]` sections make the simulator slow | `sim_cost` runs on the evaporator; its limit is in the acceptance criteria |
