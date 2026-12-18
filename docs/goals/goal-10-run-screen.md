# Goal 10 — Run screen

Status: current; steps 10.1 to 10.9 done. Written 2026-12-05 (D107 to D113)
from the user's description of the Run tab. The design was gone through
with the user the same day; the table under "Settled in step 10.1" says
which decision holds each choice.

## Outcome

The Run tab is a canvas that an Admin lays out and an Operator runs the
tool from.

1. **A canvas of objects** on a dot grid like the Manual tab's. Each
   object has a place and a size in grid cells.
2. **Edit mode**, for Admin. A ribbon across the top adds objects by
   type; a panel on the right holds the settings of the selected object.
   An object is moved by dragging it and resized by dragging an anchor on
   one of its corners; both snap to the grid's pitch. Place and size can
   also be typed in the panel.
3. **Five types of object** in this goal:
   - a **behavior button**, which starts one behavior. Its text is set
     by the Admin and is the behavior's own otherwise;
   - a **recipe button**, which starts one behavior on one fixed recipe;
   - a **recipe selector**, a button with a drop-down list beside it of
     the recipes that behavior can run;
   - a **variable table**, with a row per variable and three columns:
     a name the Admin types, a setpoint, and a readback, the last two
     each picked from a list of the devices' readings in engineering
     units;
   - a **status line**, which says what the tool or one system is doing:
     its state, and its run with the recipe, step, and time.
4. **More types later** cost a ribbon entry, a section of the panel, and
   a drawing. Moving, resizing, snapping, selecting, and saving are the
   same code for every type.
5. **The screen is a file**, saved through the gateway at Admin, checked
   when it is read and when it is saved.
6. **Operator starts runs here.** A start from the Run tab is a command
   of its own in the Goal 5 registry, at Operator, and reaches only what
   the Admin has put on the screen (D61).
7. **Ask at run** (D100). The Admin chooses, for each recipe button and
   recipe selector, where a recipe's asked values are given: in a table
   on the object itself, always in view (an etch time is the common
   case), or in a window that opens at the start.
8. **Stop.** The button of a running behavior becomes Stop.

## Not in this goal

How a running behavior is stopped or aborted, beyond the Stop that
exists: the user wants this looked at in a later goal, and it is in
the roadmap's note on what Stop leaves running (D110). A behavior
that runs when another is stopped, or when an interlock trips (D76, D94;
both stay on the roadmap). What a step's time counts. More
than one run screen, or pages of one. Objects that set a device's value (a setpoint typed by the operator;
the variable table is read only). Raw signals in the variable table:
the Maintenance tab has them.
Device icons on the run canvas: the Manual tab has them. Static drawing
(lines, boxes, labels) on the run canvas. Trends and process data (Goal
11). Selecting or moving several objects at once. Copying a screen
between tools. The run screen on `vc-bench`.

Starting a behavior from the Run tab is sequencing, like every start. It
is not a safety function and is never documented as one (AGENTS.md).

## Design for this goal

### Words

| Word | Meaning |
|---|---|
| Run screen | The file: a grid and a list of objects |
| Object | One thing on the canvas: a type, a place, a size, and its type's settings |
| Cell | One step of the grid. Places and sizes are whole cells |
| Run mode | The tab as the operator uses it. Objects act |
| Edit mode | The tab as the Admin changes it. Objects are selected, never run |
| Reading | A number a device has, in its engineering unit: a gauge's pressure, an MFC's flow and its flow setpoint, a generator's forward power |
| Asked value | A recipe cell marked "ask at run" (D100): given by the person who starts the run |

### The run screen file

One JSON file, `run.json`, beside the behaviors directory (in the
configuration directory, or `/var/lib/vacuumcore/` on the real bus). It
is JSON and not part of `layout.toml` because the program writes it:
the layout file is written by hand and read only (D78 has the same
split for behaviors). Goal 14 makes the layout a screen's too: it
becomes `layout.json`, saved through the gateway beside `run.json`
(D155).

```json
{ "grid": [48, 27],
  "objects": [
    { "type": "button", "at": [2, 2], "size": [8, 3],
      "behavior": "tool.prepare" },
    { "type": "recipe_button", "at": [2, 6], "size": [8, 3],
      "behavior": "tool.run_recipe", "recipe": "descum",
      "text": "Clean" },
    { "type": "recipe_select", "at": [2, 10], "size": [16, 6],
      "behavior": "tool.run_recipe", "asked": "table" },
    { "type": "variables", "at": [24, 2], "size": [20, 5],
      "rows": [
        { "name": "Chamber pressure",
          "readback": "chamber.g_chamber.pressure" },
        { "name": "Ar flow", "setpoint": "chamber.mfc_ar.setpoint",
          "readback": "chamber.mfc_ar.flow" } ] },
    { "type": "status", "at": [24, 8], "size": [20, 1],
      "owner": "chamber" }
  ] }
```

| Key | | Meaning |
|---|---|---|
| `grid` | required | `[columns, rows]`, as in the layout file |
| `type` | required | `button`, `recipe_button`, `recipe_select`, `variables`, `status` |
| `at` | required | The cell of the object's top left corner |
| `size` | required | `[width, height]` in cells, at least the type's minimum |
| `behavior` | the three buttons | `owner.behavior`: `tool.prepare`, `chamber.vent` |
| `recipe` | `recipe_button` only | A recipe's name. It must be for that behavior (or the one a tool behavior passes it to) |
| `text` | the three buttons, optional | The button's text. Absent: the behavior's title, or its name if it has none, so a later retitle is followed |
| `confirm` | the three buttons, optional | `true`: the start asks "Start …?" first |
| `confirm_abort`, `confirm_retry` | the three buttons, optional | `true`: an abort asks "Abort …?", a retry "Retry …?" first (Goal 11, D126) |
| `asked` | the two recipe types, optional | Where asked values are given: `"prompt"`, a window at the start (the default), or `"table"`, a table on the object |
| `list` | `recipe_select` with `"asked": "table"`, optional | The width in cells of the list and button's column, at least 5; the asked values have the rest, at least 8. Absent: half each. Set in the panel or by dragging the divider (step 10.8) |
| `rows` | `variables` only | Each a `name` and an optional `setpoint` and `readback`, at least one of the two. Each is `system.device.reading` |
| `owner` | `status` only | `tool`, or a system's name |

- No sizes in points and no colours: where a thing is drawn is the
  file's, how it looks is the theme's (AGENTS.md).
- Unknown keys are refused, as in every VacuumCore file.
- **The file is refused** for: an object outside the grid; one smaller
  than its type's minimum; two objects that overlap; a `button` on a
  behavior that needs a recipe, or a recipe type on one that takes none.
- A button on the wrong kind of behavior can also come about under a
  saved screen, when a behavior's shape is saved with or without a
  recipe. So on a read it marks the object as below; only a save
  refuses it.
- **An object is marked, and the rest of the screen works,** for what
  can change under it: a behavior that no longer exists, a recipe that
  is gone or invalid, a reading or an owner the tool no longer has. In run mode it
  is drawn greyed with the reason and does nothing. This never stops
  startup, as an invalid recipe does not (D99).
- No file: the tab says the screen is empty and, for Admin, offers Edit.

### The canvas and its grid

- Drawn as the Manual tab's: `viewport.background`, a dot at each cell
  in `viewport.grid`, the grid fitted to the space with a margin. The
  grid code moves out of `manual.rs` to be shared.
- The dots are drawn in edit mode only; run mode has none (settled on
  screen in step 10.5).
- Text does not scale with the canvas; it is the theme's. So a cell has
  a smallest size (one line of body text). Below it the canvas scrolls
  instead of shrinking, and the edit panel says so.
- Minimums, in cells: a button 3 × 2 (3 × 1 until Goal 11, D126, so
  that Retry stacks above Abort); a recipe selector 5 × 4 (was 5 × 2); a
  variable table 9 wide and one row of cells per row of the table, plus
  the heading; a status line 8 × 1. A recipe button with `"asked":
  "table"` is at least 8 wide and two cells taller, for one row of the
  table and its heading; a recipe selector with it is at least 16 × 4.
- Text that does not fit its object is cut with "…" and given in full on
  hover. The panel marks it in edit mode.

### The objects

**Behavior button.** Starts its behavior. Its face shows the text; while
that behavior runs, it reads "Stop" with the text, and the press is
Stop. Where the run is, is the status line's to say. When the start would be refused the button is
greyed with the gateway's reason: the level it needs, "chamber is in
Manual", "tool is running Prepare".

**Recipe button.** The same, on a fixed recipe. The face has the text
and, smaller, the recipe's title. An invalid recipe greys it with the
problem.

**Recipe selector.** A button and a drop-down list of the behavior's
recipes, in one border: the list at the top left and the button under
it filling the rest of the height, both as wide as the selector
(settled on screen in step 10.8). With its asked values on the object,
the list and the button take the left half and the values the right. The list offers the behavior's recipes, as the picker on
the Behaviors tab lists them: invalid ones greyed with the problem. Nothing is chosen at startup and the button
says "choose a recipe" until one is; the choice is kept until the
application closes. While its behavior runs the list is locked on the
recipe that is running.

**Asked values in a table** (`"asked": "table"`, either recipe type).
On a recipe button the table is under the button. On a recipe selector
(settled on screen in steps 10.6 and 10.8) the list and the button
take the left half and the table the right half, with one border round
the three, unless `list` gives the list's column its own width. A
value's field is six characters wide. The object
has a table with a row for each asked cell
of its recipe: the step's name, the parameter's title, the value, and
its range with the unit ("1 to 3600 s").
- A value starts at the cell's default. It is typed, applied on Enter
  and put back on Esc (D105), and checked as the Recipe tab checks it.
  While any value is out of range it is marked with the reason and the
  button is greyed with the first problem.
- The start uses the values in view. A person has seen every one of
  them, which is what D99 asks.
- A typed value is kept for the next run, until the recipe is saved
  again, another recipe is chosen in a selector, or the application
  closes. Then it is the default again.
- While the behavior runs the table is locked and shows what the run
  was started with.
- A selector's table follows the chosen recipe, so its number of rows
  changes. The object does not change size: rows that do not fit are
  reached by scrolling. The table's scroll bar is always drawn, never
  hidden until the pointer is over it, and the object says how many
  values there are ("3 asked values"), so that none is out of view
  unnoticed. With no recipe
  chosen, or none asked, the table says so.
- For a recipe button the rows are known when the screen is edited, and
  the panel marks an object too short to show them all.

**Asked values in a prompt** (`"asked": "prompt"`, the default). The
start opens a window with the same table, a Start, and a Cancel. Start
is greyed with the first problem. A recipe with no asked cells opens no
window.

The same window opens for a start on the Behaviors tab, so every start
of a recipe with asked cells shows its values first.

Either way the log's `asked` entries carry each value and where it came
from: `"from": "operator"` for one that was typed, `"from": "default"`
for one left as it was.

**Variable table.** Read only. Columns Name, Setpoint, Readback; a value
is drawn with its unit, a pressure as the Manual canvas setting says, an
empty place as "—".
- Both lists offer the devices' readings, in engineering units, grouped
  by system and device. Raw signals are not offered.
- The Setpoint list puts first what a device is told (an MFC's flow
  setpoint, a generator's power setpoint); the Readback list what it
  measures (a gauge's pressure, an MFC's flow, forward and reflected
  power). Either list has every reading. A reading is a number: a
  turbo has none (its at-speed is a state, on Manual and in the status
  line).
- Each kind lists its readings as data in `vc-api`, beside its command
  and condition tables, each with a name, a title, a unit, and whether
  it is a setpoint. Nothing in the run screen code names a kind, and a
  new kind follows the add-device skill.

**Status line.** For the tool or one system: its name, its state, and
its run as the Manual tab already draws it (D106): `Run process: Running
75.2 s · oxide_etch · step 2 of 2: Etch (23.4 / 60 s)`, in the run's
colour. A system's line also says Manual or Behavior. It has no action.
On a second row of cells, if it has one, the run goes under the state.

### Starting, stopping, and levels

- **New commands** in the registry: `run.start` and `run.stop`, target a
  behavior, default **Operator**; `run_screen.save`, target the tool,
  default **Admin**. `access.toml` raises them like any other, and sets
  `run.start` per behavior as it sets `behavior.start` (`[behavior."chamber.vent"]`
  scopes), so one button can need more than another.
- `run.start` is `behavior.start` with one more check, made in the
  gateway (D53): the behavior, and for a recipe button the recipe, is on
  the saved run screen. So putting an object on the screen is how an
  Admin opens a behavior to Operator, and nothing else is opened.
  `behavior.start` stays at Service.
- A start from here goes through `start_recipe` like any other: the file
  read again, checked, logged with its values (Goal 9).
- `run.stop` stops the owner of a behavior that is on the screen. It is
  the Stop of Goal 7: what it leaves running is unchanged (D76).
- A system behavior's button needs its system in Behavior, and says so
  when it is in Manual. Switching the mode stays `system.set_behavior`,
  at Service, on the Manual and Behaviors tabs.
- **Asked values** reach the gateway with the start, from the table or
  the prompt alike, and are checked there again against the effective
  range before anything is loaded.
- The command log's start entry names the tab, as it does today.

### Edit mode

As a draft on the Behaviors and Recipe tabs (D85):

- Edit is on the tab's top line, greyed with the level it needs for
  anyone below `run_screen.save`.
- One draft. The tab reads "Run (editing)". The draft is checked after
  each change by the code a save uses. Undo and redo.
- In edit mode nothing on the canvas starts or stops anything. Objects
  still show live values. All off, in the header, works as always.
- A behavior that is running keeps running, and a save is allowed during
  a run: the file is the screen's, and the cyclic task never sees it.
- Save writes the file through the gateway. Discard asks first if
  anything changed.

**On the canvas:**

| Action | Does |
|---|---|
| Click an object | Selects it. One at a time |
| Click the canvas, or Esc | Clears the selection |
| Drag an object | Moves it, by whole cells |
| Drag a corner anchor | Resizes it from that corner; the opposite corner stays |
| Arrow keys | Move the selection one cell |
| Shift + arrow keys | Grow or shrink it one cell, from the bottom right |
| Delete | Removes it |
| Ctrl+D | A copy, placed in the nearest free space |
| Ctrl+Z, Ctrl+Y | Undo, redo |

- While dragging, an outline shows where the object will land, on whole
  cells. Where it may not land (outside the grid, on another object,
  below its minimum) the outline is in the problem colour, and letting
  go there puts the object back. Nothing is nudged to a place the person
  did not choose.
- A drag is one undo step, made when it is let go.
- The selected object has four corner anchors, a token's size, large
  enough for a finger.

### The ribbon: rules

1. **Edit mode only.** In run mode the canvas has the whole tab, and the
   tab's top line has only Edit.
2. **Three groups, in a fixed order, never rearranged:** Add (one entry
   per type), Edit (Undo, Redo, Duplicate, Delete), and at the right end
   Draft (the problem count, Preview, Discard, Save).
3. **Actions only.** The ribbon holds what acts on the canvas or the
   draft. Every setting of an object is in the panel. Nothing is in
   both.
4. **Nothing is hidden.** An entry that cannot be used now is greyed
   with the reason on hover: Delete with nothing selected, Recipe button
   on a tool with no recipe behavior (D61's rule for levels, applied to
   state). The types are Button, Recipe button, Recipe selector,
   Variables, and Status, in that order.
5. **Adding is two clicks.** A click on a type arms it: the entry is
   highlighted and an outline of the type's default size follows the
   pointer on the canvas. A click on the canvas places it. Esc, or a
   second click on the entry, disarms. Dragging the entry onto the
   canvas does the same in one movement.
6. **One object per arming.** After a placement the ribbon disarms and
   the new object is selected, so its settings are in the panel at once.
7. **A new object is usable at once** (D85): it names the first behavior
   that suits its type, a table starts with one row, and a status line
   is the tool's.
8. **Each entry is an icon and a word.** The word is its accessible
   label, which is what the tests find it by.
9. **One row.** With more types than fit, the Add group becomes one
   "Add" menu; the ribbon does not wrap or scroll.
10. **Save says why not.** While the draft has a problem, Save is greyed
    with the first one, and the count beside it lists them all.
11. **Preview** hides the ribbon and the panel and shows the canvas as
    run mode will, without leaving the draft or acting on a click.

### The edit panel: rules

1. **Edit mode only, always there, fixed width.** It does not appear and
   disappear with the selection, so the canvas never changes size during
   an edit.
2. **It shows one thing.** The selected object; or, with nothing
   selected, the screen's own settings (the grid's columns and rows).
3. **The same order for every type:** the type's name; its content (what
   only this type has); Placement (X, Y, width, height, in cells);
   Delete. Placement is the same code for every type, so a new type
   writes only its content.
4. **The panel and the canvas are one draft.** A drag changes the
   numbers as it moves; a typed number moves the object. Either is one
   undo step.
5. **Typed values are deliberate** (D85, D105): applied on Enter, put
   back on Esc or on clicking away. A list or a tick box applies at
   once.
6. **Nothing is clamped.** A number that would put the object outside
   the grid, on another object, or below its minimum is marked with the
   reason and not applied.
7. **Lists offer only what fits.** A behavior button's list has no
   recipe behaviors; a recipe type's list has only those. What exists
   but cannot be used (an invalid recipe) is listed greyed with its
   problem, never left out.
8. **A default is shown as a default.** The text field shows the
   behavior's title in the secondary colour until something is typed,
   and clearing it brings the default back. The file keeps no text the
   Admin did not type.
9. **Problems are at the top.** An object's problem is marked on the
   object and written first in its panel.
10. **Lists of rows** (the variable table's) are edited in the panel:
    Add row, Remove, Move up, Move down, and each row's name and two
    lists, each with "none". Picking a reading for a row with no name
    fills the name in.
11. **A choice that changes the object's size says so.** Turning
    "Asked values" from "In a window" to "On the object" needs room for
    the table: the object grows downward if the cells are free, and
    otherwise the choice is marked with the reason and not applied.
12. **The selection outlives an edit.** Undo and redo keep it while the
    object exists, and drop it when it does not.
13. **Destructive things ask once, where they lose work:** Discard with
    changes, and removing a table with rows. Delete of a button does
    not ask; Undo brings it back.

### Where things live

```
crates/vc-api           + registry ids run.start, run.stop, run_screen.save;
                          each kind's readings
crates/vc-config        + the run screen file: parse, check
crates/vc-gateway       + the run screen library (read, check a draft, save);
                          the check behind run.start; asked values with
                          a start, and "from" in the log
crates/vc-host          + where run.json is
apps/vc-operator        + the Run tab: canvas, objects, edit mode, ribbon,
                          panel, asked values (table and prompt); the
                          grid shared with Manual
crates/vc-theme, themes + tokens: the panel's width, the anchor, the
                          outline, the smallest cell
configs/demo-tool       + run.json
docs, AGENTS.md         + a Run screen section; the add-device skill
```

Nothing is added to the cyclic task. A start from the Run tab is the
start it already has.

### The demo tool's screen

Prepare, Shut down, and the load lock's Pump down (a system behavior)
as behavior buttons; "Clean" as a recipe button on `tool.run_recipe`
with `descum`; a recipe selector on `tool.run_recipe` with its asked
values in a table, and `oxide_etch`'s Etch time asked; a table of
chamber pressure, foreline pressure, Ar flow, O2 flow, and RF power
with their setpoints; a status line each for the tool, the chamber, and
the load lock.

### Tests

- Run screen files: the demo's loads; one test per refusal above; one
  per marked object; unknown keys.
- Gateway: `run.start` on and off the screen, as Operator and as Viewer;
  a recipe button's recipe; a system behavior with its system in
  Manual; `run.stop`; `run_screen.save` and its level; `check` and
  `submit` agree; asked values in and out of range, and their `from`.
- Draft logic, with no screen: move, resize from each corner, the
  minimum, the edge of the grid, overlap, duplicate, undo and redo, the
  selection after each.
- Application (`egui_kittest`, both themes): as Operator a button starts
  its behavior and shows the run, and Edit says it needs Admin; as
  Admin an object of each type is added, moved by drag and by typing,
  resized, saved, and used; a drop on another object goes back; asked
  values in the table and in the prompt, each with a value out of
  range, and the table locked during the run; a selector's table
  following the recipe chosen, with its scroll bar drawn when rows do
  not fit; the status line through a run; a button
  that reads Stop and stops; an object whose behavior was deleted;
  Preview; "Run (editing)".

## Steps

- [x] **10.1 Decisions and this document.** D107 to D113; ROADMAP.md,
  AGENTS.md, the README's list, and `docs/architecture.md` follow.
  *Check:* this document leaves nothing open.
  *Result (2026-12-05):* settled with the user in four rounds: the
  asked-values table, Stop, the readings, overlap, the status line, and
  system behaviors first (rows 1 to 6 below); then how the table keeps
  a value and scrolls (7 to 9); then the level, the file, and one
  screen (10 to 12); then the remaining rows as proposed. The dots in
  run mode are left to be looked at on screen in step 10.5.
- [x] **10.2 The run screen file.** Parse and check in `vc-config`; the
  demo's file.
  *Check:* the file tests.
  *Result (2026-12-05):* `vc-config::run_screen`: `parse_run_screen`
  refuses what is wrong in the file itself; `RunScreen::place_problem`
  is the placement check a draft will share; `check_run_screen` looks
  names up through a `RunContext` the gateway answers in 10.4, and marks.
  `configs/demo-tool/run.json` is `DEMO_RUN_SCREEN`. The readings in the
  tests are listed by hand until 10.3.
- [x] **10.3 Readings.** Each kind's readings in `vc-api`; the list of
  variables a client is given.
  *Check:* a test that every kind's readings are listed and read.
  *Result (2026-12-05):* `vc_api::Reading` (pressure, setpoint, flow,
  forward, reflected), `DeviceKind::readings` (setpoints first),
  `DeviceStatus::reading`, and `IoDescription::variables` / `variable`
  by `system.device.reading`. Every reading is in the device's own unit,
  so a reading carries no unit of its own. Tested in `vc-api` (the
  table) and on the demo in `vc-rt` (every variable listed, found by
  name, and read); the run screen file tests now take their readings
  from it. The add-device skill's line for readings is owed in 10.9.
- [x] **10.4 The gateway.** The library, the three commands, the check
  behind `run.start`.
  *Check:* the gateway tests, with `run.start` raised for one behavior
  in `access.toml`.
  *Result (2026-12-05):* registry `run.start`, `run.stop` (Operator,
  target a behavior) and `run_screen.save` (Admin, the tool);
  `access.toml` sets `run.start` per behavior and `run.stop` per owner.
  `vc-gateway::RunScreenFile` reads `run.json` (a refused file leaves
  the screen empty with its problem; the demo's built-in screen until a
  file exists). `Gateway::{run_start, check_run_start, run_stop,
  check_run_stop}` decide as `behavior.start`/`stop` at the run
  commands' level, then refuse "not on the run screen", and a stop of
  any behavior but the one running "not running". `save_run_screen`,
  `run_screen_problems` (what a save refuses) and `run_screen_marks`
  (the `RunContext` the gateway answers). Asked values: `start_recipe`
  and `run_start` take the values given; `vc_config::with_asked` puts
  them in the asked cells, the recipe check applies the ranges, and a
  bad one is `Denial::AskedInvalid` with the problem as detail;
  `check_asked` is the same check for a table. The log's `asked` says
  `"from": "operator"` for a value given. `vc_host::run_screen_path`
  is `run.json` beside the behaviors directory. 16 tests in
  `vc-gateway/tests/run_screen.rs`.
- [x] **10.5 Run mode.** The canvas and the five objects, from the
  demo's file, with no editing; Stop; the dots in run mode.
  *Check:* the application tests for it; the user runs the demo from the
  Run tab as Operator.
  *Result (2026-12-05):* `apps/vc-operator/src/run.rs` draws the saved
  screen; the grid is shared with Manual in `canvas.rs`; token
  `size.run_cell` (the smallest cell; below it the canvas scrolls).
  Buttons start through `run.start` and, while their behavior runs,
  read "Stop …" and stop through `run.stop`; a greyed button says why,
  including "Tool is running Prepare". The selector lists the
  behavior's recipes, invalid ones greyed, and is locked on the one
  running. The table shows readings with `vc_panel::reading_text`. The
  status line uses the Manual tab's run line (`run_summary`). Settled on
  screen with the user: no dots in run mode, button text centred, the
  table's column names bold and every other row on the new token
  `table.stripe` (D107). The user ran the demo from the Run tab as
  Operator. Eight application tests. Asked values on the object are
  left for 10.6: until then a start runs them with their defaults.
- [x] **10.6 Asked values.** The table on the object, the prompt, and
  the log.
  *Check:* its tests; the user starts `oxide_etch` with an asked time
  both ways.
  *Result (2026-12-05):* `apps/vc-operator/src/asked.rs`: the asked
  values of a recipe (`AskedValues`), their table, and the start window
  (`Prompt`), shared by the Run tab's recipe objects and the Behaviors
  tab, whose start now opens the same window. Values are typed and
  applied on Enter, checked with `Gateway::check_asked`, and only typed
  ones are sent; the log says `"from": "operator"` for them. A table's
  values are kept until the recipe is saved again or another is chosen,
  and are locked during the run on what it was started with. Settled
  on screen with the user: the selector's table beside its list and
  button (minimum 16 × 3), the list and button as wide as the screen's
  buttons, the value field six characters wide (D111). The user started
  `oxide_etch` from the selector's table and in the window (from the
  Behaviors tab; the demo screen has no window object on a recipe with
  asked cells until edit mode). Four application tests.
- [x] **10.7 Edit mode: the canvas.** The draft, select, move, resize,
  snap, undo; tokens.
  *Check:* the draft tests; the user moves and resizes on screen.
  *Result (2026-12-05):* `apps/vc-operator/src/run_draft.rs` (the
  draft, with ids so the selection follows its object through undo;
  every change checked by `RunScreen::place_problem`, nothing clamped)
  and edit mode in `run.rs`: Edit on the top line at
  `run_screen.save`'s level; drag to move by whole cells, four corner
  anchors (token `size.run_anchor`) to resize with the opposite corner
  staying, an outline in the problem colour where a drop may not land
  and the reason when it goes back; the keys of the design. Until the
  ribbon (10.8) the top line has Undo, Redo, the problem count,
  Discard (asks when something would be lost), and Save. An overlap now
  names the other object's type as a person reads it ("recipe button").
  Six draft tests and six application tests; the user moved and
  resized on screen.
- [x] **10.8 Edit mode: the ribbon and the panel.** Adding, the panel
  for each type, Preview, Save and Discard.
  *Check:* the application tests; the user builds a screen from empty.
  *Result (2026-12-06):* the ribbon (`run.rs`), drawn by the app as a
  bar across the tab, over the panel too: Add (armed by a click, or
  dragged onto the canvas; an outline follows the pointer; one object
  per arming, selected), Edit (Undo, Redo, Duplicate, Delete), and Draft
  (problems, Preview, Discard, Save), greyed with the reason; an "Add"
  menu when the row does not fit. Its icons are painted, as egui 0.37
  has no icon font. New objects are usable at once
  (`run_edit.rs`). The panel (`run_panel.rs`, token
  `size.run_panel_width`): the grid with nothing selected; otherwise
  problems first, each type's content, Placement, Delete; typed values
  on Enter, lists at once, settings that need room growing the object
  where the cells are free (`RunDraft::set_kind`, `set_grid`); removing
  a table with rows asks. Preview hides the ribbon and panel. Settled on
  screen with the user: a recipe button switched to asked values on the
  object grows two rows; a selector is one border, its list above its
  button filling the height, laid out from its own size only (it used
  to follow the screen's buttons, so resizing one moved every
  selector); its minimum 5 × 2; its split set with `list`, in the panel
  or by dragging the divider, a resize that squeezes the values refused
  (D111). The user built a screen from empty. Tests: draft, file, and
  seven application tests.
- [x] **10.9 Documents and the add-device skill.**
  *Check:* `cargo xtask ci`.
  *Result (2026-12-06):* `docs/architecture.md`'s run screen section
  as built (the file and where it is, the gateway's checks, asked
  values, readings, and the operator application's modules), its
  workspace list, and the two GUIs; AGENTS.md's run screen rules (where
  `run.json` and the readings live, what a new object type adds, and
  that an object is laid out from its own size only); the README's
  model; the roadmap's status. The add-device skill: the readings in
  step 0's questions, step 2 (`DeviceKind::readings`,
  `DeviceStatus::reading`), step 8 (no run screen code for a kind), and
  step 9 (the two tests that list the kinds).
- [x] **10.10 On the target.** A run screen for the bench tool; the
  acceptance criteria; timing as in D82.
  *Result (2026-12-06):* `configs/bench-run.json` (four behavior
  buttons, a Flow steps recipe button, a selector with its asked values
  on the object, a table of `g1` pressure and `mfc1` setpoint and flow,
  the bench's status line), given with a new `--run-screen <file>`
  option and checked against the bench tool by
  `the_bench_screen_matches_the_bench_tool`. The criteria not covered
  by tests passed at the screen on the demo, and the bench was run from
  its Run tab on the real bus. Timing, 30 minutes each with `stress-ng`
  and `flow_steps` running: Manual tab 138 µs, Run tab 141 µs, 0
  overruns in both. The runs found that the command log loses behavior
  entries while the window is not drawn (an open issue in
  `docs/target-setup.md`). Details in `docs/target-setup.md`.

## Acceptance criteria

- On the demo tool, as Operator, Prepare is started from the Run tab and
  its button shows the run. The same press on the Behaviors tab still
  says it needs Service.
- As Operator, a behavior that is not on the run screen cannot be
  started by any means.
- "Clean" runs `descum`; the log has the recipe, its hash, and its
  values. The selector runs `oxide_etch` after it is chosen, and says
  "choose a recipe" before.
- With `oxide_etch`'s Etch time asked and the selector set to show
  asked values on the object, the time is in the selector's table with
  its range. 4000 s is marked "above 3600 s" and the button is greyed;
  45 s runs the step for 45 s and is in the log as the operator's. The
  table is locked during the run.
- The same recipe from an object set to ask in a window opens the
  window at the start, and Cancel starts nothing.
- A running behavior's button reads Stop, and pressing it stops the
  behavior as Stop on the Behaviors tab does.
- The chamber's status line shows the state, the recipe, the step, and
  the step's time through the run.
- With the load lock in Manual, its Pump down button is greyed and says
  so.
- As Admin, from an empty screen: one object of each of the five types
  is added, a
  button is dragged and lands on whole cells, a corner is dragged and
  the opposite corner stays, a width typed in the panel changes the
  canvas, and after Save and a restart the screen is the same.
- A button dropped on another goes back where it was.
- With `descum` deleted, "Clean" is greyed with the reason and the rest
  of the screen works.
- The table shows the chamber pressure falling during a pump down, and
  the argon setpoint and flow during a step.
- As Viewer everything is visible and each action says what it needs.
- Two 30-minute timing runs as in D82, with and without the Run tab
  showing: 0 overruns, and no worse with it.

## Settled in step 10.1

| # | Question | Settled as | Decision |
|---|---|---|---|
| 1 | How an operator stops a run | The button of a running behavior becomes Stop, for now. How a running behavior is stopped or aborted is for a later goal | D110 |
| 2 | What the table's two lists offer | Device readings in engineering units. Not raw signals | D112 |
| 3 | May objects overlap? | No | D107 |
| 4 | A status line | Yes, a fifth type | D108 |
| 5 | Tool behaviors only, or system behaviors too? | Both | D108 |
| 6 | Where asked values are given | Per object, on the two recipe types: in a table on the object, or in a window at the start | D111 |
| 7 | Which is the default for asked values | The window. The table is chosen per object | D111 |
| 8 | A value typed in an asked table, after the run | Kept for the next run, until the recipe is saved, another is chosen, or the application closes | D111 |
| 9 | A table with more asked values than fit | The object keeps its size and the table scrolls. Its scroll bar is always shown | D111 |
| 10 | What may Operator start? | Only what is on the run screen, through `run.start`; `behavior.start` stays at Service | D109 |
| 11 | Where the screen is kept | `run.json`, saved through the gateway, not `layout.toml` | D107 |
| 12 | One screen, or several pages | One, for now | D107 |
| 13 | Can one object need more than Operator (a Vent button at Service)? | Yes: `access.toml` sets `run.start` per behavior, as it does `behavior.start` (changed at step 10.2) | D109 |
| 14 | The button's default text | The behavior's title, or its name when it has none | D108 |
| 15 | A confirmation before a start | Off, and a tick box per button turns it on | D108 |
| 16 | The selector's choice after a restart | Not kept: nothing is chosen until a person chooses | D108 |
| 17 | The dots in run mode | None: dropped on screen in step 10.5, where the user also asked for button text centred | D107 |
| 18 | The grid's size and the smallest cell | 48 × 27 by default, set in the panel; the canvas scrolls below one line of text per cell | D107 |
| 19 | A behavior to run on Stop, or on a trip | Left on the roadmap, with stop and abort | D110 |
| 20 | How the screen is edited, and the rules for the ribbon and the panel | As this document lists them | D113 |
| 21 | A turbo's speed in the variable table | None: the turbo has no speed in engineering units, only at-speed, a state. Readings are numbers | D112 |
| 22 | Asked values for a start on the Behaviors tab | The same window as the Run tab's, not the defaults | D111 |

## Risks

| Risk | Mitigation |
|---|---|
| Operator can start more than the Admin meant | The check is in the gateway and is the saved file, not what a client draws; a test starts a behavior that is off the screen |
| The screen looks different on another window size | The grid is fitted as on Manual, text is the theme's, and a smallest cell makes the canvas scroll rather than cut text; Preview shows it |
| Stop from the Run tab leaves RF and gases on (D76) | Unchanged and said on the roadmap; All off is in the header. To be settled before a real process is run from here |
| An operator starts the wrong recipe from the selector | The button names the recipe it will start; `confirm` per button |
| An asked value left from the last run is run again without a look | Accepted by the user: it is in view on the object beside the button, and the log says what ran |
| An asked value is scrolled out of view in a table | The scroll bar is always shown and the object says how many there are; the panel marks a recipe button too short for its rows |
| A deleted behavior or recipe breaks the screen | The object is marked and the rest works; the Behaviors and Recipe tabs can later say what the run screen uses |
| Admin edits the screen while the tool needs an operator | One station, one screen: edit mode has All off and shows live values; Preview and Discard are one click |
| The editor grows into a drawing program | Five types, one selection, no free drawing; new types only add content to the panel |
| Readings add code per device kind | They are a table per kind in `vc-api`, as commands and conditions are, with a test that every kind is covered |
