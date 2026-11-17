# Goal 1 — Digital I/O bench panel

## Outcome

A small Rust application, `vc-bench`, running on Debian with a PREEMPT_RT
kernel, that:

1. Brings an EL2008 (8 digital outputs) and an EL1008 (8 digital inputs) to
   OP through the IgH EtherCAT Master.
2. Shows an egui window with an on/off button for each output and a live
   indicator for each input.
3. Lets each output be set to toggle at a defined frequency.

It also runs on a development machine with no hardware, against a simulated
backend.

## Not in this goal

Analog I/O, other terminal types, configuration files for bus layout,
devices, systems, behavior trees, a separate daemon, IPC, logging to disk,
distributed clocks.

## Bench hardware

| Item | Notes |
|---|---|
| EK1100 EtherCAT coupler | |
| EL1008 | 8-channel digital input, 24 V DC, 3 ms input filter |
| EL2008 | 8-channel digital output, 24 V DC, 0.5 A per channel |
| EL9011 end cap | |
| 24 V DC supply | Feeds the coupler (Us) and the power contacts (Up) |
| PC with a dedicated Ethernet port | Realtek RTL8168/8411 (`r8169`). The EtherCAT port carries nothing else |
| Loopback wiring (optional, recommended) | EL2008 output *n* → EL1008 input *n*, for self-test |

Outputs drive nothing but the terminal LEDs and the loopback inputs.

## EtherCAT configuration

Values from Beckhoff public documentation and the IgH examples, confirmed
against `ethercat slaves -v` and `ethercat cstruct` on the bench in step 1.1
(see `docs/target-setup.md`).

| Terminal | Vendor ID | Product code | Sync manager | PDOs | Entries (1 bit each) |
|---|---|---|---|---|---|
| EK1100 | 0x00000002 | 0x044c2c52 | — | — | — |
| EL1008 | 0x00000002 | 0x03f03052 | SM0, input | 0x1A00–0x1A07 | 0x6000:01, 0x6010:01, … 0x6070:01 |
| EL2008 | 0x00000002 | 0x07d83052 | SM0, output, watchdog on | 0x1600–0x1607 | 0x7000:01, 0x7010:01, … 0x7070:01 |

Bus positions are discovered at startup by product code. Goal 1 requires
exactly one EL1008 and one EL2008 on the bus and exits with a clear message
otherwise.

## Design for this goal

```
 UI thread (egui / eframe)                 cyclic thread (SCHED_FIFO, 10 ms)
 ─────────────────────────                 ────────────────────────────────
  buttons, frequency fields                 loop:
        │                                     wait until next period
        │  Command (SPSC queue, bounded)      backend.receive()
        └──────────────────────────────────>  drain commands
                                              read 8 inputs
        ┌──────────────────────────────────   compute 8 outputs from channel modes
        │  Snapshot (latest value, wait-free) write 8 outputs
  indicators, statistics                      backend.send()
                                              publish snapshot
```

### Types (in `vc-api`)

```rust
enum OutputMode {
    Manual { on: bool },
    Toggle { half_period_cycles: u32 },   // derived from requested Hz
}

enum Command {
    SetOutputMode { channel: u8, mode: OutputMode },
    AllOff,
}

struct Snapshot {
    cycle: u64,
    inputs: u8,            // bit n = input n
    outputs: u8,           // what was actually written this cycle
    modes: [OutputMode; 8],
    bus: BusState,         // link up, slaves responding, AL states, working counter ok
    timing: CycleStats,    // period min / max / mean, latency max, overruns
}
```

### Backend trait (in `vc-io`)

```rust
trait IoBackend {
    fn receive(&mut self);
    fn inputs(&self) -> u8;
    fn set_outputs(&mut self, bits: u8);
    fn send(&mut self);
    fn bus_state(&self) -> BusState;
}
```

Implementations: `SimBackend` (optional loopback, optional input pattern)
and `IghBackend` (behind the `igh` feature, Linux only). This trait is
deliberately narrow; Goal 2 replaces the two `u8`s with a general process
image.

### Toggle semantics

- Toggling is computed in the cyclic thread from the cycle counter. The UI
  only sends the mode.
- The user enters a frequency in Hz. It is converted to a whole number of
  cycles per half period: `half_period_cycles = round(cycle_rate / (2 × f))`,
  minimum 1. Duty cycle is 50 %.
- The UI shows the **actual** frequency after rounding next to the requested
  one. At the 10 ms cycle (100 Hz) the highest frequency is 50 Hz, and
  achievable frequencies are 50 / n Hz: 50, 25, 16.7, 12.5, 10, … Requests
  above 50 Hz are clamped and shown as such.
- Lower bound for the input field: 0.01 Hz.
- Each channel keeps its own phase, starting high when toggle mode is
  entered. Switching back to manual leaves the output off until commanded.
- The EL1008 filters inputs for about 3 ms, shorter than the 10 ms minimum
  half period, so loopback inputs follow every achievable frequency, delayed
  by up to one cycle in the display.

### Shutdown behaviour

- Closing the window, Ctrl-C, or SIGTERM: the cyclic thread writes all
  outputs off, runs a few more cycles so the frame goes out, then releases
  the master.
- Panic or kill -9: the master stops sending, and the EL2008 sync-manager
  watchdog switches outputs off. This is tested, not assumed.

### GUI

One window, three areas:

- **Outputs.** Eight rows: channel number, on/off button, mode selector
  (manual / toggle), frequency field, actual frequency, state lamp.
  An "All off" button above the rows.
- **Inputs.** Eight lamps with channel numbers.
- **Status bar.** Backend (sim / EtherCAT), bus state, cycle time, max
  latency, overrun count, cycle counter.

The UI repaints at display rate from the latest snapshot. It never blocks on
the cyclic thread.

## Steps

Each step ends with something that can be checked. Steps 1.3–1.5 need no
hardware and can proceed in parallel with 1.1–1.2.

- [x] **1.1 Target bring-up.** Debian 12 with the RT kernel, IgH master 1.6
  installed with the generic driver, bench wired. Fill in exact commands in
  `docs/target-setup.md`.
  *Check:* `ethercat slaves` lists the coupler and both terminals;
  `cyclictest` baseline recorded.
- [x] **1.2 FFI spike.** `vc-igh-sys` with bindgen over `ecrt.h`; a throwaway
  example that requests the master, configures both terminals, activates,
  and blinks output 1 at 1 Hz from a plain sleeping loop.
  *Check:* LED blinks; decision D3 confirmed or revised.
- [ ] **1.3 Workspace skeleton.** Cargo workspace, crates from
  `docs/architecture.md` marked Goal 1, `cargo xtask ci`, `license = "MIT"` in each crate, CI
  running the non-`igh` build.
  *Check:* `cargo xtask ci` passes on macOS and Linux.
- [ ] **1.4 Core loop on the simulator.** `vc-api` types, `IoBackend`,
  `SimBackend`, the cyclic loop with command draining, output computation,
  and snapshot publishing.
  *Check:* unit tests for toggle timing (exact cycle counts for several
  frequencies), mode changes, `AllOff`, and loopback.
- [ ] **1.5 Bench panel on the simulator.** `vc-bench` with the three GUI
  areas wired to the loop from 1.4.
  *Check:* on a Mac, with loopback on, clicking outputs lights inputs and
  toggling shows the right actual frequency.
- [x] **1.6 IgH backend.** `vc-ethercat` safe wrapper and `IghBackend`:
  discovery by product code, PDO configuration, domain registration, state
  and working-counter monitoring.
  *Check:* `vc-bench --backend igh` reaches OP and the panel drives the real
  terminals.
- [ ] **1.7 Real-time hardening.** `vc-rt`: `mlockall`, pre-faulted stack,
  `SCHED_FIFO`, CPU affinity to the isolated core, absolute-time sleeps,
  cycle statistics. Audit the loop against the real-time rules in
  `AGENTS.md`.
  Code written; in review. The cyclic thread runs `SCHED_FIFO` 80 on core
  3 with memory locked (`vc-bench --rt`). A 30 s run on the simulator measured a
  28 µs maximum latency once `/dev/cpu_dma_latency` could be held (494 µs
  before). On the real bus with the panel open, 3 h 22 min without load:
  82 µs maximum, 0 overruns. Met on 2026-11-17: one hour under
  `stress-ng` on the real bus with the panel open, 0 overruns, 26 µs
  maximum latency. See `docs/target-setup.md`.
  *Check:* the timing acceptance criteria below.
- [ ] **1.8 Fault and shutdown behaviour.** Clean shutdown path; cable-pull
  and re-plug handling (state shown in the panel, outputs resume only on
  command); watchdog test.
  Code written; in review (D24). After three cycles without complete
  process data the cyclic task switches every output off and refuses
  output commands until the bus is back; the panel shows the loss. Ctrl-C
  and SIGTERM run the shutdown cycles. Inputs from an incomplete exchange
  are shown as invalid (the note from 1.6). Bench checks passed on
  2026-11-17: closing the panel, Ctrl-C, `kill -9`, cable pull, and
  re-plug (see `docs/target-setup.md`).
  *Check:* the fault acceptance criteria below.

## Acceptance criteria

Functional:

- Each of the 8 outputs can be switched on and off from the panel, and the
  matching terminal LED follows.
- Each of the 8 inputs is shown, and follows a 24 V signal applied to it.
- Any output can be put in toggle mode at a chosen frequency; several
  outputs can toggle at different frequencies at once.
- A 1 Hz, 10 Hz, and 50 Hz toggle measured on a scope is within 1 % of the
  displayed actual frequency.

Timing (on the target, proposed — adjust after the 1.1 baseline; that
baseline measured a 107 µs maximum, see `docs/target-setup.md`, so the
100 µs figure below is not yet settled):

- 10 ms cycle held for 1 hour with the panel open and the machine under
  `stress-ng` load: zero overruns, maximum wake-up latency under 100 µs
  (1 % of the period).

Faults:

- Closing the panel turns all outputs off before the process exits.
- `kill -9` on the process turns all outputs off within the terminal
  watchdog time.
- Pulling the EtherCAT cable is reported in the status bar within one
  second; on re-plug the bus returns to OP with all outputs off.

Portability:

- The same panel runs on macOS against the simulator with no code changes.

## Risks

| Risk | Mitigation |
|---|---|
| FFI or version mismatch between `libethercat` and the kernel modules | Build both from the same checkout; step 1.2 is first for this reason |
| IgH 1.6 modules do not build against the Debian 12 RT kernel | Found in step 1.1; upgrade to Debian 13 (D11) |
| Jitter worse than the target on the Realtek port | Measure in 1.7; unlikely at 10 ms, otherwise try the native `r8169` driver (D10) |
| egui work disturbing the cyclic thread | Isolated core, wait-free boundary, statistics always visible |
| Scope creep into device or config abstractions | `AGENTS.md` scope rule; Goal 2 owns generalisation |
