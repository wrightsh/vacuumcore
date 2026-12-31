# Goal 18 — A simulated plant, and faults at run time

Status: done; steps 18.1 to 18.10, version 0.18.0 (2026-12-30). Written 2026-12-24 from the
user's description of the aim (below); accepted by the user the same day,
row by row under "Settled" (D186 to D191).

Written against the repository at 0.16.0 with Goal 17 in progress
(`main` at PR #151, steps 17.1 to 17.7 and 17.9 done). On the day it
was written Goal 17 reached step 17.14 (PR #157); what is left of it
(17.2a, 17.8, 17.15) waits for the E5CC.

## Where this stands (for whoever picks it up)

- The simulator is in `vc-sim` (step 18.2) and its cycle is three layers
  (step 18.3). The fault table is `crates/vc-sim/src/fault.rs`, with set
  and clear on `SimBackend` (steps 18.4 and 18.5). The snapshot and the
  description are in `crates/vc-sim/src/sim/plant.rs`, and `--sim-list` in
  `crates/vc-host/src/sim_list.rs` (step 18.6). The link is
  `crates/vc-sim/src/link.rs`, and `open_backend` gives its handle (step
  18.7). Faults by name and at a time are `crates/vc-sim/src/named.rs`, and
  the demo tool with faults `crates/vc-gateway/tests/demo_faults.rs` (step
  18.8). Step 18.10 was done after 0.17.0 (D186).
- This is the first of four goals with one aim. The other three are
  sketches in `ROADMAP.md`: the simulator window, trials, and state
  definitions. Read them before changing the scope of this one, since
  each later goal rests on something here.
- **The order, chosen by the user 2026-12-24:** Goal 17; this goal; the
  RF auto match (`goal-19-rf-auto-match.md`); the evaporator devices
  (`goal-21-evaporator-devices.md`); then the window, trials, and state
  definitions in the order the user wants them. The device goals come
  after this one so that each new kind's simulator model is written
  once, in three layers, with its faults.

## The aim, in the user's words

How do we judge that a tool's behaviors do what we want, in normal
operation and when faults happen? Testing on a real tool takes too long:
the fault conditions cannot be made by hand in any number. So the
judging is built on the simulator, and what it needs lives in the
simulator, apart from the main application, where that is practical.

Running many faults at many times through the behaviors is the easy
part. Saying whether each run did what we want is the hard part, and it
is the trials goal's. It needs three things from the simulator that are
not there today, and they are this goal:

1. Faults that can be caused while the tool runs, not only at startup.
2. A plant whose true condition can be read, beside what its sensors
   say.
3. A model in which "the valve did not move" and "the switch did not
   report" are different faults.

## Outcome

1. **A crate of its own.** The simulator moves from `vc-io` to `vc-sim`.
   `vc-io` keeps the `IoBackend` boundary; nothing above it changes.
2. **Three layers.** Actuation (what an output does to a thing), physics
   (pressures, temperatures), and sensing (what each input reads of
   them). The chamber follows where a valve is, not what its output
   says.
3. **Faults as data.** One table of the faults each model has, with a
   name, a layer, a value and its range, and a line of what it does.
   The command line, the bus file, the later window, and the later
   trials all read that table.
4. **Faults at run time.** A fault is set and cleared while the task
   runs, through a wait-free channel, or at a given time from the
   command line or the bus file.
5. **The plant's truth, readable.** A snapshot of the simulator each
   cycle: every position, speed, pressure, and temperature as it is,
   and the faults in force.
6. **What is simulated, printed.** `--sim-list` prints every model of a
   tool, what it reads and writes, and its faults, from the same data.
7. **Its cost, measured.** A kept example prints the simulator's time
   per cycle and how many times real time a tool runs with no pacing.

## Not in this goal

- **The simulator window.** This goal ends at the channel and the
  snapshot a window needs. Sketch in `ROADMAP.md`.
- **Trials, hazards, verdicts.** No run is judged here. Sketch in
  `ROADMAP.md`.
- **Any change to system states**, to a behavior file, or to what a
  device, an interlock, or a trip does. Where a fault shows that the
  tool reacts badly, the finding is listed in the step's result and a
  fix is a change of its own, as in Goal 16.
- New models: no plasma, no cooling water, no wafer, no noise on a
  reading, no roughing pump as a device. New simulated tools.
- Faults of Goal 17's instruments beyond the ones it has; they are
  listed in the same table as they are.
- A fault on the real bus. Nothing here is compiled into, or reachable
  from, the EtherCAT backend.

The simulator is a model for testing sequencing and equipment
protection. A run that passes on it shows the logic against the model,
not the hardware, and nothing here is a safety case (AGENTS.md, safety
rules).

## What is there today

- **Where** (before step 18.2): `crates/vc-io/src/sim.rs` (the bus, links, actuators,
  pumps, RF, chambers, the throttle valve) and `sim_port.rs` (Goal 17:
  the serial port, instruments, the heater). Configured by the `[sim]`
  sections of a tool's `bus.toml`, parsed in `vc-config`.
- **How it runs:** as the `IoBackend` of the cyclic task, one step a
  cycle in bus time. No clock, so a run is the same every time.
- **Faults it has:** `force_input` (any input held at a raw value),
  `set_gas_fault` (`delivers_pct`, `passing_sccm`),
  `set_instrument_fault` (silent, bad CRC, exception, late, input
  error), and `power_cycle_instrument`.
- **Faults only at startup.** In the applications these are reached
  only by `--sim-force`, `--sim-gas`, `--sim-instrument`, and the bus
  file. `open_backend` boxes the simulator into the cyclic thread and
  keeps no way to reach it. Only tests call the methods later, through
  `backend_mut()`.
- **Fixed at construction:** a chamber's leak, every conductance, every
  pump speed. A leak cannot start in the middle of a run.
- **The truth is private.** A chamber's pressure, an actuator's
  position, and a pump's speed are seen only through the inputs they
  write. A forced gauge hides the chamber behind it from everything.
- **One layer.** A chamber's valves conduct while their *outputs* are
  on (`on_bus[valve]`), whatever the actuator of that output is doing.
  So a valve that sticks cannot be modelled: forcing its switch makes
  the device fault, while gas still passes or stops with the output.
- **Bus loss is not in it.** `bus_state` is always operational; the
  tests of Goals 7 and 8 wrap the simulator to pull the cable.
- **Cost, measured 2026-12-24** on a shared cloud machine (not the
  target), release build, the demo tool (86 signals, 18 devices, 10 ms
  cycle):

  | | A cycle | Against real time |
  |---|---|---|
  | The simulator alone | 0.29 µs | 35,000 times |
  | The cyclic task with the simulator | 2.0 µs | 5,000 times |

  A simulated hour of the whole task takes 0.7 s. The simulator is
  0.003 % of a cycle, so a model a hundred times as heavy is still
  small.

## Design for this goal

### Where things live

```
crates/vc-io            − sim.rs, sim_port.rs; keeps IoBackend, Ports,
                          describe
crates/vc-sim           new: SimBackend and its models, the fault
                          table, the plant snapshot and description,
                          the link. Depends on vc-io for the trait
crates/vc-config        + `[[sim.fault]]` in the bus file
crates/vc-host          + `--sim-fault`, `--sim-list`; open_backend
                          returns the simulator's handle with a sim
                          backend
crates/vc-rt, vc-panel  tests and examples name vc-sim
apps/                   keep the handle; nothing is drawn from it yet
```

No new dependency outside the workspace: the ring and the triple buffer
are the ones `vc-api`'s `local` uses.

### Words

| Word | Meaning |
|---|---|
| Plant | What the simulator models behind the terminals: valves, pumps, chambers, gas lines, generators, instruments |
| Model | One part of the plant, made by one `[sim]` entry of the bus file: an actuator, a pump, a chamber |
| Truth | A value of the plant as it is: a pressure, a position. Not a reading |
| Reading | What an input carries of a truth, after the sensor and its faults |
| Fault | A named way one model departs from what it does when healthy, with at most one value |
| Target | The model a fault is set on, named as the bus file names it |
| Plant snapshot | Every truth and every fault in force, for one cycle |
| Handle | The other end of the simulator's link: commands in, the latest plant snapshot out |

### Three layers

Each cycle, in this order:

1. **Actuation.** Each thing an output drives moves one cycle: an
   actuator's position, a pump's spin, an RF generator's forward power,
   a link's lagging value, a heater's power. Actuation faults act here.
2. **Physics.** Each chamber takes one step from where the actuators
   *are*: a valve conducts while it is off its seat; the turbo pumps by
   its spin, as today. Physics faults act here (a leak, a line that
   delivers less).
3. **Sensing.** Each input is written from the truth: a switch from a
   position, a gauge from a pressure, a readback from a flow. Sensing
   faults act here, and a forced input last of all, as today.

- Today a `[[sim.actuator]]` entry exists to give a valve its two
  switches, so a valve with no switches has none: the demo's vent,
  foreline, and oxygen valves. Their outputs are wired, and the chamber
  names them. Once the chamber follows positions, each needs one, so
  the simulator gives it a position with no travel time. It does what
  it does today, and it can stick or leak like any other valve.
- An output that no model names stays what it is today: nothing follows
  it.
- **Gas enters at the MFC's real flow,** not at its reading (D190). A
  forced or broken reading changes what the task sees and nothing in the
  chamber. A gas line whose flow input no link drives has only its
  reading, and keeps using it.
- No bus file changes its meaning, and every shipped one loads as it
  did.

### What changes with no fault set

One thing, on purpose: a valve with a travel time conducts until it is
back on its seat, where today it stops conducting in the cycle its
output goes off. On the demo tool that is 0.4 s for the roughing valve,
0.8 s for the gate, 0.2 s for argon. It opens when it does today, in
the cycle the output is seen.

Step 18.3 lists every test whose numbers move, and by how much. A
change that is not this one is a finding.

One more change shows only when a reading is forced: `--sim-force
ai_mfc.ar_flow=0` no longer stops the gas (D190). `max_sccm=0` does.

### Faults as data

One table in `vc-sim`, read by everything that names a fault, accepted by
the user 2026-12-24 (step 18.4).

| Model, and its target | Fault | Layer | Value | What it does |
|---|---|---|---|---|
| Actuator, by its output: a `[[sim.actuator]]`, a valve a chamber names, a heater's contactor | `stuck` | actuation | | It stays where it is, whatever its output |
| Actuator with a travel time | `slow` | actuation | 1 to 100 times | Its travel takes that many times as long |
| Valve a chamber names | `leaks_by` | physics | 0 to 100 % | Shut, it still passes that share of its flow |
| Pump, by its start output | `stalled` | actuation | | It does not spin up, and runs down if it was turning |
| Throttle valve, by its position input | `stuck` | actuation | | It stays where it is |
| MFC, by its flow input | `stuck` | actuation | | Its flow stays as it is, whatever the setpoint |
| MFC | `wide_open` | actuation | | Its full flow, the top of its reading, whatever the setpoint |
| MFC | `max_sccm` | physics | 0 to 100,000 | Its flow gets no higher: a weak supply, or with 0 no gas, no power, or no setpoint signal |
| MFC | `leaks_sccm` | physics | 0 to 100,000 | Its flow gets no lower, also at a setpoint of 0; it enters through the gas valve |
| Gas line, by its flow input | `delivers_pct` | physics | 0 to 1,000 % | The share of the flow the MFC measures that enters |
| Gas line | `passing_sccm` | physics | 0 to 100,000 | Gas that enters whatever the MFC and the valve do |
| RF, by its forward input | `no_forward` | actuation | | RF on gives no power; the RF status input still says on |
| RF, by its reflected input | `reflected_pct` | physics | 0 to 100 % | In place of the bus file's share |
| Chamber, by its log gauge's input | `leak` | physics | 0 to 1,000 Torr·l/s | In place of the bus file's leak |
| Chamber | `pump_off` | actuation | | The pump behind its foreline stops |
| Gauge or MFC, by its input | `dead` | sensing | | It reads 0 V |
| Gauge, MFC, or plain link, by its input | `frozen` | sensing | | It keeps the reading it has |
| Gauge or MFC | `offset_v` | sensing | -10 to 10 V | It reads that much off |
| Instrument, by its name | `silent`, `bad_crc`, `input_error` | sensing | | As before (Goal 17) |
| Instrument | `exception` | sensing | 1 to 255 | As before |
| Instrument | `late_ms` | sensing | 0 to 60,000 ms | As before |
| Any input not from a serial port | `force` | sensing | raw, within its type | As before |
| Bus | `lost` | | | As with the cable pulled: the working counter is wrong, inputs keep their last values, nothing sent arrives, and every output is off after 100 ms |
| Plant | `air_lost` | actuation | | Every valve goes to rest, whatever its output, with or without a `[[sim.actuator]]` entry; the throttle valve is motor driven and does not, and a contactor is no valve |

- An MFC is a link that drives a gas line's flow. `delivers_pct` is its
  calibration: what enters over what it measures, so its reading looks
  right. `passing_sccm` is not the MFC's but the line's or the gas
  valve's: it enters with that valve shut. A slow MFC has no row, since it
  ends in the same device fault as `max_sccm` (D190).
- The 100 ms of `lost` are the terminals' watchdogs. One set to hold its
  last value (`watchdog = "hold_last"`) is not modelled, and `--sim-list`
  says so.
- A contactor needs no fault of its own: `stuck` set while it is on is a
  weld, and set while it is off is one that does not close. A heater
  follows its contactor and not the output.
- A target and a fault together name one model: `ai.ch1.value` is the
  demo's chamber to `leak` and its gauge to `dead`. A foreline need not
  have a gauge (the load lock's has none), so `pump_off` is the chamber's.
- Two at once on one part: a stuck valve or MFC stays where it is whatever
  else is wrong with it; no gas (`max_sccm`) beats a leak; `force` beats
  `frozen`, which beats `dead`, which beats `offset_v`.
- A raw value that `--sim-force` cannot give an input is refused with the
  range; before, it was cut to fit without a word.
- A switch that fails is `force` on its input; it needs no row of its
  own.
- A fault is a `Copy` value: a target, a kind, a value. Setting one
  allocates nothing.
- Each kind has, as data: its name, its title, its layer, its unit and
  range, and one line of what it does. A value out of range is refused
  by name; nothing is clamped.
- Several faults may be in force at once, on one model or on many.
  Clearing a fault puts the model back on its healthy rule from where
  it is now: a stuck valve that is released moves from where it stuck.
- The three setters of today become entries of the table. `power
  cycle` is an event, not a fault in force: a command of its own.

### Targets

A target is named the way the bus file names its model, as the
`--sim-gas` flag already does: an actuator by its output
(`do.ch1`), a gauge by its input, a chamber by its gauge's input, a gas
line by its flow input, an instrument by its name. The simulator knows
the bus and nothing of devices. That is the wall this goal keeps: a
screen that wants to say `chamber.v_rough` looks up which device has
that signal, outside `vc-sim`.

### The link

```
vc_sim::link(&bus, loopback) -> (SimHandle, SimBackend)
```

- **Commands in:** a bounded wait-free ring of `SimCommand`: set a
  fault, clear one, clear all, power cycle an instrument. A forced input
  is the fault `force`. The simulator takes what is waiting at the start of
  `receive`, so a fault is in force for a whole cycle or not at all.
- **Truth out:** a triple buffer of the plant snapshot, published at
  the end of `receive`. The handle always has the latest.
- **The description:** made once in `link`: every model, its target
  name, the signals it reads and writes, and the faults it takes.
- The handle is `Send`. An application keeps it; a test may still use
  `backend_mut()`, which the headless trials will too.
- A command that does not fit the ring (64) is refused to the sender,
  never waited for. So is a fault the table does not allow: the handle
  checks it. Only a fault for which no slot is free is found out by the
  simulator, and the snapshot counts those.

### The plant snapshot

Fixed size for a bus, allocated in `link`. For each model, its truth:

- Actuator, a contactor among them: position, 0 at rest to 1 actuated.
- Pump: speed, 0 to 1.
- Chamber: pressure and foreline pressure in Torr; the gas entering, in
  sccm. The throttle valve: its position, in %.
- MFC: its real flow. Gas line: what enters through it, in sccm.
- RF: forward and reflected power in the setpoint's electrical unit.
- A temperature controller: its temperature, and its output in %.
- Link: the raw value it gives its input.

And: the cycle; each fault in force with the cycle it was set (a fixed
number of slots, 32; one more is refused); each forced input is one of
them.

### In the cyclic task

The simulator runs inside the task, so the real-time rules hold for all
of it: no allocation in a cycle, with commands arriving and a snapshot
published; nothing blocks; the ring and the buffer are filled only in
`link`. The no-allocation test gains a cycle with each command.

Nothing is added to the task itself. On the real bus `vc-sim` is not
run.

### The command line and the bus file

```
--sim-fault <target>:<fault>[=<value>][@<seconds>]
--sim-list
```

```toml
[[sim.fault]]
target = "ai.ch1.value"     # the chamber, by its gauge
fault = "leak"
value = 5.0
after_s = 40.0              # optional: from the first cycle
```

- With `@<seconds>` or `after_s` the fault is set at that bus time,
  from a fixed list made at startup. This is how a fault at a known
  moment is shown before there is a window, and it is the same every
  run.
- `--sim-force`, `--sim-gas`, and `--sim-instrument` keep working and
  mean what they mean; each is one entry of the table.
- An unknown target or fault is refused by name, with the targets or
  the faults there are. The bus and the plant are `bus` and `plant`.
- The bus file's faults are set first, then `--sim-fault`'s, then the
  older flags'. `--no-loopback` leaves the bus file's out, as it does all
  that the file models. On the real bus none of them is read.
- `--sim-list` prints the description and exits, as `--where` does:
  each model, what drives it, what it writes, and its faults with their
  lines. It is the first answer to "what differs from a real tool":
  everything listed is modelled, and nothing else is.

### Files that change

- New: `crates/vc-sim`. Gone from `vc-io`: `sim.rs`, `sim_port.rs`.
- The bus file gains `[[sim.fault]]`; a 0.17 bus file loads as it did.
- No device, behavior, recipe, layout, or run file changes.

### Tests

- Every test of `sim.rs` and `sim_port.rs` moves with its code and
  passes; those whose numbers move by the change above are listed.
- Each fault of the table: set, its effect on the truth and on the
  readings, cleared, and the model healthy again from where it was.
- Layers: a stuck roughing valve passes no gas with its output on; a
  roughing valve with its open switch forced off passes gas and reads
  shut.
- A fault with a value out of range, an unknown target, an unknown
  fault: each refused by name.
- The link: a fault sent on the handle is in force the next cycle and
  in the snapshot; a full ring refuses; no allocation in a cycle.
- Two runs of one tool with one fault list give equal snapshots, cycle
  for cycle.
- Through the task, on the demo tool (the checks of step 18.8).
- `vc-host`: the new flags, each refusal; the three old flags give what
  they gave, but for D190.

## Steps

- [x] **18.1 Decisions and this document.** The rows under "To
  settle"; the roadmap's four entries; AGENTS.md's scope rule.
  *Check:* the user has accepted or changed each row.
- [x] **18.2 The move.** `vc-sim`, with `SimBackend` as it is. The
  kept example `sim_cost`.
  *Check:* every test passes with only its imports changed; the
  example's numbers on the development machine and the target are
  written here.
  *Result, 2026-12-24:* `sim.rs` and `sim_port.rs` moved, with nothing in
  them changed but their imports. `sim_cost` is an example of `vc-rt`,
  which has the task. On the target (i5-10505, an ordinary thread, not
  the isolated core), the demo tool, one simulated hour, five times: the
  simulator alone 0.43 µs a cycle, 23,000 times real time; the task with
  it, through `pump_down`, 3.8 µs a cycle, 2,700 times real time. Both are
  within the limits. No other machine was measured.
- [x] **18.3 Three layers.** Actuation, physics, sensing; an actuator
  for every valve a chamber names.
  *Check:* the simulator's tests; the list of numbers that moved.
  *Result, 2026-12-24:* `receive` is `actuate`, `step_physics`, and
  `sense`; only `sense` writes an input. No test in the repository had to
  change, so the list of tests whose numbers moved is empty. Four tests are
  new: a valve conducts until it is on its seat, a failed switch against a
  valve held shut, gas that follows the MFC and not its forced reading, and
  a gas line with no MFC.
  The old and the new simulator were run beside each other on the same
  random outputs, 2,000,000 cycles for each bus file, every input of every
  cycle compared. The demo's with its three travel times cut to one cycle,
  and the eight of the bench: no difference. So the closing valves are the
  only change with nothing forced. As shipped, the demo's `leak_check` takes
  16.69 s where it took 16.72 s, and `pump_down` (40.29 s) and `vent`
  (18.80 s) take what they took. `process` and the flow checks were not
  timed this way; their tests pass.
  Kept as it was: gas is in the chamber the cycle after its MFC moves.
  A serial port, with its instruments and heater, takes its whole step in
  `sense`, since what they are is seen only over the line; so a heater's
  power still follows its contactor's *output*, and a welded contactor
  cannot be shown yet. That is one more row to settle in step 18.4.
- [x] **18.4 The fault table,** and set and clear on `SimBackend`; the
  three setters of today as entries.
  *Check:* the user reads the table before the faults are built; then
  a test for each.
  *Result, 2026-12-24:* read and accepted by the user, with the points
  above. `FAULTS` is the table; `SimBackend` has `faults_of`, `set_fault`,
  `clear_fault`, and `clear_faults`. `set_gas_fault`,
  `set_instrument_fault`, and their types are gone; `force_input` stays for
  tests, and the three old flags set entries of the table. Every fault has
  a test of what it does and of what is left when it is cleared; one test
  goes through the table and fails on a row that nothing reaches; none
  allocates in a cycle. With no fault set it is the simulator of step
  18.3: the two were run beside each other as there, 1,000,000 cycles for
  each bus file, with no difference.
- [x] **18.5 Bus loss and `air_lost`.**
  *Check:* the wrapped simulators in the tests of Goals 7 and 8 can be
  replaced by the fault; whether they are is the user's choice.
  *Result, 2026-12-24:* `bus:lost` and `plant:air_lost`, on targets of
  their own. While the bus is lost it also says what the bench says of a
  pulled cable: no link and no slaves. The plant goes on meanwhile, and a
  loss of under 100 ms leaves the outputs on. When it is cleared the bus is
  back at once, where the bench takes 10 to 20 s. `air_lost` moves every
  valve and every other `[[sim.actuator]]` but a contactor; a tool with
  neither refuses it. Through the task on the demo tool: the valve faults
  after the task's three cycles, its output is off by the watchdog and
  stays off when the bus is back; and with no air an open valve faults.
  The wrapped simulators of the older tests stay as they are: they pass,
  and they lose the working counter alone, which is a case of its own.
- [x] **18.6 The plant snapshot and the description.**
  *Check:* `--sim-list` for the demo tool; the user reads it.
  *Result, 2026-12-24:* read by the user and found right.
  `SimBackend::describe` and `SimBackend::plant`.
  One function walks the parts for both, so a name and its value cannot
  part. The list gives each part, what moves it, what it writes, and its
  faults with their ranges; then the outputs that nothing follows, the
  inputs that nothing writes, and what no tool has. `vc-host` prints the
  device beside each signal; `vc-sim` knows none. It shows that the demo's
  hydrogen valve (`do_h2.ch1`) moves nothing in the simulator: it has no
  gas line. Corrected on the way: a lost bus switched the serial terminal's
  outputs off too, and an EL6021 has no watchdog; now only a terminal with
  one drops its outputs.
- [x] **18.7 The link:** the ring, the buffer, the handle from
  `open_backend`.
  *Check:* the link's tests; the no-allocation test.
  *Result, 2026-12-24:* `vc_sim::link` gives a `SimHandle` and the
  simulator. `open_backend` returns the handle with a `sim` backend and none
  with the real bus, and both applications keep it. A test sends every fault
  of the table both ways and finds the handle and the simulator of one mind;
  another sets and clears faults from its own thread while the task runs.
  Taking any command and publishing the snapshot allocate nothing.
  With a snapshot each cycle the simulator takes 0.64 µs on the target, was
  0.51, and the task with it runs at 2,200 to 2,400 times real time.
- [x] **18.8 The command line and the bus file; the demo tool with
  faults.** Each of these through the whole task, with the result and
  anything found written here:
  a leak of 5 Torr·l/s at high vacuum; a leak of 1 Torr·l/s at high
  vacuum; the roughing valve stuck during `pump_down`; the turbo
  stalled during `pump_down`; the chamber gauge dead at high vacuum,
  then a leak; air lost during `process`; the bus lost during
  `process`.
  *Check:* the user watches two of them in `vc-operator` with
  `--sim-fault …@<seconds>`.
  *Result, 2026-12-24:* the flag and `[[sim.fault]]`, and each case run
  through the whole task with the demo's own behaviors and recipes. "True"
  is the plant snapshot. The user watched two in `vc-operator` and found
  them right: the leak of 5 at high vacuum, whose trip came 0.68 s after
  it by the command log, and air lost at high vacuum.

  | Fault | What the tool did | True plant |
  |---|---|---|
  | Leak of 5 at high vacuum | The gate's trip after 0.7 s, shut 0.8 s later; state unknown | 0.1 Torr at the trip; the leak goes on behind a shut gate |
  | Leak of 1 at high vacuum | Nothing; state `high_vacuum` (finding 1) | 4 mTorr, 400 times the base |
  | Roughing valve stuck shut, `pump_down` | Failed after 2 s, `OpenTimeout` | Atmosphere |
  | Roughing valve stuck open, `pump_down` | Failed when it should close, `CloseTimeout`; foreline valve and turbo never started | The roughing pump goes on pumping |
  | Turbo stalled, `pump_down` | Failed 15 s after its start, `AccelTimeout`; the gate never opened | 0.05 Torr |
  | Chamber gauge dead, then a leak of 5 | Nothing; state `high_vacuum`, gate open, turbo at speed (finding 2) | 9 Torr after a minute |
  | Air lost in `process` | RF off within 0.1 s, the step held, flows to zero; gate and argon valve in fault; foreline and oxygen valves shown open (finding 3) | Every valve shut |
  | Bus lost in `process` | Halted in 3 cycles, every device in fault, Manual; nothing back with the bus | Every valve shut, RF off, turbo run down |

  Findings, listed and not changed:
  1. A state says what was reached and not what is: a chamber that drifts
     without a trip stays `high_vacuum`. This is the state definitions
     goal's.
  2. A gauge at 0 V reads as its lowest pressure (found in Goal 16), and
     here is what it can cost: the turbo at full speed open to 9 Torr. The
     capacitance manometer sees the pressure, and the gate's interlock does
     not ask it.
  3. A valve without switches is shown where it was told to be. With no air
     the foreline valve is shut behind a turbo at full speed and nothing
     says so. Its output stays on, so with the air back it opens by itself,
     and so does the oxygen valve.
- [x] **18.9 Documents:** architecture (a section "The simulator");
  AGENTS.md (a section of the same name); the README's simulator
  flags; the roadmap. The add-device skill's simulator step: a new
  kind's model is written in the three layers, with its rows in the
  fault table and a test for each.
  *Result, 2026-12-24:* written, with the comments of the demo's bus file
  that this goal made wrong. Findings 2 and 3 of step 18.8 are in the
  roadmap under "Not yet placed"; finding 1 is the state definitions goal's.
- [x] **18.10 On the target. The version.**
  *Check:* the acceptance criteria below.
  *Result, 2026-12-30:* no run was made for this step alone. The code of
  Goals 18 to 23 was on `main` when 0.17.0 was tagged, so a run on 0.17 and
  one on 0.18 would be one program twice.
  - **Timing:** the pair of Goal 17 step 17.15 stands for it, accepted by the
    user. Its run A is 0.16.0, from before this goal, and its run B has Goals 17
    to 23 in it: 0 overruns in both, maxima 77 and 78 µs, 99.9 % within 52 and
    55 µs (`docs/target-setup.md`, "Serial instruments on the target"). It
    gives what these goals cost together, and not this one's share.
  - **Outputs off** after closing, `kill -9`, and a pulled cable: seen by the user
    on 2026-12-28 and 29 (Goals 22 and 23), with this goal's code. No code of the
    program has changed since, only its tests, the bench's files, and documents.
  - **Cost,** on the target, the demo tool, one simulated hour, five times: the
    simulator alone 0.73 µs a cycle; the task with it 3.57 µs, 2,799 times real
    time. Both are within the limits. The simulator took 0.43 µs in step 18.2,
    before the snapshot and the later goals' models.
  - The rest was checked in steps 18.4 to 18.8, and its tests pass.

## Acceptance criteria

Nothing lost:

- Every tool folder in the repository starts on the simulator as it
  did. The demo tool's `pump_down`, `vent`, `process`, and both checks
  end as they did, in times within the change named above.
- `--sim-force`, `--sim-gas`, and `--sim-instrument` do what they did,
  but for a forced flow, which no longer changes the gas (D190).
- `cargo xtask ci` passes, the device documents and tool sheets
  unchanged.

Faults:

- Every fault of the table can be set and cleared while the task runs,
  from a test through the handle and from the command line at a time.
- A stuck valve and a failed switch differ in the plant snapshot and in
  what the chamber does, and are the same to the device at first.
- On the demo tool at high vacuum, by the model's numbers: a leak of
  5 Torr·l/s is more than the turbo's 2 Torr·l/s, the chamber passes
  0.1 Torr within about a second, the gate closes by its trip, and the
  chamber's state is `unknown`. A leak of 1 Torr·l/s settles near
  4 mTorr, nothing trips, and the state stays `high_vacuum`. The second
  is what the code does today; it is recorded as a finding for the
  state definitions goal, not changed.
- With the chamber gauge dead, a leak is not seen and the gate stays
  open (Goal 16's finding on a gauge at 0 V). The plant snapshot shows
  the true pressure. Recorded, not changed.
- Two runs with the same faults at the same times are equal, cycle for
  cycle.

What is simulated:

- `--sim-list` on the demo tool names every model and every fault, and
  a person who has not seen the bus file can say from it which parts of
  the tool are modelled.

Cost:

- On the development machine the simulator takes less than 10 µs a
  cycle on the demo tool, and the task with it runs at more than 1,000
  times real time with no pacing. Both numbers are written in 18.2 and
  again here.
- No allocation in a cycle of the simulator, with commands and the
  snapshot.

Timing and faults on the real bus:

- Two 30-minute runs on one day, one on 0.17 and one on this version,
  as D165 has it. This goal adds nothing to the task; the run is for
  the move.
- Closing the application, `kill -9`, and a cable pull leave every
  output off, as in every goal.

## Settled

Every row was accepted by the user on 2026-12-24, rows 11, 12, and 17
with what is said there.

| # | Question | Proposal |
|---|---|---|
| 1 | Where the simulator lives | A crate `vc-sim`; `vc-io` keeps the boundary |
| 2 | How a model is ordered | Actuation, physics, sensing, each cycle |
| 3 | When a valve conducts | While it is off its seat. Not in proportion to its position. |
| 4 | A valve a chamber names that has no `[[sim.actuator]]` entry, because it has no switches to simulate (the demo's vent, foreline, and oxygen valves) | The simulator gives it a position of its own with no travel time, so it does what it does today and can take `stuck` and `leaks_by`. No bus file has to change. |
| 5 | What a fault is | A target, a kind from one table, and at most one value; several at once |
| 6 | How a target is named | As the bus file names its model, by signal. No device names in `vc-sim`. |
| 7 | How a fault reaches a running simulator | A wait-free ring into `SimBackend`, taken at the start of a cycle |
| 8 | How the truth is read | A fixed-size plant snapshot through a triple buffer, each cycle |
| 9 | A fault at a time | `@<seconds>` on the flag and `after_s` in the bus file, in bus time |
| 10 | The old flags | Kept, each an entry of the table |
| 11 | Bus loss | A fault of the simulator; the tests' wrappers may stay. **Chosen by the user:** outputs go off after 100 ms |
| 12 | `air_lost` | One fault for the whole plant; every valve is taken to be pneumatic. **Chosen by the user:** also the valves with no `[[sim.actuator]]` entry |
| 13 | Is a set fault logged | Not by `vc-sim`. The window goal decides whether the command log has a line for it |
| 14 | A finding about the tool | Listed in the step's result; a fix is its own change, as in Goal 16 |
| 15 | The first set of faults | The table above; the user strikes or adds rows in 18.4. |
| 16 | The cost limits | 10 µs a cycle and 1,000 times real time, on the development machine |
| 17 | What enters the chamber when an MFC's reading is wrong, and which faults an MFC has | **Chosen by the user:** the real flow enters; the MFC rows of the table |
| 18 | The release | 0.18.0, after 0.17.0; step 18.10 waits for it |

## Risks

| Risk | Mitigation |
|---|---|
| The move collides with what is left of Goal 17 | Its code is merged to step 17.14; step 17.8's change to the simulated controller is made in `vc-sim` if this goal is first |
| The layers change how the demo tool runs | One named change; every moved number is listed in 18.3; anything else is a finding |
| A pass on the simulator is taken for proof on hardware | The fixed words above and in AGENTS.md; `--sim-list` says what is modelled, so what is not is plain; bench confirmation of chosen faults is in the trials sketch |
| A fault is set on a real tool | `vc-sim` is behind the `sim` backend only; the handle does not exist with the EtherCAT backend |
| The fault table grows without end | The first set is read by the user before it is built; a new fault needs a row, a line, and a test |
| Faults find bugs and the goal grows | Findings are listed and fixed in their own changes |
| The simulator's cost grows unseen | The kept example, and its two numbers in the acceptance criteria of this and each later simulator goal |
| The plant snapshot is taken for something control may read | It leaves by the handle only; nothing in `vc-rt`, `vc-system`, or `vc-gateway` is given it |
| Signal names are hard to read as targets | The description carries each model's signals, so a screen can show device names; `vc-sim` stays below devices |
