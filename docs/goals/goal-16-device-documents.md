# Goal 16 — Device documents

Status: done (2026-12-23, version 0.16.0). Written 2026-12-21
(D166 to D171) from the user's description of the goal and one round of
options in conversation the same day. The table under "Settled so far"
says which choices are the user's and which are proposals of this
document; the user accepted the proposals as written on 2026-12-21.

Written against the repository at 0.15.0 (Goal 15 done on the target
2026-12-20).

## Outcome

Every device kind has one document that says how it works, how it is
meant to work, and what it assumes, and every tool folder has a sheet
of its devices. The documents are built by a command, not written by
asking: run again on the same code, the command writes the same bytes.

1. **A document per kind.** `docs/devices/<kind>.md` for the seven
   kinds: two-position, valve, gauge, MFC, turbo pump, RF generator,
   throttle valve. One fixed order of sections for all of them.
2. **Facts printed by the code.** Commands, states, refusals, faults,
   device-file keys, signals, readings, and the kind's part in
   interlocks, trips, behaviors, and recipes are read from the tables
   the applications use. Nobody types them.
3. **Behaviour recorded from the state machine.** Named scenarios are
   run through the kind's real `step` and written as timelines. The
   state diagram is drawn from what the timelines show.
4. **Intent and assumptions, authored and checked.** One structured
   file per kind holds what a program cannot print: what the kind
   models, a line for each state, fault, key, and command, and a table
   of assumptions, each with where it comes from and what checks it.
   The user approves each kind's assumptions.
5. **A sheet per tool.** `docs/tools/<name>.md` lists a tool folder's
   devices with their settings, signals, interlocks, and the behaviors
   that command them, printed from the tool's own files.
6. **CI keeps them true.** `cargo xtask ci` fails when a document is
   stale, when something in the code has no line in the authored file,
   or when an assumption names a test or a decision that is not there.
7. **A skill for the authored part.** `document-device`, beside
   add-device: the one place an AI writes, into a file with a fixed
   shape, under those checks.

## Who reads them

- **An engineer building a tool:** which kind fits a piece of
  hardware, what to wire, which keys to set, what each fault does to
  the outputs, what may be interlocked, what a behavior can wait for.
- **An engineer or an agent working on VacuumCore:** how a kind is
  meant to work before changing it, and which assumptions a change
  would break.

## Not in this goal

Showing a device's document in the applications. Documents for
behaviors and node kinds, for terminals and the catalogue, and for the
simulator's models; each could be built the same way later. A new
device kind. PDF or a web site: Markdown in the repository, which
GitHub draws, diagrams included. Translations.

**No change to what any device does.** Where documenting shows that
the code and the intent disagree, the document says what the code does,
the disagreement is listed in the step's result, and a fix is a change
of its own with a decision. Nothing is corrected silently to make a
document read well.

Nothing in this goal adds to the cyclic task. A device document
describes equipment protection and process correctness. It is not a
safety case, and no document names a software feature as a safety
function (AGENTS.md, safety rules); the template says so on every
document.

## What is there today

- **How a device works is written in six places, none of them per
  kind:** the module comment of each file in `vc-device`; the documents
  of Goals 3, 4, 6, 8, and 11; `docs/decisions.md`; the add-device
  skill; the unit tests (5 for the gauge to 33 for the two-position
  device); and the comments in `tools/rie/devices.toml`.
- **Already data in `vc-api`:** a kind's commands
  (`DeviceKind::commands`), their registry ids and default levels,
  settled states (`condition_states`), interlockable commands, trips
  with the states where there is nothing to send, value places, and
  readings. A refusal is a function of a state and a command
  (`<Kind>State::refusal`), so the whole matrix can be asked for.
- **Not data yet:** the device-file keys of a kind (a list inside each
  `<kind>_spec` in `vc-config/src/devices.rs`, with defaults where they
  are used); faults (an enum per kind, no list); the full list of
  states, moving ones included; a list of the kinds.
- **Only in `step`:** transitions, timing, and what each fault leaves
  on the outputs.
- **Only in decisions and goal documents:** why, and what is assumed
  about the hardware.

## Design for this goal

### Where things live

```
crates/vc-api           + DeviceKind::ALL, the device-file word of a
                          kind, every state and every fault of a kind
                          as lists
crates/vc-config        + the keys of a kind as a table that
                          `<kind>_spec` reads
crates/vc-devdoc        new: facts, the scenario runner, the authored
                          file and its checks, the template. Functions
                          of data, tested with no screen and no bus
xtask                   + `device-docs`, and its `--check` in `ci`
docs/devices/           new: per kind, `<kind>.toml` (authored),
                          `<kind>.scenarios.toml` (authored), `<kind>.md`
                          (built); `README.md`, the index (built)
docs/tools/             new: `<name>.md` per tool folder (built)
.claude/skills/         + document-device; add-device gains a step
```

No new dependency outside the workspace.

### Words

| Word | Meaning |
|---|---|
| Kind | A device type: a state machine in `vc-device`, a `DeviceKind` |
| Device document | `docs/devices/<kind>.md`, built from the three layers below |
| Fact | Something the code can print: a command, a key, a refusal |
| Scenario | A named list of inputs and commands at given times, run through a kind's `step` |
| Timeline | What a scenario did: a row for each cycle in which something changed |
| Assumption | Something a kind takes to be true of the hardware, the wiring, or the process, which the code cannot check for itself |
| Authored file | `docs/devices/<kind>.toml`: what a person or an agent writes, in a fixed shape |
| Tool sheet | `docs/tools/<name>.md`: the devices of one tool folder |

### Three layers, one command (D166)

```
code tables ─────────────┐
<kind>.scenarios.toml ──→ step() ──→ timelines ─┐
<kind>.toml (authored) ──────────────────────────┼──→ <kind>.md
template (in vc-devdoc) ─────────────────────────┘
```

- `cargo xtask device-docs` writes every document. `--check` writes
  nothing and fails, naming each file that would change and each
  problem. `--kind <kind>` and `--tool <name or folder>` do one.
- **The same bytes every time.** No date but the approval's, no clock, no host name, no
  path outside the repository in a document. Lists are in the code's
  order. A number is written by one rule (the shortest text that reads
  back to the same `f32`). Line ends are `\n`. The document names the
  workspace version only in its header.
- A built document starts with a line that says it is built, and from
  which files. A hand edit is found by `--check`, which names the file
  to edit instead.
- An AI is never asked for anything a program can print. What it
  writes is the authored file, and the checks below read that file.

### Facts as data (D167)

The lists that are not data become data first, the way the add-device
skill already has commands, states, and readings.

- **`DeviceKind::ALL`** and the kind's word in a device file
  (`"valve"`, `"mfc"`). A `match` with no wildcard backs each, so a new
  kind does not compile until it is listed.
- **States:** every state of a kind, each marked settled (a condition
  can require it) or not. Checked against `condition_states`.
- **Faults:** every fault of a kind with its name, taken from the
  kind's own enum by a `match` with no wildcard.
- **Keys:** a table in `vc-config` with, for each key of a kind, its
  name, its type (a signal with its direction and kind, a duration, a
  number, a choice with its words), whether it is required, and its
  default. `<kind>_spec` reads its allowed keys and its defaults from
  the table, so a key cannot be accepted and missing from the document,
  or documented with a default the code does not use.
- **The refusal matrix:** every state against every command, by
  calling `refusal`, with the refusal's own words.
- No file's meaning changes. Every shipped device file loads as
  before, and the bad-file tests give the messages they gave.

### Scenarios and timelines (D168)

```toml
# docs/devices/mfc.scenarios.toml
[device]                      # device-file keys, without name and signals
full_scale = 200.0
tolerance_pct = 2.0
settle_ms = 1000
settle_timeout_ms = 5000
deviation_ms = 2000

[[scenario]]
name = "settle_timeout"
title = "The flow never reaches the setpoint"
steps = [
  { at_ms = 0,   input = { flow = 0.0 } },
  { at_ms = 100, command = "mfc.set_flow", value = 100.0 },
  { at_ms = 100, input = { flow = 60.0 } },
  { until_ms = 6000 },
]
```

- A scenario is written in the words of a device file and of the
  registry: keys, signal roles, command ids. A `[scenario.device]`
  table changes keys for one scenario (`on_fault = "hold"`).
- The `[device]` table is resolved by `vc-config`'s own code, so a
  scenario cannot use a key or a value a device file would refuse.
- **The runner** steps the real state machine of `vc-device` every
  10 ms of bus time from 0, with the inputs and the command of that
  cycle. No bus, no simulator, no thread, no clock. Two more inputs
  every kind has: `valid = false` and `bus_lost = true`; and one more
  command, `all_off`, which is what All off does to the kind.
- **A timeline** has a row for each cycle in which a command was
  given, an input was changed, or the state, an output, the fault, or
  "rejected" changed, and a last row. The form (a sketch, not output):

  | t (ms) | Input | Command | State | Setpoint out | Fault |
  |---|---|---|---|---|---|
  | 100 | flow 60 | set flow 100 | Settling | 100 | |
  | 5100 | | | Fault | 0 | settle timeout |

- **The state diagram** is Mermaid text in the document, drawn from
  the transitions the timelines show. An edge is labelled with the
  command given in that cycle, or the input that changed, or "time",
  and with the scenarios that show it. The document says under the
  diagram: an edge that is not drawn is not shown by a scenario; it is
  not proved impossible.
- **Coverage, checked:** every state, every fault, every command, and
  every `on_fault` choice of the kind is reached by at least one
  scenario; and every kind has a scenario for bus loss, for All off,
  and, where it has faults, for Reset. `--check` names what no scenario
  reaches.
- A scenario is a record of what the code does, kept beside it. A
  change in `step` that changes a timeline changes the document in the
  same commit, where a reviewer reads it as a diff.
- A per-kind adapter maps role names to the kind's `Inputs` fields and
  command ids to its commands. It is a `match` on the kind with no
  wildcard; the add-device skill names it.

### The authored file (D169)

```toml
# docs/devices/mfc.toml
format = 1
summary = "A mass flow controller on an analog setpoint and an analog flow readback."
models = ["Any 0 to 5 V or 0 to 10 V MFC with a flow output."]

[state.settling]
text = "A setpoint above zero was given and the flow has not yet stayed within tolerance for the settle time."

[fault.deviation]
text = "…"

[key.deviation_ms]
text = "…"

[command."mfc.set_flow"]
text = "…"

[[assumption]]
id = "MFC-A3"
about = "hardware"            # hardware, wiring, process, or software
text = "The flow readback is valid whenever the MFC is powered; an invalid readback at rest is not a fault."
source = ["D46", "goal-04"]
checked_by = ["test: crates/vc-device/src/mfc.rs::an_invalid_readback_faults_only_while_flowing"]

[[assumption]]
id = "MFC-A4"
about = "process"
text = "…"
source = ["manual: <public document, page>"]
checked_by = []
not_checked = "Depends on the MFC's own valve; nothing VacuumCore reads can show it."

[[does_not]]
text = "No digital interface: no gas selection, no valve override, no alarm input."

[[builder]]
text = "Scale the setpoint and flow signals to one unit in the bus file."
```

(The decision numbers and texts above show the form; step 16.6 writes
the real ones.)

- **Complete, checked:** an entry for every state, fault, key,
  command, and reading the facts list for the kind, and no entry for
  one that is gone. `--check` names each.
- **Sources, checked:** a decision (`D46`) is in `docs/decisions.md`; a
  goal (`goal-04`) is in `docs/goals/`; `manual:` and `bench:` are free
  text, public documents only (the clean-room rule). An assumption
  with no source is refused.
- **`checked_by`, checked:** `test: <file>::<name>` is a file that has
  `fn <name>`; `scenario: <name>` is a scenario of the kind. An
  assumption that nothing checks says so, with `not_checked` and the
  reason. The document shows it as "not checked", in plain words, so a
  reader knows which assumptions rest on the hardware alone.
- **Ids are kept.** `MFC-A3` is that assumption for good; a removed
  assumption's id is not used again, so a code comment, a decision, or
  a tool's own notes can name one.
- **Approval.** `cargo xtask device-docs --approve <kind>` writes the
  date and a digest of the kind's assumptions into the authored file.
  `--check` fails while the assumptions differ from what was approved.
  The user runs `--approve`; the skill tells an agent never to. The
  document's header says when its assumptions were approved.
- TOML, as every file a person writes (D155): comments are kept, and
  no code writes it except `--approve`'s two keys.

### The document (the template)

One order for every kind. "Built" is from the code or the scenarios;
"authored" is from `<kind>.toml`.

| # | Section | From |
|---|---|---|
| 1 | Header: the kind, its device-file word, its source file, the version, approval, "this file is built" | Built |
| 2 | What it is, and what it models | Authored |
| 3 | Not a safety function | Fixed text |
| 4 | Signals: role, direction, kind, required or optional | Built, with the key's line |
| 5 | Device-file keys: type, required, default, meaning; the bench set-up's section as the example | Built, with authored lines |
| 6 | States: settled or not, meaning; the diagram | Built, with authored lines |
| 7 | Commands: id, label, default level, value and its range, meaning; the refusal matrix | Built, with authored lines |
| 8 | Faults: meaning; from the scenarios, the outputs after each, for each `on_fault`; bus loss; All off; Reset | Built, with authored lines |
| 9 | Readings: name, title, unit, setpoint or measurement | Built |
| 10 | Interlocks and trips: interlockable commands, condition states, trips, the states with nothing to send | Built |
| 11 | In behaviors and recipes: `until` states, value places, what Retry's Reset finds, passed over in `on_abort` | Built |
| 12 | Scenarios: each timeline | Built |
| 13 | Assumptions: id, about, text, source, checked by | Authored |
| 14 | What it does not do | Authored |
| 15 | For the tool builder: what to wire, set, and check at the bench | Authored |
| 16 | Where it was decided: the decisions and goals the authored file names | Built from the sources |

`docs/devices/README.md` is the index: the kinds in a table, with the
tool sheets under it.

### Tool sheets (D170)

`docs/tools/<name>.md`, for every folder under `tools/` with a
`tool.toml` (the demo tool, `test-two-systems`, the bench and its
set-ups), built entirely from the folder's files with the code that
loads them. Nothing is authored.

For each system, each device:

- Its name, title, and kind, with a link to the kind's document.
- Every key with its value, and "default" where the file does not give
  it.
- Each signal: its role, the bus signal, the terminal and channel, and
  its scaling and unit from the bus file.
- The range of each value place (`ResolvedDevice::value_range`).
- Its interlocks: commands, conditions, reason, `on_lost`, delay.
- **Named by:** the interlocks of other devices that require a state
  or a threshold of it.
- **Commanded by:** the behaviors of its system with a `command` node
  for it; and the log shapes and results that read it.

The comments of a tool's `devices.toml` are not carried over: they stay
in the file, which the sheet links to. A tool folder outside the
repository gets its sheet with `--tool <folder> --out <file>`; nothing
is written into a tool folder (D158).

### The skill, and CI (D171)

**`document-device`**, a skill beside add-device. Its steps:

1. Run `cargo xtask device-docs --check --kind <kind>` and read what
   it names.
2. Read the kind's state machine, its tests, its `<kind>_spec`, its
   rows in the interlock and trip tables, its section of the goal
   documents, and the decisions that name it.
3. Write the scenarios until coverage passes. Add no scenario whose
   timeline is a surprise without saying so to the user first: a
   surprise is a finding.
4. Fill the authored entries, one line each, from what was read.
5. Write the assumptions. Each has a source that was read, not
   recalled. One with no test or scenario behind it either gets a test
   first or is marked not checked.
6. Show the user the assumptions table and the "does not do" list, as
   the interlock tables are shown, and change what the user changes.
7. The user runs `--approve`.
8. List what was found: places where the code, a test, a decision, and
   a goal document disagree. Fix none of them in the same change.

**add-device** gains a step before its "Docs, then CI": the new kind's
adapter, scenarios, and authored file, through this skill. Its step 0
gains a question: what does the kind assume of the hardware?

**CI.** `cargo xtask ci` runs `device-docs --check` before the tests. A
failure names the kind or the tool, the file, and what is wrong, in
words a person can act on: "mfc: fault `deviation` has no entry in
docs/devices/mfc.toml", "valve: no scenario reaches `Closing`",
"docs/tools/rie.md is stale: run cargo xtask device-docs".

**AGENTS.md** gains a section "Device documents": a change to a kind
changes its scenarios and its authored file in the same commit; a
built file is never edited; an assumption is never removed to make a
check pass.

### Files that change

- New: `docs/devices/`, `docs/tools/`, `crates/vc-devdoc`, the skill.
- No file the applications read changes its format or its meaning by
  this goal. A fix made on the way does: `on_fault = "on"` for a valve or
  a two-position device is refused from 0.16.0 (D172).
- The release is 0.16.0.

### Tests

- `vc-api`: the new lists against their enums; every settled state is
  among a kind's states.
- `vc-config`: the key table against each `<kind>_spec`: every key in
  the table is accepted, every other is refused by name, and each
  default in the table is the one a file without the key gets; every
  shipped device file still loads.
- `vc-devdoc`, with files: a scenario run twice gives equal timelines;
  a scenario with an unknown role, command, or key is refused by name;
  coverage names a state no scenario reaches; the authored file's
  checks, each refusal; the digest changes with an assumption's text
  and not with a comment; a document built twice is equal; the number
  rule.
- The seven kinds' documents and every tool sheet are built in a test
  and compared with the files in the repository, which is what
  `--check` does.

## Steps

- [x] **16.1 Decisions and this document.** D166 to D171; the roadmap;
  AGENTS.md's scope rule.
  *Check:* the user has accepted or changed each proposal below, and
  this document leaves nothing open.
- [x] **16.2 The lists as data:** `DeviceKind::ALL`, the device-file
  word, states, faults.
  *Check:* the `vc-api` tests.
- [x] **16.3 The keys as data:** the table, and each `<kind>_spec`
  reading it.
  *Check:* the `vc-config` tests; every bad-file test gives the message
  it gave.
  *Result:* the parser also takes a signal's direction and kind
  from the table. Of 12,404 device files made by changing one key of a
  valid file, every message and every loaded value is as it was. A file
  with two mistakes may name the other one first: a valve or
  two-position device with a key of another type and no `output` or
  `on_fault` now names the wrong key. An unknown `type` is now named
  before any other mistake of that device.
- [x] **16.4 `vc-devdoc`, the facts:** a kind's facts as one value, and
  the fact sections of the template.
  *Check:* the MFC's fact sections; the user reads them.
  *Result (read by the user 2026-12-21):* `Facts::of(kind)` and the fact sections, for all
  seven kinds, printed by `cargo run -p vc-devdoc --example sections
  -- mfc` until `device-docs` (16.7). The columns for the authored lines
  come with 16.6. The keys that bound a value are data too
  (`value_range_keys`), checked against `value_range`. Found: no tool in
  the repository has a two-position device, so its document has no
  example; and an interlock's gauge threshold is not checked against the
  gauge's range, as a recipe's is.
- [x] **16.5 Scenarios:** the file, the runner, the MFC's adapter, the
  timeline, coverage, the diagram.
  *Check:* the runner's tests; the MFC's scenarios pass coverage.
  *Result:* `docs/devices/mfc.scenarios.toml`, twelve scenarios, reaches
  everything. A signal is wired by the key table: a required one by
  itself, one of a pair unless the other key is given, an optional one
  with `<key> = true`. A command counts as reached when it is accepted.
  Added to the design: a transition to Fault names the fault; the
  scenarios that show an edge are in a table under the diagram, not on
  it; and the first scenario to show a fault is run again with each
  `on_fault`, for a table of what the fault leaves on the outputs. No
  timeline was a surprise. Only the MFC can be run so far; the other
  kinds' adapters come with 16.8 and 16.9.
- [x] **16.6 The authored file:** its shape, its checks, `--approve`;
  the MFC's, written by hand in this step, before there is a skill.
  *Result (the MFC's assumptions approved by the user 2026-12-22):* `docs/devices/mfc.toml`, with ten assumptions, five of
  them not checked by anything; the authored line of each fact is a
  "Meaning" column in the document. Added to the design: a `test:` must
  name a function marked `#[test]`; an assumption has `checked_by` or
  `not_checked`, not both; and `--approve` refuses a file with any other
  problem. That a removed id is not used again is a rule and not a check:
  the file does not list the removed ones. Added to the MFC's scenarios:
  `setpoint_inside_the_tolerance`. Found, and not changed: a setpoint no
  larger than the tolerance is `controlling` with no flow; `full_scale`
  is not compared with the scale of either signal; `unit` is not compared
  with the signals' unit; and a setpoint terminal that holds its last
  value when process data stops is accepted.
- [x] **16.7 The MFC's document, whole;** `device-docs` and `--check`.
  *Check:* the user reads `docs/devices/mfc.md` and says what the
  template lacks or has too much of. The template is changed here,
  before six more are built on it.
  *Result (the user kept the template as it is, 2026-12-22):*
  `docs/devices/mfc.md`, built by `cargo xtask device-docs`. `--check`
  names the sections in which a document differs, and names the six kinds
  that have no files yet. Without `--check` the document is written also
  when something is still missing, and what is missing is printed.
  `--approve` builds the document too, since its header gives the
  approval. A test builds the document of each kind that has files and
  compares it, so CI fails on a stale one, or on assumptions changed
  after approval, from this step; 16.11 adds the kinds with no files.
  `--tool` and the index, `docs/devices/README.md`, come with the tool
  sheets (16.10).
- [x] **16.8 The skill,** written from what steps 16.5 to 16.7 took.
  *Check:* the valve's document is made with the skill alone.
  *Result (the valve's assumptions approved by the user 2026-12-22):*
  `.claude/skills/document-device`. It starts a kind
  with two short files, so that the command can say what is missing.
  Added to the scenario file: `<key> = false` takes away a key that
  `[device]` gives, which a valve with a travel time in place of a switch
  needs. A new session made the valve's document with the skill alone,
  now 19 scenarios and 12 assumptions; the skill was then corrected
  where that session had to guess. The diagram now starts where the state
  machine does: a valve starts `closing`, or `opening`.
  Found, and fixed as a change of its own before the assumptions were
  approved (D172): a valve or a two-position device in a fault with its
  output held on kept it on through a lost bus, and drove it again when
  the bus was back; and `on_fault = "on"`, which could switch an output
  on with no command, is removed. Found, and not changed: a device file
  is accepted with its switches swapped, with a wrong `normally`, and
  with any `input_filter_ms`. For later, in the roadmap: a seating time
  for valves.
- [x] **16.9 The other kinds:** two-position, gauge, turbo pump, RF
  generator, throttle valve, each with the skill.
  *Check:* for each, the user approves the assumptions; what was found
  is listed here.
  *Result:* each kind by a new subagent with the skill alone, one
  after another, the skill corrected between them.
  **Two-position:** 21 scenarios, 12 assumptions, approved by the user
  2026-12-23. Found, and changed on its own before the
  assumptions were approved (D173): an output held on in a fault stayed
  on when the device's own interlock was lost. Found, and not changed:
  arrival needs no change of the input, so with one input, one that is
  stuck on is never noticed, here and in the valve, whose assumptions do
  not say so; one filter time runs on from one input fault to the other,
  where Goal 3 gives each its own; Goal 3 says that the device starts at
  rest if its rest input is on, and the code also needs the other off; a
  device file is accepted with its inputs swapped and with any
  `input_filter_ms`; and no tool in the repository has the kind.
  **Gauge:** 10 scenarios, 9 assumptions, approved by the user 2026-12-23.
  Its timelines show the pressure, as it has no output. Found, and not changed: a gauge
  at 0 V, as a dead one may be, meets a condition with only a `below` and
  does not trip it (`pressure_holds`, as Goal 6 has it), and the demo
  tool's `g_chamber` is even `ok` there, so its gate valve opens (the user left
  it for a later look at gauges, in ROADMAP.md); a run
  file records the limit for a gauge out of range, with nothing to say so,
  where the comment on `DeviceStatus::reading` says there is no value;
  `unit` is not compared with the unit of the scale, nor `min`, `max`, and
  `offset_v` with what the input can carry, so the demo's `g_baratron` can
  never be `over_range`; a threshold in an interlock may lie outside the
  gauge's range (found in 16.4), and one exactly at a limit is not met out
  of range, where Goal 6 says that an `above` at `max` is; and D40 says
  that a log gauge requires `unit`, which D42 made optional.
  **Turbo pump:** 24 scenarios, 12 assumptions, approved by the user
  2026-12-23. Found, and changed on its own before the assumptions were
  approved (D174): with `on_fault = "hold"`, a Start in a cycle in which
  an input was invalid switched the output on and faulted with it on,
  where D172 says that a fault never does, and the MFC did the same with
  its setpoint; and after a program start the pump was `stopped` at
  once, also while it still turned, where the demo tool's `vent` waits
  only for `stopped`. Found, and not changed: a pump that is not running
  does not fault on a lost bus, nor does an idle MFC, where D70 says
  that every device does; the output stays off. The filter of
  `input_conflict` runs on through a lost bus. At speed needs no change
  of the input. The device file takes swapped inputs, any
  `input_filter_ms`, and times of two cycles. A fault comes at exactly
  `input_filter_ms`, and for the valve and the two-position device only
  after it.
  **RF generator:** 30 scenarios, 19 assumptions, approved by the user
  2026-12-23. Found, and changed on its own before the assumptions were
  approved (D175): All off and a lost bus left the regulation output on,
  where D24 has every output go to its safe value and stay there; and
  the time of `reflected_high` started again when the ramp ended and at
  each `rf.set_power`, so the fault could be put off, where Goal 4 says
  "for longer than a set time". Found, and not changed: `rf.set_power`
  cannot be interlocked, though with RF on it goes to the output; the
  user kept it so, D175 corrects the reason in D66, and the document
  advises `on_lost`. RF off and All off keep the power that was set, and
  D47 can be read as saying that they zero it. A power below `min_power`
  is raised without a word, also a recipe's. After a Reset, RF on is
  taken for one filter time on a generator that is still too hot. With
  RF off a lost bus is no fault, and the filter of `overtemp` runs on
  through it, as for the turbo pump. The device file takes signals left
  in volts with powers in watts, so that a small setpoint is full power
  (by reading, an MFC does the same); swapped powers and status inputs;
  `max_power` above the scale; limits and tolerances above `max_power`;
  any `input_filter_ms`; a unit other than that of the signals; and a
  setpoint terminal that holds its last value.
  **Throttle valve:** 27 scenarios, 19 assumptions, approved by the user
  2026-12-23. Found, and not changed: an `open` or `closed` valve that
  leaves its limit switch, or goes to the other end, stays in that
  state, and an interlock that requires it is met, where a valve has
  `position_lost`; an interlock that names only `apc.open` does not stop
  `apc.set_pressure` with zero, which drives the same line (the example
  in tools/bench/apc now names both); All off, a fault, and a lost bus
  release a valve that is held closed, as D124 decided, and where a real
  MKS 153E then goes has not been seen. Swapped limit switches are a
  fault only when the valve starts between its ends, and swapped
  together with the two lines never. A new set point, also the same one,
  starts the settle time-out again, and zero the travel time-out, so
  that fault can be put off; the MFC and the RF generator do the same.
  The position is compared with nothing, but an error of its channel is
  a fault. While idle a lost bus is no fault. The device file takes
  swapped switches and lines, `full_scale` above the scale,
  `min_tolerance` above `full_scale`, a position in % closed, time-outs
  of two cycles, and a set point terminal that holds its last value;
  `input_filter_ms` must be two cycles here, and may be 0 for the other
  kinds.
- [x] **16.10 Tool sheets.**
  *Check:* the user reads the demo tool's.
  *Result (the user read the demo tool's 2026-12-23):* a sheet for each of
  the ten tool folders in `docs/tools/`, and the index,
  `docs/devices/README.md`. `cargo xtask device-docs` builds them with
  the documents, and `--check` names one that is stale, missing, or left
  over from a tool that is gone. Beyond the design: a sheet also has the
  conditions in behaviors that name a device, a command's `until`, and
  what is sent on abort. A device has no title of its own to show. A
  separate script compared every key, interlock, command, condition, log
  entry, and result in the tools' files with the sheets and found no
  difference.
- [x] **16.11 CI and documents:** `--check` in `cargo xtask ci`;
  architecture (a section "Device documents"); AGENTS.md; add-device;
  the README's pointer to `docs/devices/`.
  *Result:* the check runs before the tests, not after them as first
  planned: a test finds a stale document too, and would stop CI with
  less said of what to do. Tried by breaking each on purpose: `mfc.md`
  edited by hand, a source `D999`, a `checked_by` with no such test, an
  assumption reworded, a fault with no entry, a changed timeout in
  `tools/rie`, and `deviation_ms` counted from the setpoint; each is
  named, and a new `MfcFault` does not compile until it is listed. The
  README's table also gains Goals 12 to 16.
- [x] **16.12 The version, 0.16.0.**
  *Check:* the acceptance criteria below.
  *Result (2026-12-23):* version 0.16.0. The cold read (2026-12-23): the user
  wrote five questions for the MFC and five for the throttle valve, and
  two new agents, each given one document alone, answered them. No
  answer was wrong against the code, and the user judged them "pretty
  good" and left the documents as they are. Not answered by the throttle
  valve's: how to write an interlock on a gauge's pressure, and where
  its transducer is zeroed (there is no software zero). Not said
  outright by the MFC's: that it does not control pressure, and how to
  pump out an empty line, which is now a later item in the roadmap. Both
  readers missed the settings the scenarios run with.
  The documents built twice are the same, have no date but the
  approvals', and no path of the machine; `--check` passes on this
  machine, which is the target, and on GitHub's Linux and macOS runners
  (the run of PR #145).
  On the real bus under `stress-ng`: 161 µs on 0.15 and 167 µs on 0.16,
  0 overruns in both, which meets D165. The run on 0.15 was 28 minutes,
  not 30, and the user kept it. Closing, `kill -9`, and a cable pull
  left every output off. The turbo pump's bench test passed with D174's
  first rundown; it now takes another bus file, as the EL3314 is off the
  rail. Each check that must fail by name was tried in 16.11.

## Acceptance criteria

The same output:

- `cargo xtask device-docs` run twice changes no file. Run on the
  development machine and on the target, it writes the same bytes.
- A built document has no date, clock time, or absolute path in it, but
  for the day its assumptions were approved, which the authored file
  gives.

The documents:

- `docs/devices/` has a document for each of the seven kinds, in the
  template's order, and each passes `--check`.
- Every state, fault, command, and `on_fault` choice of every kind is
  in a timeline.
- The MFC's document answers, without the code: what the setpoint
  output is after a deviation with `on_fault = "hold"`, and after a bus
  loss in that state; which commands Fault refuses, in the refusal's
  words; which states an interlock may require; what a recipe
  parameter bound to `mfc.set_flow` is limited to.
- **A cold read.** For the MFC and the throttle valve, the user writes
  five questions an engineer would ask. A new agent session given only
  that kind's document answers them, and the user judges the answers.
  A wrong answer is a fault of the document.

The checks, each failing by name:

- A new variant in `MfcFault`: the workspace does not compile until it
  is listed; then `--check` names the missing entry and the missing
  scenario.
- A new key accepted in `mfc_spec` and not in the table: not possible,
  since `mfc_spec` reads the table; a key added to the table without
  an entry is named.
- `deviation_ms` made to count from the setpoint rather than from
  leaving the band: `--check` shows the timelines that changed.
- An assumption with a source `D999`, or `checked_by` a test that is
  not there: named.
- An assumption's text edited after approval: "not approved" until the
  user runs `--approve`.
- `docs/devices/mfc.md` edited by hand: named, with the file to edit
  instead.

Tool sheets:

- `docs/tools/rie.md` lists every device of the demo tool by system;
  `v_rough` with its interlock and its reason, the behaviors that
  command it, and the devices whose interlocks name it.
- A changed timeout in `tools/rie/devices.toml` fails `--check` until
  the sheet is built again.
- `--tool <a folder copied from tools/rie> --out /tmp/sheet.md` writes
  the sheet and nothing else.

The skill:

- The valve's document is made in a new session with the skill and no
  other instruction, passes `--check`, and the user approves its
  assumptions with no more than small changes.

Timing and faults:

- Two 30-minute runs on one day, as in D82 and D165: one on 0.15, one
  on 0.16. 0 overruns, and a maximum latency within the spread D165
  allows. This goal adds nothing to the task; the run is for steps
  16.2 and 16.3, which touch `vc-api` and `vc-config`.
- Closing the application, `kill -9`, and a cable pull leave every
  output off, as in Goals 2 to 15.

## Settled so far

"Chose" is the user's answer, 2026-12-21. "Proposed" is this
document's, accepted by the user the same day without change.

| # | Question | Settled | How | Decision |
|---|---|---|---|---|
| 1 | What is documented | The seven kinds, and a sheet per tool folder | Chose | D166 |
| 2 | How behaviour is captured | Named scenarios run through the real `step`, written as timelines; the diagram drawn from them | Chose | D168 |
| 3 | Who writes intent and assumptions | An agent drafts through a skill; the user approves each kind's assumptions | Chose | D169 |
| 4 | A stale or incomplete document | `cargo xtask ci` fails | Chose | D171 |
| 5 | How a document is made | Three layers and a fixed template, by `cargo xtask device-docs`; the same bytes each time | Proposed | D166 |
| 6 | Where the documents are | `docs/devices/<kind>.md` and `docs/tools/<name>.md`, Markdown, built files kept in the repository | Proposed | D166 |
| 7 | Lists that are not data | Kinds, states, faults, and keys become data that the code itself reads | Proposed | D167 |
| 8 | Where a scenario runs | On the state machine alone, every 10 ms of bus time; no simulator | Proposed | D168 |
| 9 | Coverage | Every state, fault, command, and `on_fault` choice; bus loss, All off, and Reset for every kind | Proposed | D168 |
| 10 | The diagram | Mermaid, from observed transitions, with the words "not shown, not proved impossible" | Proposed | D168 |
| 11 | The authored file | TOML, a fixed shape; an entry for everything the facts list | Proposed | D169 |
| 12 | An assumption | An id kept for good, a source, and what checks it or "not checked" with the reason | Proposed | D169 |
| 13 | How approval is recorded | `--approve` writes a date and a digest; `--check` fails when the assumptions differ | Proposed | D169 |
| 14 | A tool sheet | Built from the tool folder alone, with "named by" and "commanded by"; nothing authored | Proposed | D170 |
| 15 | Code and intent that disagree | The document says what the code does; the finding is listed; a fix is its own change | Proposed | D166 |
| 16 | The order | The MFC end to end and read by the user, then the skill, then the other six | Proposed | D171 |
| 17 | The code's place | A crate `vc-devdoc`, called by `xtask` | Proposed | D166 |

## Risks

| Risk | Mitigation |
|---|---|
| A document is taken for proof of how a device behaves | Timelines show what the code did in named cases; the diagram says what it does not prove; "not checked" is written beside an assumption nothing checks |
| A document is taken for a safety case | The fixed section 3 on every document; AGENTS.md's rule |
| The authored lines say what the agent expects, not what is so | Every fact it could get wrong is printed by the code instead; an assumption needs a source and a check; the user approves; the cold read |
| The checks are met with empty words ("…", the key's name again) | A line shorter than a few words, or equal to its own name, is refused; the user reads each kind once, in 16.7 and 16.9 |
| Scenarios are written to pass coverage, not to explain | The skill's rule on surprises; the user reads the MFC's before the rest |
| A scenario on the state machine alone misses what the task adds (scaling, inversion, input filters in the task) | The document says where its scenarios run; the task's own tests stay; a scenario through the simulator is noted for later |
| The key table changes what a device file means | Step 16.3 is a change of where a list lives; the bad-file tests give the messages they gave; every shipped file loads |
| Built files in the repository drift or conflict in merges | `--check` in CI; a conflict is settled by building again |
| Output differs between machines (float text, order, line ends) | One number rule, the code's order, `\n`; the acceptance run on two machines |
| The digest is run by an agent to get past the check | The skill and AGENTS.md say the user runs it; the approval's date is in the document's header and its change in the diff |
| CI becomes a wall for a small change to a device | The message says what to add and where; a changed timeline is one command to build again |
| Documenting finds bugs and the goal grows | Findings are listed in step results and fixed in their own changes |
| Seven kinds take long | The MFC first; the template is fixed in 16.7; the skill is written from doing it once |
