# Roadmap

Work is organised as numbered goals. Each goal is a small, runnable thing with
written acceptance criteria in `docs/goals/`. Goals are not tied to dates.
Later goals are sketches and will be rewritten when they become current.

## Works today

- **Goal 1 — Digital I/O bench panel.** Done 2026-11-17.
  A Rust application that drives one EL2008 and reads one EL1008 through the
  IgH master, with an egui panel: on/off per output, live input display, and
  per-output toggling at a set frequency.
  Plan: [docs/goals/goal-01-digital-io.md](docs/goals/goal-01-digital-io.md)

- **Goal 2 — Analog I/O and a terminal catalogue.** Done 2026-11-17.
  Analog in and out terminals (EL3062, EL3314 thermocouple, EL4002) and a
  relay terminal (EL2624), scaled to engineering units. Terminals are
  described by a data-driven catalogue, so a new slice needs a file, not
  code, and the bus layout comes from a bus file checked against the bus
  as found. The panel is generated from the bus description. Faults with
  the new outputs checked at the bench: closing, `kill -9`, and a cable
  pull leave the analog output at 0 V and the relays open. The optional
  step 2.8 (`libfakeethercat`) was not done.
  Plan: [docs/goals/goal-02-analog-io-and-catalogue.md](docs/goals/goal-02-analog-io-and-catalogue.md)

- **Goal 3 — Device state machines.** Done 2026-11-23.
  Devices are state machines in `vc-device`, tested with no bus: a generic
  two-position device and a valve (Open, Closed, Opening, Closing, Fault;
  commands Open, Close, Reset). A device file names each device, its system,
  timeouts, fault behaviour, and bus signals. The cyclic task steps them
  every cycle, each timed transition reports its time in bus time, and
  `vc-bench --devices` shows and commands them.
  Plan: [docs/goals/goal-03-device-state-machines.md](docs/goals/goal-03-device-state-machines.md)

- **Goal 4 — Operator application.** Done 2026-11-25.
  `vc-operator`, the main GUI, in Rust and egui. Tabs Run, Manual, Recipe,
  Alarms, and Maintenance (the raw I/O panel); Run and Recipe wait for
  Goals 6 and 7. Manual draws each system's devices as icons that follow
  their state, with a tray of commands, state, and timing. Drawn entirely
  from theme tokens: built-in light and dark themes, user themes in JSON,
  switching at runtime, import and export. New device types, each a
  tested state machine with its icon and tray: pressure gauge, MFC, turbo
  pump, RF generator. Accepted with its timing criterion not met (D50):
  230 µs against 200 µs over 30 minutes under load, 0 overruns. The
  follow-up list is in the goal document.
  Plan: [docs/goals/goal-04-operator-application.md](docs/goals/goal-04-operator-application.md)

- **Goal 5 — Command registry, access levels, and command log.** Done 2026-11-27.
  Every command has a stable id, label, and default level in one
  registry. A gateway is the only way a client reaches the cyclic task:
  it checks the level and the device's state, logs the request, and
  queues it; the cyclic task reports each outcome. Six levels, viewer to
  admin, one account per level with passwords in VacuumCore's own file
  (D60); every tab is open to everyone and only actions lock (D61).
  `access.toml` raises levels freely and lowers them only with a written
  reason. Every command, login, and logout goes to a daily log file,
  shown in a new Datalog tab. On the target: 181 µs maximum latency over
  30 minutes under load, 0 overruns, no bus losses.
  Plan: [docs/goals/goal-05-access-levels-and-command-log.md](docs/goals/goal-05-access-levels-and-command-log.md)

- **Goal 6 — Software interlocks.** Done 2026-11-27.
  A device refuses a command while conditions on other devices do not hold: the O₂ valve opens only while
  the H₂ valve is closed, a gate valve opens only below a pressure on both
  sides and closes only with the robot arm home. Interlocks are written in
  the device file and decided in the cyclic task; conditions are device
  states, gauge thresholds, and digital inputs. An override, at Service by
  default, is a latch shown on the device and in the header. It stays on until
  Release, All off, a lost bus, or the end of the program; until 0.25 a logout
  cleared it too. Equipment protection, not a safety function.
  On the target: 0 overruns, but the timing criterion is not met: 271 µs
  maximum latency over the full 30 minutes under load with an override
  on, against 200 µs (D69). The target run also found and
  fixed an older fault: a valve with no switches came back on when the
  bus did (D70).
  Plan: [docs/goals/goal-06-software-interlocks.md](docs/goals/goal-06-software-interlocks.md)

## Next

The tool is a tree, Tool → System → Device. The tool and its systems run
behavior trees; devices run state machines.

- **Goal 7 — System and tool behavior trees.** Steps 7.1 to 7.13 done (timing 11 µs
  over, accepted, D88; a physical chamber, D89), acceptance next.
  Each system has named behaviors: trees of standard nodes (sequence,
  selector, repeat, success, failure, and a few more) with a command node
  that sends device commands and can wait for their states. Systems have
  states of their own. The tool's behaviors run system behaviors and look
  at system states. Each system is either in Manual, where people command
  its devices, or in Behavior, where it runs behaviors. A new Behaviors
  tab next to Manual, with a subtab for the tool and one per system, lists
  each owner's behaviors and draws the selected one on a canvas, to edit
  it and to watch it run. Commands from trees go through the Goal 6
  interlocks like any other.
  Plan: [docs/goals/goal-07-behavior-trees.md](docs/goals/goal-07-behavior-trees.md)

- **Goal 8 — Interlock trips.** Steps 8.1 (the design), 8.2 (the
  device file), 8.3 (the cyclic task), 8.4 (behaviors),
  8.5 (the gateway and log), 8.6 (the screens),
  and 8.7 (the documents) done; 8.8, on the
  target, under way: the EL3314 drops off the bus now and then, to be
  tested further.
  An interlock can act, not only refuse:
  `on_lost` in the device file names a command of the interlock's own
  device, sent by the cyclic task when its conditions stop holding. A
  gate valve in front of a turbo pump closes by itself when the chamber
  goes above its limit, and stays closed until someone opens it again.
  An optional delay rides out noise; the override suspends a trip; a trip
  goes through the device's other interlocks, fails the system's running
  behavior, and is shown on the device, on the Alarms tab, and in the
  log. Equipment protection, not a safety function (D91 to D94).
  Plan: [docs/goals/goal-08-interlock-trips.md](docs/goals/goal-08-interlock-trips.md)

- **Goal 9 — Recipe editor.** Steps 9.1 (the design), 9.2 (the demo
  tool's chamber as one system), 9.2a (a load lock as a second system,
  D104), 9.3 (shapes and parameters in behavior files), 9.4 (the
  recipe in the cyclic task), 9.5 (recipe files and the gateway), 9.6
  (tool behaviors with a recipe), 9.7 (the Recipe tab), 9.8 (the
  Behaviors tab and the demo), 9.9 (documents and the add-device
  skill), and 9.10 (on the target) done.
  Fills the Recipe tab. A system behavior declares the shape of its
  recipe: run parameters and step parameters, each with a type (a
  number, a time, a choice), limits, and a default. A tree reads a
  parameter where it had a constant, and a `steps` node runs its child
  once per step. A recipe is one JSON file of values for one behavior,
  chosen when the behavior is started, and checked against the shape and
  against the devices the tree binds its parameters to; it never names a
  device. The Recipe tab edits it as a table of parameters against
  steps, with a second table for the run. Process is the level that
  saves recipes (D61). The demo tool becomes a single system first (D96
  to D102).
  Plan: [docs/goals/goal-09-recipe-editor.md](docs/goals/goal-09-recipe-editor.md)

- **Goal 10 — Run screen.** Done; steps 10.1 to 10.10 done. Open
  issue from 10.10: the command log loses behavior entries while the
  window is not drawn (`docs/target-setup.md`).
  Fills the Run tab with a canvas that an Admin lays out and an Operator
  runs the tool from (D107 to D113). Objects sit on a dot grid like the
  Manual tab's, in whole cells: a behavior button, a button on a fixed
  recipe, a button with a list of recipes, a table of device readings
  (name, setpoint, readback), and a status line for the tool or a
  system. In edit mode a ribbon adds objects by type and a panel on the
  right holds the selected object's settings; objects are moved and
  resized by dragging and snap to the grid. The screen is one file,
  `run.json`, saved at Admin. Operator starts only what is on the
  screen (`run.start`, D109), and a running behavior's button is Stop.
  A recipe's "ask at run" values (D100) are given in a table on the
  object or in a window at the start (D111).
  Plan: [docs/goals/goal-10-run-screen.md](docs/goals/goal-10-run-screen.md)

- **Goal 11 — Abort, hold, and retry.** Done; steps 11.1 to 11.13,
  checked on the target 2026-12-12.
  A behavior carries a second tree, `on_abort`, and a person's stop
  becomes Abort, which runs it: aborting a vent closes the vent valve.
  A failure, a device fault, and an interlock trip run it too. A `hold`
  node around a recipe step catches a fault inside it, switches things
  off, and waits for Retry or Abort; a retry runs the step for the time
  that was left, with a limit of retries per run set in the behavior. A
  `wait` can count only while a condition holds (RF on), which is what
  a step's time now means. `on_abort` can set a state, so a tool that
  loads, processes, and unloads still unloads after an aborted process;
  an operator can abort the run or the process alone. A behavior
  marked `"interruptible": false` cannot be aborted by anyone. The old
  Stop stays as Halt, at Service. A basic throttle valve, modelled on
  the MKS 153E, is added to run the descum case. Sequencing and
  equipment protection, not a safety function (D115 to D124).
  Plan: [docs/goals/goal-11-abort-hold-retry.md](docs/goals/goal-11-abort-hold-retry.md)

- **Goal 12 — Process data.** Done; steps 12.1 to 12.14, checked on
  the target 2026-12-14.
  A system behavior can carry a log shape: a list of its system's
  readings (an MFC's setpoint and flow, a generator's powers), a sample
  period, 100 ms by default, and a period for while it is Held. While
  the behavior runs, the cyclic task hands rows of those readings, with
  the time, the step, the run status, and the retries, to a recorder
  outside it, which writes one file per run in a folder per system. A
  new subtab of Datalog, Process data, lists the runs, filtered by
  system, behavior, recipe, date, and how they ended, and draws one as
  lines against time, a pane per unit, with axes scaled automatically
  or by hand and a tray to show and hide each entry. Up to 12 runs are
  drawn over each other, lined up step by step, and the recipe values
  that differ between them are listed. A run is exported as CSV. A
  record only: nothing in control reads it, and a full disk never stops
  a run (D130 to D140).
  Plan: [docs/goals/goal-12-process-data.md](docs/goals/goal-12-process-data.md)

- **Goal 13 — System settings and check results.** Done; steps 13.1
  to 13.15, checked on the target 2026-12-16.
  A system declares settings, named values with a unit and a range
  (a chamber's volume, its base pressure, a leak-up limit), that its
  behaviors read wherever they read a number, and an Engineer edits on
  a screen. A `wait` can name the window it times, and a behavior with
  a log shape can carry results: a rate of rise fitted over a window,
  or a flow by rate of rise with the leak-up subtracted, each with an
  optional limit, calculated by the recorder when the run ends and
  kept with the limit and its verdict. The demo tool gains a leak-up
  check and a flow check for each MFC, on a 1 Torr capacitance
  manometer. The run list marks results out of limit, and a new
  subtab of Datalog, Results, draws a result against the date across
  months. A record only: nothing in control acts on a result
  (D141 to D150).
  Plan: [docs/goals/goal-13-system-settings-and-check-results.md](docs/goals/goal-13-system-settings-and-check-results.md)

- **Goal 14 — Editors.** Done; steps 14.1 to 14.12, checked on the
  target 2026-12-18 (D151 to D156, D160 to D163).
  The Run tab's ribbon and its rules (D113) become the rules of every
  editor, in code they share. The Behaviors tab's draft gets that
  ribbon: Add, as three menus of node kinds, Edit, and Draft; a kind is
  armed and placed at an insert point on the tree, before, between, or
  after siblings, and the right panel holds only the selected node's
  fields. The Manual tab gets a layout editor, at Admin: device icons
  are moved and turned, lines are drawn point by point with each
  segment held horizontal or vertical, and rectangles and text are
  added, with readings live and nothing on the canvas commanding
  anything. The layout becomes `layout.json`, saved through the
  gateway, with a `note` in place of the old file's comments. The
  light theme's neutral colours become a warm grey. Nothing is added
  to the cyclic task.
  Plan: [docs/goals/goal-14-editors.md](docs/goals/goal-14-editors.md)

- **Goal 15 — Tool folders and files.** Done; steps 15.1 to 15.10,
  checked on the target 2026-12-20 (D157 to D159, D164, D165).
  A tool is one folder, `tools/<name>/`, with its bus file, device
  file, layout, behaviors, recipes, and run screen, started with
  `--tool <name or folder>`; every flag of 0.13 still works. `configs/`
  becomes `tools/`, with the demo tool as `tools/rie`. What a station
  writes is kept per tool on the simulator, so several simulated tools
  can sit side by side; nothing moves on the target. Every location is
  resolved once, and a Files section on the Settings tab lists each
  file and folder with where it is, why, and its state; `--where`
  prints the same. The simulated tools themselves (an evaporator, a
  PECVD tool, a track coater) are later goals.
  Plan: [docs/goals/goal-15-tool-folders-and-files.md](docs/goals/goal-15-tool-folders-and-files.md)

- **Goal 16 — Device documents.** Done; steps 16.1 to 16.12, checked on
  the target 2026-12-23 (D166 to D171). What was found on the way was
  fixed on its own (D172 to D175).
  Every device kind has one document that says how it works, how it is
  meant to work, and what it assumes, and every tool folder a sheet of
  its devices. `cargo xtask device-docs` builds them, the same bytes
  each time: commands, states, refusals, faults, and keys printed from
  the tables the code reads; behaviour recorded by running named
  scenarios through the real state machine; and intent and assumptions
  from an authored file that is checked for completeness and approved by
  the user. CI fails on a stale or incomplete document. No device
  changes what it does, and nothing is added to the cyclic task (D166 to
  D171).
  Plan: [docs/goals/goal-16-device-documents.md](docs/goals/goal-16-device-documents.md)

- **Goal 17 — Serial instruments.** Done; steps 17.1 to 17.15, checked
  with a real E5CC and heater on 2026-12-30 (D176 to D185).
  An instrument on an RS-485 line, polled by Modbus RTU in the cyclic task
  through an EL6021, with its registers as signals described by a catalogue
  file. A temperature controller kind, for an Omron E5CC, a contactor kind, and a temperature
  condition for interlocks. A register is not an output: a heater's power is
  a contactor on a real output. Room is kept for a chiller, a later goal.
  Plan: [docs/goals/goal-17-serial-instruments.md](docs/goals/goal-17-serial-instruments.md)

- **Goal 18 — A simulated plant, and faults at run time.** Done; steps
  18.1 to 18.10 (D186 to D191).
  The simulator in a crate of its own, `vc-sim`, in three layers
  (actuation, physics, sensing), so that a valve that does not move and a
  switch that does not report are different faults. One table of faults as
  data; a fault set and cleared while the task runs, or at a given bus
  time; the plant's true values readable each cycle; `--sim-list` prints
  what is modelled. No run is judged, and nothing a device or a behavior
  does changes: what a fault shows is listed as a finding.
  Plan: [docs/goals/goal-18-simulated-plant-and-faults.md](docs/goals/goal-18-simulated-plant-and-faults.md)

- **Goal 19 — RF auto match.** Done; steps 19.1 to 19.11 (D192 to
  D196).
  A kind for a matching network that tunes by itself, on analog and
  digital lines: left in auto, or told to hold, at two set positions where
  they are wired and where it is without them. In the simulator, reflected
  power comes from how far the capacitors are from a matched point, so the
  generator's `reflected_high` is reached for a physical reason. The demo
  RIE gains one, with a strike before it is left to tune. VacuumCore closes
  no loop on the match. Tried on the bench with outputs looped to inputs; no
  match has been on it.
  Plan: [docs/goals/goal-19-rf-auto-match.md](docs/goals/goal-19-rf-auto-match.md)

- **Goal 20 — A simulated plasma that has to be struck.** Done; steps
  20.1 to 20.5 (D197 to D200).
  Lit or dark: it lights above a pressure and a power with the match near
  its strike position, after a delay, and goes out below lower ones. Dark,
  nearly all power is reflected. Only the simulator and the demo's recipes
  change.
  Plan: [docs/goals/goal-20-simulated-plasma.md](docs/goals/goal-20-simulated-plasma.md)

- **Goal 21 — Evaporator devices: cryo pump, Geneva indexer, dome drive.**
  Done (D201 to D216) but for step 21.1's look at the SJ-26, below.
  Three kinds, their simulator models, and a simulated tool folder,
  `tools/evaporator`, laid out like the user's SJ-26, with vacuum and
  motion only. A cryo pump is a small kind (a compressor, a temperature,
  cold or not), its temperature may be a diode's volts read through a curve
  file, and its regeneration is behaviors. All off stops the compressor.
  The e-beam supply, the deposition controller, the ion gauge, and the
  substrate heater are a later goal, so it evaporates nothing yet. Each kind
  has run on the bench, with wires that play its sensors, and none on a real
  pump, crucible, or dome. Owed: a look at the SJ-26 for what its
  files only stand in for.
  Plan: [docs/goals/goal-21-evaporator-devices.md](docs/goals/goal-21-evaporator-devices.md)

- **Goal 22 — The simulator window.** Done; steps 22.1 to 22.9
  (D217 to D220).
  A second window of both applications, only on the simulator, for a person
  who does not know the project. It draws the plant from the simulator's
  description, each part's true value beside what its sensor reads, and says
  in plain words what is not simulated. A fault is set by clicking the part
  and has a line in the command log, and the cyclic thread can be paused and
  stepped. It sends no command to the tool.
  Plan: [docs/goals/goal-22-simulator-window.md](docs/goals/goal-22-simulator-window.md)

- **Goal 23 — Trials: judging behaviors under faults.** Done; steps
  23.1 to 23.12 (D221 to D226), with two criteria not met as written and
  accepted so.
  A headless runner sets each fault of the simulator's table at each node of
  each behavior and says, with nobody reading, whether the run did what we
  want: hazards per tool, what each settled state means, and the rest a
  failed behavior must leave, written once and approved by the user. A
  document per tool has a class for each behavior against each fault, the
  failing ones first, and CI keeps it true. Control does not change; what
  fails is a finding.
  Plan: [docs/goals/goal-23-trials.md](docs/goals/goal-23-trials.md)

- **Goal 24 — An Omega CN16DPT on the serial line.** Done; steps
  24.1 to 24.10 (D228 to D230), with one criterion not met as written and accepted
  so.
  A second make of temperature controller, on the EL6021 and the bench heater
  of Goal 17, for the kind that is there. Its values are 32-bit floating point
  numbers over two registers, which the port now reads and writes.
  Plan: [docs/goals/goal-24-omega-platinum.md](docs/goals/goal-24-omega-platinum.md)

- **Goal 25 — Cyclic control integrity.** Done; steps 25.1 to 25.7. Every
  device reads its inputs before anything is decided, so the order of the
  device file no longer matters to an interlock. All off goes first and
  cannot be refused, a cycle takes only what was waiting, a start runs the
  version it names, and a logout no longer releases an override, so it moves
  nothing (D252). Cut down from a larger plan (D251).
  Plan: [docs/goals/goal-25-cyclic-control-integrity.md](docs/goals/goal-25-cyclic-control-integrity.md)

## Later (sketch, order negotiable)

Future goals have no number until one becomes current (D130).
The findings of the [production review](docs/review/findings.md) (F001 to
F058) are placed below where something is to be done about them. Its own
[order](docs/review/summary/remediation-roadmap.md) is a proposal.

**Next, in this order.** The user put the clean-up before the state definitions
(2026-12-29). The first two, ahead of them, are proposed 2027-01-01.

- **Old frames after the EtherCAT cable is put back** (the user, 2026-12-30; found
  at the bench in Goal 19). The network card keeps the frames it is given as
  the cable comes out, and sends them when it is put back. An output that was
  on then pulses on, for about 30 ms by the user's video, which breaks the
  rule that an output stays off after a lost bus until it is commanded. A
  reset of the card while the cable is out threw the frames away, 4 times out
  of 4. To build: a service on the target that resets the EtherCAT port once
  each time its link drops. It needs root, so the user installs it. It cannot
  help when the cable is out for only a moment. To check when it is built: the match's cable
  test at 10 ms, `bench_cable`, and that a link that drops by itself comes
  back. The measurements are in [target-setup.md](docs/target-setup.md),
  "Open issue: an output pulses on when the cable is put back".
  It is F007 of the review, and the only one of its critical findings that
  was seen on hardware.

- **Small fixes from the production review** (proposed 2027-01-01). Each is a
  few lines and a test, in one patch release:
  - the first input after the idle time keeps an expired login, which a locked
    screen does (F038);
  - a failed sync of the command log or a run file is not reported, and a write
    that fails half way is written again from its start (F027, F037);
  - rows dropped before a run's file is open are not counted (F055);
  - the trials' run with no fault has no time limit (F045);
  - "outputs are off" is said when the program only knows that it asked (F025);
  - Regen can be opened on a cold cryo pump by hand (F049): an interlock in the
    evaporator's device file, which the trials then show;
  - an index that the Geneva indexer sees for a single cycle leaves the filter of
    the next "off" already run out (found in step 25.2): it can count an index
    twice, which ends in a wrong position fault. `at_index` has to clear
    `off_since`;
  - the stated Rust version is too old, `cargo xtask` can change the lock file,
    and a build does not say its commit (F001 to F003).

- **The demo tool's behaviors, cleaned up** (the user, 2026-12-29). The RIE
  has more behaviors than it needs. Wanted: pump, vent, process, flow check,
  and the chamber's leak check. `argon_oxygen` and `gas_off` go, since
  `process` turns its own gases on and off, and no behavior ends with gas
  flowing. What stays gets the fixes that the trials of Goal 23 ask for,
  such as: a failed pump-down shuts the roughing valve, and `vent` turns the
  gases off first. Of the 280 cells that failed in step 23.6, 120 are of the
  chamber's behaviors that stay. The trials are run before and after: the
  cells that move are the goal's result.
  From the user's reading of those 120 (step 23.7, causes A to M there), it
  has: a failed run shuts the gate and the roughing valve (A, B); the gate's
  interlock asks the manometer too (D); position switches on the foreline
  valve (F); a check of the match or the reflected power in `process` (G); the
  foreline valve or the turbo protected when the foreline rises (I); the rest
  of `vent` when it is refused (K); and a note in the leak check on a gate
  that leaks (L). Gas box valves are too small for switches (the user), so
  `v_o2` keeps none.
  To settle first: whether `v_ar` loses its two switches for the same reason;
  what the foreline's protection does, since a turbo must not turn long
  against a shut valve; whether the load lock keeps its own pump and vent
  (proposed: yes); which of the tool's behaviors stay (proposed:
  `run_recipe`, and `shut_down` if it also leaves the load lock pumped out,
  but not `prepare`); one flow check with its gas chosen in the recipe, if
  that can be done, or one for each gas as now; whether `vent` pumps process
  gas out before it vents; and the tests, since more than 20 test and source
  files name the behaviors that would go. It comes before the state
  definitions, with which `gas_off` as it is would fail: it says
  `high_vacuum` at 1.7 mTorr.
  It answers F046, F047, and for the gate F021 of the production review.
  When it is done, look again at which moments the trials set a fault at (the
  user, 2026-12-29). Today it is every point of a behavior; the other way is
  only a fault that is there when the behavior starts. By the results approved
  that day, that is 1,958 trials in place of 46,518, and finds 196 of the 322
  failing cells and 8 of the 17 whose class is a hazard. With the point just
  after the end as well it is 3,916 trials, 240 cells, and 9. Count again on
  the cleaned behaviors before choosing.

- **State definitions in the task.** It reads the definitions of Goal 23. A state is today a claim made by a
  `set_state` node, and goes `unknown` on a device fault, a trip, a
  stop, a failure, Manual, All off, and a lost bus (D74). It does not
  go `unknown` when the plant drifts with none of those: by the
  simulator's numbers the demo chamber with a 1 Torr·l/s leak settles
  near 4 mTorr, under the gate's 0.1 Torr trip, and still says
  `high_vacuum`. With the definitions of Goal 23 read by the
  task: a `set_state` whose definition does not hold fails; and a state
  whose definition stops holding for longer than a grace time goes
  `unknown`, with the condition that was lost in the log. `set_state`
  stays: a state such as `process_aborted` says what was done, which no
  reading shows, and a state with no definition does what it does
  today. To settle first: whether an in-between state (`pumping_down`)
  may have a definition, or a looser one; whether losing a definition
  fails a running behavior or a tool's `run` node that read the state;
  the grace time, and whether it is per state; what the definition may
  name (devices of the system only, as a system's tree, D74); and its
  cost in the cyclic task. It is sequencing, not a safety function. The
  trials are run before and after: the cells that move from Silent to
  Detected are the goal's result. This is the only one of these goals
  that changes control.

**Not yet placed:**

- **Reset of an idle fault without Manual** (the user, 2027-01-01, from D233).
  After an abort a system stays in Behavior, and a device in Fault can be reset
  only by switching to Manual (D75, D120). Wanted: Reset, and no other device
  command, in Behavior while nothing runs there. To settle: whether it is at the
  level of the device's Reset as now.

- **[System availability, initialization and recovery](docs/goals/system-availability-initialization-and-recovery.md).**
  Draft, 2027-01-01 (D232 to D234), put off (D251) until there is a tool with
  more than one chamber. Manual for device commands, Offline for system
  behaviors started at the station, Online for those the tool starts. 18
  questions are open in it.

- **The trials on macOS, against Linux** (the user, 2026-12-29). Step 23.3 was to find
  out whether the two give the same documents, and no result is written down. They
  can differ in the last bit of a logarithm or a power, which each platform rounds
  its own way, and a run that sits on a threshold can carry that into a
  timeline or a class. Two questions, each once for both built-in tools: does a class
  differ (`cargo xtask trials --check` on a Mac says that today), and do the
  documents' bytes, for which building one there has to be let through for the
  comparison. A macOS machine of GitHub's can do both by hand, apart from the
  checks of a pull request. If the bytes are the same, row 27 of Goal 23 falls away:
  a document can be built, checked by its bytes, and approved on either. If they are not,
  what differs is written there, and a class that differs is a cell too near a
  threshold to rest on.

- **A gas network in the simulator** (raised by the user, 2026-12-28; not
  accepted yet). The equations are already volumes joined by conductances, but
  the shape is fixed: one chamber, one foreline, and with a cryo pump one room
  between them (D89, D213). In its place: *nodes*, each a volume with a leak or
  a fixed pressure such as the air, and *links* between two of them, each a
  valve's conductance, a pump that moves gas one way, or a set flow. Each link's
  flow is a true value already (`PlantDescription::paths`, Goal 22). It would give a turbo a volume at its
  exhaust, and backflow. To settle: how the bus file writes it, with today's
  files still read; that today's tools give the same pressures; how the window
  lays out a network of any shape; and the solve's cost in a cycle.

- **The Datalog tab's table of commands** (the user, 2026-12-28). Its headings do
  not line up with its columns: they are a grid of their own, so each takes its
  own widths. Wanted: headings and filters in one, as a filtered sheet has them,
  each filter in the heading of its column. To settle: where the filters that
  have no column go (the day, Behaviors, Simulator, Sessions and policy).

- **DC bias as an interlock's condition.** A condition compares the reading
  of a gauge or a temperature controller with a number, and not a match's
  `dc_bias`. Today a bias signal can be wired as a linear gauge, and
  `rf.on` can require it `below` a limit with `on_lost = "rf.off"`; tried on
  the simulator 2026-12-25, RF was off two cycles after the limit was
  passed. But it is then shown as a pressure, and the match cannot have the
  same signal as its `dc_bias`. To do: a condition with words of its own,
  as the temperature has, so that no file takes it for a pressure; and what
  a bias of either sign, or a wire that is off and reads 0 V, means for it.
  It is equipment protection, not a safety function.

- **To place in a goal: timing with the screen black.** The station's screen
  can blank, and wake, with no effect on the cyclic thread; and a log of
  when latency peaks and bus losses happen, which the application does not
  keep today. See "Wanted" and the open EL3314 issue in
  `docs/target-setup.md`.

- **Placed in Goal 11:** what Stop leaves running (raised 2026-12-02 and
  2026-12-05), and what a step's time counts (raised 2026-12-02).
  Recording each step's real duration and RF-on time as process data
  is Goal 12's: each step's counted time in a run file's footer.

- **Whole-tool configuration.** A tool defined entirely in config:
  systems, devices, I/O mapping. With it, editing devices and what I/O
  each connects to on screen, in a mode with the cyclic task stopped
  and no live I/O (raised 2026-12-16; left out of Goals 14 and 15). It
  writes into the tool folder of Goal 15.
- **A seating time for valves.** An optional key, such as
  `close_seat_ms`: how long after the closed switch comes on a valve is
  still `closing`, so that it has fully seated before an interlock or a
  behavior takes it as closed (raised 2026-12-22, while documenting the
  valve; left out of Goal 16, in which no device changes what it does).
  Without the key a valve does what it does today. To settle first:
  whether the switch going off again in that time starts it again;
  whether the time counts towards `close_timeout_ms`; what a valve that
  is closed when the program starts, or after Reset, does; and whether
  the open end and the two-position device have one too. Until then a
  `wait` after the close gives a behavior the time, but not an interlock.
- **Valves without switches when the air is lost.** A valve with no switches
  is shown where it was told to be. On the demo tool with its air lost, the
  foreline valve is shut behind a turbo at full speed and shown open, and so
  is the oxygen valve; their outputs stay on, so both open by themselves
  when the air is back (found on the simulator, Goal 18, 2026-12-24). To
  settle first: whether a tool has an air pressure switch, which interlocks
  can ask today as any input; whether the demo tool should have one; what
  such a trip sends each valve; and whether one that was open may open again
  by itself.
- **An MFC purge.** A command that opens an MFC fully to pump out an
  empty gas line, for hours if need be (raised 2026-12-23, in the cold
  read of the MFC's document). Today a normal setpoint faults with
  `deviation` or `settle_timeout` once the gas is gone, and the setpoint
  goes to zero unless `on_fault` is `"hold"`; a setpoint inside the
  tolerance does not fault, but many MFCs shut their valve at so small a
  one. To settle first: whether it is a full-scale setpoint or the MFC's
  own valve-open input; that the flow is not judged; what ends it (a
  time, a pressure, a person); what an interlock, a trip, All off, and a
  lost bus do to it; and how it is kept from being left on when gas
  comes back.
- **Pressure gauges in more depth.** Look at the various types of gauge
  and what each gives a tool: its curve, its range, what its output does
  with no supply, a broken wire, or an error of its own, and whether it has
  a status output (raised 2026-12-23, while documenting the gauge; left out
  of Goal 16, in which no device changes what it does). With it, an
  optional key for the lowest signal the gauge can really give, below which
  it is `invalid`. Today a gauge at 0 V reads as its lowest pressure, so a
  condition with only a `below` holds and does not trip; the demo tool's
  `g_chamber` is `ok` there. What that can cost, on the simulator (Goal 18,
  2026-12-24): with `g_chamber` dead and a leak of 5 Torr·l/s the gate stays
  open, the turbo runs at full speed into 9 Torr after a minute, and the
  chamber says `high_vacuum`. The capacitance manometer sees it, and the
  gate's interlock does not ask that one; asking it too is a change to the
  demo's device file that needs no new key. Without the key a gauge does
  what it does today. To settle first: what an unplugged gauge reads at the
  bench; whether there is a highest signal too; and what to do for a linear
  gauge whose 0 V is a real reading, which the key cannot help.
- **A chiller.** An SMC HRZ over its serial line: its instrument file, a
  kind of its own that keeps running when VacuumCore stops (D178), and
  Modbus ASCII if it needs it. SMC's communication specification is needed
  first. Left out of Goal 17, which keeps room for it: an output register
  can start from the instrument's own value and is left alone when the
  program ends (`at_start = "adopt"`, D184). Its goal has to settle what
  All off does to it, and let its kind begin Running. Wired by contact it
  is a two-position device today (`docs/target-setup.md`, section 12).
- **Simulated tools.** An evaporator, a PECVD tool, an RIE beyond the
  demo, and a track coater, each a tool folder (Goal 15) with the
  device kinds and the simulator model it needs (raised 2026-12-16).
  The evaporator's first part is Goal 21, `tools/evaporator`: its vacuum and
  motion.
  Still to come for it: an e-beam power supply and a deposition
  controller. Each new model is written in `vc-sim`'s three layers,
  with its faults.
- **Run tab buttons.** Revisit how the run screen's behavior buttons
  look: in the accent colour since Goal 14, kept for now (D160). Perhaps
  tokens of their own, and a start told apart from an Abort (raised
  2026-12-17).
- **Layout lines that follow devices.** A line attached to a device's
  port, moved with it. Left out of Goal 14, whose lines are free
  points.
- **Alarms.** Alarm handling and history fill the Alarms tab, a failed
  behavior and the acknowledgement of a hold among them.
- **Trends and retention.** Readings recorded all the time, outside a
  run, as a further subtab of Datalog; deleting old runs; retention for
  the command log; compressing run files, if step 12.12's measurement
  says it is worth it. Left out of Goal 12.
- **Split into service and client, and agents.** VacuumCore
  becomes a headless daemon under systemd. The operator application and
  the bench panel become clients over the API they already use in-process,
  each with its own session through the Goal 5 gateway.
  Pop-out system windows, dropped from Goal 4 step 4.11 because the target
  has one screen, can come back here if a multi-screen tool needs them:
  with separate clients, a second window can simply be a second client.
  - `vc-cli`: list the command registry, and run JSON scripts of commands
    on the simulator or the bus.
  - An MCP server (`vc-cli mcp`) that exposes the registry to AI agents:
    list and describe commands, read the tool's state, execute commands.
    Headless on the simulator, or connected to the running service, which
    accepts agents only when a station setting allows it, and only on this
    machine.
  - Agents are their own kind of user with their own token, never a person's
    login. They are read-only, unless a person at the station confirms
    each command (D58). Every agent command is logged like any other.

## How to follow along

Each goal document has a step checklist. A step is done when its code is
merged and its check passes on the bench hardware.

Releases follow the goals: a finished Goal N is tagged `v0.N.0`, and a fix
between goals is `v0.N.1`. The current release is `v0.25.0`. The
code of Goals 17 to 23 was on `main` before `v0.17.0` was tagged, so the releases
from `v0.17.0` to `v0.23.0` differ in little but their goals' last steps. Until 1.0, a
new release may change the format of device, behavior, recipe, or access
files; the goal document says what changed.
