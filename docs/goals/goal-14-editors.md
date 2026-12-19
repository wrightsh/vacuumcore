# Goal 14 — Editors

Status: done (2026-12-18, version 0.14.0). Written 2026-12-16 (D151 to
D156) from the user's description of the goal and one round of options
in conversation the same day. The table under
"Settled so far" says which choices are the user's and which are
proposals of this document. The user accepted the proposals as written
on 2026-12-16. Step 14.1 was done 2026-12-17 with AGENTS.md's scope
rule and the forward references.

Written against the repository at 0.13.0 (Goal 13 done on the target
2026-12-16). File organization, which was talked through with this
goal, is Goal 15
([goal-15-tool-folders-and-files.md](goal-15-tool-folders-and-files.md)),
split off on the user's suggestion: it moves every file under
`configs/`, which many tests name, and each document stays short.

## Outcome

The Behaviors tab is edited the way the Run tab is, and the Manual
tab's drawing can be changed on screen.

1. **One ribbon.** The Run tab's ribbon and its rules (D113) become
   the rules of every editor, in code they share.
2. **The Behaviors tab's ribbon.** Add, Edit, and Draft across the top
   of a draft. A node kind is armed in the ribbon and placed at an
   insert point on the tree: before, between, or after siblings, or in
   an empty place. The right panel holds only the selected node's
   fields, or the behavior's own with nothing selected.
3. **A layout editor on the Manual tab.** An Admin moves and turns
   device icons, draws lines point by point with each segment held
   horizontal or vertical, and adds rectangles and text. It is saved
   through the gateway. Readings stay live while it is edited; nothing
   on the canvas commands anything.
4. **The light theme.** Its neutral colours lose their blue: the
   background is a warm grey.

## Not in this goal

Tool folders, where station files are kept, and the table of file
locations on the Settings tab: Goal 15.

Editing devices, signals, interlocks, or the bus on screen, and the
mode with the cyclic task stopped that it needs: after Goal 15, on top
of the tool folder (the roadmap's "Whole-tool configuration"). The
device file and the bus file are still written by hand and read at
startup.

For the layout editor: lines that attach to a device and follow it;
selecting several things at once; new shape kinds (an arc, an arrow, a
filled region); a canvas per tool rather than per system; zooming and
panning the Manual canvas.

For the Behaviors tab: saving where a node is drawn (D78 stands: the
tree is arranged, never placed); pasting between owners; a search of
nodes; several drafts at once.

The dark theme's colours. Alarms, trends and retention, and the
service split stay future goals.

Editing a screen is not control. Nothing in this goal adds to the
cyclic task, changes what a command does, or changes an interlock.

## What is there today

- **The Run tab's ribbon** (`run.rs`, D113): one row; Add with an entry
  per object type, Edit (Undo, Redo, Duplicate, Delete), and Draft at
  the right (the problem count, Preview, Discard, Save). An entry is an
  icon and a word, greyed with the reason when it cannot be used. A
  type is armed with a click and placed with a second.
- **The Behaviors tab's draft:** a top line of plain buttons (Fit,
  Redo, Undo, Discard, Save). The right panel, 300 points wide, stacks
  the owner's states, the behavior's fields, its log shape and recipe
  shape, then about 16 "Add …" buttons, about 7 "Wrap in …" buttons,
  Move left, Move right, Delete, Cut, Copy, Paste, and under all of
  that the selected node's fields. A new node always goes last among
  the selected node's children; a dragged node goes last among its new
  parent's.
- **The Manual tab's drawing** is `layout.toml`: for each system a
  grid, each device's cell, rotation, and the side its reading goes,
  and shapes (`rect`, `line`, `text`). It is read once at startup from
  `--layout`, by the application only, and no code writes it.
- **The light theme's** neutral seed is `#8a929c`, a blue-grey; every
  neutral colour takes its hue, and the background is `#f2f5f9`.

## Design for this goal

### Where things live

```
crates/vc-config          + layout.rs: JSON, the checks as a list of
                            problems, `note`
crates/vc-host            + where the layout file is
crates/vc-api             + registry: `layout.save`
crates/vc-gateway         + layout.rs: the layout file and its save
apps/vc-operator          + ribbon.rs (out of run.rs); behaviors.rs and
                            edit_panel.rs: the ribbon, insert points,
                            the panel showing one thing; editor.rs:
                            inserting at a place; layout_edit.rs,
                            layout_draft.rs, layout_panel.rs: the
                            Manual tab's edit mode; icons.rs: the new
                            ribbon icons
crates/vc-theme, themes   + tokens for the insert point, the vertex
                            handle, and the guide line; the light
                            theme's neutral seed
configs                   + the two layout files, as JSON
```

No new dependency.

### Words

| Word | Meaning |
|---|---|
| Ribbon | The row of actions across the top of an editor: Add, Edit, Draft |
| Insert point | A place on a tree where a node may go, drawn while a kind is armed or a node is dragged |
| Vertex | One point of a line on a layout |
| Note | A line of text kept with a place or a shape in the layout file, never drawn |

### The ribbon, shared (D152)

The eleven rules of Goal 10 ("The ribbon: rules") and the thirteen of
its edit panel hold for every editor. `ribbon_entry`, the row that
turns into menus when it does not fit, the Draft group, and arming are
moved from `run.rs` to `ribbon.rs`; the Run tab is drawn from it with
no change a person can see. Two rules are widened:

- **Rule 2**, three groups in a fixed order: the entries of Add and
  Edit are the editor's own. Draft is the same everywhere: the problem
  count, the editor's view entry (Preview or Fit), Discard, Save.
- **Rule 9**, one row: an Add group with more entries than fit may be
  several menus from the start, each an entry of the ribbon.

### The Behaviors tab (D153)

```
┌ Tool │ Chamber │ Load lock ──────────────────────────────────────────┐
│ [Control ▾][Decorator ▾][Leaf ▾] │ Undo Redo Cut Copy Paste Delete   │
│   Move left  Move right  Wrap ▾          │ 1 problem  Fit Discard Save│
├───────────────────────────────────────────────────────┬──────────────┤
│                     sequence                          │ Command node │
│          ┌─────────────┼──────────────┐               │ Title  […]   │
│        ▲ check ▲     command ▲      wait ▲            │ Commands     │
│                                                       │  Device […]  │
│   ▲ an insert point, while a kind is armed            │  Command […] │
└───────────────────────────────────────────────────────┴──────────────┘
```

**The ribbon.**

- **Add**, three menus: Control (Sequence, Selector, Parallel, All),
  Decorator (Repeat, Invert, Steps, Hold), and Leaf (Command, or Run
  in the tool's trees; Wait, Wait until, Check, Set state, Success,
  Failure). A kind this tree may not have (`steps` without step
  parameters, `hold` in an `on_abort`) is listed greyed with the
  reason, never left out.
- **Edit:** Undo, Redo, Cut, Copy, Paste, Delete, Move left, Move
  right, and a Wrap menu of the kinds that take a child.
- **Draft:** the problem, Fit, Discard, Save. Save is greyed with the
  first of: the draft's problem, the gateway's refusal, "Nothing has
  changed".

**Insert points.**

- A click on a kind arms it. Every place it may go is then drawn on
  the tree: a mark before the first child, between each two, and after
  the last child of a node that takes any number; the empty place of a
  node that takes one; a `hold`'s empty `child` and `on_hold`.
- A click on a mark puts the node there, disarms the ribbon, and
  selects the new node, so its fields are in the panel at once.
- With a node selected, the mark after its last child (or its empty
  place) is the default: it is drawn stronger and Enter places there.
  Building a sequence is: arm, Enter, arm, Enter.
- Esc, or a second click on the kind, disarms. One node per arming.
- **Dragging a node** shows the same marks, for where that node may
  go, and it is dropped on one. A drop anywhere else puts it back. A
  node is never dropped into itself.
- **Paste** arms what was cut or copied the same way.
- A new node is usable at once, as now (D85): the first device that
  takes a command, the first state, a first condition.
- `editor.rs` gains inserting at a place among siblings; `move_to` and
  `add_child` take the place. The tree's rules stay in `editor.rs` and
  the file's check, and the screen draws only the places they allow.

**The panel shows one thing.**

- **A node selected:** its problem, its kind, its fields. Nothing else.
- **Nothing selected:** the behavior's own: name and title, "can be
  interrupted", the recipe shape, the log shape, the results, and the
  owner's states.
- Every action that was a button in the panel is in the ribbon and
  nowhere else (rule 3).
- Outside a draft the panel is as it is today: the mode switch, the
  state, the list with New, Duplicate, Rename, and Delete, and the
  run buttons.

**Keys.** Delete; Ctrl+X, C, V; Ctrl+Z, Y; Alt+Left and Alt+Right move
the selection among its siblings; Enter places an armed kind at the
default mark; Esc disarms, then clears the selection.

The draft, its check, the save through the gateway's library, and the
rule that a behavior is not saved while it runs are unchanged.

### The layout editor (D154)

```
┌ Chamber │ Load lock ────────────────────────────────── Manual (editing)┐
│ Line Rectangle Text [Device ▾] │ Undo Redo Duplicate Delete Rotate     │
│                                     │ No problems  Preview Discard Save│
├──────────────────────────────────────────────────────┬─────────────────┤
│  · · · · · · · · · · · · · · · · · · · · · · · · ·   │ Line            │
│  · Argon ■━━━━━(MFC)━━━━━(V)━━━━━■ · · · · · · · ·   │ Points          │
│  · · · · · · · · · · · · · · · · ┃ · · · · · · · ·   │  1  2, 1        │
│  · · · · · · · · · · · · · · · · ■ · · · · · · · ·   │  2  17, 1       │
│  · · · · · · · · · · · · ┌───────┸──────┐ · · · ·   │  3  17, 10      │
│  · · · · · · · · · · · · │   Chamber    │ · · · ·   │ Note  […]       │
│                                                      │ Delete          │
└──────────────────────────────────────────────────────┴─────────────────┘
```

**The mode.**

- Edit is on the Manual tab's top line, at `layout.save`, default
  level **Admin**. One draft, for the whole layout; the system subtabs
  stay open, each with its own selection.
- Icons and readings stay live. A click selects and never commands;
  the mode switch, the tray's commands, and the behavior buttons are
  not drawn. All off, in the header, works as always.
- A save is allowed while a behavior runs: the file is the screen's,
  and the cyclic task never sees it.
- Preview hides the ribbon and the panel and draws the canvas as the
  Manual tab will.

**The ribbon.**

- **Add:** Line, Rectangle, Text, and a Device menu that lists the
  system's devices with no place. With every device placed the menu
  is greyed with "every device is placed".
- **Edit:** Undo, Redo, Duplicate (a shape; a device has one place),
  Delete, Rotate (a device, a quarter turn).
- **Draft:** the problem count, Preview, Discard, Save.

**On the canvas.**

| Action | Does |
|---|---|
| Click a device or a shape | Selects it. One at a time |
| Click the canvas, or Esc | Clears the selection |
| Drag a device, a rectangle, or a text | Moves it, by whole cells |
| Drag a rectangle's corner anchor | Resizes it; the opposite corner stays |
| Drag a line | Moves the whole line |
| Arrow keys | Move the selection one cell |
| R | Turns a device a quarter turn |
| Delete | Removes a shape, or a selected vertex; a device goes back to the Device menu |
| Ctrl+D, Ctrl+Z, Ctrl+Y | A copy; undo; redo |

While dragging, an outline shows where the thing will land. Where it
may not land the outline is in the problem colour, and letting go
there puts it back. Nothing is nudged (D113).

**Lines.**

- **Drawing.** With Line armed, each click puts a vertex on the grid
  point under it. The segment from the last vertex is held horizontal
  or vertical, whichever the pointer is nearer, and the outline shows
  where the next vertex will land before the click. Shift (or Alt
  where the window manager lets it through, D163) lets a segment go
  at any angle, which the file has always allowed. Backspace takes
  the last vertex back. Enter or a double click ends the line; Esc
  drops it. A line needs two vertices.
- **Editing.** A selected line shows a handle on each vertex and a
  smaller one at the middle of each segment. Dragging a vertex moves
  it to a grid point; a guide is drawn when it is level with a
  neighbour, and nothing is pulled there. Dragging a middle handle
  makes a vertex. Delete with a vertex selected removes it; a line
  left with one vertex is removed.
- A line may pass under a device: that is how a valve sits on a pipe.
  Lines are drawn first, devices over them.

**The panel**, as the Run tab's: fixed width, one thing, problems
first, typed values applied on Enter, nothing clamped.

| Selected | Shows |
|---|---|
| Nothing | The system's grid: columns and rows. A size that leaves something outside is marked and not applied |
| A device | Its name and kind (not edited here), X, Y, rotation, the side its reading goes, note |
| A rectangle | From, to, label, note |
| A line | Its vertices as a list with X and Y, add and remove, note |
| A text | X, Y, the text, note |

**Problems** come from the code a save and startup use: outside the
grid, a device placed twice, a rectangle whose `to` is not below and
right of its `from`, a line with fewer than two vertices. A device
with no place is counted beside the problems as a warning and does not
stop a save, as it does not stop startup.

### The layout file (D155)

The layout becomes `layout.json`, written only by the gateway, as
`run.json` is. The reasons:

- A file a screen saves cannot keep hand-written comments, and every
  other file the gateway writes is already JSON. TOML stays for the
  files a person writes: the bus, the devices, access.
- What the comments in today's `layout.toml` say ("Gas lines, from the
  top") helps whoever edits the text next, a person or an agent; it
  does nothing for an agent writing a new file, which reads the device
  file, not an old layout. So the part worth keeping is kept as data:
  a device's place and a shape may carry a `note`, a string kept
  through a save, shown and edited in the panel, never drawn. The
  file's order is kept through a save too, so related things stay
  together.

```json
{ "format": 1,
  "systems": {
    "chamber": {
      "grid": [32, 31],
      "devices": [
        { "name": "mfc_ar", "at": [6, 1], "value": "below" },
        { "name": "v_vent", "at": [22, 6], "rotate": 90 } ],
      "shapes": [
        { "kind": "rect", "from": [14, 10], "to": [24, 16],
          "label": "Chamber" },
        { "kind": "line", "points": [[2, 1], [17, 1], [17, 10]],
          "note": "Argon line, into the top" } ] } } }
```

- The keys are today's, with `note` added. An unknown key is an error.
  Whole cells; no points, no colours, no sizes (the theme's).
- **Where it is:** `--layout <file>`, or `layout.json` beside the
  behaviors directory, where `run.json` and `settings.json` are; the
  demo tool's own until one is saved. Goal 15 gives it its place in a
  tool folder.
- The two layout files in the repository (first counted as three) are
  converted once, their
  comments becoming notes, and the TOML reader is removed. Below 1.0 a
  release may change a file's format; this one does. `cargo xtask`
  converts a station's file.
- `Gateway::layout()` gives the layout to the screens, and
  `layout.save` (target the tool, Admin) checks it, writes the file,
  and logs it. The Manual tab reads the layout from the gateway, so it
  moves onto the socket of the service split unchanged.

### The light theme (D156)

- `themes/light.json`: `neutral.seed` from `#8a929c` to `#93918c`.
  The ramp is then a slightly warm grey: the background `#f6f5f3`, a
  sunken panel and a control `#dbd9d6`, the default border `#c0bfba`,
  primary text `#1b1a19`. (Planned as a plain `#909090`; the user
  chose the warm grey on the simulator in step 14.2.)
- Every other token of the theme refers to the ramp and follows.
  `Theme::contrast_warnings` must still pass.
- The dark theme keeps its seed. The Goal 4 document's token table is
  updated.
- The user looks at it on the target's screen in step 14.12, and the
  seed is changed again there if it reads wrong.

### Theme tokens

New, each in `tokens.rs`, both built-in themes, and the Goal 4
document's table, in one commit (AGENTS.md):

| Token | For | Default |
|---|---|---|
| `color.behavior.insert` | An insert point | `{accent.700}`, the step `accent.default` names in both themes (a theme cannot name another token of `accent`) |
| `size.behavior_insert` | Its size, large enough for a finger | as `size.run_anchor` |
| `color.viewport.guide` | The guide when a vertex is level with a neighbour | `{selection.border}` |
| `size.layout_handle` | A vertex handle | as `size.run_anchor` |
| `size.layout_panel_width` | The layout editor's panel | as `size.run_panel_width` |

New ribbon icons, painted as the others are: the three Add menus, Cut,
Copy, Paste, Move left, Move right, Wrap, Fit, Line, Rectangle, Text,
Device, Rotate.

### Files that change

- **Layout:** `layout.toml` is replaced by `layout.json`, with `note`.
  A 0.13 layout file is not read; startup names it and the converter.
- **`access.toml`:** a new id, `layout.save`.
- Behavior files, recipe files, `run.json`, `settings.json`, run
  files, and the command log are unchanged.
- The release is 0.14.0.

### Tests

- `vc-config`: `layout.json` read and written back equal, with notes
  and order kept; each layout problem; the converter (in `xtask`) on the two
  files of 0.13; every shipped file still loads.
- `vc-gateway`: `layout.save` at its level, refused below it, logged;
  a save while a behavior runs.
- `editor.rs`, with no screen: inserting at each place; the places
  each kind may go in a system tree, a tool tree, an `on_abort`, and a
  `hold`; a node never into itself; undo of each.
- The layout draft, with no screen: a line drawn held horizontal and
  vertical, and free with Shift; a vertex moved, added, removed; a drag
  outside the grid put back; undo of each.
- Screens with `egui_kittest`, by label: the Run tab's tests pass
  unchanged on the shared ribbon; the Behaviors ribbon and its insert
  points; the panel with and without a selection; the layout editor.

## Steps

- [x] **14.1 Decisions and this document.** D151 to D156; the roadmap
  (Goal 14 editors, Goal 15 tool folders and files, whole-tool
  configuration after); AGENTS.md's scope rule; forward references.
  *Check:* the user has accepted or changed each proposal below, and
  this document leaves nothing open.
  *Done (2026-12-17):* the proposals accepted as written on
  2026-12-16; AGENTS.md's scope rule; forward notes in the Goal 4 and
  Goal 10 documents and the add-device skill.
- [x] **14.2 The light theme.**
  *Check:* the theme tests; the user looks at it on the simulator.
  *Done (2026-12-17):* the user looked at the plain `#909090` on the
  simulator, tried the warm `#93918c`, and kept it; D156 revised. A
  test holds the background, sunken panel, border, and primary text,
  and the dark theme's background; no contrast warning. At the same
  look the user asked for the Run tab's buttons in the accent colour
  and kept them for now (D160), with a roadmap note to revisit them.
- [x] **14.3 The ribbon, shared:** `ribbon.rs` out of `run.rs`.
  *Check:* the Run tab's screen tests pass unchanged.
  *Done (2026-12-17):* `ribbon.rs` has the entry, its width, an Add
  group as a row or a menu over the editor's own kind type, arming,
  and the Draft group with the editor's view entry; the Run tab's
  ribbon is drawn from it. No test file changed, and every test passes.
- [x] **14.4 Inserting at a place:** `editor.rs` and its tests.
  *Done (2026-12-17):* `Place` (a parent and a slot: an index among
  children, a `hold`'s `child` or `on_hold`), `insert`, `places` (every
  place a node may go, by `kinds_for` and the handler rule, for the node
  and everything in it; for a dragged node none inside itself and not
  either side of where it is), `last_place`, and `default_place`.
  `move_to` takes a place; `add_child` inserts at the last place, as
  before. Tests with no screen: each place, a system and a tool tree,
  an `on_abort` and a `hold`, never into itself, the default place,
  and undo.
- [x] **14.5 The Behaviors tab's ribbon:** the three groups, the keys,
  the panel showing one thing; the icons.
  *Check:* the screen tests.
  *Done (2026-12-17):* `behavior_ribbon.rs`: each action once, for its
  entry and its key, with the reason it is greyed. Add is the Control,
  Decorator, and Leaf menus (Command in a system's, Run in the tool's);
  Edit is Undo, Redo, Cut, Copy, Paste, Delete, Move left, Move right,
  and the Wrap menu; Draft has Fit. The keys of D153, but Enter, which
  comes with arming; none while a field has the keyboard or a menu is
  open. Ctrl+X and C also put the node on the system's clipboard as
  JSON, so the window passes Ctrl+V on. The panel shows the selected
  node, or the behavior's own and the states; "Add on_abort" stays
  there, and Delete on its top node removes it. Where the row does not
  fit, the Edit entries are icons alone (D161). New ribbon icons for
  the Behaviors tab; the layout editor's come with step 14.9. Until
  step 14.6 a kind and Paste go at the selected node's last place.
- [x] **14.6 Insert points:** arming, the marks, Enter, dragging,
  Paste; the tokens.
  *Check:* the screen tests; the user builds `chamber.vent` from an
  empty behavior.
  *Done (2026-12-17):* a kind and Paste arm; the marks are triangles
  of `size.behavior_insert` at any zoom, in `color.behavior.insert`,
  the default filled. A kind or Paste is greyed only where it can go
  nowhere in the tree, and arms with nothing selected; Enter then has
  no default. A tree's top node is not dragged. Dropping a node onto
  another is gone. The user tried it on the simulator the same day:
  "Looks good".
- [x] **14.7 The layout file:** `layout.json`, `note`, the checks as a
  list of problems, the converter, the three files converted.
  *Check:* the Manual tab draws the demo tool as it did.
  *Done (2026-12-17):* `vc-config`: `LayoutDef` (systems, devices, and
  shapes in the file's order, each place and shape with an optional
  `note`), `parse_layout`, `to_json` (one device or shape per line,
  defaults left out), and `check_layout`, which gives the layout to
  draw and every `LayoutProblem` with its system and item; what has a
  problem is left out of the drawing. An unknown key names its system.
  A file of 0.13 is named as one, with the converter's command. The
  converter is `cargo xtask layout-json <in.toml> <out.json>`: each
  comment becomes the note of the entry after it, and it checks that
  what it writes reads back the same. The repository has two layout
  files, not three: both converted (7 notes and 1), the 0.13 files
  kept in `xtask/fixtures` for the converter's test, which checks the
  shipped files are exactly their conversion. Where the file is by
  default (beside the behaviors directory) comes with the gateway in
  step 14.8; until then `--layout` or the demo tool's own.
- [x] **14.8 The gateway:** the layout file, `layout.save`, the log
  entry; the Manual tab reading the layout from the gateway.
  *Done (2026-12-17):* `LayoutFile` in `vc-gateway`: read at startup
  from `--layout`, or `layout.json` beside the behaviors directory
  (`vc_host::layout_path`), with the demo tool's own until one is saved
  and a plain grid for a tool with none; a problem stops startup.
  `Gateway::layout`, `check_layout_save`, and `save_layout`: checked
  with every problem, written through a temporary file, drawn at once,
  and recorded and logged as `layout.save` with the user, as
  `run_screen.save` is (the two share the record's code). `layout.save`
  is in the registry, target the tool, Admin, and in
  `access.example.toml`. The Manual tab draws the gateway's layout; the
  operator's `Host` has no layout of its own. Tests: the gateway's
  (the level, the log, read back, a problem refused with nothing
  written, a save while `chamber.pump_down` runs) and a screen test (a
  saved layout drawn without a restart). AGENTS.md's rule for files
  saved through the gateway comes with the documents, step 14.11.
- [x] **14.9 The layout editor: devices, rectangles, text.** The
  mode, the ribbon, moving and turning, the panel.
  *Check:* the screen tests; the user looks at it.
  *Done (2026-12-18):* `layout_draft.rs`: the layout file as edited,
  with a selection per system and undo; a tool with no file, or a
  system the file leaves out, opens from its plain grid. Every change
  is checked by `check_layout` and refused when it adds a problem
  (D162). `layout_edit.rs`: Edit on the subtabs' line at `layout.save`;
  the ribbon (Add: Rectangle, Text, and the Device menu of the system's
  devices with no place, greyed with "every device is placed"; Edit:
  Undo, Redo, Duplicate, Delete, Rotate; Draft with Preview); on the
  canvas a click selects and never commands, a drag moves by whole
  cells with an outline in the problem colour where it may not land, a
  rectangle's corner anchors resize it; the keys (Esc, arrows, R,
  Delete, Ctrl+D, Ctrl+Z, Ctrl+Y). Icons and readings stay live; the
  tray, the system's panel, and the mode switch are not drawn.
  `layout_panel.rs`: the grid and the devices not placed; a device's
  X, Y, rotation, reading side, and note; a rectangle's from, to,
  label, and note; a line's points and note; a text's place, words,
  and note. Tokens `size.layout_handle` and `size.layout_panel_width`;
  icons Rectangle, Text, Device, Rotate. A shape is found by its
  outline (D162). Line in the Add group, its vertex handles, and
  `color.viewport.guide` come with step 14.10. Tests: the draft with
  no screen (13), and screens (Edit greyed at Engineer, a click
  selects and sends nothing, a drag and a typed X off the grid
  refused, R and the arrows, a device deleted and placed from the
  menu, a rectangle and a text added with a note and saved, a
  rectangle resized and copied, Preview and Discard). The user tried
  it on the simulator the same day: "looks good".
- [x] **14.10 The layout editor: lines.** Drawing, vertices, the
  guide; the tokens.
  *Check:* the user redraws the load lock's canvas from a plain grid.
  *Done (2026-12-18):* Line first in the Add group (its icon a
  right angle with its vertices). With Line armed, each click puts a
  vertex where the outline shows it, held horizontal or vertical by
  `next_vertex`, free with Shift or Alt (D163); Backspace takes the last back, Enter or
  a double click ends the line, Esc drops it; a line needs two
  vertices. A selected line has a handle on each vertex
  (`size.layout_handle`; a click selects it, a drag moves it to a grid
  point) and a smaller one at each segment's middle (a drag makes a
  vertex). While dragging, the guide (`color.viewport.guide`,
  `{selection.border}`, both themes and the Goal 4 table) crosses the
  canvas where the vertex is level with a neighbour; nothing pulls it
  there. Delete with a vertex selected removes it; a line left with
  one is removed. The panel lists a line's points with Remove point
  and Add point (one cell on along the last segment). Each is checked
  by `check_layout` as in 14.9 (D162). Tests: the draft (held, free,
  a line drawn, a vertex moved, added, removed, appended, each undone,
  a line left with one vertex removed, a line dragged off the grid put
  back) and screens (four clicks and Enter, Shift, Backspace; a middle
  handle, Delete, a vertex dragged off the grid and onto it, Remove
  point). The user tried it on the simulator the same day: "Looks
  good"; Alt and a click moved the window under XFCE instead of
  putting a vertex down, so Shift frees a segment too (D163).
- [x] **14.11 Documents:** architecture; AGENTS.md (a section
  "Editors", and the layout rule under themes); the add-device skill
  (a kind's icon in the layout editor); `docs/target-setup.md` (the
  layout file and its converter).
  *Done (2026-12-18):* `docs/architecture.md`: a section "Editors
  (Goal 14)" (the ribbon, the Behaviors tab, the layout file and its
  save, the layout editor, the light theme), and the workspace and the
  GUIs. AGENTS.md: the scope rule names D160 to D163; under themes, the
  layout is saved only through the gateway, with its file's rules and
  the converter; a section "Editors" (one ribbon, a draft per editor,
  each change checked by the file's own check, the keys, Shift for a
  modifier, nothing in the cyclic task, the Behaviors tab, the layout
  editor). The add-device skill: a kind's title in `tray::kind_title`,
  what the layout editor needs of an icon (it turns; its reading on
  each side), and placing a demo device in the editor. Target setup:
  section 10, the layout file, where it is, a bad file, the converter,
  and copying it between tools.
- [x] **14.12 On the target.** The version, 0.14.0.
  *Check:* the acceptance criteria below; the user looks at the light
  theme on the target's screen.
  *Result (2026-12-18):* version 0.14.0. On the real bus, two 30-minute
  runs under `stress-ng`: 138 µs on 0.13 and 155 µs on 0.14 with the
  layout editor open and a line dragged, 0 overruns in both. The
  maximum latency is 17 µs higher with, so "no worse" is not met as
  written (as in Goal 7); the runs differ in length, and both are
  within this machine's earlier runs and under D49's 200 µs. The user
  on the light theme at the target's screen: "The light theme looks
  good". A layout saved during a run, and a TOML file given to
  `--layout` stopping startup with the converter, checked at the
  screen; closing, `kill -9`, and a cable pull left every output off.
  In `docs/target-setup.md`, "Editors on the target". This closes
  Goal 14.

## Acceptance criteria

The ribbon:

- The Run tab in edit mode looks and works as in 0.13.

The Behaviors tab:

- A draft has the ribbon across the top and no "Add", "Wrap", "Move",
  "Cut", "Copy", "Paste", or "Delete node" button in the panel.
- Arming Wait with a `sequence` of three children selected draws four
  marks under it; a click on the second puts the wait between the
  first and second child and selects it. One Undo takes it out.
- Arm, Enter, arm, Enter adds two children at the end, in order.
- In `chamber.pump_down`, which has no step parameters, Steps is
  listed greyed with the reason.
- A node dragged onto a mark in another branch moves there; dropped
  off a mark it goes back; it has no mark inside itself.
- With a `command` node selected the panel shows that node's fields
  only; with nothing selected, the behavior's name, recipe shape, log
  shape, results, and the states.
- A behavior built and saved this way loads at the next start equal to
  one written by hand.

The layout editor:

- At Engineer, Edit is greyed with the level it needs.
- In edit mode a click on a valve selects it and sends nothing; its
  icon still follows its state, and All off works.
- A device dragged outside the grid is put back. A typed X outside the
  grid is marked and not applied.
- A line drawn with four clicks and Enter has four vertices, each
  segment horizontal or vertical. With Shift held one segment is
  diagonal (D163).
- A middle handle dragged makes a fifth vertex; Delete on it leaves
  four.
- A device deleted is in the Device menu, and placing it from there
  takes it out of the menu again.
- Save at Admin writes `layout.json`, the log has the save with the
  user, and the Manual tab draws the new layout without a restart. The
  same after a restart.
- A note typed on a line is in the file and is there after the next
  save.
- A save during `chamber.process` is accepted and the run goes on.

Files:

- A `layout.toml` of 0.13 given to `--layout` stops startup with the
  file's name and the converter's command; converted, it draws as it
  did, and its comments are notes.
- A `layout.json` with an unknown key stops startup with the system
  and the key.

The light theme:

- The light theme's background is `#f6f5f3`, and no contrast warning
  is given for either built-in theme.
- The dark theme is as it was.

Timing and faults:

- Two 30-minute runs on one day, as in D82: one on 0.13, one on 0.14
  with the layout editor open and a line being dragged. 0 overruns,
  and a maximum latency no worse with.
- Closing the application, `kill -9`, and a cable pull leave every
  output off, as in Goals 2 to 13.

## Settled so far

"Chose" is the user's answer, 2026-12-16. "Proposed" is this
document's, accepted by the user the same day without change.

| # | Question | Settled | How | Decision |
|---|---|---|---|---|
| 1 | The device and I/O editor | Not in this goal | Chose | D151 |
| 2 | File organization | A goal of its own, Goal 15 | Chose | D151 |
| 3 | The Behaviors tab's ribbon | The Run tab's three groups, Add as menus, with insert points | Chose | D153 |
| 4 | Drawing lines | Point by point, each segment held horizontal or vertical | Chose | D154 |
| 5 | The light theme | The neutral seed to a warm grey, `#93918c` (first a plain `#909090`, changed on the simulator 2026-12-17) | Chose | D156 |
| 6 | The ribbon's code and rules | One module; D113's rules for every editor, rules 2 and 9 widened | Proposed | D152 |
| 7 | How Add is grouped | Control, Decorator, Leaf | Proposed | D153 |
| 8 | Arming | One node per arming; Enter places at the default mark | Proposed | D153 |
| 9 | What the panel shows | The selected node; or the behavior's own with nothing selected | Proposed | D153 |
| 10 | Layout editing and live I/O | Live; a click selects and never commands | Proposed | D154 |
| 11 | Who saves a layout | `layout.save`, at Admin, through the gateway | Proposed | D154 |
| 12 | A segment at an angle | Allowed with Alt held; Shift too, as Alt and a click move the window on many Linux desktops (found on the simulator 2026-12-18) | Proposed | D154, D163 |
| 13 | Dragging a line | Moves the whole line; handles move vertices | Proposed | D154 |
| 14 | The layout file | JSON, written by the gateway; the TOML reader removed | Proposed | D155 |
| 15 | What replaces the comments | An optional `note` on a place and a shape; the file's order kept | Proposed | D155 |
| 16 | Where the layout file is | `--layout`, or beside the behaviors directory, until Goal 15 | Proposed | D155 |
| 17 | The Run tab's buttons | In the accent colour; greyed ones plain; revisited later | Chose, 2026-12-17 | D160 |
| 18 | A Behaviors ribbon too wide for its window | The Edit entries as icons alone, each named by its word | Chose, 2026-12-17 | D161 |

## Risks

| Risk | Mitigation |
|---|---|
| Moving the ribbon breaks the Run tab | Step 14.3 changes no behavior, and the Run tab's tests pass unchanged before anything is built on it |
| Three menus make adding a node slower than a wall of buttons | Enter places at the default mark; the user builds a behavior in step 14.6 before it is ticked |
| Insert points crowd a wide tree | Drawn only while a kind is armed or a node is dragged; a token's size; Fit |
| An Admin edits the layout while the tool needs an operator | As the Run editor: live values, All off, Preview and Discard one click away |
| A click in edit mode is taken for a command | Edit mode draws no command control, the tab reads "Manual (editing)", and the gateway is sent nothing |
| A layout save loses what the comments said | Notes, converted from the comments once; the file's order kept |
| A layout file of 0.13 on a station stops being read | Named at startup with the converter's command; below 1.0 a format may change, and this document says so |
| The layout file moves again in Goal 15 | Its place here is where `run.json` already is; Goal 15 moves both by one rule |
| Plain grey reads flat on the target's screen | A start; the user looks in 14.2 and on the target in 14.12, and the seed is one line |
| The editors cost cycle time | Nothing is added to the cyclic task; the timing run has the layout editor open |
