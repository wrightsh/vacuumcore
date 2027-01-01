# Rules for contributors and coding agents

Read this before changing anything. Then read the current goal,
[Goal 25 — Cyclic control integrity](docs/goals/goal-25-cyclic-control-integrity.md).

## Scope discipline

- Work only on the current goal. If something belongs to a later goal, add a
  note to that goal's sketch in `ROADMAP.md` and leave the code alone.
- Do not build abstractions for the Tool / System / Device layers before the
  goal that needs them. Goals 1 and 2 have I/O only; devices arrive in
  Goal 3, systems in Goal 4 (grouping) and Goal 7 (behavior trees). The
  recipe layer is Goal 9 and the Run tab Goal 10 (D71, D91). In Goal 9
  a recipe never names a device, and no device kind is added (D96, D102).
  In Goal 10 the run screen sets no device value, has one page, and
  changes nothing about what Stop does (D107, D110). Goal 11 is abort,
  hold, and retry, with one basic device kind, the throttle valve
  (D115, D124). Goal 12 is process data: a log shape on a behavior, a
  file per run, and a chart of runs (D130 to D140). It records readings
  only, during a run only; it deletes nothing; and nothing in control
  reads what it writes. Goal 13 is system settings and check results
  (D141 to D150): settings of a system that a tree reads, windows on a
  `wait`, and results the recorder calculates when a run ends. No device
  kind is added; nothing in control reads a result (D144); a setting
  never changes under a run (D142). Goal 14 is editors (D151 to D156,
  D160 to D163):
  one ribbon for every editor, the Behaviors tab's ribbon and insert
  points, a layout editor on the Manual tab, the layout as
  `layout.json` saved through the gateway, and the light theme's grey.
  Editing a screen is not control: nothing is added to the cyclic task,
  and no device, signal, interlock, or bus is edited on screen. Goal 15
  is tool folders and files (D157 to D159): a tool is one folder,
  station data is kept per tool on the simulator, and every location is
  shown on the Settings tab; it moves files and adds nothing to
  control. Goal 16 is device documents (D166 to D171): a document per
  device kind and a sheet per tool folder, built by `cargo xtask
  device-docs`. No device changes what it does; where the code and the
  intent disagree the finding is listed, and a fix is its own change.
  No kind is added, and nothing is shown in the applications. Goal 17
  is serial instruments (D176 to D185): Modbus RTU on an EL6021, stepped
  in the cyclic task, and two device kinds, the temperature
  controller and the contactor (D182).
  A register is not an output: what must be off is switched by a real
  output (D177). A chiller, Modbus ASCII, and a serial port on the host
  are not in it. Goal 18 is the simulated plant (D186 to D191): the
  simulator in `vc-sim`, in three layers, with faults set while the task
  runs and the plant's true values readable. No run is judged, no kind is
  added, and nothing a device, a behavior, or an interlock does changes:
  what a fault shows is listed as a finding, and a fix is its own change.
  Nothing in control reads the plant's truth, and no fault can be set on
  the real bus. Goal 19 is the RF auto match (D192 to D195): one device
  kind for a match that tunes by itself, its simulator model, and its
  place in the demo. VacuumCore closes no loop on a match, neither on
  reflected power nor on a position, and nothing acts on its magnitude and
  phase errors. The output is `hold`: off leaves the match to tune.
  Goal 20 is a simulated plasma, lit or dark (D197 to D200): only the
  simulator and the demo's recipes change, and nothing in control says
  "lit". Goal 21 is an evaporator's devices (D201 to D216): three kinds,
  the cryo pump, the Geneva indexer, and the dome drive, a sensor's curve
  as a catalogue file, and `tools/evaporator` on the simulator, with vacuum
  and motion only. The e-beam supply, the deposition controller, the ion
  gauge, and the substrate heater are a later goal. Goal 22 is the
  simulator window (D217 to D220): a second window, on the simulator
  only, that draws the plant as it is, sets faults by a click, and pauses
  and steps the cyclic thread. It commands nothing of the tool and is
  given no gateway; no model and no fault is added, no run is judged, and
  the loop of the real bus is not changed.
  Goal 23 is the trials (D221 to D226): a headless runner, `vc-trials`,
  that sets one fault at one cycle and judges the run against hazards,
  definitions, and rests that the user approves. The task reads none of
  them, nothing a device, a behavior, or an interlock does changes, and a
  failing cell is a finding, fixed in a change of its own. The control
  crates gain only that a task can be copied. An agent never runs
  `--approve`. Goal 24 is an Omega CN16DPT on the serial line (D228 to
  D230): an instrument file, 32-bit floating point registers in the port,
  and the simulator's registers for it. No kind is added and
  `temperature_controller` does what it did; nothing non-volatile is
  written to the controller, and it is not set up from VacuumCore.
  Goal 25 is cyclic control integrity (D231 and D235–D250). Observe
  each device once before dependent decisions. Bound ordinary work,
  reserve interventions and enforce one-time manual exceptions. Keep
  active trip recovery distinct from automatic trips during operation.
  Preserve Goal 24 serial validity. Keep the RIE and evaporator files
  and trial approvals unchanged for comparison. New device kinds, RIE
  cleanup and the availability model (D232–D234) are separate work.
  Whole-tool configuration (with the device and I/O editor),
  alarms, retention, and the service split are future goals with no
  number yet (D130, D151).
- When a decision changes, update `docs/decisions.md` in the same change.

## Clean-room rule

VacuumCore is designed from public documentation: Beckhoff terminal
documentation and ESI files, the IgH EtherCAT Master documentation, SEMI and
general industry conventions, and user feedback. Do not copy code, screens,
recipe formats, or file formats from proprietary tool-control software, and
do not use decompiled or leaked material.

## Real-time rules

These apply to everything that runs inside the cyclic task.

- No heap allocation, no blocking locks, no file or socket I/O, no logging
  calls that can block.
- All memory is allocated and locked (`mlockall`) before the loop starts.
- The cyclic task talks to the rest of the program only through bounded,
  wait-free channels (commands in, snapshots out).
- The UI never writes process data directly. It sends commands, and only
  through `vc-gateway` (D53).
- Timing behaviour (toggling, ramps, timeouts, a behavior's `wait`) is
  computed in the cyclic task from bus time or the cycle counter, never
  from UI timers.
- Behavior trees are ticked inside the cyclic task, so `vc-bt`,
  `vc-system`, and the leaves obey these rules. A tree is compiled and
  boxed outside it and reaches the task only through the load ring, which
  the task applies between cycles; a replaced tree goes back on the return
  ring to be freed outside (D79). Events go out on a ring with a fixed
  capacity and are counted when they do not fit, never waited for.
- The command log never depends on the window being drawn (D114). The
  gateway's ring drain thread empties the outcome and event rings; a
  behavior entry takes its time from the event's cycle, never from when
  it is written; and what never reached the log is logged as `lost`.
  Do not empty those rings anywhere else in an application. An
  application keeps its gateway in a `Seat` and leaves it there between
  frames, where a thread polls it (D227): never hold it across frames.

## Safety rules

- Outputs default to off. Any exit path — clean shutdown, panic, signal —
  must leave outputs off. The terminal watchdog is the backstop, not the
  mechanism.
- Software interlocks in VacuumCore are for equipment protection and process
  correctness. Personnel safety belongs in hardwired interlocks and safety
  relays. Never document a software feature as a safety function.
- A register of an instrument on a serial line is not an output: it stands
  when the line is cut, the bus is lost, or the program ends (D177). What
  must be off is switched by a real output, which is a device of its own.
  Never rely on a stop sent over a line, and never write that one makes
  anything safe.
- Bench hardware in early goals drives indicator loads only.
- Behaviors are sequencing, like interlocks, not a safety function. A
  behavior's commands go through the interlocks as a person's do. All off
  and a lost bus halt every behavior and put every system in Manual; after
  a restart no behavior is running and every system is in Manual (D75).
- Abort, hold, and retry (Goal 11) are sequencing. An `on_abort` or
  `on_hold` tree brings devices to rest for the equipment and the
  process; it is not a safety function and is never documented as one.
  Halt and All off are never refused, whatever a behavior says about
  being interrupted (D122).
- Recipe limits are process correctness, not a safety function, and are
  never documented as one. A value inside its limits still goes through
  the device and its interlocks like any command.

## Code conventions

- Rust stable. `cargo fmt` and `cargo clippy -- -D warnings` clean.
- `unsafe` only at the FFI boundary (`vc-igh-sys` and the `master` module of
  `vc-ethercat`) and in the RT setup module, each block with a comment
  saying why it is sound.
- Everything except the IgH backend must build and test on macOS and
  non-RT Linux. Hardware-dependent code sits behind the `igh` feature.
- One CI entry point: `cargo xtask ci` (fmt, clippy, device documents,
  tests, feature matrix, and last the trials, which take minutes;
  `--no-trials` leaves them out, and GitHub runs them as a job of their own).
- Errors: `thiserror` in libraries, `anyhow` in binaries. No `unwrap` outside
  tests and startup code.
- One version for the whole workspace: `version` under `[workspace.package]`
  in the root `Cargo.toml`; every crate has `version.workspace = true`.
  A finished goal N is release `0.N.0`, and a fix between goals bumps the
  patch. The last step of a goal sets the version and updates `Cargo.lock`;
  the user tags `vX.Y.Z` on `main` after the merge. Below 1.0 a minor
  release may change a file format; say so in the goal document.

## Serial instruments

Decisions D176 to D185, D229, and D230 hold the reasons; the design is in
`docs/goals/goal-17-serial-instruments.md`, and how it fits together in
`docs/architecture.md`.

- An instrument type is a file in `catalog/`, written from a public manual
  that the file names with its sections, and says what has not been checked
  on a real one. No code names a type but the simulator's model.
- Its registers are signals. A device takes them as it takes any; do not
  give a device, a screen, or an interlock a way of its own to a port.
- The port is stepped in the cyclic task and obeys its rules: at most one
  chunk each way and one step of one request per port and cycle.
- An instrument file's first `[[read]]` is the one that matters, and goes
  first on a full line (D185). A change to what is asked next is measured
  with several instruments on the line: nothing may starve, and a new value
  goes before every repeat.
- A 32-bit value is written in one request, never in halves (D229), and one
  that is no number is not taken: it goes stale.
- A fault signal speaks for its input only while its own read is recent (D229).
- A value that is not recent is not valid. Never show or use the last one as
  if it were.
- A terminal's stored settings are read and compared, never written (D179).
- A sensor's curve is a file in `catalog/` too (D204), from a public manual it
  names, and says what has not been checked on a real one. A device names it;
  nothing is read past its ends.
- `at_start = "adopt"` is for an instrument that must run on (D184). A kind
  that takes such a register has to begin in the instrument's state; until
  there is one, the device file refuses it.

## The simulator

Decisions D186 to D191 hold the reasons; the design is in
`docs/goals/goal-18-simulated-plant-and-faults.md`, and how it fits together
in `docs/architecture.md`.

- A model is written in the three layers of `crates/vc-sim/src/sim.rs`:
  `actuate`, `step_physics`, `sense`. Physics reads where a thing is, never
  the output that drives it, nor an input, but for a gas line that no MFC
  drives and so has only its reading. Only `sense` writes an input.
- A fault is a row of `FAULTS` (`fault.rs`) before it is code: a layer, a
  range, one line of what it does, and a test of what it does and of what is
  left when it is cleared. The user reads a new row before it is built. A
  value out of range is refused, never clamped.
- The simulator window (`crates/vc-simview`, D217 to D220) depends on egui,
  `vc-sim`, and `vc-theme`, and never gets a gateway, a session, or a client. It
  computes no physics: what it shows is in the snapshot or comes from the
  application as text. The words are "actual" and "tool reads".
- Pause and step are the simulator's. Only `run_paced` in `vc-rt` knows a pace;
  `run`, the loop of the real bus, is not changed for it, and `open_backend`
  gives no pace with the real bus.
- `vc-sim` names signals and instruments, never a device. A screen or a list
  that shows a device's name looks it up outside.
- It runs in the cyclic task: the real-time rules hold for all of it, and a
  new fault or command is covered by `a_simulator_fault_does_not_allocate`.
- Nothing in `vc-rt`, `vc-system`, or `vc-gateway` is given the plant
  snapshot or the handle, but in tests. No fault can be set on the real bus.
- A new part of the plant is in `--sim-list`, the snapshot (`sim/plant.rs`),
  and the simulator window in the same change: its `Seat` says where it is
  drawn, and `symbols.rs` and `words.rs` in `crates/vc-simview` do not compile
  or fail a test until they know its kind. A new way for gas has a `Path`, and
  the test that the flows of each volume add up covers it. What the simulator leaves out on every
  tool is in `NOT_MODELLED`; keep it true.
- With no fault set, a change that moves a number is named and listed. One
  that was not meant is a finding.
- A pass on the simulator is never documented as proof of the hardware, or as
  a safety case. A fault that shows a tool reacting badly is a finding: list
  it, pin what happens today in a test that says so, and fix it in a change
  of its own.

## The trials

Decisions D221 to D226 hold the reasons; the design is in
`docs/goals/goal-23-trials.md`, how it fits together in `docs/architecture.md`,
and the way to write a tool's files in the `draft-trials` skill.

- An agent never runs `cargo xtask trials --approve`, on any tool or copy of one,
  and never writes a `<tool>.approved`. Only the user does (D171, D225). Until then
  `--check` fails on the approval, and that is right.
- `docs/trials/<tool>.md` is built. Never edit it: change the tool's files or the
  code, and build again with `cargo xtask trials --tool <name>`.
- A failing cell is a finding. List it with its cause; do not fix a behavior, an
  interlock, or a device to make it pass, but in a change of its own. A class that
  changed and was not meant to is a finding too, also where it became a pass.
- Never weaken an authored line to make a cell pass: a hazard's limit or `for_ms`, a
  definition, a rest, a fault's values. A line that is wrong is shown to the user with
  the reason. A hazard's id is kept for good and never used again.
- After a change to a behavior: `cargo xtask trials --tool <name> --check --behavior
  <system>.<behavior>`. Before a commit that touches a tool's files, the simulator, or
  the control crates: `cargo xtask trials --check`, all of it, some 10 minutes on the
  target.
- Look at the run with no fault first. What it gets wrong is left out of the
  trials held against it, so its cells look better than they are.
- Nothing in `vc-rt`, `vc-system`, or `vc-gateway` depends on `vc-trials`, and the
  task reads no hazard, definition, or rest. `CyclicTask::copy` allocates: it is for
  the trials and for a replay's start, never for a cycle.
- A trial reads no clock and no order of threads, and the document is the same
  bytes each time. Keep it so: numbers are printed to three figures.
- What a trial asks, it asks of the plant (`on_plant.rs`); what it can only ask of
  a reading is listed in the document. A new kind and a new reading say which.
- A trial is never run on the real bus, and `--replay` is refused there. A pass is never
  documented as proof of the hardware, or as a safety case.

## Themes and the operator screens

Decisions D30, D35, D37 and D41 in `docs/decisions.md` hold the reasons;
the token tables and the theme file format are in
`docs/goals/goal-04-operator-application.md`.

- Code in `apps/vc-operator` and `crates/vc-simview` names theme tokens (`theme.color.…`,
  `theme.space.…`, `theme.size.…`, `theme.font.…`, `theme.radius.…`), never
  a colour or a size. `cargo xtask ci` fails on colour constructors and
  numeric sizes there. Write `Vec2::X * gap`, not `Vec2::new(gap, 0.0)`.
  Shares of an icon's own size (named constants such as `NEEDLE`) are
  geometry, not theme, and may stay in code.
- To add a token, change all of these in one commit:
  1. the field in `crates/vc-theme/src/tokens.rs` (`Theme` and its groups)
     and its line in the `colors!` or `metrics!` list;
  2. both built-in themes, `themes/light.json` and `themes/dark.json`
     (tests require each to carry every token and nothing else);
  3. the token table in the Goal 4 document, and a decision if the token
     changes how something looks.
- Prefer a new semantic token over reusing one with a different meaning, so
  a theme can change one without the other (a gauge has `size.gauge_icon`
  rather than a fraction of `size.device_icon`). A new colour should
  default to a reference to an existing one, such as `"{error.text}"`.
- A new text or control colour must keep the 4.5:1 contrast rule in
  `Theme::contrast_warnings`; add it to the checks there, and make both
  built-in themes pass.
- Themes never affect control: an unknown key or a contrast problem in a
  user theme is a warning, not an error. Every chain of `base` themes ends
  at a built-in theme.
- Where something is drawn on a canvas is the layout file's business
  (`crates/vc-config/src/layout.rs`), and how many cells it covers: a
  shape's ends, and a device's own `size` (D211). How it looks is the
  theme's. Do not put colours, or sizes in points, in the layout file, or
  positions in a theme.
- The layout is `layout.json` (D155), saved only through the gateway
  (`Gateway::save_layout`, `layout.save`, at Admin), which checks it with
  every problem, writes it through a temporary file, and logs it. No
  other code writes it; the Manual tab draws the gateway's layout, never
  a copy of its own. It sits beside the behaviors directory, or is given
  with `--layout`. An unknown key is an error naming the system; a
  device with no place is a warning, never an error. A `note` is kept
  through a save and never drawn, and the file's order is kept. A 0.13
  `layout.toml` is not read: `cargo xtask layout-json` converts it.
- Screens are tested with `egui_kittest`, by accessible label. A visual
  change still needs the user to look at it on screen before its step is
  ticked.

## Editors

Decisions D152 to D154 and D160 to D163 hold the reasons; the design is
in `docs/goals/goal-14-editors.md`, and the ribbon's rules in
`docs/goals/goal-10-run-screen.md`.

- Every editor uses the one ribbon (`apps/vc-operator/src/ribbon.rs`,
  D152): Add, the editor's Edit actions, and Draft (the problem count,
  Preview or Fit, Discard, Save) at the right end. One row that never
  wraps or scrolls; what cannot be used now is listed greyed with the
  reason, never hidden. An Add group that does not fit becomes a menu;
  an Edit group that does not fit is drawn as icons alone, each keeping
  its word as its accessible name (D161). A new editor draws its ribbon
  from this module and does not write its own.
- An editor is a draft: one per editor, with undo, opened from what is
  saved and saved only through the gateway. Nothing on its canvas
  commands a device, and a save is checked again by the gateway.
- Every change in a draft is checked by the code a save and startup
  use, and refused with the reason when it would add a problem: the
  run screen's placement check, the behavior file's check, the layout's
  `check_layout` (D162). Do not write an editor's own copy of a file's
  rules. Nothing is clamped or nudged (D113).
- The keys of an editor act only when no field has the keyboard and no
  menu is open (`egui_wants_keyboard_input`, `Popup::is_any_open`); Esc
  disarms first, then clears the selection.
- A modifier on a click is Shift, not Alt: many Linux window managers
  take Alt and a click to move the window (D163).
- An editor adds nothing to the cyclic task. Editing a screen is not
  control, and is never documented as a safety function.
- The Behaviors tab: a node kind is armed in the ribbon and placed at an
  insert point (`editor::places`); a kind with nowhere to go is greyed.
  The panel holds only the selected node's fields, or the behavior's
  own; an action that is in the ribbon is not also a button in the
  panel.
- The layout editor (`layout_draft.rs`, `layout_edit.rs`,
  `layout_panel.rs`): icons and readings stay live while it is open, a
  click selects and never commands, and a shape is found by its outline
  (D162). A new device kind needs no code here: its icon is drawn by the
  Manual tab's own dispatch, and it is placed from the Device menu.

## Behaviors

Decisions D72 to D86 hold the reasons, and D115 to D123 those of abort,
hold, and retry; the design is in `docs/goals/goal-07-behavior-trees.md`
and `docs/goals/goal-11-abort-hold-retry.md`.

- A system's tree commands only its own system's devices; the tool's tree
  runs system behaviors and reads system states, and never names a device
  or a signal (D74). The behavior files' checks enforce both; keep them.
- Nothing in the behavior code names a device kind. A kind reaches the
  `command` node through `DeviceKind::commands`, its registry ids, and
  `DeviceKind::condition_states`; a new kind follows the add-device skill,
  step 7.
- Behaviors are saved only through the gateway's library (`Edit` in
  `vc-gateway`), which checks, writes the owner's file, and loads the task
  in one step. No other code writes the behavior files.
- Behavior files are JSON, one per owner (`tool.json`, `<system>.json`).
  An unknown key is an error, naming the owner, the behavior, the node,
  and the key. Node positions on the canvas are never saved (D78).
- `on_abort` and `on_hold` bring things to rest and run once: no `hold`
  and no `steps` in them, and the file's `on_abort` reads no recipe
  parameter. Write them with `all`, so one part failing does not stop
  the rest; a `command` node in them passes over a device in Fault, whose
  own `on_fault` has acted. Keep both rules in the file's check and in
  `vc-bt`.
- What a behavior is allowed to do next (abort, retry) is decided by the
  task and checked first by the gateway from the snapshot (D123). A new
  refusal goes in both, with the same `RejectReason`; the screens grey a
  button from the gateway's check, never from a rule of their own.
- A step's time is the count of its counting `wait` (`OwnerStatus::counted`,
  D119), kept across a retry. Screens and the log show that count; never
  time a step from when it started or from a UI clock.
- Nothing in abort, hold, or retry names a device kind. A kind takes part
  through its faults (`DeviceStatus::is_fault`), its Reset (sent on
  Retry), its trips, and its settled states (a counting wait's `while`);
  see the add-device skill, step 7.

## Recipes

Decisions D96 to D106 hold the reasons; the design is in
`docs/goals/goal-09-recipe-editor.md`.

- A recipe never names a device (D96). A behavior's tree binds a
  parameter to a device, and the device's range reaches the recipe's
  check through `DeviceKind::value_places` and `value_range`. Nothing in
  the recipe code names a device kind; a new kind follows the add-device
  skill, step 7.
- A recipe reaches the cyclic task only as a fixed `RecipeTable` on the
  load ring, made and freed outside it. Reading a value in a tick is an
  array index; keep it so.
- Recipes are saved only through the gateway's recipe library
  (`Gateway::edit_recipe`), which checks and writes the file. A start
  reads the file again and checks it (`Gateway::start_recipe`). No other
  code writes recipe files, except the demo's own written into an empty
  folder at its first start.
- Recipe files are JSON, one per recipe, named after it. An unknown key
  is an error; an invalid recipe is listed with every problem by step and
  parameter, never stops startup, and cannot be started. Nothing is
  clamped or filled in silently: a value a person has not seen saved does
  not run (D99).
- The shape is part of the behavior file and is saved with the behavior,
  at Admin. The Behaviors tab shows it and keeps it through a save.

## The run screen

Decisions D107 to D113 hold the reasons; the design, and the rules for
the ribbon and the edit panel, are in
`docs/goals/goal-10-run-screen.md`.

- The run screen is saved only through the gateway (`run_screen.save`,
  at Admin). No other code writes `run.json`, which sits beside the
  behaviors directory. An unknown key is an
  error; an object whose behavior, recipe, or reading has gone is
  marked and never stops startup.
- A start from the Run tab is `run.start`, and the gateway checks it
  against the saved run screen, not against what a client draws (D109).
  Do not lower `behavior.start` to reach the same end.
- `run.json` holds places and sizes in whole cells. No points, no
  colours (the theme's), and no positions in a theme.
- Nothing in the run screen code names a device kind. A kind's readings
  reach the variable table as data in `vc-api` (`DeviceKind::readings`
  and `DeviceStatus::reading` in `reading.rs`); a new kind follows the
  add-device skill.
- The run screen adds nothing to the cyclic task.
- In edit mode nothing is clamped or nudged: a place or size that is
  not allowed is marked with the reason and not applied (D113).
- A new object type adds a ribbon entry and its new object
  (`run_edit.rs`), its section of the edit panel (`run_panel.rs`), its
  drawing (`run.rs`), and its keys, minimum, and check in the file
  (`vc-config/src/run_screen.rs`). It does not add its own moving,
  sizing, or selection code.
- An object is laid out from its own size and settings only, never from
  other objects on the screen: one that followed the screen's buttons
  moved whenever a button was resized (D111).
- Starting a behavior from the Run tab is sequencing, not a safety
  function, and is never documented as one.

## Process data

Decisions D130 to D140 hold the reasons; the design and the file format
are in `docs/goals/goal-12-process-data.md`.

- A record only. Nothing in control reads a run file or a row: no
  interlock, trip, behavior, or recipe step waits on one. A full disk,
  a file that cannot be written, or a lost row never stops a run,
  refuses a command, or touches All off (D135).
- In the cyclic task a row is a fixed-size `Copy` value pushed on its
  own bounded wait-free ring, and a row that does not fit is counted,
  never waited for. Making a row allocates nothing; a new field in the
  row keeps it fixed-size. Files are written only by the recorder
  thread in `vc-gateway`, never by the task or a window.
- The log shape names variables (`device.reading`), never a device
  kind; a kind's readings reach it as data in `vc-api`, as on the run
  screen. A new kind follows the add-device skill and is logged without
  a change here.
- The run file's format is VacuumCore's own (D131, D136). A change that
  an older reader would misread raises the format number, and a reader
  keeps reading every older format; a key added to the header or
  footer that a reader can ignore does not. The `encoding` key stays
  `"raw"` until compression is decided (D132).
- Nothing deletes a run file, an index line, or a run directory in
  this goal. Retention is a future goal.
- A run is exported only through the gateway (`run_data.export`, at
  Operator), which logs the folder it wrote to.
- The chart draws from what was recorded: no smoothing, no line drawn
  across a gap where rows were lost, and no value made up between rows
  beyond the straight line from one to the next.

## System settings

Decisions D141 and D142 hold the reasons; the design is in
`docs/goals/goal-13-system-settings-and-check-results.md`.

- What a setting is (name, type, unit, range, default) is declared in
  its system's behavior file and saved with the behaviors, at Admin
  (`Edit::Settings`). What it is set to is in `settings.json`, written
  only by the gateway's `settings.save`. No other code writes either.
- A setting is read wherever a recipe parameter of its type can be,
  and checked the same way: against the range of every place it is
  bound to. Nothing is clamped; a value out of range or a name not
  declared stops startup with the system and the name (D99).
- In the cyclic task a system's settings are a fixed `SettingsTable` on
  the load ring; reading one is an array index. Keep it so.
- A setting never changes under a run: `settings.save` and a load are
  refused while a behavior of that system runs, holds, or aborts
  (D142). Do not apply a value at the next start instead.
- A setting is not a safety function, and a threshold that protects
  equipment is still sequencing: what makes a gas line tight enough for
  a hazardous gas is hardware and procedure.

## Results

Decisions D143 to D149 hold the reasons; the design is in
`docs/goals/goal-13-system-settings-and-check-results.md`.

- A record only, as process data is (D135, D144). Nothing in control
  reads a result: it never fails a run, refuses a start, or reaches a
  tree. A check that must stop a run does so with a threshold in its
  tree, never with a result.
- Results are calculated only by the recorder when a run ends, as a
  function of a run file's header and rows, with no clock and no
  screen (`vc-gateway/src/results.rs`). Test a calculation with files,
  never in the cyclic task, which only writes a window's number into a
  row's flags.
- Never a number from part of a window. A result that cannot be
  calculated has no value and the reason in words (D147); a new reason
  is added there, not worked around with a partial value.
- A limit is kept with the value and its verdict as the run recorded
  them (D146). Screens draw what was recorded; a later change of a
  setting never changes an old run's verdict.
- A result names a log entry and a window, never a device kind. A new
  kind's readings can be read by a result without a change here.
- A key added to the header, footer, or index for a result is one a
  0.12 reader ignores; a change an older reader would misread raises
  the run file's format, as for process data.

## Tool folders

Decisions D157 to D159 and D164 hold the reasons; the design is in
`docs/goals/goal-15-tool-folders-and-files.md`.

- A tool is a folder under `tools/` with a `tool.toml`. A new tool, or
  a new bench set-up, is a new folder: never a loose file, and never a
  new flag. A set-up that shares another's bus names it in `tool.toml`
  (`bus = "../bus.toml"`) rather than copying it.
- A file added under a built-in tool (`tools/rie/`,
  `tools/evaporator/`, `tools/test-two-systems/`) is added to `BUILT_IN_FILES` in
  `vc-config/src/tool.rs`; a test fails until it is.
- Every place a file is read or written comes from `Locations` in
  `vc-host`. Do not work a path out of the arguments, a home
  directory, or a tool folder anywhere else: the Files table and
  `--where` show `Locations`, so a path made elsewhere is used but not
  shown. A new file the applications use is a new location, with its
  row in the Files table.
- What ships (the tool folder) is never written. What a station writes
  goes to its station data: per tool on the simulator, the 0.13 places
  on the real bus. Nothing is moved, copied, or read from another
  tool's or another version's place without the user doing it; files
  left from 0.13 are named, not read.
- Every 0.13 flag keeps working and comes before the tool folder, file
  by file. A station started with its 0.13 command line starts the
  same.

## Device documents

Decisions D166 to D171 hold the reasons; the design is in
`docs/goals/goal-16-device-documents.md`, and the way to write one in the
`document-device` skill.

- `docs/devices/<kind>.md`, `docs/tools/<name>.md`, and
  `docs/devices/README.md` are built by `cargo xtask device-docs`. Never
  edit one: change the code, the kind's `.toml` or `.scenarios.toml`, or
  the tool's files, and build again.
- A change to a kind (its state machine, a device-file key, a command, a
  fault, a reading) changes its scenarios and its authored file in the
  same commit, and so does a change to a tool folder its sheet. `cargo
  xtask ci` fails on a document that is stale or incomplete.
- A timeline that changed and was not meant to is a finding. Do not
  change a scenario to hide it.
- An assumption is never removed or reworded to make a check pass, and an
  id is never used again. Only the user approves assumptions, with
  `--approve`; an agent never runs it and never writes the two `approved`
  keys.
- What can be printed from the code is not written by hand. A list the
  documents need is data that the code itself reads (`device_keys.rs`,
  `DeviceKind::ALL`), so the two cannot differ.
- A device document describes equipment protection and process
  correctness. It is not a safety case.

## Layout

```
apps/        binaries: vc-operator, vc-bench
crates/      libraries
catalog/     terminal and instrument type descriptions (data), shared by
             every tool
themes/      theme files, shared
tools/       a folder per tool (D157):
  rie/                the demo tool, built in: tool.toml, bus.toml,
                      devices.toml, layout.json, run.json,
                      trials.toml, behaviors/, recipes/
  evaporator/         an evaporator after the SJ-26, built in, on the
                      simulator (Goal 21)
  test-two-systems/   a test fixture, built in, on rie's bus
  bench/              the bench: bus.toml, devices.toml, the
                      bus-*.toml variants, and a folder per set-up
                      (gauge, turbo, interlocks, mfc, rf, apc,
                      small-tool, heater, heater-omega, cryo, geneva, drive,
                      evaporator, trials)
xtask/       CI and developer tasks
docs/        architecture, goals, setup, decisions; examples/;
             devices/ (a document per device kind), tools/ (a
             sheet per tool folder), and trials/ (a document per tool
             of its trials), all built
```

`configs/` became `tools/` in 0.15.0 (D157); closed goal documents,
decisions up to D156, and dated results in `docs/target-setup.md` name
the old places.
