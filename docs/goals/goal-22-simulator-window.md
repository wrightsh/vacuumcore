# Goal 22 — The simulator window

Status: current. Written 2026-12-27 from the sketch in `ROADMAP.md` ("The
simulator window") and the user's answers of the same day. Every row of "To
settle" is accepted. The decisions are D217 to D220.

Written against the repository at 0.16.0 with Goal 21 done to step 21.9
and the documents of 21.10 (merged as PR #176).

## Where this stands (for whoever picks it up)

- Goal 18 ends where this begins. `vc_sim::link` gives a `SimHandle`
  (`crates/vc-sim/src/link.rs`): commands in, the plant snapshot out, and
  the description of what is modelled. `open_backend` gives it to both
  applications with the `sim` backend, and each keeps it as `_sim` and
  draws nothing from it.
- `--sim-list` (`crates/vc-host/src/sim_list.rs`) already prints the
  description with the device beside each signal. The window is that
  list, drawn, alive, and clickable.
- This is the second of four goals with one aim (Goal 18, "The aim").
  Trials and state definitions come after it, and are sketches in
  `ROADMAP.md`. The trials goal replays a failing cell in this window, so
  read its sketch before changing the scope here.
- Its version, 0.22.0, waits for 0.17.0 to 0.21.0, as Goal 21's does.

## Why

The simulator can now have a leak, a stuck valve, or a dead gauge while
the tool runs, and it knows the true pressure behind a gauge that lies.
Today both are reached only by a flag typed before the start and a test
that reads the snapshot. A person who does not know the project cannot
see what is simulated, what is not, or why the tool did what it did.

The window is for that person. It shows the plant, not the tool: what is
there, how it really is, what each sensor says of it, and what goes wrong
when asked.

## Outcome

1. **A second window, on the simulator only,** in `vc-operator` and in
   `vc-bench`, drawn by one crate, `vc-simview`. On the real bus there is
   no handle, so no window, no button, and nothing to click.
2. **The plant as a diagram,** made from the description alone: each
   chamber as a box with its gas lines, valves, pumps, and gauges around
   it. No file is written for it, and every tool folder gets one.
3. **Truth beside reading.** Each part shows its true value and, beside
   it, what its sensor reads: the chamber's pressure beside the gauge, a
   valve's position beside its switches.
4. **What is not simulated, in plain words:** the lines of
   `NOT_MODELLED`, the outputs that nothing follows, and the inputs that
   nothing writes.
5. **A fault by clicking the part.** The part's faults come from the
   table, each with its line of what it does, its unit, and its range.
   The faults in force are listed and can be cleared, one or all.
6. **A line in the command log** for every fault set or cleared, of a
   kind of its own, so that a recorded run can be explained.
7. **Pause and step.** The cyclic thread can stand still between two
   cycles and take one cycle or a number of them, on the simulator only.

## Not in this goal

- **Faster than real time.** The trials goal runs with no pacing and no
  window. Here a cycle takes a cycle's time, or does not run.
- **Trials, hazards, verdicts, and the replay of a failing cell.** This
  goal leaves what a replay needs: a fault at a bus time (Goal 18's flag)
  and a pause.
- **Any command to the tool.** The window opens no valve and starts no
  behavior. The tool is commanded from its own screens, in the window
  beside it, through the gateway as always.
- **Changing the plant.** A chamber's volume, a pump's speed, and a travel
  time stay the bus file's. A fault with a value is the only number a
  person sets.
- **A saved set of faults,** a script of them, or a fault at a time set
  from the window. `--sim-fault …@<seconds>` and `[[sim.fault]]` stay the
  way to have a fault at a known moment.
- **A chart of true values over time.** A run file holds readings (Goal
  12); truth is shown as it is now.
- **A layout a person draws.** Parts are placed by rule. Nothing is
  dragged, and nothing is saved.
- **New models, new faults.** The table is Goal 18's, with what Goals 19
  to 21 added. A fault the window shows to be missing is a note for a
  later change.
- **The service split.** After it the window can be a program of its own;
  how the handle crosses a process boundary is that goal's (Q4).
- **A fault on the real bus.** Nothing here is reachable from the
  EtherCAT backend.

The simulator is a model for testing sequencing and equipment
protection. What a person sees pass in this window shows the logic
against the model, not the hardware, and nothing here is a safety case
(AGENTS.md, safety rules).

## What is there today

- **The handle.** `SimHandle::description()`, `plant()`, and `send()`.
  A command is checked against the fault table by the handle and refused
  with the reason; only a fault with no free slot (32) is found out by
  the simulator, and the snapshot counts those.
- **The description.** `PlantDescription`: every part with its kind, its
  target as the bus file names it, a line of details, what it follows
  (each with a role, such as "roughed by" or "fed by"), the inputs it
  writes, its faults, and where its true values are in the snapshot.
  Then the outputs that nothing follows, the inputs that nothing writes,
  and the faults of the bus and of the whole plant.
- **Names.** `vc-sim` names signals and never a device (D188).
  `sim_list.rs` looks the device up outside, and prints
  `do.ch1 (chamber.v_rough)`.
- **Faults at a time** are a list inside the simulator. One that is not
  due yet is in no snapshot.
- **The cyclic thread** (`crates/vc-rt/src/runner.rs`, `run`) sleeps to a
  grid of deadlines and runs one cycle at each. It has no pause.
- **Bus time on the simulator** is counted from cycles
  (`SimBackend::bus_time`), with no clock. So a cycle that does not run
  takes no bus time.
- **The command log** has the kinds `command`, `step`, `session`,
  `policy`, `behavior`, `trip`, `instrument`, `shutdown`, and `lost`.
  `vc-sim` logs nothing (D191).
- **Windows.** Each application has one. Pop-out windows were dropped in
  Goal 4 because the target has one screen (D49); the simulator runs on a
  development machine, which is not so bound.
- **Themes.** `vc-operator` is drawn from theme tokens. `vc-bench` and
  its panel are not.

## Design for this goal

### Where things live

```
crates/vc-simview   new: the window. Depends on egui, vc-sim, and
                    vc-theme. Not on vc-gateway, vc-api, or vc-rt
crates/vc-sim       + what the drawing needs in the description (which
                      part a part belongs to). Nothing in a cycle changes
crates/vc-io        + the pace: the two ends of a few atomics
crates/vc-rt        + a paced loop with pause and step, used only when
                      the backend is the simulator
crates/vc-host      + open_backend gives the pace with the handle, and
                      the faults still to come; `--sim-window`; the
                      names of sim_list.rs, for the window too
crates/vc-gateway   + the log's kind `sim`, and a method that writes one
crates/vc-theme     + the tokens below
apps/               each opens the window and gives it names, readings,
                    and the log
```

No new dependency outside the workspace.

### Words

| Word | Meaning |
|---|---|
| Part | One part of the plant, as the description lists it |
| Truth | A value of the plant as it is (Goal 18) |
| Reading | What the tool's own screens show of an input, in their words and units |
| Fault in force | A fault the snapshot lists, with the cycle it began |
| Fault to come | A fault given with a time that has not been reached |
| Pace | Whether the cyclic thread runs, stands still, or takes a number of cycles |

### The wall

The window is given three things and no more:

1. **The handle.** It reads the description and the plant, and sends
   faults.
2. **Names and readings, each frame, to read only.** For a signal: the
   device that has it, and for an input what the tool reads from it, as
   text. The application makes these from the device file and from the
   tool's snapshot, with the texts the panel already has. `vc-simview`
   knows no device kind and holds no client.
3. **A place to report what it did:** fault set, fault cleared, paused,
   resumed. The application writes these to the log.

It is given no gateway and no session, so it cannot command the tool
even by mistake. Nothing in `vc-rt`, `vc-system`, or `vc-gateway` is
given the handle or the snapshot, as before.

### The drawing

Made each frame from the description, by these rules. The same tool
gives the same picture.

- **One tab for each system** that has a part (asked for by the user), and
  one for the parts of none.
- **One block for each chamber,** in the description's order, from the
  top down. The chamber is a box with its name, its true pressure, and
  the gas entering it.
- **Gas lines to the left,** one row each: the MFC, where a link drives
  the line, then its valve, then the box.
- **The vent valve to the right.**
- **The pumping path below:** the throttle valve if there is one; the
  gate valve; the turbo or the cryo pump; the foreline valve; the
  foreline, with its true pressure. The roughing valve goes from the box
  to the foreline beside them. The pump behind the foreline is drawn as
  a fixed mark, since it is no part of its own (`pump_off` is the
  chamber's fault).
- **A cryo pump with a room inside** shows that room's pressure, its
  purge valve, and its regeneration valve to the foreline (D213).
- **RF** is drawn at the box it lights: generator, match with its two
  capacitors, plasma. A generator with no plasma has no chamber in the
  description and goes with the other parts.
- **Gauges** sit on what they measure, the box or the foreline, each as a
  reading beside the truth.
- **Other parts,** in a strip below, by kind and under the headings
  `--sim-list` uses: Geneva indexers, rotation drives, contactors, serial
  instruments, other actuators, inputs that follow an output.
- **The whole tool,** in a bar at the top: the bus and the air, each a
  part that can be clicked, the pace, and the bus time.
- **Not simulated,** a panel that is open at first: the lines of
  `NOT_MODELLED` as they are written, then "Outputs that nothing
  follows" and "Inputs that nothing writes" with their names. The
  hydrogen valve of the demo is found there. An input there can be clicked
  and forced (row 21): the evaporator's `door_closed` is no part of the
  plant, and a person has to be able to open the door.
- A part is drawn once. A kind with no symbol of its own is a plain box
  with its kind and name, so a new model is on screen before anyone
  draws it.
- The picture is dragged to move it and scrolled to zoom, about the
  pointer. Fit, which it starts with, shows all of it, and Full size is
  a zoom of 1. No part is moved by hand.

For the rules to work the description must say which part a part
belongs to: a gauge and a gas line their chamber, an MFC its line, a
capacitor its match. Some of this is in `follows` today and some is
known only inside `describe`. Step 22.2 adds one field to `Part` for
it. `--sim-list` prints what it printed.

### A part, drawn

- **Its name** is the device that has its target's signal, with the
  system: `chamber.v_rough`. Its signal is beneath, small: `do.ch1`. A
  part no device has is named by its signal. A chamber is headed by the
  system of its gauge's device.
- **Its look follows the truth.** A valve is filled while it is off its
  seat, which is when it conducts (D187), and shows its position while
  it travels. A pump shows its speed. A line that carries gas is drawn
  as carrying it.
- **Truth and reading, side by side, labelled "actual" and "tool reads".** The
  truth has the unit the description gives it. The reading is the
  tool's: `3.0e-5 Torr` for a gauge, `on` or `off` for a switch, and the
  raw value beside it. A part with no sensor says "no sensor": the
  demo's vent, foreline, and oxygen valves.
- **No verdict.** The window does not say that a reading is wrong. It
  puts the two values where they can be compared, and marks a part that
  has a fault in force. Whether a difference matters is the trials
  goal's.
- **A mark for each fault in force,** in the colour of its layer:
  actuation, physics, or sensing. A sensing fault is marked at the
  reading, not at the part.

### Faults

A click selects a part, and a panel on the right holds it, as in the
editors:

- its name, kind, and the description's line of details;
- its true values and its readings;
- **its faults,** each with its title, its one line of what it does, its
  layer, and, where it takes a value, a field with the unit and the
  range. Set, or Clear when it is in force;
- **its inputs,** each with the sensing faults it takes, and `force`
  with the raw range of that input;
- for a serial instrument, **Power cycle**.

Everything comes from the table. The window has no list of faults of
its own, so a new row is on screen with no change here.

- A value out of range is refused by the handle, and the field shows the
  reason it gives. Nothing is clamped.
- A fault sent is in force from the next cycle. The panel shows it as in
  force when the snapshot does, not when the button is pressed.
- A fault for which no slot is free: the snapshot's count rises, and the
  window says that it was not set and why.

**Faults in force,** a list that is always on screen: the part, the
fault, its value, the bus time it began, and Clear; and Clear all. A
fault set from the command line or the bus file is in the list like any
other and can be cleared.

**Faults to come,** beneath it: those given with a time that has not
been reached, with the time. `open_backend` knows them and hands the
list over. They are shown and not edited.

**In the tool's own window.** The status bar says `sim` today. It also
says how many faults are in force, and "paused", whether or not the
simulator window is open, so that nobody takes a faulted or stopped
simulator for a healthy one. Closing the simulator window clears
nothing.

### The command log

A new kind, `sim`. One line each for:

| Event | When | Carries |
|---|---|---|
| `set` | A person sets a fault in the window | target, device, fault, value, cycle |
| `cleared` | A person clears one | the same |
| `cleared_all` | Clear all | how many, cycle |
| `power_cycle` | An instrument is turned off and on | instrument, cycle |
| `refused` | A fault was sent and logged as set, and found no slot (added in step 22.6: the log would else say that it is in force) | how many, cycle |
| `at_start` | Once at startup, for each fault of the command line and the bus file | target, device, fault, value, and `after_s` where it has one |
| `paused`, `resumed`, `stepped` | The pace changes | cycle, and for `stepped` how many |

```json
{"time":"…","source":"vc-operator","kind":"sim","event":"set",
 "target":"ai.ch1.value","device":"chamber.g_chamber","fault":"leak",
 "value":5.0,"cycle":15012,"user":"process"}
```

- The target is written as `--sim-fault` takes it, so a line can be
  typed back as a flag.
- `cycle` is the first cycle the fault can be in force: the latest
  snapshot's, plus one.
- `user` is whoever is logged in at the station, or nobody. It is a
  record, not a check: see "Who may set a fault".
- A line is written when the fault is sent, so it does not wait for a
  window to be drawn (D114). A fault to come has its `at_start` line,
  which says when; no second line is written when it comes due.
- The line is written by the application through one new method of the
  gateway that only writes. It is no command: it has no id in the
  registry, no level, and no outcome.
- The Datalog tab shows the kind like any other, and can filter on it.
- On the real bus the kind is never written.

### Who may set a fault

Anyone at the station, logged in or not. A fault is no command of the
tool, it exists only on the simulator, and the window is for a person
who has no account. The log says who was logged in.

### Pause and step

**What it is.** The cyclic thread keeps its grid of deadlines. Paused,
it wakes at each and runs no cycle. Step runs a given number of cycles,
one at each deadline, and then stands still again.

- **Bus time stands still,** since the simulator counts it from cycles.
  A device's timeout, a behavior's `wait`, a valve's travel, and a fault
  to come all wait with it. A run is the same, cycle for cycle, with
  pauses in it or without.
- **A fault sent while paused** is in force in the first cycle that
  runs. So a person can pause, set a fault, and step one cycle to see
  what it does first.
- **Controls,** in the bar at the top: Pause or Resume; Step 1 cycle,
  10 cycles, 1 s. A step of 1 s takes one second.
- **Closing and signals come first.** A stop while paused runs the
  shutdown cycles, and every output is off, as on every exit path.
- **Commands wait.** Paused, the task takes nothing from its queue, so a
  command sent from the tool's window, All off among them, acts in the
  first cycle that runs. The queue holds 64, and one more is refused as
  it is today. Both windows say "paused" for this reason.

**Where it is.** `vc-rt` gets a second loop, used only when
`open_backend` gave a pace, which it does only with the `sim` backend.
The loop of the real bus is the one it is today, unchanged to the line.
The pace is a few atomics between the loop and a `PaceHandle`; a paused
deadline allocates nothing and waits for nothing.

- A paused deadline is no overrun and is left out of the timing
  statistics.
- The task itself is not changed. It does not know that it was paused.

**What still runs on the wall clock** (checked in step 22.7):

| What | In a pause |
|---|---|
| The log's times | A gap; the `paused` and `resumed` lines explain it |
| An event's date (the ring drain, D114) | Right. The drain takes an event within about 10 ms of its cycle, and goes on in a pause, so one from just before it is not dated late. A test has a pause of 0.5 s between two events |
| A run file's rows, a step's times, the chart | They count bus time (`t_ms`), so a pause is not in them. A run's start is wall time, so what follows a pause is earlier there than in the log |
| The idle logout | It counts on. Work in the simulator window now keeps the session: before, a person who only stepped a run there was logged out of the tool |
| A saved behavior | It is swapped in between two cycles, so it waits for the next one that runs |
| The screens | They show the last cycle, and none takes an old snapshot for a stopped task |

### Opening it

- A button in the status bar, shown only on the simulator, opens and
  closes it. `--sim-window` opens it at the start; on the real bus the
  flag is refused by name.
- It is a native window of its own, through egui's viewports. Where a
  window system gives only one, egui draws it inside the first; step
  22.3 checks that on the development machines in use.
- `vc-operator` draws it from the theme in use. `vc-bench` is not
  themed, and draws it from the built-in light theme.

### Keys

By the editors' rules (AGENTS.md, "Editors"): keys act only when no field has the
keyboard and no menu is open. Space pauses and resumes. Esc clears the
selection. Nothing uses Alt.

### Theme tokens

New, each in `tokens.rs`, both built-in themes, and the Goal 4
document's table, in one commit (AGENTS.md). The canvas, its lines, and
a part's states use the `viewport` tokens there are.

| Token | For | Default |
|---|---|---|
| `color.sim.truth` | A true value | `{text.primary}` |
| `color.sim.reading` | A reading beside it | `{text.secondary}` |
| `color.sim.actuation` | The mark of an actuation fault | `{log.denied}` light, `{warning.text}` dark |
| `color.sim.physics` | The mark of a physics fault | `{error.text}` |
| `color.sim.sensing` | The mark of a sensing fault | `{accent.700}` light, `{accent.300}` dark |
| `color.sim.flow` | A line that carries gas or power | `{viewport.device.active}` |
| `color.sim.not_modelled` | The panel of what is not simulated | `{text.secondary}` |
| `size.sim_part` | A part's symbol | as `size.device_icon` |
| `size.sim_panel_width` | The panel on the right | 340, for a line of the fault table |

The text colours join the 4.5:1 checks. A layer's mark is never told by
colour alone: it carries the layer's first letter. `cargo xtask ci`
checks `crates/vc-simview` for colour constructors and numeric sizes as
it checks `apps/vc-operator`.

### Files that change

- No device, behavior, recipe, layout, run, or bus file changes, and
  none gains a key.
- The command log gains the kind `sim`. A reader of 0.21 that meets it
  shows a line it does not know.
- Nothing new is written to a tool folder or to station data. The
  window keeps no settings.

### Tests

- **The drawing,** for `tools/rie` and `tools/evaporator`, with
  `egui_kittest` by accessible label: every part of the description is
  on screen once, under its device's name; every line of `NOT_MODELLED`,
  every unused output, and every fixed input is there. One test walks
  `PartKind` and lists the kinds that have only the plain box.
- **Truth and reading:** with the chamber gauge `dead`, the box shows
  the true pressure and the gauge its lowest; with a roughing valve
  `stuck`, the valve shows shut and its output is on.
- **Faults:** each row of the table that the demo or the evaporator has
  is offered on its part and nowhere else; set from the panel, it is in
  the snapshot the next cycle and in the list; cleared, it is gone. A
  value out of range shows the handle's reason. A thirty-third fault
  says that it was not set.
- **The log:** one line for each event of the table above, with its
  cycle; `at_start` for a flag and for a bus file's entry; none of them
  with the window never drawn.
- **Pause:** a run of the demo's `pump_down` with pauses and steps in it
  gives the same plant snapshots, cycle for cycle, as one without; a
  stop while paused leaves every output off; a paused deadline counts no
  overrun; a command sent while paused acts in the first cycle after.
- **The real bus:** with the EtherCAT backend there is no handle, no
  pace, no button, and `--sim-window` is refused; the loop that runs is
  today's.
- **No allocation** in a cycle of the simulator or of the paced loop,
  with a fault arriving and the pace changing.

## Steps

- [x] **22.1 Decisions and this document.** The rows of "To settle";
  the decisions from D217; the roadmap's entry; AGENTS.md's scope rule.
  *Check:* the user has accepted or changed each row.
  *Result (2026-12-27):* every row accepted, and row 21 added. D217 to D220.
- [x] **22.2 What the drawing needs.** The field on `Part`; the faults
  to come from `open_backend`; the names of `sim_list.rs` where the
  window can use them too.
  *Check:* `--sim-list` for the demo and the evaporator, byte for byte
  what it was; a test that every part but a chamber belongs to one or is
  an "other part".
  *Result (2026-12-27):* `Part::belongs_to` is the part it belongs to and its
  `Seat` there. `--sim-list` of the three built-in tools is byte for byte what
  it was. `Opened::faults_to_come`; `vc_host::signal_names`.
- [x] **22.3 The window, to look at.** `vc-simview`: the drawing, truth
  beside reading, the panel of what is not simulated; opened from both
  applications by the button and by `--sim-window`.
  *Check:* the user looks at the demo and the evaporator on screen, and
  a person who has not seen the bus file says from the window which
  parts are simulated.
  *Built (2026-12-27), not looked at yet by the user.* In `vc-bench` the button
  is in its own top row: the status bar there is the shared panel's. A tile says
  its kind beside its signal, since an MFC and its gas line are one device, and
  so are a generator and its plasma. Raw values are in the panel on the right,
  not on the tile. The symbols are the window's own and simpler than the Manual
  tab's, whose code knows device kinds. Found on the way: a signal (Ctrl-C) sent
  the close request to whichever window was being drawn, so with two open the
  application sometimes stayed until the 3 s fallback; it now names the main one.
  Outputs were off before that either way.
  *Changed after the user's first look (2026-12-27):* the labels were "true" and
  "reads", and "true open" read as a yes or no; they are "actual" and "tool
  reads". The user asked for a tab for each system: a chamber is on its gauge's
  system's tab with everything that belongs to it, whoever's device that is, so
  a part is still drawn once. A system with nothing of its own to draw has no
  tab. The panel of what is not simulated is the whole tool's on every tab.
  *Looked at by the user:* the demo in the dark theme (2026-12-27), and the
  evaporator in the light one (2026-12-28). Owed: a person who has not seen the
  bus file.
  *Closed by the user (2026-12-28) without the second half of its check:* no person
  who has not seen the bus file has looked at the window. The user has looked at
  the demo and the evaporator.
- [x] **22.4 The theme tokens,** in one commit, with the colour check
  for the new crate. Built before 22.3, which is drawn from them.
  *Check:* both built-in themes pass; the user looks at light and dark.
  *Result (2026-12-28):* both themes pass, and the user has looked at both.
- [x] **22.5 Faults by clicking.** The panel, set and clear, power
  cycle, the two lists, the marks, and the status bar's count.
  *Check:* the user causes, by clicking, the leak of 5 Torr·l/s at high
  vacuum and the roughing valve stuck during `pump_down`, and sees what
  step 18.8 lists for each.
  *Result (2026-12-27):* the user looked and found it right. `SimHandle::faults` lists
  every fault that can be set; tests set and clear each one of the demo, the
  evaporator, and the bench heater, and check that it is offered on one part.
  Actuation and physics faults are marked at a part's name, sensing ones at its
  reading. The bus and the air are in the top bar. The list under the picture
  names what a fault is on as its tile does (a leak is on the chamber, not on
  its gauge), and a click there shows it, on whichever tab it is. A fault that
  takes a value can be given another while it is in force. In the panel of what
  is not simulated the inputs come before the outputs, as they can be clicked.
- [x] **22.6 The log.** The kind `sim`, the gateway's method, the
  Datalog tab.
  *Check:* the tests; a recorded run with a fault in it has the line
  that explains it.
  *Result (2026-12-28):* the user looked at a fault in the log and found it right.
  `Gateway::sim_event` writes a `SimEntry`; the window tells what it did
  (`SimView::take_done`) and the application logs it, so the window still has no
  way to the gateway. `user` is empty for nobody, and is left out of `at_start`
  and `refused`, which no person did. A test types every fault of the three buses
  back as a flag and gets the same fault. In Datalog the rows have the source
  `simulator` and the device's name, so a system's filter keeps them, and a
  Simulator box that is there only when the day has such rows. *Finding, not
  changed:* a line of the kind `instrument` (Goal 17) has no row in Datalog; it
  is only in the file.
  *Changed after that look (2026-12-28), as the user asked:* the picture is
  dragged and zoomed, each tab with its own view, in place of scroll bars; a
  fault clicked in the list is brought into sight. In the panel each fault is
  under a line and its name, with its value and buttons set in: Set was as near
  to the next fault as to its own, and only some groups had a line between them.
  The Datalog table is on the roadmap.
  *And (2026-12-28), as the user asked:* a chamber's numbers from the bus file are
  a list that folds away (`Part::settings`), and a foreline and its roughing pump
  are clicked by themselves, each with its own numbers. "Roughing pump off" is
  offered and marked at the pump, though the table and the log keep it under the
  name of the chamber's gauge. A foreline has no leak in the model, and its panel
  says so.
  *And (2026-12-28), as the user asked:* each gas line shows what it carries, in
  Torr·l/s, with an arrow the way it goes; below 1e-9 nothing is said to flow. A
  click on a valve or a pump shows the pressure at each end, the l/s, and the
  rule that gives the flow; a volume lists what goes in and out, its leak too.
  `PlantDescription::paths` names each way gas takes, by its ends and the parts
  it goes through, and the snapshot has its flow and speed, from the step that
  moved the pressures: a test checks in every cycle that a volume's flows add up
  to what its pressure does. No pressure is computed otherwise than before.
- [x] **22.7 Pause and step.** The paced loop, the `PaceHandle`, the
  controls, the log's lines, and the list of what runs on the wall
  clock.
  *Check:* the tests; the user pauses a `process`, sets a fault, and
  steps through it.
  *Result (2026-12-28):* the user paused and stepped through a run, 22,156 cycles
  with no overrun, and went on. `vc_io::pace` gives the
  `PaceHandle` and the loop's end; it is in `vc-io` because `vc-rt` does not know
  the simulator and the window knows nothing of `vc-rt`. `spawn_paced` runs
  `run_paced` when it is given one, and `run`, unchanged, when not. The demo's
  `pump_down` with five pauses and steps in it has the same process image in each
  of 6,000 cycles as one without. A stop while paused leaves the outputs off, and
  a paused deadline is in no statistic. The line `paused` has the last cycle
  before the pause; `resumed` and `stepped` have the next one. Steps are offered
  only while it is paused; a second step in one is added to it. The status bar of
  both applications says "Simulator paused: commands wait".
- [x] **22.8 Documents:** architecture ("The simulator" and "Two
  GUIs"); AGENTS.md's simulator section, with a new part of the plant
  being in `--sim-list`, the snapshot, and the window in one change; the
  README; the roadmap; the add-device skill's simulator step; the token
  table of the Goal 4 document.
  *Result (2026-12-28):* written. The simulator alone costs 0.72 µs a cycle on the
  demo tool with the gas flows kept (`sim_cost`, a development machine), under
  its 10 µs. Not in `NOT_MODELLED` yet: what a turbo leaves out (no volume, no
  backflow, no load), which is in the architecture document.
- [ ] **22.9 On the target. The version.**
  *Check:* the acceptance criteria below. 0.22.0 comes after 0.21.0.
  *So far (2026-12-28), on the target with the simulator:*
  - The program before this goal (`39d592f`) and `main` with it (`4ae16d0`) give
    the same snapshot in each of 60,000 cycles, on the demo tool through
    `pump_down` and on the evaporator through `cool_down`, with no fault and no
    pause.
  - `--sim-list` of the three built-in tools and the 13 bench folders is byte
    for byte what it was.
  - `sim_cost`, 60 simulated minutes, five times, the median:

    | Tool | The simulator alone | The task with it | Times real time |
    |---|---|---|---|
    | Demo, before | 0.70 µs a cycle | 3.59 µs | 2,783 |
    | Demo, now | 0.71 µs | 3.65 µs | 2,737 |
    | Evaporator, before | 0.60 µs | 3.35 µs | 2,987 |
    | Evaporator, now | 0.59 µs | 3.24 µs | 3,083 |

    `sim_cost` opens no window. The window takes no time from the task but
    through the triple buffer and the ring.
  - `--sim-window` with `--backend igh` is refused by name.

  - On the real bus, two 30-minute runs by D216: 0 overruns, 149 and 168 µs at
    most, and the 99.9 % level 110 and 129 µs. Met (`docs/target-setup.md`, "The
    simulator window's goal on the target"). Run A was the program from before
    Goal 21, so the pair Goal 21 owed is this one.

  - On the real bus outputs 4 and 6 went off after closing, `kill -9`, and a
    cable pull, and there is no button for the window. Seen by the user.

  *Left:* the version, after 0.21.0.

Anything a fault shows about the tool on the way is listed in its
step's result and fixed in a change of its own, as in Goals 16 and 18.

## Acceptance criteria

Nothing lost:

- Every tool folder starts on the simulator as it did, with the window
  shut and with it open. `--sim-list` prints what it printed.
- With no fault set and no pause, a run is the same, cycle for cycle,
  as before this goal.
- `cargo xtask ci` passes, with the device documents and tool sheets
  unchanged.

The window:

- For the demo tool and the evaporator, every part `--sim-list` names is
  drawn once, under the name of its device, with its true values.
- A person who does not know the project can say from the window alone:
  which parts of the tool are simulated; three things that are not; and
  what the chamber's pressure really is while its gauge is dead.
- A stuck valve and a failed switch look different in the window and the
  same on the Manual tab at first, as Goal 18 has it.

Faults:

- Every fault of the table that a tool has can be set and cleared by
  clicking, with a value where it takes one, and a value out of range is
  refused with its range.
- The faults in force are listed with when each began, whether set by a
  click, a flag, or the bus file, and a fault to come with its time.
- Each has its line in the command log, and a line can be typed back as
  `--sim-fault`.
- The window sends no command to the tool: with it open and used for a
  whole run, the log holds no `command` entry that came from it.

Pause:

- A run with pauses gives the same snapshots as one without.
- Paused, both windows say so. Closing either application while paused
  leaves every output off.

Cost:

- With the window open, the simulator stays under 10 µs a cycle on the
  demo tool and on the evaporator, and the task with it above 1,000
  times real time with no pacing (`sim_cost`). Both numbers are written
  in step 22.9.

The real bus:

- With the EtherCAT backend nothing of this goal can be seen or
  reached, and the cyclic loop is the one of 0.21.
- Two 30-minute runs on one day, compared as D216 has it. This goal
  adds nothing to the task; the run is for the second loop sitting
  beside the first.
- Closing the application, `kill -9`, and a cable pull leave every
  output off, as in every goal.

## To settle

Rows 1 to 4 were chosen by the user on 2026-12-27, and the rest accepted by
the user the same day. Row 21 was found on reading the code: `--sim-force`
could reach an input that the window as drafted could not.

| # | Question | Proposal | Answer |
|---|---|---|---|
| 1 | How the plant is drawn | A diagram made from the description: a box for each chamber with its parts around it. No file | **Chosen by the user** |
| 2 | Is a fault a person sets logged | Yes, a line of a kind of its own, written by the application and not as a command; faults of the command line and the bus file too | **Chosen by the user** |
| 3 | Pause, and faster than real time | Pause and step only. Faster waits for the trials goal | **Chosen by the user** |
| 4 | Where the window lives | A crate that both applications show as a second window; a program of its own after the split | **Chosen by the user** |
| 5 | The crate's name | `vc-simview` | Accepted |
| 6 | How a part is named | By the device that has its target's signal, with the signal beneath; by its signal where no device has it. Looked up by the application, never in `vc-sim` (D188) | Accepted |
| 7 | Where a reading comes from | The tool's own snapshot, as text the application gives each frame. The plant snapshot does not grow, and the window says what the tool's screens say | Accepted |
| 8 | Does the window judge a reading | No. Two values side by side and a mark on a part with a fault in force | Accepted |
| 9 | Who may set a fault | Anyone at the station; the log says who was logged in | Accepted |
| 10 | When a fault's line is written | When it is sent, with the cycle it can first be in force; `at_start` once for a flag's or a file's | Accepted |
| 11 | Faults to come | Shown with their times, not edited. A fault at a time is not set from the window | Accepted |
| 12 | What a step is | A number of cycles, each at its deadline: 1, 10, and 1 s | Accepted |
| 13 | Commands while paused | They wait in the queue and act in the first cycle that runs, All off among them; both windows say "paused" | Accepted |
| 14 | Where pause is built | A second loop in `vc-rt`, used only with the simulator. The real bus's loop is not touched | Accepted |
| 15 | How it is opened | A button in the status bar on the simulator, and `--sim-window` | Accepted |
| 16 | `vc-bench`, which has no theme | It draws the window from the built-in light theme | Accepted |
| 17 | The tokens | The table above | Accepted |
| 18 | A kind with no symbol | A plain box with its kind and name; a test lists them | Accepted |
| 19 | What the window remembers | Nothing: no size, no selection, no fault, from one start to the next | Accepted |
| 20 | The release | 0.22.0, after 0.21.0 | Accepted |
| 21 | Inputs that no part has, such as a door switch | Each can be clicked in the panel of what is not simulated and forced to a raw value, with the `force` fault there is | **Chosen by the user** |

## Risks

| Risk | Mitigation |
|---|---|
| The window is taken for the tool, and the model for the hardware | It is named "Simulator" and says "actual" and "tool reads"; the panel of what is not simulated is open at first; the fixed words above and in AGENTS.md |
| A faulted or paused simulator is taken for a healthy one | The tool's own status bar says how many faults are in force and "paused", with the simulator window shut too |
| A fault is set on a real tool | No handle and no pace exist with the EtherCAT backend, so there is nothing to draw or send; a test says so |
| The window grows into a way to command the tool | It is given no gateway and no session; an acceptance criterion counts its `command` entries: none |
| Pause changes how the real bus runs | A loop of its own for the simulator; the real one unchanged; a timing pair by D216 |
| A paused tool looks broken: commands do nothing | "Paused" in both windows; the `paused` line in the log; Space resumes |
| A generated diagram is ugly or wrong for a tool nobody thought of | The rules are few and written here; a part with no place is in the strip of other parts, never lost; the evaporator is the second test |
| Device names leak into `vc-sim` | Names are given to the window by the application; `vc-simview` depends on no crate that knows a device kind |
| The log's kind confuses a reader on a real tool | It is never written there |
| The window's cost is taken from the cyclic thread | It reads a triple buffer and sends on a ring, as Goal 18 measured; `sim_cost` again in step 22.9 |
| Clicking finds bugs and the goal grows | Findings are listed and fixed in changes of their own |
