# Goal NN — RF auto match

Status: a draft for the user to read; nothing is accepted. Written
2026-12-24 from the user's description: an RF auto match with a load
and a tune capacitor, which takes a manual set point or is allowed to
tune by itself. It has no number until it is current (D130), and its
decisions have no numbers until they are accepted. The table under "To
settle" lists every choice as a proposal of this document, and "First
questions" lists what only the user can say.

Written against the repository at 0.16.0 with Goal 17 done but for the
steps that wait for the E5CC (`main` at PR #157).

## Where this stands (for whoever picks it up)

- Nothing is built, and **the hardware is not named yet.** The design
  below is for a match with an analog and digital interface, which is
  a guess. Ask the first questions before anything else; the answer to
  the first one can change the whole of "Design for this goal".
- **It comes after the simulated plant goal**
  (`goal-18-simulated-plant-and-faults.md`), chosen by the user
  2026-12-24. Its simulator model is written once, in three layers,
  with its rows in the fault table. Built before that goal, the model
  would be written twice.
- The kind is added with the add-device skill, whose step 0 asks the
  questions of every kind (commands in each state, Reset, `on_fault`,
  interlocks, abort and hold, assumptions, readings). This document
  proposes answers; the skill's questions settle them.

## Outcome

1. **A kind, `rf_match`.** A matching network between an RF generator
   and the chamber, with a load and a tune capacitor. It is told to
   tune by itself, or to hold two positions.
2. **Both ways of running it.** Auto: the match moves its own
   capacitors, and VacuumCore reads where they are. Manual: VacuumCore
   gives each capacitor a position and waits for it to arrive.
3. **Its readings:** the two positions set and the two positions read,
   and the DC bias where the match gives one.
4. **Its place in interlocks, behaviors, and recipes,** as every kind
   has: RF on may require it; a recipe step may choose auto or manual
   and give the positions.
5. **A simulator model in which reflected power depends on the match.**
   With a match on a generator, the simulator's reflected power comes
   from how far the capacitors are from the matched point, in place of
   the fixed share of today.
6. **Its faults in the simulator's table:** a capacitor that sticks, a
   match that does not tune, a matched point that moves.
7. **In the demo tool:** the RIE gains a match on its generator, and
   `process` uses it.
8. **Its document,** with the document-device skill, and its
   assumptions approved by the user.

## Not in this goal

- A match on a serial line or a fieldbus, unless the first question
  says that is the hardware. Goal 17's port speaks Modbus RTU only;
  another protocol is a goal of its own.
- Tuning by VacuumCore. In auto the match's own controller tunes;
  VacuumCore never closes a loop on reflected power.
- A plasma model: no ignition, no impedance that follows pressure,
  gas, or power beyond one matched point that a fault can move.
- A second generator, a bias match apart from a source match, pulsing,
  frequency tuning. Each can be a second device of the kind or a later
  goal.
- Any change to the `rf_generator` kind. Reflected power stays the
  generator's reading and the generator's fault (`reflected_high`).

A match is not a safety function. What makes RF safe for people is the
generator's own interlock chain and the hardware, as for the generator.

## What is there today

- **The generator:** `rf_generator` (Goal 4), with `rf.on`, `rf.off`,
  `rf.set_power`, forward and reflected readings, and the fault
  `reflected_high` when reflected power stays above a limit.
- **In the simulator:** `[[sim.rf]]` gives forward power that follows
  the set point, and reflected power as a fixed share of it
  (`reflected_pct`, 3 % in the demo). Reflected power can be raised
  only by forcing its input.
- **In the demo tool:** `process` sets the regulation mode, ramps RF,
  and counts each step's time while RF is `on`. Nothing stands for a
  match.
- **Devices do not read each other.** One signal belongs to one device.
  A kind knows another only through an interlock's condition. So the
  match kind cannot see whether RF is on or how much is reflected.

## First questions

For the user, before the design is settled.

| # | Question | Why it matters |
|---|---|---|
| 1 | Which match is it, and what is its interface: analog and digital lines, a serial line, or a fieldbus? | The whole I/O of the kind. A serial match needs its protocol first |
| 2 | Does it have an input that says it is tuned, or is "tuned" only seen as low reflected power at the generator? | Whether the kind has a `tuned` state |
| 3 | In auto with RF off, where do the capacitors go: where they were, or to presets it is given? | Whether the two position outputs are presets in auto |
| 4 | Does it give DC bias, and is that needed in a recipe, an interlock, or only on screen and in the log? | A reading only, or a new condition form |
| 5 | Is one match enough for the first tool, or are there two (source and bias)? | The demo tool and the icon |
| 6 | When a hold or an abort stops RF, should the match keep its positions or go back to its presets? | `on_hold` and `on_abort` in the demo |

## Design for this goal

A proposal, for a match with analog and digital lines.

### Where things live

```
crates/vc-device        + rf_match.rs: the state machine
crates/vc-api           + the kind, its commands, states, faults,
                          readings, value places
crates/vc-config        + its device-file keys; `[[sim.match]]`
crates/vc-sim           + the match model and its faults
apps/                   + its icon and tray
tools/rie               + `match` on the chamber; `process` uses it
tools/bench/match       new: a bench set-up, outputs looped to inputs
docs/devices            + rf_match.toml, .scenarios.toml, .md (built)
```

### Words

| Word | Meaning |
|---|---|
| Match | The matching network and its controller |
| Load, tune | Its two capacitors. A position is 0 to 100 % |
| Auto | The match moves its capacitors to lower reflected power |
| Manual | The match holds the positions it is given |
| Preset | A position the match starts tuning from |
| Matched point | In the simulator: the pair of positions with no reflected power |

### Signals

| Key | Direction | Kind | Required | Meaning |
|---|---|---|---|---|
| `auto` | output | digital | yes | On for auto, off for manual |
| `load_setpoint` | output | analog | yes | The load position to hold, or to start from |
| `tune_setpoint` | output | analog | yes | The same for tune |
| `load_position` | input | analog | yes | Where the load capacitor is |
| `tune_position` | input | analog | yes | Where the tune capacitor is |
| `tuned` | input | digital | no | On while the match counts itself tuned (question 2) |
| `dc_bias` | input | analog | no | DC bias, a reading (question 4) |

### Commands

| Command | Value | What it does |
|---|---|---|
| `match.auto` | | The match tunes by itself |
| `match.manual` | | The match goes to the two set positions and holds them |
| `match.set_load` | 0 to 100 % | The load position to hold, or the preset |
| `match.set_tune` | 0 to 100 % | The same for tune |
| `match.reset` | | Clears a fault |

A value command has one value, as every kind's has, so the two
positions are two commands.

### States

| State | Settled | Meaning |
|---|---|---|
| `manual` | yes | Manual, and both capacitors are within tolerance of their set positions |
| `moving` | no | Manual, and a capacitor has not arrived |
| `auto` | yes | Auto. The positions are read and not judged |
| `fault` | no | A capacitor did not arrive or did not stay, or an input cannot be believed |

- The kind starts in `manual` with the positions of the device file
  (`load_preset`, `tune_preset`), so the outputs say something sensible
  from the first cycle.
- With a `tuned` input the kind could have a fifth state, `tuned`.
  This document proposes none: whether RF is matched is already judged
  where reflected power is read, by the generator.

### Faults

| Fault | When |
|---|---|
| `move_timeout` | In manual, a capacitor is not within tolerance after `move_timeout_ms` |
| `position_lost` | In `manual`, a capacitor is out of tolerance for longer than `deviation_ms` |
| `invalid_input` | A position input is not valid |

- `on_fault`: `hold` only. A fault leaves the mode and the set
  positions as they are; there is no off for a match. A lost bus and
  All off put the three outputs at 0, as every output goes (D24), which
  is manual at 0 %. What a real match does then is an assumption to
  write down and check at the bench.
- In `auto` no position is a fault: the match is where it tuned to.
  A capacitor resting on an end stop while tuning is shown and not
  judged in this goal.

### Interlocks, behaviors, recipes

To be shown to the user as tables and agreed, as for every kind.

- **Interlockable commands:** none proposed. No command of a match
  moves anything towards harm on its own.
- **States another device may require:** `manual` and `auto`. The
  demo's generator requires one of them for `rf.on`, so RF does not
  come on with the match moving or in fault. With `on_lost = "rf.off"`
  a match fault during a process takes RF off.
- **`on_lost` of its own:** none.
- **Abort and hold:** nothing to send (question 6).
- **Readings:** the two set positions (set points), the two positions,
  and DC bias if wired. The demo's `process` logs the two positions.
- **Recipes:** `match.set_load` and `match.set_tune` are value places,
  0 to 100 %. Auto or manual is a `choice` parameter of the step, as
  `rf_mode` is today, and the tree sends the command.

### The simulator

Written in the three layers of the simulated plant goal.

```toml
[[sim.match]]
generator = "do.ch6"          # the [[sim.rf]] it sits on, by its rf_on
auto = "do_m.auto"
load_setpoint = "ao_m.load"
tune_setpoint = "ao_m.tune"
load_position = "ai_m.load"
tune_position = "ai_m.tune"
travel_ms = 3000              # end to end
matched = { load = 42.0, tune = 61.0 }
reflected_pct_per_step = 4.0  # % of forward reflected, per % away, squared
```

- **Actuation:** each capacitor moves at its travel speed: in manual
  towards its set position; in auto, with forward power above zero,
  towards the matched point; in auto with RF off it stays (or goes to
  its preset, question 3).
- **Physics:** the generator's reflected share is the distance from
  the matched point, squared, times the factor, at most 100 %. With no
  `[[sim.match]]` on a generator, `reflected_pct` is used as today.
- **Sensing:** the two position inputs, and `tuned` when reflected is
  under a share.

Its rows in the fault table:

| Fault | Layer | Value | What it does |
|---|---|---|---|
| `load_stuck`, `tune_stuck` | actuation | | That capacitor stays where it is |
| `no_auto` | actuation | | In auto it does not move |
| `matched_load`, `matched_tune` | physics | % | Moves the matched point, as a changed plasma does |
| A position `frozen` | sensing | | The gauge fault of that name, on a position input |

With these, reflected power rises for a physical reason, and the
generator's `reflected_high` is reached without forcing an input.

### In the demo tool

- `chamber.match`, on the simulated terminals the demo needs for it.
- `rf.on` requires the match in `manual` or `auto`, with
  `on_lost = "rf.off"`.
- `process`: each step sets auto or manual from its recipe, and the
  positions; a manual step waits for `manual` before RF on.
- The layout and the run screen gain the match; the tool sheet is
  built again.

### Files that change

- The device file gains `type = "rf_match"`. The bus file gains
  `[[sim.match]]`. `tools/rie` gains a device, signals, an interlock,
  and recipe parameters. The shipped recipes are changed with it. A
  recipe a station saved before lacks the new parameters; D99 lets
  nothing be filled in silently, so step NN.6 says what such a recipe
  does and writes it here.
- No other file changes its meaning.

### Tests

As the add-device skill lists for every kind: the state machine's own
tests (every state, fault, refusal, Reset, bus loss, invalid inputs);
the device file's keys; the task's device tests; interlocks; behaviors;
the recipe check; the screens by accessible label; the scenarios and
the document's coverage. And for this kind:

- The simulator: in auto with RF on, reflected power falls to near
  zero within the travel time; in manual away from the matched point
  it stays high; each fault of the table.
- Through the task on the demo tool: `process` in auto ends as it does
  today; in manual at the matched point the same; in manual far from
  it, the generator faults with `reflected_high` and the process is
  held or aborted as Goal 11 has it.

## Steps

- [ ] **NN.1 The first questions, the decisions, this document.**
  *Check:* the hardware is named and its public documents are listed
  under a new section "The hardware"; the user has accepted or changed
  each row of "To settle".
- [ ] **NN.2 The add-device skill's step 0,** with the tables for
  interlocks, readings, and assumptions.
  *Check:* the user's yes to each table.
- [ ] **NN.3 The state machine and its tests.**
- [ ] **NN.4 API, device file, the task.**
- [ ] **NN.5 The simulator model and its faults.**
  *Check:* the simulator's tests; `--sim-list` shows the match.
- [ ] **NN.6 Interlocks, behaviors, recipes.**
- [ ] **NN.7 Screens:** the icon, the tray, the panel.
  *Check:* the user looks at it on screen.
- [ ] **NN.8 The demo tool,** and `tools/bench/match`.
  *Check:* the user runs `process` in auto and in manual, and sets
  `no_auto` during a step.
- [ ] **NN.9 The kind's document,** with the document-device skill.
  *Check:* the user approves the assumptions; what was found is listed
  here.
- [ ] **NN.10 On the bench,** with the match or with outputs looped
  to inputs.
- [ ] **NN.11 Documents, the version.**

## Acceptance criteria

- A device file with `type = "rf_match"` loads; each bad key is
  refused by name.
- In manual, a set position is reached and the state is `manual`; a
  capacitor that does not arrive is `move_timeout`; one that leaves is
  `position_lost`.
- In auto no position faults.
- The demo's `rf.on` is refused with the match `moving` or in `fault`,
  with the interlock's reason; a match fault with RF on takes RF off.
- On the simulator, `process` runs a recipe with one auto step and one
  manual step, and the run file has both positions.
- `no_auto` set during an auto step: reflected power rises, the
  generator faults with `reflected_high`, and the process does what
  Goal 11 says for a device fault.
- `docs/devices/rf_match.md` passes `--check`, and its assumptions are
  approved.
- The simulator's cost on the demo tool is within the limits of the
  simulated plant goal.
- Timing on the real bus, and outputs off after closing, `kill -9`,
  and a cable pull, as in every goal.

## To settle

Every row is a proposal of this document. None is accepted.

| # | Question | Proposal |
|---|---|---|
| 1 | The interface | Analog and digital lines; a serial match is another goal (first question 1) |
| 2 | The kind's name | `rf_match`; commands `match.…` |
| 3 | The states | `manual`, `moving`, `auto`, `fault`; no `tuned` |
| 4 | Who judges the match | The generator, by reflected power, as today |
| 5 | Two positions, one value each | Two commands, `match.set_load` and `match.set_tune` |
| 6 | A position's unit | % of travel, scaled in the bus file |
| 7 | `on_fault` | `hold` only |
| 8 | All off and a lost bus | The three outputs at 0, as every output; what the match then does is an assumption |
| 9 | Interlockable commands | None |
| 10 | What RF on requires in the demo | The match in `manual` or `auto`, with `on_lost = "rf.off"` |
| 11 | Auto or manual in a recipe | A `choice` parameter of the step |
| 12 | DC bias | A reading only, where wired |
| 13 | The simulator's match | One matched point; reflected by distance squared |
| 14 | The demo tool | The RIE gains one match; its shipped recipes gain the parameters |

## Risks

| Risk | Mitigation |
|---|---|
| The design is for the wrong interface | The first question comes before any code; step NN.1 does not end without the hardware's documents |
| "Tuned" is wanted as a state after all | The `tuned` input is in the signal table as optional; a fifth state is one row of "To settle" |
| Outputs at 0 on a lost bus drive a real match to an end stop | Written as an assumption and tried at the bench in NN.10; the bench drives indicator loads first |
| The simulator's match is taken for a plasma model | "Not in this goal"; `--sim-list` says what it models |
| A station's saved recipes lack the new parameters | Step NN.6 says what such a recipe does, by D99, before the demo's shape is changed |
| A change to `[[sim.rf]]` moves the demo's numbers | With no `[[sim.match]]` the generator does what it does today; the demo's change is listed |
