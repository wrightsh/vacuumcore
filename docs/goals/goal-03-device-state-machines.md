# Goal 3 — Device state machines

Status: done 2026-11-23. All steps and acceptance criteria met on the simulator and the bench.

## Outcome

The first level above I/O exists. A **device** is a state machine that owns
a few I/O signals, accepts commands, and reports its state.

1. A new crate, `vc-device`, holds device state machines as plain Rust
   with no knowledge of the bus. Each one is tested on its own: a test
   hands it a time, input values, and a command, and checks the state and
   the outputs it returns.
2. The first state machine is a **generic two-position device**: one
   digital output, two digital inputs (one per end position), a timeout in
   each direction, and a fault state.
3. A **valve** is built on the two-position device. It has the states
   Open, Closed, Opening, Closing, and Fault, and accepts Open, Close, and
   Reset.
4. A **device file** says which devices exist, what type each is, its
   timeouts and fault behaviour, and which named bus signals it is
   connected to.
5. The cyclic task steps every device each cycle, between reading inputs
   and writing outputs. Device commands and device status cross the same
   command queue and snapshot as I/O does today.
6. Every timed transition reports how long it took, measured in bus time.
7. `vc-bench` shows each device with its state, timing, and command
   buttons, on the simulator and on the bench.

## Not in this goal

Systems and behavior trees (Goal 6). The operator application and its
Manual tab (Goal 4). Device types other than the two-position device and
the valve: MFC, pressure gauge, turbo pump, and RF generator are added in
Goal 4, each following the pattern set here. Interlocks between devices
(Goal 6). Alarms, logging to disk, recipes (Goal 7). A separate daemon or
IPC (Goal 8). Distributed clocks (Q6).

## Bench hardware

As Goal 2, plus two wires:

- EL2008 output 2 → EL1008 input 2
- EL2008 output 3 → EL1008 input 3

The bench valve is not a real valve:

| Valve signal | Bus signal | What it is on the bench |
|---|---|---|
| Output | `do.ch1` | EL2008 output 1, LED only (its loop to `di.ch1` stays) |
| Open switch | `di.ch2` | Driven from `do.ch2` |
| Closed switch | `di.ch3` | Driven from `do.ch3` |

`do.ch2` and `do.ch3` are not owned by any device, so they stay ordinary
outputs. An operator at the bench panel, or a hardware test, plays the two
limit switches through them. Not switching one on is how a timeout is
produced.

The safety rule still holds: every output drives an LED or a loopback
input and nothing else.

## Design for this goal

### Where things live

```
device file ─┐
             ├─> vc-config: ResolvedDevices ──> vc-rt CyclicTask
bus file ────┘   (names → signal indices,        │  each cycle, per device:
                  ownership checked)             │  inputs from image ─┐
                                                 │                     v
                              vc-device: TwoPosition / Valve  step(now, inputs, command)
                              (no bus, no I/O crates)          │
                                                 │  outputs to image, status to snapshot
```

- `vc-device` depends on no other VacuumCore crate. It has no `unsafe`,
  does not allocate after construction, and never reads a clock.
- `vc-config` parses and resolves the device file.
- `vc-rt` connects the two: it copies input slots of the process image
  into a device's inputs, steps it, and copies its outputs back.
- `vc-api` carries the device command, description, and status types.

### Time

State machines are given the time; they never ask for it.

```rust
/// Time on the EtherCAT bus, in nanoseconds since the cyclic task started.
pub struct BusTime(pub u64);
```

- The I/O backend supplies it once per cycle through a new
  `IoBackend::bus_time()`. Both backends advance it by exactly one cycle
  period for every bus cycle, so it is the count of process-data exchanges
  times `cycle_ms`. It does not come from the wall clock or from a UI
  timer, and it is the same value for every device within one cycle.
- Resolution is one cycle (10 ms on the bench). A reported transition time
  runs from the cycle in which the output changed to the cycle in which
  the input was seen, so it includes the I/O round trip and the input
  filter of the terminal (3 ms on the EL1008).
- If distributed clocks are enabled later (Q6), the IgH backend can return
  the reference clock's time from the same method. Nothing above the
  backend changes.
- Tests pass any `BusTime` they like, so a 30-second timeout is tested in
  microseconds.

### Generic two-position device

One output and two end positions, named after the output level that
drives toward them:

- **Rest** — the position the device takes with the output off.
- **Actuated** — the position it takes with the output on.

States:

| State | Output | Leaves when |
|---|---|---|
| `Rest` | off | `Actuate` command; rest input lost; both inputs on |
| `Actuating` | on | actuated input on and rest input off → `Actuated`; `Return` command; timeout → `Fault` |
| `Actuated` | on | `Return` command; actuated input lost; both inputs on |
| `Returning` | off | rest input on and actuated input off → `Rest`; `Actuate` command; timeout → `Fault` |
| `Fault` | per `on_fault` | `Reset` command |

```
            Actuate                    actuated input
   Rest ───────────────> Actuating ───────────────────> Actuated
    ^                     │    ^                           │
    │ rest input          │    │ Actuate          Return   │
    └──────────────── Returning <──────────────────────────┘
                          │
        timeout, in either moving state ──> Fault ──Reset──> (see below)
```

Commands: `Actuate`, `Return`, `Reset`.

- A command for the position the device is already in or moving to is
  accepted and changes nothing. The timer is not restarted.
- A command for the other position while moving reverses the device and
  starts a fresh timer.
- `Actuate` and `Return` are rejected in `Fault`. `Reset` is rejected in
  any other state. Rejected commands are counted, as they are for I/O.

Faults, each with a cause the status reports:

| Cause | When |
|---|---|
| `ActuateTimeout` | in `Actuating` for `actuate_timeout_ms` without reaching the position |
| `ReturnTimeout` | in `Returning` for `return_timeout_ms` |
| `BothInputs` | both position inputs on for longer than `input_filter_ms` |
| `PositionLost` | in `Rest` or `Actuated`, the input for that position off for longer than `input_filter_ms` |
| `IoInvalid` | an input the device uses is not valid, or the bus is lost |

Output in `Fault`, from the configuration:

| `on_fault` | Output |
|---|---|
| `"off"` | off |
| `"hold"` | left as it was when the fault was detected |

(`"on"` was a third choice until D172.)

A lost bus is the exception: the output goes off whatever `on_fault` says,
also when the device was already in `Fault` with its output held on (D172), because the cyclic task already switches every output to
its safe value when the bus is lost (D24) and the device must agree with
what is on the wire.

`Reset` does not move anything. It leaves the output as it is and picks
the state from it: `Actuated` or `Rest` if the matching input is already
on, otherwise `Actuating` or `Returning` with a fresh timer. If the cause
is still present the device faults again.

At startup the output is off (outputs default to off). The device starts
in `Rest` if the rest input is on, otherwise in `Returning` with a fresh
timer, so a device that is not where its output says it should be shows up
as a `ReturnTimeout`.

The interface, in outline:

```rust
pub struct TwoPositionConfig {
    pub actuate_timeout: BusDuration,
    pub return_timeout: BusDuration,
    pub input_filter: BusDuration,
    pub on_fault: OnFault,            // Off | Hold
}

pub struct TwoPositionInputs {
    pub rest: bool,
    pub actuated: bool,
    pub valid: bool,                  // false: bus lost or an input flagged
}

impl TwoPosition {
    pub fn new(config: TwoPositionConfig) -> Self;
    /// One cycle. Returns the output level to write.
    pub fn step(&mut self, now: BusTime, inputs: TwoPositionInputs,
                command: Option<TwoPositionCommand>) -> StepResult;
    pub fn status(&self, now: BusTime) -> TwoPositionStatus;
}

pub struct StepResult { pub output: bool, pub command_rejected: bool }

pub struct TwoPositionStatus {       // Copy, fixed size
    pub state: TwoPositionState,
    pub fault: Option<FaultCause>,
    pub output: bool,
    /// Time spent so far in the current state, when it is a timed one.
    pub elapsed: Option<BusDuration>,
    /// The timeout that applies to the current state, when it is a timed one.
    pub timeout: Option<BusDuration>,
    /// How long the last completed transition to each position took.
    pub last_actuate: Option<BusDuration>,
    pub last_return: Option<BusDuration>,
}
```

Timing rules:

- The timer for a moving state starts at the `BusTime` of the step that
  changed the output.
- The transition time is recorded when the position is reached and kept
  until the next transition in that direction completes. A reversed
  transition records nothing.
- A timeout fires in the first step where `now - start >= timeout`.
- `Fault` after a timeout keeps `elapsed` and `timeout` as they were when
  it fired, so a client can show "timed out after 2.00 s".

### Valve

A valve is a two-position device plus the knowledge of which way round it
is plumbed:

| | `normally = "closed"` | `normally = "open"` |
|---|---|---|
| `Open` command | `Actuate` | `Return` |
| `Close` command | `Return` | `Actuate` |
| `Rest` / `Actuated` | `Closed` / `Open` | `Open` / `Closed` |
| `Returning` / `Actuating` | `Closing` / `Opening` | `Opening` / `Closing` |

States: `Open`, `Closed`, `Opening`, `Closing`, `Fault`. Commands: `Open`,
`Close`, `Reset`. Fault causes read `OpenTimeout` and `CloseTimeout`; the
others are unchanged. The status reports `last_open` and `last_close`.

`Valve` holds a `TwoPosition` and translates on the way in and on the way
out. It adds no states and no timers of its own, so everything tested on
the two-position device holds for the valve, and the valve's tests cover
only the translation.

A valve with no position switches, or with one, is the same machine with
an input left out of the configuration. A missing input is replaced by a
fixed travel time: the transition completes when `travel_ms` has passed,
and that direction cannot time out. `PositionLost` and `BothInputs` apply
only to inputs that exist.

### Device file

A second TOML file, loaded with the bus file. Unknown keys are errors, as
in the bus file.

```toml
# configs/bench-devices.toml
[[device]]
name = "v1"
# system = "chamber_a"       # optional; names are unique within a system
type = "valve"
normally = "closed"
output = "do.ch1"            # bus signal names, as in the bus file
open_input = "di.ch2"
closed_input = "di.ch3"
open_timeout_ms = 2000
close_timeout_ms = 2000
on_fault = "off"             # "off" | "hold"
# input_filter_ms = 50       # optional, default 50

# The generic type, for comparison. Not in the bench file.
[[device]]
name = "act1"
type = "two_position"
output = "relay.ch1"
actuated_input = "di.ch5"
rest_input = "di.ch4"
actuate_timeout_ms = 500
return_timeout_ms = 500
on_fault = "hold"
```

Checked at load, with errors that name the file, the device, and the key:

- Every signal exists on the bus, has the right direction, and is digital.
- **No signal is used twice.** An output belongs to one device. An input
  belongs to one device. This is the ownership rule from
  `docs/architecture.md`, enforced for the first time.
- Device names are unique **within a system** and contain no `.`. A device
  names its system with the optional `system` key (also no `.`); a device
  with none is at the top level of the tool. The full name,
  `<system>.<name>` (or just `<name>`), is unique in the file and is what
  `DeviceDescription::name` carries. Three identical chambers can each have
  a `foreline` valve. Systems have no entries of their own yet, so
  uniqueness of system names becomes a real check in Goal 4, when systems
  are declared.
- Timeouts are greater than zero and at least two cycles.
- A missing input has a `*_travel_ms` in its place, and the other way
  round.

`vc-bench --devices <file>` loads it. With no option there are no devices
and the panel behaves as in Goal 2. The device file has no notion of a
system yet; grouping devices into systems arrives with the Manual tab in
Goal 4.

### Cyclic task

One cycle becomes:

1. receive process data; read `bus_time`
2. apply commands (I/O commands and device commands)
3. read inputs into the image
4. step every device: inputs from the image, outputs into the image
5. compute the remaining outputs (manual and toggle modes, as today)
6. write outputs, send
7. fill the snapshot, including one status per device

Rules:

- A raw I/O command (`SetDigital`, `SetAnalog`) for a signal owned by a
  device is rejected and counted. The device is the only writer.
- `AllOff` switches unowned outputs to their safe value as today, and
  gives every device a `Return` command, or clears its output if it is in
  `Fault`. The result on the wire is the same as today: every output off.
- On bus loss every device goes to `Fault` with `IoInvalid` and its output
  off. Outputs come back only by `Reset` and a new command, which matches
  "outputs resume only on command" (D24).
- A device command is refused while process data is not being exchanged,
  like any other command that sets an output.
- Shutdown and `Drop` write safe values for every output, owned or not, as
  today. `on_fault = "hold"` never applies on the way out.
- Devices are built at startup and stored in a fixed slice. The
  no-allocation test covers a task with devices.

### API types (in `vc-api`)

```rust
struct DeviceId(u16);                       // index into the description and the snapshot

enum Command {
    // ... the Goal 2 commands
    Device { device: DeviceId, command: DeviceCommand },
}

enum DeviceCommand { Actuate, Return, Open, Close, Reset }

struct DeviceDescription {                  // sent once, with the IoDescription
    name: String,
    kind: DeviceKind,                       // TwoPosition | Valve
    commands: Vec<DeviceCommand>,           // what this kind accepts
    signals: Vec<(String, SignalId)>,       // role name → signal, e.g. ("open_input", di.ch2)
}

enum DeviceStatus {                         // Copy; one per device in every snapshot
    TwoPosition(TwoPositionStatus),
    Valve(ValveStatus),
}
```

- `SignalDescription` gains `owner: Option<DeviceId>` so a client can show
  an owned signal as read-only.
- `Snapshot` gains `devices: Box<[DeviceStatus]>`, sized at startup and
  filled in place like the other slices.
- A command of the wrong kind for a device (`Open` to a plain two-position
  device) is rejected and counted.
- Goal 4 extends `DeviceCommand`, `DeviceKind`, and `DeviceStatus` for the
  other device types. That is the reason `DeviceStatus` is an enum now.

### Simulator

The simulator gains a model of a two-position actuator so the whole path
runs with no hardware:

```toml
[[sim.actuator]]
output = "do.ch1"
actuated_input = "di.ch2"
rest_input = "di.ch3"
travel_ms = 300
```

While the output is on, the actuator moves toward actuated; while off,
toward rest. An input is on only at its end of travel. `--sim-force
di.ch2=0` (already there from Goal 2) holds an input and produces a
timeout. The simulator's `bus_time` is cycle count times period, so tests
that run it step by step are exact.

### Bench panel

`vc-bench` gains a "Devices" section above the I/O groups, built from the
device descriptions like the rest of the panel:

- One row per device: name, kind, state, fault cause when faulted.
- While moving: elapsed and timeout, e.g. `Opening 0.42 / 2.00 s`.
- Last transition times, e.g. `open 0.31 s · close 0.29 s`.
- One button per command the device accepts. `Reset` is enabled only in
  `Fault`; the others are disabled in `Fault`.
- In the I/O groups, a signal owned by a device is shown read-only with
  the owner's name.

This is a diagnostic view. The graphical Manual tab is Goal 4.

## Steps

- [x] **3.1 Bench wiring and decisions.** Fit the two wires. Add them as
  `[[sim.link]]` entries to `configs/bench.toml`. Record this goal's
  decisions in `docs/decisions.md` as they are made.
  *Check:* in the Goal 2 panel, `do.ch2` lights `di.ch2` and `do.ch3`
  lights `di.ch3`.
  *Progress:* D31 is in. The two `[[sim.link]]` entries were replaced in
  3.5 by the simulator actuator (D33), since the actuator drives `di.ch2`
  and `di.ch3` in the simulator. The two physical wires still have to be
  fitted and checked on the bench.
- [x] **3.2 `vc-device` and the two-position state machine.** The crate,
  `BusTime` and `BusDuration`, `TwoPosition` with its configuration,
  inputs, commands, status, and fault causes.
  *Check:* unit tests, with no I/O crate in the dependency tree
  (`cargo tree -p vc-device` shows none):
  - one test per row of the state table, and per fault cause;
  - every `on_fault` setting, for each timed state;
  - a timeout fires on the exact step, not one early or one late;
  - reported transition times equal the bus time that passed, at 1 ms,
    10 ms, and 100 ms steps;
  - reversal mid-travel, repeated commands, and commands in `Fault`;
  - `Reset` with the cause gone, and with it still present;
  - a test that feeds every combination of state, command, and inputs and
    checks the invariants: no panic, the output changes only on a
    transition, `Fault` is left only by `Reset`.
- [x] **3.3 Valve.** `Valve` over `TwoPosition`, both `normally`
  settings; the versions with one or no position input and a travel time.
  *Check:* unit tests for the translation in both directions for both
  settings; a valve with no inputs opens and closes in exactly its travel
  time and never times out.
- [x] **3.4 Device file.** Types, parsing, and resolution in `vc-config`;
  `configs/bench-devices.toml`; the ownership check.
  *Check:* unit tests; each kind of bad file gives a specific error
  (unknown signal, wrong direction, analog signal, signal used twice,
  duplicate name, missing timeout, both an input and a travel time).
- [x] **3.5 Devices in the cyclic task, on the simulator.**
  `IoBackend::bus_time`, the new cycle order, `Command::Device`,
  `DeviceDescription`, `DeviceStatus` in the snapshot, ownership of
  outputs, `AllOff`, bus loss, the simulator's actuator model.
  *Check:* tests on `CyclicTask` over `SimBackend`: a valve opens and
  closes and reports a time equal to the simulated travel plus the known
  cycles of latency; a held input gives the right timeout fault and the
  configured output; a raw command to an owned output is rejected; bus
  loss faults the device with its output off; `AllOff` and shutdown leave
  every output off; the no-allocation test passes with devices.
- [x] **3.6 Devices in the bench panel, on the simulator.** The "Devices"
  section, read-only owned signals, the `--devices` option.
  *Check:* `egui_kittest`: clicking Open shows Opening then Open with a
  time; a forced input shows Fault with its cause and only Reset enabled;
  Reset recovers. Manual check on a development machine.
- [x] **3.7 On the bench.** Run the panel and an `#[ignore]`d hardware
  test against the real bus. The test plays the limit switches through
  `do.ch2` and `do.ch3`.
  *Check:* the acceptance criteria below. Results into
  `docs/target-setup.md`.

## Acceptance criteria

State machine, with no bus:

- `cargo test -p vc-device` passes on macOS and Linux and exercises every
  state, command, and fault cause.
- `vc-device` builds with no dependency on `vc-io`, `vc-ethercat`,
  `vc-rt`, or `vc-config`.

On the simulator:

- With `configs/bench-devices.toml`, the valve opens and closes from the
  panel, shows each state in turn, and reports open and close times that
  match the simulated travel time to within two cycles.
- Holding a limit switch off gives `OpenTimeout` or `CloseTimeout` after
  the configured time, to within one cycle. The output then matches
  `on_fault`, for each of its settings.
- `Reset` returns the valve to service once the cause is gone. Open and
  Close do nothing while it is faulted.
- A device file that names a missing signal, or uses one signal twice, is
  refused at startup with a message naming the device and the signal.

On the bench:

- Open from the panel switches `do.ch1` on. Switching `do.ch2` on by hand
  within the timeout shows Open and a time; not doing so shows
  `OpenTimeout`.
- The hardware test, playing the switches 300 ms after each command,
  measures open and close times of 300 ms to within 30 ms over 100
  operations.
- The valve output cannot be changed from its I/O row.

Faults:

- Cable pull with the valve open: the valve shows Fault (`IoInvalid`); on
  re-plug the output is off and stays off until Reset and Open.
- Closing the panel and `kill -9` leave `do.ch1` off, for every `on_fault`
  setting.

Timing:

- The Goal 1 timing criteria still hold with devices in the cycle.

## Risks

| Risk | Mitigation |
|---|---|
| `on_fault = "hold"` reads like a safety function | It is equipment protection only. Shutdown, bus loss, and the terminal watchdog still switch the output off, and the document says so |
| The two-position interface does not fit the Goal 4 devices | It is not meant to. Each device type has its own inputs and status; only `BusTime`, the command path, and the status enum are shared |
| `PositionLost` trips on switch bounce | `input_filter_ms`, default 50 ms; measured on the bench in 3.7 |
| Bus time counted from cycles drifts from real time when cycles overrun | Overruns are already counted and have been zero in every soak; a reported time is "bus cycles", and the document says so. Distributed clocks (Q6) are the fix if it ever matters |
| The device file format has to change when systems arrive | Devices stay a flat list and carry an optional `system` label; Goal 4 adds `[[system]]` entries that declare those names, so existing device entries do not move |
| Goal 2 is still open | 3.1–3.4 touch nothing Goal 2 touches; do not start 3.5 until 2.7 is merged |
