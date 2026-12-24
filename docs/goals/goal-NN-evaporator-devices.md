# Goal NN — Evaporator devices: cryo pump, crucible indexer, dome drive

Status: a draft for the user to read; nothing is accepted. Written
2026-12-24 from the user's description: a few things for an e-beam
evaporator, among them a cryo pump, a crucible drive or indexer, and a
dome drive. It has no number until it is current (D130), and its
decisions have no numbers until they are accepted. The table under "To
settle" lists every choice as a proposal of this document, and "First
questions" lists what only the user can say.

Written against the repository at 0.16.0 with Goal 17 done but for the
steps that wait for the E5CC (`main` at PR #157).

## Where this stands (for whoever picks it up)

- Nothing is built, and **no hardware is named yet.** Each kind below
  is designed for the plainest interface such a thing has. Ask the
  first questions before anything else.
- **It comes after the simulated plant goal and the RF auto match
  goal,** the order the user chose 2026-12-24. Each kind's simulator
  model is written once, in three layers, with its rows in the fault
  table.
- **The first question about the cryo pump decides the most.** A cryo
  pump that warms up costs hours. Whether VacuumCore may switch its
  compressor at all, and what All off does to it, must be settled
  before its kind is designed further.
- It is three kinds and a tool folder. If it proves too much for one
  goal, cut it after the cryo pump: steps NN.2 to NN.5 stand alone.
- Each kind is added with the add-device skill, whose step 0 settles
  what this document only proposes.

## Outcome

1. **A kind, `cryo_pump`:** a compressor and a cold head with a
   temperature. It is cold or it is not, and it says so to interlocks
   and behaviors.
2. **Regeneration as behaviors,** not inside the kind: warm up, purge,
   rough, check the rate of rise, cool down, written with the valves,
   gauges, and heater kinds that exist.
3. **A kind, `indexer`:** a drive with a number of positions, for the
   pockets of a crucible. It is told a pocket and says when it is
   there.
4. **A kind, `rotation_drive`:** the dome's motor. It is started and
   stopped, and it says whether the dome turns.
5. **Simulator models** for all three, in three layers, with their
   faults in the table. A chamber can be pumped by a cryo pump in
   place of a turbo.
6. **A tool folder, `tools/evaporator/`:** a chamber with a cryo pump
   behind a high-vacuum valve, a roughing line, an indexer, a dome
   drive, and shutters, on the simulator, with behaviors for pump
   down, vent, and regeneration.
7. **A document for each kind,** with the document-device skill, and
   a sheet for the tool.

## Not in this goal

- **The e-beam power supply:** high voltage, emission, sweep. A kind
  of its own, and with it the question of what must be off, as for
  the heater (D177).
- **A deposition controller** (a crystal monitor, rate and thickness,
  its own shutter and power loop). An instrument on a serial line,
  after Goal 17's pattern.
- **A deposition recipe.** Without the two above there is nothing to
  deposit with. The tool folder runs its vacuum and its motion only.
- A cryo pump's own controller on a serial line, a second compressor,
  several pumps on one compressor.
- An indexer that is a servo axis with a position in degrees; a dome
  with planetary motion or a tilt.
- A change to any kind there is.

None of these kinds is a safety function. An evaporator's high voltage
and its hot source are made safe for people by hardware.

## What is there today

- **Pumps:** `turbo_pump` only: an output, an at-speed input, a
  rundown time. A roughing pump is no device; in the simulator it
  always runs.
- **The simulator's chamber** has one high-vacuum pump, a turbo, with
  a gate and a foreline valve. It has no pump that is cold.
- **Temperature:** Goal 17 gives a temperature controller on a serial
  line, a `contactor` kind, and the interlock conditions
  `temperature_below` and `temperature_above` for any kind with a
  temperature (D180).
- **Motion:** `two_position` and `valve`: two ends, a switch at each.
  Nothing has more than two positions, and nothing is judged by a
  pulse.
- **What stops with VacuumCore:** every output is off after All off, a
  lost bus, or any exit (AGENTS.md, safety rules). A chiller is the
  one thing decided to keep running (D178), and it is not built.
- **Tools:** the demo RIE and the bench. The roadmap lists an
  evaporator under "Simulated tools".

## First questions

For the user, before the design is settled.

| # | Question | Why it matters |
|---|---|---|
| 1 | Which cryo pump and compressor, and what does VacuumCore reach: a compressor on/off line, the cold head's temperature as a voltage, a serial controller? | The I/O of the kind |
| 2 | May VacuumCore switch the compressor? If so, what must All off, a lost bus, and closing the program do to it: stop it, or leave it running? | An output that is off stops it, and a warm pump costs hours. Leaving it running needs wiring or a rule that is new (compare D178) |
| 3 | Is regeneration to be run by VacuumCore as a behavior, or by the pump's own controller with VacuumCore only told it is busy? | Outcome 2, and whether the purge valve and heaters are devices |
| 4 | The indexer: how is a pocket chosen (one line a pocket, a binary code, a pulse per step), and what comes back (in position, the pocket's number)? How many pockets? | The I/O of the kind |
| 5 | May the indexer turn either way, and must the beam be off while it turns? | Its interlocks |
| 6 | The dome drive: on/off only or with a speed, and what shows that it turns (a contact, a pulse per turn, a speed signal)? | The I/O of the kind, and its one fault |
| 7 | Does the dome have a home or load position it must stop at? | Whether it is a drive only, or a drive and an indexer |
| 8 | What else does the first evaporator need that is not here (the list under "Not in this goal")? | The next goals |

## Design for this goal

A proposal for the plainest interfaces. Each part can change with the
answers above.

### Where things live

```
crates/vc-device        + cryo_pump.rs, indexer.rs, rotation_drive.rs
crates/vc-api           + the three kinds; a condition on an indexer's
                          position
crates/vc-config        + their device-file keys; `[sim.chamber.cryo]`,
                          `[[sim.indexer]]`, `[[sim.drive]]`
crates/vc-sim           + the three models and their faults
apps/                   + three icons and trays
tools/evaporator        new: the tool folder
tools/bench/…           new: a set-up for each kind
docs/devices            + three documents; docs/tools + one sheet
```

### Words

| Word | Meaning |
|---|---|
| Cold head | The part of a cryo pump that gets cold; its second stage is the temperature that counts |
| Cold | At or below the temperature at which the pump pumps (about 20 K) |
| Regeneration | Warming the pump to drive out what it has frozen, pumping that away, and cooling again |
| High-vacuum valve | The valve between the chamber and the cryo pump |
| Pocket | One place of the crucible; pockets are numbered from 1 |
| Dome | The holder the substrates sit on, turned during deposition |

### The cryo pump (`cryo_pump`)

A proposal for a pump whose compressor VacuumCore switches and whose
temperature it reads. Questions 1 to 3 come first.

| Key | Direction | Kind | Required | Meaning |
|---|---|---|---|---|
| `compressor` | output | digital | yes | Runs the compressor |
| `temperature` | input | analog | yes | The cold head's second stage, in K |
| `running_input` | input | digital | no | On while the compressor runs |

| Command | What it does |
|---|---|
| `cryo.start` | Runs the compressor |
| `cryo.stop` | Stops it |
| `cryo.reset` | Clears a fault |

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
| `invalid_input` | The temperature input is not valid |

- **What stops it (question 2).** As proposed, `compressor` is an
  output like any other, so All off, a lost bus, and any exit stop the
  compressor, and the pump starts to warm. That is the rule every
  output follows today. If the user wants the compressor to keep
  running, the proposal is that VacuumCore then does not switch it at
  all: the kind has no output, no Start or Stop, and only reads
  whether the pump is cold. A compressor that VacuumCore switches and
  that also survives All off is not proposed; it would be the first
  output with that rule.
- `on_fault`: `hold` or `off`, default `hold`. A pump that is `warm`
  is not helped by stopping its compressor.
- **The temperature takes part in interlocks** through Goal 17's
  conditions, and `cold` through the state: the demo's high-vacuum
  valve opens only with the pump `cold`, and closes when that is lost.
- **Readings:** the temperature.
- **A time-out in hours.** A cool-down takes one to three hours. The
  device file's milliseconds carry that; the document says so.

### Regeneration

Behaviors of the system the pump belongs to, with devices of kinds
that exist: the high-vacuum valve, a purge valve, a roughing valve to
the pump, a gauge on the pump, and a heater's contactor where there is
one. A sketch of `regenerate`:

1. Close the high-vacuum valve. Stop the compressor.
2. Open the purge valve; wait until the temperature is above a
   setting.
3. Close the purge valve; open the roughing valve; wait until the
   pump's gauge is below a setting.
4. Close the roughing valve; a counting wait; check the rate of rise
   against a setting, as the demo's `leak_check` does (Goal 13).
5. Start the compressor; wait for `cold`.

Its settings are system settings (Goal 13). It is sequencing, and it
goes through the interlocks like any behavior. If the pump's own
controller regenerates (question 3), none of this is built.

### The indexer (`indexer`)

A proposal for a drive with one output line a pocket and an
in-position input.

| Key | Direction | Kind | Required | Meaning |
|---|---|---|---|---|
| `select` | outputs | digital, a list | yes | One line for each position, in order; the list's length is the number of positions |
| `in_position` | input | digital | yes | On when the drive is at the selected position |
| `position_inputs` | inputs | digital, a list | no | One for each position, on when the drive is there |

| Command | Value | What it does |
|---|---|---|
| `indexer.go` | 1 to the number of positions, whole | Selects that position |
| `indexer.reset` | | Clears a fault |

| State | Settled | Meaning |
|---|---|---|
| `at_position` | yes | In position, at the selected one |
| `moving` | no | A position is selected and the drive is not there yet |
| `fault` | no | It did not arrive, left its position, or its inputs disagree |

| Fault | When |
|---|---|
| `move_timeout` | Not in position after `move_timeout_ms` |
| `position_lost` | In `at_position`, `in_position` is off past the filter |
| `wrong_position` | With `position_inputs`: in position, and not at the selected one |
| `invalid_input` | An input is not valid |

- **At the start** no position is selected and the state is the one
  the inputs show: `at_position` with the position the inputs name, or
  `fault` when none can be told. To settle with the user: a drive with
  only `in_position` cannot say where it is.
- **A value that is a whole number.** `indexer.go` refuses 2.5; it is
  the first value command that is a count.
- **A new condition form:** `{ device = "indexer", position = 3 }`,
  for an interlock or a behavior that needs a certain pocket. The
  state alone says only that it is somewhere.
- **Interlocks, to agree as tables:** `indexer.go` can be interlocked
  (the beam off before it turns, question 5). Another device may
  require `at_position`. No `on_lost`: there is no position that is
  rest. On a fault, All off, and a lost bus every select line is off;
  what the drive then does is an assumption.
- **Readings:** the position selected (a set point) and the position
  it is at.
- **Recipes:** the pocket is a value place, so a recipe step names a
  pocket and the recipe's check knows how many there are.

### The dome drive (`rotation_drive`)

A proposal for a motor with a run output and a pulse each turn.

| Key | Direction | Kind | Required | Meaning |
|---|---|---|---|---|
| `output` | output | digital | yes | Runs the motor |
| `turn_input` | input | digital | one of the two | Changes at least once each turn |
| `running_input` | input | digital | one of the two | On while the motor runs |
| `speed` | output | analog | no | The speed to run at |

| Command | Value | What it does |
|---|---|---|
| `drive.start` | | Runs the motor |
| `drive.stop` | | Stops it |
| `drive.set_speed` | with `speed` only | The speed |
| `drive.reset` | | Clears a fault |

| State | Settled | Meaning |
|---|---|---|
| `stopped` | yes | The output is off and the stop time is over |
| `starting` | no | The output is on and turning is not yet seen |
| `running` | yes | The output is on and the dome turns |
| `stopping` | no | The output is off and the stop time is not over |
| `fault` | no | It did not start turning, stopped turning, or an input cannot be believed |

| Fault | When |
|---|---|
| `start_timeout` | No turning seen after `start_timeout_ms` |
| `stalled` | In `running`, `turn_input` has not changed for `turn_timeout_ms`, or `running_input` is off past the filter |
| `invalid_input` | An input is not valid |

- **A pulse is new.** Every digital input so far is judged by its
  level. `turn_input` is judged by when it last changed, which the
  state machine can count in bus time with nothing new in the task. A
  pulse shorter than a cycle is missed: the document says how slow the
  sensor must be, as an assumption.
- With `running_input` only, the kind is close to the turbo pump. It
  stays a kind of its own for its words, its icon, and the pulse, as
  the contactor is beside the two-position device (D182).
- **Interlocks, to agree as tables:** `drive.start` can be
  interlocked. Another device may require `running` or `stopped` (a
  vent or a door that needs the dome still). `on_lost`: `drive.stop`.
- **Readings:** the speed set, with `speed`.
- **Abort and hold:** to settle; a dome usually goes on turning
  through a hold and stops on an abort.

### The simulator

Each in the three layers of the simulated plant goal.

```toml
[sim.chamber.cryo]            # in place of [sim.chamber.turbo]
compressor = "do.ch5"
temperature = "ai_c.temp"
valve = "do.ch2"              # the high-vacuum valve
speed = 1500.0                # l/s when cold
cold_k = 15.0
warm_k = 290.0
cooldown_s = 60.0             # shortened, as the demo's pump down is
warmup_s = 120.0
pumps_below_k = 20.0

[[sim.indexer]]
select = ["do_i.p1", "do_i.p2", "do_i.p3", "do_i.p4"]
in_position = "di_i.in_pos"
step_ms = 1500                # one position to the next

[[sim.drive]]
output = "do_d.run"
turn_input = "di_d.turn"
start_ms = 2000
stop_ms = 3000
turn_ms = 4000                # one turn at speed
```

- **Cryo:** the temperature falls towards `cold_k` while the
  compressor runs and rises towards `warm_k` while it does not. The
  pump pumps the chamber at `speed` while it is below `pumps_below_k`
  and its valve is off its seat. A warm pump gives back nothing in
  this goal: no gas burst, no capacity.
- **Indexer:** moves one position at a time towards the one selected;
  in position only there.
- **Drive:** a speed that follows the output; `turn_input` changes
  each half turn at that speed.

Their rows in the fault table:

| Model | Fault | Layer | What it does |
|---|---|---|---|
| Cryo | `compressor_off` | actuation | The compressor does not run, whatever its output |
| Cryo | `saturated` | physics | It is cold and pumps at a share of its speed |
| Cryo | `heat_load` | physics | It settles that many K warmer |
| Cryo | temperature `dead`, `frozen` | sensing | As a gauge's |
| Indexer | `stuck` | actuation | It stays where it is |
| Indexer | `overshoots` | actuation | It stops one position past the one selected |
| Drive | `stalled` | actuation | The motor runs and the dome does not turn |
| Drive | turn sensor `frozen` | sensing | The dome turns and the input does not change |

### The tool folder

`tools/evaporator/`, built in, on the simulator:

- **Systems:** `chamber` (roughing and vent valves, the high-vacuum
  valve, two gauges, the indexer, the dome drive, a source shutter and
  a substrate shutter as `two_position` devices) and `cryo` (the pump,
  its purge and roughing valves, its gauge).
- **Behaviors:** `chamber.pump_down`, `chamber.vent`;
  `cryo.cool_down`, `cryo.regenerate`; a tool behavior that pumps
  down only with the cryo `cold`.
- **Interlocks, shown to the user as tables:** the high-vacuum valve
  opens only with the pump `cold` and the chamber below a crossover
  pressure, and closes when either is lost; roughing and the
  high-vacuum valve never open together; the vent only with the
  high-vacuum valve closed.
- A layout, a run screen, and its sheet in `docs/tools/`.

It is the second tool with a chamber, so it is the first test that
what the simulator goals build is not made for the RIE alone.

### Files that change

- The device file gains three `type` words; the bus file gains three
  `[sim]` sections; behaviors and interlocks gain the condition
  `position`.
- New: `tools/evaporator`, three bench set-ups, three documents.
- No shipped file changes its meaning.

### Tests

As the add-device skill lists for every kind, three times. And:

- A whole number: `indexer.go` with 2.5, 0, and one more than there
  are positions, each refused with the reason.
- The pulse: a dome that turns, one that stops, a sensor stuck on and
  stuck off, a pulse at the slowest speed allowed.
- The simulator: a chamber on a cryo pump reaches its base only with
  the pump cold and its valve open; each fault of the table.
- The tool folder: every behavior ends as written on the simulator;
  `regenerate` from cold to cold; the high-vacuum valve closes when
  the pump is made `warm`.

## Steps

- [ ] **NN.1 The first questions, the decisions, this document.**
  *Check:* the hardware is named, its public documents listed under a
  new section "The hardware"; the user has accepted or changed each
  row of "To settle"; question 2 has an answer in writing.
- [ ] **NN.2 The cryo pump: the skill's step 0,** then the state
  machine, API, device file, and task.
- [ ] **NN.3 The cryo pump in the simulator,** and its faults.
- [ ] **NN.4 The cryo pump on screen, and its bench set-up.**
  *Check:* the user looks at it.
- [ ] **NN.5 The cryo pump's document.**
  *Check:* the user approves its assumptions. (The goal can be cut
  here.)
- [ ] **NN.6 The indexer:** step 0, the whole-number value, the
  `position` condition, the kind through every layer, its document.
- [ ] **NN.7 The dome drive:** step 0, the pulse, the kind through
  every layer, its document.
- [ ] **NN.8 The tool folder:** devices, interlocks, behaviors,
  layout, run screen, sheet.
  *Check:* the user runs `pump_down`, `regenerate`, and `vent` on the
  simulator, and sets `compressor_off` at high vacuum.
- [ ] **NN.9 On the bench,** each kind with what hardware there is,
  or with outputs looped to inputs.
- [ ] **NN.10 Documents, the version.**

## Acceptance criteria

- Each of the three `type` words loads from a device file; each bad
  key is refused by name.
- **Cryo pump:** Start to `cold` within the time-out on the simulator;
  a pump that does not get cold is `cooldown_timeout`; a cold pump
  made warm is `warm` after its time, the high-vacuum valve closes by
  its trip, and the chamber's state is `unknown`.
- What All off, a lost bus, and `kill -9` do to the compressor is what
  question 2 was answered with, written in the kind's document as an
  assumption, and tried.
- **Indexer:** a pocket is reached and named in the reading; a move
  that does not end is `move_timeout`; an interlock that requires
  pocket 3 is met only there.
- **Dome drive:** `running` only while the turn input changes; a dome
  that stops is `stalled` within its time.
- `tools/evaporator` starts with `--tool evaporator`; `pump_down`,
  `vent`, and `regenerate` end as written; its sheet is built.
- Three documents pass `--check`, each with its assumptions approved.
- The simulator's cost on the evaporator is within the limits of the
  simulated plant goal.
- Timing on the real bus, and outputs off after closing, `kill -9`,
  and a cable pull, as in every goal, with the compressor as question
  2 has it.

## To settle

Every row is a proposal of this document. None is accepted.

| # | Question | Proposal |
|---|---|---|
| 1 | One goal or two | One, in the order cryo pump, indexer, dome drive, tool folder; it can be cut after the cryo pump |
| 2 | What a cryo pump is in VacuumCore | A small kind (compressor, temperature, cold or not); regeneration is behaviors |
| 3 | The compressor and All off | Either an output like any other, which stops; or not switched by VacuumCore at all. Never an output that survives All off |
| 4 | The cryo pump's `on_fault` | `hold` by default |
| 5 | Its temperature in interlocks | Goal 17's conditions, and the state `cold` |
| 6 | The indexer's interface | One select line a position and an in-position input; position inputs optional |
| 7 | The indexer's value | A whole number from 1; anything else refused |
| 8 | A condition on a position | A new form, `position = n` |
| 9 | The indexer at the start | The position its inputs show, or `fault` when none can be told |
| 10 | The dome's feedback | A pulse judged by when it last changed, or a running contact |
| 11 | The dome's kind | Its own, `rotation_drive`, not the turbo pump under another name |
| 12 | The names | `cryo_pump` and `cryo.…`; `indexer` and `indexer.…`; `rotation_drive` and `drive.…` |
| 13 | The simulator's cryo pump | Cold or not, with a pumping speed; no capacity and no gas given back |
| 14 | The tool folder | `tools/evaporator`, built in, vacuum and motion only |
| 15 | What is left out | The e-beam supply and the deposition controller, each a later goal |

## Risks

| Risk | Mitigation |
|---|---|
| The designs are for the wrong interfaces | The first questions come before any code; NN.1 does not end without the hardware's documents |
| All off warms a cryo pump and costs a day | Question 2 is answered in writing before the kind is designed; the proposal never lets VacuumCore both switch the compressor and exempt it |
| Regeneration as a behavior is taken for a safety function (purge gas, over-pressure) | The fixed words; a cryo pump's relief valve is hardware; the document says so |
| The goal is too large | It can be cut after the cryo pump; the indexer and the dome drive share nothing with it |
| An evaporator that cannot evaporate disappoints | Said under "Not in this goal" and in the roadmap; the tool folder is named for what it has |
| A pulse shorter than a cycle is missed | An assumption with the slowest sensor allowed; a test at that speed |
| Hours in milliseconds are mistyped | Step 0 asks whether the device file should refuse a cool-down time-out that is too short for any real pump, and how the simulated tool's short one is then allowed |
| Three new `[sim]` sections make the simulator slow | The cost example runs on the evaporator; its limits are in the acceptance criteria |
