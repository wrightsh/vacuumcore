# Goal 2 — Analog I/O and a terminal catalogue

Status: done 2026-11-17. Steps 2.1 to 2.7 are merged (2.7 in PR #10); the
optional step 2.8 was not done.

## Outcome

`vc-bench` drives a bus that is described in a file, not in code:

1. A **terminal catalogue** (data files) describes each terminal type:
   identity, sync managers, PDOs, the signals they carry, default scaling,
   and settable parameters. Adding a terminal type of a kind already
   supported means adding a catalogue file, not Rust code.
2. A **bus configuration file** lists which terminal sits at which position,
   names its signals, and overrides scaling and parameters per channel.
3. The process image, the commands, the snapshot, and the panel are all
   built from those two at startup. Analog values are shown and commanded
   in engineering units.
4. The bench runs all six slices: EL1008, EL2008, EL3062, EL4002, EL3314,
   EL2624.

The same configuration runs on a development machine against the simulator.

## Not in this goal

Devices (Goal 3), systems, behavior trees, interlocks (Goal 6). A separate
daemon or IPC (Goal 8). Logging to disk and trends (Goal 7). Output ramps and
waveforms other than the existing digital toggle. Non-linear conversions
(log-scale gauges, MFC curves) — these belong to the device that owns the
signal. Importing Beckhoff ESI XML. Distributed clocks (Q6: none of the six
terminals needs them). Changing PDO assignments at runtime, hot-plug, more
than one master or domain.

## Bench hardware

| Item | Notes |
|---|---|
| EK1100, EL1008, EL2008, EL9011, 24 V supply, PC | As in Goal 1 |
| EL3062 | 2-channel analog input, 0–10 V, 12 bit, single-ended |
| EL4002 | 2-channel analog output, 0–10 V, 12 bit |
| EL3314 | 4-channel thermocouple input, internal cold-junction compensation |
| EL2624 | 4-channel relay output, potential-free make contacts |
| Type K thermocouple | On EL3314 channel 1 |
| Multimeter | For the analog output check |

Slice order as built (read from the bus on 2026-11-16):

| Position | Terminal | Revision | E-bus current |
|---|---|---|---|
| 0 | EK1100 | 0x00120000 | supplies 2000 mA |
| 1 | EL2008 | 0x00100000 | 110 mA |
| 2 | EL1008 | 0x00100000 | 90 mA |
| 3 | EL3062 | 0x00100000 | 130 mA |
| 4 | EL4002 | 0x00100000 | 140 mA |
| 5 | EL3314 | 0x00110000 | 200 mA |
| 6 | EL2624 | 0x00120000 | 200 mA |

E-bus load is 870 mA of the coupler's 2000 mA. The EL2008 and EL1008 have
swapped places since the table in `docs/target-setup.md` was written; Goal 1
finds them by product code, so it is unaffected, but that table needs
updating in step 2.1.

Wiring as built:

- EL4002 output 1 → EL3062 input 1, output 2 → input 2.
- EL2008 output 1 → EL1008 input 1.
- 24 V feeds one side of all four EL2624 relay contacts; the other side of
  relay *n* goes to EL1008 input 4 + *n*. Input 5–8 follows relay 1–4.
- EL3314: type K thermocouple on channel 1, a wire link across channel 2
  (reads the terminal temperature), channels 3 and 4 open (exercises the
  open-circuit status).

The safety rule still holds: the relays and the analog outputs drive
nothing but the loopback inputs and a meter.

## EtherCAT configuration

Identities and PDO layouts below were read from the bench with
`ethercat slaves -v` and `ethercat pdos` on 2026-11-16. CoE values were
read the same day with `ethercat upload`; both are recorded in
`docs/target-setup.md`. What is still open is listed under step 2.1.

| Terminal | Product code | Process data SM | PDOs (default assignment) | Per channel *n* |
|---|---|---|---|---|
| EL3062 | 0x0bf63052 | SM3, input, 8 bytes | 0x1A00, 0x1A02 | 4 bytes, see below; value 16 bit at 0x60n0:11 |
| EL4002 | 0x0fa23052 | SM2, output, 4 bytes | 0x1600, 0x1601 | value 16 bit at 0x70n0:01 |
| EL3314 | 0x0cf23052 | SM3, input, 16 bytes | 0x1A00–0x1A03 | 4 bytes, see below; value 16 bit at 0x60n0:11 |
| EL2624 | 0x0a403052 | SM0, output, watchdog on | 0x1600–0x1603 | 1 bit at 0x70n0:01 |

Bit layout of one analog input channel, in PDO order:

| Bits | EL3062 | EL3314 |
|---|---|---|
| 1 | 0x60n0:01 (underrange) | 0x60n0:01 Underrange |
| 1 | 0x60n0:02 (overrange) | 0x60n0:02 Overrange |
| 2 | 0x60n0:03 (limit 1) | 0x60n0:03 Limit 1 |
| 2 | 0x60n0:05 (limit 2) | 0x60n0:05 Limit 2 |
| 1 | 0x60n0:07 (error) | 0x60n0:07 Error |
| — | gap, 6 bits | gap, 7 bits |
| 1 | 0x180*m*:07 (TxPDO state) | 0x60n0:0F TxPDO State |
| 1 | 0x180*m*:09 (TxPDO toggle) | 0x180*n*:09 (TxPDO toggle) |
| — | gap, 1 bit | — |
| 16 | 0x60n0:11 (value) | 0x60n0:11 Value |

The EL3062 reports no entry names; the names in brackets are from its
documentation. Its second channel is PDO 0x1A02, so *m* is 0 and 2. The
EL4002 at this revision uses 0x7000:01 and 0x7010:01, as hoped.

Vendor ID 0x00000002 for all. Scaling:

| Terminal | Raw | Engineering | Status |
|---|---|---|---|
| EL3062 | 0 … 0x7FFF | 0 … 10 V | from the documentation; presentation and user scale read as default; checked with a meter in 2.6 |
| EL4002 | 0 … 0x7FFF | 0 … 10 V | as EL3062 |
| EL3314 | 1 count | 0.1 °C | confirmed: the linked channel reads 338 at a terminal temperature near 34 °C |

The EL3314 element type is a CoE setting per channel, 0x80n0:19. The bench
terminal reports 1 and open channels read 1200.0 °C, the top of the type J
range, so it appears to have been left on type J; 0 should be type K.
Confirmed on the bench in step 2.5: with 0 written at startup, the type K
thermocouple on channel 1 reads about room temperature.

The three analog terminals have a CoE mailbox; EL1008, EL2008, and EL2624
do not.

## Design for this goal

### Where things live

A new crate, `vc-config`, holds the catalogue and bus-configuration types,
their parsing, and their validation. It has no `unsafe` and no EtherCAT
dependency, so both `vc-io` (simulator) and `vc-ethercat` (IgH backend)
build from the same resolved description. `docs/architecture.md` gains the
crate in step 2.2. New dependencies: `serde` and `toml`, used only at
startup.

```
catalogue files ─┐
                 ├─> vc-config: ResolvedBus ─┬─> vc-io: ImageLayout, SimBackend
bus config file ─┘   (validated, non-RT)     └─> vc-ethercat: PDO config, offsets, SDOs
                                                       │
                              vc-rt CyclicTask over Image ──> vc-api Snapshot
```

### Catalogue

One TOML file per terminal type under `catalog/beckhoff/`. The six bench
terminals and the EK1100 are compiled into the binary; `--catalog <dir>`
adds or overrides types at startup. The format is VacuumCore's own, written
from Beckhoff documentation and `ethercat pdos` output (clean-room rule).

The format, as implemented in `vc-config` (abridged from
`catalog/beckhoff/el3062.toml`):

```toml
name = "EL3062"
vendor_id = 0x00000002
product_code = 0x0bf63052
description = "2-channel analog input, 0-10 V, 12 bit, single-ended"

[[sync]]
index = 3
direction = "input"

[[sync.pdo]]
index = 0x1a00
entries = [
    { index = 0x6000, sub = 0x01, bits = 1, signal = "ch1.underrange" },
    { index = 0x6000, sub = 0x02, bits = 1, signal = "ch1.overrange" },
    { index = 0x6000, sub = 0x03, bits = 2 }, # limit 1, not exposed
    { index = 0x6000, sub = 0x05, bits = 2 }, # limit 2
    { index = 0x6000, sub = 0x07, bits = 1, signal = "ch1.error" },
    { bits = 1 },                             # gap
    { bits = 5 },
    { index = 0x1800, sub = 0x07, bits = 1, signal = "ch1.txpdo_state" },
    { index = 0x1800, sub = 0x09, bits = 1 }, # TxPDO toggle
    { bits = 1 },
    { index = 0x6000, sub = 0x11, bits = 16, signal = "ch1.value" },
]

[signal."ch1.value"]
type = "i16"
scale = { raw = [0, 32767], eng = [0.0, 10.0], unit = "V" }
fault = ["ch1.error", "ch1.txpdo_state"]   # value is invalid while any is set
```

A one-bit entry with a `signal` needs no `[signal]` table. A parameter
looks like this (from `el3314.toml`):

```toml
[param."ch1.tc_type"]
index = 0x8000
sub = 0x19
type = "u16"
values = { K = 0, J = 1 }
```

What a catalogue entry can say:

- **Identity** — vendor ID, product code, name, description.
- **Layout** — sync managers (index, direction, watchdog) and PDOs with
  their entries, including unexposed gaps so bit positions are explicit.
- **Signals** — a name, a kind (`digital` or `analog`), a raw type (`bool`,
  `u8`, `i16`, `u16`, `i32`), default scaling for analog signals, and which
  status bits mark the value invalid.
- **Limits** — e.g. `max_toggle_hz` on the EL2624 so a relay cannot be
  toggled at 50 Hz. The value comes from the datasheet in step 2.1.
- **Parameters** — named CoE settings with index, subindex, size, and
  allowed values, e.g. `tc_type` on the EL3314 (`K`, `J`, `T`, …). They are
  written with `ecrt_slave_config_sdo*` before activation.
- **Output safe value** — what `AllOff` and shutdown write (0 for
  everything on this bench).

"A kind already supported" means: bit and integer signals in
cyclically exchanged PDOs, linear scaling, startup SDOs. A terminal that
needs something else (distributed clocks, multiplexed data, mailbox traffic
at runtime) needs code and is a later goal.

### Bus configuration

```toml
cycle_ms = 10

[[slave]]
position = 0
type = "EK1100"

[[slave]]
position = 4
type = "EL4002"
name = "ao"
[slave.signal."ch1.value"]
name = "setpoint_a"                       # optional rename
scale = { raw = [0, 32767], eng = [0.0, 500.0], unit = "sccm" }   # optional override

[[slave]]
position = 5
type = "EL3314"
name = "tc"
[slave.param]
"ch1.tc_type" = "K"

[[sim.link]]                              # simulator only
from = "ao.setpoint_a"
to = "ai.ch1.value"
```

- Signals are addressed as `<slave name>.<signal name>`. Names are unique;
  this is checked at load.
- **The bus must match the file.** At startup the scanned slaves are
  compared with the file position by position (vendor ID and product code).
  Any difference — missing, extra, or wrong type — is reported as a table
  and the program exits. This replaces discovery by product code, which
  cannot tell two terminals of the same type apart, and it supersedes the
  "unknown slaves are tolerated" part of D18.
- `vc-bench --scan` prints a starter file for the bus it finds, using the
  catalogue for type names.
- With no `--config`, `vc-bench` uses a built-in `configs/bench.toml` that
  describes the bench above.
- All validation errors name the file, the slave, and the signal.

### Process image

The process image is one raw `i32` per signal of the resolved bus, indexed
like its `signals`. In `vc-io`:

```rust
trait IoBackend {
    fn receive(&mut self);
    fn read_inputs(&self, image: &mut [i32]);   // fills input slots only
    fn write_outputs(&mut self, image: &[i32]); // takes output slots only
    fn send(&mut self);
    fn bus_state(&self) -> BusState;
}

fn describe(bus: &ResolvedBus) -> IoDescription;
```

- Every signal's raw value is held as an `i32`, whatever its width on the
  wire. The backend does the bit and byte packing.
- There is no separate layout type: backends and the cyclic task are both
  built from the `ResolvedBus`, and each keeps what it needs per signal.
- Scaling is linear, two points, computed in `f32` in the cyclic task:
  inputs raw → engineering after `read_inputs`, outputs engineering → raw
  (clamped to the scale's raw range) when the command is applied. It runs
  in the cyclic task because devices in Goal 3 will work in engineering
  units there.
- An input is valid when the working counter is complete and none of its
  fault bits is set. This also settles the note left by step 1.6 about
  stale inputs: they are shown as invalid, with the last value greyed.
- All sizes are fixed after startup. Nothing in the loop allocates; a test
  runs the cycle under an allocator that counts violations.

### API types (in `vc-api`)

```rust
struct SignalId(u16);                     // index into the description and the snapshot

enum Command {
    SetDigital { signal: SignalId, mode: OutputMode },   // Manual / Toggle as today
    SetAnalog  { signal: SignalId, value: f32 },         // engineering units, clamped
    AllOff,                                              // every output to its safe value
}

struct IoDescription { slaves, signals }  // names, kinds, units, ranges, toggle limits; sent once

struct Snapshot {             // every slice has one element per signal
    cycle: u64,
    raw: Box<[i32]>,
    eng: Box<[f32]>,          // equal to raw where there is no scale
    valid: Box<[bool]>,
    modes: Box<[OutputMode]>, // the mode in effect; meaningful for digital outputs
    rejected_commands: u64,
    bus: BusState,
    timing: CycleStats,
}
```

- The description crosses once, when the link is made; snapshots carry
  values only. This is the shape Goal 8 will put on a socket.
- `Snapshot` is no longer `Copy`. The three `triple_buffer` slots are
  allocated at startup and the cyclic task fills its slot in place
  (`CoreEnd::exchange`), so publishing still does not allocate.
- Commands that name an unknown signal, an input, or the wrong kind, and
  analog values that are not a number, are ignored and counted in
  `rejected_commands`.
- A toggle request faster than a signal's `max_toggle_hz` is slowed to it
  in the cyclic task. The snapshot carries the mode in effect, so the panel
  shows the actual frequency as it does today.
- Per-slave state is `Snapshot::slaves`, one `SlaveState` (online,
  operational, AL state) per slave, filled by `IoBackend::slave_states`.
  The IgH backend reads one slave's state per cycle, so each slave is
  fresh within as many cycles as there are slaves (70 ms on the bench).
  `BusState` stays bus-wide.

The `goal1` modules that carried the Goal 1 types through 2.3 and 2.4 were
removed in 2.5.

### IgH backend

- Configure every slave in the file from its catalogue entry; register
  every exposed entry and keep its byte and bit offset (as D18 does for the
  sixteen bits today).
- Multi-bit values are read and written little-endian at the registered
  offset. A multi-bit entry that is not byte-aligned is a startup error,
  not something to handle in the loop.
- Startup parameters are queued with `ecrt_slave_config_sdo8/16/32` before
  activation. New wrappers in the `master` module; no `unsafe` elsewhere.
- All output entries are written with their safe value before the first
  frame and on every exit path.

### Simulator

Built from the same resolved bus. Outputs feed inputs through the
`[[sim.link]]` entries, digital or analog. An analog link converts through the two
terminals' catalogue scalings, so it carries the voltage whatever units the
bus file gives the signals. Unlinked analog inputs hold a configurable constant;
a status bit can be forced from the command line to exercise the invalid
display.

### GUI

The panel is generated from the `IoDescription`: one group per slave, in
bus order, headed by position, name, and terminal type. What is drawn for a
signal follows from its direction and kind; nothing in the panel knows a
terminal type.

- Digital output: the Goal 1 row (on/off, mode, frequency, actual
  frequency, lamp). The actual frequency includes the signal's toggle
  limit.
- Digital input: lamp. On a terminal that also has analog signals the
  one-bit inputs are status bits and sit in a collapsed "Status bits"
  section.
- Analog output: a slider with a number field, in engineering units over
  the configured range; the value the cyclic task reports; the raw value.
- Analog input: value and unit; raw value; a status column that reads "ok",
  or names the fault bits that are set, or says "no process data". An
  invalid value is greyed.
- Status bar as today, plus a count of rejected commands when there are
  any. Each slave heading shows that slave's state, highlighted when it is
  not operational.

Options: `--config <file>`, `--catalog <dir>` (may repeat), `--scan`, and
for the simulator `--no-loopback` and `--sim-force <signal>=<raw>`.

## Steps

- [x] **2.1 Bench bring-up.** Done on 2026-11-16: slices fitted and wired;
  identities, PDO layouts, and CoE settings read and recorded in
  `docs/target-setup.md`. The EL3314 element numbering (0 = K, 1 = J)
  was confirmed on the bench in 2.5 and the EL4002 watchdog modes in 2.7.
  The EL2624 toggle limit stays at 1 Hz by choice (2026-11-17), so the
  datasheet switching rate is no longer needed.
  *Check:* all seven slaves listed in PREOP; every table in this document
  is marked as confirmed on the bench.
- [x] **2.2 `vc-config`.** Catalogue and bus-file types, parsing,
  validation, the seven catalogue files, `configs/bench.toml`.
  Merged (PR 5).
  *Check:* unit tests; the EL1008 and EL2008 catalogue entries resolve to
  the same layout as the statics in `vc_ethercat::terminal`; each kind of
  bad file produces a specific error.
- [x] **2.3 Process image and core loop on the simulator.** The process
  image, scaling, the new `IoBackend`, `Command`, `Snapshot`,
  `IoDescription`, `CyclicTask` over the image, `SimBackend` from a
  resolved bus. Merged (PR 5).
  *Check:* the Goal 1 toggle, mode, `AllOff`, and loopback tests pass in
  their new form; new tests for scaling round trips, clamping, validity,
  analog loopback, and an allocation check on `step`.
- [x] **2.4 Generated panel on the simulator.** Panel built from the
  description; `--config` and `--catalog` options.
  Merged (PR 5).
  *Check:* `egui_kittest` runs against the bench file and against a second,
  different file with no code change between them; manual check on a Mac.
- [x] **2.5 IgH backend from the catalogue.** Bus-versus-file check,
  configuration, registration, startup SDOs, multi-bit packing, per-slave
  state, `--scan`. Remove the static terminal definitions and
  `discover`.
  Merged 2026-11-17 (D25). On the bench, 2026-11-17: `--scan`
  lists the seven slaves as in `configs/bench.toml`; the ignored
  integration test in `vc-ethercat` passes (all slaves OP, EL2008→EL1008,
  relays→EL1008 5–8, EL4002→EL3062 at 5 V and 2.5 V); a file with an
  EL4002 at position 3 is refused with the table; the panel starts with
  all seven slaves in OP and the EL3314 element type written as 0 on
  channels 1 and 2 (channel 3, not set by the file, still 1). In the
  panel every slave showed OP, the analog loopback followed, and the
  thermocouple on channel 1 read 20–21 °C, about room temperature.
  *Check:* `vc-bench --backend igh` brings all six terminals to OP; a
  deliberately wrong file is rejected with a readable table.
- [x] **2.6 Analog checks on the bench.** Work through the functional
  acceptance criteria with a meter and the loopback.
  Done and merged 2026-11-17. EL4002 outputs checked with a DMM and the
  looped-back EL3062 channels agree; reported as good, readings not
  recorded. The relays with their 1 Hz toggle limit and the rescaled
  output (`configs/bench-sccm.toml`) also checked, the EL3314 channels
  (98 °C in near-boiling water on channel 1), and a slice swap and an
  extra slice on the rail, and `tc_type` from the file reaching the
  terminal in both directions (`configs/bench-tc-j.toml`), and the
  timing: one hour under `stress-ng` with all seven slaves exchanged, 0
  overruns, 27 µs maximum latency. Details and the gaps (DMM readings not
  written down, "edit the file to match" not tried) in
  `docs/target-setup.md`. Open issue found along the way: a rare segfault
  at panel startup, also there.
  *Check:* the functional criteria below.
- [x] **2.7 Faults with the new outputs.** Repeat the Goal 1 fault tests
  for the EL4002 and EL2624.
  Done 2026-11-17, merged in PR #10. The EL4002 watchdog behaviour is now a
  catalogue parameter, set to "0 V on watchdog" in every bench file.
  Closing the panel, `kill -9`, a cable pull, and a re-plug all left the
  EL4002 at 0 V and the relays open; the bus took 10–20 s to come back
  after the re-plug. The "hold last value" setting was also checked
  (`configs/bench-ao-hold.toml`): on `kill -9` and a cable pull the EL4002
  held its value, and closing the panel still gave 0 V. Details in
  `docs/target-setup.md`.
  *Check:* the fault criteria below.
- [ ] **2.8 (optional) `libfakeethercat`.** Evaluate it as a second level
  of simulation on Linux, as D4 suggests; write the result into
  `docs/decisions.md`.

Decisions to record in `docs/decisions.md` as the steps land: the
none outstanding. Already recorded: strict bus matching (D19), the
`vc-config` crate and its file formats (D20), the process image, snapshot
shape, and scaling in the cyclic task (D21), the generated panel and the
interim IgH adapter (D22).

## Acceptance criteria

Tolerances are proposals; settle them in 2.1 from the datasheet accuracy
figures.

Functional:

- Everything in Goal 1 still works, now driven by `configs/bench.toml`.
- Each EL2624 relay switches from the panel and EL1008 input 4 + *n*
  follows relay *n*. A toggle request above the relay limit is clamped and shown as
  such.
- An EL4002 output set to 0, 2.5, 5, 7.5, and 10 V reads within ±0.05 V on
  a meter, and the looped-back EL3062 channel shows the same within
  ±0.05 V.
- With the EL4002 channel rescaled in the file to another unit and range,
  the panel commands in that unit and the meter reads the corresponding
  voltage, with no rebuild.
- EL3314: the linked channel 2 reads within a few °C of a reference
  thermometer; the thermocouple on channel 1 reads close to it at rest and
  rises when the junction is warmed; the open channels 3 and 4 are shown
  as invalid with the reason.
- Changing `tc_type` in the file changes the CoE setting on the terminal
  (`ethercat upload` shows it).
- Swapping two slices on the rail without editing the file stops startup
  with a message that names both positions. Editing the file to match makes
  it run again, with no rebuild.
- A catalogue file for a terminal type not on this bench, plus a matching
  bus file, runs on the simulator with no code change.

Timing:

- The Goal 1 timing criteria still hold with the larger process image.

Faults:

- Closing the panel sets the EL4002 outputs to 0 V and opens all relays
  before the process exits.
- `kill -9` does the same within the terminal watchdog time.
- Cable pull: analog inputs are shown invalid within one second; on re-plug
  the bus returns to OP with relays open and analog outputs at 0 V.

Portability:

- The same panel and `configs/bench.toml` run on macOS against the
  simulator.

## Risks

| Risk | Mitigation |
|---|---|
| Scaling or CoE values above are wrong for this hardware revision | Identities and PDO layouts are already confirmed; the rest is confirmed in 2.1 before it is coded |
| The catalogue format grows into a second ESI | Only what the six terminals need; anything else needs a terminal that needs it |
| A variable-size snapshot allocates in the loop | Buffers sized at startup, filled in place; an allocation-counting test on `step` |
| Scaling or signal naming chosen here does not fit devices in Goal 3 | Keep scaling linear and names flat; device-level meaning stays out |
| EL4002 does not drop to 0 V on watchdog by default | Read the documentation in 2.1; if it holds the last value by default, set the watchdog behaviour through a catalogue parameter and test it in 2.7 |
| EL3314 updates much more slowly than the 10 ms cycle | Expected; the value simply repeats between conversions. Note the measured update rate in 2.6 |
| Relay wear from toggle mode | `max_toggle_hz` in the catalogue, enforced in the cyclic task |
| Goal 1 steps 1.7 and 1.8 still open | 2.1–2.4 are independent of them; do not start 2.5 until both are merged |
