# Goal 6 — Software interlocks

Status: done 2026-11-27. Written 2026-11-27 (D64 to D68); D69 and D70 from
the target run.

## Outcome

A device can refuse a command because of the state of other devices, and
a person with the right level can override that on purpose, visibly.

1. **Interlocks are written in the device file**, under the device they
   protect: which of its commands they block, and the conditions that must
   hold for those commands to go through. The O₂ valve opens only while the
   H₂ valve is closed, and the H₂ valve only while the O₂ valve is closed.
2. **Conditions** name another device's state (`closed`, `at_speed`, …), a
   gauge's pressure (`below`, `above`), or a digital input (`on`). A
   condition holds only when it is positively true: a fault, an invalid
   reading, or a lost bus means it does not.
3. **The cyclic task decides.** It checks a device's interlocks just before
   the device takes a command, so two requests in one cycle cannot both get
   through. The gateway checks the same interlocks first, so the button is
   disabled with the reason, and the log says why.
4. **Interlocks only block.** In this goal an interlock that stops holding
   while the device is already open does nothing to the device (D65).
5. **Override** is a button on the device, at Service by default. It is a
   latch held in the cyclic task: the device's overridable interlocks are
   bypassed until someone releases it, All off, a bus loss, or the station
   dropping below the override's level (D67). An interlock can be marked as
   one that cannot be overridden.
6. **An override is never hidden.** The device's icon carries a badge, the
   header shows "Interlock overridden" on every tab, and every override and
   release is in the command log.
7. **The add-device skill** says how a new device type takes part in
   interlocks, so later devices are done the same way.

## Not in this goal

Trips: an interlock that acts on a device when its condition is lost
(D65; a later goal can add `on_lost`). A reason typed with each override.
Systems and behavior trees (Goal 7); their commands will go through the
same check with nothing more to do. Conditions on analog inputs that are not
gauges, on MFC flow readings, or on a system's state. "Any of" conditions:
every condition of one interlock must hold. A robot device type: until
there is one, a robot's home switch is a digital input. An editor for
interlocks: they are in the device file.

Software interlocks are equipment protection and process correctness. They
are not a safety function and are never documented as one (AGENTS.md,
safety rules). In particular, mixing O₂ and H₂ must also be prevented in
hardware; the software interlock is a second layer.

## Bench hardware

No new terminals. The bench device file
`configs/bench-interlock-devices.toml` uses two valves with travel times on
EL2008 outputs (indicator LEDs) and one EL1008 input as the "arm home"
switch, driven through a loopback wire from a spare output or a switch.

## Design for this goal

### Where things live

```
crates/vc-config        + [[device.interlock]]: parse, check, resolve
crates/vc-api           + Command::Interlock, InterlockDescription,
                          Snapshot::interlocks, RejectReason::Interlocked and
                          NothingToOverride, registry ids interlock.override
                          and interlock.release, DeviceKind::interlockable()
crates/vc-rt            + the interlock table in the task, the check before a
                          device takes a command, the override latch
crates/vc-gateway       + Denial::Interlocked, releasing overrides on a level
                          drop, the log entries
crates/vc-panel         + interlock rows and the override button (vc-bench)
apps/vc-operator        + tray section, icon badge, header indicator
crates/vc-theme, themes + three tokens
configs/demo-tool       + gasbox.v_h2, the interlocks, an arm_home input
.claude/skills/add-device  + how a device type takes part in interlocks
```

### The device file

An interlock belongs to the device whose commands it blocks. TOML attaches
each `[[device.interlock]]` table to the `[[device]]` above it.

```toml
[[device]]
name = "v_o2"
system = "gasbox"
type = "valve"
normally = "closed"
output = "do.ch4"
open_travel_ms = 250
close_travel_ms = 250
on_fault = "off"

[[device.interlock]]
commands = ["valve.open"]
require = [{ device = "v_h2", state = "closed" }]
reason = "H2 valve must be closed"

[[device]]
name = "v_h2"
system = "gasbox"
type = "valve"
normally = "closed"
output = "do_h2.ch1"
open_travel_ms = 250
close_travel_ms = 250
on_fault = "off"

[[device.interlock]]
commands = ["valve.open"]
require = [{ device = "v_o2", state = "closed" }]
reason = "O2 valve must be closed"

# A gate valve between a loadlock and the process chamber.
[[device]]
name = "v_gate"
system = "chamber"
type = "valve"
# …

[[device.interlock]]
commands = ["valve.open"]
require = [
  { device = "g_chamber", below = 0.1 },
  { device = "loadlock.g_ll", below = 0.1 },
]
reason = "both sides below 0.1 Torr"

[[device.interlock]]
commands = ["valve.close"]
require = [{ signal = "di.arm_home", on = true }]
reason = "robot arm must be home"
override = false
```

Keys of an interlock:

| Key | | Meaning |
|---|---|---|
| `commands` | required | Registry ids of this device's own kind (`valve.open`). Each must be interlockable (below) |
| `require` | required | One or more conditions; all must hold |
| `reason` | optional | Text for the screen and the log. Without it, one is made from the conditions: `needs gasbox.v_o2 closed` |
| `override` | optional, default `true` | `false`: the override button does not bypass this interlock |

Conditions:

| Form | Holds when |
|---|---|
| `{ device = "<name>", state = "<state>" }` | The device is in that state (table below) |
| `{ device = "<gauge>", below = <p> }` | The gauge has a valid reading below `p`, in its own unit |
| `{ device = "<gauge>", above = <p> }` | The gauge has a valid reading above `p` |
| `{ device = "<gauge>", above = <a>, below = <b> }` | Both: a window, `a < b` |
| `{ signal = "<digital input>", on = true \| false }` | The input is valid and reads that level |

- A device in the same system is named by its short name; one in another
  system, or with no system, by its full name (`chamber.v_gate`).
- A gauge: an invalid reading fails every condition; over range fails
  `below` and passes `above` when `above` is at most the gauge's `max`;
  under range does the reverse.
- A signal is the input as the snapshot shows it, after any inversion the
  bus file gives it. It may be an input a device owns, though naming the
  device's state is usually clearer.
- Interlocks may point at each other (O₂ and H₂). That is not a loop: each
  is a check made when a command arrives.

A file is refused, with a message naming the device, the interlock and
condition by number, and the key, for: an unknown device, signal, state, or
command; a command of another kind; a command that cannot be interlocked;
a device naming itself; a state condition on a gauge or a pressure condition
on anything else; a signal that is not a digital input; `above` not below
`below`; a threshold that is not a finite number; an empty `commands` or
`require`; a condition with keys from two forms; an interlock on a device
with no commands; more than 16 interlocks on one device, or more than 8
conditions in one interlock (fixed tables in the cyclic task).

### Which commands can be interlocked (D66)

Goal 8 adds a third table beside these two, the commands an interlock can
send when its conditions are lost (`on_lost`, D92): see
[goal-08-interlock-trips.md](goal-08-interlock-trips.md).

The rule: a command that moves a device away from its safe state can be
interlocked; one that moves it towards it cannot, so a stop or an off is
never blocked. Valves and two-position devices are the exception: both
directions can be the dangerous one (a gate valve must not close on a robot
arm), so both can be interlocked. Reset only clears a fault and moves
nothing, so it is never interlocked.

| Kind | Interlockable | Never |
|---|---|---|
| Valve | `valve.open`, `valve.close` | `valve.reset` |
| Two-position | `two_position.actuate`, `two_position.return` | `two_position.reset` |
| MFC | `mfc.set_flow` with a value above zero | `mfc.set_flow` with zero, `mfc.reset` |
| Turbo pump | `turbo.start` | `turbo.stop`, `turbo.reset` |
| RF generator | `rf.on` | `rf.off`, `rf.set_power` (D175), `rf.regulate_forward` and `rf.regulate_load` (only while off), `rf.reset` |
| Throttle valve (Goal 11, D124) | `apc.open`, `apc.close`, `apc.set_pressure` (any value: zero opens it) | `apc.reset` |
| Temperature controller (Goal 17, D181) | `temp.set` (any value: zero is a temperature) | `temp.off`, `temp.reset` |
| Contactor (Goal 17, D182) | `contactor.on` | `contactor.off`, `contactor.reset` |
| Cryo pump (Goal 21, D202) | `cryo.start` | `cryo.stop`, `cryo.reset` |
| Geneva indexer (Goal 21, D209) | `geneva.go` | `geneva.stop`, `geneva.reset` |
| Rotation drive (Goal 21, D210) | `drive.start`, `drive.park` | `drive.stop`, `drive.reset` |
| RF match (Goal 19, D195) | none | all of them: none brings a power on or opens anything |
| Gauge | (no commands) | |

The states a condition can name:

| Kind | States |
|---|---|
| Valve | `open`, `closed` |
| Two-position | `actuated`, `rest` |
| MFC | `idle` (flow off), `controlling` (at setpoint) |
| Turbo pump | `stopped`, `at_speed` |
| RF generator | `off`, `on` |
| Throttle valve (Goal 11, D124) | `open`, `closed`, `controlling`; never `idle` (every output off, the valve left to itself) |
| Temperature controller (Goal 17, D181) | `off` (told to stop, which is not cool), `at_temperature` |
| Contactor (Goal 17, D182) | `off`, `on` |
| Cryo pump (Goal 21, D202) | `off`, `cold`, and its temperature in K (D203) |
| Gauge | none; use `below` / `above` |

A temperature controller has a reading to compare as well:
`temperature_below` / `temperature_above`, in °C (Goal 17, D180). One that
is not known holds neither.

Moving states (`opening`, `accelerating`, …) and `fault` cannot be named:
a condition asks for a settled state.

Both tables are data in `vc-api`: `DeviceKind::interlockable(command)`
and `DeviceKind::condition_states()`, so the device file, the gateway, and
the tests read one list. A new kind must fill in both (the add-device
skill, step 6.7).

### What the interlock does not stop (D68)

- **All off is never interlocked.** It closes the gate valve on an arm that
  is not home, because every output goes off.
- **A device's own fault reaction** (`on_fault = "off"`), **a lost bus,
  shutdown, `kill -9`, and a power or air failure** switch the output off
  in the same way. AGENTS.md requires every exit path to leave outputs off,
  so this stays.
- The software interlock stops a person or a sequence from asking for the
  move. Protecting a robot arm from a normally-closed gate valve losing
  power or air needs hardware (an arm-extended switch in the valve's
  solenoid circuit, or a pneumatic hold). The device file's comment and
  the tray say so for an interlock on a move towards the safe state.

### In the cyclic task

- At startup each device's interlocks become fixed arrays: the commands
  (as a bit per interlockable command), the conditions (other device's
  index and a state, a gauge's index and its thresholds, or a signal's
  slot and level), and whether it can be overridden. Nothing allocates
  after that; the `no_alloc` test covers it.
- **The check is made in the device loop, just before a device takes a
  pending command**, against the states the other devices have at that
  moment of the cycle: those before it have already stepped this cycle.
  So if "open O₂" and "open H₂" arrive in one cycle, the first valve to
  step starts `Opening`, and the second sees it is not `closed` and is
  refused. A test sends both in one cycle, in both orders.
- A refused command gets the outcome `Rejected(Interlocked)` and is counted
  in `rejected_commands`. The device does not see it.
- `mfc.set_flow` is checked only for a value above zero.
- Every cycle the task also works out which interlocks are not met, for the
  screens: `Snapshot::interlocks`, one entry per device, with a bit per
  unmet interlock and whether the override is on. This is display; the
  check before a command is what decides.

### Override (D67)

- **Two registry commands**, `interlock.override` and `interlock.release`,
  with a device as their target and **Service** as their default level.
  They are a new `Command::Interlock { device, action }`, not device
  commands: the device's state machine never sees them.
- **`access.toml` sets their level** like any other command: by exact id,
  `interlock.*`, in `[commands]`, `[system.<name>]`, or `[device."<name>"]`.
  `valve.*` does not include them. Lowering below Service needs a `lower`
  reason, as for everything else. Levels stay in one file; the device file
  only says whether an interlock can be overridden.
- **The latch is in the cyclic task**, one per device. While it is on, the
  device's interlocks with `override = true` are not checked. Those with
  `override = false` still are.
- **What sets it:** `interlock.override` on a device with at least one
  overridable interlock. On one with none, the outcome is
  `Rejected(NothingToOverride)`; the gateway refuses it first, and the tray
  does not show the button.
- **What clears it:** `interlock.release`; All off; a bus loss; and the
  station dropping below the level the override needs for that device. The
  last is the gateway's: when the session changes (logout, auto-logout, a
  lower login), it sends `interlock.release` for each overridden device the
  new level could not have overridden. It is logged with the cause
  `logout`. An override therefore lasts at most as long as a session at its
  level. It is never saved, so a restart starts with none.
- **Overriding needs a confirmation** that names the device and each
  interlock it bypasses, including any that do not hold right now. There is
  no reason field in this goal.
- An override does not move anything. It only lets the next commands
  through; the person still presses Open.

### In the gateway

The check order becomes: resolve, level, state, **interlock**.

- `Denial::Interlocked` carries the device and the interlock; its text is
  the interlock's reason: "Interlocked: H2 valve must be closed". The
  button shows it on hover, as it shows "Needs Service".
- `check` and `submit` still agree on every command, level, and interlock
  state; a test checks it.
- The gateway's answer uses the latest snapshot and can be a cycle out; the
  cyclic task's `Interlocked` outcome is final, and the log records it.

### Command log

```json
{"kind":"command","command":"valve.open","target":"gasbox.v_o2",
 "result":"refused: interlocked: H2 valve must be closed", …}
{"kind":"command","command":"valve.open","target":"gasbox.v_o2",
 "result":"rejected: interlocked", …}
{"kind":"command","command":"interlock.override","target":"gasbox.v_o2",
 "result":"applied","user":"service", …}
{"kind":"command","command":"interlock.release","target":"gasbox.v_o2",
 "result":"applied","cause":"logout", …}
```

- `cause` is new and only present on a request the gateway made itself.
- At startup, each interlock with `override = false` and each
  `access.toml` entry for the interlock commands is written as a `policy`
  entry, so the log shows what could be bypassed and by whom.

### Screens

- **Tray.** An Interlocks section for a device that has any: one row per
  interlock with a met or not met mark (shape as well as colour), its
  reason, and "cannot be overridden" where that applies. Below them,
  **Override** (or **Release** while on), enabled by `gateway.check`, with
  "Needs Service" on hover. Override opens the confirmation. A blocked
  command button shows the interlock's reason on hover.
- **Canvas.** A small badge on the device's icon: "blocked" while an
  interlock of one of its commands is not met, "overridden" in the warning
  colour while the latch is on.
- **Header.** "Interlock overridden: gasbox.v_o2" (or "2 interlocks
  overridden"), beside All off, on every tab. Clicking it opens the device's
  tray on the Manual tab.
- **Maintenance** lists every interlock of the tool, as the device file
  gives it, under "Interlocks".
- **`vc-bench --devices`** shows the same rows and the button in the panel.
- **Tokens**, by the AGENTS.md procedure in one commit with both built-in
  themes: `color.interlock.blocked` (default `{text.secondary}`),
  `color.interlock.overridden` (default `{warning.text}`, checked for
  contrast), and `size.interlock_badge`.

### Demo tool

- `gasbox.v_h2` on `do_h2.ch1`, a second EL2008 at the end of the bus, so
  `do.ch8` stays free for the raw I/O on Maintenance; travel times like
  `v_o2`, and the O₂/H₂ pair above.
- `chamber.v_gate`: open needs `g_chamber` below 0.1 Torr; close needs
  `di_rf.ch5`, renamed `arm_home` in `bus.toml`, on, and cannot be
  overridden. `--sim-force` sets the input and holds the gauge, so every
  case can be shown with no hardware.
- The layout gets a place for `v_h2`; the device-count tests change with
  it.

### Tests

- Device file: the demo tool's interlocks resolve; one test per bad file in the
  list above, each naming the device, the interlock, and the key;
  unknown keys in an interlock or a condition refused.
- API: every kind's `interlockable` and `condition_states` match the
  tables; no kind lists Reset, a stop, or an off as interlockable.
- Cyclic task: each condition form met and not met; a fault, invalid I/O,
  and a lost bus fail a condition; the two-requests-in-one-cycle test in
  both orders; `set_flow` 0 is never blocked; All off with interlocks not
  met still turns everything off; the latch: set, bypasses only overridable
  interlocks, refused with nothing to override, cleared by release, All
  off, and a bus loss; `no_alloc` with interlocks and the latch.
- Gateway: `Denial::Interlocked` with its reason; `check` and `submit`
  agree; a logout releases an override, and a login at a level that could
  still override does not; the log entries above.
- Application (`egui_kittest`, both themes): the tray shows the rows and
  the reason; Open is disabled with the reason; as Viewer the Override
  button says "Needs Service"; as Service it opens the confirmation, and
  then the badge and the header indicator show; logout clears them.

## Steps

- [x] **6.1 Decisions and this document.** D64 to D68; the roadmap
  renumbered; forward references in AGENTS.md, `docs/architecture.md`, and
  `docs/target-setup.md` follow it.
  *Check:* this document leaves nothing open.
  *Result (2026-11-27):* settled with the user, including the per-kind
  tables (D66), and merged in PR #20.
- [x] **6.2 Device file.** `[[device.interlock]]` parsed, checked, and
  resolved in `vc-config`; `interlockable` and `condition_states` in
  `vc-api`; the demo tool's `v_h2`, `arm_home`, and interlocks.
  *Check:* the device-file and API tests; every existing test passes.
  *Result (2026-11-27):* `crates/vc-api/src/interlock.rs` (five tests)
  and `crates/vc-config/src/interlocks.rs`, with eight tests in
  `crates/vc-config/tests/interlocks.rs` on the demo bus; `cargo xtask ci`
  clean. As built:
  - `vc-api` has `ConditionState`, `DeviceKind::interlockable`,
    `condition_states`, `condition_state(name)`, and `command_with_id`
    (a registry id to this kind's command), and the limits
    `MAX_INTERLOCKS` (16) and `MAX_CONDITIONS` (8). `vc-config` now
    depends on `vc-api` to read them; there is no cycle, since `vc-api`
    depends only on `vc-device`.
  - `ResolvedDevice` has `interlocks: Vec<ResolvedInterlock>` (commands,
    conditions, reason, overridable) and `kind()`. `Condition` is
    `State`, `Pressure` (`above`, `below`), or `Signal`. Interlocks are
    resolved after every device, so a condition can name one further down.
  - Messages name the device, the interlock and condition by number, and
    the key (``device `gasbox.v_o2`, interlock 2, condition 2, key
    `state` ``), like the rest of the device file; not a line, as first
    written here.
  - A made reason reads `needs gasbox.v_o2 closed, chamber.g_chamber
    below 0.1 Torr`. A short name that exists only in another system is
    refused with a hint to use `<system>.<name>`.
  - Demo tool: `v_h2` is on a second EL2008, `do_h2`, at the end of the
    bus, because `do.ch8` was the last free output and the Maintenance
    tests toggle it. `di_rf.ch5` is renamed `arm_home` and held on by the
    simulator. Moving `v_gate` to another system in the operator and
    layout tests now also gives its gauge's full name.
- [x] **6.3 The check in the cyclic task.** The fixed table, the check
  before a device takes a command, `Interlocked` outcomes,
  `Snapshot::interlocks`.
  *Check:* the cyclic-task tests above, `no_alloc` included.
  *Result (2026-11-27):* eight tests in `crates/vc-rt/tests/interlocks.rs`
  on the demo tool, three more in `crates/vc-api/src/interlock.rs`, and
  `a_cycle_with_interlocks_does_not_allocate` in `no_alloc`; `cargo xtask
  ci` clean. As built:
  - Each task device keeps its `ResolvedInterlock`s from the device file,
    copied once at startup and only read in the cycle. The limits of 16 and
    8 bound them; there is no separate table format.
  - The check is in the device loop, just before each device steps: a
    pending command that an interlock names is dropped with
    `Rejected(Interlocked)` (new `RejectReason`, text `interlocked`) and
    counted in `rejected_commands`. `SetFlow` is checked only above zero;
    not a number is still the device's own refusal.
  - `vc-api` decides whether a condition holds: `ConditionState::holds`
    and `interlock::pressure_holds`. A signal condition reads the input's
    raw level and its validity, as the snapshot does.
  - `Snapshot::interlocks` has one `InterlockStatus` per device: `unmet`,
    a bit per interlock, and `overridden` (always false until 6.4).
    While process data is missing, every interlock counts as unmet.
  - Found while testing: a valve with travel times and no switches is
    `Closing` for its travel time after startup, so `closed` does not hold
    until then. A lost bus did not fault it; that was a fault in the
    cyclic task, found on the target in 6.8 and fixed there (D70): now it
    faults like every other device, and `closed` does not hold until it
    is reset. A snapshot taken
    before the first cycle shows every device in its initial state, so the
    gateway's first check can pass where the task then refuses; the task
    decides.
  - Timing is measured on the target in 6.8.
- [x] **6.4 Override.** `Command::Interlock`, the registry ids, the latch,
  clearing on release, All off, and bus loss; `access.toml` accepts the
  new ids and `interlock.*`.
  *Check:* the latch tests; the `access.toml` tests for the new ids.
  *Result (2026-11-27):* six latch tests added to
  `crates/vc-rt/tests/interlocks.rs` (fourteen in all), five in
  `crates/vc-gateway/tests/access.rs`, and the registry's `id_of` test;
  `cargo xtask ci` clean. As built:
  - `Command::Interlock { device, action }` with `InterlockAction::Override`
    or `Release`. The registry has `interlock.override` and
    `interlock.release` (`registry::INTERLOCK_OVERRIDE`, `…_RELEASE`) with
    a new `Target::Interlock`, at Service.
  - `DeviceDescription` carries `interlocks: Vec<InterlockDescription>`
    (commands, reason, overridable) and `can_override()`. `id_of` gives the
    override ids only for a device that can be overridden; for any other
    the gateway answers "unknown command or target", and the cyclic task
    `Rejected(NothingToOverride)` (new `RejectReason`).
  - The latch is a flag on each task device. Override and Release are
    applied in the cycle they arrive, and both may be repeated; neither
    moves the device. All off clears every latch, and so does a lost bus
    (`BUS_LOSS_CYCLES`); a shorter glitch does not. Without process data
    the latch cannot be set (`NotExchanging`), like any other command.
  - `InterlockStatus::overridden` shows the latch; `unmet` still shows
    the interlocks that do not hold, so the screen can show what is
    bypassed.
  - `access.toml`: the two ids apply to each device that can be
    overridden, by exact id, `interlock.*`, or `*.override`; `valve.*`
    does not reach them. An entry for a device with nothing to override is
    an error. `configs/access/access.example.toml` gives an example.
  - Releasing on a level drop is the gateway's, in 6.5.
- [x] **6.5 Gateway and log.** `Denial::Interlocked`, the release on a
  level drop, `cause`, the `policy` entries.
  *Check:* the gateway and log tests.
  *Result (2026-11-27):* eight tests in
  `crates/vc-gateway/tests/interlocks.rs` against a real cyclic task on
  the demo tool; `cargo xtask ci` clean. As built:
  - The check order is resolve, level, state, interlock.
    `Denial::Interlocked(reason)` reads "Interlocked: H2 valve must be
    closed" and is logged as `refused: interlocked: <reason>`. The gateway
    decides it from the snapshot's `unmet` bits and `overridden` flag with
    the same rule as the task. The reasons are leaked once when the
    gateway is made, so `Denial` stays `Copy`.
  - `Gateway::session_changed(&session, cause)` releases every override
    the new level could not have set, including one sent but not yet in
    the snapshot. `vc-operator` calls it at login, logout, and
    auto-logout; `vc-bench` at login and logout. The releases skip the
    level check and are recorded with the new session's user and level.
  - `Record::cause` and the log's `cause` key (`login`, `logout`,
    `auto-logout`) appear only on the gateway's own requests.
  - At startup, `Body::InterlockPolicy` entries (`kind` `policy`, with
    `scope`, `key`, and `detail`) list each interlock that cannot be
    overridden and each device whose override level is not the default.
    The Datalog tab shows the detail. Other raised levels are still not
    logged, as in Goal 5.
- [x] **6.6 Screens.** Tray section, confirmation, icon badge, header
  indicator, Maintenance list, `vc-bench` panel, the three tokens.
  *Check:* the application tests; checked on screen.
  *Result (2026-11-27):* checked on screen by the operator. Six operator
  tests (both themes where it matters) and one panel test; `cargo xtask
  ci` clean. As built:
  - Tray: an Interlocks section with one row per interlock, `Met: …` or
    `Not met: …` (the latter in `interlock.blocked`), then `Blocks Open`
    and `; cannot be overridden` where so. An interlock on Close or Return
    adds "All off, a fault, or a lost bus still moves it: not a safety
    function". Then "Interlocks overridden" (in `interlock.overridden`)
    and Override or Release, enabled by `gateway.check`. A blocked
    command's hover says "Interlocked: <reason>". The setpoint button of an
    MFC is checked as a flow above zero; Flow off on its own.
  - Override opens a modal, "Override interlocks?", listing each
    interlock as `Bypassed (met|not met): …` or `Still checked: …`, with
    Override interlocks and Cancel. Release is sent at once.
  - Canvas: a badge on the icon's top-left corner, opposite the "assumed"
    ring: a hollow square in `interlock.blocked` while any interlock does
    not hold, a filled disc in `interlock.overridden` while overridden
    (the override wins). The icon's accessible label gains
    `(interlocked)` or `(interlock overridden)`.
  - Header: "Interlock overridden: gasbox.v_o2", or "N interlocks
    overridden", left of All off on every tab; clicking it opens the
    device on Manual.
  - Maintenance: "Interlocks in the device file", collapsed, one line per
    interlock. The panel's device rows (Maintenance and `vc-bench`) have an
    Interlocks column: `all met` or `not met: …`, `overridden`, and
    Override, which becomes "Confirm override" for a second click, or
    Release.
  - Tokens: `color.interlock.blocked` (`{text.secondary}`),
    `color.interlock.overridden` (`{warning.text}` dark, `{log.denied}`
    light, for contrast on `panel.sunken`), `size.interlock_badge` (14).
- [x] **6.7 The add-device skill.** A new section in
  `.claude/skills/add-device/SKILL.md`, written from what 6.2 to 6.6
  built: a new kind fills in `interlockable` and `condition_states` (the
  rule above, with the valve exception for two-way actuators); asks the
  user which of its commands move away from its safe state, and which
  states a condition may name; adds the kind to the interlock tests in
  `vc-config`, `vc-api`, and `vc-rt` and to `no_alloc`; checks its tray
  shows the Interlocks section; and adds an interlock to its bench device
  file. Also the step-0 question list and the checklist of files.
  *Check:* walking the skill against one existing kind (the turbo pump)
  finds every place this goal touched.
  *Result (2026-11-27):* a new section 6, "Interlocks", in
  `.claude/skills/add-device/SKILL.md` (later sections renumbered), the
  interlock questions in step 0 (always reviewed with the user, as
  tables), the decision and the bench check. Walked against the turbo
  pump, it finds each place this goal touched for a kind: its arms in
  `interlockable`, `condition_states`, and `ConditionState::holds` with
  their names, the `vc-api` table tests and `KINDS`, `kind_of` in
  `vc-config`, and its rows in `crates/vc-config/tests/interlocks.rs`
  (in `DEVICES`, the every-kind test, a state named by another device,
  `turbo.stop` refused, and its states in a message). The four places
  that hold the "zero is off" rule and the tray's `towards_rest` list do
  not apply to it, and the skill says when they do. Everything else Goal 6
  built is generic. The three things the skill asks of a new kind that the
  existing kinds lacked were then added for them, at the user's request:
  - Each bench device file (`bench-devices.toml`, `bench-mfc-devices.toml`,
    `bench-turbo-devices.toml`, `bench-rf-devices.toml`) ends with a
    commented interlock to try on the bench, on a spare input: `di.ch8`,
    played by `relay.ch4`, or `di.ch1`, played by `do.ch1`, for the RF
    generator, whose file uses `di.ch5` to `di.ch8`.
  - `crates/vc-rt/tests/common/mod.rs` has `with_bench_interlock` (it
    uncomments that block, so the tests prove it loads) and
    `interlock_blocks_and_releases`. Each kind's own test file calls it:
    valve Open (never Close), MFC a flow (never zero), turbo Start (never
    Stop), RF on (never RF off), and a two-position device both ways, in
    `tests/devices.rs`, since it has no bench file of its own.
  - The valve, MFC, turbo, and RF `no_alloc` cases run with the bench
    interlock and a stretch where it blocks a command. The two-position
    device has no case of its own; the valve's covers its machine.
- [x] **6.8 On the target.** `configs/bench-interlock-devices.toml`; the
  acceptance criteria; timing. Results into `docs/target-setup.md`.
  *Check:* the acceptance criteria below.
  *In progress (2026-11-27):* `configs/bench-interlock-devices.toml`
  (`vc_config::BENCH_INTERLOCK_DEVICES`) and the bench test
  `apps/vc-bench/tests/bench_interlocks.rs`, which plays two Opens in one
  cycle, the gauge, the arm switch, the override, and All off on the real
  bus. The Goal 4 bench tests were found not to compile and were fixed
  first (`docs/target-setup.md`). The bad-device-file check passes.
  *Result (2026-11-27):* every acceptance criterion below passes on the
  target, with two notes; the results are in `docs/target-setup.md`,
  "Software interlocks on the target". The bench test passed twice, and
  the screen checks, the command log, and the `access.toml` raise (on the
  simulator: a user-owned copy is refused on the real bus, and `sudo`
  cannot run in the app's terminal) agree. Timing: a first 30-minute run
  gave 387 µs with the monitor allowed to blank and was not counted; a
  second, about 15 minutes with blanking off and an override held, gave
  150 µs and 0 overruns, accepted on that length (D69). A full 30-minute
  run made after the goal merged, on the same setup, gave 271 µs and 0
  overruns: the timing criterion is not met, and the follow-up is on Goal
  4's list (D69, revised). The cable pull
  found that a valve with no switches came back on when the bus did, a
  fault older than this goal; fixed (D70), and the repeat left every
  output off. Not played on the bench: a gauge with an invalid reading,
  which an EL3062 at 0 to 10 V never reports; the simulator tests cover
  it.

## Acceptance criteria

Interlocks:

- With H₂ open, Open on O₂ is disabled with "Interlocked: H2 valve must be
  closed", and the same holds the other way round.
- Two Opens sent in one cycle (from a test client on the target) open one
  valve; the other is `rejected: interlocked` in the log.
- The gate valve does not open while the chamber gauge reads above
  0.1 Torr, or while the gauge is invalid.
- With the arm-home input off, Close on the gate valve is disabled, and
  Override does not enable it (`override = false`). All off still closes it.
- A device file with an interlock on `valve.reset` or `turbo.stop` stops
  startup with a message naming the device, the interlock, and the key.

Override:

- As Viewer and Operator, Override shows "Needs Service". As Service it
  asks for confirmation, then O₂ opens with H₂ open; the icon badge and the
  header indicator show; both are in the log.
- Release, All off, and logging out each clear the override, and the
  logout's release is logged with its cause.
- Raising `interlock.override` to Engineer for `gasbox.v_o2` in
  `access.toml` makes Service see "Needs Engineer" for that device only.

Timing and faults:

- The Goal 5 timing run, repeated with interlocks loaded and an override
  on, is no worse than Goal 5's 181 µs, with 0 overruns.
- Closing the application, `kill -9`, and a cable pull leave every output
  off, as in Goals 2 to 5.

## Risks

| Risk | Mitigation |
|---|---|
| Someone treats a software interlock as a safety function | AGENTS.md rule; this document, the device-file comment, and the tray say so; O₂/H₂ and the arm need hardware as well |
| All off or a fault closes a gate valve on the arm | Cannot be prevented in software without breaking the outputs-off rule (D68); hardware protects the arm |
| An override is forgotten | Header indicator on every tab; cleared at logout and by All off; never saved |
| The gateway and the task disagree for a cycle | The task decides; the log records both |
| A condition reads a stale state | States of devices earlier in the loop are this cycle's; later ones are one cycle old, 1 ms; acceptable for permissives |
| The interlock table costs cycle time | Fixed arrays, at most 16 × 8 conditions per device, checked only when a command arrives; display bits once a cycle; the timing run checks it |
