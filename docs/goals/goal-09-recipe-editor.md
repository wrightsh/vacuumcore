# Goal 9 — Recipe editor

Status: current, started with Goal 8's step 8.8 still open; steps 9.1,
9.2, 9.2a, 9.3, 9.4, 9.5, 9.6, 9.7, 9.8, 9.9, and 9.10 done (every
step; the goal is met, with Goal 8's 8.8 still open). Written
2026-12-01 (D96 to D102; D103 after it), from the user's description of how recipes are
to work. The design was gone through with the user the same day; the
table under "Settled in step 9.1" says which decision holds each choice.

## Outcome

A system behavior can take its values from a recipe, and a process
engineer writes recipes on the Recipe tab.

1. **A behavior declares the shape of its recipe.** A system behavior,
   such as `chamber.process`, lists the parameters it runs with: some
   once for the whole run, some once per step. Each has a type, a unit,
   limits, and a default. A behavior without a shape is as in Goal 7.
2. **Trees read parameters.** Where a tree had a constant (a flow, a
   power, a pressure threshold, a wait, a timeout) it can name a
   parameter instead. The behavior decides when each parameter is used;
   the recipe only says what its value is.
3. **A `steps` node** runs its child once for each step of the recipe.
4. **Three types**: a number with a unit (`float`), a time, and a choice
   from a list (run the generator in forward or load regulation).
5. **A recipe is a file**, one per recipe, written for one behavior. It
   is checked against that behavior's shape and against the devices the
   behavior binds its parameters to, when it is opened, when it is saved,
   and again when it is used. A recipe that fails is listed with what is
   wrong and cannot be started.
6. **The Recipe tab** lists the recipes and edits one: a table with a row
   per step parameter and a column per step, with steps added, removed,
   copied, and moved; and a second table of one column for the run
   parameters. A value outside its limits is marked and cannot be saved.
7. **Starting with a recipe.** Start on a recipe behavior asks which
   recipe. The run uses the recipe as it was at the start; a later save
   does not reach it.
8. **A tool behavior passes a recipe on.** A tool behavior that runs a
   recipe behavior is started with a recipe and hands it to the system.
   It never reads a value from it (D74).
9. **The command log** has the recipe's name, a hash of its file, and the
   values it ran with at the start, and an entry as each step begins.
10. **The demo tool's chamber becomes one system**, gas lines and all,
    with a `process` behavior and two recipes; a load lock beside it is
    a second system (D104).

## Not in this goal

The Run tab, and asking for a value at the start: a cell can be marked
"ask at run" and the file format holds it, but the prompt comes with the
Run tab (Goal 10); here such a cell runs with its default. New device
kinds: a pressure controller and a temperature controller will give a
recipe a pressure setpoint and a chuck temperature; this goal uses the
kinds that exist (MFC flow, RF power and regulation, gauge thresholds,
times) and makes sure a new kind needs no recipe code. Logging setpoints
and readbacks against time for each step (Goal 11); this goal leaves what
that needs, listed under "For process data, later". Ramps between steps.
A step that ends on a signal instead of a time, other than what the tree
itself does with `wait_until`. A recipe named inside a behavior file, so
that a tool sequence always runs the same clean. More than one recipe in
one start. Recipe shapes on tool behaviors. Shapes shared between
behaviors, or kept in files of their own. Editing a shape on screen: it
is written in the behavior file by hand, and shown. Limits that differ
per recipe or per level. Integer and yes/no parameters. Version history,
import, and export of recipes. Recipes on `vc-bench`.

The recipe format here is VacuumCore's own, designed from the user's
description. It is not taken from any other tool's software (AGENTS.md,
clean-room rule).

A recipe is process correctness. Its limits are not a safety function and
are never documented as one (AGENTS.md, safety rules): a value inside its
limits still goes through the device's interlocks like any command.

## Bench hardware

No new terminals. The bench tool of Goal 7
(`configs/bench-tool-devices.toml`, system `bench`) gets one recipe
behavior on its MFC and its switchless valve `v2`: per step a flow and a
time. Its recipes live in `configs/bench-recipes/`.

## Design for this goal

### Where things live

```
crates/vc-api           + the value range of a command per kind; parameter
                          references in compiled leaves and conditions; the
                          recipe table; OwnerStatus: recipe and step;
                          events: step started; registry ids recipe.save
                          and recipe.delete; Target::Recipe
crates/vc-bt            + the steps node; a time that is a parameter
crates/vc-config        + the shape in behavior files, parameter references,
                          the param condition: parse, check, compile;
                          recipe files: parse, check, compile to a table
crates/vc-system        + the recipe slot per system, values looked up in
                          a tick, the step counter
crates/vc-rt            + recipe tables on the load ring
crates/vc-gateway       + the recipe library (list, check, save, delete,
                          rename), start with a recipe, the log entries
crates/vc-host          + --recipes <dir>
apps/vc-operator        + the Recipe tab; on Behaviors: the steps node,
                          parameters in value fields, the recipe picker
crates/vc-theme, themes + tokens for the recipe table
configs/demo-tool       one system; behaviors/chamber.json gains process;
                          recipes/
configs/bench-behaviors, configs/bench-recipes   the bench's
.claude/skills/add-device  + how a new kind's values reach recipes
```

### Words

| Word | Meaning |
|---|---|
| Shape | The parameters one behavior takes from a recipe: a run list and a step list |
| Parameter | One row: a name, a type, limits, a default |
| Run parameter | Has one value for the whole run. Usually something slow, such as a chuck temperature or a base pressure |
| Step parameter | Has one value in each step |
| Recipe | A file of values for one behavior's shape: the run values and a list of steps |
| Binding | A place in the tree that reads a parameter. It is what ties a parameter to a device |

### The shape, in the behavior file

```json
{ "name": "process", "title": "Run process",
  "recipe": {
    "max_steps": 20,
    "run": [
      { "name": "base_pressure", "title": "Base pressure", "type": "float",
        "unit": "Torr", "min": 1e-6, "max": 1e-3, "default": 5e-5 },
      { "name": "rf_mode", "title": "RF regulation", "type": "choice",
        "options": [ { "name": "forward", "title": "Forward" },
                     { "name": "load", "title": "Load" } ],
        "default": "forward" }
    ],
    "step": [
      { "name": "time", "title": "Step time", "type": "time",
        "min": 1, "max": 3600, "default": 10 },
      { "name": "ar_flow", "title": "Ar flow", "type": "float",
        "unit": "sccm", "min": 5, "max": 150, "default": 50 },
      { "name": "o2_flow", "title": "O2 flow", "type": "float",
        "unit": "sccm", "min": 1, "max": 40, "default": 5 },
      { "name": "rf_power", "title": "RF power", "type": "float",
        "unit": "W", "min": 10, "max": 600, "default": 100 }
    ]
  },
  "root": { "kind": "sequence", "children": [ … ] } }
```

| Key | | Meaning |
|---|---|---|
| `recipe` | optional | Present: the behavior needs a recipe to start. System behaviors only |
| `max_steps` | optional, default and at most 32 | The most steps a recipe for this behavior may have |
| `run`, `step` | each optional, one must have an entry | The two lists. With no `step` entries the recipe has no step table and the tree has no `steps` node |
| `name` | required | Lower case, digits, underscores; unique in the shape. This is what trees and recipe files use |
| `title` | optional | The row's label on screen; the name otherwise |
| `type` | required | `float`, `time`, or `choice` |
| `unit` | `float` only, optional | Shown beside the row. Where the parameter is a gauge threshold it must be the gauge's unit. Where it is a command's value and both give a unit, they must be the same |
| `min`, `max` | required for `float` and `time` | The limits a recipe's value must be within. A time's are in seconds, and its `min` at least one cycle |
| `options` | `choice` only, 2 to 8 | Each a `name` and an optional `title` |
| `default` | required | What a new recipe starts with, and what an "ask at run" cell runs with in this goal. Within the limits |

The shape is part of the behavior, so it is saved with `behavior.save`,
at Admin (D77): the limits are set by whoever defines the tool. In this
goal it is edited in the file; the Behaviors tab shows it and keeps it
through a save.

### Reading a parameter in a tree

A parameter is named where a number was written:

```json
{ "device": "mfc_ar", "command": "mfc.set_flow",
  "value": { "param": "ar_flow" }, "until": "controlling" }
```

| Where | Type |
|---|---|
| `value` of a command in a `command` node | `float` |
| `below` and `above` of a gauge condition | `float` |
| `ms` of a `wait` | `time` |
| `timeout_ms` of a `wait_until` or a `command` node | `time` |

A time is written in seconds in the shape and the recipe and is turned
into milliseconds when the recipe is compiled; its resolution in the tree
is one cycle, as for any wait.

A choice is read by a condition, usable in `check`:

```json
{ "param": "rf_mode", "is": "load" }
```

Forward and load regulation are two commands with no value, so a choice
cannot be a command's `value`. A tree picks a branch instead, and can do
more in a branch than send one command:

```json
{ "kind": "selector", "children": [
  { "kind": "sequence", "children": [
    { "kind": "check", "conditions": [ { "param": "rf_mode", "is": "load" } ] },
    { "kind": "command", "commands": [
      { "device": "rf", "command": "rf.regulate_load" } ] } ] },
  { "kind": "sequence", "children": [
    { "kind": "check", "conditions": [ { "param": "rf_mode", "is": "forward" } ] },
    { "kind": "command", "commands": [
      { "device": "rf", "command": "rf.regulate_forward" } ] } ] } ] }
```

Each branch begins with its own check, so a refused command in one does
not fall through to the other.

The regulation is a run parameter in the demo, not a step parameter: a
generator changes its mode only while RF is off, and the demo keeps RF
on from the first step to the last (D103). Asking for the mode it is
already in, while off, is accepted and changes nothing, so the branch
for the generator's starting mode does not fail.

### The limits a value must meet (binding)

A recipe never names a device. The tree does, where it reads the
parameter, and the check follows that:

- Each kind says, for a command that takes a value, what range this
  device accepts: an MFC's `mfc.set_flow` is 0 to its `full_scale`, an RF
  generator's `rf.set_power` up to its `max_power`, a gauge threshold the
  gauge's `min` to `max`. It is data in `vc-api` beside the command and
  condition tables (D66, D87), filled from the device file.
- A parameter's **effective range** is its shape's `min` to `max`, made
  narrower by every place the tree reads it. `ar_flow` is 5 to 150 in the
  shape; if `mfc_ar`'s full scale were 100, a recipe could give 5 to 100.
- A behavior file is refused if a parameter's effective range is empty.
- The Recipe tab shows the effective range, and says which device made it
  narrower than the shape's.
- A device file that is changed later is seen at the next check: recipes
  that no longer fit are listed as invalid with the cell and the device.
  Nothing is clamped to fit.
- The device still clamps and checks as it always has. The recipe check
  is there so the engineer is told before the run, not so the device can
  trust the value.

A behavior file is refused, with the owner, behavior, node, and key as in
Goal 7, for: a `param` that the shape does not have; one of the wrong
type for its place; a step parameter read outside the `steps` node; a
parameter no node reads; a `param` condition naming an option the choice
does not have; a shape on a tool behavior; a default outside the limits;
`min` above `max`; more than the fixed numbers below; a `steps` node in
a behavior whose shape has no step parameters, or a second one; a shape
with step parameters and no `steps` node; a unit that does not match the
device's, as above.

Until a recipe can be loaded (step 9.4), a parameter has no value, and
each place that reads one fails safe: a `command` node with one sends
none of its commands and fails, a condition that reads one does not hold,
and a `wait` or a timeout that is one fails its node.

### The steps node

| Kind | In | Children | Does |
|---|---|---|---|
| `steps` | system | 1 | Runs its child once for each step of the recipe, in order. Fails when the child fails; succeeds when the child has succeeded for the last step |

- Inside it, a step parameter has the value of the step being run. Run
  parameters can be read anywhere in the tree.
- A behavior has at most one `steps` node, and has one exactly when its
  shape has step parameters.
- It starts at most one step in a tick, as `repeat` starts one round.
- What happens between steps is the tree's: the demo's `process` leaves
  gas flowing from one step to the next and switches RF off only after
  the last.
- The owner's status in the snapshot carries the step being run and how
  many there are. The task reports each step's start on the event ring.

### Recipe files

One JSON file per recipe in a recipes directory, `--recipes <dir>`
(default `/var/lib/vacuumcore/recipes` on the real bus, else in the
configuration directory, as for behaviors). The file's name is the
recipe's name: `oxide_etch.json`. The directory is written by the station
account (D78).

```json
{ "for": "chamber.process",
  "title": "Oxide etch",
  "note": "Standard etch, 300 W.",
  "run": { "base_pressure": 5e-5, "rf_mode": "load" },
  "steps": [
    { "name": "Strike", "time": 5, "ar_flow": 100, "o2_flow": 5,
      "rf_power": 50 },
    { "name": "Etch", "time": { "ask": true, "default": 60 },
      "ar_flow": 100, "o2_flow": 20, "rf_power": 300 }
  ] }
```

- `for` names the behavior whose shape the recipe is written for.
- A step is one object, so adding, removing, copying, and moving a step
  each change one entry of the list. A step's `name` is its column
  heading and is what the log calls it.
- A cell is a number, an option's name, or `{ "ask": true, "default": v }`.
- Unknown keys are refused, as in every VacuumCore file.

A recipe is **invalid**, with a message naming the step and the
parameter, for: a `for` that names no recipe behavior; a parameter the
shape has that the recipe does not; one the recipe has that the shape
does not; a value of the wrong type, not a finite number, outside the
effective range, or not one of the options; no steps, or more than
`max_steps`; a file that does not parse.

- **When it is checked:** when the directory is read at startup and
  after any behavior save (a shape may have changed); when a recipe is
  opened; when it is saved; when it is started.
- An invalid recipe does not stop startup. It is listed, marked, and
  cannot be started.
- **When a shape changes**, the recipes written for it are checked again,
  and **the person is told when they open one**: a notice above the
  tables lists what changed since the recipe was saved ("RF regulation
  was added, set to Forward", "Bias power is no longer part of this
  behavior and will be removed", "Ar flow: 120 sccm is now above 100
  sccm"). A new row is filled with the default and marked; a row the
  shape no longer has is shown struck through and goes at the save; a
  value now outside its range is marked like any other.
- Until it is saved again such a recipe is invalid and cannot be
  started. A default is never put into a process without a person
  seeing it.
- **Ask at run.** The cell's `default` meets the limits like any value.
  In this goal a start uses the default and the log says so. Goal 10
  adds the prompt, and checks what is typed in the same way.

### In the cyclic task

- A recipe is compiled outside the task into a fixed table: run values,
  then a row per step. A `float` is a number, a time is milliseconds, a
  choice is the option's index. Parameter names are gone by then; a
  compiled leaf holds an index into the table.
- Fixed numbers, checked when files load: 32 steps, 32 step parameters
  and 16 run parameters in a shape, 8 options in a choice.
- Each system has one **recipe slot**. A table reaches it boxed on the
  load ring, and the table it replaces goes back on the return ring to
  be freed outside the cycle, as trees do (D79). The slot is not replaced
  while the system runs a recipe behavior, so a run keeps the values it
  started with.
- Start on a recipe behavior names the load it expects in the slot. With
  another table there, or none, it is refused. A recipe behavior cannot
  start with no recipe.
- A table names the version of the behavior it was compiled for. A
  behavior saved again after that, its shape's limits included, makes
  the table one a start refuses, "the recipe is not loaded": a tool whose
  `run` node reaches it after such a save fails there rather than run
  values checked against the shape as it was (found in review after
  9.10).
- Reading a value in a tick is an array index. Nothing allocates;
  `no_alloc` covers a behavior running through its steps.
- All off, a lost bus, Stop, a failure, a device fault, and a trip are as
  in Goals 7 and 8. Nothing about a recipe changes what they do.

### Starting, and tool behaviors

- **`behavior.start`** on a recipe behavior carries a recipe's name. The
  gateway checks the recipe again, compiles it, loads the slot, and then
  queues the start. The start is refused, with the reason on the button,
  when no recipe is given or the recipe is invalid.
- A recipe saved or deleted while it runs does not touch the run. The
  Recipe tab says "running an earlier version" beside it.
- **A tool behavior** with a `run` node on a recipe behavior needs a
  recipe for that behavior when it is started. The gateway loads the
  system's slot and starts the tool behavior; the `run` node starts the
  system behavior with what is in the slot. The tool tree reads no value
  (D74).
- A tool behavior may run one recipe behavior in this goal. A file with
  `run` nodes on two different ones is refused.
- Levels are as they are: `behavior.start` at Service (D77). Operator
  starts runs from the Run tab in Goal 10.
- A start is given a recipe only by `start_recipe`, by the recipe's name.
  A request that carries a table's key itself is refused ("start a recipe
  by its name"), so every run is read, checked, and logged with its
  values (found in review after 9.10).

### In the gateway

- **The recipe library**, beside the behavior library: it reads the
  directory, keeps each recipe with its check result, and is asked to
  list, check a draft, save, rename, and delete. A save is checked,
  written to its file, and checked into the list; nothing reaches the
  task until a start.
- **New commands** in the registry (Goal 5): `recipe.save` and
  `recipe.delete`, target a recipe, default level **Process** (D61).
  `access.toml` can raise them like any other.
- The effective ranges and the bindings (which parameter goes to which
  device and command) are kept with the compiled behavior, for the
  Recipe tab and for process data later.

### The command log

A save and a start are requests, so they are `command` entries like
every other request, with the recipe added; a step has an entry of its
own.

```json
{"kind":"command","target":"oxide_etch","command":"recipe.save",
 "user":"process","result":"applied","hash":"9f2c41d07a3e", …}
{"kind":"command","target":"chamber.process","command":"behavior.start",
 "result":"applied","recipe":"oxide_etch","hash":"9f2c41d07a3e",
 "values":{"run":{"base_pressure":5e-5,"rf_mode":"load"},"steps":[{"name":"Strike", …}]},
 "asked":[{"step":2,"param":"time","value":60,"from":"default"}], …}
{"kind":"step","target":"chamber.process","step":2,"of":2,"name":"Etch",
 "recipe":"oxide_etch","cycle":…}
```

- The hash is the first 12 hex digits of a BLAKE2s hash of the file's
  bytes, so two runs can be seen to have used the same recipe or not. It
  shows a change; it is not a signature.
- The start entry holds every value the run used, so the log is enough
  to know what ran after the recipe has been edited or deleted.
- A start the gateway refuses says why: `refused: recipe invalid: step 2
  (Etch): rf_power 800 W is above 600 W`.

### The Recipe tab

Open to everyone; the actions need `recipe.save` or `recipe.delete`, and
are greyed with the level they need otherwise (D61).

- **The list**, on the right as on Behaviors: recipes grouped under the
  behavior they are for, each with its title, and a mark and the problem
  if invalid. New, Copy, Rename, Delete (with a confirmation).
- **The header**: title, the behavior it is for, the note, and whether a
  run is using it.
- **Run parameters**: a table of one value column. Each row has the
  parameter's title, its unit, and its effective range.
- **Steps**: a row per step parameter and a column per step. The top row
  is the step's number and name. Add step, Copy step (a copy placed
  after it), Remove step, Move left, Move right. The column of the step
  being run is marked while a run uses this recipe.
- **Cells** by type: a number, a time in seconds, a dropdown for a
  choice. A number is applied on Enter and put back on Esc (D85). A cell
  outside its range is marked with the reason, and Save is disabled
  while any cell is.
- **Ask at run**: a toggle on a cell. The cell then shows its default
  with a mark.
- **Drafts** as on Behaviors (D85): one at a time, checked after each
  change by the code a save uses, the tab reads "Recipe (editing)", undo
  and redo.
- A new recipe starts with one step of defaults.
- **The notice** when a recipe no longer fits its behavior's shape, or a
  device's range: what changed, row by row, above the tables until the
  recipe is saved or closed.
- Tokens, by the AGENTS.md procedure with both built-in themes: the
  marked cell, the ask mark, the running column. The contrast check
  covers their text.

### The Behaviors tab

- The `steps` node is drawn with its child, and while running reads
  "Step 2 of 5: Etch".
- A value field (a command's value, a threshold, a wait, a timeout) can
  be switched between a number and a parameter of the right type. A
  `check` can take a `param` condition.
- A behavior's shape is shown in the fields panel, read only.
- Start on a recipe behavior opens a list of its valid recipes. Invalid
  ones are listed, greyed, with the problem.
- `vc-bench` shows the recipe and the step in its system row. It does not
  start recipe behaviors.

### The demo tool

- **One system.** `gasbox` goes; its valves and MFCs join `chamber`, and
  the layout becomes one drawing, the chamber in the middle: the gas
  lines and the vent into its top, the RF generator and the chamber
  gauge off its sides, and the pumping (gate valve, turbo, foreline,
  roughing) off its bottom.
  The interlocks do not change. `argon_oxygen` and `gas_off` become
  chamber behaviors. A system has one state, so the gas states are
  renamed to say what the chamber is doing: `gas_starting` and
  `gas_flowing` for `argon_oxygen`, and `gas_stopping` for `gas_off`,
  which ends in `high_vacuum` if the gate valve is open and the turbo
  at speed, and in `gas_off` otherwise, so that gases switched off in a
  vented chamber do not claim a vacuum. `tool.prepare` and
  `tool.shut_down` run chamber behaviors only.
- **A load lock** (step 9.2a, D104), a second system: a small chamber
  with a gauge, a vent valve, and a roughing valve to a pump of its own,
  the two valves interlocked against each other, and `pump_down` and
  `vent` behaviors. It has no transfer valve or arm to the chamber, and
  the tool's behaviors do not run it. The simulator's chamber model
  takes a chamber with no turbo and no foreline gauge for it.
- **Tests that need two systems** (a `run` node on each, a parallel
  node across them, one system in Manual while the other runs, a device
  moved between systems) keep the demo tool as it was before this goal,
  as a test fixture in `configs/test-two-systems/`. It is not a demo
  and the applications do not load it.
- **`chamber.process`**, with the shape above: set `processing`; wait
  until the chamber is below `base_pressure` (the simulator's base is
  about 1e-5 Torr, so the default is 5e-5); set the regulation from
  `rf_mode`; open the gas valves; `steps`: set both flows and wait until
  controlling, set `rf_power`, RF on, wait `time`; then RF off, flows to
  zero, close the gas valves, set `high_vacuum`.
- **`tool.run_recipe`**: run `chamber.pump_down`, then `chamber.process`
  with the recipe it was started with.
- **Recipes**: `oxide_etch` (two steps, above, in load regulation) and
  `descum` (one step, in forward regulation), so that both branches run.
  A third, kept in the tests and not the demo directory, is invalid in
  each way the list above names.
- The shape's minimums keep a flow of zero and a power of 0 W out of the
  demo: an MFC at zero is idle and never `controlling`, so the step's
  `until` would not be met. A tree that must take zero needs a branch
  for it; that is the tree author's, and is noted in Risks.

### For process data, later

Goal 11 logs setpoints and readbacks against time for each step. This
goal leaves it: the recipe and step in every snapshot; the step entries
in the command log with bus time; and the bindings, which say for each
parameter which device's setpoint and readback belong to it.

### The add-device skill

A new kind fills in the value range of each command that takes a value.
Its values can then be bound in a tree and limited in a recipe with no
change to recipe code. The skill's behaviors step gains this, and a test
that a recipe value outside the new device's range is refused.

### Tests

- Behavior files: the demo's `process` loads; one test per bad file in
  the list above; a behavior with no shape is unchanged; the effective
  range from one and from two bindings; an empty range.
- Recipe files: the demo's load; one test per kind of invalid recipe,
  each naming the step and parameter; a narrowed device makes a valid
  recipe invalid; a new parameter in the shape does; unknown keys.
- Engine: `steps` runs its child once per step, fails with it, starts
  one step per tick, and reports the step.
- Cyclic task: values reach the devices step by step; a time parameter
  waits that long; the choice takes each branch; a start with no table
  or another table is refused; the slot is not replaced during a run and
  is after it; All off and a lost bus during a step; `no_alloc` through
  a whole recipe and a slot load.
- Gateway: save, rename, delete, and their levels; start with a valid,
  an invalid, and a missing recipe; a tool behavior's recipe reaches the
  system; `check` and `submit` agree; the log entries above.
- Application (`egui_kittest`, both themes): the list with an invalid
  recipe; a recipe made from New, edited, a step copied, moved, and
  removed, saved, and then run; a cell out of range blocks Save and says
  why; the ask toggle; as Viewer everything is visible and each action
  says what it needs; the running column; the picker on Behaviors; undo;
  the notice for an added, a removed, and a narrowed parameter.

## Steps

- [x] **9.1 Decisions and this document.** D96 to D102; ROADMAP.md,
  AGENTS.md, the README's list, and `docs/architecture.md` follow.
  *Check:* this document leaves nothing open.
  *Result (2026-12-01):* settled with the user: the device link, the
  shape, steps, types, and files first (rows 1 to 9 and 12 below), then
  the remaining rows as proposed, and the demo tool's merge as step 9.2.
- [x] **9.2 The demo tool as one system.** Device file, layout,
  behaviors, the simulator's links, and the tests that name `gasbox`;
  the two-system fixture for the tests that need it.
  *Check:* every existing test passes, on the one-system tool or, where
  it is about two systems, on the fixture; the user looks at the
  drawing.
  *Result (2026-12-01):* `gasbox` is gone from the demo; its devices
  and behaviors are the chamber's, with the gas states renamed, and the
  tool's behaviors run chamber behaviors only. Tests about two systems
  run on `configs/test-two-systems/`; the rest name `chamber.*`. Two new
  tests: `gas_off` on a vented chamber ends in `gas_off`, and `prepare`
  runs two chamber behaviors one after the other. `cargo xtask ci`
  passes. The user looked at the drawing and had the turbo stack, the
  foreline, and the gas lines spaced out before accepting it.
- [x] **9.2a A load lock** (D104), asked for by the user after 9.2: the
  bus, device, behavior, and layout files; the simulator's chamber with
  no turbo.
  *Check:* `cargo xtask ci`, with tests that the load lock pumps down
  and vents on its own pump and that its valves block each other; the
  user looks at the drawing.
  *Result (2026-12-01):* system `loadlock` with `g_lock`, `v_vent`, and
  `v_rough`, on a new EL3062 (`ai_ll`) and two free outputs of `do_h2`.
  Simulated, it reaches 0.1 Torr in about 15 s and settles near
  0.03 Torr. Three new tests; `cargo xtask ci` passes. The user looked
  at the drawing and accepted it.
- [x] **9.3 Shapes and parameters in behavior files.** The value ranges
  in `vc-api`; the shape, `param`, and the `param` condition in
  `vc-config`; the effective range; and the `steps` node in the engine,
  moved here from 9.4 because the step-parameter rules need it.
  *Check:* the behavior-file tests.
  *Result (2026-12-01):* `vc-bt` has the `steps` node, and a wait or
  timeout can be a parameter (`Time`, `ParamId`), looked up through the
  caller's `Leaves`. `vc-api` has `DeviceKind::value_places`, a `Value`
  for thresholds, a parameter on a node's command, the `param`
  condition, and each parameter's name and options for clients;
  `vc-config` gives each place its range on a device
  (`ResolvedDevice::value_range`) and checks the shape and the tree
  against each other, with the effective range and the bindings in
  `ResolvedBehavior::recipe`. `vc-system` reads no value yet, so a
  parameter fails safe. The Behaviors tab shows a parameter by name and
  keeps it through a save. Tests: 24 for shapes and parameters, 6 for
  the engine, 1 for the system. `cargo xtask ci` passes.
- [x] **9.4 The cyclic task.** The recipe table and slot; the load ring;
  start with a recipe; the step in the snapshot and on the event ring.
  *Check:* the engine and cyclic-task tests, `no_alloc` included.
  *Result (2026-12-01):* `RecipeTable` in `vc-api`, of fixed size: run
  values, then a row per step, with the key it was loaded under and the
  behavior it was compiled for. A `Load` carries tables for systems'
  slots; a slot is not changed while its system runs a behavior that
  needs a recipe (`behavior running`), and the old table comes back to
  be freed. `Command::Behavior` names the table a start expects:
  without one, "needs a recipe"; with another table in the slot, one
  for another behavior, or one of another size, "the recipe is not
  loaded". Each owner's status has the recipe, the step, and the number
  of steps; the event ring has each step as it begins, once. Until 9.5
  the log writes a step as a behavior event ("step 2 of 3"), and until
  9.6 a tool's `run` node on a recipe behavior is refused with "needs a
  recipe". Tests: six in the cyclic task (values per step, a time
  parameter's wait, each branch of a choice, the refused starts, the
  slot during and after a run, All off and a lost bus during a step)
  and a `no_alloc` run through three steps with a slot load refused and
  taken. `cargo xtask ci` passes.
- [x] **9.5 Recipe files and the gateway.** Parse, check, compile;
  `--recipes`; the library; the registry ids; the log entries.
  *Check:* the recipe-file and gateway tests.
  *Result (2026-12-01):* `vc-config` reads a recipe file (`parse_recipe`),
  checks it against its behavior with every problem named by step and
  parameter (`check_recipe`), and compiles it to a table. The gateway's
  `RecipeLibrary` reads the directory at startup (`--recipes`), keeps
  each recipe with its check, writes through a temporary file, and
  checks every recipe again after a behavior save. `recipe.save` and
  `recipe.delete` are in the registry at Process; a rename needs both.
  `Gateway::start_recipe` reads the file again, checks it, sends its
  table on the load ring, and puts the start on the queue only once the
  slot holds it; if the table is refused, the start is recorded as
  rejected. A start of a recipe behavior with no recipe is refused with
  "needs a recipe". Also settled here: a step parameter cannot be
  called `name`, the step's own key. Tests: 10 for recipe files, 11 in
  the gateway. `cargo xtask ci` passes.
- [x] **9.6 Tool behaviors.** A recipe through a `run` node.
  *Check:* the gateway and system tests for it.
  *Result (2026-12-01):* a tool behavior with a `run` node on a recipe
  behavior passes its recipe to it: `vc-config` records that behavior
  (`passes`) in the compiled behavior and the description, and refuses
  a file whose `run` nodes name two recipe behaviors, at the second.
  The tool is started on a recipe like a system: without one, "needs a
  recipe"; with a table not in that system's slot, or one compiled for
  another behavior, "the recipe is not loaded". The `run` node starts
  the system behavior on the key the tool was started with. Also
  settled here: the slot is held from the tool's start to its end, not
  only while the system behavior runs, so a table loaded between two
  `run` nodes cannot take the tool's place. In the gateway,
  `start_recipe` on the tool checks the recipe against the behavior it
  goes to; the start is logged as the tool's, the steps as the
  system's, and the running recipe is both owners'. A recipe given to a
  tool behavior that passes none is refused as invalid ("`etch` is for
  chamber.process"). Tests: two for the files, four in the cyclic task
  (the values reach the system, the refused starts, the slot held from
  the start, Stop during a step), two in the gateway, and the `no_alloc`
  recipe test's second run is now the tool's. `cargo xtask ci` passes.
- [x] **9.7 The Recipe tab.** The list, the two tables, the step edits,
  drafts, the tokens.
  *Check:* the application tests; the user looks at it on screen.
  *Result (2026-12-02):* the Recipe tab lists the recipes under the
  behavior each is for, one line each, with "invalid" (the reason on
  hover) and "running"; New, Copy, Rename, and Delete, each greyed with
  what it needs. A recipe shows a run-parameter table and a steps table,
  a column per step, the column being run shaded and marked "running".
  A draft is fitted to the shape as it is now: a new row is filled with
  the default and marked, a removed one struck through, and a notice
  says what changed. Cells are typed (no dragging), checked after each
  change by the code a save uses, and marked with the reason; Save is
  greyed with the first problem. Add, Copy, Remove, Move left, and Move
  right act on the chosen step; Ask at run on the chosen cell; Undo and
  Redo. Settled with the user on screen (D105): the recipe folder is a
  setting in Settings → Recipes, Admin's, with `--recipes` first; Edit
  needs Process, as on Behaviors. Tokens `recipe.marked`, `recipe.ask`,
  `recipe.running`, and three sizes, in both themes and the Goal 4
  table. Tests: five for the draft logic, six in the application, both
  themes (the list as Viewer; a recipe from New, its steps copied,
  moved, and removed, saved, and run; a cell out of range, text that is
  not a number, Ask, Undo; the notice; the folder setting; Settings'
  four pages). `cargo xtask ci` passes.
- [x] **9.8 The Behaviors tab and the demo.** The `steps` node, the
  parameter fields, the picker; `chamber.process`, `tool.run_recipe`,
  and the two recipes.
  *Check:* the application tests; the user runs `oxide_etch`.
  *Result (2026-12-02):* the demo chamber has `process`, with a
  parameter of each type in both lists (run: base pressure, settle time,
  RF regulation; step: time, Ar and O2 flows, RF power, plasma on or
  off), and a state `processing`; the tool has `run_recipe` (pump down,
  then `process`) and the states `running_recipe` and `recipe_done`.
  `oxide_etch` and `descum` are in `configs/demo-tool/recipes/` and are
  written into an empty recipe folder at the demo's start. The generator
  takes the regulation it is in with RF off (D103). On the Behaviors
  tab, Start on a behavior that runs on a recipe opens the list of its
  recipes, an invalid one greyed with its problem, and says how many
  cells are asked at run; a value field takes "a number" or a parameter
  of its type, a condition can read a choice, the shape is shown read
  only, and `steps` is in the palette. A run shows its recipe, its step,
  and the step's time, on the Behaviors and Manual tabs (D106); `vc-bench`
  names them in its system row. The user ran `oxide_etch` on screen.
  Raised then, and put on the roadmap: what Stop leaves running, and what
  a step's time counts. Tests: three in the application (the list and a
  run step by step, the tool's list, a field and the shape), the demo's
  recipes, the folder seeding, the panel's text, the generator's mode.
  `cargo xtask ci` passes.
- [x] **9.9 Documents and the add-device skill.**
  *Check:* `cargo xtask ci`.
  *Result (2026-12-02):* `docs/architecture.md`'s recipe section is
  rewritten as built (shape, parameters, binding, files, the start and
  the slot, the tool, the log), with the recipe library, the demo's
  recipes, and both GUIs' parts. AGENTS.md has a safety rule that recipe
  limits are not a safety function and a Recipes section (no device
  names, the table on the load ring, saves only through the gateway, no
  silent defaults, the shape at Admin). The README describes recipes in
  the model and points to the roadmap for status. The add-device skill:
  `value_places` in step 2, `value_range` and `unit` in step 3, and in
  step 7 how a kind's values reach recipes and the new test,
  `every_value_of_every_kind_reaches_a_recipe_with_its_devices_range`,
  which binds a recipe parameter at each value place of every demo
  device and checks the range and the refusal naming the device.
  `cargo xtask ci` passes.
- [x] **9.10 On the target.** The bench's recipe behavior; the
  acceptance criteria; timing.
  *Result (2026-12-03):* the bench has a `recipe` behavior (per step a
  flow on `mfc1`, a time, and `v2` open or closed, repeated until
  stopped; state `running_recipe`) and `configs/bench-recipes/flow_steps.json`
  (`vc_config::BENCH_RECIPES`); the bench test runs it on the real bus
  and passes. At the screen on the real bus, the run, its log, and
  closing, `kill -9` and a cable pull during a step each leave every
  output off. Timing on the isolated core 5 (D82): without a behavior
  201 711 cycles, max latency 142 µs; with `recipe` running overnight
  3 448 711 cycles, 133 µs; 0 overruns in both. Every acceptance
  criterion passed on the simulator demo, the operator checking each.
  The EL3314 stays off the rail (Goal 8.8), so the bus file was the
  bench's without it. Details in `docs/target-setup.md`.

## Acceptance criteria

Recipes:

- On the demo tool, as Process, a new recipe for `chamber.process` is
  made on the Recipe tab, given three steps, one of them by copying, and
  saved. Its file is in the recipes directory and the log has the save.
- A power of 800 W is marked "above 600 W" and Save is disabled. Typed
  into the file by hand instead, the recipe is listed as invalid with
  the step and parameter, and Start refuses it with the same reason.
- As Operator, the recipe can be opened and read; Save says it needs
  Process.
- With `mfc_ar`'s full scale lowered to 80 in the device file, a recipe
  with an argon flow of 100 is invalid after a restart, the message
  names `mfc_ar`, and nothing is clamped.
- With a parameter added to the shape, the existing recipes are invalid
  until opened and saved. Opening one shows a notice naming the new
  parameter, and its row shows the default, marked.

Running:

- Started with `oxide_etch`, `chamber.process` sets 100 sccm argon and
  50 W for 5 s, then 20 sccm oxygen and 300 W for 60 s, both in load
  regulation, then switches RF off and closes the gases. The Behaviors tab
  shows the step; the Recipe tab marks its column.
- The log has the start with the recipe's name, hash, and values, and
  one entry per step.
- Saving a change to `oxide_etch` during the run does not change the
  run. The next start uses the new values and a different hash.
- `tool.run_recipe` started with `descum` pumps down and runs it.
- Start with no recipe is refused with "needs a recipe".
- All off during a step stops the behavior and switches everything off,
  as in Goal 7.

Timing and faults:

- Two 30-minute runs on one day, as in D82: one with the Goal 8 files,
  one with the bench's recipe behavior running its recipe in a loop.
  0 overruns, and a maximum latency with the recipe no worse than
  without.
- Closing the application, `kill -9`, and a cable pull during a step
  leave every output off, as in Goals 2 to 8.

## Settled in step 9.1

| # | Question | Settled as | Decision |
|---|---|---|---|
| 1 | Is a recipe tied to the device file? | No. Rows are named parameters; the tree binds them, and the device's range comes through the binding | D96 |
| 2 | Does a behavior name a recipe file, or a shape? | A shape; the recipe is chosen at the start | D97 |
| 3 | Who owns a recipe? | A system behavior. A simple etch tool is one system; a load lock is a second | D97 |
| 4 | New device kinds here? | None. More kinds come later and must need no recipe code | D102 |
| 5 | One file per recipe, checked when used | Yes, as JSON | D99 |
| 6 | The demo tool as one system, first | Step 9.2 | D102 |
| 7 | Where the shape is written | In the behavior file, with its behavior, saved at Admin; not a file of its own | D97 |
| 8 | The types, and how a choice is used | `float`, `time`, `choice`; a `param` condition picks a branch | D98 |
| 9 | How steps run | A `steps` node, one per behavior | D98 |
| 10 | How a tool behavior uses a recipe | It is started with one and passes it to one system behavior | D97 |
| 11 | "Ask at run" before the Run tab | The cell is in the file and the editor; a start uses its default and logs it | D100 |
| 12 | A recipe after its shape changes | The person is told when it is opened, with what changed. Until it is saved again it is invalid; no silent default | D99 |
| 13 | Shape limits against device limits | The narrower of the two; an empty range refuses the behavior file | D96 |
| 14 | Levels | `recipe.save`, `recipe.delete` at Process; the shape at Admin with the behavior | D101 |
| 15 | The fixed numbers | 32 steps, 32 step and 16 run parameters, 8 options | D98 |
| 16 | A save during a run | Allowed; the run keeps its copy | D99 |
| 17 | What the start logs | Name, hash, and every value | D101 |
| 18 | The RF regulation, which changes only with RF off | A run parameter in the demo; the same mode while off is accepted | D103 |
| 19 | The demo's base pressure | 5e-5 Torr by default, above the simulator's base of about 1e-5 | — |
| 20 | One state for chamber and gases | `gas_starting`, `gas_flowing`, `gas_stopping`; `gas_off` ends in `high_vacuum` or `gas_off` | — |
| 21 | Tests about two systems | A fixture with the old demo tool, `configs/test-two-systems/` | — |

## Risks

| Risk | Mitigation |
|---|---|
| Someone treats recipe limits as a safety function | This document and AGENTS.md say they are not; interlocks and the devices still check every command |
| A step value the tree cannot settle on (a flow of zero never reaches `controlling`) | The shape's `min` keeps it out; the demo does so. A tree that must accept it branches. Revisit if every process tree ends up with the same branch |
| A device file change quietly invalidates recipes | They are checked at startup and listed with the device that caused it; the tab's count shows invalid recipes |
| A shape change invalidates many recipes at once | Each opens with the new row filled and marked, and needs one save. A bulk action can come if it hurts |
| The shape can only be edited in a file | Admin work, done rarely; the Behaviors tab shows it. An editor for it is a later step |
| An "ask" cell runs with its default and nobody notices | The start entry lists every such cell; the picker says how many the recipe has |
| The recipe table costs cycle time | A lookup is an array index; the timing runs compare with and without |
| Recipes and the Run tab are designed apart | Start already carries a recipe, and the ask cells are in the file, so Goal 10 adds a screen and the prompt, not a format |
| Merging the demo tool breaks Goal 7 and 8 tests | Step 9.2 is its own step, with every existing test as its check, before anything about recipes; tests about two systems keep the old tool as a fixture |
