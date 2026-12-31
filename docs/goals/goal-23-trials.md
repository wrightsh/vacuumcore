# Goal 23 — Trials: judging behaviors under faults

Status: done; steps 23.1 to 23.12, version 0.23.0 (2026-12-30), with two
criteria not met as written and accepted so by the user (step 23.12). Written 2026-12-28 from the sketch in `ROADMAP.md`
("Trials: judging behaviors under faults"), the aim in Goal 18's document,
and the code as it is. The user went through the rows of "Settled" the same
day (D221 to D226). One is left open on purpose: which faults are made at the
bench (row 17), until step 23.10.

Written against the repository at 0.16.0 with Goal 22 done to step 22.8;
of 22.9 only the version is left.

## Where this stands (for whoever picks it up)

- This is the third of four goals with one aim (Goal 18, "The aim"). Goal
  18 gave faults at run time, the plant's true values, and three layers.
  Goal 22 gave a window on them, a pause, and a line in the log. State
  definitions in the task come after this goal and are a sketch in
  `ROADMAP.md`. Read that sketch before changing the scope here: it reads
  the `definitions` this goal writes.
- Step 23.1 is done. The steps below say what is built.
- What a trial needs is already there: `SimBackend::set_named` and
  `backend_mut()` (Goal 18 kept the second "which the headless trials will
  too"), `SimBackend::plant`, `PlantDescription::value`, and a task that is
  stepped with no pacing in `crates/vc-rt/examples/sim_cost.rs` and
  `crates/vc-gateway/tests/demo_faults.rs`.
- The demo's seven faults of step 18.8 were run and read by hand. Its
  findings 1 and 2 are the first things the trials have to find by
  themselves.

## Why

The simulator can break any part at any moment, and it knows what is true
behind a sensor that lies. Seven cases were run through the demo tool in
Goal 18 and a person read each one. That does not scale: the demo tool has
13 behaviors and about 120 faults to set (counted by hand from its bus
file; step 23.3 has the runner's count), and a fault matters differently at
each step of a behavior.

Running them all is the easy part. A simulated minute of the whole task
takes about 20 ms. The hard part is saying, with nobody reading, whether a
run did what we want. That needs "what we want" written down once, in a
form a program can check and a person can approve. This goal is that
writing, the judge that reads it, and a document of every verdict that CI
keeps true.

## Outcome

1. **A headless runner,** in a crate of its own, `vc-trials`. It builds a
   tool from its folder as the applications do, steps the real cyclic task
   on the simulator with no pacing, no gateway, and no thread, and sets one
   fault at one cycle.
2. **What we want, authored and approved:** the tool's hazards; what each
   settled state of a system means; and the rest each behavior must leave
   when it fails or is aborted.
3. **A judge.** Each run is compared with the same behavior with no fault
   and put in one class: masked, detected at rest, detected but not at
   rest, detected with a hazard, silent, or hang.
4. **Faults from the table.** Every fault `--sim-list` names for the tool
   is tried against every behavior it can reach, at every node of the
   behavior's tree and at a few times in each wait. No case is written by
   hand.
5. **A built document per tool,** `docs/trials/<tool>.md`: behaviors
   against faults with a class in each cell, the failing cells first with
   their timelines. The same bytes each time.
6. **CI keeps it true,** in a job of its own, on Linux. A change cannot
   be merged while a cell has changed class or an authored line is
   missing. The user approves the classes and the authored lines with
   `--approve`; an agent never does (D171).
7. **The evaporator gets its trials from its files alone.** No Rust is
   written for it but its line in the list of built-in files. That is the test that the trials are not made for the
   demo tool.
8. **A failing cell replayed live** in the simulator window, paused one
   cycle before its fault.
9. **A few faults confirmed at the bench,** chosen by the user, so that it
   is plain which cells rest on the model alone.
10. **A changed behavior, checked.** For a tool anywhere, with the files it
    would start with: one command runs the changed behavior against its
    faults and lists the cells whose class moved.

## Not in this goal

- **Any change to control.** The task, the devices, the interlocks, and the
  trees do what they did. The task does not read a definition: that is the
  next goal. Nothing in `vc-rt`, `vc-system`, or `vc-gateway` is given the
  plant.
- **A fix for what a trial finds.** A failing cell is a finding: listed,
  approved as what the tool does today, and fixed in a change of its own
  (AGENTS.md, "The simulator"). The goal is done with failing cells in the
  document.
- **New models and new faults.** The table is what Goals 18 to 21 made it.
  A hazard that the model cannot show is listed as such: a turbo's exhaust
  behind a shut foreline valve is one, and waits for the gas network.
- **Two faults at once, as a rule.** Pairs square the count. A named case
  with two faults can be written by hand (row 13).
- **Random runs, noise, and tolerances swept.** Every run is chosen by
  rule, so the same files give the same runs.
- **A fault that goes away again.** A fault is set once and stays. So
  finding 3 of step 18.8, valves that open by themselves when the air
  comes back, is not something a trial can show yet, and the document says
  so.
- **Retry.** A held behavior is aborted by the runner. What a retry does
  under a fault that is still there is a later question.
- **Recipe values swept.** A behavior with a recipe is tried on the recipes
  named for it.
- **A screen for the verdicts** in `vc-operator`. The document is the
  screen. The window gains only the replay.
- **Trials from the installed program.** `cargo xtask trials` is a
  developer's command: it needs the source and a Rust toolchain, and is
  pointed at a tool's files or a copy of them. Running them at a station,
  with no checkout, is for `vc-cli` in the service split.
- **A tool that is not simulated.** A tool whose bus file has no `[sim]`
  entries, or that has no `trials.toml`, has nothing to run against, and
  the command says which is missing.
- **A fault on the real bus.** Nothing here is reachable from the EtherCAT
  backend.

A hazard list is equipment protection written down. It is not a safety
case, and a table full of passes shows the logic against the model, not
the hardware (AGENTS.md, safety rules). The document says so at its top
and prints `NOT_MODELLED` as it is written.

## What is there today

- **Stepping a tool with no clock.** `demo_faults.rs` builds the demo tool
  with a gateway and steps `CyclicTask::step`; `sim_cost` does it with no
  gateway and hands the two starting commands to `step` as requests. Both
  build from the `DEMO_` constants of `vc-config`, not from a tool folder.
- **Cost,** from step 22.9 on the target, with no pacing: the demo tool
  3.65 µs a cycle, 2,737 times real time; the evaporator 3.24 µs, 3,083
  times.
- **Faults.** `SimBackend::faults_of` and `SimHandle::faults` list every
  fault a tool's parts take, each a row of `FAULTS` with its range.
  `SimFault::parse` reads one as `--sim-fault` writes it.
- **Truth.** `PlantSnapshot::values`, found by `PlantDescription::value`
  with a part's kind, its signal's name, and a truth's name (`pressure`,
  `foreline`, `position`, `speed`, `entering`, `lit`, …). `vc-sim` names
  signals and never a device (D188).
- **What the tool noticed.** The event ring: `Failed`, `Aborting` with its
  cause (`Failure`, `DeviceFault`, `Trip`), `Held`, `Halted`, `Trip`,
  `State`, `InstrumentLost`. A device in Fault is in the snapshot
  (`DeviceStatus::is_fault`), with no event of its own.
- **States.** A state is a claim made by `set_state` (D74). It goes
  `unknown` on a device fault, a trip, a failure, a stop, Manual, All off,
  and a lost bus, and on nothing else.
- **The condition language.** `Condition` in `vc-api`: a device's settled
  state, a threshold on a gauge or a temperature, an indexer's pocket, a
  digital input. Interlocks, `check`, and `wait_until` use it, and the
  gateway evaluates it from a snapshot to grey a button.
- **Results.** `vc_gateway::results::calculate` is a function of a run's
  header and rows, with no clock.
- **Authored, checked, approved.** Goal 16's way: a file an agent drafts,
  checks for completeness, a digest, and `--approve` that only the user
  runs (`vc-devdoc/src/authored.rs`, `xtask/src/device_docs.rs`).
- **Nowhere is a hazard written.** The reasons for the demo's interlocks
  are comments in `tools/rie/devices.toml`. No file says what
  `high_vacuum` means, or what a failed `pump_down` must leave.

## Design for this goal

### Where things live

```
crates/vc-trials    new: the runner, the judge, the document. Depends on
                    vc-rt, vc-sim, vc-config, vc-api, and vc-gateway for
                    its results function alone. It is handed a tool that
                    is loaded, so `vc-host` can depend on it. No egui, no
                    thread of its own in a run
crates/vc-rt, vc-system, vc-device, vc-sim
                    + a task can be copied (row 29), and nothing else
crates/vc-config    + `trials.toml`; `definitions` and `rest` in a
                      behavior file, parsed and checked, compiled into
                      nothing
crates/vc-gateway   + a save keeps the two new keys
crates/vc-host      + `--replay`, on the simulator only (step 23.9)
xtask               + `cargo xtask trials`; `ci` runs its check last, and
                      `ci --no-trials` leaves it out. It finds a tool's
                      files through `Locations`
.github/workflows   + a second job, on Linux alone, for the check
tools/<name>/       + trials.toml; the two keys in behaviors/*.json
docs/trials/        new: <tool>.md, built; <tool>.approved, written by
                    `--approve` alone
```

`xtask` loads the tool with `vc-host`, as an application does. No new
dependency outside the workspace: cells are shared out to threads
with `std::thread::scope`, and the digest is the `blake2` of Goal 16.

### Words

| Word | Meaning |
|---|---|
| Trial | One run: a behavior, one fault, the cycle it is set in |
| Reference | The same behavior from the same start with no fault |
| Point | A moment in the reference at which a fault is set: a node's start, a share of a wait, before the start, after the end |
| Cell | One behavior against one fault with one value: all its points |
| Hazard | A condition on the plant's true values that must not hold, or not for longer than a time |
| Definition | What a system's state means, in the condition language |
| Rest | What a behavior must leave when it fails or is aborted |
| Actual | A true value of the plant, named by the device in front of it. The window's word (D218) |
| Class | What the judge says of a trial or a cell |
| Dwell | The time a run is watched after it has ended |

### What is authored

Three things, in two places. An agent may draft them; the user approves
them, as a kind's assumptions (D169).

**1. Hazards, per tool,** in `tools/<name>/trials.toml`:

```toml
format = 1

[[hazard]]
id = "RIE-H1"
title = "The turbo turns, open to a foreline above 1 Torr"
when = [
  { actual = "chamber.tmp.speed", above = 0.5 },
  { actual = "chamber.v_fore.position", above = 0.0 },
  { actual = "chamber.g_fore.pressure", above = 1.0 },
]
for_ms = 0
source = ["D89"]

[[hazard]]
id = "RIE-H2"
title = "The gate is open to a turning turbo above 0.1 Torr"
when = [
  { actual = "chamber.v_gate.position", above = 0.0 },
  { actual = "chamber.tmp.speed", above = 0.5 },
  { actual = "chamber.g_chamber.pressure", above = 0.1 },
]
for_ms = 2000
source = ["D92", "goal-08"]
```

- A hazard is the damage an interlock exists to prevent, written once for
  every behavior and every fault. It names no behavior and no fault.
- `when` is a list that must all hold. With `any`, a second list, at least
  one of its two or more must hold too. `for_ms` is how long it may: 0 for
  never. The gate's trip takes 0.7 s to send and the valve 0.8 s to shut
  (step 18.8), so the second hazard above is one that needs a time.
- `actual` is a device and one true value of the part behind it. For a
  gauge it is `pressure`, the pressure of the volume it is on, whatever the
  gauge reads. `cargo xtask trials --tool <name> --list` prints every name
  that can be written, from the description, as `--sim-list` does.
- An id is kept for good and never used again, as an assumption's. A
  `source` must exist: a decision (`D89`), a goal (`goal-08`), `manual: …`,
  or `bench: …`, as in a device document.
- A hazard whose condition holds in a reference run is an error in the
  hazard or a finding in the behavior. Either way it is shown before any
  fault is tried.

**2. Definitions, per system,** a new key of `<system>.json`:

```json
"definitions": {
  "high_vacuum": { "conditions": [
    { "device": "v_gate", "state": "open" },
    { "device": "tmp", "state": "at_speed" },
    { "device": "v_rough", "state": "closed" },
    { "device": "v_vent", "state": "closed" },
    { "device": "g_chamber", "below": 1e-4 }
  ] },
  "process_aborted": { "none": "says what was done, which no reading shows" }
}
```

- The conditions are the ones `wait_until` takes, checked by the same
  code against the system's own devices (D74). The task does not compile
  them in this goal, so there may be more than the 8 that a node takes.
- A state that a behavior ends on with success has a definition or a
  `none` with its reason. An in-between state (`pumping_down`) may have
  either or nothing (row 6).
- **The tool's states** are defined in `tool.json` by the states of its
  systems, since a tool's tree names no device (D74): `"ready": {
  "conditions": [ { "system": "chamber", "state": "gas_flowing" } ] }`. By
  the readings, the system says that state. On the plant, that state's own
  definition holds there too (row 28).

**3. Rest, per behavior,** a new key beside `on_abort`:

```json
{ "name": "vent", "rest": { "conditions": [
    { "device": "v_vent", "state": "closed" }
] } }
```

- The same language. A behavior that can fail has a `rest`, or a `none`
  with its reason.
- A tool behavior has none. When it fails, the rest of the system behavior
  that was running, or that ran last, is what has to hold (row 28).

The same file also holds what the runner cannot know:

```toml
[[trial]]
behavior = "chamber.process"
recipe = "descum"
from = ["chamber.pump_down"]

[[fault]]
on = "chamber.g_chamber"      # the chamber, by its gauge's device
fault = "leak"
values = [1.0, 5.0]

[[unseen]]                    # a hazard the simulator has no part for
title = "The gate valve closes on the robot arm"
why = "nothing is simulated of the arm"

[[untried]]
on = "chamber.mfc_ar"
fault = "offset_v"
why = "the flow checks of Goal 13 are its test"
```

- A `[[trial]]` says where a behavior starts from: the behaviors run
  before it, each to success, and its recipe. A behavior with no row is
  tried from the tool as it starts.
- A fault that takes a value is tried at the `values` given for it. One
  with no value is tried with no line here. `force` is tried at 0 and 1 on
  every digital input, which is how a switch fails (Goal 18), and on no
  analog input unless a line asks. A status bit of an analog terminal (the
  demo has 48) always reads 0, so it is tried at 1 alone (row 12). One that
  marks no input, or the inputs that another one marks, and that nothing else
  reads, is under "Not tried" with that reason (row 15).
- An `[[unseen]]` is a hazard that the simulator has no part for: no line can
  stand for it, and the document lists it under "What a trial cannot show".
- What is left out is said, with the reason: a behavior, a valued fault,
  or a fault on one part. The document lists it under "Not tried".

### A condition, on the plant

A definition and a rest are written as the tool sees things: `v_gate` is
`open`. The judge asks each twice: by the tool's readings, and by the
plant. For the second, `vc-trials` has one table from a condition to the
true value that answers it:

| Condition | On the plant |
|---|---|
| A valve, a two-position device, or a contactor at an end | Its position is at that end |
| A turbo `at_speed` or `stopped` | Its speed is full, or none |
| A gauge above or below a pressure | The pressure of the volume it is on |
| A temperature above or below | The instrument's or the cryo pump's temperature |
| A cryo pump `cold` | Its temperature is below the device's `cold_below_k` |
| An RF generator `on` or `off` | It gives forward power, or none |
| An MFC `idle` | No gas enters through its line |
| An indexer at pocket n | Its pocket is n |
| A rotation drive `stopped` or `running` | It stands still, or turns |
| Anything else | By its reading only |

- "None" is less than a reading could show: under 1 W for a generator and
  under 0.1 sccm for a gas line, since a lag never quite reaches 0.
- The table is a `match` over the device kinds and their settled states,
  so a new kind does not compile until it has its line, or says "by its
  reading only". The add-device skill gains the step.
- A condition judged by its reading only is listed in the document. A
  digital input that nothing writes (the demo's `arm_home`, the
  evaporator's `door_closed`) is always one.
- A hazard is never judged by a reading. One that names a device with no
  part behind it is refused, but for row 5.

### A trial

1. The tool is built by the code that starts it, with the simulator and
   its loopback, and stepped as it starts. Its files are the tool
   folder's, or with `--as-started` the ones an application would start
   with (see "Which files are read").
2. Every system goes to Behavior. The behaviors of `from` run, each to
   success.
3. The behavior is started, with its recipe, by a request handed to
   `CyclicTask::step`. No gateway takes part, so no access level and no
   file is written. Interlocks are in the task and act as ever.
4. At the point's cycle the fault is set with `backend_mut()`, before
   that cycle's `receive`, as the handle would.
5. The task is stepped until the run has ended and the dwell has passed,
   or until the time allowed is over.
6. A run that is `Held` is sent Abort in the next cycle, as an operator
   who gives up would.

**A copy, and not a new start.** The reference is run once. At each point
the whole task is copied, simulator and all, and each fault is tried on a
copy, so that nothing before the point is run again. For this the control
crates (`vc-rt`, `vc-system`, `vc-device`) and `vc-sim` gain the means to be
copied and nothing else: no application uses it, and a test holds a copy to
its original, cycle for cycle (row 29).

Each cycle the runner keeps the events, the tool's snapshot, and the
plant's. It reads no clock. A trial is a function of the tool's files, the
fault, and the cycle.

**The reference** is steps 1 to 5 with no fault. It gives the points, the
values to compare with, and the time a run may take. It is judged too: it
must succeed, with no hazard, and what it finds is the document's first
table.

**Points,** from the reference:

- `before`: one cycle before the start, so the fault is there already.
- Each node of the tree, in the cycle it first runs; in a `steps` node,
  once in the recipe's first step and once in its last. The steps between
  are run and not tried, and the document says so: a fault that matters only
  there is not found.
- In each leaf that runs longer than 1 s (a `wait`, a `wait_until`, a
  command that waits for a state): at 10 %, 50 %, and 90 % of the time it
  took.
- `after`: 1 s after a success, with the state claimed and nothing
  running. This is where a leak at high vacuum is.

Points that fall in one cycle are one point.

**Which faults meet which behaviors.** A system's behavior meets the
faults of the parts behind that system's devices, of parts no device has,
of the bus, and of the air. A tool's behavior meets every fault. A part is
given to a system by the device that has its signal, looked up outside
`vc-sim` as `--sim-list` does.

### The judge

What counts as **noticed**, from the fault's cycle on:

- a device of the tool goes to Fault;
- an interlock trips;
- the behavior fails, is aborted by the task, is held, or is halted;
- an instrument is lost, or the bus is;
- the task takes no start;
- a result of the run is out of its limit or has no value (row 11).

Then, in this order:

| # | Class | When | Verdict |
|---|---|---|---|
| 1 | Hang | The run has not ended in the time allowed | Fail |
| 2 | Detected, hazard | Noticed, and a hazard held | Fail |
| 3 | Detected, not at rest | Noticed, no hazard, and the behavior's rest does not hold on the plant at the end of the dwell | Fail |
| 4 | Detected, at rest | Noticed, no hazard, rest reached | Pass |
| 5 | Silent | Not noticed, and one of: a hazard held; the state claimed is denied by its definition, by the readings or by the plant; the plant differs from the reference | Fail |
| 6 | Masked | Not noticed, and none of those | Pass |

Class 3 is not in the roadmap's table. Without it a behavior that fails
and leaves the vent valve open has no class.

- **The time allowed** is the reference's time, the longest time-out in
  the behavior's trees, and 60 s more. So a node that times out is a
  failure and never a hang; a wait with no time-out is where a hang is.
- **The dwell** is 30 s, and hazards are watched to its end: what a
  failed behavior leaves running is where some of them are.
- **Rest** is asked of the plant, since a device in Fault no longer says
  where it is. A rest condition on the very part that has an actuation
  fault is not counted, and the cell says so: no behavior can shut a valve
  that is stuck open (row 9). A hazard is never excused. At the point
  `after` nothing is running and no rest is asked.
- **A claim** is asked twice, at the `set_state` and at the end of the
  dwell, each by the readings and by the plant. What the reference already
  shows is the reference's finding and is not counted again in a cell.
- **"The plant differs"** is asked where the behavior itself says that
  things are now as wanted: at the end of every `wait` and `wait_until`,
  and at the end of the run. There the actual value behind each entry of
  the behavior's log shape (Goal 12) is compared with the reference's at
  the same node and step (for an MFC's flow, the gas that enters the
  chamber; a set point has none and is passed over), and differs when it is more than 5 % away, or
  more than 1 % of the reference's largest value where that is more.
  A behavior with no log shape is compared on its definition alone, and the
  document says so. Readings are not compared: a gas line that delivers
  80 % reads right, and is the fault this is for.
- **A run that only takes longer** is Masked, and the cell has the time.

**A cell's class** is the worst of its points, and it has the count of each.
Any Fail is worse than any Pass: Hang; Detected, hazard; Detected, not at
rest; Silent; Detected, at rest; Masked. (The table is the order the questions
are asked in. Taken for the worst first, it would let a point that passes hide
one that is Silent: step 23.5.) The approved file keeps the cell's class and a
letter for every point.

**What has changed** is asked in two ways, since a tree that gains or
loses a node has other points:

- A behavior whose points are the ones approved is compared point by
  point. A change at one point is seen, even where the cell's class is
  the same.
- A behavior whose points have changed is compared cell by cell, by
  class. The check says that its points changed, and lists apart the
  cells whose class moved, each from what to what. With none of those the
  edit changed nothing that the judge can see.

**What is expected,** from reading the files and from step 18.8, not from
a run:

- A leak of 1 Torr·l/s at `after` of `pump_down` is Silent: 4 mTorr and
  `high_vacuum` (finding 1). The next goal's result is this cell moving to
  Detected.
- The chamber gauge `dead` at `after` is Silent by the plant only where a
  leak is there too, which is two faults: a named case (row 13, finding 2).
- The demo's `gas_off` claims `high_vacuum` in the cycle its gas valves are
  shut, with the chamber near 2 mTorr: a claim its definition denies, in the
  reference itself. That is a finding before any fault is set, and the next
  goal would fail that `set_state`. (`pump_down`, which was expected here
  first, is below 1e-4 Torr when it says so: step 23.4.)
- A roughing valve stuck open in `pump_down` is noticed, and the roughing
  pump goes on pumping the chamber. Whether that is at rest is the first
  use of row 9.

### The document

`docs/trials/<tool>.md`, built, never edited:

1. The fixed words: a model, not the hardware; not a safety case. What
   the simulator leaves out, as `NOT_MODELLED` has it.
2. What was run: behaviors, faults, points, trials, and the count of each
   class.
3. The hazards, the definitions, and each behavior's rest, as authored,
   with the day they were approved.
4. The references: each behavior's outcome, time, and findings.
5. **The failing cells,** worst first. Each has its three values, the line
   that replays it, and a timeline in bus time: the fault, each event, each
   hazard from when to when, the claim, and at the end the actual values
   beside what the tool reads.
6. **The table:** a row for each fault, by system and device; a column for
   each behavior; a letter in each cell, and a dash where they do not
   meet.
7. Not tried, with each reason. Judged by a reading only. What a trial
   cannot show: hazards the model has no part for, and a fault that goes
   away again.

Numbers are printed to three figures, so that the last bit of a pressure
is not in the bytes.

```
cargo xtask trials [--check] [--tool <name>]
cargo xtask trials [--check] --tool <name or folder> --out <folder>
cargo xtask trials --tool <name or folder> --check --behavior <system>.<behavior>
cargo xtask trials --tool <name or folder> --list | --authored
cargo xtask trials --tool <name or folder> --cell <id>
cargo xtask trials --approve <name>
cargo xtask trials --approve <name or folder> --out <folder>
                   # --as-started with --check, --cell, --list, --authored
```

- A cell's id is what a person would say:
  `chamber.pump_down / chamber.v_rough:stuck @ n4+50%`. A fault is named
  by its device where one has its target, and the `--sim-fault` line is
  printed beside it.
- `--check` runs every trial of the built-in tools, compares the
  documents byte for byte, and names what is wrong: a cell whose class
  changed, from what to what; a state, a behavior, or a valued fault with
  no line; a hazard that names nothing; authored lines changed since they
  were approved.
- `--approve`, run by the user and never by an agent, writes
  `docs/trials/<tool>.approved`: the day, a digest of what is authored
  (hazards, definitions, rests, and the trial, fault, and untried lines,
  as parsed, so that a save which only reorders a file changes nothing),
  and a letter for each point of each cell. It refuses a tool with any
  other problem, so what is approved is whole. It also refuses while the
  document is not the one its trials give, so what is approved is what was
  read.
- A failing cell can be approved. It is then a finding the user has seen,
  pinned: CI fails when it changes, in either direction.
- **A tool outside the repository** has its document and its approved
  file in the folder `--out` names, and `--check` and `--approve` work
  there as they do in `docs/trials/`. Nothing is written into a tool
  folder (D158). `--approve` is still the user's.
- **`--behavior`** runs one behavior's cells, and those of every tool
  behavior that runs it, and compares only those. It builds no document:
  it prints what changed, with each changed cell's timeline. This is the
  check after an edit, and takes seconds where the whole tool takes
  minutes.

### In CI

Step 23.3 measured the trials, and the user made two cuts (row 15). The limit
is 15 minutes, its build apart, checked on the CI machine in step 23.6.

The trials are checked for every change, apart from the code's own checks
and beside them.

- **A second job** of `.github/workflows/ci.yml`, on `ubuntu-latest`
  alone: `cargo xtask trials --check`, built in release. It runs beside
  the job there is and is needed for a merge, as that one is. (The user
  marks it so in the repository's settings on GitHub.)
- **The job there is** runs `cargo xtask ci --no-trials`, on Linux and
  macOS as today, in a debug build, and takes what it took. The tests of
  the runner and the judge are ordinary tests and stay in it.
- **Why apart:** the trials need a release build, which the tests do not
  make: the task runs some 2,700 times real time in release, and far
  slower in debug. And a test that broke is mended, where a cell that
  changed class may be a finding to approve; the two should not be one
  red mark.
- **Why Linux alone:** the document is to be the same bytes each time,
  and the simulator's `exp` and `ln` are each platform's own. Linux is the
  target's system, so its bytes are the ones that count.
- **At a desk** `cargo xtask ci` still runs everything, the trials last,
  so there is one entry point (AGENTS.md). On a system other than Linux
  the check compares classes and not bytes, and says so (row 27).
- Not chosen: a run each night, or on request. A class that moves a day
  after the change that moved it is hard to trace back.

### Which files are read

- **By default, what ships:** the tool folder alone. CI and the documents
  in the repository never depend on what a machine has saved.
- **With `--as-started`,** the files an application would start with for
  that tool on the simulator, found through `Locations` in `vc-host` and
  nowhere else: a behavior saved from the Behaviors tab is in station
  data, and this is how it is the one that is tried. The file flags of
  the applications (`--behaviors` and the like) are taken too, and come
  first, as there.
- Either way the output begins with each file that was read and where it
  is, as `--where` prints them, so that nobody takes a verdict on the
  shipped tree for one on the tree they edited.
- A station's files on a real tool are tried from a copy of them, on a
  development machine. The copy needs the tool's `[sim]` entries.

### After a change to a behavior

1. Edit the behavior, on the Behaviors tab of the simulator or in its
   file.
2. `cargo xtask trials --tool <name or folder> --check --behavior
   chamber.vent`, with `--as-started` if it was saved from the tab, and
   with `--out` for a tool outside the repository.
3. Read what it lists. No cell whose class moved: the edit is as it was
   to every fault at every point. Otherwise each such cell has its old and
   new class and its timeline, and its id replays it.
4. A change that was meant is approved by the user. One that was not is a
   fault and a cycle to look at.

It says nothing of what the edit was for. A new step that does the wrong
thing with no fault set is found by the reference only where a hazard, a
definition, or a rest speaks of it.

### Replay

A failing cell is a behavior, a fault, and a cycle.
`vc-operator --tool <name> --replay <cell id>`, on the simulator only:

- Before the cyclic thread starts, the application steps the task with
  no pacing through the same steps as the trial, by `vc-trials`' own code,
  to one cycle before the fault. So it is the trial, cycle for cycle.
- It then starts paced and paused, with the simulator window open and the
  fault among the faults to come. The person steps into it (D220).
- The log has one line of the kind `sim`, event `replay`, with the cell
  and the cycles run. The commands of those cycles went to the task as
  the runner sends them, not through the gateway, and the line says so.
- The window still sends no command. On the real bus the flag is refused
  by name.

The goal can be cut before this step. A cell then replays by hand, from
the `--sim-fault` line and the time in its timeline.

### Files that change

- New: `tools/rie/trials.toml`, `tools/evaporator/trials.toml`, each in
  `BUILT_IN_FILES`; `docs/trials/`.
- `.github/workflows/ci.yml` gains a job, and its first job the flag
  `--no-trials`.
- A behavior file gains `definitions` and, in a behavior, `rest`. A file
  of 0.22 loads as it did. A reader of 0.22 refuses a file with the new
  keys, as it refuses any unknown key; below 1.0 a minor release may do
  that (AGENTS.md).
- A save from the Behaviors tab keeps both keys, as it keeps a shape. They
  are shown there and not edited on screen (row 16).
- No device, bus, recipe, layout, or run file changes. Nothing is added
  to the cyclic task, the snapshot, or the command log but the `replay`
  line.

### Tests

- **The runner:** a reference of each demo behavior is the run through
  the gateway of `demo_faults.rs`, snapshot for snapshot. Two runs of one
  trial are equal. One thread and many give the same document.
- **The judge, on made runs:** each class from a hand-made list of events
  and values; each tie in the order of the table.
- **The judge, judged.** A judge that passes everything is worth nothing,
  so the demo tool is broken on purpose, in copies of its files, and the
  class has to move:
  - the gate's `on_lost` removed: a leak of 5 at `after` goes from
    Detected to Silent, with hazard RIE-H2;
  - `vent`'s `on_abort` removed: the chamber gauge `dead` in its wait goes
    to Detected, not at rest, with the vent valve open;
  - the time-out of `pump_down`'s `wait_until` removed: the roughing pump
    off (`pump_off`) goes to Hang;
  - a gas line at `delivers_pct=80` in `process`, with nothing broken:
    Silent, by the plant and not by a reading.

  These are from reading the files. Step 23.5 replaces any that a run
  shows to be otherwise, with the reason.
- **The files:** each bad key, an id used twice, a hazard on a device with
  no part, a definition on another system's device, a state with neither a
  definition nor a `none`: each refused by name.
- **A new kind** without its line in the table does not compile.
- **A changed behavior:** a node added to `vent` that changes nothing
  gives "points changed" and no cell; the vent valve no longer shut by its
  `on_abort` gives the cells that moved, and only those. (The close of the
  roughing valve, named here first, is no such edit: `pump_down` has shut that
  valve already, and no cell moves.) With
  `--as-started` a behavior file in station data is the one tried, and
  without it the tool folder's is. A folder outside the repository is
  checked and approved in its `--out` folder.
- **Approval:** as `authored.rs` tests it: not approved, approved, changed
  after, approved again; a file with a problem is refused.

## Steps

- [x] **23.1 Decisions and this document.** The rows of "To settle"; the
  decisions from D221; the roadmap's entry with its number; AGENTS.md's
  scope rule.
  *Check:* the user has accepted or changed each row.
  *Result, 2026-12-28:* every row answered, two of them "later" (15 and 17).
  Rows 28 to 30 were added from what the code showed: the tool's behaviors,
  the copy, and the evaporator's line in the list of built-in files.
- [x] **23.2 Actual values by device.** `vc-trials` with the resolver from
  `<system>.<device>.<truth>` to a place in the plant snapshot, the table
  from a condition to the plant, and `--list`.
  *Check:* the user reads `--list` for the demo tool and the evaporator.
  *Result, 2026-12-28:* the user read both lists and found them right. `cargo xtask trials --tool
  <name or folder> --list`. What the lists showed:
  - The simulator has an RF generator's power in volts, as it is on the analog
    line. Here it is in watts, through the scale of the forward power's input,
    so a hazard is written in watts. The simulator window shows volts still.
  - Nothing is simulated behind `v_h2` in the demo, nor behind the shutter and
    the dome's contactor in the evaporator. The dome turns by its speed alone,
    whatever its contactor does.
  - By reading only: an MFC or a throttle valve `controlling`, a match's
    states, a cryo pump `off`, a drive `parked`, an indexer `at_position`
    without a pocket, and a temperature controller's states.
  - A drive `stopped` or `running` was added to the table: its speed answers.
- [x] **23.3 The runner.** A tool from its folder with no gateway; the
  reference; the points; the copy, with its test; a trial; the threads. The
  count of faults, cells,
  and trials of both tools, and the time they take, written here.
  *Check:* the runner's tests; the seven cases of step 18.8 give the
  numbers they gave; the user settles row 15 from the times.
  *Result, 2026-12-28:* the runner is in `vc-trials`
  (`bench.rs`, `faults.rs`, `run.rs`), and a task's copy is
  `CyclicTask::copy`.
  - A reference is the run made through a gateway, snapshot for snapshot:
    `pump_down`, `vent`, `process` on `descum`, and the tool's `prepare`. A
    copy is its original, on both tools, with its events and rows. The cases
    of step 18.8 give their numbers.
  - A device can have one fault on several signals (a match's two
    capacitors), so a fault's name has the signal where the device does not
    settle it: `chamber.match[ai_m.load]:stuck`.
  - A held run is aborted where it is held: the system's behavior, also when
    the tool started it.

  Counted, with one value for each fault that takes one (`cargo run --release
  -p vc-trials --example trials_cost`):

  | | Demo tool | Evaporator |
  |---|---|---|
  | Rows of the fault table | 148 | 128 |
  | Faults with a value, on the chamber's behaviors | 141 | 140 |
  | Behaviors | 13 | 5 |
  | Trials | 68,864 | 10,220 |
  | Computing, from a sample | 2,760 s ± 90 | 1,540 s ± 520 |
  | On 4 threads of the target | 11.5 minutes | 7.2 minutes |
  | Without the copy | 2.5 times that | 1.2 times that |

  The sample was 25 s for each tool. Where the time goes: 85 % of the demo's
  is its two flow checks, which have four alike steps each. The evaporator's
  is the runs that wait for a time-out of hours. No judge is in these times.
  Of the 48 status bits of either tool, 24 mark no input, and the other 24
  mark 12 inputs, two each: to the task there are 12 different ones.

  The user then chose two cuts. A status bit that the task cannot tell from
  no fault, or from another bit, is not tried; both are shown from the tool's
  files, so one that an interlock or a behavior reads is tried. And in a
  recipe's steps, points are set in the first and the last alone. With both:

  | | Demo tool | Evaporator |
  |---|---|---|
  | Trials | 33,740 | 7,592 |
  | Computing, from a sample | 1,190 s ± 60 | 1,080 s ± 270 |
  | On 4 threads of the target | 5.0 minutes | 4.7 minutes |
- [x] **23.4 The authored files.** `trials.toml`, the two keys, their
  checks, and the save that keeps them. Then the demo tool's own, drafted.
  *Check:* the user reads the demo's hazards, definitions, and rests before
  the judge is built, as the fault table was read in step 18.4.
  *Result, 2026-12-29:* built the day before, and read by the user, with the
  changes below. `cargo xtask trials --tool
  rie --authored` prints it all in words, and fails on a line that is wrong or
  missing.
  - `trials.toml` is read in `vc-config` (`trials.rs`), and its names and what
    is missing are checked in `vc-trials` (`authored.rs`). A behavior file is
    checked for wrong lines when it is loaded, and for missing ones by the
    trials alone, so a tool with no trials loads as it did.
  - A line for a fault may be on `"*"`, every part that takes it; one that
    names a part comes before it. `on` may be a list.
  - A case names a node by its title and not by its number, which moves when
    the tree is edited.
  - Of the cases of step 18.8 only the one with two faults is a `[[case]]`: the
    others are points and faults that the rules try already. This departs from
    row 13.
  - A state with a definition cannot be renamed or deleted on the Behaviors
    tab, which says why.
  - Held against the runs with no fault, by hand: no hazard holds for longer
    than it may, and every state is true when it is said, but for one.
    `gas_off` ends on `high_vacuum` in the cycle the gas valves are shut, with
    the chamber at 1.7 mTorr, and so does the tool's `shut_down` on its way.
    `pump_down` does not, against what was expected below.
  - With two values for some faults there are 38,269 trials, 13 % more than
    step 23.3 counted.
  - From the user's reading, 2026-12-29: RIE-H1 also asks that the foreline
    valve is open. The foreline gauge is on the pump's side of that valve, so
    with it shut the gauge does not say what the turbo turns against.
  - RIE-H7 and RIE-H8 are one, RIE-H7: RF into a chamber that is not pumped,
    its gate shut or its turbo slow. A hazard can have an `any` list for it.
    RIE-H8 is not used again.
  - RIE-H11 is new: the chamber's vent valve open with argon or oxygen still
    coming in. Process gas that is left in the chamber cannot be shown, since
    the simulator has one pressure for a chamber and not what gas it is.
  - `vented` also asks what `gas_off` does, and `high_vacuum` that both gas
    valves are shut. The tool is `idle` with the chamber at `high_vacuum` and
    the load lock at `rough_vacuum`.
  - RIE-H12 is new: the chamber's vent and roughing valves open together, as
    RIE-H10 has it for the load lock. `high_vacuum` stays below 1e-4 Torr, and
    a failed `pump_down` leaves the roughing valve closed.
  - Findings with no fault, by hand, none of them fixed here:
    - `vent` never turns the gases off. Started from `gas_flowing`, it opens
      the vent valve on 100 sccm of argon and 20 of oxygen (RIE-H11), and then
      fails.
    - Neither `vent` nor `shut_down` pumps the process gas out first:
      `shut_down` shuts the gate straight after the gas valves, at 1.7 mTorr.
    - `shut_down` ends on `idle` with the chamber vented, and nothing of the
      tool runs the load lock.
    - `argon_oxygen` and `prepare` end with the gases flowing. The user wants
      no behavior to leave the tool so. Nothing checks that yet.
  - Proposed by the user as a follow-up, and not of this goal, since it changes
    control: a variable of a system that a behavior can write, on or off.
    "Process gas suspected in the chamber" is set by any behavior that runs
    gas and cleared at the end of the pump sequence, and `vent` pumps out first
    while it is set. To settle then: gas turned on by hand in Manual has to set
    it too, and what it is after a restart (set is the careful choice).
- [x] **23.5 The judge.** The classes, and the demo tool broken on purpose.
  *Check:* its tests.
  *Result, 2026-12-29:* `vc-trials`: `class.rs` has the classes, with nothing
  that runs, and `judge.rs` watches a run. `tests/judge.rs` breaks the demo.
  - The four broken tools move their cells as expected: with the gate's trip
    removed, a leak of 5 goes from Detected, at rest to Silent with RIE-H2;
    with `vent`'s `on_abort` removed, a dead gauge goes to Detected, not at
    rest; with the time-out removed, `pump_off` goes to Hang; and a line that
    delivers 80 % is Silent by the plant alone.
  - Changed from the design: a cell's worst point, as above. Added to it: a lost
    bus and a start that is not taken are noticed.
  - Settled where the design was silent: rest is not asked of a run that
    succeeded, though something was noticed; an interlock that another one
    keeps from moving its device has not tripped; a notice that the reference
    has too is not counted in a trial, as a claim is not; how long a hazard has
    held at the fault's cycle is taken over from the reference.
  - A leak check's result is calculated by the recorder's own function, from
    the task's rows: `results::of_rows` in `vc-gateway`, which `vc-trials` now
    depends on.
  - With no fault, no behavior meets a hazard or is noticed. `gas_off` and
    `shut_down` have the findings of step 23.4.
  - A sample over all of the demo's trials, 4,191 of 38,269 in 40 s on 4
    threads of the target: all of them would take 6.1 minutes, judged. By class:
    2,568 Masked, 1,246 Detected at rest, 172 Silent, 191 Detected not at rest,
    14 Detected with a hazard, no Hang. These are trials and not cells, and are
    read in step 23.7.
  - Not yet run: a `[[case]]` whose faults are set at different points. The
    one there is sets both `after`.
- [x] **23.6 The document and the check.** `cargo xtask trials`,
  `--approve`, `ci --no-trials`, and the second job of `ci.yml`.
  *Check:* the time the job takes in CI and the check takes on the target,
  against row 15; the first job takes what it took.
  *Result, 2026-12-29:*
  - On GitHub (pull request 179) the trials took 5
    minutes 16 s, and their build 40 s: inside the 15 minutes. That is the demo
    alone. The evaporator was some 5 minutes more by step 23.3, so its time is
    looked at again in step 23.8.
  - The first job took 3 minutes 37 s on Linux, and 2 minutes 48 s on `main`
    before; why was not looked into, but it
    has the trials' own tests now. Its macOS half had not run yet when this was written.
  - `cargo xtask trials` builds `docs/trials/rie.md`; `--check`, `--approve`, and
    `--cell` as designed. `vc-trials`: `results.rs` runs everything,
    `timeline.rs`, `document.rs`, and `approval.rs`. The command builds itself in
    release for it.
  - The demo tool: 1,393 cells in 38,269 trials, 5.1 minutes on the 5 threads of
    the target. 280 cells fail: 15 Detected with a hazard, 164 Detected and not at
    rest, 101 Silent, no Hang. 281 are Detected at rest and 832 Masked. They are
    read in step 23.7.
  - The demo is **not approved**, so `--check`, `cargo xtask ci`, and the second
    job of CI fail until the user has approved it in step 23.7. `ci --no-trials`
    does not.
  - A second build from the same files gave the same bytes, and so do one thread
    and many, and GitHub's machine.
  - A timeline has one line for what went as with no fault, and the document has
    each run with no fault once. Of the devices at the end it lists those that are
    not as with no fault. Without both it was 460 kB, and is 400.
  - Before the timelines there is a table of the failing cells by what is wrong,
    which was not in the design: 280 are too many to begin with.
  - A case can set its faults at different points now. A fault that would come
    after the run is over is said not to have been set.
  - `[[unseen]]` is new in `trials.toml`: the hazards that the simulator has no
    part for. They were comments, and the document has to list them.
  - A tool with no `trials.toml` (the evaporator until step 23.8) is named by the
    check and passed over.
  - What changed is compared cell by cell where the points are others, which step
    23.8a lists. The flags of that step are not there: `--out`, `--behavior`, and
    `--as-started`.
  - On GitHub `main` has no branch protection, so no job is needed for a merge
    until the user sets it.
- [x] **23.7 The demo tool's trials.** Every failing cell read with the
  user. Each is a finding, listed here, with the goal or the roadmap entry
  that has it.
  *Check:* the user approves the demo tool.
  *Result, 2026-12-29:* the user approved the demo tool, its 280 failing cells as known
  findings. The user chose to read the 120 failing cells of the
  chamber's behaviors that stay (pump, vent, process, flow checks, leak check).
  The other 160 are of behaviors that the clean-up goes through (`ROADMAP.md`).
  Each cell is under one cause, that of its worst point. The last column was
  proposed, and agreed by the user the same day, with F changed.

  | | What happens | Cells | Goes to |
  |---|---|---|---|
  | A | A failed `pump_down` or flow check leaves the roughing valve open: `pump_down` has no `on_abort`, and the flow checks' does not name the valve | 43 | Clean-up |
  | B | `pump_down` fails while the gate opens, and leaves the gate open, in four of the six on a turbo that is not turning | 6 | Clean-up |
  | C | A state is said that the chamber gauge does not agree with, then or soon after: nothing looks at it when the state is set, or later | 17 | State definitions |
  | D | The wide-range gauge reads wrong and is believed. In the flow checks the gate opens to a turning turbo at 0.16 to 0.6 Torr, while the manometer reads right | 10 | Clean-up, for the gate |
  | E | 5 sccm enters past the MFC and its valve, and the MFC reads 0 | 12 | A pressure asked for by C sees most of it; the rest is accepted |
  | F | A valve with no position switches is stuck open and is taken for shut: `v_fore`, `v_o2`. In the flow checks the chamber is roughed with the foreline open (RIE-H3) | 6 | `v_fore` gets switches in the clean-up (4 cells). A gas box valve is too small for them (the user), so `v_o2` stays as it is: accepted (2 cells) |
  | G | In `process` the match does not tune, or tunes to another point, and up to 37 W comes back where 15 does with no fault. Nothing asks for a limit under the generator's 100 W | 4 | Clean-up |
  | H | In `process` a line delivers 80 % of what the MFC reads | 2 | Accepted: the flow checks are for it |
  | I | The roughing pump stops in `process`, and the turbo stays open to a foreline above 1 Torr for 32 s (RIE-H1): nothing watches the foreline once the turbo runs | 1 | Clean-up |
  | J | The roughing valve's shut switch is stuck on, so the foreline opens 0.4 s too soon (RIE-H3) | 2 | Accepted: one switch that lies |
  | K | `vent` is refused while the arm is not home, and so the gate stays open. The tool did what it should, and the rest asks too much | 1 | The rest of `vent` |
  | L | The gate leaks by, so the leak check reads less than half of the leak-up there is | 1 | Accepted, and to say in the check |
  | M | Set in the last moment of a step or a run, or too small to matter: there was no time to notice it | 15 | Accepted |

  A cell can have another cause at another point: 16 of the 49 in A and B are
  Silent somewhere too, and would be left with that.

  Three fixes were tried on a copy of the tool, on 13 cells, and nothing in the
  repository was changed:
  - An `on_abort` that shuts the gate and the roughing valve. No cell that was
    tried is "not at rest" any more. What is left of them is C.
  - The gate's interlock on the manometer too, below 0.1 Torr. RIE-H2 is gone from
    the three gauge faults of the argon flow check, which fail at rest instead. One
    to three points of each stay Silent, by C.
  - The foreline valve shuts when its gauge is above a limit. At 1 Torr RIE-H1 still
    holds for 0.02 s; at
    0.5 Torr the cell passes. The turbo then turns against a shut valve, which the
    simulator cannot show (`[[unseen]]`), so its pump's manual has to be asked.
- [x] **23.8 The evaporator.** Its `trials.toml`, definitions, and rests.
  *Check:* the step writes no Rust but the evaporator's line in
  `BUILT_IN_FILES` (row 30). The user approves it.
  *Result, 2026-12-29:* the user approved the evaporator, its 42 failing cells as
  known findings.
  - No Rust but the line in `BUILT_IN_FILES`, and one test in `xtask` that used the
    evaporator as its tool with no `trials.toml`: it uses `test-two-systems` now.
  - 565 cells in 8,249 trials, 5.3 minutes on the 5 threads of the target. 42 cells
    fail: 2 Detected with a hazard, 1 Detected and not at rest, 39 Silent, no Hang.
    74 are Detected at rest and 449 Masked.
  - With the demo's 5.1 that is some 10.5 minutes on the target. GitHub took 5.3
    and 6.7 minutes for the demo alone, so both may take 11 to 14 there, under the
    limit of 15 and not by much. Not yet measured.
  - A finding with nothing broken: `cool_down` and `regenerate` say `pump_cold` in
    the cycle the pump reads cold, before it has pumped out its own inside.
  - EVAP-H7 (Regen open on a cold pump) has no interlock: Regen asks for Rough and
    the high-vacuum valve shut, and not for a warm pump. The user kept the hazard
    (2026-12-29). An interlock for it would be a change of its own.
  - Two lines were changed after the first run. `vented` was above 700 Torr, which is
    what `vent` waits for, so the gauge's rounding made it false with nothing broken; it
    is 695. EVAP-H10 was added: with the chamber gauge dead, the high-vacuum valve
    opens at 667 Torr, and EVAP-H1 has 2 s for the trip and did not see it.

  Each cell under one cause, that of its worst point. The last column is proposed.

  | | What happens | Cells | Goes to |
  |---|---|---|---|
  | A | A state is said that the gauge does not agree with, then or soon after: nothing looks at it when the state is set, or later | 26 | State definitions |
  | B | A gauge reads wrong and is believed. With the chamber gauge at 0 V, `pump_down` opens the cold pump to 667 Torr (EVAP-H10) and says `high_vacuum`; with the cryo gauge at 0 V, the pump is cooled at 400 Torr | 5 | To settle: a gauge at 0 V reads its lowest pressure and is valid |
  | C | A valve with no position switches is stuck, or has no air, and is taken for where it was sent (EVAP-H1 to H3, H6 to H8, H10) | 8 | To settle: which valves of the SJ-26 can have switches |
  | D | The high-vacuum valve leaks by while the pump cools or warms, and nothing looks at the cryo gauge then | 2 | Accepted |
  | E | The bus is lost in `park_dome`, and the contactor's state is by reading only, so it cannot be shown to be off | 1 | Accepted: the judge cannot know, and the output is off |
- [x] **23.8a A changed behavior, and a tool elsewhere.** `--behavior`,
  `--as-started`, the comparison by cell where the points changed, and
  `--check` and `--approve` in an `--out` folder.
  *Check:* the user copies `tools/rie` to a folder outside the repository,
  approves it there, changes `vent` on the Behaviors tab, and reads what
  the check lists; the time it took is written here.
  *Result, 2026-12-29:* the user copied `tools/rie` as `rie-copy`, approved it there
  (about 5 minutes, as its document before), and changed `vent` on the Behaviors tab.
  - The first save waited for 600 Torr and had lost its last node, so `vent` ended on
    `venting`, which has no definition. The check refused it.
  - With the node back, 2,744 trials took 10 s, and 9 changes were listed. The first
    of them by weight: `vent` with nothing broken went from Masked to Silent, since it
    says `vented` at 600 Torr and that is defined as above 700.
  - Two cells went from Silent to Masked, the chamber gauge reading high, and are no
    better: what the run with no fault shows too is left out of a cell.
  - Two messages were made clearer after it. The refusal names the behavior that ends
    on the state. A run with no fault whose class moved comes first, with its timeline,
    and says that it can make cells look better than they are.

  The comparison by cell was there since step 23.6. What was found or decided on the
  way:
  - `vent` alone, with `tool.shut_down` that runs it, is 2,744 trials and 11 s on
    the target. With the vent valve left open by its `on_abort`, on a copy, 24 cells
    are listed, each with its timeline.
  - `--behavior` ends well where only the points are others: no class has moved.
    The whole check still asks for the new points to be approved.
  - It names the behaviors that are not run, though they start from where the edited
    one leaves the tool. An edit to `pump_down` can move cells of `vent`, and only the
    whole check sees those.
  - `--as-started` is for `--check`, `--cell`, `--list`, and `--authored`. It compares
    classes and no document, and it is refused with `--approve` and with building a
    document: what is approved is a tool folder. A behavior saved from the tab is
    copied into the tool folder first.
  - The document of a folder names it `<folder>`, so its bytes do not depend on where
    it is. `--out` is refused inside the tool folder (D158).
  - A copy of `tools/rie` is still called `rie`, so it shares the station data of the
    built-in tool. Give the copy another `name` in its `tool.toml` before editing it on
    the Behaviors tab.
  - Behaviors that a station saved before step 23.4 have no `definitions` and no
    `rest`, so `--as-started` refuses them and names each one missing. The target's own
    saved files for `rie` are such. The keys are copied from the tool folder's files, or
    the behavior is saved again from these.
- [x] **23.9 Replay.** `--replay`, the log's line. (The goal can be cut
  before this step.)
  *Check:* the user replays one Silent cell and one Detected with a hazard,
  and sees in the window what the timeline says.
  *Result, 2026-12-29:* the user replayed `loadlock.vent / loadlock.v_rough:stuck @
  before` (a hazard) and `chamber.vent / chamber.g_chamber:offset_v=0.5 @ before`
  (Silent), and the window showed what the timelines say. The command log has each
  event in the cycle the timeline gives, up to the time-out at 60.52 s in the first.
  Of the user's five starts one crashed before a window appeared. The cause is not
  known; it is with the open issue on the startup crash in `docs/target-setup.md`.
  What was decided on the way:
  - `vc-operator --tool <name or folder> --replay '<cell>'`, by an id as the document
    has it, a case too. With no point it is the first worst one. The terminal has the
    cell's timeline, and the bus time that its times are from.
  - It reads the tool folder alone, as the documents do, so the cell is the one in
    them. What the application saves goes to a folder that is taken away at the end,
    process data too, so this station's own files are neither read nor written over.
    The command log and the passwords are the station's. `--as-started` reads and
    saves the station's files.
  - A test holds six replays to their trials for up to 3,000 cycles after the pause,
    snapshot for snapshot and true value for true value.
  - Where the fault comes before the behavior, the start is still to come at the
    pause. The cyclic loop gives it in its own cycle, so a replay needs no person to
    start it and `vc-rt` has an entry for a task that has run already
    (`spawn_opened`). The loop of a normal start is as it was.
  - One difference is left on purpose: a run that is held is aborted by the trial in
    the next cycle, and in a replay by the person.
  - Refused by name: the real bus, the other `--sim` faults, `--no-loopback`, and
    file flags without `--as-started`. `vc-bench` does not take the flag.
- [x] **23.10 At the bench.** The user chooses the faults (row 17), and they
  are made by hand, against their cells. `tools/bench/small-tool` has no
  trials file, so it gets one here if it is the set-up.
  *Check:* each is written into `docs/target-setup.md` with what differed.
  *Chosen by the user, 2026-12-29:* four. A switch that never reports; a switch lost
  during a run; an analog input at 0 V during a run; the EtherCAT cable pulled
  during a run. The set-up is a new one, `tools/bench/trials`, on wires that are
  there: `small-tool` expects the EL3314, which is off the rail, and its switches
  are played by a person, so a run of it has no reference. The list to follow is in
  `docs/target-setup.md`, "Faults by hand against their trials".
  *Result, 2026-12-29:* all four went as their trials say, in the same order and,
  from the moment the tool noticed, within one cycle. With nothing broken the run was
  0.03 s longer. The moments of the pulls are in no log, so the time to notice is
  checked for two: 2.00 s for the switch that never reports, and 1.0 to 1.1 s, against
  1.00 s, for the flow. This says that the tool's logic does on the real bus what it
  does in a trial. It says nothing of a plant: there is none on the bench.
- [x] **23.11 Documents:** architecture ("Trials"); AGENTS.md, a section
  of the same name; the README; the roadmap; the add-device skill's step
  for a kind's line in the table; a skill for drafting a tool's trials
  file, the one place an agent writes it (D171).
  *Result, 2026-12-29:* all of them. The skill is `draft-trials`. Its commands and the
  forms of its lines were tried on a copy of the evaporator with a rest taken out. D226
  says what steps 23.8a to 23.10 settled. In the add-device skill the lines that do not
  compile without a new kind are told apart from two that do, and so are easily missed:
  `threshold_on_plant` and `driven`.
- [x] **23.12 On the target. The version.**
  *Check:* the acceptance criteria below. 0.23.0 comes after 0.22.0.
  *Begun 2026-12-29.* The list for the target is in `docs/target-setup.md`, "The trials'
  goal on the target". Checked so far:
  - A run with no fault is as it was before the goal. The demo's nine behaviors that take
    no recipe and the evaporator's five were run one after the other by the
    program before the goal (`4ae16d0`) and by this one: the snapshot, the plant, and the
    outcomes were the same in each of 51,157 cycles. The behaviors with a recipe were
    not in it.
  - `sim_cost`, before and after, in µs a cycle: the demo's task 3.79 and 3.76, its simulator
    0.72 and 0.75; the evaporator's task 3.19 and 3.25, its simulator 0.61 and 0.61. The task
    is over 2,600 times real time.
  - On GitHub, on `main` with step 23.8: all three jobs passed, macOS for the first time
    in this goal. The trials of both tools with their build took 11 minutes 17 s, and the
    code's job on Linux 5 minutes 30 s. It took 2 minutes 48 s before the goal, so
    "takes what it took" is not met; what the trials' own tests add to it was not
    measured.
  - `main` has no branch protection, so the trials' job is not needed for a merge
    until the user sets that on GitHub.
  - The timing pair, 2026-12-29: met. 0 overruns, maxima of 163 and 170 µs, and the
    99.9 % level 119 µs before the goal and 124 with it. The outputs went off when the
    window was closed and after `kill -9`, and the status bar has no simulator button.
  - Since 2026-12-30 CI has a job for each tool's trials, each with the 15 minutes
    (D225): one job for both was stopped by its limit on a slow machine. On the pull
    request of 0.19.0 they took 6 minutes 17 s and 7 minutes 34 s with their build, and the
    code's job on Linux 4 minutes 19 s.
  - The version: 2026-12-30, after 0.22.0.
  - **Two criteria are not met as written, and accepted so by the user** on 2026-12-30:
    the code's own job takes longer than before the goal, and the trials' jobs are not
    needed for a merge. That is a setting on GitHub, left off for now: its machines can
    be slow to start.

What a trial shows about the tool on the way is listed in its step's
result and fixed in a change of its own, as in Goals 16, 18, and 22.

## Acceptance criteria

Nothing lost:

- Every tool folder starts as it did, on the simulator and on the real
  bus. With no fault and no replay a run is the same, cycle for cycle, as
  before this goal.
- A behavior file of 0.22 loads, and a save from the Behaviors tab keeps
  `definitions` and `rest`.
- `sim_cost` gives what it gave: the simulator under 10 µs a cycle and the
  task above 1,000 times real time, on the demo tool and the evaporator.

The trials:

- For the demo tool and the evaporator, every behavior and every fault of
  `--sim-list` is in the document: in the table, or under "Not tried" with
  a reason.
- Two builds give the same bytes, with one thread and with many.
- Findings 1 and 2 of step 18.8 are failing cells, the second as a named
  case, found with nobody reading a run. Finding 3 is under "what a trial
  cannot show".
- Each of the four ways the demo tool is broken on purpose moves its cell
  to the class named.
- The evaporator's document was built with no change to Rust but its line in
  `BUILT_IN_FILES`.

Kept true:

- The trials' job fails on a cell that changed class, naming it and both
  classes; on a missing line; and on authored lines changed since they
  were approved.
- An agent cannot approve: the two files `--approve` writes are written
  by nothing else.
- The job is needed for a merge, runs on Linux alone, and the job of the
  code's own checks takes what it took.
- With every trial of both built-in tools, the job takes no more than row
  15 allows. The number is written in step 23.6.

A changed behavior:

- For a copy of the demo tool outside the repository, an edit to one
  behavior saved from the Behaviors tab is checked with one command, which
  names the files it read and lists the cells whose class moved, or says
  that none did.
- A change to the tree that moves no class is told apart from one that
  does.

Replay and the bench:

- A replayed cell is its trial, cycle for cycle, up to the pause.
- Each fault of row 17 was made at the bench and compared with its cell.

The real bus:

- With the EtherCAT backend nothing of this goal can be reached, and
  `--replay` is refused by name.
- Two 30-minute runs on one day, compared as D216 has it. This goal adds
  nothing to the task; the run is for the application that gained a flag.
- Closing the application, `kill -9`, and a cable pull leave every output
  off, as in every goal.

## Settled

Answered by the user, 2026-12-28 (D221 to D226). Rows 1 to 4 and 13 to 15
are the ones the roadmap's sketch asked to have settled first. Rows 23 to 26 were added on
2026-12-28 from the user's question: how a person who has changed one
behavior of a tool checks that nothing else moved. Row 15 was changed and
row 27 added the same day: the user chose a job of its own, on Linux
alone.

| # | Question | Proposal | Answer |
|---|---|---|---|
| 1 | How a hazard is written | A list of conditions on actual values, each a device and a true value of the part behind it, in `tools/<name>/trials.toml`, with an id and a source | Accepted |
| 2 | How long a hazard may hold | `for_ms` on each, 0 for never. No default: a hazard without it is refused | Accepted |
| 3 | How "differs" is measured | The actual values behind the behavior's log shape, at the end of each wait and of the run, against the reference: 5 %, or 1 % of the largest. Not the run file, which holds readings, and not the last snapshot alone, which a wrong flow has left by then | Accepted |
| 4 | A class for "noticed, no hazard, not at rest" | Yes, a Fail: "Detected, not at rest" | Accepted |
| 5 | A hazard on a device nothing simulates (the demo's hydrogen valve, for "oxygen and hydrogen open together") | It may name the device's output, `{ output = "chamber.v_h2", on = true }`, and the document says that it is judged by what the tool drives, which a stuck valve cannot show. Not chosen: a model for the valve, which is a new part | Accepted |
| 6 | Which states need a definition | One a behavior ends on with success: a definition or a `none` with a reason. An in-between state may have neither. Whether it may have one at all is the next goal's | Accepted |
| 7 | Where rest is written | In the behavior, beside `on_abort`, in the condition language, asked of the plant | Accepted |
| 8 | Definitions and rest, by reading or by plant | Both, through one table from a condition to the plant; what has no line there is by reading only, and listed | Accepted |
| 9 | Rest and a part that is stuck | A rest condition on the part with an actuation fault is not counted, and the cell says so. A hazard is never excused | Accepted |
| 10 | A held behavior | The runner aborts it. Retry is not tried in this goal | Accepted |
| 11 | A check's result out of its limit | It counts as noticed: that is what a leak check is for. Calculated in the runner from the task's rows by the recorder's own function | Accepted |
| 12 | The values of a fault that takes one | Given per tool in `trials.toml`, or the fault is `untried` with a reason. `force` on every digital input at 0 and 1 | Accepted, with the 48 status bits at 1 alone |
| 13 | Two faults at once | Not as a rule. `[[case]]` in `trials.toml` names a behavior and two or more faults with their points, by hand; the seven of step 18.8 become cases | Accepted |
| 14 | How many points are enough | Before; each node's start; 10 %, 50 %, and 90 % of each leaf longer than 1 s; after. Counted and timed in step 23.3 before it is fixed | Accepted; in a recipe, the first and the last step alone (row 15) |
| 15 | How long CI may take, and what runs only on request | Every trial of both built-in tools for every change, in a job of its own on Linux, in release, beside the code's job and needed for a merge as it is: no more than 5 minutes on the CI machine, its build apart. If it is more: first the tool as `from` leaves it is kept and not run again for each trial, then the points inside waits run only with `--full`. Nothing is left out without a line in the document | Changed, from the times of step 23.3: a job of its own on Linux, with status bits that the task cannot tell apart left out, and points in a recipe's first and last steps alone. 15 minutes and not 5 |
| 16 | The new keys on the Behaviors tab | Shown, kept through a save, and edited in the file | Accepted |
| 17 | Which faults are confirmed at the bench | Three that a hand can make on `tools/bench/small-tool` with indicator loads: a switch that does not report (its loop wire pulled); the cable pulled in a behavior; an analog input at 0 V. The user may name others | Chosen 2026-12-29: these three, and the switch lost during a run; on `tools/bench/trials` |
| 18 | The time allowed, and the dwell | The reference's time, the longest time-out in the trees, and 60 s; 30 s. Both can be set for one `[[trial]]` | Accepted |
| 19 | Where approval is kept | `docs/trials/<tool>.approved`, written by `--approve` alone: one command for the authored lines and the classes. A tool folder holds no approval | Accepted |
| 20 | Replay | `--replay <cell>`: the application runs the trial's cycles itself before the thread starts, then pauses. Not chosen: a fault at a bus time and a person starting the behavior, which is never the same cycle | Accepted |
| 21 | The crate's name | `vc-trials` | Accepted |
| 22 | The release | 0.23.0, after 0.22.0 | Accepted |
| 23 | Which files a trial reads | The tool folder by default, so CI depends on no machine. `--as-started` reads what an application would start with on the simulator, station data too, through `Locations`. The output names every file read | Accepted |
| 24 | How a changed tree is compared | Point by point while the points are the ones approved; cell by cell, by class, where they changed, with "points changed" said apart from "a class moved" | Accepted |
| 25 | A tool outside the repository | Its document and its approved file are in the `--out` folder; `--check` and `--approve` work there. Nothing is written into the tool folder | Accepted |
| 26 | Running part of the trials | `--behavior <owner>.<name>`: that behavior and the tool behaviors that run it. It compares and prints, and builds no document | Accepted |
| 27 | The trials on a system other than Linux | Linux's bytes are the ones approved. Elsewhere `--check` compares classes and not bytes, and says so; `--approve` is refused there. Step 23.3 finds out whether the bytes differ at all: if they do not, this row falls away | Accepted |
| 28 | How a tool's behaviors are judged, whose tree names no device | A tool state is defined by its systems' states, each checked on the plant by its own definition. A tool behavior has no rest: that of the system behavior that ran counts. Not chosen: a rest of its own, which would name states that a failure has just made `unknown`; hazards alone, which would miss a false `ready` | Accepted |
| 29 | Copying the task at each point | The control crates gain the means to copy a task, for the trials alone, with a test that a copy runs as its original. By a rough count, starting each trial from the beginning would take tens of minutes in CI | Accepted |
| 30 | "No Rust file" in step 23.8 | But for the evaporator's line in `BUILT_IN_FILES`, which every file of a built-in tool needs | Accepted |

## Risks

| Risk | Mitigation |
|---|---|
| A table of passes is taken for proof of the hardware, or for a safety case | The fixed words at the document's top, with `NOT_MODELLED`; "judged by a reading only" and "hazards the model cannot show" as lists of their own; the bench step, which says which cells were seen on wires |
| The judge passes what it should fail | The demo tool is broken on purpose in four ways, and each has to move its cell; the user reads every failing cell in step 23.7 |
| The authored lines say what the tool does, not what is wanted | They are read by the user before the judge is built (23.4), and approved apart from any run. A hazard has a source |
| Failing cells are approved to make CI green, and forgotten | An approved Fail stays at the top of the document, with its timeline. Each has the goal or roadmap entry that has it |
| The bytes differ between machines: the simulator's `exp` and `ln` are the platform's | Numbers to three figures; classes do not depend on the last bit unless a run sits on a threshold. The check's job runs on Linux alone, and Linux's bytes are the ones approved (row 27). Step 23.3 builds the document on macOS too and writes down whether it differs |
| A verdict on the shipped tree is taken for one on the edited tree | The output begins with each file read and where it is; `--as-started` is the one way to station data, and uses `Locations` |
| Every edit to a tree looks like a change to every cell, and the list is ignored | Row 24: "points changed" is said apart, and only cells whose class moved are listed as moved |
| CI gets slow and people skip it | A job of its own beside the code's, which stays as fast as it was; row 15: a limit, measured, with what to cut first |
| The count grows with every device and behavior | Faults meet only the behaviors that can reach them; the count is printed in the document and watched in step 23.6 |
| A stuck part makes rest impossible, and the table fills with fails no software can mend | Row 9. What is left is a hazard, and a hazard that only hardware can prevent is a true finding |
| Definitions written now do not suit the task later | They are the condition language, checked by the code `wait_until` uses. The next goal's sketch was read against them; in-between states are left to it |
| Trials find many faults in the tool and the goal grows | Findings are listed and fixed in changes of their own |
| The plant reaches control through the new crate | `vc-trials` is a dependency of `xtask` and, for replay, of the applications' start with the simulator. Nothing in `vc-rt`, `vc-system`, or `vc-gateway` depends on it |
| Replay starts a tool in the middle of a run with nothing in the log | One `sim` line says what was run and how; the flag is refused on the real bus |
