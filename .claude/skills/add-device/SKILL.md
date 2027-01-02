---
name: add-device
description: Add a new device type to VacuumCore — a state machine in vc-device with its config section, simulator model, cyclic-task wiring, its place in software interlocks and behavior trees, panel and operator screens, demo-tool entry, docs, and a bench hardware test. Use when a goal step says to add a device (a pump, gauge, controller, generator, heater, …), when someone asks for a new device type, or when an existing device needs a new signal role or command. Written from Goal 4 steps 4.7 to 4.10 (gauge, MFC, turbo pump, RF generator); interlocks from Goal 6; behaviors from Goal 7; trips from Goal 8; recipes from Goal 9; readings on the run screen from Goal 10; abort, hold, and retry from Goal 11 (throttle valve); logged readings from Goal 12; its device document from Goal 16; a kind on the registers of a serial instrument from Goal 17 (temperature controller); the simulator's layers and faults from Goal 18; its place in the simulator window from Goal 22; its lines in the trials from Goal 23; bench scripts that also run on the simulator from Goal 21.
---

# Adding a device type

A device is a state machine that the cyclic task steps between input read
and output write. Adding one touches every layer, in this order. Each layer
compiles and tests before the next, so the compiler finds the next place
to change (`match` on the new variant fails until it is covered).

Read `AGENTS.md` first (real-time, safety, and theme rules), then the
goal document's section for the device. The examples to copy from are the
four Goal 4 devices: `gauge.rs` (inputs only), `mfc.rs` (analog out and
in), `turbo.rs` (digital, timed rundown), `rf.rs` (two outputs, six
inputs, a value command, a mode output). The newest is the Goal 11
throttle valve, `throttle_valve.rs` (a value command where 0 means
open, limit switches, its own unit).

## 0. Settle the behaviour before writing code

- List what the goal document leaves open, and **ask the user** with
  `AskUserQuestion` (at most four questions, the recommended option first
  with "(Recommended)"). The questions that came up every time:
  - What a new command does in each state: refused, ignored, or a restart
    (a new setpoint while controlling: settle or ramp again?).
  - What Reset leaves behind: outputs off; setpoint kept or cleared; a
    timed wind-down (turbo rundown) before the resting state.
  - `on_fault`: which choices (`off`/`zero`, `hold`, or none, as for RF)
    and the default. Bus loss always forces outputs safe, whatever it says.
  - Tolerances: % of full scale, % of setpoint with a floor, or absolute.
  - Which inputs are required, which optional, and which are only shown.
  - Which faults apply in which states (only while running, or always).
  - **Interlocks (Goal 6, D66).** Always ask; they are reviewed with the
    user for every kind, never decided alone:
    - Which commands move the device away from its safe state? Those can
      be interlocked. Stops, offs, Reset, and a setpoint of zero never
      can. Is the device two-way, like a valve or a two-position device,
      where either direction can do harm (a gate valve closing on a robot
      arm)? Then both directions can be interlocked.
    - Which settled states may another device's interlock require of it
      (`stopped`, `at_speed`, `on`, …)? Moving states and Fault never.
    - Does it give a reading another device could need a threshold on, as
      a gauge's pressure does? That needs a new condition form; say so and
      plan it, rather than reusing `below`/`above` for another unit.
    - Which command may an interlock send when its conditions are lost
      (`on_lost`, Goal 8, D92), and which command does it undo? It takes
      the device to a settled state, needs no value, and is never Reset.
      In which states is there nothing to send (already there, or on the
      way)? It must never
      switch an output on (D95).
    - Show all three lists as tables, as in the Goal 6 and
      Goal 8 documents, and get a yes.
  - **Abort and hold (Goal 11, D116 to D118).** Which command brings
    it to rest in an `on_abort` or `on_hold` (off, zero, open, close),
    and with which `until`? It is usually the trip's command or the
    towards-rest one, but it may be different: the demo's `on_hold`
    opens the throttle valve, which has no trip. Do short excursions
    stay in the settled state until the deviation time, so a counting
    wait's `while` does not lose it on a blip? Agree what the demo's
    process does with the kind on a hold and on an abort.
  - **What the kind assumes of the hardware (Goal 16, D169).** What does it
    believe that no input shows: that an input which is on is true, that
    the hardware goes to rest by itself with the outputs off, that it is
    at rest when the program starts? What happens if that is wrong? Each
    becomes an assumption in the kind's document (step 10), which the user
    approves, so ask now what the user would not accept.
  - **Readings (Goal 10, D112).** Which numbers does it have for the run
    screen's variable table, and which of them is a setpoint (what it is
    told) rather than a measurement? Only numbers in the device's unit:
    a turbo's at-speed is a state, and it has no reading. The same list
    is what a behavior's log shape can record (Goal 12, D133), so ask
    too which of them the demo's process should log.
  - **An instrument on a serial line (Goal 17, D177).** Are its signals
    registers? Then ask what must be off when the line is cut, the bus is
    lost, or the program ends, and which real output switches it: that
    output is another device, and the two are tied by interlocks. Ask what
    the instrument does by itself when it hears nothing, and whether it is
    to stop or to run on when VacuumCore starts and stops (D178). See "A
    kind on register signals" below.
- Ask whether the user's icon set has one: `gh api
  repos/OpenToolController/OTC_Icons/contents/device_icons`. The user owns
  that repository, so following its icons is within the clean-room rule;
  note that in the decision.
- Smaller choices you make yourself: say so in the reply and in the
  decision.

### A kind on register signals (Goal 17)

The temperature controller (`temperature.rs`, D181) is the example. The
device sees signals and does not know of the line, so every step below is
the same. What differs:

- **The instrument's file comes first,** `catalog/<maker>/<type>.toml`, from
  a public manual named in it. The first `[[read]]` holds what the device
  must know soonest: its measurement, its alarm. What it needs to judge
  itself is not in a slower read.
- **An output is a message.** It takes about a tenth of a second, can be
  lost, and is not undone by a lost bus. The state machine must not count
  on it: `off` is "told to stop". What did not happen shows in a time-out or
  a measurement, never in the output.
- **An invalid input is also a silent instrument,** but only after its
  `stale_ms`, 1 s by default. A fault that must come sooner needs a wire.
- **Its assumptions** (step 10) say that the instrument keeps its last
  command, and what removes the power.
- **Simulator** (step 4): without a model an instrument is only its
  registers, which read back what was written. A model goes in
  `crates/vc-sim/src/sim_port.rs`, and its faults are rows of the table
  on `Model::Instrument`, set with `--sim-fault <name>:<fault>`; `force`
  does not take a serial port's inputs.
- **A second make of a kind that is there** needs no new kind: its file, a
  face of `Controller` in `sim_port.rs`, its name in `SIM_CONTROLLERS`, and the
  tests of `temperature.rs` on both (the Omega CNPT, Goal 24). A manual is not enough: see on
  the real one that it follows the set point register that is written, what
  it reads with its sensor open, and what it does after a power cut.
- **Tests** (step 5): the line needs seconds of bus time for its first
  answers. Beside the usual faults: the instrument silent, back, and
  power-cycled; see `crates/vc-rt/tests/temperature.rs`.
- **One that runs on** by itself (`at_start = "adopt"`, D184) needs what no
  kind has yet: to begin in the state the instrument is in. Plan it with the
  user; the device file refuses such a register until then.

## 1. State machine (`crates/vc-device/src/<device>.rs`)

- Plain data and one `step(now, inputs, command) -> <Device>Step`; a
  `status(now) -> <Device>Status`; `clear_output()` for "All off". No
  allocation after construction, no clock, no bus (`forbid(unsafe_code)`).
- Types: `<Device>Config` (durations as `BusDuration`), `<Device>Command`,
  `<Device>State` with `refusal(command, …) -> Option<&'static str>` (the
  one rule `step`, the API, and the screens all use), `<Device>Fault`,
  `<Device>Inputs` with `valid` and `bus_lost`, and a `Copy` status with
  `elapsed`/`timeout` while timed and the last completed time.
- Rules that bit us:
  - **Every fault and bus loss leaves outputs safe** (unless `on_fault`
    says hold; bus loss never holds).
  - **A timed state ends on time whatever the inputs say.** The turbo's
    rundown stopped counting while inputs were invalid until a test caught
    it.
  - **Reset restarts every filter.** The turbo re-faulted at once after a
    Reset because the conflict filter was still timed from before the
    fault; found on the bench, where relay contacts take cycles to open.
  - Debounce status inputs with a filter (`input_filter_ms`, default
    50 ms); the `Since` helper in `rf.rs` is the pattern.
  - Faults that only make sense while running should not fire at rest
    (an idle MFC with no readback is not a fault).
  - Not a finite number in a value command is rejected, never clamped.
- The task steps a device with a command twice in one cycle, first with the
  inputs alone and then with the command, at the same time (Goal 25, D236). Count
  an edge or a pulse once, and time a filter from bus time, never by steps. Add the
  kind to `crates/vc-device/tests/two_steps.rs`, which checks it.
- Unit tests in the same file: every state, every fault, each `on_fault`
  setting, refusals, Reset, bus loss, invalid inputs, filters riding out a
  short glitch and firing on a long one. Export the types in `lib.rs`.

## 2. API (`crates/vc-api/src/device.rs`)

- `DeviceKind::<Device>`, its `commands()` list (a value command appears
  once with a placeholder value; `accepts` compares variants), new
  `DeviceCommand` variants (`value()` and `with_value()` for value
  commands), and `DeviceStatus::<Device>` in `is_fault`, `is_alarm`,
  `refusal`, `initial`, and `setpoint`.
- The lists in `crates/vc-api/src/lists.rs` (D167): the kind's word in a
  device file, a `listed!` list of its states and one of its faults, and
  its arms in `states`, `faults`, `state_name`, `fault_name`, `in_state`,
  and `kind`. A settled state's name is its `ConditionState`'s.
- `DeviceDescription.range` gives a value command's bounds to the screens.
- `DeviceKind::value_places` (`crates/vc-api/src/interlock.rs`) lists
  where a recipe parameter can stand in for one of the kind's values:
  each command that takes a value (`ValuePlace::Command`), and for a
  reading a condition compares, `ValuePlace::Threshold`. Every value
  command must be there (step 7 checks it).
- `DeviceKind::readings` and `DeviceStatus::reading`
  (`crates/vc-api/src/reading.rs`): the numbers the device has in its
  own unit, for the run screen's variable table (Goal 10, D112). What it
  is told comes first (`Reading::Setpoint`), then what it measures. A
  reading is a number; a state (at speed, on) is not one. A new kind of
  number is a new `Reading` variant with a name, a title, and whether it
  is a setpoint. Settle the list with the user in step 0, as the
  interlock tables are.
- The same two functions are all process data needs (Goal 12): a log
  shape's entry is a `device.reading` variable, the cyclic task reads
  its value through `DeviceStatus::reading` when it makes a row
  (`crates/vc-system/src/recording.rs`), and the file's column takes the
  reading's title and the device's unit. A reading with no value this
  cycle (a gauge out of range) is recorded as no value, which the chart
  draws as a break, so return `None` rather than a made-up number.

## 3. Device file (`crates/vc-config/src/devices.rs`)

- A `DeviceSpec` variant, its `signals()` roles (these become ownership:
  a raw command to an owned output is rejected), new `RawDevice` keys
  added to `given()` (bump the array length), and a `<device>_spec` that
  starts with `d.only(cx)`.
- The kind's keys in `crates/vc-config/src/device_keys.rs` (D167): each
  with its type, whether it is needed, its default, and when it applies.
  `d.only` refuses by name every key that is not there.
- Use `cx.signal` (it takes the direction and kind from the table, and
  checks that no other device claims the signal), `cx.required`,
  `cx.duration` (at least two cycles), and for a key with a default
  `cx.choice`, `cx.ms_or_default`, `cx.number_or_default`, or
  `cx.default_unit`; never write a default in the `<device>_spec`. Linear scaling stays in the bus file; check that
  related analog signals share a unit.
- Add the kind to the dispatch in `build` and to the "is not …" message,
  and a small file of it to `samples()` in the tests, which then check
  its key table.
- `ResolvedDevice::value_range` gives, for each place of step 2's
  `value_places`, the values the device takes there (a full scale, a
  maximum power, a gauge's span), and `unit` its unit. A recipe
  parameter read there is limited to that range (D96); a kind that left
  one out would let a recipe through that the device refuses at run.
- Tests: the bench file resolves to the expected spec; a table of bad
  files, each saying which key is wrong; the new keys refused on another
  type.
- A bench set-up `tools/bench/<device>/`: `devices.toml`, a `tool.toml`
  (`name = "bench-<device>"`; `bus = "../bus.toml"` unless signals need
  scaling, when the folder has its own `bus.toml`), with constants in
  `lib.rs` and a bus file of its own in the watchdog test in
  `tests/configs.rs`.

## 4. Description and simulator (`crates/vc-io`, `crates/vc-sim`)

- `describe.rs`: the kind, unit, `range`, and any command filtering.
- A simulator model if the device needs one. Read "The simulator" in
  `AGENTS.md` first. Its bus file entry is a `Sim<Model>` in
  `vc-config/src/bus.rs` (raw struct, checks, and `driven()` so no input
  has two sources). A plain input that follows an output is a `[[sim.link]]`
  and needs no model; it can lag (`lag_ms`).
- The model is in `vc-sim/src/sim.rs`, in three layers (D187): what the
  output drives moves in `actuate`, what follows from where it is goes in
  `step_physics`, and its inputs are written in `sense`. A valve or a
  contactor it depends on is an `Actuator` (`actuator_of`), not an output,
  so that one that sticks is felt.
- **Its faults, as a table for the user first** (`AskUserQuestion` or a
  table in chat): for each, whether the thing itself fails or only its
  reading, its value and range, and what the device then sees. Every fault
  of the state machine should have a fault of the plant that causes it.
  Leave out one that ends as another does.
- Then for each: a `FaultKind` if none fits, a row in `FAULTS`
  (`fault.rs`), its `Model` in `names`, and what it changes in `put`. A
  gauge or a link takes `dead`, `frozen`, and `offset_v` by being a
  `Sensor`. A test sets it, checks the true plant and the reading, clears
  it, and checks both again.
- Its part in `sim/plant.rs`: a `PartKind`, its true values in `walk`, its
  entry in `part`, and `is_of`. The tests `every_row_of_the_table_has_a_target`
  and `a_description_covers_the_table_and_the_snapshot` fail until a bus
  file they read has one. Show the user the new part of `--sim-list`.
- Its place in the simulator window (Goal 22, `crates/vc-simview`): what it
  belongs to and as what, in `owner` (a `Seat`), or nothing, and it goes under
  "Other parts"; where a new seat is drawn, in `plan.rs`; its words in
  `words.rs` (`truth`, `kind`, `share`); and a symbol in `symbols.rs`, or its
  name in `these_kinds_have_only_the_plain_box`. If gas goes through it, a
  `Route` in `sim/plant.rs` and its flow in `Flows`. The tests of the crate read
  the demo, the evaporator, and the bench heater. Then look at it with
  `--sim-window`, in both themes.
- Ask the user how the volumes around it are joined before modelling them.
  Goal 21's first cryo pump had its inside as a chamber of its own; the user saw
  that a cold pump pumps that space out too (D213).
- Run `sim_cost` (`cargo run --release -p vc-rt --example sim_cost`) before
  and after: under 10 µs a cycle for the simulator alone.

### Its lines in the trials (Goal 23, `crates/vc-trials`)

The trials ask what is true of a device, so a kind says where that is. Read "The
trials" in `AGENTS.md` first. These do not compile until the kind is there:

- `behind` in `actual.rs`: the true values behind the device, from the part of
  the simulator that has its signal, with the names a hazard is written with
  (`position`, `speed`, `entering`). None, if nothing is simulated of it.
- `state_on_plant` in `on_plant.rs`: for each settled state, the true value that answers it,
  or `None` with a comment: judged by the reading only. For a value that lags towards 0,
  such as power or gas, "none" is less than a reading could show, as `NO_POWER` and
  `NO_GAS` are, and not exactly 0.
- For a new `Reading`, its line in `behind` in `judge.rs`: the true value that a log
  entry is compared with, or that it is what the device is told.

These compile without it, so look at each:

- `threshold_on_plant` in `on_plant.rs`, if a behavior can wait for its value to be
  above or below something.
- `driven` in `authored.rs`, if one output switches it on and off. Then a hazard can name
  that output on a tool where nothing is simulated behind the device.

Then `cargo xtask trials --tool <tool> --list` prints what a hazard can name. Show the
user the kind's part of it, and add the kind to `crates/vc-trials/tests/on_plant.rs`.

## 5. Cyclic task (`crates/vc-rt/src/task.rs`)

- A `Machine` variant; in `Device::new`, map the spec onto `outputs`,
  `output_scales`, `invert_outputs`, `inputs`, `scales`, and `invert`
  (raise `INPUTS`/`OUTPUTS` if needed); cover it in `all_off`, `status`,
  and `step`, where `Pending::AllOff` becomes the safe command.
- `crates/vc-rt/tests/<device>.rs` on the simulator with a `Pullable`
  backend (copy one): every fault, All off, bus loss, and for an output
  device, shutdown and drop leaving outputs safe on the wire.
- A case in `tests/no_alloc.rs` that drives every state and fault.
- For a device of the demo tool, the plant's new faults through the whole
  task in `crates/vc-gateway/tests/demo_faults.rs`: what the tool did, and
  the true plant beside it. What it handles badly is a finding for the user,
  not a fix to slip in.

## 6. Interlocks and trips (Goals 6 and 8)

A kind takes part in interlocks through three lists in
`crates/vc-api/src/interlock.rs`; everything else (the device file, the
check in the cyclic task, the override latch, the gateway, the tray
section, the canvas badge, the log) is generic and needs nothing. Fill in
the lists from the answers in step 0:

- `DeviceKind::interlockable`: the kind's arm, `matches!` on the
  commands that move it away from its safe state.
- `DeviceKind::condition_states`: the kind's settled states. For a new
  state, a `ConditionState` variant, its `name()` (the device-file word),
  and its arm in `ConditionState::holds` (the state machine's own state,
  so a fault or a move never holds).
  A word for several settled states (`ready`, for a match in auto or
  holding) is one too, listed in `ConditionState::is_group`.
- `DeviceKind::trips`: the kind's arm, a `Trip { command, blocks }` per
  command, and its states in `Trip::done` (already there, or on the way;
  never Fault). `done` falls through to false, so the compiler does not
  point at it, and a missing arm sends the command every cycle. A value
  command is sent with its off value; give it its name in `trip_label`
  (`crates/vc-api/src/device.rs`).
- The first two lists' tests in the same file: `interlockable_commands_match_the_goal_6_table`
  and `condition_states_match_the_goal_6_table` get the kind's row, and
  `no_reset_stop_or_off_can_be_interlocked`
  must still pass. Then the tables in the Goal 6 document and a line in
  the kind's decision.
- The trips' tests in the same file: the kind's row in
  `trips_match_the_goal_8_table`. Then the table in the Goal 8 document.
- `switches_on` in `crates/vc-config/src/interlocks.rs`: the kind's
  commands that switch an output on, so the file refuses them as
  `on_lost` (D95). The kind's case in `no_trip_switches_an_output_on`
  (`crates/vc-rt/tests/interlocks.rs`) must pass.
- `kind_of` in `crates/vc-config/src/interlocks.rs` matches `DeviceSpec`;
  the compiler points at it.
- A value command where zero is off (as `SetFlow` is) is interlocked only
  above zero. That rule is written out in four places; add the new
  command to each: `blocked` in `crates/vc-rt/src/task.rs`,
  `InterlockDescription::blocks` in `crates/vc-api/src/device.rs`,
  `checked_as` in `apps/vc-operator/src/tray.rs`, and the `SetFlow`
  mapping (and Flow off) in `Panel::set_access` in
  `crates/vc-panel/src/panel.rs`.
- A two-way kind: add its towards-rest command to `towards_rest` in
  `tray.rs` (Close and Return there now), so its tray says that All off and
  faults still move it.
- Tests:
  - `crates/vc-config/tests/interlocks.rs`: the kind in `DEVICES`, its
    interlockable commands in
    `every_interlockable_command_of_every_kind_loads`, one of its states
    named by another device's condition there, and a bad case for a
    command it must refuse (as `turbo.stop`) and a state it does not have.
  - `crates/vc-rt/tests/<device>.rs`: add `mod common;` and one test that
    calls `common::interlock_blocks_and_releases` with the bench file
    through `common::with_bench_interlock`, the interlocked command, and
    the command towards the safe state (see `tests/turbo.rs`).
  - For trips: the kind in `every_trip_of_every_kind_loads`
    (`crates/vc-config/tests/interlocks.rs`), and in
    `crates/vc-rt/tests/<device>.rs` one test that calls
    `common::trip_sends_on_lost` with the bench file and an `on_lost`
    line added after `common::with_bench_interlock` (see
    `tests/turbo.rs`).
  - `crates/vc-rt/tests/no_alloc.rs`: the kind's case loads its file
    through `common::with_bench_interlock` and forces the input off for a
    stretch that blocks one of its commands (see the turbo case).
- Bench device file: end `tools/bench/<device>/devices.toml` with a
  commented "interlock to try on the bench", in the same four lines as
  the others (`# [[device.interlock]]`, `# commands = `, `# require = `,
  `# reason = `), on a spare digital input the bench can play. The
  tests uncomment it; the bench check in step 12 uncomments it by hand.

## 7. Behaviors (Goal 7)

A kind reaches behavior trees through the tables of steps 2 and 6.
Nothing in the behavior code (`vc-config/src/behaviors.rs`, `vc-system`,
the editor) names a kind, so there is nothing to write; check that it
arrived:

- A `command` node names a command by its registry id
  (`device_command_id` in `crates/vc-api/src/registry.rs`), found among
  `DeviceKind::commands` by `DeviceKind::command_with_id`. A value command
  takes `"value"`.
- Its `until`, and a `check` or `wait_until` on the device, name a state
  of `DeviceKind::condition_states`, decided by `ConditionState::holds`.
  So the states a behavior can wait for are the settled states the user
  approved for interlocks in step 0. A kind with none, as a gauge, is
  waited on by its reading, which needs a condition form of its own (as
  `Condition::Pressure`): plan it with the user, as for interlocks.
- A device going to Fault (`DeviceStatus::is_fault`, step 2) runs its
  system's `on_abort`, or is caught by the running `hold` (Goal 11,
  D117; before, it failed the behavior, D76). So does a trip of one of
  its interlocks (step 6).
- The Behaviors tab's pickers (`apps/vc-operator/src/edit_panel.rs`) read
  the same lists.
- Its values reach recipes (Goal 9) through `value_places` (step 2) and
  `value_range` and `unit` (step 3). A tree reads a parameter at one of
  those places, and the device's range narrows the parameter's limits:
  nothing in the recipe code (`vc-config/src/recipes.rs`, the gateway,
  the Recipe tab) names a kind. A recipe's limits are process
  correctness, not a safety function: the device and its interlocks
  still check every command.

Its part in abort, hold, and retry (Goal 11). Nothing in that code
names a kind either; these follow from the earlier steps, so check them:

- **Retry sends Reset** to each device of the system that is in Fault
  and whose `refusal(DeviceCommand::Reset)` is `None` (`System::retry`
  in `crates/vc-system/src/lib.rs`), then runs the held step again on
  the next tick. The kind's Reset must clear every fault it can, restart
  its filters (step 1), and leave it where the step's first command is
  accepted. Where Reset is refused, Retry leaves the device in Fault,
  the step's command to it fails, and the step holds again.
- **`on_abort` and `on_hold` pass over a device in Fault**: a `command`
  node in them sends it nothing and does not wait for its `until`
  (D118). The kind's own `on_fault` (step 1) is what leaves it safe
  then, so every fault must leave its outputs as `on_fault` says.
- **A counting `wait`'s `while`** names the kind's settled states from
  `condition_states`. A state that flickers on a short excursion makes
  the step's time stop and start; better that it stays settled until
  the deviation time and then faults, as the MFC and the throttle
  valve do (`controlling`), so `grace_ms` is only for a real dropout.
- **A trip during a hold blocks Retry** while its conditions are lost
  (`RejectReason::TripLost`). Nothing to add for the kind beyond its
  trips in step 6.
- If the kind is in the demo tool's process, put the command that
  brings it to rest in the process's `on_hold` and `on_abort`
  (`tools/rie/behaviors/chamber.json`), each under an `all`,
  and add a case to `crates/vc-gateway/tests/demo_abort.rs`: its fault
  during a step holds it, and Retry resets it and runs the step for the
  time that was left; or an abort leaves it at rest.

Check it:

- `kind_index` in `crates/vc-config/tests/behaviors.rs` does not compile
  until the kind is added to it. Then
  `every_command_and_settled_state_of_every_kind_reaches_a_command_node`
  must pass: it puts every command and every state of every demo-tool
  device in a behavior and checks what each compiles to, and fails while
  no device of the kind is in the demo tool (step 9). If the kind is not
  going into the demo tool, add one in the test on a spare signal, as it
  does for the two-position device.
- `every_value_of_every_kind_reaches_a_recipe_with_its_devices_range`,
  in the same file, binds a recipe parameter at each of a demo device's
  value places and checks that its range is the device's, and that a
  recipe value above it is refused naming the device. It fails if a
  value command is missing from `value_places` or a place has no
  `value_range`. A kind with a value place must be in the demo tool, and
  in the list at the end of the test.
- On screen (the user looks, step 13): in the Behaviors tab, a draft of
  the device's system gets a `command` node; the device, each command,
  and each `until` state are in its pickers, and Save is accepted. For a
  kind with a value place, in a behavior with a recipe shape, the value
  field also offers the shape's parameters, and the Recipe tab shows the
  device's range beside the parameter.

Add the kind to a bench behavior:

- If the bench can play the device's other side, add the device to
  `tools/bench/small-tool/devices.toml` (system `bench`), with `[[sim.link]]`
  entries in `tools/bench/mfc/bus.toml` for the wires that play it, and a
  behavior to `tools/bench/small-tool/behaviors/bench.json`: a `command` node that
  moves it away from rest with an `until`, a `wait`, and one that brings
  it back with an `until`. `spin`, for the turbo pump, is the pattern. End
  at rest, so the next behavior and All off start from there.
- Then fix the lists this changes: the device names in
  `the_bench_tool_file_resolves_on_the_mfc_bus` and the behavior names in
  `the_bench_behaviors_resolve_against_the_bench_tool`
  (`crates/vc-config/tests/configs.rs`), and the device indices in
  `apps/vc-bench/tests/bench_behavior.rs` if the new device is not last.
- In `run_the_bench_behaviors` in `apps/vc-bench/tests/bench_behavior.rs`,
  start the behavior, play the device's inputs from the relays or
  loopbacks as its own bench test does (`Rig::play`), and check that it
  succeeds and the state it leaves. The test runs on the simulator with
  every `cargo test`, and on the bench in step 12.

## 8. Screens

- `crates/vc-panel/src/devices.rs`: the row text (state, fault, timing,
  last time), `value_text` for a reading, `command_label`; `kind_text` in
  `panel.rs`. A value command gets a field beside its button through
  `value()`/`with_value()`.
- `apps/vc-operator`: an icon in `icons.rs` (theme tokens only; state shows
  in shape as well as colour; shares of the icon's size as named
  constants, since `cargo xtask ci` refuses `Vec2::new(<number>, …)`), its
  dispatch in `manual.rs`, its title in `tray::kind_title` (the tray and
  the layout editor's panel both show it), and an `egui_kittest` test
  that drives it from the tray under both themes.
- The layout editor (Goal 14, D154) needs no code for the kind: it
  draws the icon through the same dispatch in `manual.rs`, lists a
  device with no place in its Device menu, and turns it a quarter turn
  with Rotate or R. So the icon must take a rotation (0, 90, 180, 270)
  if the kind's pipe runs through it, as a valve's does, and its
  reading must read well on each side the panel offers (right, left,
  above, below). Check both on the simulator: Edit on the Manual tab,
  select the device, turn it, change its reading's side, Discard.

- The run screen needs no code for the kind: its readings reach the
  variable table through `IoDescription::variables`, and
  `vc_panel::reading_text` draws them (a pressure as the Manual canvas
  setting says, any other number to three figures with the device's
  unit). Check a table row of each reading on the demo's Run tab.

## 9. Demo tool (`tools/rie/`)

- Simulated terminals in `bus.toml` (renamed, scaled signals) and the
  model; the device in `devices.toml`; a place in `layout.json`
  (D155: JSON, one device per line, an optional `note`). Write it by
  hand, or place the device in the layout editor on the simulator, Save,
  and copy its line from the saved file (beside the behaviors directory,
  in the per-user config directory) into `tools/rie/layout.json`:
  the repository's file is the demo's built-in layout, which the editor
  never writes.
- If the kind has readings: add it to the list of kinds the demo must
  have in `every_reading_of_the_demo_is_listed_and_read`
  (`crates/vc-rt/tests/systems.rs`), which also checks each reading is
  found by its name and has a value, and give it a row in
  `the_readings_of_each_kind_match_the_goal_10_design`
  (`crates/vc-api/src/reading.rs`). A row on the demo's run screen
  (`tools/rie/run.json`) is optional. If the user wants the
  kind's readings in the demo's process data, add them to the `log` of
  the behavior in `tools/rie/behaviors/chamber.json` and to the
  count in `crates/vc-config/tests/logs.rs`; the Behaviors tab's helper
  "Add the readings of the devices it commands" offers them too.
- The demo's trials change with it. A new fault that takes a value needs a
  `[[fault]]` line with its values in `tools/rie/trials.toml`, or an `[[untried]]` one
  with the reason; so does every other tool with trials that has the part. A state that a
  behavior ends on, and a rest, may have to name the device. Ask whether the kind
  brings a hazard. `cargo xtask trials --tool rie --authored` names what is
  missing; the `draft-trials` skill has the rest. The user reads the new cells and
  runs `--approve`, with their own hands: never run it.
- Then fix the counts this breaks: the layout tests in
  `vc-config/src/layout.rs` (the `chamber()` helper and the device counts)
  and the device count in `vc-config/tests/configs.rs`.

## 10. The device document (Goal 16)

Every kind has a document, and `cargo xtask ci` fails until this one does.
Follow the `document-device` skill for the new kind. It adds:

- the kind's arms in the scenario runner, `crates/vc-devdoc/src/run.rs`;
- `docs/devices/<kind>.scenarios.toml`, its behaviour as named scenarios;
- `docs/devices/<kind>.toml`, a line for each state, fault, key, command,
  and reading, and the kind's assumptions, with the answers to step 0's
  last question.

Then `cargo xtask device-docs` builds the document, the demo tool's sheet
(step 9 changed it), and the index. A surprise in a timeline of a kind that
is new is a bug to fix now, not a finding to list. The user approves the
assumptions, with their own hands: never run `--approve`.

## 11. Docs, then CI

- The goal document's device section: what was settled, a device-file
  example, the icon and tray. The simulator section if a model was added.
- A decision in `docs/decisions.md` (next D number) with the settled
  choices, the ones you made, and anything the bench found, including
  the kind's interlockable commands, condition states, and trips as the user
  approved them.
- `cargo fmt`, then `cargo xtask ci` clean. Its last part, the trials, takes
  some 10 minutes and fails until the user has approved what changed in them;
  `--no-trials` leaves them out while you work.

## 12. Bench check (the user runs it)

- `apps/vc-bench/tests/bench_<device>.rs`, `#![cfg(feature = "igh")]`,
  `#[ignore]`: wait for 100 quiet cycles after opening, play the device's
  other side through the loopback wires and relays, check every state and
  fault, print what a meter or LED should show, and **report the bus-loss
  count against a baseline at every step**, so a loss names its step.
- **Write the script once for any backend, and run it on the simulator with
  every `cargo test`,** the bus file's `[sim]` part replaced by the bench's
  wires, as `apps/vc-bench/tests/bench_evaporator.rs` does (Goal 21). It then
  reaches the bench with its own mistakes already found.
- **Read what is on the rail before writing the bus file** (`ethercat slaves`,
  which only reads). A terminal more or less than the file says stops the
  program at its start.
- **Timing is a pair of runs of the same set-up** (D165, D216): the program from
  before the change and the one with it, doing the same thing. Goal 21 compared
  two programs on two tools, and a failed pair could not say which of the two it
  came from. The line a run prints at its end has the spread of the delays and
  the time the work takes (D215); 10-minute runs are enough to look for a cause.
- **Copy the two programs out of `target/release`,** which any `cargo run`
  replaces, and check that each is the one it should be. Never build a worktree
  into the main checkout's target directory: cargo then takes the old build for
  the new one and says nothing.
- Give the user the command; only one program may hold the master
  ("Device or resource busy" means another one does). On the Debian 13
  bench machine pass `--rt-cpu 5`, the isolated core; plain `--rt` uses core 3.
- Ask for what only they can see: meter readings, LEDs, the screen. For a
  device with outputs, a `kill -9` with the outputs on.
- With the bench file's interlock: the blocked command is disabled with
  its reason, the override (as Service) lets it through, and Release,
  which asks first, ends it. Logging out does not.
- With `on_lost` added to it: with the device away from rest, taking the
  input away moves it, and the log has one `trip` entry.
- The bench behavior test with the device in it (step 7):
  `cargo test --release -p vc-bench --features igh --test bench_behavior
  -- --ignored --test-threads 1 --nocapture`.
- Record every run in `docs/target-setup.md`, failures and unexplained
  results included, as they happened.

## 13. Closing the step

- Tick the step in the goal document only after the user confirms the
  screen and the bench.
- Commit only when asked; never stage vim `.*.swp` files.
- Before pushing or editing a pull request, check it is still open (`gh
  api repos/wrightsh/vacuumcore/pulls/<n> --jq .state`). The user merges
  without saying so, and a merged PR does not take new commits.
