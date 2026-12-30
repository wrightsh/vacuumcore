---
name: draft-trials
description: Draft or change what the trials of a VacuumCore tool hold it to — the hazards, faults, and starting points in tools/<tool>/trials.toml, and the definitions and rests in its behavior files — then run them and sort the failing cells by cause for the user. Use when a tool has no trials.toml, when a tool gains a behavior, a device, or a fault, when `cargo xtask trials` says a line is wrong or missing, or when someone asks what a tool does when something breaks. An agent drafts; only the user approves. Written from the demo tool and the evaporator (Goal 23 steps 23.4, 23.7, and 23.8).
---

# Drafting a tool's trials

The trials run every behavior of a tool with each simulated fault, at each point of
the behavior, and judge every run. What they judge it by is written by hand:

- **Hazards**, in `tools/<tool>/trials.toml`: what must never hold on the plant.
- **Definitions**, in `behaviors/<system>.json`: what a state means.
- **Rest**, beside a behavior's `on_abort`: what it leaves when it fails.

Read "The trials" in `AGENTS.md`, then `tools/evaporator/trials.toml` and
`tools/evaporator/behaviors/chamber.json`, which are the example to follow. The demo
tool's, in `tools/rie/`, has recipes and a tool behavior too.

Four rules hold throughout:

- **Never run `--approve`, on the tool or on a copy, and never write an
  `.approved` file.** The user does, with their own hands. `--check` fails until
  then, and that is right.
- **Say what is wanted, not what the tool does.** Draft from the interlocks, the
  decisions, the manuals, and the user, before any run. A line written from a
  run's result passes, and says nothing.
- **Never weaken a line to make a cell pass.** One that turns out wrong goes to the user
  with the reason.
- **Fix no behavior, interlock, or device here.** What fails is a finding.

## 1. See what can be asked

```
cargo xtask trials --tool <name or folder> --list
```

It prints every true value by device. A hazard names those and no reading. What
has nothing simulated behind it is listed at the end: of that a hazard can name only the
output that drives it, and a definition or a rest is judged by the reading.

A tool with nothing simulated, such as a bench set-up, can have trials too, but they
show only the logic: `tools/bench/trials`.

## 2. Hazards

A hazard is the damage an interlock exists to prevent, written once for every
behavior and every fault. Go through the tool's interlocks and ask of each what it
is there for; then through what the user worries about that no interlock covers.

```toml
[[hazard]]
id = "EVAP-H3"
title = "The chamber is open to the air and to the cryo pump"
when = [
  { actual = "chamber.v_vent.position", above = 0.0 },
  { actual = "chamber.v_hivac.position", above = 0.0 },
]
for_ms = 0
source = ["D212"]
```

- All of `when` must hold together. `any`, a second list, needs at least one of its two
  or more as well. A limit is `above` or `below`; `{ output = "<device>", on = true }` is
  only for a device that nothing is simulated behind.
- **`for_ms` is how long it may hold,** and has no default. 0 is never. Where a
  trip has to be sent and a valve has to move, give it that time and a little more,
  and say in a comment where the number is from.
- **A time can hide something.** The evaporator's first hazard allows 2 s for a trip, and
  so missed the valve opening on a chamber at 667 Torr for less than that. A second one, with a
  higher limit and `for_ms = 0`, sees it.
- Mind which side of a valve a gauge is on: with the foreline valve shut the
  foreline gauge does not say what the turbo turns against, so RIE-H1 asks that the
  valve is open.
- An `id` is `<TOOL>-H<n>`, kept for good and never used again.
- A `source` exists: a decision (`D89`), a goal (`goal-08`), `manual: …`, or `bench: …`.
- What the simulator has no part for is an `[[unseen]]` with a `title` and a `why`. Look
  for these on purpose: they are what nobody would miss in a table of passes.

## 3. Definitions and rests

In the system's behavior file, the conditions a `wait_until` takes, on the system's
own devices. The tool's states, in `tool.json`, are defined by its systems' states.

- Every state that a behavior ends on with success has a definition, or
  `{ "none": "<why no reading shows it>" }`. An in-between state may have none.
- Name all that the state promises, not only what the behavior just did: `vented` has
  the pumps' valves shut and the gases off.
- **Give a threshold room from the one the behavior waits for.** `vent` waits for 700
  Torr, and a definition of 700 was denied by the gauge's rounding with nothing
  broken; it is 695. Room is for rounding, and not for a tool that stops too soon.
- Every behavior of a system has a `rest`, or a `none` with its reason. A tool
  behavior has none: its system's counts. Ask of each valve, gas, pump, and power it
  touches: may this be left as it is when the run fails halfway?

## 4. What is run

- `[[trial]]` with `from`: the behaviors run before, each to success. A behavior with no
  line starts from the tool as it starts, at atmosphere. One with a recipe needs a line
  that names it.
- `[[fault]]` gives the `values` of a fault that takes one, with `on = "*"` for every
  part or a list of names; a line that names a part comes before `"*"`. Choose one value
  the tool should ride out and one it should notice, and say in a comment
  what each is against: more than the pump can take, outside the time-out.
- `[[untried]]` leaves out a behavior or a fault, with a `why` that says something: one
  of a letter is refused. It is in the document.
- `[[case]]` is two faults or more, by hand. A place is `"before"`, `"after"`, or
  `{ node = "<title>" }`, the node's title in the tree, with an optional `pct` of 10, 50,
  or 90 and a recipe's `step`, from 1.

`cargo xtask trials --tool <name> --authored` prints it all in words and names every
line that is wrong or missing. Go on until it names nothing, then show the user this text and
wait: they read it before anything is run on it.

A built-in tool's `trials.toml` goes into `BUILT_IN_FILES` in
`crates/vc-config/src/tool.rs`.

## 5. Run it, and read the runs with no fault first

```
cargo xtask trials --tool <name>
cargo xtask trials --tool <folder> --out <folder for its document>
```

The second is for a tool that is not built in; `--out` is never inside its folder. Each
takes some 5 minutes for a tool of the demo's size.

In the document, read "With no fault" before any cell. A finding there is a wrong line or a
behavior that does wrong with nothing broken, and it hides the same thing in
every trial of that behavior. Settle it before you read a cell.

Then look for lines that see nothing. For each hazard, find a fault that should bring
it about and look at its cell (`--cell '<behavior> / <fault>'`).

## 6. Sort the failing cells by cause

A list of 280 cells helps nobody. Start from the table "By what is wrong", read one
timeline of each kind, and put every failing cell under one cause, that of its worst
point. The evaporator's 42 came to five, the demo's 120 to thirteen; the tables of steps 23.7
and 23.8 in `docs/goals/goal-23-trials.md` are the form:

| | What happens | Cells | Goes to |
|---|---|---|---|

"Goes to" is proposed by you and settled by the user: a change of its own, a goal in
`ROADMAP.md`, or accepted with the reason. Say which are the hardware's to solve, such as a
valve with no switches, and ask before proposing any: the user knows what fits.

To see a cell happen: `vc-operator --tool <name> --replay '<cell>'`.

## 7. Hand over

Give the user the causes, the open questions, and the command, and wait:

```
cargo xtask trials --approve <name>
```

It runs everything again and refuses if the document is not the one it gives, so build
that last. Then write the counts, the causes, and what the user changed into the goal
document, and check that `cargo xtask ci` is clean.

After a later change to one behavior, `--check --behavior <system>.<behavior>` lists
what moved, in seconds. It names the behaviors that only start from the one that changed and are not
run; `--check` alone runs them all.
