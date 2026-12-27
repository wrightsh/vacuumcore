# Goal 8 — Interlock trips

Status: next, after Goal 7's acceptance; step 8.1 done. Written
2026-11-30 (D91 to D94), from a use case the user raised: a turbo pump
joined to a chamber by a gate valve. The design was gone through with
the user the same day; the table under "Settled in step 8.1" says which
decision holds each choice.

## Outcome

An interlock can act, not only refuse. A gate valve that may open only
with the chamber below 0.1 Torr also closes by itself when the chamber
goes above 0.1 Torr while it is open.

1. **`on_lost` in the device file.** An interlock can name one command of
   its own device to send when its conditions stop holding: `on_lost =
   "valve.close"`. An interlock without it only blocks, as in Goal 6.
2. **The cyclic task acts**, in the cycle after the condition is lost, or
   after a delay the file gives. Reaction time is one cycle plus the
   device's own travel.
3. **A trip follows the condition, not the moment it was lost.** While the
   condition does not hold, the device is kept in the tripped position:
   the command the trip undoes is blocked. Nothing moves back when the
   condition returns; a person or a behavior opens the valve again.
4. **An invalid reading trips.** A condition holds only when positively
   true (D65), so a gauge fault or an invalid input closes the valve too.
5. **The override covers the trip.** While a device's override is on, its
   overridable interlocks neither block nor trip. Releasing the override,
   or logging out, trips at once if the condition still does not hold.
6. **A trip is visible**: an entry in the command log with the interlock's
   reason, a badge on the device, a row in the tray and on the Alarms tab.
   It fails the system's running behavior, as a device fault does.

## Not in this goal

A trip that commands another device: `on_lost` names a command of the
interlock's own device, so "chamber pressure high" closes the gate valve
through the gate valve's interlock and stops the turbo, if wanted, through
the turbo's. Different actions for different conditions of one device: all
of a device's trips send the same command. Hysteresis as a second
threshold on one interlock: a second interlock with its own `below` does
it. Alarm history and acknowledgement (Goal 11). A behavior to run when a
trip happens (with the Run tab, Goal 10). "Any of" conditions. An editor
for interlocks.

Trips are equipment protection and process correctness, as the Goal 6
interlocks are. They are not a safety function and are never documented as
one (AGENTS.md, safety rules). A turbo pump that must survive an inrush of
air also needs its own protection: the pump controller's, and a hardwired
pressure switch on the valve's solenoid where the pump's maker asks for
it. A software trip reacts in one cycle plus the valve's travel, and only
while VacuumCore and the bus are running.

## Bench hardware

No new terminals. `configs/bench-interlock-devices.toml` already has
`v_gate` on an EL2008 output (an LED) and `g1`, whose voltage is played
from the Maintenance tab through `ao.ch2` into `ai.ch2`. With `on_lost`
added, raising `ao.ch2` above 5 V (0.1 mbar) turns the LED off.

## Design for this goal

### Where things live

```
crates/vc-config        + on_lost, on_lost_delay_ms: parse, check, resolve
crates/vc-api           + DeviceKind::trips(), InterlockStatus::tripped and
                          held, the trip event, FailReason::Tripped,
                          InterlockDescription: the trip and its delay
crates/vc-rt            + the trip check in the device loop, its timers
crates/vc-system        + a trip fails the running behavior
crates/vc-gateway       + the log entries, the implicit block in its check
crates/vc-panel         + the trip in the interlock rows (vc-bench)
apps/vc-operator        + tray row, icon badge, Alarms row, the override
                          confirmation
crates/vc-theme, themes + one token
configs/demo-tool       + on_lost on v_gate
configs/bench-interlock-devices.toml  + on_lost on v_gate
.claude/skills/add-device  + how a device type takes part in trips
```

### The device file

```toml
[[device]]
name = "v_gate"
system = "chamber"
type = "valve"
# …

# The turbo is behind this valve: it opens only below 0.1 Torr, and
# closes by itself above it.
[[device.interlock]]
commands = ["valve.open"]
require = [{ device = "g_chamber", below = 0.1 }]
reason = "chamber below 0.1 Torr"
on_lost = "valve.close"
on_lost_delay_ms = 50
```

New keys of an interlock:

| Key | | Meaning |
|---|---|---|
| `on_lost` | optional | Registry id of one command of this device's own kind, from the table below. Sent when `require` does not hold |
| `on_lost_delay_ms` | optional, default 0 | `require` must fail for this long, without a break, before the command is sent. Only with `on_lost`; at most 60000 |
| `commands` | now optional with `on_lost` | An interlock has `commands`, `on_lost`, or both |

- **A trip also blocks.** An interlock with `on_lost = "valve.close"`
  blocks `valve.open` while `require` does not hold, whether or not
  `commands` lists it. Otherwise a person could open the valve and watch
  it close a cycle later. The block is immediate; the delay applies only
  to sending the command.
- **Two thresholds** are two interlocks. Opening needs 0.1 Torr; the
  valve trips only at 0.5 Torr:

  ```toml
  [[device.interlock]]
  commands = ["valve.open"]
  require = [{ device = "g_chamber", below = 0.1 }]
  reason = "chamber below 0.1 Torr"

  [[device.interlock]]
  require = [{ device = "g_chamber", below = 0.5 }]
  reason = "chamber below 0.5 Torr"
  on_lost = "valve.close"
  ```

A file is refused, with the same kind of message as in Goal 6, for:
`on_lost` naming an unknown command, a command of another kind, or one
that is not a trip command of the kind; `commands` listing the command
`on_lost` sends; a command that switches an output on (D95);
`on_lost_delay_ms` without `on_lost`, or
above 60000; an interlock with neither `commands` nor `on_lost`.

### Which commands a trip can send (D92)

A trip sends a command that takes the device to a settled state and
needs no value, and it never switches an output on (D95): a trip follows
the level of its conditions, so it would switch the output back on one
cycle after All off.

| Kind | `on_lost` | Blocks while lost | Nothing to do in |
|---|---|---|---|
| Valve, normally closed | `valve.close` | `valve.open` | closed, closing |
| Valve, normally open | `valve.open` | `valve.close` | open, opening |
| Two-position | `two_position.return` | `two_position.actuate` | rest, returning |
| MFC | `mfc.set_flow` (sent with zero) | `mfc.set_flow` above zero | idle |
| Turbo pump | `turbo.stop` | `turbo.start` | stopped, decelerating |
| RF generator | `rf.off` | `rf.on` | off |
| Temperature controller (Goal 17, D181) | `temp.off` | `temp.set` | off |
| Contactor (Goal 17, D182) | `contactor.off` | `contactor.on` | off, switching off |
| Cryo pump (Goal 21, D202) | `cryo.stop` | `cryo.start` | off |
| Geneva indexer (Goal 21, D209) | `geneva.stop` | `geneva.go` | at_position, unknown |
| Rotation drive (Goal 21, D210) | `drive.stop` | `drive.start`, `drive.park` | stopped, stopping, parked |
| RF match (Goal 19, D195) | none | | |
| Throttle valve (Goal 11, D124) | none: open and close both drive a line on | | |
| Gauge | (no commands) | | |

- Reset is never a trip command.
- A device in Fault takes no commands until it is reset, so none is sent.
  If its fault left an output on (`on_fault = "hold"`), the trip switches
  that output off instead, and the device stays in Fault (D173; until then
  it was left alone).
- The table is data in `vc-api`, `DeviceKind::trips()`: each entry has
  the command, the command it blocks, and whether a status needs nothing
  done. The device file, the task, the gateway, and the tests read that
  one list. A new kind fills it in (the add-device skill).

### In the cyclic task

- At startup each device gets, beside its interlocks, a fixed array of
  timers (when each trip interlock was first seen not to hold) and two
  bit sets, `tripped` and `held`. Nothing allocates in the cycle;
  `no_alloc` covers it.
- **The trip check is in the device loop, before the check of a pending
  command**, while process data is exchanged. For each interlock of the
  device with `on_lost`:
  1. Its conditions hold: clear its timer and its `held` bit. Done.
  2. The device's override is on and the interlock is overridable: the
     same, so the delay starts again at the release. Done.
  3. Start its timer if it is not running. If the delay has not passed:
     done.
  4. The device is already where the trip would take it, or has that same
     command pending, or is in Fault with no output on: done.
  5. All off is pending: done; All off wins.
  6. Another interlock of the device blocks the trip command (D93): set
     `held`, report it if the bit was clear, and try again next cycle.
  7. Otherwise the trip command becomes the device's pending command.
     A command that was pending, from a person or a tree, is refused
     with `Interlocked` and this interlock's number. Set `tripped`,
     clear `held`, report it. A device in Fault gets no command: its
     output is switched off (D173).
- The device then takes the command like any other, in the same cycle.
  Once it is closing, step 4 ends the matter until someone opens it again.
- `tripped` is cleared when the device next takes a command from a person
  or a tree, by All off, and by a bus loss. It is display, like `unmet`.
- **The implicit block** is part of the Goal 6 check: the command the
  trip undoes is among the interlock's `commands` once the file is
  resolved (step 8.2), so `blocks(command)` is true for it.
- While process data is briefly missing, nothing trips and outputs stay as
  they are, as for devices today. A lost bus turns everything off anyway.
- A condition on a device later in the loop is one cycle old, 1 ms, as
  for permissives.
- Timers are bus time, never a UI timer (AGENTS.md, real-time rules).

### Override and the device's other interlocks (D93)

- **Override.** While the latch is on, an overridable interlock does not
  trip, as it does not block. Its timer is not running. When the latch
  clears (release, All off, a bus loss, a level drop), the trip is live
  again: with the condition still lost and the device open, it closes
  after the delay. So an override lasts at most as long as its session,
  and so does what it let through.
- The override confirmation says so for each trip it suspends: "Chamber
  below 0.1 Torr: the valve will not close by itself while overridden".
- `override = false` on a trip means it always trips.
- **A trip is a command, not a fault reaction.** It goes through the
  device's other interlocks. On the demo tool the gate valve's close is
  blocked while the robot arm is not home, and that interlock cannot be
  overridden: the trip is then held, the log says by what, and the valve
  closes in the cycle the arm is home, if the pressure is still high.
  Which of the two the tool would rather lose is the tool builder's
  choice, made by leaving one of the two interlocks out.
- All off, a device's fault reaction, a lost bus, and shutdown are as in
  D68: never interlocked, and no trip stops or delays them.

### Behaviors (D94)

- A trip on a device fails the running behavior of that device's system,
  with `FailReason::Tripped { device, interlock }`, and sets the system's
  state to `unknown`, as a device fault does (D76). The tool's `run` node
  on that system then fails with `Child`.
- There is no `ignore` for trips in this goal. A behavior that expects
  the pressure to rise closes the valve first, as the demo tool's `vent`
  does.
- A trip acts in Manual and in Behavior alike. It is the task's own
  command, not a person's, so Behavior mode does not refuse it.
- A held trip (blocked by another interlock) does not fail the behavior;
  nothing has moved.

### Events and the command log

The task reports a trip on the event ring Goal 7 added, as a new event
kind that names a device and an interlock (its owner is the device's
system, and is not needed to log it; step 8.3). It is pushed
once when the trip sends its command and once when it is first held;
what does not fit is counted in `events_lost`, never waited for.

```json
{"kind":"trip","target":"chamber.v_gate","command":"valve.close",
 "result":"applied","cause":"interlock: chamber below 0.1 Torr", …}
{"kind":"trip","target":"chamber.v_gate","command":"valve.close",
 "result":"held: robot arm must be home",
 "cause":"interlock: chamber below 0.1 Torr", …}
```

- A person's command that the trip displaced is logged as today:
  `rejected: interlocked`.
- A failed behavior's entry reads `tripped: chamber.v_gate: chamber below
  0.1 Torr`.
- At startup each trip is written as a `policy` entry beside the Goal 6
  ones: the device, the command, the delay, and whether it can be
  overridden.

### In the gateway

- `InterlockDescription` carries the trip command and the delay, and its
  `blocks` includes the implicit block, so `check` and `submit` still
  agree with the task and Open is disabled with the reason while the
  condition is lost.
- Nothing new is a command: a trip cannot be requested, so there is no
  registry id and no level for it.

### Screens

- **Tray.** A trip's row reads "Close when lost" (the command's title),
  with "after 50 ms" when there is a delay. Below the rows, while
  `tripped`, "Tripped: " and the reason; while `held`, "Held: " and the
  reason, with "(waiting: robot arm must be home)".
- **Canvas.** A "tripped" badge on the device's icon, in the warning
  colour and with its own shape, until the device next takes a command.
  It ranks above "blocked" and below "overridden".
- **Alarms.** A tripped or held device is listed, with the interlock's
  reason, while the bit is set. A live view; history is Goal 11's.
- **Maintenance** shows `on_lost` and the delay in its list of interlocks.
- **`vc-bench --devices`** shows the same in its interlock rows.
- **Token**, by the AGENTS.md procedure in one commit with both built-in
  themes: `color.interlock.tripped`, default `{warning.text}`, or
  `{log.denied}` where that misses the contrast check (light).

### Demo tool

- `chamber.v_gate`: the interlock on `g_chamber` below 0.1 Torr gains
  `on_lost = "valve.close"`. `pump_down` opens the gate at 0.05 Torr, so
  it must still succeed; step 8.6 checks that opening the gate does not
  push the simulated chamber over 0.1 Torr, and gives the trip a short
  delay if it does.
- To see it: pump down, then raise the chamber pressure with
  `--sim-force` on the gauge, or open the vent valve by hand in Manual.
  The gate closes, the chamber's state goes to `unknown`, and the log has
  the entry. With `arm_home` forced off first, the trip is held instead.
- The other kinds are covered by tests on test files, not by the demo
  tool.

### Tests

- Device file: the demo tool's trip resolves; one test per bad file in
  the list above; a trip-only interlock loads; every kind's trip commands
  load.
- API: every kind's `trips()` matches the table; no kind lists Reset; the
  blocked command of each entry is interlockable.
- Cyclic task: for each kind, lost then tripped in the next cycle; the
  delay, and a loss shorter than the delay does nothing; an invalid gauge
  and an input fault trip; the opposite command is refused while lost and
  goes through when the condition returns; nothing moves back by itself;
  a pending command displaced by a trip gets `Interlocked`; no trip in
  Fault; override suspends and its release trips; a trip held by another
  interlock, then let through; All off with a trip held still turns
  everything off; missing process data does not trip; `no_alloc` with a
  trip firing.
- System: a trip fails the running behavior with `Tripped` and sets the
  state `unknown`; a held trip does not; the tool's `run` fails with it.
- Gateway: Open is denied with the reason while lost; `check` and
  `submit` agree; the log entries above; the `policy` entries.
- Application (`egui_kittest`, both themes): the tray row and its
  "Tripped" text; the badge; the Alarms row; the override confirmation's
  sentence.

## Steps

- [x] **8.1 Decisions and this document.** D91 to D94; the roadmap
  renumbered; forward references in AGENTS.md, `docs/architecture.md`,
  `docs/target-setup.md`, and code comments follow it.
  *Check:* this document leaves nothing open.
  *Result (2026-11-30):* settled with the user: the direction of rows 1
  to 5 below first, then the whole draft, rows 6 to 11 included.
- [x] **8.2 Device file and API.** `on_lost` and `on_lost_delay_ms` in
  `vc-config`; `DeviceKind::trips()` in `vc-api`; the description.
  *Check:* the device-file and API tests; every existing test passes.
  *Result (2026-11-30):* three tests more in
  `crates/vc-api/src/interlock.rs` and eight in
  `crates/vc-config/tests/interlocks.rs`; `cargo xtask ci` clean. Nothing
  trips yet: the task does not read `on_lost` until 8.3. As built:
  - `vc-api` has `Trip { command, blocks }`, `Trip::done(status)`,
    `DeviceKind::trips()`, `DeviceKind::trip(command)`, and
    `MAX_TRIP_DELAY_MS` (60000). An MFC's trip command is
    `SetFlow(0.0)`. `done` is false in Fault; leaving a faulted device
    alone is the task's, through `DeviceStatus::is_fault`.
  - `ResolvedInterlock` and `InterlockDescription` gain `on_lost`
    (the command, `None` without it) and `on_lost_delay_ms`.
  - **The implicit block is made when the file is resolved**: the
    command a trip undoes is added to the interlock's `commands` if the
    file did not list it. So the Goal 6 check in the task, the gateway,
    the tray, and the panel block it with no change, and the tray's
    "Blocks Open" stays true. This block is live from this step, for a
    file that uses `on_lost`; no shipped file does until 8.6.
  - `commands` may list what `on_lost` undoes, but not what it sends,
    except for an MFC, where one command does both (above zero is
    blocked, zero is sent).
  - A wrong `on_lost` names what the kind can send: ``key `on_lost`:
    `valve.reset` cannot be sent by an interlock; use "valve.close" or
    "valve.open"``.
- [x] **8.3 The trip in the cyclic task.** The check in the device loop,
  the timers, `tripped` and `held` in the snapshot, the implicit block,
  the event.
  *Check:* the cyclic-task tests, `no_alloc` included.
  *Result (2026-11-30):* fifteen tests more in
  `crates/vc-rt/tests/interlocks.rs` on the demo tool with `on_lost` on
  the gate valve, one per kind in `devices.rs` (valve, and both
  two-way kinds from a file of their own, towards rest only: corrected in
  8.7), `mfc.rs`, `turbo.rs`, and
  `rf.rs` through `common::trip_sends_on_lost`, and
  `a_cycle_with_a_trip_does_not_allocate` in `no_alloc`; `cargo xtask ci`
  clean. Trips work from this step; nothing is logged or shown until 8.5
  and 8.6, and a behavior does not fail until 8.4. As built:
  - `trip()` in `crates/vc-rt/src/task.rs` runs in the device loop
    before the Goal 6 check, in the order written above. Each task
    device has `lost_since` (16 timers), `tripped`, and `held`.
  - With no delay the command is sent in the cycle the task sees the
    loss, not the one after. A condition on a device later in the file
    is seen a cycle late, as before.
  - A pending command equal to the trip's (a person's Close in the same
    cycle) is left to go through as theirs, and is not a trip.
  - A displaced command counts in `rejected_commands`; a held trip does
    not.
  - `tripped` is cleared when the device takes a command that came with
    a request or from a tree; a refused one leaves it.
  - A delay starts again with each loss, and when an override is
    released: it runs from the release, not from the loss.
  - `InterlockStatus` has `tripped` and `held`, a bit per interlock,
    with `is_tripped(n)` and `is_held(n)`.
  - **The event is `EventKind::Trip { device, interlock, command,
    held_by }` on the existing ring**, not a new kind of ring item. Its
    `owner` is the device's system, or the tool when that system runs no
    behaviors; nothing needs the owner to log it. The gateway drops the
    event until 8.5.
  - Not tested here: a tree's command displaced by a trip (`taken` gets
    `Interlocked` with the trip's interlock). It belongs with 8.4.
- [x] **8.4 Behaviors.** `FailReason::Tripped` in `vc-system`.
  *Check:* the system tests.
  *Result (2026-11-30):* three tests in
  `crates/vc-system/tests/system.rs` and five in
  `crates/vc-rt/tests/systems.rs`, on the demo tool with `on_lost` on
  the gate valve; `cargo xtask ci` clean. As built:
  - `Devices` gains `tripped(device)`, the device's tripped bits. A
    system keeps what it saw at its last tick, so only a bit newly set
    is a trip: one still marked when a behavior starts fails nothing.
  - A system ticks before the devices step, so it sees a trip in the
    cycle after it, as it sees a fault.
  - A fault and a trip seen in one tick: the fault is the reason given,
    unless the behavior ignores faults; the trip then fails it. (As
    merged, 8.4 lost the trip in that case; fixed in 8.5.)
  - A tree's command displaced by a trip is refused and counted, but the
    behavior fails as `Tripped` at the root before its node reads the
    refusal, so the failure names the trip and not the command.
  - The log's text for the reason, `tripped: chamber.v_gate: chamber
    below 0.1 Torr`, is in `crates/vc-gateway/src/log.rs` already, since
    the match there must cover the new reason; its test comes with 8.5.
- [x] **8.5 Gateway and log.** The implicit block in `check`, the trip
  and policy entries, the failed behavior's text.
  *Check:* the gateway tests.
  *Result (2026-11-30):* six tests in
  `crates/vc-gateway/tests/interlocks.rs`, one in
  `crates/vc-system/tests/system.rs`, one in the Datalog's; `cargo xtask
  ci` clean. As built:
  - `Body::Trip`, written by `log_trip` before the event's owner is
    looked up, so a tool with no behaviors logs its trips too. It has no
    `user` or `level`: nobody asked for it. `cause` is `interlock: ` and
    the interlock's reason.
  - The policy entry's key is `interlock 1 on_lost`, its detail `chamber
    below 0.1 Torr: sends valve.close when lost after 50 ms; can be
    overridden`.
  - `check` needed no change: the implicit block is in the interlock's
    `commands` (8.2). A test leaves `commands` out to show it.
  - The Datalog tab ignores kinds it does not know, so it learned `trip`
    here rather than in 8.6.
  - **Fixed from 8.4:** with `"on_device_fault": "ignore"`, a trip seen
    in the same tick as a fault was lost and the behavior ran on (D94).
- [x] **8.6 Screens and the demo tool.** Tray, badge, Alarms, Maintenance,
  the confirmation, the token, `vc-panel`; `on_lost` on `v_gate`.
  *Check:* the application tests; the user looks at it on screen.
  *Result (2026-11-30):* `cargo xtask ci` clean, and the user looked at
  it on screen and accepted it. Their two runs of the demo tool are in
  the command log: opening the vent valve by hand after `pump_down`
  closed the gate two cycles later, and with the arm not home the trip
  was held in the cycle the override was released, and logged once. Not
  run on screen: a held trip let through, and a trip failing a running
  behavior; tests cover both, and 8.8 can. Two tests in
  `apps/vc-operator/src/app.rs` in both themes (and the Maintenance
  list's), one in `crates/vc-rt/tests/systems.rs`. As built:
  - Wording that fits every kind: the tray says "Close when lost after
    50 ms" and "Tripped: " or "Held: … (waiting: robot arm must be
    home)"; the confirmation says "Close by itself is suspended" and "If
    the condition is still lost when it ends, the device moves." An
    MFC's is "Flow off". The texts are in `vc-api`, so `vc-panel` and
    the application say the same.
  - The badge is a filled triangle. A held trip keeps the blocked
    square, since nothing has moved; the tray and Alarms say it is held.
  - Alarms lists a trip on a row of its own, beside a fault's, and the
    tab's count includes it.
  - `interlock.tripped` is `{warning.text}` in the dark theme and
    `{log.denied}` in the light one, as `overridden` is and for the same
    contrast reason; the shapes tell the two apart.
  - The demo tool needs no delay: through `pump_down`, the gases, and
    `vent`, the chamber reads at most 0.006 Torr with the gate open.
    `the_demo_behaviors_never_trip_the_gate` checks it.
- [x] **8.7 Documents and the add-device skill.** `docs/architecture.md`,
  the Goal 6 tables' pointer to this one, the skill's interlock step.
  *Check:* `cargo xtask ci`.
  *Result (2026-11-30):* written, `cargo xtask ci` clean; and
  the problem it found fixed (D95, below). `docs/architecture.md`, the Goal 6
  pointer, the README's list, and the skill's steps 0, 6, 10, and 11.
  Checking the claims against the tests added `an_invalid_gauge_trips`,
  renamed a test that promised more than it covered, and found that a
  trip could switch an output on. `no_trip_switches_an_output_on` covers
  every kind at startup, after All off, and after a lost bus and Reset.
- [ ] **8.8 On the target.** The bench file; the acceptance criteria;
  timing.
  *In progress (2026-11-30):* `on_lost` on the bench
  file's gate valve, and `apps/vc-bench/tests/bench_trips.rs`, whose
  steps run on the simulator with every `cargo test` and on the bus with
  `--ignored`. Added `a_trip_fails_pump_down_while_the_gate_opens`, which
  the acceptance criteria asked for and no test covered. The bench
  tests `bench_trips` and `bench_interlocks` pass on the bus, and the
  LEDs matched (`docs/target-setup.md`, which has the failed attempts
  too). Logging out with the pressure lost
  closes the valve, at the screen on the bus. Closing, `kill -9`, and
  the cable pull, each with a trip held, left the output off as the
  operator saw it. The two timing runs
  (third attempt at B; two earlier ones lost the bus when the EL3314
  dropped out alone, an open issue in `docs/target-setup.md`): A 150 and
  143 µs, B 143 µs, 0 overruns, so no worse. Run A used the bench file
  without `on_lost`, not the Goal 7 files the criterion names. Not ticked:
  the operator is to accept that, and the open issue. The kernel log of the third
  run has no loss. Left: more testing around the EL3314 losses, which
  the user asked for (2026-11-30) before this is closed.

## Acceptance criteria

Trips:

- On the demo tool, with the gate valve open and the chamber at high
  vacuum, raising the chamber gauge above 0.1 Torr closes the gate valve.
  The log has a `trip` entry with "chamber below 0.1 Torr", the icon
  carries the tripped badge, and the Alarms tab lists it.
- With the gauge made invalid instead, the same happens.
- While the gauge reads above 0.1 Torr, Open on the gate valve is
  disabled with the reason. With the pressure back below 0.1 Torr the
  valve stays closed until someone opens it.
- With `on_lost_delay_ms = 500`, a rise that lasts 200 ms does not close
  the valve; one that lasts a second does.
- With `arm_home` off, the trip is held and logged as held, and the valve
  closes when the arm is home.
- A device file with `on_lost = "valve.reset"`, or with `on_lost` on a
  gauge, stops startup with a message naming the device, the interlock,
  and the key.

Override:

- With the override on, the valve stays open above 0.1 Torr. Release
  closes it; so does logging out. Both are in the log.

Behaviors:

- With the chamber in Behavior at `high_vacuum`, a trip sets its state to
  `unknown`. During `pump_down`, a trip fails the behavior with "tripped"
  and the interlock's reason, on the node and in the log.
- `pump_down` and `vent` still succeed with the trip in the device file.

Timing and faults:

- On the bench, with `ao.ch2` raised above 5 V, the `v_gate` LED goes off;
  the log's entry is within two cycles of the reading that crossed.
- Two 30-minute runs on one day, as in D82: one with the Goal 7 files and
  one with the trip loaded and its condition lost throughout. 0 overruns,
  and a maximum latency with the trip no worse than without.
- Closing the application, `kill -9`, and a cable pull leave every output
  off, as in Goals 2 to 7.

## Found in step 8.7: a trip that switched an output on

As merged in 8.2 and 8.3, `on_lost` could name a command that switches an
output on: `valve.open` on a normally-closed valve, `valve.close` on a
normally-open one, `two_position.actuate`. The trip follows the level, so
on the simulator the output was back on one cycle after All off, and
after a lost bus once the device was Reset, against D68 and the
outputs-off rule. No shipped file used one. The "either way" test of 8.3
covered only the direction towards rest, which is why it was missed. The
user chose to have the device file refuse them (D95).

## Settled in step 8.1

| # | Question | Settled as | Decision |
|---|---|---|---|
| 1 | Does the override suspend the trip? | Yes; release trips at once | D93 |
| 2 | Does a trip go through the device's other interlocks? | Yes; held, logged, and retried | D93 |
| 3 | Does a trip fail the running behavior? | Yes, and the state goes `unknown` | D94 |
| 4 | Noise at the threshold | `on_lost_delay_ms`; two thresholds are two interlocks | D92 |
| 5 | Where it lands | Its own goal, before the recipe editor | D91 |
| 6 | How an MFC's trip is written | `mfc.set_flow`, sent with zero; no separate word such as `"off"` | D92 |
| 7 | When the tripped badge clears | At the next command the device takes, not when the condition returns | D94 |
| 8 | Trips of one device with different commands | Cannot be written: each device has one trip command (D95; first a check of its own) | D92, D95 |
| 9 | A trip with the system in Behavior and nothing running | Acts, and sets the state `unknown` | D94 |
| 10 | An `ignore` for trips on a behavior | None; add it only when a behavior needs it | D94 |
| 11 | The longest delay | 60 s | D92 |

## Risks

| Risk | Mitigation |
|---|---|
| Someone treats a trip as a safety function | AGENTS.md rule; this document, the device-file comment, and the tray say so; the pump needs its own protection |
| A noisy gauge near the threshold closes the valve mid-process | `on_lost_delay_ms`; a second, higher trip threshold |
| A gauge fault closes the valve mid-process | Intended: an unknown pressure is not a known good one. The log and the Alarms row give the gauge as the cause |
| A trip closes a valve on something | The same as any Close: an interlock on `valve.close` holds it (D93) |
| A held trip is forgotten | Alarms row and tray text while held; logged once |
| Opening the gate at crossover trips it at once | `pump_down` crosses at 0.05 Torr under the 0.1 Torr limit; step 8.6 checks the simulator; the delay |
| Releasing an override moves a device | The confirmation says so; the release is logged, and the trip after it |
| The trip check costs cycle time | Fixed arrays, at most 16 × 8 conditions per device; the timing runs compare with and without |
| An event is lost on a full ring | Counted in `events_lost`; `tripped` in the snapshot still shows it |
