# Goal 11 — Abort, hold, and retry

Status: done; steps 11.1 to 11.13 done. Written 2026-12-11 (D115 to D124) from
four use cases the user described, and from the roadmap's notes on what
Stop leaves running (2026-12-02, 2026-12-05) and on what a step's time
counts (2026-12-02). The design was gone through with the user the same
day; the table under "Settled in step 11.1" says which decision holds
each choice.

## Outcome

A behavior that ends early leaves its devices where its author wants
them, and a process step that goes out of tolerance can be tried again.

1. **Abort.** A behavior can carry a second tree, `on_abort`. The Run
   tab's button for a running behavior is Abort, and Abort runs that
   tree: aborting `chamber.vent` closes the vent valve.
2. **A fault aborts.** A device fault, an interlock trip, or a failure
   of the tree runs `on_abort` too. With RF and gas on and the turbo
   pump faulting, RF and the gases go off: at once by trips in the
   device file, in Manual as in Behavior, and then by the process's
   `on_abort`.
3. **Hold and retry.** A `hold` node around a recipe step catches a
   fault or a failure inside it, runs its `on_hold` tree (RF off, gases
   off, throttle valve open), and waits for a person to choose Retry or
   Abort. Retry runs the step again: flows and pressure settle, RF comes
   on, and the step runs for the time that was left. The behavior says
   how many retries a run may have.
4. **The tool goes on.** A tool behavior that loads a wafer, runs a
   process, and unloads can still unload when the process was aborted:
   `on_abort` sets a state, and the tool's tree reads it.
5. **A behavior that must not be interrupted** says so, and nobody can
   abort it while it runs.
6. **A throttle valve.** A basic pressure-control device, modelled on
   the MKS 153E, so that the descum case can be run and tested.

## Not in this goal

A hold that ends by itself after a time. Resuming a held step from where
it stopped without settling again. A retry count per step. An abort that
is asked for during a behavior that cannot be interrupted and waits for
it to end: it is refused. Different `on_abort` trees for different
causes: one tree, which can branch on device states with `check`. An
`ignore` for trips (D94). A level per behavior for abort in
`access.toml`: it is set per system or in `[commands]`, as stop is.
Alarm history and acknowledgement of a hold (a future goal, D130). Recording each
step's real times as process data (Goal 12). Where a wafer is: a state
stands in for it. For the throttle valve: position control, the valve's
slipped status, and its lead and gain, which need RS-232.

Abort, hold, and retry are sequencing, like every behavior. An
`on_abort` tree and the trips under it are equipment protection and
process correctness. They are not a safety function and are never
documented as one (AGENTS.md, safety rules): they act only while
VacuumCore and the bus are running, and what must be off for a person's
safety is switched off by hardware.

## Bench hardware

The throttle valve needs one analog output (set point), two analog
inputs (pressure, position), two digital outputs (open, close), and two
digital inputs (the limit switches). The bench has them on the EL4002,
the EL3062, the EL2008 or the EL2624 relays, and the EL1008. Step 11.3
settles the wiring with what the user has: a 153E on the bench, with a
transducer or with its pressure input played from the second analog
output, or the simulator alone until one is there.

## Design for this goal

### Where things live

```
crates/vc-bt            + the `all` and `hold` nodes, the counting `wait`
crates/vc-device        + throttle_valve.rs
crates/vc-config        + on_abort, interruptible, hold, while: parse,
                          check, compile; the throttle valve's section
crates/vc-api           + RunStatus::Held, Aborting, Aborted, Halted;
                          the abort cause; the new events; the registry
                          ids; the throttle valve's commands, states,
                          and readings
crates/vc-system        + abort, hold, retry, and the tool's two aborts
crates/vc-rt            + routing a fault and a trip to the owner; the
                          throttle valve in the device loop
crates/vc-io            + the throttle valve in the simulator's chamber
crates/vc-gateway       + behavior.abort, behavior.retry, behavior.halt,
                          run.abort, run.retry; the log entries
apps/vc-operator        + Abort, Retry, and Halt on the Run, Behaviors,
                          and Manual tabs; the throttle valve's icon
                          and tray
apps/vc-bench           + Abort, Retry, and Halt on a system's row
configs/demo-tool       + the throttle valve, the trips, on_abort and
                          hold in the behaviors, a pressure in recipes
```

### Words

| Word | Meaning |
|---|---|
| Abort | End a behavior by running its `on_abort` tree. Replaces Stop on the screens |
| Halt | End a behavior where it is and move nothing: the Stop of D76 |
| Hold | A `hold` node caught a failure, ran `on_hold`, and waits for a person |
| Retry | The person's answer to a hold: run the held child again |
| Abort run | An abort of the tool's behavior |
| Abort process | An abort of one system's behavior while the tool's goes on |

### What ends a behavior

| Cause | Goal 7 to 10 | From this goal |
|---|---|---|
| A person's Stop | Halts; devices as they are | Is **Abort**: runs `on_abort`; ends Aborted |
| The root fails | Failed; devices as they are | Runs `on_abort`; ends Failed |
| A device of the system goes to Fault | Fails the behavior | The running `hold` node holds; with none, runs `on_abort`; ends Failed |
| An interlock trips a device of the system | Fails the behavior | The same as a fault |
| The tool's behavior is aborted, or its `run` node halted | Stops the system's behavior | Aborts it: `on_abort`; ends Aborted |
| Halt | | Ends where it is; ends Halted |
| The system is switched to Manual | Stops | Halts |
| All off, a lost bus | Stops; Manual | Halts; Manual. No `on_abort`: outputs are off |

A behavior marked `"on_device_fault": "ignore"` is as before: a fault of
its system neither holds nor aborts it.

### `on_abort`

```json
{ "name": "vent", "title": "Vent",
  "root": { ... },
  "on_abort": {
    "kind": "command", "title": "Close vent valve",
    "commands": [ { "device": "v_vent", "command": "valve.close", "until": "closed" } ] } }
```

- A second tree in the behavior's entry, checked, compiled, saved, and
  loaded with it. It may use every node its owner's trees may use,
  `set_state` included, and may read the recipe.
- While it runs the run status is **Aborting**. When it ends the
  behavior ends: Aborted after a person's or the tool's abort, Failed
  after a failure, a fault, or a trip. If `on_abort` itself fails, the
  behavior ends Failed with the state `unknown`, and the log says the
  abort failed and where.
- It runs as `"on_device_fault": "ignore"` does: a device going to Fault
  does not end it.
- **A device in Fault is passed over.** In `on_abort` and `on_hold`, a
  `command` node skips a device that is in Fault, its `until` with it:
  the device's own `on_fault` has acted. Without this the MFC whose
  deviation caused the abort would fail the node that zeroes the flows.
- **The `all` node.** A new standard node: it runs its children in
  order, goes on past one that fails, and fails at the end if any did.
  An `on_abort` that must close the gas valves whether or not RF went
  off is an `all`, not a `sequence`.
- An owner's file may give one `on_abort` at its top level, used by its
  behaviors that have none. A behavior with neither is halted on an
  abort, as today, and the Behaviors tab marks it.
- A second Abort while Aborting is refused. Halt ends an `on_abort`
  that hangs.
- Its commands go through the interlocks like any tree's. One that is
  refused fails its node.

### The `hold` node

```json
{ "kind": "hold", "title": "Hold on a fault", "max_retries": 3,
  "on_hold": { "kind": "all", "children": [
      { "kind": "command", "commands": [ { "device": "rf", "command": "rf.off", "until": "off" } ] },
      { "kind": "command", "commands": [
          { "device": "mfc_ar", "command": "mfc.set_flow", "value": 0.0 },
          { "device": "mfc_o2", "command": "mfc.set_flow", "value": 0.0 } ] },
      { "kind": "command", "commands": [ { "device": "apc", "command": "apc.open", "until": "open" } ] } ] },
  "child": { "kind": "sequence", "title": "One step", "children": [ ... ] } }
```

- In system and tool trees. It has one child and one `on_hold` tree.
- **It catches**, while its child runs: the child failing; a device of
  the system going to Fault; a trip of a device of the system. In a
  tool tree only the first can happen.
- **Then** the child is halted, `on_hold` runs under the rules of
  `on_abort` above, and the run status becomes **Held**, with the
  reason, the node, and the retries left. `on_hold` failing aborts the
  behavior.
- **Held has no timeout.** `on_hold` has switched off what must be off;
  the pumps go on. A fault while Held is logged and changes nothing.
- **Retry** sends Reset to each device of the system that is in Fault,
  then runs the child again from its start. A device that faults again
  holds again, and that counts.
- **Retry is refused** while a trip of the system's devices still has
  its condition lost, with the interlock's reason, and when
  `max_retries` is used up. Neither refusal counts.
- **`max_retries`** is required, 0 to 100, and is counted for the node
  over the whole run of the behavior, not per step: a `hold` around the
  child of a `steps` node allows that many retries in the recipe. With
  0 a hold can only be aborted.
- **Abort** while Held runs `on_abort`.
- Inside a `steps` node a retry repeats the step that was held.
- A `hold` node cannot be inside a `parallel` or another `hold`, so one
  at most is running. The file's check refuses it.

### A wait that counts

```json
{ "kind": "wait", "title": "Step time", "ms": { "param": "time" },
  "while": [ { "device": "rf", "state": "on" } ], "grace_ms": 500 }
```

- With `while`, a `wait` counts only in cycles where every condition
  holds. When they have not held for longer than `grace_ms` (default 0)
  it fails with "condition lost".
- Its count is kept when an enclosing `hold` node retries, so the
  retried step runs for the time that was left. The count is cleared
  when the wait succeeds, when its `steps` node moves to the next step,
  and when the behavior ends.
- A step's time, on the screens and in the log, is this count (replaces
  the rule of step 9.8). What comes before the wait still reads
  "setting up".
- A `wait` without `while` is unchanged.

### Run status, commands, and access

| Run status | Meaning |
|---|---|
| Idle, Running | As before |
| Held | A `hold` node waits for Retry or Abort |
| Aborting | `on_abort` is running |
| Succeeded, Failed | As before; Failed now follows `on_abort` |
| Aborted | Ended by an abort, after `on_abort` |
| Halted | Ended where it was (was Stopped) |

| Id | Target | Default level |
|---|---|---|
| `behavior.abort` | a behavior's owner | Service |
| `behavior.retry` | a behavior's owner | Service |
| `behavior.halt` (was `behavior.stop`) | a behavior's owner | Service |
| `run.abort`, `run.retry` (replace `run.stop`) | a behavior's owner | Operator |

`run.abort` and `run.retry` are `behavior.abort` and `behavior.retry`
with the check of D109: the behavior running is on the saved run
screen. There is no `run.halt`: Halt is on the Behaviors tab, at
Service. In `access.toml` the new ids are set where stop is today, for
a system or in `[commands]`; `*.stop` no longer reaches a behavior.

A system stays in Behavior after an abort, a hold, and a failure.

### `"interruptible": false`

- A key of the behavior. Abort is refused for everyone while it runs,
  with "<title> cannot be interrupted".
- An abort of the tool's behavior is refused while the system behavior
  it is running has the key, and accepted again when that one ends.
- A fault, a trip, and a failure still end it through `on_abort`: they
  have already happened. Abort is accepted while it is Held.
- Halt, switching to Manual, and All off are as always: the way out of
  a tree that hangs.

### The tool

- **Abort run.** The tool's running `run` node is halted, which aborts
  the system's behavior. The tool is Aborting from then on: it waits
  for the system's `on_abort` to end, then runs its own.
- **Abort process.** An abort of a system's behavior that the tool
  started. When the system's `on_abort` has ended, the tool's `run`
  node fails, and the tool's tree decides what that means:

  ```
  sequence
    run loadlock.transfer_in
    selector
      run chamber.process
      check chamber is process_aborted
    run loadlock.transfer_out
  ```

  With no selector the tool's root fails and its own `on_abort` runs.
- **Which one the operator gets** is the run screen's: a button for the
  tool's behavior aborts the run; a button for `chamber.process`, if the
  Admin put one there, shows Abort while the tool runs it and aborts
  only the process (D109).
- A system that is Held leaves the tool's `run` node Running. The
  tool's status line says "held in Chamber" with the reason.
- An unload reads the state `on_abort` set. With `unknown` its check
  fails and the wafer stays where it is for a person.

### States (revises D74)

A failure, a fault, a trip, and a halt set the owner's state to
`unknown` when they happen, as before. A `set_state` in `on_abort` or
`on_hold` after that stands when the behavior has ended. A failed
`on_abort` ends with `unknown`. A behavior's `on_abort` therefore ends
with a state of its own (`process_aborted`), which says "this was
aborted and brought to rest", and nothing more.

### In the cyclic task

- `on_abort` and every `on_hold` are part of the behavior's compiled
  tree: nodes of the same flat array, counted in its limits, arriving
  on the load ring with it. The retry count of each `hold` node and the
  count of each `wait` are fields of the run.
- A fault or trip of a system's device reaches the owner in the cycle
  it happens, as today; the owner gives it to the running `hold` node
  or starts `on_abort`.
- Abort, Retry, and Halt are commands on the queue, each with one
  outcome.
- Nothing allocates in a tick. `no_alloc` covers an abort, a hold, and
  a retry.
- A load is refused while a behavior it replaces is Running, Held, or
  Aborting.

### Events and the command log

New events on the behavior ring, each a log entry with names:
`aborting` (the behavior, the cause: a person, the tool, a failure, a
device fault, a trip), `aborted`, `abort_failed` (the node and reason),
`held` (the node, the reason, the step and its counted time, retries
left), `retried` (n of max), `halted` (was `stopped`). The request
entries for abort, retry, and halt carry the user and the level like
any command.

### Screens

- **Run tab.** A behavior button is Start; Abort while its behavior
  runs, disabled with the reason for one that cannot be interrupted;
  Retry and Abort while Held, with the reason, the retries left, and the
  step's time done; "Aborting" while `on_abort` runs. Retry stacks
  above Abort, so a button is at least 3 × 2 cells and a recipe
  selector 5 × 4 (the user, step 11.10, D126). Start, Abort, and Retry
  each ask first on a flag of their own: `confirm`, `confirm_abort`,
  `confirm_retry`.
- **Status line and Manual tab.** Held, Aborting, Aborted, and Halted
  beside the state, in colours of their own. New theme tokens follow
  the rule in AGENTS.md. With no device selected, the Manual tab's right
  side is the system's: its mode, state, Start, Abort, Retry, and Halt,
  what it runs, and its behaviors (the user, step 11.10, D126).
- **Behaviors tab.** `on_abort` is drawn under the root tree, and each
  `on_hold` beside its node, edited like any tree. Abort, Retry, and
  Halt at their levels. The properties of a behavior gain "can be
  interrupted".
- **`vc-bench`.** Abort, Retry, and Halt on a system's row.

### The throttle valve (`throttle_valve`)

A basic kind, added with the add-device skill, on the analog and TTL
interface of the MKS 153E (connector J1). The valve closes its own
pressure loop from a transducer wired to it; VacuumCore gives it a set
point and reads it back. No RS-232. Designed from MKS's public manual
and pin-out sheet (clean-room rule).

| Signal | 153E J1 pin | Role in the device file |
|---|---|---|
| Pressure set point, 0 to 10 V | 9, return 10 | `setpoint`, analog out |
| Pressure output, 0 to 10 V | 4 | `pressure`, analog in |
| Valve position output, 0 to 10 V | 6 | `position`, analog in |
| Manual open line | 19 | `open_output`, digital out |
| Manual close line | 18 | `close_output`, digital out |
| Open limit switch | 22, common 24 | `open_input`, digital in |
| Closed limit switch | 23, common 24 | `closed_input`, digital in |

- **Valve set-up:** dipswitch 7 on (analog set point), 8 on (pressure
  control), 9 on (0 to 10 V outputs).
- **Device file:** the roles above, all required. The device's unit is
  the one its set point and pressure are scaled in, which must be one
  pressure unit (Torr, mTorr, mbar, Pa), or Torr unscaled; set point,
  pressure, recipe values, and readings are in it (the user, step 11.2:
  the demo's in mTorr, as its pressure is shown). `full_scale` (the
  transducer's, in that unit; the set point is a share of it);
  `tolerance_pct` of the set point with a floor `min_tolerance` in that
  unit, as the RF generator's (at 10 mTorr on a 1 Torr transducer, 1 %
  of full scale would be the whole set point); `settle_ms`, `settle_timeout_ms`,
  `deviation_ms` as the MFC has; `travel_timeout_ms`; `input_filter_ms`
  (default 50, for both limit switches made at once); and `on_fault`,
  whose one value is `"off"`. Position is scaled in %, when scaled.

  ```toml
  [[device]]
  name = "apc"
  system = "chamber"
  type = "throttle_valve"
  setpoint = "ao_rf.apc_setpoint"
  pressure = "ai_apc.pressure"
  position = "ai_apc.position"
  open_output = "do_h2.apc_open"
  close_output = "do_h2.apc_close"
  open_input = "di_rf.apc_open"
  closed_input = "di_rf.apc_closed"
  full_scale = 1000.0     # mTorr, as the signals are scaled
  tolerance_pct = 5.0
  min_tolerance = 1.0
  settle_ms = 500
  settle_timeout_ms = 10000
  deviation_ms = 2000
  travel_timeout_ms = 3000
  ```
- **Commands:** `apc.open`, `apc.close`, `apc.set_pressure` (a value in
  Torr), `apc.reset`. Open and close drive their line and hold it; asked
  again on the way, the travel time does not restart. A set point
  releases both lines; a new one while Controlling settles again. Open
  or close while Controlling gives up control. Only Reset is accepted
  in Fault.
- **A set point of 0** is accepted and opens the valve (the user, step
  11.2): for a process run below what the valve and its transducer can
  measure and regulate, where the transducer may read slightly below
  zero. The set point is 0 V and the open line is driven as well;
  Settling ends at the open limit switch, within `travel_timeout_ms`,
  and Controlling at 0 has no deviation fault. So a recipe step with
  pressure 0 still reaches `controlling`.
- **States:** Idle, Open, Closed, Opening, Closing, Settling,
  Controlling, Fault. **Idle** (the user, step 11.2) is every output
  off, the valve left to itself: where it starts, and where Reset and
  All off leave it. All off leaves a valve in Fault in Fault, outputs
  off, until Reset. Idle has no faults, and no condition names it.
  `open`, `closed`, and `controlling` are its settled states for
  conditions and `until`.
- **Faults**, all VacuumCore's own, since this interface has no alarm
  output: travel timeout (the limit switch not reached), settle
  timeout, pressure deviation while Controlling, both limit switches
  made for longer than `input_filter_ms`, and invalid inputs or a lost
  bus while commanded. Every fault turns every output off.
- **Readings:** set point, pressure (both in its unit), position (in % open:
  the one reading not in its device's unit, `Reading::unit`).
- **Recipes:** `apc.set_pressure` is a value place; its range is 0 to
  `full_scale`.
- **Interlocks** (the user, step 11.2): `apc.open`, `apc.close`, and
  `apc.set_pressure` can each be blocked: it is two-way, like a gate
  valve, and a set point moves it too. Reset never.

  | Kind | Interlockable | Condition states |
  |---|---|---|
  | throttle valve | `apc.open`, `apc.close`, `apc.set_pressure` | `open`, `closed`, `controlling` |
- **Trips:** none. Open and close both drive an output on, which a
  trip may not (D95).
- **To check from the manual and at the bench in step 11.3:** the
  polarity of the open and close lines, and whether they need the
  EL2624's relays to be pulled low; what the valve does with every
  output off (set point 0 V, both lines released); which line wins if
  both are driven.

### Simulator and the demo tool

- The simulated chamber's pressure follows the gas flows and the
  throttle valve's position (the physical model of D89). A
  `[sim.chamber.throttle]`, only with a `turbo`, models the 153E
  itself: values cross the terminals as volts (0 to 10 V for 0 to
  full scale, and for 0 to 100 % open); a line on moves it at full
  speed (`travel_ms` end to end; both on hold it); otherwise its own
  loop moves it towards its set point, at 100 % a second for a
  pressure e times the set point, and a set point of 0 opens it. The
  turbo's speed is scaled by `closed_pct` + (100 − `closed_pct`) × the
  opening squared. With every output off it therefore opens, which the
  bench check in 11.3 compares with the real valve.
- Demo wiring: the set point on `ao_rf.ch2` (renamed `apc_setpoint`),
  pressure and position on a new EL3062 `ai_apc` at position 11, the
  lines on `do_h2.ch6` and `ch7`, the limit switches on `di_rf.ch6` and
  `ch7`. Set point and pressure scaled 0 to 1000 mTorr; 1.5 s travel,
  2 % of the turbo's speed shut. The simulator's own `full_scale` stays
  in Torr, the chamber's unit.
- `devices.toml`: `apc` in the chamber, between the gate valve and the
  turbo. Trips: RF off, and both flows to zero, when the turbo is not
  `at_speed` or the gate valve is not `open`.
- `chamber.vent`: `on_abort` closes the vent valve.
- `chamber.process`: a `pressure` step parameter; each step sets the
  flows and the pressure and waits for `controlling`, then RF on, then
  the counting wait. A `hold` with `max_retries` 3 around the step.
  `on_abort`: RF off, flows to zero, gas valves closed, throttle valve
  open, state `process_aborted`.
- `chamber.pump_down`: `"interruptible": false`, as the example of one.
- `tool.run_recipe`: the selector above, with `chamber.gas_off`
  standing in for the unload.
- The `descum` recipe: O₂ 50 sccm, the demo's O₂ MFC's full scale
  (the user, step 11.2), 10 mTorr, RF 500 W, 60 s.

### Tests

- `vc-bt`: `all`; `hold` catching, retrying, counting, refusing;
  a counting wait across a retry; `no_alloc`.
- `vc-device`: the throttle valve's state machine, each fault.
- `vc-config`: every new key, each refusal with the owner, the
  behavior, the node, and the key.
- `vc-system` and `vc-rt`: each row of "What ends a behavior"; the
  tool's two aborts; states after `on_abort`; a device in Fault passed
  over.
- `vc-gateway`: levels, `run.abort` against the run screen, the log.
- Screens with `egui_kittest`, by label.

## Steps

- [x] **11.1 Decisions and this document.** D115 to D124; the roadmap
  renumbered; forward references in AGENTS.md, `docs/architecture.md`,
  and `docs/target-setup.md` follow it.
  *Check:* this document leaves nothing open.
  *Result (2026-12-11):* settled with the user in conversation: the
  options, then each row below. Forward references in code comments
  were not looked for; step 11.12 does.
- [x] **11.2 The throttle valve: state machine, device file,
  simulator.** Add-device skill, as far as the cyclic task.
  *Check:* the device's tests; the demo tool's chamber holds a set
  pressure on the simulator.
  *Result (2026-12-11):* settled with the user: Idle, the tolerance as
  the RF generator's, all three moving commands interlockable, a set
  point of 0 opens. Built: `vc-device` `throttle_valve.rs`; `vc-api`
  kind, `SetPressure`, `apc.*` ids, the interlock tables, the readings
  (`Reading::Position` with its own unit); the device file; the
  simulated 153E; the cyclic task; the demo's `apc`. To compile, the
  row text in `vc-panel` and the tray's kind label came forward from
  11.3, and so did the icon, at the user's asking: a square with a vane
  through its centre that turns with the position reading, across the
  flow when shut and along it when open (horizontal and vertical on
  the demo's vertical line), filled as the other icons are, with the
  pivot filled while it controls and a cross in fault. Also at the
  user's asking: the set point in mTorr (the device's unit comes from
  its scale), and the Manual canvas scales as a whole (D125). `crates/vc-rt/tests/
  throttle_valve.rs`: the demo chamber settles at 20 mTorr of argon
  at 100 sccm in under 6 s and holds within 1 mTorr for 10 s, then
  50 mTorr; every fault; All off; a lost bus. The user looked at it on
  the demo, with the icon and the scaled canvas, the same day.
- [x] **11.3 The throttle valve: interlock and behavior tables,
  readings, icon and tray, bench.** The rest of the skill, and the
  wiring questions above.
  *Check:* commanded from the Manual tab; on the bench as far as the
  hardware there allows.
  *Result (2026-12-11):* there is no 153E on the bench (the user), so
  the bench wires play one (`configs/bench-apc.toml`, without the
  EL3314, as the bench is now) and the three wiring checks are owed
  until there is one (`docs/target-setup.md`, "Owed: the throttle valve
  on a real MKS 153E"). Added: the interlock tests in `vc-config` (every
  command, each state named, `apc.reset` and the state `idle` refused,
  no trip: the message now says the device has none to send, where it
  ended in a bare "use "); the bench interlock in the cyclic task and
  in `no_alloc`; a tray test under both themes (open, close, a set
  point in mTorr); `apps/vc-bench/tests/bench_throttle_valve.rs`; the
  Goal 6 and Goal 8 tables. Not added to the bench tool: its two analog
  inputs are the MFC's. On the real bus: the bench check passed with no
  bus loss (250 mTorr read 249.5), and the user commanded the valve
  from the Manual tab (`docs/target-setup.md`).
- [x] **11.4 Trips for RF and the gases** in the demo tool's device
  file.
  *Check:* with RF and gas on in Manual, a turbo fault switches both
  off.
  *Result (2026-12-11):* one interlock each on `rf` (`rf.on`, sends
  `rf.off`) and on both MFCs (`mfc.set_flow`, sends it at zero),
  requiring `tmp` `at_speed` and `v_gate` `open`. They block as well
  as trip: RF and the gases can no longer be switched on in a chamber
  that is not pumped. `a_turbo_fault_switches_rf_and_the_gases_off`
  (`crates/vc-rt/tests/interlocks.rs`) is the check: with both flows
  controlling and RF on, the turbo losing speed faults it, both flows
  go to zero and RF off within ten cycles, none of the three faults,
  and none comes back on when the turbo is reset and started again.
  The tests that switched RF or a gas on in an unpumped demo chamber
  now start the turbo and open the gate first, on simulator inputs
  that stand the chamber pumped down (`vc_config::DEMO_PUMPED`: the
  gauges low, the turbo reporting at speed). The tests that run the
  demo's own `pump_down` keep the simulator's real pump-down. The user
  checked it on the demo the same day: refused before pumping down,
  tripped by stopping the turbo or closing the gate valve, and nothing
  back on by itself.
- [x] **11.5 `vc-bt`:** `all`, `hold`, the counting `wait`.
  *Check:* the engine's tests, `no_alloc` included.
  *Result (2026-12-11):* `Spec::All`, `Spec::Hold`, and
  `Spec::WaitWhile`, with `Run::catch` (a fault or trip handed to the
  running `hold`), `Run::held`, `Run::retry`, and `Run::waited`; the
  engine's choices are in D118 and D119. `crates/vc-bt/tests/hold.rs`
  (21 tests): `all` going on past a failure; a `hold` catching a
  failure and a fault, waiting with no timeout, retrying from the
  child's start, counting retries over the run across the steps of a
  recipe, refusing with none left or while `on_hold` runs, and failing
  the whole run when `on_hold` fails; a counting wait counting only
  while its conditions hold, failing after its grace, keeping its count
  across a retry, and starting from zero each step. `no_alloc` covers
  catching, holding, retrying, and the counting wait. The Behaviors tab
  labels the new nodes plainly until step 11.10.
- [x] **11.6 Behavior files:** `on_abort`, the owner's default, `hold`,
  `while`, `grace_ms`, `interruptible`; checks; compiling.
  *Check:* the behavior-file tests; every shipped file still loads.
  *Result (2026-12-12):* settled with the user: the file's `on_abort`
  reads no recipe parameter, and neither `on_abort` nor `on_hold` holds
  a `hold` or a `steps` node. `on_abort` is compiled after the root in
  the same tree (`Tree::build_with`, `Tree::on_abort`); `interruptible`
  reaches `Behavior`. A problem names its node through `on_abort`, a
  hold's `child`, and its `on_hold` (`vc_config::NodePath`). A tool's
  `on_abort` or `on_hold` runs no behavior that takes a recipe; recorded
  in D116, D118, D119, and D122. `crates/vc-config/tests/abort_hold.rs`
  (15 tests): the design's process with a held step, a counting wait,
  and an `on_abort` compiles as written and is written back the same;
  the file's `on_abort` serves the behaviors without one; each refusal
  above, with its node and key; the node limit counting `on_abort`.
  Every shipped file loads unchanged. Until step 11.10 the Behaviors
  tab draws an `on_abort` as a second tree beside the root.
- [x] **11.7 `vc-system` and the task:** abort, Held and Aborting, the
  routing of faults and trips, retry and its Reset, states, halt.
  *Check:* the system and cyclic-task tests.
  *Result (2026-12-12):* `System::abort`, `retry`, and `halt`, and
  `BehaviorAction::Abort`, `Retry`, and `Halt` in the cyclic task; the run
  statuses, causes, refusals, and events of the design in `vc-api`
  (Stopped renamed Halted). The choices left open are in D116, D117,
  D118, and D122: Held from the catch, Retry refused only for trips of
  the run (kept by the system, since `on_hold`'s command clears a
  device's tripped bits), the child starting the tick after its Reset.
  The tool only halts on an Abort until step 11.8; Abort and Retry share
  Halt's registry id until 11.9; the log has plain entries for the new
  events, and the screens plain words, until 11.9 and 11.10.
  `crates/vc-system/tests/abort_hold.rs` (17 tests, on the valve bench,
  now in `tests/common`): `on_abort` after an abort, a failure, a fault,
  and a trip; one that fails going on past it; no `on_abort`; not
  interruptible; a hold catching a failure, a fault, and a trip, waiting
  with no timeout, retrying with Reset, refusing with none left, while
  `on_hold` runs, and while a trip is lost; Halt, Manual. Five cyclic-task
  tests in `crates/vc-rt/tests/systems.rs` on the two-system fixture,
  the gate valve's trip among them, and a `no_alloc` case that aborts,
  holds, and retries.
- [x] **11.8 The tool:** abort run and abort process.
  *Check:* the tool tests on `test-two-systems`.
  *Result (2026-12-12):* settled with the user: a tool with no
  `on_abort` waits for its systems and ends Aborted, and a system
  behavior that cannot be interrupted runs on when the tool's tree
  halts its node. `Tool::abort` and `Tool::retry`; the tool holds,
  waits, and runs `on_abort` as a system does (D121, D122). Found on
  the way and fixed in the system too: a state set by an `on_hold` that
  starts in the tick its child fails was wiped by the hold.
  `crates/vc-system/tests/tool_abort.rs` (9 tests): abort run, the
  wait, Halt during it, not interruptible both ways, abort process with
  and without a selector, a held system aborted with the tool, and the
  tool's own hold and retry. On the two-system fixture in
  `crates/vc-rt/tests/systems.rs`: the tool's abort closing the roughing
  valve through the chamber's `on_abort` before its own, the process
  aborted alone and the tool going on, and the tool's Retry through
  the task; `no_alloc` covers the tool's abort.
- [x] **11.9 The gateway:** the registry ids, access, `run.abort` and
  `run.retry`, the log entries.
  *Check:* the gateway tests; an old `access.toml` with `behavior.stop`
  or `run.stop` stops startup with a message that names the new ids.
  *Result (2026-12-12):* `behavior.abort`, `behavior.retry`,
  `behavior.halt`, `run.abort`, and `run.retry` in the registry and in
  `access.toml`, at their owner; `Gateway::run_act` and
  `check_run_act` for the Run tab; the gateway's own checks of an abort
  and a retry (D123); the log entries `halted`, `aborting`, `aborted`,
  `abort_failed`, `held`, and `retried`. An old `access.toml` stops
  startup with, for example, `"run.stop" is no longer a command (Goal
  11): set "run.abort" and "run.retry" in its place`. Until step 11.10
  the Run tab's Stop button sends `run.abort`, and the screens say
  Halted where they said Stopped. Tests: the old ids and the new ones
  in `crates/vc-gateway/tests/access.rs`; a hold, a retry, an abort, and
  a failed `on_abort` in the log in `tests/behaviors.rs`; `run.retry`,
  `run.abort`, and the refusals in `tests/run_screen.rs`; the snapshot's
  `retry_blocked` in the cyclic task's trip test.
- [x] **11.10 The screens:** Run, Behaviors, Manual, status line,
  `vc-bench`; theme tokens.
  *Check:* the screen tests; the user looks at each.
  *Result (2026-12-12):* the user looked at each screen. Settled with the user:
  Retry stacks above Abort, the minimums grow to 3 × 2 and 5 × 4, and
  each of Start, Abort, and Retry has its own confirm flag (D126). Four
  colour tokens, `behavior.held`, `aborting`, `aborted`, `halted`, and a
  mark per run status. One text of why it is held, aborting, or ended
  (`vc_gateway::log::run_detail`) on the status line, the Manual tab,
  the Behaviors tab, and `vc-bench`. The Behaviors tab draws each
  `on_hold` beside its hold and `on_abort` under the root, and edits
  them, `hold`, `all`, a counting `wait`, and "Can be interrupted"
  (the editor's paths are `NodePath`s now). `vc-bench`'s Stop is Abort,
  Retry, and Halt. Tests: `a_held_behavior_is_retried_or_aborted_from_its_button`
  and `on_abort_and_on_hold_are_drawn_and_edited_like_any_tree` under
  both themes, the editor's and the layout's unit tests, the run file's
  flags and minimums, and the `vc-bench` row's Abort and Halt. At the
  user's asking, the Manual tab's system panel with no device selected,
  tested by `with_no_device_selected_the_manual_tab_shows_the_systems_behaviors`.
- [x] **11.11 The demo tool and its recipes.**
  *Check:* the four use cases on the simulator.
  *Result (2026-12-12):* the demo's files as the design has them, with
  a `pressure` step parameter, a counting step wait, and the choices in
  D127; `OwnerStatus::counted` so the screens show a step's time done
  across a retry. `crates/vc-gateway/tests/demo_abort.rs` runs the four
  use cases on the simulator with the demo's own files and recipes:
  Abort of the vent closes the vent valve, logged with who asked; Abort
  of the process with RF on, and a turbo fault while it settles, bring
  it to rest through `on_abort` (Failed with the turbo named for the
  fault); the O2 flow out of tolerance 23 s into the descum step holds
  it with 3 retries left and the time kept, a minute unanswered changes
  nothing, and Retry runs the step for the time that was left; after
  three retries only Abort is left; and `tool.run_recipe` goes on to
  its unload when its process is aborted. Abort is refused while
  `pump_down` runs (`tests/run_screen.rs`), and a failed vent now ends
  with its vent valve closed (`crates/vc-rt/tests/systems.rs`).
- [x] **11.12 Documents:** architecture, AGENTS.md (behaviors), the
  add-device skill (a kind's part in `on_abort` and `hold`), code
  comments that name the old Goals 11 and 12.
  *Result (2026-12-12):* `docs/architecture.md` describes what was built
  in a section "Abort, hold, and retry", in place of the plan, and its
  events, interlock trips, run screen commands, workspace, and
  `vc-bench` buttons follow. AGENTS.md's behaviors section has the
  rules: `on_abort` and `on_hold` written with `all` and passing over a
  faulted device, a refusal in the task and the gateway alike, a step's
  time from its counting wait, and no kind named. The add-device skill
  asks in step 0 what brings a kind to rest, and step 7 says what Retry's
  Reset, a faulted device in `on_abort`, a counting wait, and a trip
  during a hold ask of a kind. Six code comments with the old numbers
  now say Goal 12 (process data, alarm history) or Goal 13 (the
  service). The goal documents of Goals 7 to 10 and D1 to D114 keep
  their numbers (D115).
- [x] **11.13 On the target.**
  *Check:* the acceptance criteria below.
  *Result (2026-12-12):* the criteria not covered by tests passed at
  the screen on the demo (a hold made with `--sim-force
  ai_rf.forward=6553`) and on the bench's real bus, with a new bench
  behavior `bench.hold_cycle` and its Run tab button: a pass held by
  pulling the MFC's loopback, and Retry running the time that was left.
  Tests added for the rest: a pressure and an RF power deviation held
  and retried, Halt during the process, and a hold unanswered for 10
  minutes (`crates/vc-gateway/tests/demo_abort.rs`); `hold_cycle` in
  `apps/vc-bench/tests/bench_behavior.rs`. Timing (D82): `flow_steps`
  176 µs, `hold_cycle` held and retried 149 µs, 0 overruns in both.
  Closing, `kill -9`, and a cable pull left every output off. Found and
  fixed: a tool's button now answers the hold of the process it started
  (D128, the user's choice), and an Abort, Retry, or Halt that names
  another behavior than the one running is refused (D129). The demo's
  tool has no `on_abort`, so "then runs the tool's `on_abort`" is
  covered by `crates/vc-system/tests/tool_abort.rs`. Details in
  `docs/target-setup.md`.

## Acceptance criteria

Abort:

- On the demo tool, Abort during `chamber.vent` closes the vent valve.
  The run ends Aborted and the log has `aborting` with the user and
  `aborted`.
- Abort during `chamber.process` with RF on leaves RF off, both flows
  at zero, the gas valves closed, the throttle valve open, the pumps
  running, the state `process_aborted`, and the system in Behavior.
- Halt during the same leaves every device as it was, and the state
  `unknown`.
- A behavior with no `on_abort`, in a file with no default, is halted
  by Abort, and the Behaviors tab marks it.

Faults and trips:

- With RF and gas on in Manual, a turbo fault switches RF off and the
  flows to zero.
- The same during `chamber.process`, outside a `hold` node: the trips
  act, `on_abort` runs, and the run ends Failed with the turbo named.
- An `on_abort` whose RF-off node fails still closes the gas valves,
  and the run ends Failed with "abort failed" and the node.

Hold and retry:

- With the descum recipe 23 s into its 60 s step, pulling the O₂ flow
  out of tolerance: RF goes off, the flows go to zero, the throttle
  valve opens, and the Run tab shows Retry and Abort with "O2 flow
  deviation", 3 retries left, and 23 s of 60 s.
- Retry settles the flows and the pressure, switches RF on, and the
  step ends after 37 s more of RF. The log has `held` and `retried 1
  of 3`.
- The same for a pressure deviation and for an RF power deviation.
- After three retries a fourth hold offers only Abort.
- With a trip's condition still lost, Retry is disabled with the
  interlock's reason, and no retry is counted.
- Nobody answering a hold for 10 minutes changes nothing.

The tool:

- `tool.run_recipe` with `chamber.process` aborted from its own button
  goes on to its last step, and ends Succeeded.
- Abort on the tool's button aborts the process first, then runs the
  tool's `on_abort`.
- With the chamber Held, the tool's status line says where and why.

Not interruptible:

- Abort during `chamber.pump_down` is refused with the reason, from the
  Run tab and the Behaviors tab, and for the tool's behavior while it
  runs `pump_down`. Halt and All off work.

Files:

- A behavior file with a `hold` inside a `parallel`, a `hold` without
  `max_retries`, or an `on_abort` naming another system's device stops
  startup with the owner, the behavior, the node, and the key.

Timing and faults:

- Two 30-minute runs on one day, as in D82: one with the Goal 10
  files, one with a process held and retried throughout. 0 overruns,
  and a maximum latency no worse with.
- Closing the application, `kill -9`, and a cable pull leave every
  output off, as in Goals 2 to 10.

## Settled in step 11.1

| # | Question | Settled | Decision |
|---|---|---|---|
| 1 | What a person's stop does | Abort: runs `on_abort`. Halt keeps the old Stop, at Service | D116 |
| 2 | Where the abort actions are written | A second tree in the behavior, with a default per owner. Not a named behavior, not a scope node | D116 |
| 3 | A failure, a device fault, a trip | Run `on_abort`, unless a `hold` node catches them | D117 |
| 4 | A trip inside a `hold` node | Holds like a fault; Retry refused while its condition is lost | D117 |
| 5 | Pause and retry | A `hold` node with `on_hold`; Retry or Abort from a person; no timeout | D118 |
| 6 | Retry limit | `max_retries` on the node, per run, not per step | D118 |
| 7 | Going on past a failure in `on_abort` | The `all` node; a device in Fault is passed over | D118 |
| 8 | What a step's time counts | A `wait` with `while`, kept through a retry | D119 |
| 9 | The mode after an abort | Behavior | D120 |
| 10 | `set_state` in `on_abort` | Allowed; it stands unless `on_abort` fails | D120 |
| 11 | Abort of a tool's run, or of the process alone | Both; innermost first; the run screen decides which an operator has | D121 |
| 12 | A behavior that must not be interrupted | `"interruptible": false`: no abort by anyone. Faults still end it; Halt, Manual, and All off work | D122 |
| 13 | Commands and levels | `behavior.abort`, `.retry`, `.halt` at Service; `run.abort`, `run.retry` at Operator | D123 |
| 14 | A pressure controller | A basic `throttle_valve` on the MKS 153E's analog interface, in this goal | D124 |
| 15 | The goal's number | 11; configuration, alarms, and process data become 12, the service split 13 | D115 |

## Risks

| Risk | Mitigation |
|---|---|
| Someone treats `on_abort` as a safety function | AGENTS.md rule; this document says so; trips and hardware stay underneath |
| `on_abort` is written for one point of the tree and runs at another | It sends commands toward rest only (off, zero, close), which are right from anywhere; the `all` node; the canvas shows it run |
| `on_abort` or `on_hold` hangs | Its `command` nodes have timeouts; Halt and All off always work |
| An operator retries until hardware breaks | `max_retries` per run, in the behavior, saved at Admin; every retry logged with the user |
| A retry under a condition that has not cleared | Retry refused while a trip's condition is lost; a device that faults again holds again and counts |
| A stale state lets the tool unload | A state from `on_abort` stands only when `on_abort` succeeded; an unload checks it |
| A behavior that cannot be interrupted runs away | Halt, Manual, and All off are never refused |
| A long `on_abort` (an unload) surprises the person who pressed Abort | "Aborting" on the button; the tree is drawn; Halt |
| An old `access.toml` names `behavior.stop` | Startup stops and names the new ids, rather than leaving abort at a level nobody chose |
| The 153E's lines are wired wrong | The three checks in step 11.3 before anything is driven |
| Abort and hold cost cycle time | Only the running path is ticked, as before; the timing run checks it |
