# Architecture

This describes VacuumCore as built through Goal 22, where it is heading, and
the structural rules that hold from Goal 1 onward. Each part is marked with
the goal that brought it; the parts of later goals are marked as planned.

## Two programs

```
┌────────────────────────┐        API         ┌──────────────────────────────┐
│ Operator application   │ <────────────────> │ VacuumCore                   │
│ (apps/vc-operator)     │                    │ background service           │
└────────────────────────┘                    └──────────────┬───────────────┘
                                                             │ EtherCAT
                                                     Beckhoff terminals
```

VacuumCore must keep the tool in a defined state whether or not any client is
connected. A client crash never affects control.

Both programs are in this repository and both are Rust; the operator
application uses egui (D28). Until the service split (a future goal, D130) the operator
application hosts the cyclic task in its own process, as `vc-bench` does,
and uses only the `vc-api` types to reach it, so the split moves that
boundary onto a socket without changing either side.

## Inside VacuumCore

```
            non-real-time                     │        real-time
                                              │
  API server ── gateway ── command queue ────>│  cyclic task (fixed period)
   (planned)    │   ^ <──── outcomes ─────────│
                │   │ <──── behavior events ──│   1. receive process data
                │   └─> command log           │   2. take the bus time
  behavior      ├──── loads ─────────────────>│   3. apply requests
  library ──────┘ <── old trees, freed ───────│   4. read inputs into image
                                              │   5. serial ports: take answers
  config loader                               │   6. tick the tool's tree
  data recorder <──── log rows ───────────────│   7. tick each system's tree
                                              │   8. step device state machines
                                              │   9. write outputs to image
                                              │  10. serial ports: next request
                                              │  11. send process data
                                              │  12. publish the snapshot
```

In steps 1 and 11, process data is EtherCAT's: the bus's inputs and
outputs. The data recorder's log rows are Goal 12's process data, on a
ring of their own, made after step 11.

- **Cyclic task (Goal 1).** One thread, `SCHED_FIFO`, fixed period on
  `CLOCK_MONOTONIC` with absolute sleeps. Owns the EtherCAT domain.
- **Process image (Goal 1).** A typed view of all inputs and outputs for one
  cycle. Devices and the UI see the image, never the bus.
- **Serial ports (Goal 17).** Between the backend and the image, in steps 5
  and 10: a port takes the bytes its terminal received and writes its
  instruments' registers into the image, then makes the output registers
  into requests and hands the terminal its bytes. At most 22 bytes each way
  and one step of one request in a cycle. A register with no recent answer
  is an input that is not valid. The terminal's own signals belong to the
  port, and nobody else writes them. See
  [Serial instruments](#serial-instruments-goal-17).
- **Command queue / snapshot (Goal 1).** The main crossing between the
  two sides; the behavior rings below are the only others. Commands are small `Copy` values, each numbered as a `Request`, in
  a bounded SPSC queue, with a place for All off beside it (Goal 25); a second SPSC ring returns one `Outcome` per
  request (Goal 5). Snapshots are the latest image plus cycle statistics,
  published wait-free.
- **Command gateway (Goal 5).** Every client reaches the command queue
  through it. It knows who is asking and at what level, checks the
  command against the access policy, the system's mode (Goal 7), the
  device's state, and its interlocks, logs it, and
  only then queues it. The cyclic task sends back one outcome per command.
  Users, levels, and command names never cross into the real-time side.
  All off is never refused. Access levels are an operational control, not
  a safety function.
- **Behavior rings (Goal 7).** Three more bounded wait-free rings: loads
  of compiled behaviors in, the trees they replace back out to be freed,
  and behavior events (a mode switched, a behavior started, succeeded,
  failed, held, retried, aborting, aborted, or halted, a state set, each
  command a tree sent) and
  interlock trips (Goal 8) out to the command log. Loads are applied between two cycles; an event
  that does not fit is counted in the snapshot, never waited for.
- **Ring drain (D114).** The gateway empties the outcome and event rings
  on a thread of its own every 10 ms, whether or not the window is
  drawn, and keeps what it takes for the next `Gateway::poll` to log.
  Each event is dated by its cycle, so an entry written late keeps the
  time it happened. Anything the task dropped, or the drain had no room
  for, is logged as a `lost` entry with the counts.
- **Seat (D227).** An application has the gateway only during a frame.
  Between frames it is left in a `Seat`, whose thread polls it once it has
  been left for 250 ms, so the log is written with the screen locked. When a
  signal ends the program and the window does not answer, the signal thread
  ends the log through the seat's `Closer`.
- **I/O backend (Goal 1).** A trait with two implementations: `igh` (real
  bus) and `sim` (a simulated plant behind the terminals, in `vc-sim`; see
  "The simulator"). The rest of the program does not know which is in use.

## The tool tree

| Level | Owns | Runs | First appears |
|---|---|---|---|
| I/O point | one process-image signal, scaling, units | nothing | Goal 1 (digital), Goal 2 (analog) |
| Device | a set of I/O points | a state machine over its I/O | Goal 3 |
| System | a set of devices, a state, a mode (Manual or Behavior) | behavior trees over its devices | Goal 4 (grouping), Goal 7 (trees) |
| Tool | a set of systems, a state, global config | behavior trees over its systems | Goal 7 (trees), a future goal (config) |

Rules that keep the tree honest:

- A node only commands its direct children. A system never writes I/O; it
  asks a device.
- A node reports state and faults upward. Parents decide what a child fault
  means.
- Every I/O point has exactly one owner. Ownership is checked when the
  configuration loads.

## Device state machines

A device is a state machine: a fixed set of states, the commands it
accepts, and the faults it can raise (D27). A valve is Open, Closed,
Opening, Closing, or Fault, and accepts Open, Close, and Reset.

- A state machine is plain data and one `step` function. It is given the
  time, its input values, and at most one command; it returns its output
  values and its status. It never touches the bus, a clock, or the process
  image, so it is tested on its own.
- The cyclic task connects it to I/O: the device file names the bus
  signals, and each cycle the task copies those inputs in and the outputs
  back.
- Time is EtherCAT bus time, supplied by the I/O backend once per cycle
  (D29). Any state with a timeout reports how long the transition took.
- State machines are stepped from the cyclic task and obey the real-time
  rules.

### The order of a cycle (Goal 25, D235, D236, D238)

1. Take the exchange, then All off if it was sent, and the commands that wait
   now. What arrives meanwhile is for the next cycle (D244). All off has a place
   beside the queue, so a full queue does not refuse it (D240). Every command
   taken with it is refused with `OverriddenByAllOff`, and so is a start that waits
   in the gateway for its recipe's table (D241).
2. Read the inputs, and step every device once with no command. What each was
   doing is judged here: a move that runs out of time faults, whatever command
   came with it. All off is taken in this step.
3. Withdraw the state of a system that has a new device fault or trip.
4. Tick the tool, then the systems.
5. For each device in turn: its trips, its interlocks, and its command, if it
   has one. That is a second step at the same bus time.
6. Write the outputs and publish the snapshot.

So no decision asks a device for its last cycle's reading, and where a device is
in the file decides only which of two commands that exclude each other passes
(D65). A Reset in the cycle a fault appears is refused. The tool sees a trip one
cycle after it, as trips are found after the trees have ticked.

## Software interlocks

An interlock lets a device refuse a command while conditions on other
devices, gauges, or digital inputs do not hold (Goal 6, D65 to D68). It is
written under the device in the device file, and decided by the cyclic
task just before the device takes the command; the gateway checks it first
so the screens can show why. An override is a latch in the cyclic task,
shown on every tab with who set it and since when. It stays on until someone
releases it, or All off, a lost bus, or the end of the program; no login or
logout touches it (D252). All off and fault reactions are
never interlocked. Interlocks are equipment protection, not a safety
function.

An interlock can also act (Goal 8, D91 to D94). With `on_lost` it sends
one command to its own device when its conditions have been lost for
`on_lost_delay_ms`: a gate valve closes by itself when the chamber
pressure rises. The trip is sent in the device loop, before the check
above, and goes through the device's other interlocks: one that blocks it
holds it, and it is tried again every cycle. While the conditions are
lost, the command it undoes is blocked. Nothing moves back when they
return. The override suspends a trip, and releasing it can therefore move
a device: both applications ask first and say what will move
(`DeviceDescription::release_effects`), and a logout by hand asks about each that
is on. A trip never switches an output on, so it cannot undo All off
(D95). A trip is reported on the event ring, logged, and shown on the
device and in Alarms. A trip of a device whose system runs a behavior
runs that behavior's `on_abort`, or is caught by its `hold` (Goal 11,
D117).

What a condition may ask is the kind's to say. A state, a pressure, and a
temperature came first; a Geneva indexer adds a pocket, `position = 3`, which
holds only while it is at rest there (Goal 21, D205, D209).

## Sensor curves

A sensor whose voltage is not a straight line has a curve (Goal 21, D204): a
file in `catalog/` with points of volts and kelvin from a public manual that it
names. A device names the curve, and its input stays a voltage in the image.
Between two points the value is on the line between them; off either end it is
not valid, so a wire that is off is no temperature. The table is loaded before
the task starts, and a reading is a search in a fixed array. Only a cryo pump
names one today. The simulator reads the same file the other way, for the volts
of its true temperature.

## Behavior trees

Systems and the tool run behavior trees (Goal 7, D72). A behavior is a
named tree that belongs to one system or to the tool, its **owner**.

- A system's tree sequences that system's devices by sending them
  commands and reading their states; it never writes I/O and never commands
  another system's device. A condition may read one, by its full name. Its
  commands go through the software interlocks like a person's, but not through the access levels: whoever
  started it needed `behavior.start` (D77).
- The tool's tree runs system behaviors (the `run` node) and reads system
  states. It never names a device or a signal (D74).
- Each owner has a state of its own, from the list in its file, set only
  by `set_state` nodes, and `unknown` whenever the claim can no longer be
  trusted (D74). A system also has a mode: Manual, where people command
  its devices, or Behavior, where it runs behaviors and refuses device
  commands from people (D75). Every system starts in Manual. All off and a
  lost bus put every system in Manual and halt every behavior.
- An owner runs one behavior at a time. How a behavior ends, and what it
  leaves, is Goal 11's: see "Abort, hold, and retry" below.

Where it lives:

- **`vc-bt`** is the engine (D79): a tree is a flat array of `Copy` nodes
  in depth-first order with a status per node; the standard nodes are its
  own, and the leaves and conditions are the caller's types. It knows
  nothing of devices.
- **`vc-system`** is an owner at run time: a system or the tool, with its
  mode, state, behavior slots, and the running one, ticked once a cycle
  against the devices. It reports events into a fixed list per cycle.
- **`vc-config`** parses and checks the behavior files, one JSON file per
  owner (`tool.json`, `<system>.json`) in a behaviors directory (D78), and
  compiles them against the device file. A bad file stops startup with
  the owner, the behavior, the node, and the key.
- **`vc-gateway`** keeps the library of saved behaviors. A save is
  checked, written to its file, compiled, and handed to the task whole as
  a load; the task applies it, or refuses all of it while one of the
  behaviors it replaces is running. A start carries the version of its
  behavior that the gateway checked, and the task refuses it if its slot holds
  another by then (Goal 25). The gateway also turns behavior
  events into command-log entries with names.
- Nothing in the behavior code names a device kind. A `command` node
  reaches a kind's commands by their registry ids and its settled states
  through the tables interlocks already use (`DeviceKind::commands`,
  `DeviceKind::condition_states`); the add-device skill says how a new kind
  is checked.

Trees are ticked from the cyclic task, so tree nodes obey the real-time
rules: no allocation, no blocking, bounded work per tick. Long actions
(waiting for a pressure, a pump-down) are `Running` across ticks and
measure time in bus time, like devices. Every running tree is ticked every
cycle.

### Abort, hold, and retry (Goal 11)

A behavior that ends early brings its owner to rest on its own terms
(D115 to D123). This is sequencing and equipment protection, not a
safety function.

- **`on_abort`** is a second tree of a behavior, or the default of its
  file. A person's Abort runs it (the run is Aborting), and so do a
  failure, a fault of one of the system's devices, and an interlock
  trip; the behavior then ends Aborted, or Failed for the last three
  (D116, D117). With no `on_abort`, an Abort halts and the others fail
  as before.
- **Halt** is the old Stop: it ends the behavior where it is and leaves
  every device as it was. It is at Service, for a tree or an
  `on_abort` that hangs; switching to Manual, All off, and a lost bus
  halt too.
- **`hold`** wraps a part of the tree, a recipe step or a pump-down.
  A failure, fault, or trip under it halts its child, runs `on_hold`,
  and the run is Held until a person answers Retry or Abort; there is
  no timeout. Retry resets the system's faulted devices and runs the
  child again, up to `max_retries` over the whole run (D118). Retry is
  refused while a trip's conditions are still lost.
- **`all`** runs every child and fails at the end if one did, so
  `on_abort` and `on_hold` go on when part of them fails. In them, a
  `command` node passes over a device in Fault.
- **A counting `wait`** (`while`, `grace_ms`) counts only the cycles in
  which its conditions hold, and keeps its count across a retry, so a
  retried step runs for the time that was left; that count is a step's
  time on the screens and in the log (D119).
- **States.** The state goes `unknown` when the behavior is aborted,
  fails, or is caught by a hold; a `set_state` in `on_abort` or
  `on_hold` after that stands, and the system stays in Behavior (D120).
  That is how the tool's tree knows a process was aborted and goes on
  to unload.
- **The tool.** An abort of the tool's behavior aborts the system
  behaviors it started, waits for their `on_abort`, then runs its own;
  an abort of a system's behavior alone fails the tool's `run` node,
  which its tree can allow for (D121).
- **`"interruptible": false`** refuses Abort to everyone while the
  behavior runs (a transfer). A fault, a trip, and a failure still run
  its `on_abort`; Halt and All off still work (D122).
- **Where it lives.** `vc-bt` has `all`, `hold`, and the counting wait,
  and compiles `on_abort` into the same flat array after the root
  (`Tree::build_with`). `vc-system` routes a fault or a trip to the
  running `hold` or to `on_abort`, and keeps the trips that block a
  retry. The gateway checks an abort or a retry from the snapshot
  before queuing it, and logs `held`, `retried`, `aborting`, `aborted`,
  `abort_failed`, and `halted` (D123).

## Recipes (Goal 9)

A recipe gives a system behavior its values (D96 to D106).

- **The shape** is declared by the behavior, in its behavior file: run
  parameters, with one value for the run, and step parameters, with one
  per step, each a `float`, a `time`, or a `choice`, with limits and a
  default (D97, D98). It is saved with the behavior, at Admin.
- **A tree reads a parameter** where it had a number (a command's value,
  a gauge threshold, a wait, a timeout), and a `param` condition picks a
  branch by a choice. A `steps` node runs its child once per step.
- **A recipe never names a device** (D96). The tree does, and through
  that binding the device's range (`value_range` of each
  `DeviceKind::value_places`) narrows the parameter's limits. A recipe
  value outside the narrower range is refused, naming the device.
- **Files.** One JSON file per recipe in a recipe folder (`--recipes`,
  the station file's choice, or the default; D99, D164), kept by
  `vc-gateway`'s recipe library. Each is checked when the folder is
  read, after a behavior save, when opened, when saved, and when
  started; an invalid one is listed, marked, and cannot be started.
- **At the start** the gateway reads the file again, checks it, compiles
  it to a fixed `RecipeTable`, and loads it into the system's recipe
  slot on the load ring, as a tree; the start follows once the slot holds
  it. The slot is not changed while a behavior that needs a recipe runs,
  or while the tool runs one that passes its recipe to that system. In
  the cyclic task a value is an array index; nothing allocates.
- **The tool** is started on a recipe for the system behavior its `run`
  node names and hands it on without reading it (D97).
- **The log** has the start with the recipe's name, a hash of its file,
  and every value it runs with, and an entry as each step begins (D101).

Recipe limits are process correctness, not a safety function: every
command still goes through the device and its interlocks.

## The run screen (Goal 10)

The Run tab is a canvas an Admin lays out and an Operator runs the tool
from (D107 to D113).

- **The screen** is one file, `run.json`, beside the behaviors
  directory (`/var/lib/vacuumcore/run.json` on the target) or given
  with `--run-screen <file>` (the bench's is
  `tools/bench/small-tool/run.json`):
  a grid and a list of objects, each with a type, a place, and a size
  in whole cells. `vc-config` parses it (`parse_run_screen` refuses what is wrong
  in the file itself: keys, the grid, minimum sizes, overlap) and checks
  its names against the tool through a `RunContext`
  (`check_run_screen`), which marks an object whose behavior, recipe,
  reading, or owner has gone; the rest of the screen works. A tool's
  built-in screen (the demo's) is used until a file exists.
- **Objects**: a behavior button, a recipe button, a recipe selector, a
  table of device readings, and a status line for the tool or a system.
  Each is laid out from its own size only.
- **The gateway** keeps the screen (`RunScreenFile`) and saves it at
  Admin (`run_screen.save`). `run.start`, `run.abort`, and `run.retry`,
  at Operator and set per behavior in `access.toml`, are decided as
  `behavior.start`, `behavior.abort`, and `behavior.retry`, then refused
  for anything the saved screen does not have; an abort or a retry only
  for the behavior running or held (D109, D123), or for a system
  behavior held under the tool's run, from the tool's button (D128). A Halt from the Run tab
  is `behavior.halt`, at Service. From there a start is the start of
  Goals 7 and 9.
- **Asked values** of a recipe (D100, D111) come with the start, from a
  table on the object or a window, and are checked in the gateway
  (`vc_config::with_asked` puts them in the asked cells, and the recipe
  check applies the ranges). The log says of each whether the operator
  gave it or it was the default. The Behaviors tab's start opens the
  same window.
- **Readings** are listed per device kind as data in `vc-api`
  (`DeviceKind::readings`, `DeviceStatus::reading`,
  `IoDescription::variables`, D112), so the run screen names no kind.
- **The operator application**: run mode in `run.rs`; edit mode is a
  draft (`run_draft.rs`) with a ribbon across the tab, a panel on the
  right (`run_panel.rs`), and what the tool offers each type
  (`run_edit.rs`); asked values in `asked.rs`; the dot grid shared with
  the Manual tab in `canvas.rs`.
- The cyclic task is not changed.

## Process data (Goal 12)

A behavior records what its devices did while it ran (D130 to D140);
the design is in `docs/goals/goal-12-process-data.md`.

- **The log shape** is a `log` key of a system behavior, beside
  `recipe` (D133): up to 64 variables (`device.reading`, as the run
  screen names them), each with an optional title, a sample period
  (100 ms by default), and a period for while it is Held (1 s). The
  config check turns it into `vc_api::process_data::LogSpec`. The
  Behaviors tab edits it in a system behavior's properties
  (`edit_panel.rs`).
- **In the cyclic task** (D134, D135) each system, after its devices
  have stepped, makes a row when one is due (`vc-system`'s
  `recording.rs`): the time since the run started, the step's counted
  time, the step, the run status (running, Held, ending), the retries,
  and the entries' values, a fixed-size `Copy` value. It is pushed on a
  bounded wait-free ring of its own (`ROW_CAPACITY`); a row that does
  not fit is counted in the snapshot. Nothing is allocated and nothing
  waits.
- **The recorder** is the "data recorder" of the diagram above. The
  ring drain (D114) empties the row ring on its own thread, whether or
  not the window is drawn, and turns the rows and the `started` and
  ending events into messages for a writer thread in `vc-gateway`
  (`recorder.rs`). What the task does not know of a start (who asked,
  the recipe and its values) the gateway hands the drain as it sends
  the start, in a shared book (`process.rs`). The writer writes one
  file per run, `<runs dir>/<system>/<year>/<month>/<run id>.vcrun`
  (D131, D136, `run_file.rs`): a line of JSON with the header, rows of
  fixed width, and a footer with how the run ended, its lost rows, and
  each step's start and counted time; and a line in the month's
  `index.jsonl` as each run starts and ends (D137). When it cannot
  write, rows wait in memory up to a bound and are then counted as
  lost; the run goes on. Below a free-space amount (`[process_data]
  warn_free_gb` in `access.toml`) the status bar says so. Nothing is
  deleted.
- **Reading** is through the gateway: `Gateway::runs` lists the runs
  from the month indexes, rebuilt from the files when one is missing,
  and reads one (`runs.rs`); `run_data.export` (Operator) writes a run
  as CSV and its header and footer as JSON (D140).
- **The Process data subtab** of Datalog (`process_data.rs`) lists the
  runs with filters and draws up to 12 of them (`chart.rs` for the
  data, `chart_view.rs` for the panes and the tray, on `egui_plot`,
  D139): a pane per unit on one time axis, lined up by step or by time,
  each line cut to the minimum and maximum of each pixel column; the
  recipe values that differ between the runs below (D138, D140).
- A record only. Nothing in control reads it.

## System settings and check results (Goal 13)

A system has settings, values an Engineer changes without opening a
behavior, and a behavior can calculate results from its run's rows when
it ends (D141 to D150); the design is in
`docs/goals/goal-13-system-settings-and-check-results.md`.

- **Settings are declared** in the system's behavior file, beside
  `states`: a name, title, type (`float` or `time`), unit, range, and
  default, at most 32 (D141). They are part of the tool's definition,
  saved at Admin with the behaviors (`Edit::Settings`; the Behaviors
  tab's "Declare settings"). A tree reads one as `{ "setting": … }`
  wherever it can read a recipe parameter of that type, in `on_abort`
  and `on_hold` too, checked against the range of every place it is
  bound to (`vc-config`, `ResolvedSetting`).
- **Settings are valued** in `settings.json`, beside the behaviors
  directory, one file for every system, written only by the gateway's
  `settings.save` (Engineer by default) from the Settings window's
  "System settings" (`vc-gateway/src/settings.rs`). A missing value is
  the default; a value out of range or a name not declared stops
  startup. The log entry names each change with its old and new value.
- **In the cyclic task** a system's settings are a fixed array of 32
  numbers (`SettingsTable`) that arrives on the load ring; reading one
  in a tick is an index. A load is refused while that system runs,
  holds, or aborts, so a setting never changes under a run (D142). The
  task starts each system at its settings' defaults.
- **Windows** (D143). A `wait` can carry `window`, a name for the rows
  it covers. While it runs, bits 1 to 4 of a row's `flags` hold the
  window's number, so its first and last rows are exact at any period.
  The run file stays format 1; its header lists the windows by name.
- **Results** (D144 to D147) are a `results` key of a system behavior
  with a `log`: up to 16, each reading one log entry over one window.
  `rate` is the least-squares slope; `flow` is a flow by rate of rise in
  sccm, `V × (dP/dt − leak) / 760 × 60 000 × (273.15 + reference) /
  (273.15 + T)`. A limit is a number or a setting, read when the run
  starts, and kept with the value and its verdict (in limit, out of
  limit, no limit). A result with no value says why. The header has
  each result's spec with every setting and parameter made a number.
- **The recorder calculates them** in its writer thread when a run
  ends, from the rows it kept, in `f64`, as a function of a header and
  rows (`vc-gateway/src/results.rs`), and writes them into the footer
  and the month index's end line. Nothing in the task does.
- **On screen**: Process data's run list counts a run's results and
  marks one out of limit or with no value; with one run selected, a
  table under the chart lists them, and the chart shades each window
  (D148). Datalog's Results subtab (`results_tab.rs`, `trend.rs`) draws
  one result against the date, from the indexes only, with its limits
  as recorded (D149). The Behaviors tab edits windows and results
  (`edit_panel/result_fields.rs`).
- A record only. A result never fails a run, refuses a start, or
  reaches a tree (D135, D144). What fails a check while it runs is a
  gauge threshold in its tree, a setting of its own (D145).

## Editors (Goal 14)

Every editor shares one ribbon, and the Manual tab's drawing is edited
on screen (D151 to D156, D160 to D163); the design is in
`docs/goals/goal-14-editors.md`.

- **The ribbon** (`ribbon.rs`, D152) is one row across the tab while a
  draft is open: Add, the editor's Edit actions, and Draft at the right
  end (the problem count, Preview or Fit, Discard, Save). What cannot
  be used now is greyed with the reason. The Run tab, the Behaviors
  tab, and the layout editor draw theirs from it; an Edit group too
  wide for the window is drawn as icons alone (D161).
- **The Behaviors tab** (D153): Add is three menus, Control, Decorator,
  and Leaf. A kind or Paste is armed and placed at an insert point
  (`editor::places`, drawn by `behaviors.rs`): before, between, or after
  siblings, or in an empty place; Enter takes the default one, and a
  node is dragged onto one. The keys and actions are in
  `behavior_ribbon.rs`; the panel (`edit_panel.rs`) holds only the
  selected node's fields, or the behavior's own.
- **The layout** is `layout.json` (D155): for each system its grid, its
  devices' places (cell, rotation, the side the reading goes), and
  shapes (rectangles, lines, text), each place and shape with an
  optional `note` that is kept and never drawn, in the file's order.
  `vc-config` parses it and checks it with every problem
  (`check_layout`); `cargo xtask layout-json` converts a 0.13
  `layout.toml`, its comments becoming notes. The gateway reads it at
  startup (`LayoutFile`, from `--layout` or beside the behaviors
  directory, a tool's built-in layout or a plain grid until one is
  saved) and saves it at Admin (`layout.save`): checked, written
  through a temporary file, logged, and drawn at once. A save is
  allowed while a behavior runs: the cyclic task never sees the file.
- **The layout editor** (D154, D162, D163): Edit on the Manual tab
  opens a draft of the whole layout (`layout_draft.rs`), with a
  selection per system and undo; each change is checked by
  `check_layout` and refused if it adds a problem. The ribbon and the
  canvas are in `layout_edit.rs`: Add (Line, Rectangle, Text, and a
  Device menu of the devices with no place), moving by whole cells,
  rectangle corners, line vertices with a guide when one is level with
  a neighbour, segments held horizontal or vertical unless Shift is
  held. The panel is `layout_panel.rs`. Icons and readings stay live,
  and a click selects and never commands.
- **The light theme** (D156): its neutral seed is a warm grey,
  `#93918c`.
- The cyclic task is not changed.

## Tool folders and locations (Goal 15)

A tool is one folder, and every file the applications read or write is
worked out once, at startup, and shown (D157 to D159, D164); the
design is in `docs/goals/goal-15-tool-folders-and-files.md`.

- **The tool folder** (D157), `tools/<name>/`, is what ships:
  `tool.toml` (its `name`, `title`, and optionally `bus`, `devices`,
  and extra `catalog` folders, relative to it), the bus and device
  files, `layout.json`, `run.json`, `behaviors/`, and `recipes/`. All
  but `tool.toml` and the bus and device files may be missing. `vc-config`
  parses `tool.toml` (`tool.rs`) and holds the built-in tools, `rie`
  (the demo), `evaporator` (Goal 21), and `test-two-systems`, compiled in
  for the simulator; a
  test fails when a file under one of them is not in the list.
  `tool.toml` is the folder's; `behaviors/tool.json` is the behaviors
  of the tool as an owner.
- **Choosing it** (`vc-host`'s `tool.rs`): `--tool <name>` is a
  built-in tool, `--tool <folder>` one on disk. With none of `--tool`,
  `--config`, or `--devices`: on the simulator `vc-operator` runs
  `rie` and `vc-bench` the 0.13 bench; on the real bus both run
  `/etc/vacuumcore/tool` when it is a folder (or a link to one, which
  is followed), and otherwise start as
  0.13 does. Every 0.13 flag still works and comes first, file by
  file.
- **Station data** (D158), what a station writes, is kept apart from
  the tool folder. A station's file for a behavior owner is used in
  place of the folder's; the run screen and the layout are the
  folder's until one is saved; recipes are copied into an empty
  recipe folder at the first start. On the simulator each tool has its
  own, under `tools/<name>/` in the per-user config and data
  directories; on the real bus a station is one tool and nothing moved
  from 0.13. Users and access are the station's, for every tool. A
  start from flags alone keeps the 0.13 places. Files 0.13 left on the
  simulator are named, never moved or read.
- **The station file** (D164), `station.json` beside the behaviors
  directory, holds the recipe folder a station chose.
- **`Locations`** (`locations.rs`, D159) is every location resolved
  once from the arguments, the tool folder, and the station file: for
  each, where it is (a path, a built-in file, or nothing) and why (a
  flag by name, the tool folder, built in, the station, a setting, the
  default). Startup, the gateway, and the screens take paths from it,
  never working one out of the arguments themselves, so what is shown
  is what is used. The recipe folder is the one location changed while
  the application runs (`Locations::choose_recipes`).
- **The Files table** (`vc-host`'s `files.rs`): a row per location,
  with its state read from disk (missing, saved, the number of files,
  writable or read-only, the free space for process data, the behavior
  owners that differ from the tool folder's). The operator's Files
  section of Settings draws it, read off the UI thread, with Copy for
  each path and Change… on the Recipes row at Admin; `--where`, in
  both applications, prints it and exits before any bus is opened.
- Nothing here reaches the cyclic task or changes what a file holds.

## Device documents (Goal 16)

How a device kind works is written once, in `docs/devices/<kind>.md`, and
what a tool has in `docs/tools/<name>.md` (D166 to D171). Both are built
by `cargo xtask device-docs` and kept in the repository; nothing in the
applications reads them, and nothing is added to the cyclic task.

```
code tables ─────────────┐
<kind>.scenarios.toml ──→ step() ──→ timelines ─┐
<kind>.toml (authored) ──────────────────────────┼──→ <kind>.md
template (in vc-devdoc) ─────────────────────────┘

a tool folder ──→ vc-config, as at startup ──→ docs/tools/<name>.md
```

- **Facts** come from the tables the code itself reads: `DeviceKind::ALL`,
  its states, faults, commands, and readings in `vc-api`, and its
  device-file keys in `vc-config`, which the parser uses. A new kind does
  not compile until it is listed.
- **Behaviour** is recorded: named scenarios are run through the kind's
  real `step` every 10 ms of bus time, with no bus and no simulator. An
  adapter in `vc-devdoc` does what the cyclic task's arm for the kind
  does, All off included; the two are compared by hand.
- **Intent** is authored in a fixed shape: a line for each fact, and the
  kind's assumptions, each with a source and what checks it, or "not
  checked" and why. The user approves them; a change needs it again.
- **A tool sheet** is built from the tool folder alone, by the code that
  loads it at startup.
- The same code gives the same bytes, so `--check` compares. It is part
  of `cargo xtask ci`, and names what is stale, missing, or not approved.

## Serial instruments (Goal 17)

An instrument on an RS-485 line, such as a temperature controller, is
polled by Modbus RTU through a serial terminal, the EL6021, in the cyclic
task (D176). There is no second thread and no serial port on the host.

```
device ── signals ── image ── Ports ── Port ──── Master      one request at a time
                              (vc-io)  (vc-serial)  Handshake   22 bytes each way
                                                      │
                                       image: ctrl, out.*, status, in.*
                                                      │
                                                   EL6021 ══ RS-485 ══ instruments
```

- **A register is a signal.** `catalog/omron/e5cc.toml` says what an
  instrument type is asked for and which part of it is which signal; the
  bus file puts one on a port with an address. From there on it is a signal
  of the image, `tc_chuck.pv`, and devices, interlocks, sheets, and the raw
  panel treat it as any other. Nothing after the port knows Modbus, and no
  code names an instrument type but the simulator's model of it.
- **A value may take two registers** (D229). A 32-bit floating point one is held
  in the image as whole steps, is written in one request, and is not taken when
  it is no number. A register whose number stands for a state gives one-bit
  signals (`equals`).
- **A register is not an output** (D177). It is what the instrument was
  last told, and stands when the line is cut, the bus is lost, or the
  program ends. What must be off is switched by a real output, a device of
  its own: a heater is a contactor and a temperature controller, tied by
  interlocks.
- **Late is not valid.** Each read has a `stale` signal, on when there has
  been no good answer for `stale_ms`, and every input of that read has it
  among its faults, as has one whose fault signal is in that read. So a silent instrument is an invalid input, which
  devices and interlocks already handle. It is also `lost`, tried once a
  second, and logged when it goes and when it is back.
- **What is asked next** is decided in `vc-serial`'s `Master` (D185): the
  set-up of an instrument that is new or back; a new value for an output;
  an instrument's first read once it has waited half its stale limit; then
  the slower reads and the repeats of what was written, each in its turn.
  One request takes about 100 ms, so three E5CCs fit on a line with the
  default limit of 1 s, on the simulator.
- **What starting and stopping sends.** At the start, and after a lost bus,
  every output register is sent its safe value, so an instrument left
  running is told to stop. One with `at_start = "adopt"` is asked for its
  own value instead and is left alone when the program ends (D184); no kind
  uses it yet.
- **The terminal's settings are checked, not written** (D179). Its stored
  baud rate, data frame, and duplex are read before the cyclic thread
  starts, and a difference stops startup, naming both and the command that sets it.
- **Bounded work.** `Ports::receive` and `Ports::send` allocate and wait for
  nothing: at most 22 bytes each way and one step of one request for each
  port in a cycle.
- **The simulator** has the terminal's side of the handshake, the time bytes
  take, an E5CC with a heater, and each way an instrument can fail
  (`--sim-instrument`), so the port's own code runs in every test.

`vc-serial` has no I/O and knows no bus file: it is given bytes and bus
time. `vc-io`'s `Ports` ties it to the image, and `vc-config` reads both
files. Another framing, Modbus ASCII for one, would be a second frame in
`vc-serial`.

## The simulator (Goal 18)

`vc-sim` is a backend like the real bus's, with a model of a plant behind
its terminals: chambers, valves, pumps, MFCs, an RF generator and its match,
serial instruments. The bus file's `[sim]` entries say what a tool has; `--sim-list`
prints it, with every fault each part can have and what is left out. It
knows the bus and nothing of devices (D186 to D191).

```
                     one cycle of `receive`
faults at a time ─┐
handle ── ring ───┴► actuation ──► physics ──► sensing ──► image
  ▲                  valves,       pressures   every input
  │                  pumps, MFCs
  └─ triple buffer ◄── the plant as it is, and the faults in force
```

- **Three layers** (D187). Actuation moves what the outputs drive; physics
  steps the chambers from where those things *are*; sensing writes the
  inputs, and nothing else does. So a valve that sticks and a switch that
  fails are different faults, and a wrong reading never changes the plant:
  gas follows an MFC's real flow, not what it reads (D190), and reflected
  power where a match's capacitors are (Goal 19) and whether the plasma is
  lit (Goal 20). A chamber is pumped by a turbo or by a cryo pump; the room
  inside a cryo pump can be a pressure of its own, joined to the chamber by the
  high-vacuum valve and to the foreline by its regeneration valve (Goal 21,
  D213). A serial port,
  with its instruments and heater, takes its whole step in sensing.
- **Faults are data** (D188). `FAULTS` in `fault.rs` has every fault with its
  model, layer, unit, range, and one line of what it does. A fault is a
  target, a kind, and at most one value, and is refused when the table does
  not allow it, never clamped. Cleared, a model goes on by its healthy rule
  from where it is. At most 32 are in force at once.
- **How one is set.** `--sim-fault <target>:<fault>[=<value>][@<seconds>]`,
  or `[[sim.fault]]` in the bus file, from the start or at a bus time; or
  while it runs, through the handle. The older `--sim-force`, `--sim-gas`,
  and `--sim-instrument` set entries of the same table.
- **The link** (D191). `vc_sim::link` gives the simulator and a `SimHandle`:
  commands go in on a wait-free ring, taken at the start of a cycle, and the
  plant's true values come out each cycle. `open_backend` gives the handle to
  the application with the `sim` backend and none with the real bus.
  Nothing in control is given it.
- **Gas paths** (Goal 22). The physics joins volumes, each with one pressure:
  a chamber, its foreline, and the room in a cryo pump that has one. What joins
  them is written into the model, not into the bus file. The description names
  each way gas takes, by its two ends and the parts it goes through, and the
  snapshot has its flow in Torr·l/s and its speed in l/s, from the step that
  moved the pressures. A turbo is a speed between two volumes and holds no gas:
  there is no pressure at its exhaust behind a shut foreline valve, no gas
  flows back through it, and a high pressure does not slow it. A foreline has no
  leak.
- **Real time and repeatable.** It runs inside the cyclic task, so nothing in
  a cycle allocates or waits. It has no clock: the same faults at the same
  times give the same run, cycle for cycle. `sim_cost`, an example of
  `vc-rt`, measures it; it is to stay under 10 µs a cycle on the demo tool and
  on the evaporator.

### Its window (Goal 22)

`vc-simview` draws the plant in a second window of both applications, with the
simulator only, for a person who does not know the project (D217 to D220).

```
 SimHandle ───────────────┐
 PaceHandle ──────────────┤► vc-simview ──► what a person did ──► the application
 names, readings ─────────┘                                       │
 (from the application, to read)                  Gateway::sim_event ─► log, kind `sim`
```

- **The wall.** The crate depends on egui, `vc-sim`, and `vc-theme`. It is given
  no gateway and no session, so it cannot command the tool. What it did it
  tells the application, which writes the log.
- **The drawing** comes from the simulator's description by fixed rules, a tab
  for each system (D218): no file, and nothing to lay out. Beside how each part
  actually is stands what the tool reads of it. The window computes no physics
  and does not say that a reading is wrong. A gas line has its flow and an arrow
  the way it goes. What is not simulated is always listed.
- **Faults** (D219) are the rows of the table, set and cleared by a click; an
  input that nothing simulates can be forced. Anyone at the station may: it is
  no command of the tool.
- **Pause and step** (D220). `vc_io::pace` makes the two ends of a pace, a few
  atomics. `open_backend` gives one with the simulator only, and `spawn_paced`
  then runs a loop of its own, `run_paced`: at a deadline it either runs a cycle
  or lets it go by. The task does not know of it, so a run with pauses is the
  run without, cycle for cycle. Commands wait meanwhile, All off
  too, and both applications say so. The next cycle takes them all at once, so
  an All off in a pause refuses the commands sent after it in the same pause too. The loop of the real bus, `run`, has no
  pace. What still goes by the wall clock is listed in the goal's document.

A run on it shows the logic against the model and not the hardware. What the
demo tool does with seven faults is in `crates/vc-gateway/tests/demo_faults.rs`.

## Trials (Goal 23)

`vc-trials` runs a tool's behaviors on the simulator with something broken, and
says with nobody reading whether each run did what is wanted (D221 to D226). One
**trial** is a behavior, a fault, and the cycle it is set in. A **cell** is a behavior
against one fault with one value, at every point of the behavior.

```
 tools/<tool>/ ──► Bench ──► reference: the behavior with no fault
  trials.toml        │            │ its points; a copy of the task at each
  behaviors/*.json   │            ▼
                     │       trial: the copy, one fault, to 30 s after the end
                     ▼            │ events, the tool's snapshot, the plant's
                   Judge ◄────────┘
                     │ a class for each point of each cell
                     ▼
     docs/trials/<tool>.md, built      <tool>.approved, by the user alone
```

- **The real task, with no thread.** A trial steps `CyclicTask` on `SimBackend`, as
  the cyclic thread does, and nothing paces it. It has no gateway, so no
  access level and no file; the interlocks are in the task and act as ever. No clock
  is read, so a trial is a function of the tool's files, the fault, and the cycle.
- **A copy, and not a new start.** The reference is run, and the whole task is
  copied at each of its points, simulator and all. For this the control crates can
  be copied (`CyclicTask::copy`), which allocates and is never done in a cycle.
- **What is wanted is written down** (D222), and approved by the user:
  *hazards* in `trials.toml`, conditions on the plant's true values that must not hold;
  *definitions* in the behavior files, what a state means; and *rest*, what a behavior
  leaves when it fails. The task reads none of them.
- **Asked of the plant.** `Actuals` finds the true value behind a device, and
  `on_plant.rs` turns a condition as the tool sees it, `v_gate` is `open`, into a test
  of that value. What no true value answers is asked of the reading, and listed.
- **Six classes** (D223), the worst first: Hang; Detected, with a hazard; Detected, not
  at rest; Silent, which is wrong with nothing noticed; Detected, at rest; Masked. The
  last two pass. A cell has the class of its worst point. What the run with no fault
  gets wrong too is its own finding and is left out of the trials held against it, so
  a wrong reference makes its cells look better than they are.
- **The document** has the failing cells first, each with a timeline. It is
  the same bytes each time on Linux. A failing cell can be approved: it is then a
  finding the user has seen, and the check fails when it changes either way.
- **Which files** (D226). The tool folder's, so that a verdict depends on no
  machine; with `--as-started`, those an application would start with. `load_trials`
  in `vc-host` reads both, for `xtask` and for a replay.
- **A replay** (D226). `vc-operator --replay '<cell>'` runs the trial to one cycle before
  its fault, before the cyclic thread starts. The thread then goes on with that
  task (`spawn_opened` in `vc-rt`), paused, with the fault among the simulator's faults
  to come. It is on the simulator only, and keeps what it saves in a folder that is
  taken away at the end.

**The wall.** `vc-trials` depends on the control crates, and nothing in `vc-rt`,
`vc-system`, or `vc-gateway` depends on it or is given the plant. It can reach no
real bus. A pass shows the logic against the model: it is not proof of the
hardware and not a safety case. Four faults were made by hand on the bench and went as
their trials say (`docs/target-setup.md`, "Faults by hand against their trials"),
which speaks for the tool's logic and not for the model of a plant.

## Workspace

```
apps/
  vc-bench/        egui bench and diagnostic panel            (Goal 1)
  vc-operator/     the operator application, egui             (Goal 4)
  vacuumcored/     the headless service                       (planned)
crates/
  vc-igh-sys/      raw FFI to libethercat (ecrt.h)            (Goal 1)
  vc-ethercat/     safe wrapper, terminal definitions, domain (Goal 1)
  vc-host/         startup shared by the applications         (Goal 4)
                   + tool folders, locations, the Files table (Goal 15)
                   + loading a tool's trials, and a replay    (Goal 23)
  vc-panel/        the raw I/O and device panel               (Goal 4)
  vc-config/       terminal catalogue, bus file, resolved bus (Goal 2)
                   + instrument files, ports                 (Goal 17)
  vc-io/           process image, I/O backend trait           (Goal 1)
                   + the simulator's pace                    (Goal 22)
  vc-sim/          the simulated backend and its plant        (Goals 1, 18)
  vc-simview/      the simulator window                       (Goal 22)
  vc-rt/           cyclic task, RT thread setup, statistics  (Goal 1)
  vc-api/          command and snapshot types shared with UIs (Goal 1, grows each goal)
                   + the command registry                     (Goal 5)
  vc-gateway/      sessions, access levels, command log       (Goal 5)
                   + the behavior and recipe libraries        (Goals 7, 9)
                   + the run screen, run.start                (Goal 10)
                   + run.abort and run.retry                  (Goal 11)
                   + the process data recorder, runs          (Goal 12)
                   + settings.save, results                   (Goal 13)
                   + the layout file, layout.save             (Goal 14)
  vc-device/       device state machines, no I/O              (Goal 3)
  vc-serial/       serial ports: the handshake, Modbus RTU    (Goal 17)
  vc-devdoc/       device documents and tool sheets           (Goal 16)
  vc-trials/       the trials: runner, judge, document        (Goal 23)
  vc-theme/        design tokens, theme files, egui styling   (Goal 4)
  vc-bt/           behavior tree engine                       (Goal 7)
  vc-system/       systems and the tool at run time           (Goal 7)
tools/             a folder per tool, each with tool.toml   (Goal 15)
  rie/             the demo tool: bus, devices, layout.json
                   (Goal 14), behaviors/, recipes/ (Goal 9),
                   run.json (Goal 10)
  evaporator/      an evaporator after the SJ-26             (Goal 21)
  test-two-systems/ a test fixture with two systems          (Goal 9)
  bench/           the bench: bus.toml, devices.toml, the
                   bus-*.toml variants of Goal 2, and a folder
                   per set-up (gauge, turbo, interlocks, mfc,
                   rf, apc, small-tool, heater, trials, …)
docs/examples/     the access example
docs/devices/      a document per device kind, built          (Goal 16)
docs/tools/        a sheet per tool folder, built             (Goal 16)
docs/trials/       a document per tool of its trials, built, and
                   what the user approved of it               (Goal 23)
xtask/             cargo xtask ci; layout-json, the 0.13 layout
                   converter                                  (Goal 14);
                   device-docs                                (Goal 16);
                   trials                                     (Goal 23)
```

`configs/` became `tools/` in 0.15.0 (D157); older documents name the
old places.

## Two GUIs

`vc-bench` is a bench and diagnostic tool: it shows raw I/O and, from Goal
3, a plain list of devices; from Goal 7, a row per system with its mode,
state, and behavior, and Start and Stop (Abort, Retry, and Halt from
Goal 11), but no tree canvas; from Goal 9,
the recipe and step a system runs, though it starts no recipe. `vc-operator` (Goal 4) is the operator
application: Run, Manual, Behaviors (Goal 7), Recipe, Alarms, Datalog, and
Maintenance tabs, with the Manual tab a graphic of the tool, laid out
by an Admin in its own edit mode (Goal 14, D154), and the
Behaviors tab a graphic of each behavior tree, watched as it runs and
edited in place (D84, D85). The Recipe tab (Goal 9) lists the recipes and
edits one as a table of run parameters and a table of steps (D105). The
Run tab (Goal 10) is a canvas of buttons, tables, and status lines that
an Admin lays out in an edit mode and an Operator runs the tool from
(D107 to D113); `vc-bench` has no run screen. It is drawn entirely from a theme (D30): code names
semantic tokens, and a JSON theme says what each token is. Both host the cyclic task in-process until the service split and
both use only the command queue and snapshot types from `vc-api`. At the service split
that boundary moves onto a socket, the cyclic task moves into
`vacuumcored`, and both become clients with no change to their panels.

On the simulator both open its window too, with the Simulator button or
`--sim-window` ([The simulator](#its-window-goal-22)), and `vc-operator` opens it on a
trial with `--replay` ([Trials](#trials-goal-23)). It is a window of the
same process, not a third application, and on the real bus there is no
button and the flag is refused.
