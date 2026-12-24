---
name: document-device
description: Write or update the document of a VacuumCore device kind (docs/devices/<kind>.md) — its scenarios, the lines and assumptions in its authored file, and for a kind that has none yet its adapter in the scenario runner. Use when a goal step says to document a device kind, when a new kind has been added, when `cargo xtask device-docs --check` or CI names something missing or stale, or when a change to a state machine, a device-file key, a command, or a fault changes what a kind's document says. Written from the MFC (Goal 16 steps 16.5 to 16.7).
---

# Documenting a device kind

A kind's document is built, never written. `cargo xtask device-docs` makes
`docs/devices/<kind>.md` from three things:

- **Facts,** from the tables the applications read. You write none.
- **Timelines,** from `docs/devices/<kind>.scenarios.toml`, run through the
  real `step`. You write the scenarios, not what they show.
- **What only a person can say,** from `docs/devices/<kind>.toml`: a line
  for each fact, the assumptions, what the kind does not do.

`<kind>` is the word in a device file: `valve`, `rf_generator`. The MFC's
three files are the example to follow, the valve's for a kind with
digital inputs and set-ups that differ, and the gauge's for one that only
reads: where a step below speaks of outputs, commands, faults, or Reset,
and the kind has none, there is nothing to do. Read AGENTS.md first, then
`docs/devices/mfc.toml`, `mfc.scenarios.toml`, and `mfc.md`.

Four rules hold throughout:

- **No device changes what it does.** Where the code, a test, a decision,
  and a goal document disagree, the document says what the code does, and
  you list the disagreement for the user (step 7). Do not fix it here.
- **Never run `--approve`, and never write the two `approved` keys.** The
  user does, with their own hands. Until then `--check` and `cargo test`
  fail on the approval, and that is right.
- **Never edit a built `.md`.** Change what it is built from.
- **Nothing recalled, only read.** Every line and every source comes from
  a file you opened in this session. A manual or a bench result is named
  only if it is public or in `docs/target-setup.md` (the clean-room rule).

## 1. See what is there

```
cargo xtask device-docs --check --kind <kind>
```

It names each thing that is missing. For a kind with no files yet, start
it with these two, so that there is a list to work from:

```toml
# docs/devices/<kind>.toml
format = 1
summary = "to do"
models = []
```

```toml
# docs/devices/<kind>.scenarios.toml
[device]
```

Then `cargo xtask device-docs --kind <kind>` writes the document with its
facts, and prints what is still to do. Read the facts: they are the list
of states, faults, keys, commands, and readings you will need a line for.

## 2. Read the kind

In this order, taking notes of anything that surprises you:

1. The state machine, `crates/vc-device/src/<file>.rs` (the file may have a
   shorter name than the kind: `rf.rs`, `turbo.rs`): the module comment,
   `step` line by line, and its tests. A kind may be built on another (a
   valve is a two-position device): read that one too.
2. `<kind>_spec` in `crates/vc-config/src/devices.rs`: what it refuses,
   and, as useful, what it accepts without a word. Its `bad_…` tests.
3. Its arms in `crates/vc-rt/src/task.rs` (`all_off` and `step`), what
   `trip` does with it, and its tests in `crates/vc-rt/tests/`: a file of
   its own, or cases in `devices.rs` and `interlocks.rs`.
4. The kind's section in the goal documents, and every decision that names
   it: `grep -n -i <word> docs/decisions.md docs/goals/*.md`. Decisions
   on a lost bus and on shutdown (D24, D70) bear on every kind.
5. Its entry in `tools/rie/devices.toml`, comments included, and its bench
   results in `docs/target-setup.md`. A kind may have neither: say so among
   the findings, and take its set-up from its goal document's example.
6. The approved document of a kind that shares its code or its interface,
   for the assumptions both make. Say the same thing in the same words.
7. Who uses what the kind reports: conditions and trips
   (`crates/vc-api/src/interlock.rs`, `crates/vc-config/src/interlocks.rs`),
   behaviors (`crates/vc-config/src/behaviors.rs`), and the run files
   (`crates/vc-system/src/recording.rs`). For a kind that only reads, most
   of what surprises is here.

## 3. The adapter, for a kind that has none

If the kind is not in `enum Machine` in `crates/vc-devdoc/src/run.rs`, add
it (its scenarios are refused until then, "cannot be run for this type
yet"): its variant, and
its arm in `new`, `outputs`, `step`, and `status`. Take the kind out of
the list in `new` that returns the error.

- Copy the meaning of the kind's arms in `task.rs`, `all_off` included:
  `clear_output` and then the command that takes it to rest, in the same
  cycle, or, where there is no such command, what the task calls instead
  (`rest()` for a throttle valve). No test compares the two, so compare them yourself, line by line.
- `outputs` names the output keys as the device file does, in one order;
  `step` returns their values in that order: `number(…)` for an analog
  one, `on_off(…)` for a digital one. A kind with no output returns
  nothing from both, and its timelines show its readings instead.
- An input is read by its device-file key, with `inputs.analog` or
  `inputs.digital`. A digital input is asserted or not: the inversion of a
  normally closed contact is the task's and is not in a scenario. An
  output that the task inverts is shown at the level on the terminal.
- Which outputs there are may depend on the set-up, as the RF generator's
  regulation output does: `outputs` names those this device has.
- An optional input that is not wired may be `None` to the state machine,
  not off: look at its arm in `task.rs`, and use `inputs.wired`.
- `inputs.valid()` is already false while the bus is lost, as in the task.
- When the scenarios are written (step 4), add two tests beside the valve's: that the kind's scenarios reach
  everything, and what All off does in each set-up that changes it. The
  `rows` helper there reads the first output; for a kind with none, use
  the gauge's `read`.

## 4. The scenarios

A scenario is a story an engineer would ask about, told once:

```toml
[device]                    # device-file keys; signals wire themselves
settle_ms = 1000

[[scenario]]
name = "deviation"          # letters, digits, `_`: its heading and link
title = "The flow stays out of tolerance for the deviation time"
device = { on_fault = "hold" }     # only where it differs
steps = [
  { at_ms = 0, command = "mfc.set_flow", value = 100.0 },
  { at_ms = 0, input = { flow = 100.0 } },
  { until_ms = 4500 },
]
```

- Times are multiples of 10 ms. Every input starts at 0, or off, and
  valid. Where rest is not all off, begin nearly every scenario with the
  resting inputs at 0 ms: a normally closed valve with its closed switch
  on. Without them it spends the scenario on its way there.
- `input` takes the input keys, and `valid` and `bus_lost`. `command`
  takes the kind's commands and `all_off`, one in a cycle.
- An analog input is what the bus file's scale makes of the signal, in the
  unit the kind takes: volts for a log gauge, a pressure for a linear one.
- A required signal is wired by itself, and one of a pair (a switch or a
  travel time) unless the other key is given. An optional signal is wired
  with `<key> = true`. `<key> = false` takes away a key that `[device]`
  gives, or leaves a signal unwired.
- Choose round times far enough apart to read in a table, not those of a
  real device.
- A title is a sentence without its full stop: what happens, and what
  comes of it.

**Cover** what `--check` asks for: every state, fault, command, and
`on_fault` choice; a lost bus; All off; Reset. Then add what a reader
would get wrong without it. For the MFC those were: a time that starts
again, a disturbance too short to matter, an input that is invalid at
rest, All off in a held fault, and a lost bus in a held fault. Each
`on_fault` needs one scenario only: the table under Faults runs the first
scenario of each fault again with every choice. So put first, for each
fault, one in which an output is on: from rest every choice reads the same.
A kind with no `on_fault`, or only one, has the one reaction to each fault.

Predict each timeline before you build it, then read it in the document.
**A timeline that is not what you predicted is a finding,** not a mistake
to edit away: work out which line of `step` made it. Keep the scenario,
write the finding down with the line, and go on; the user hears of every
one in step 7, before anything is approved. Stop and ask at once only when
you cannot tell what the kind is meant to do.

A finding on the state machine alone may not be one in the tool: the task
sits between it and the wire. Where it matters what an output does, try it
through the cyclic task on the simulator (so too for one bad channel among
several, as `valid` in a scenario is for all of them), in a throw-away
test like those in `crates/vc-rt/tests/`, and say which of the two you
saw.

## 5. The authored lines

One entry for each state, fault, key, command, and reading, by name:

- **A state:** what is true while the device is in it, and how it leaves.
- **A fault:** what was seen, for how long, and the usual causes.
- **A key:** what the number means, what it is measured from, and what
  starts it again. Say what is easy to get wrong (% of full scale, not of
  the setpoint), and what the parser does not check.
- **A command:** what it does, also in the states where that is not plain.
- **A reading:** what it is in a fault, and while the input is invalid.

Do not repeat the row: its type, its default, and whether it is required
are printed beside the line. Write plain sentences, with keys and states
in backticks.

`summary` says what the kind is and what VacuumCore does with it. `models`
lists the hardware it stands for, and only what the catalogue's terminals
can connect. An example of hardware that no file names is allowed here, in
plain general terms; tell the user which are yours.

## 6. The assumptions, and what it does not do

An assumption is something the kind takes to be true of the hardware, the
wiring, or the process, which it cannot see for itself. Find them by
asking of the code you read:

- What does it believe about each input, and what if that is wrong while
  the input looks fine?
- What does each output rely on the hardware to do, and to do by itself
  when the program stops?
- What is it blind to in each state? At rest it is often everything. Which
  states end on a time alone, with no input that says so?
- What does it take to be so in its first cycle, when the program was
  restarted and the hardware was not?
- What does it keep that no column of a timeline shows, such as a setpoint
  while the output is zero, and what brings that back? Say it in the lines.
- What do All off and a lost bus leave on, among all of its outputs?
- Which other command drives the same output, so that an interlock that
  names only one of them is passed by?
- Does it still look at an input once it has arrived, and what if the
  hardware then moves away?
- What do swapped or stuck inputs do from each end, and from between them?
  One starting place can give the wrong answer.
- What starts each of its times again, and can that put a fault off?
- What does a command do that comes in the same cycle as a fault, or while
  an input is already invalid?
- Which mistakes in a device file or a bus file does nothing refuse?
- Which smallest or largest value does something nobody expects? The
  MFC settles on a setpoint inside its tolerance with no flow at all.
- What did a decision choose for the user that another tool could want
  otherwise?

For each one:

- `id`: the kind's prefix (`id_prefix` in `authored.rs`) and the next
  number. Once the user has approved it, an id is for good: never
  renumber, and never use one again.
- `about`: `hardware`, `wiring`, `process`, or `software`.
- `text`: what is taken to be true, and what follows if it is not. Speak
  of this device only, not of others in its line. State what happens, not
  what a tool ought to do: a user may have to live with less than ideal
  hardware.
- `source`: the decision (`D43`), the goal (`goal-04`), or `manual: …` or
  `bench: …` where you read it, also for a check that a document says is
  still owed. Where only the code says it, name the
  decision or goal that is nearest, and tell the user that none states it.
- `checked_by`, or `not_checked` with the reason, never both. A test or a
  scenario counts only if it would fail, or read otherwise, were the text
  untrue. Many texts have two halves, a belief about the hardware and what
  the code does if it is wrong. The belief decides: if in some set-up the
  kind allows nothing would show that it is wrong, it is `not_checked`,
  whatever is tested of the rest. If the text only says what the code
  does, a scenario checks it. A test made with another kind counts when
  the code it runs is the same; prefer one of this kind's own. Write a
  missing test for something the kind is meant to do, not for a mistake
  that the device file happens to take.

Before you say that nothing refuses something, try it: a device file with
the mistake, through `resolve_devices`, in a throw-away test you then
delete. One in `crates/vc-rt/tests/` can also run the device in the task;
its helpers are private to each file there, so start from a copy of the
file nearest to what you try. The catalogue's digital input terminal flags
nothing: to try an invalid digital input in the task, add a changed copy of
it with `Catalogue::add_str`.

**A bug is not an assumption.** Where the kind does what a decision, a goal,
or its own comment says it must not, do not write it up as something a
tool takes for granted: that asks the user to approve the bug. Keep the
scenario that shows it, leave the assumption out, and put it first among
your findings, with what it contradicts, how far it reaches (other kinds
on the same code, tools that are set up for it), and that the user may
want it fixed before they approve. The same goes for what a decision did
choose, when its reason does not hold for this kind or this set-up: that
is the user's to weigh again, not to approve by the way. One thing can be
both: that a dead gauge gives 0 V, and reads as a good vacuum, is a belief
about the hardware and is written as an assumption; that an interlock then
holds is a rule to weigh, and is a finding.

Where the code ignores something and no rule says that it should not, write
what it takes for granted as an assumption, and report the gap as well.
Where a decision can be read two ways, and the code does one of them, that
is a finding too: say both.

For a kind that only reads, expect nearly every assumption to be
`not_checked`: it has nothing to compare its input with.

**A finding that reaches a kind already documented** (shared code, the same
rule in the task) is reported with the kinds it reaches and what their
documents say or leave out. Do not change those documents: their
assumptions are approved, and the user decides.

`does_not` lists what a reader might expect and will not find. `builder`
is what to wire, set, and measure, in the order it is done.

## 7. Show the user, then stop

1. `cargo xtask device-docs --kind <kind>`. Nothing may be left to do but
   the approval. Read the whole document as someone who has not seen the
   code.
2. `cargo fmt --all`, and `cargo xtask ci`. It stops at the device
   documents, before the tests, and the one thing it may name is the
   approval. So run `cargo test --workspace --no-fail-fast` as well: the
   one failure allowed is `the_documents_in_the_repository_are_what_is_built`,
   on the approval too. The whole CI is step 5's.
3. Show the user, in your answer: the assumptions as a table (id, text,
   checked or not), what the kind does not do, and **what you found**:
   each surprise, each disagreement, each mistake nothing refuses, with
   the file and line. Say that you changed none of them.
4. Change what the user changes. Then they run, themselves:

   ```bash
   cargo xtask device-docs --approve <kind>
   ```

   It writes the date into the authored file and builds the document
   again. An assumption edited afterwards needs it once more.
5. Then run `cargo xtask ci` again: it must pass whole.
6. Record the findings in the step's result in the goal document, unless
   the session that started you keeps it. Tick the step after the approval,
   and commit only when asked, with the kind's three files and the adapter
   in one commit.

## A change to a kind that has a document

The change, its scenarios, its lines, and the built document go in one
commit. `--check` names the timelines that changed: each is either what
you meant, or a finding. An assumption is never removed to make a check
pass. Build with `cargo xtask device-docs` and no `--kind`: a changed key or
default is in the tool sheets too (`docs/tools/`), and a kind's summary in
the index.
