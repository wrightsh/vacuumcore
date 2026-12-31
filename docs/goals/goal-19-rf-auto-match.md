# Goal 19 — RF auto match

Status: done; steps 19.1 to 19.11, version 0.19.0 (2026-12-30). Written 2026-12-24 from the user's
description: an RF match with a load and a tune capacitor that tunes by
itself, with analog and digital lines. The user accepted the hardware and
the design the same day (D192 to D195; "Settled").

Written against the repository at 0.16.0 with Goal 18 done but for step
18.10 (`main` at PR #165).

## Where this stands (for whoever picks it up)

- The state machine is `crates/vc-device/src/rf_match.rs` (step 19.3). The
  kind is in the API, the device file, and the task, with the bench set-up
  `tools/bench/match`, whose wires play a match (step 19.4). A new kind does
  not compile, nor pass CI, without its interlock lists, an icon, and its
  document, so 19.4 has those too.
- The simulator's model is `Match` in `crates/vc-sim/src/sim.rs`, from a
  `[[sim.match]]` (step 19.5). The demo tool has one, `chamber.match`, and
  `process` strikes on it (step 19.8).
- **No match has been on the bench, and which one comes is open.** The design
  is for an interface that several makers share ("The hardware"). Step 19.10
  was done with outputs looped to inputs, so "To find out on a real one" is
  still to find out.
- The kind is added with the add-device skill. Its step 0 asks about
  commands, Reset, faults, interlocks, abort and hold, assumptions, and
  readings; the answers are in the design and under "Step 19.2".

## Outcome

1. **A kind, `rf_match`.** A matching network that tunes by itself. It is
   left in auto, or told to hold.
2. **Two styles of hardware, one kind.** With two set position outputs it
   holds at the positions it is given; without them it holds where it is.
3. **Its readings:** the set positions, the positions, and where they are
   wired the DC bias and the magnitude and phase errors.
4. **Its place in interlocks, behaviors, and recipes,** as every kind has,
   with a strike sequence in the demo: hold at a position, RF on, then auto.
5. **A simulator model in which reflected power depends on the match,** and
   its faults in the table.
6. **In the demo tool:** the RIE gains a match on its generator.
7. **Its document,** its assumptions approved by the user.

## Not in this goal

- **Tuning by VacuumCore.** The match closes its own loop on magnitude and
  phase. VacuumCore never corrects a position from an error or from
  reflected power.
- **Raise and lower contacts.** The Navio and the VarioMatch are moved by
  four contacts. To reach a position VacuumCore would close a loop on it,
  and the EL2624's relays are held to one change a second. Those matches are
  used without set positions.
- A match on a serial line or a fieldbus.
- One capacitor held and the other in auto. Some matches have a line for
  each; one output drives both.
- A plasma model: no ignition, and no impedance that follows pressure, gas,
  or power beyond one matched point that a fault can move.
- Pulsing, frequency tuning, and any change to the `rf_generator` kind.

A match is not a safety function, and neither is anything here that reads
one. What makes RF safe for people is the generator's own interlock chain
and the hardware. Taking a match's cover off is not something VacuumCore
knows of.

## The hardware

From the makers' public manuals, read 2026-12-24. None of it has been
checked on a real match.

| | Set positions | Positions read | Mode line | With the line open or low | DC bias |
|---|---|---|---|---|---|
| ENI (MKS) MW-5D, MWH-5 | 0 to 10 V each | 0 to 10 V each | One contact, to ground for manual | Auto | 1 V = 284.3 V |
| RFPP (AE) AMN PS-2A, for the AM series | 0 to 5 V each | 0 to 5 V each | A contact for each capacitor, to ground for remote | Not stated, see below | None |
| Seren MC2, for the AT series | 0 to 5 V each | 0 to 5 V each | A TTL line for each capacitor, high to hold the preset | Auto | Not on this connector |
| AE Navio, AE VarioMatch | None: raise and lower contacts | About 0.3 to 9.7 V each | One contact, to ground for manual | Auto | 400:1, always positive |

Sources: ENI [MW-5D](https://www.nanofab.utah.edu/wp-content/uploads/2022/10/ENI-MW-5D-Manual.pdf)
(rev. B3), section 3.3.3; ENI
[MWH-5](https://www.ptb-sales.com/manuals/eni/mwh-5.pdf) (1016-001 rev. B),
section 3.3.5; Advanced Energy
[AMN PS-2A](https://www.artisantg.com/info/advanced_energy_amn_ps_2a_manual_202111171003.pdf)
(5708577-A), chapters 4 and 5; Seren
[MC2](https://www.nanofab.utah.edu/wp-content/uploads/2022/11/SEREN-MC2-match-manual.pdf)
(6200070000 rev. 2.03), "Analog Control Connector" and "Preset Trigger";
Advanced Energy Navio (57020137-00E), pages 4-55 to 4-60 and 5-30 to 5-33;
Advanced Energy
[VarioMatch](https://www.ptb-sales.com/manuals/dressler/VM1500.pdf)
(57020080-00D), chapter 4.

What follows from it:

- **The line asks for a hold, not for auto.** Where the manual says, a match
  with nothing on its mode line tunes. So the output is `hold`, and off,
  which is what every output is after a fault, All off, a lost bus, or a
  crash, leaves the match to itself (D193).
- **The mode line wants a contact, not 24 V.** The ENI, RFPP, Navio, and
  VarioMatch lines are pulled to ground by a contact, and Seren's take
  5 V logic. A relay of an EL2624 does either. A 24 V output must not be
  wired to one.
- **Where the capacitors go with RF off is the match's own setting.** The
  Navio goes to its stored preset, or stays if presets are off; the ENI
  has a preset for either; the Seren has a preset trigger. VacuumCore does not
  assume one and does not fault on it.
- **At a low power a match may not tune.** A 1 kW Navio stays at its presets
  up to 10 W and tunes from 20 W.
- **"Tuned" is not something a match says.** The Navio and the VarioMatch
  have a line that is on while the motors run. It is also off with RF off
  and with no supply, so off does not mean matched.
- **Magnitude and phase errors are not on any of these remote connectors.**
  The RFPP's come from the match to its controller at up to ±2 V and grow
  with RF power; Seren's MC2 has test points. They have to be tapped, with
  an input that takes both signs: every analog input in the catalogue
  reads 0 to 10 V, so an EL3102 or an EL3104 would be added.

To find out on a real one:

- RFPP: whether a PS-2A with its front switches in REM tunes while the
  remote contacts are open. If it stays put, `hold` off is not auto there.
- Navio: whether pin 8 alone selects manual. Page 4-57 says so, and page
  5-31 says that the mode is set by a serial command.

## What is there today

- **The generator:** `rf_generator` (Goal 4), with forward and reflected
  readings, and `reflected_high` when reflected power stays above a limit.
- **In the simulator:** `[[sim.rf]]` gives reflected power as a fixed share
  of forward (`reflected_pct`, 3 % in the demo). The fault `reflected_pct`
  sets another share. `NOT_MODELLED` says that the share is fixed.
- **In the demo tool:** `process` sets the regulation mode and ramps RF.
  Nothing stands for a match.
- **Devices do not read each other.** The match cannot see whether RF is on
  or how much is reflected.
- **A reading is one per device and name:** there is one `setpoint` and one
  `position`. A match has two of each.
- **An interlock's condition names one state,** and all conditions must hold.
  "In auto or holding" cannot be written with the two states apart.

## Design for this goal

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
| Match | The matching network with its controller |
| Load, tune | Its two capacitors. A position is 0 to 100 % of travel |
| Auto | The match moves its capacitors as it sees fit |
| Hold | The capacitors stay at the set positions, or with none wired where they are |
| Strike | To light the plasma with the match held, before it is left to tune |
| Matched point | In the simulator: the pair of positions with the least reflected power |

### Signals

| Key | Direction | Kind | Required | Meaning |
|---|---|---|---|---|
| `hold` | output | digital | yes | On to hold, off for auto |
| `load_setpoint` | output | analog | with `tune_setpoint` | The load position to hold |
| `tune_setpoint` | output | analog | with `load_setpoint` | The tune position to hold |
| `load_position` | input | analog | yes | Where the load capacitor is |
| `tune_position` | input | analog | yes | Where the tune capacitor is |
| `tuning` | input | digital | no | On while the motors run. Shown; nothing acts on it |
| `failed` | input | digital | no | On when the match reports a failure |
| `dc_bias` | input | analog | no | A reading |
| `mag_error`, `phase_error` | input | analog | no | Readings, in volts |

- One set position without the other is refused, with the key that is
  missing. The scale of each signal, 5 V or 10 V, is in the bus file.
- `active_low` names `tuning` or `failed` where they read 0 when asserted,
  as for the generator.
- **The two errors are shown and logged, and nothing acts on them** (D194).
  With RF off both are zero, so a small one is not a match.

### Commands

| Command | Value | What it does |
|---|---|---|
| `match.auto` | | Lets go: the match tunes by itself |
| `match.hold` | | Holds, at the set positions if they are wired |
| `match.set_load` | 0 to 100 % | The load position to hold |
| `match.set_tune` | 0 to 100 % | The tune position to hold |
| `match.reset` | | Clears a fault |

- In auto a new set position is kept for the next hold and moves nothing.
  While holding it goes to the output at once, and the state is `moving`.
- Without set position outputs the two `set` commands are not offered and
  are refused, as the generator's regulation is where it is not selectable.
- All but `match.reset` are refused in `fault`.

### States

| State | Settled | Meaning |
|---|---|---|
| `auto` | yes | `hold` is off. The positions are read and not judged |
| `moving` | no | Holding, and a capacitor is not yet within tolerance of its set position |
| `holding` | yes | Holding, and both are within tolerance. Without set positions, at once |
| `fault` | no | `hold` is off |

- It starts in `auto` with every output off, as the hardware does. The set
  positions are first those of the device file (`load_preset`,
  `tune_preset`).
- For interlocks there is a third settled state, **`ready`**: in `auto` or
  `holding`. It is a word for a condition, not a state of the machine, so
  one condition covers a strike from its hold into auto.
- The set position outputs are 0 until the first `match.hold`, then keep
  their values in auto, so that letting go does not pull a capacitor
  towards 0 while the relay opens.

### Faults

| Fault | When |
|---|---|
| `move_timeout` | A capacitor is not within tolerance `move_timeout_ms` after `match.hold` or a new set position |
| `position_lost` | While `holding`, a capacitor is out of tolerance for longer than `deviation_ms` |
| `match_failed` | The `failed` input is on for `input_filter_ms`, in any state |
| `io_invalid` | A position or `failed` is not valid for `input_filter_ms`, or the bus is lost (at once), while `moving` or `holding` |

- **Every fault lets go:** `hold` off and both set positions at 0, as after
  All off and a lost bus (D24). There is no `on_fault` key.
- Without set positions there is nothing to judge a position against, so
  `move_timeout` and `position_lost` do not arise, and their keys are
  refused.
- An invalid `dc_bias`, `mag_error`, or `phase_error` is no reading, and no
  fault: nothing acts on them.
- In `auto` no position is a fault, nor is `tuning` that never goes off. A
  match that does not get there shows as `reflected_high` at the generator.

### Interlocks, behaviors, recipes

- **Interlockable commands:** none. No command of a match brings a power on
  or opens anything.
- **States another device may require:** `auto`, `holding`, `ready`.
- **`on_lost` commands of its own:** none.
- **Abort and hold:** RF off first, then `match.auto` until `auto`. Where the
  capacitors then go is the match's own setting.
- **Value places:** `match.set_load` and `match.set_tune`, 0 to 100 %.
- **Readings,** in this order:

| Reading | Unit | Setpoint |
|---|---|---|
| `load_setpoint`, `tune_setpoint` | % | yes |
| `load_position`, `tune_position` | % | |
| `dc_bias` | V | |
| `mag_error`, `phase_error` | V | |

One that is not wired has no value.

### The simulator

Written in the three layers of `vc-sim`.

```toml
[[sim.match]]
generator = "do.ch6"          # the [[sim.rf]] it sits on, by its rf_on
hold = "relay_m.ch1"
load_setpoint = "ao_m.load"   # both or neither; positions scaled in %
tune_setpoint = "ao_m.tune"
load_position = "ai_m.load"
tune_position = "ai_m.tune"
tuning = "di_m.ch1"           # these three may be left out
mag_error = "ai_m.mag"
phase_error = "ai_m.phase"
travel_ms = 3000              # end to end
matched = { load = 42.0, tune = 61.0 }
rf_off = { load = 50.0, tune = 50.0 }   # left out: it stays where it is
reflected_per_pct2 = 0.25     # % reflected, per % away, squared
```

- **Actuation:** each capacitor moves at its travel speed. Held, towards its
  set position, or not at all without one. In auto with forward power of at
  least 0.5 % of the generator's full power, towards the matched point; with
  less, to `rf_off`.
- **Physics:** the reflected share is the generator's `reflected_pct` plus
  the distance from the matched point, squared, times the factor, at most
  100 %. So a tuned match reflects what the demo reflects today. A generator
  with no `[[sim.match]]` does what it does today.
- **Sensing:** the two positions; `tuning` while a capacitor moves; the two
  errors, where wired, by the signed distance times forward power: 2 V with
  all of the travel away at full power. A 0 to 10 V terminal reads a negative
  one as 0. A DC bias is not modelled.
- `NOT_MODELLED` changes its line on reflected power.

The fault rows, read and accepted by the user (step 19.2):

| Fault | On | Layer | Value | What it does |
|---|---|---|---|---|
| `stuck` | a position input | actuation | | that capacitor stays where it is, whatever it is told |
| `no_auto` | the `hold` output | actuation | | in auto it does not move |
| `matched_pct` | a position input | physics | 0 to 100 % | moves the matched point of that capacitor, as another plasma does |
| `dead`, `frozen`, `offset_v` | a position input | sensing | as for a gauge | its position reads wrong; the capacitor is right |

The generator's fault `reflected_pct` still sets the whole share, and with it
set the match changes nothing.

### In the demo tool

- `chamber.match`, on simulated terminals of its own: an EL2624, an EL4002,
  and an EL3062. The two errors are not wired there.
- `rf.on` gains an interlock: `match` is `ready`, with `on_lost = "rf.off"`.
  A match in fault takes RF off. So does a new set position while held with RF
  on, since the match is then `moving`; the process never does that.
- `process` gains recipe parameters:

| Parameter | Of | Type |
|---|---|---|
| `match_start` | step | choice: `auto`, `strike` |
| `strike_load`, `strike_tune` | step | 0 to 100 % |
| `strike_time` | run | time |

- With `strike`, and RF off, a step sets both positions, holds until
  `holding`, turns RF on, waits `strike_time`, and goes to auto. In a step
  whose RF is on already it does as `auto` does.
- Its log gains the two positions. The layout and the run screen gain the
  match; the tool sheet is built again.

### Files that change

- The device file gains `type = "rf_match"`; the bus file gains
  `[[sim.match]]`.
- The demo's recipe shape gains four parameters, and the shipped recipes
  are changed with it. A recipe a station saved before is listed with what
  is missing and cannot run until it is opened and saved again (D99).
- No other file changes its meaning.

### Tests

As the add-device skill lists for every kind. And for this kind:

- The state machine with and without set positions, and one of the pair
  alone refused.
- The simulator: in auto with RF on, reflected power falls to the
  generator's share within the travel time; held away from the matched
  point it stays high; each fault of the table.
- The demo tool through the task: `process` in `auto` ends as it does today;
  with `strike`, RF comes on with the match held and stays on into auto;
  with `no_auto` or a far matched point, `reflected_high` holds the step.

## Steps

- [x] **19.1 The decisions, this document, the roadmap.**
  *Check:* the user has accepted or changed each row of what was "To settle" (rows 10
  to 23 of "Settled", 2026-12-24).
- [x] **19.2 The add-device skill's step 0:** what the tables above leave
  open, and the icon.
  *Check:* the user's yes to each table (2026-12-24).
- [x] **19.3 The state machine and its tests.** `rf_match.rs` in
  `vc-device`, 23 tests.
- [x] **19.4 API, device file, the task;** the readings by name.
  Done with the interlock lists (`ready` is `ConditionState::is_group`), a
  first icon, the tray, `tools/bench/match`, and the kind's document.
  Found: a capacitor that passes its set position for one cycle counts as
  arrived, as the RF generator's power does (assumption MATCH-A12).
- [x] **19.5 The simulator model and its faults.** Measured on the
  development machine, the demo tool with the match behind it against
  without, one simulated hour, five times: the simulator alone 0.88 µs a
  cycle against 0.69, and the task with it, through `pump_down`, 6.2 µs
  against 5.4, 1,600 times real time. With no `[[sim.match]]` no number of
  the demo changes.
  *Check:* the user has read the fault rows before they are built; the
  simulator's tests; `--sim-list` shows the match; `sim_cost`.
- [x] **19.6 Interlocks, behaviors, recipes,** with `ready`. The lists came
  with 19.4. The demo's interlock on `ready` is tried through the task in
  `crates/vc-rt/tests/interlocks.rs`: refused while `moving` and in `fault`,
  RF taken off by either, and left on through a strike that is let go.
- [x] **19.7 Screens:** the icon, the tray, the panel. All are drawn. After
  the user's first look: a line each for load and tune in the tray and under
  the icon, and the icon green in auto and blue while it holds (D196).
  After the second: the icon's corners rounded like the throttle valve's,
  and the outer corners of the bowtie of valves and two-position devices too.
  *Check:* the user looked at it on screen on 2026-12-25.
- [x] **19.8 The demo tool.** `tuning` is
  wired too, to a spare input of the generator's terminal. Every step first
  puts the match in auto, and then holds it if the step strikes from RF off.
  `oxide_etch` strikes at 45 and 58 %; `descum` starts in auto. The tests are
  in `crates/vc-gateway/tests/demo_faults.rs`.
  Found: the tree of `process` is about as wide as the Behaviors tab can show
  at its smallest zoom in a window 1200 points wide. A few more branches and
  it has to be dragged to be seen.
  *Check:* the user ran `process` with `auto` and with `strike`, and with
  `no_auto` set from the start: the generator faulted with RF on and the step
  was held. `no_auto` during a step is tried by the tests.
- [x] **19.9 The kind's document,** with the document-device skill. Written
  in 19.4; what the simulator and the demo add to it came with this step.
  MATCH-A1 and MATCH-A10 say more than they did; the user approved the
  assumptions anew on 2026-12-25.
  Found, on the simulator through the whole task, and nothing changed for it:
  1. `oxide_etch` strikes at 50 W, and the demo's generator allows 100 W
     reflected. A strike that is reflected whole is no fault: its step runs
     its 5 s, and the next one, at 300 W, is held on `reflected_high`
     (a test pinned it until Goal 20, which strikes at 150 W and holds a
     failed strike in its own step, D198).
  2. With `no_auto`, `oxide_etch` runs to its end: 45 and 58 % are near
     enough to the matched point that 22 W of 300 W are reflected.
  3. The document said that `tuning` is off with no RF. It is on while the
     match goes to where it waits. Its line is corrected.
  4. `holding` comes when both capacitors are within `tolerance`, with the
     motors still on for the last of the way, and RF comes on then.
  *Check:* the user approves the assumptions; what was found is listed
  here.
- [x] **19.10 On the bench,** with the match, or with outputs looped to
  inputs if none has come.
  *Check:* with a match, each line of "To find out on a real one" that is
  about it.
  *Result, 2026-12-30,* with outputs looped to inputs, chosen by the user, and
  `apps/vc-bench/tests/bench_match.rs`, whose three tests also run on the
  simulator in CI. The relay's contact was read back by a wire to `di.ch5`. All
  three passed:
  - Held at 40 and 60 %, moved to 0, 12.5, 75, and 100 % while held, let go, a
    failure reported while held and again after Reset, and All off. The
    positions read within 0.4 % of what was set. The contact followed within 20 ms.
  - The wire of the load position pulled while held: `position_lost`. Held again
    without it: `move_timeout`, after 5 s. With it back it held as before.
  - The EtherCAT cable pulled while held: `io_invalid`, `hold` off, and nothing on
    once the bus ran again.
  **Found, not the match's:** when the cable is put back the hold relay can close for
  about 30 ms. The network card kept a frame from the pull. It concerns every
  output, and is an open issue in `docs/target-setup.md`; the user put its fix in
  the roadmap for later.
  Not shown: anything of a real match. The wires arrive at once and never tune.
- [x] **19.11 On the target. Documents, the version.** After 0.18.0.
  *Result, 2026-12-30:* no run was made for this step alone, as for step 18.10:
  the code of this goal was on `main` when 0.17.0 was tagged.
  - **Timing:** the pair of Goal 17 step 17.15 stands for it, accepted by the
    user. Its run A is 0.16.0, from before this goal, and its run B has Goals 17
    to 23 in it: 0 overruns in both, maxima 77 and 78 µs, 99.9 % within 52 and
    55 µs. Neither run had a match on its bus, so the pair does not show what one
    costs in the cycle.
  - **`hold` off:** after each fault, All off, and a lost bus on the bench (step
    19.10), but for the pulse when the cable is put back, an open issue in
    `docs/target-setup.md`. Closing and `kill -9` were not tried with the match
    itself: the EL2624's relays opened after both in Goal 2.
  - **Cost,** on the target, the demo tool with its match: the simulator alone
    0.73 µs a cycle, the task with it 2,789 times real time.
  - The rest is held by tests, which pass, and the kind's document by `--check`,
    its assumptions as approved on 2026-12-25.

An EL3102 or EL3104 goes into the catalogue only when someone taps the two
errors, in a step of its own.

## Acceptance criteria

- A device file with `type = "rf_match"` loads with both set positions and
  with neither; one alone, and each bad key, is refused by name.
- Held at a set position the state is `holding`; a capacitor that does not
  arrive is `move_timeout`, and one that leaves is `position_lost`.
- In auto no position faults.
- After every fault, All off, a lost bus, `kill -9`, and closing, `hold` is
  off.
- The demo's `rf.on` is refused with the match `moving` or in `fault`, with
  the interlock's reason; a match fault with RF on takes RF off; a strike
  going from `holding` to `auto` does not.
- On the simulator `process` runs a recipe with an `auto` step and a
  `strike` step, and the run file has both positions.
- `no_auto` set before a step: the generator faults with `reflected_high`,
  and the process does what Goal 11 says for a device fault.
- `docs/devices/rf_match.md` passes `--check`, and its assumptions are
  approved.
- The simulator stays under 10 µs a cycle on the demo tool, and the task
  with it above 1,000 times real time.
- Timing on the real bus as in every goal.

## Settled

Accepted by the user on 2026-12-24.

| # | Question | Answer |
|---|---|---|
| 1 | The interface | Analog and digital lines, as ENI and RFPP have it; scales in the bus file |
| 2 | Who tunes | The match, by its own magnitude and phase loop |
| 3 | The mode output | `hold`: on to hold, off for auto (D193) |
| 4 | Set positions | Two outputs, optional as a pair, so that a Navio is the same kind without them |
| 5 | Raise and lower contacts | Not driven |
| 6 | Magnitude and phase errors | Optional, shown and logged only (D194) |
| 7 | Strike | Hold at a position, RF on, then auto |
| 8 | RFPP in REM with open contacts | Checked on a real one |
| 9 | Terminals | An EL2624 relay for `hold`; a ±10 V input is added when the errors are wired |
| 10 | The names | The kind `rf_match`; commands `match.auto`, `match.hold`, `match.set_load`, `match.set_tune`, `match.reset` |
| 11 | The states | `auto`, `moving`, `holding`, `fault`; it starts in `auto` |
| 12 | What an interlock asks of it | `auto`, `holding`, or `ready`, which is either |
| 13 | A fault | Always lets go, `hold` off; no `on_fault` key |
| 14 | The set position outputs in auto | Keep their values after the first hold; 0 after a fault, All off, and a lost bus |
| 15 | `tuning` | Shown only. Never "tuned", and no fault when it does not end |
| 16 | `failed` | A fault, `match_failed`, in every state |
| 17 | DC bias | A reading only, where wired |
| 18 | What RF on requires in the demo | The match `ready`, with `on_lost = "rf.off"` |
| 19 | The match in a recipe | `auto` or `strike` for each step; holding through a whole step is by hand only |
| 20 | On hold and on abort | RF off, then `match.auto` |
| 21 | The simulator's match | One matched point; the generator's share plus distance squared; its `reflected_pct` fault overrides |
| 22 | One match or two | One in the demo. A second is a second device |
| 23 | The release | 0.19.0, after 0.18.0 |

## Step 19.2

Accepted by the user on 2026-12-24, all of it, the fault rows under "The
simulator" with it.

| # | Question | Answer |
|---|---|---|
| 1 | A command that asks for what is so (`match.auto` in `auto`, `match.hold` while holding) | Taken, and changes nothing; no time starts again |
| 2 | A new set position while `moving` | Taken; `move_timeout_ms` starts again |
| 3 | Reset | To `auto`. The set positions are kept, for the next hold |
| 4 | `failed` still on at Reset | Taken, and it faults again after the filter, as the generator's `overtemp` does |
| 5 | Tolerance | `tolerance`, in % of travel, the same everywhere; 2 where it is left out |
| 6 | Times | `move_timeout_ms` and `deviation_ms` have to be given with set positions; `input_filter_ms` is 50 where it is left out |
| 7 | Presets in the device file | `load_preset` and `tune_preset` have to be given with set positions |
| 8 | What the demo's process logs | The two positions, not the set positions |
| 9 | The icon | The OTC set has none for a match. A box with two variable capacitors, drawn for this goal; the user looks at it in 19.7 |
| 10 | The simulator's faults | The rows under "The simulator" |

What the kind takes to be true of the hardware. Each becomes an assumption
in its document (19.9):

| About | Assumption |
|---|---|
| Hardware | With `hold` off the match tunes by itself whenever it sees enough RF |
| Hardware | While held it does not tune, and goes to the voltages it is given, or stays where it is |
| Hardware | It limits its own travel: a set position at either end does no harm |
| Hardware | The position signals are where the capacitors are, not where they were told to go |
| Hardware | Moving a capacitor with RF off does no harm at any speed the match has |
| Wiring | Load and tune are not swapped. Set positions and readings both swapped look healthy |
| Wiring | A broken position wire reads 0 V, which is a position. It shows only while held |
| Wiring | `hold` is a relay contact into the match's own circuit |
| Process | A strike is long enough once `strike_time` is over. Nothing sees whether the plasma lit but the generator's reflected power |

## Risks

| Risk | Mitigation |
|---|---|
| The match that comes has another interface | The table of five is read first; step 19.10 is the first that needs one |
| `hold` off does not tune on some match | Written as an assumption; asked of the RFPP by name in 19.10 |
| 24 V reaches a 5 V or pulled-up mode line | The document's wiring notes say a relay contact, and the bench set-up uses an EL2624 |
| A small error reading is taken for a match | Nothing acts on it, and the document says that it is zero with RF off |
| The simulator's match is taken for a plasma model | "Not in this goal"; `--sim-list` says what is modelled |
| A change to `[[sim.rf]]` moves the demo's numbers | A tuned match reflects the generator's share of today; what differs while it tunes is listed |
| A station's saved recipes lack the new parameters | D99 stops them until they are saved again; the goal's last step says so in the release |
