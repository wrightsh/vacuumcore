# Decisions and open questions

Decisions are numbered and dated. Change one by adding a new entry that
supersedes it, not by editing history.

## Decided

**D1 (2026-11-15) — Workspace layout follows SolidCraft's shape.**
Cargo workspace with `apps/`, `crates/`, `xtask/`, `docs/`; a short
user-facing `ROADMAP.md` (works today / in progress / next); `AGENTS.md` with
`CLAUDE.md` pointing at it; one CI entry point, `cargo xtask ci`.

**D2 (2026-11-15) — Goal 1 runs as one process with two sides.**
The egui panel and the cyclic task share a process in Goal 1 but communicate
only through the command queue and snapshot that later become the service
API. Alternative considered: daemon plus GUI client from day one. Rejected
for Goal 1 because it adds IPC design before the bus works at all.

**D3 (2026-11-15) — Link to `libethercat` through our own thin FFI crate.**
Target IgH master 1.6 (`stable-1.6`, the upstream default branch). Generate
bindings from `ecrt.h` with bindgen and link dynamically. Alternative: the
existing `ethercat` crate (ethercat-rs). Its last release is 0.3.1 from
October 2023, its README points at the `stable-1.5` branch, and the kernel
modules must match the revision it was bound against. The C library is the
interface upstream supports. Step 1.2 of Goal 1 is a spike that confirms
this; if the existing crate works cleanly on 1.6, revisit.

**D4 (2026-11-15) — A simulated I/O backend exists from the first goal.**
Development happens on macOS; the target is Debian. Everything above the
backend trait must run without hardware. IgH 1.6 also ships
`libfakeethercat` for dry runs, which is worth evaluating in Goal 2 as a
second level of simulation on Linux.

**D5 (2026-11-15) — Generic Ethernet driver first.**
Use the IgH `generic` device module in Goal 1. It works with any NIC and is
slower than the native drivers. Move to a native driver only if measured
jitter requires it.

**D6 (2026-11-15) — Licence intent: MIT OR Apache-2.0.** *Superseded by D12.*
The IgH kernel modules are GPLv2 and the userspace library is LGPL v2.1;
VacuumCore links the library dynamically. This is intent, not legal advice —
confirm before the first public release.

**D7 (2026-11-15) — Cycle time 1 ms for Goal 1.** *Superseded by D8.*
Fast enough to make toggling interesting and to expose RT problems early.
The cycle time is a config value, not a constant.

**D8 (2026-11-15) — Cycle rate 100 Hz (10 ms). Supersedes D7.**
No motion control is planned, so speed is not the priority; consistent
timing is. The cycle time stays a config value. Consequence for Goal 1: the
fastest toggle is 50 Hz.

**D9 (2026-11-15) — Bench coupler is an EK1100.** Closes Q1.

**D10 (2026-11-15) — Target NIC is a Realtek RTL8168/8411 (kernel driver
`r8169`), used through the IgH generic driver.** Closes Q2 and confirms D5.
At a 10 ms cycle the generic driver's extra latency is small against the
period. IgH also carries a native `r8169` driver for some kernel versions;
consider it only if measurements in step 1.7 call for it.

**D11 (2026-11-15) — Stay on Debian 12 for now.** Closes Q3. *Superseded
by D26.* Debian 12 packages a PREEMPT_RT kernel (`linux-image-rt-amd64`,
6.1 series), which is enough for this goal. Step 1.1 confirms the IgH 1.6 modules build against
it; upgrade to Debian 13 only if that fails or the jitter baseline is poor.

**D12 (2026-11-15) — Licence is MIT. Supersedes D6.**
One licence, in `LICENSE` at the repository root; crates declare
`license = "MIT"`. The note in D6 about linking the LGPL IgH userspace
library dynamically still applies.

**D13 (2026-11-15) — Wait-free channels from `rtrb` and `triple_buffer`.**
Commands use `rtrb` (bounded SPSC ring buffer, MIT/Apache-2.0); snapshots
use `triple_buffer` (latest value, MPL-2.0). Both are wait-free on both
sides and allocate only when the link is created. Writing our own would
need `unsafe` outside the two places AGENTS.md allows it. MPL-2.0 is
file-level copyleft and fine as an unmodified dependency of an MIT project;
check again with the licence review noted in D6/D12.

**D14 (2026-11-15) — The per-cycle I/O logic lives in `vc-rt`.**
`vc_rt::CyclicTask` holds the channel modes and computes outputs from the
cycle counter; it is pure and tested cycle by cycle. `vc_rt::spawn` runs it
with portable `std` sleeps until step 1.7 replaces them with RT setup and
absolute `clock_nanosleep`. When device trees arrive (Goal 4) the channel
logic moves out of `vc-rt` and `CyclicTask` ticks the trees instead.

**D15 (2026-11-15) — Bench panel details.**
`eframe` with the `glow` renderer only (no `wgpu`), to keep the build small.
Channels are numbered 1–8 on screen to match the terminal labels and 0–7
in commands. Panel behaviour is tested headless with `egui_kittest` against
a real runner on the simulator, so step 1.5's check is mostly automated;
the manual check on a Mac remains.

**D16 (2026-11-15) — D3 confirmed by the step 1.2 spike.**
`vc-igh-sys` generates bindings from the installed `ecrt.h` at build time
and links `libethercat` dynamically; the `blink` example brought the bench
to OP and toggled an output on IgH 1.6.13. Details that came out of it:
the bindings sit behind an `igh` feature of `vc-igh-sys` (enabled by
`vc-ethercat/igh`) so the workspace builds with no IgH master present;
building with the feature needs libclang; `EC_END` is defined by hand
because bindgen mistypes `~0U`; the crate exports `VERSION_MAGIC` so
callers can compare header and library with `ecrt_version_magic()`.

**D17 (2026-11-15) — IgH is pinned to tag 1.6.13 and built from source.**
The bench machine came with IgH 1.5.2 from the LinuxCNC package
repository plus a second copy under `/usr/local`. Both were removed.
Library, tool, and modules now come from one checkout, installed by
`docs/target-setup.sh`. Configured with `--disable-eoe`; EtherCAT access is
through group `vacuumcore`, not a world-writable device node.

**D18 (2026-11-15) — IgH backend shape (Goal 1 step 1.6).**
- `unsafe` is allowed in one module of `vc-ethercat`, `master`, which
  wraps `vc-igh-sys` in safe types (`Master`, `ActiveMaster`). The crate
  is otherwise `deny(unsafe_code)`. AGENTS.md updated to say so.
- Domains and slave configurations are handles by index into the owning
  master, so a handle cannot reach another master's objects.
- Terminal layouts are `static` data in `vc_ethercat::terminal`; discovery
  and the mapping to `BusState` are pure functions, tested without
  hardware. Goal 2 replaces the statics with a catalogue.
- Each of the 16 channel entries is registered and read or written by its
  own byte and bit offset, not as a whole byte, so nothing assumes how the
  master packs the domain.
- The EK1100 is not configured: it carries no process data and the bench
  showed it reaching OP without a configuration. Unknown slaves are left
  unconfigured and reported as a warning at startup, not rejected; they
  keep the bus out of OP in the status bar.
- Master and domain state are read every cycle (`ecrt_master_state`,
  `ecrt_domain_state`). Both are `rt_safe` in the IgH API. Errors from the
  cyclic calls are not returned; they show up in `BusState`.
- Hardware tests are `#[ignore]`d integration tests in `vc-ethercat`, run
  on the bench with `--ignored`.

**D19 (2026-11-16) — From Goal 2 the bus must match the configuration
file. Supersedes the unknown-slave part of D18.**
At startup the scanned slaves are compared with the bus file position by
position (vendor ID and product code). Any missing, extra, or wrong-type
slave stops startup with a table of the differences. Discovery by product
code cannot tell two terminals of the same type apart, and a bus that
differs from its description should not run. Takes effect in Goal 2 step
2.5; until then the Goal 1 behaviour in D18 stands. In effect from step
2.5 (D25).

**D20 (2026-11-16) — Catalogue and bus configuration live in `vc-config`,
as TOML (Goal 2 step 2.2).**
- A separate crate because both the simulator (`vc-io`) and the IgH
  backend (`vc-ethercat`) are built from the same resolved bus, and
  `vc-ethercat` already depends on `vc-io`.
- TOML through `serde` and `toml` (both MIT OR Apache-2.0), used only at
  startup. Unknown keys are errors, so a typo cannot be silently ignored.
- One file per terminal type under `catalog/beckhoff/`, compiled into the
  binary; more can be added from a directory at startup. PDOs are nested
  under their sync manager and gaps are written out, so the file reads
  like the output of `ethercat pdos`.
- A signal's kind follows from its type: one bit is digital, anything
  wider is analog. Direction follows from the sync manager.
- A bus file must list every position from 0 with no gaps (D19). Signals
  are named `<slave name>.<signal name>`; slave names contain no `.`.
- CoE settings are named parameters defined in the catalogue. A bus file
  cannot write an arbitrary SDO.
- The built-in bench description is `configs/bench.toml`.

**D21 (2026-11-16) — Process image, snapshot shape, and where scaling
runs (Goal 2 step 2.3).**
- The process image is one raw `i32` per signal of the resolved bus.
  `IoBackend` reads inputs into it and takes outputs from it; backends do
  the packing. Both backends and the cyclic task are built from the
  `ResolvedBus`, so there is no separate layout type.
- Scaling runs in the cyclic task, in `f32`. Clients command analog
  outputs in engineering units and the snapshot carries both raw and
  engineering values.
- A snapshot has one element per signal in each of its slices, sized when
  the link is made. The cyclic task fills its triple-buffer slot in place.
  Clients get an `IoDescription` once and address signals by index.
- Toggle limits (`max_toggle_hz`) are enforced in the cyclic task, not
  trusted to the client.
- The simulator converts an analog link through the two terminals'
  catalogue scalings, not the bus file's overrides: an output rescaled to
  another unit still puts the same voltage on the wire.
- The Goal 1 types stay in `goal1` modules until the panel (2.4) and the
  IgH backend (2.5) have moved, so every step leaves the workspace
  building and the bench panel working.
- The no-allocation test uses `assert_no_alloc` (BSD-1-Clause) as a
  dev-dependency of `vc-rt`. Writing a counting allocator ourselves would
  need `unsafe` outside the places AGENTS.md allows.

**D22 (2026-11-16) — Generated panel (Goal 2 step 2.4). Extends D15.**
- The panel is built from the `IoDescription` alone: one group per slave,
  and a row type chosen by a signal's direction and kind. A new terminal
  type needs a catalogue file and nothing in `vc-bench`.
- The description names, for each input, the status bits that invalidate
  it, so the panel can say why a value is greyed.
- An analog setpoint field follows the value the cyclic task reports until
  the operator moves it, and again after "All off".
- Lamps are labelled `<signal name> on|off` for accessibility and tests.
- Until step 2.5, `--backend igh` wraps the Goal 1 IgH backend in an
  adapter (`vc-bench/src/goal1_igh.rs`) that serves the EL2008 and EL1008
  and sets the fault bits of every input it does not read. This keeps the
  hardware panel available for Goal 1 steps 1.7 and 1.8. The adapter, the
  `goal1` modules of `vc-api` and `vc-io`, and the static terminal
  definitions all go in step 2.5.

**D23 (2026-11-16) — Real-time setup (Goal 1 step 1.7).**
- `vc_rt::rt` is the RT setup module AGENTS.md allows `unsafe` in. It
  calls `mlockall`, `sched_setaffinity`, `sched_setscheduler`,
  `clock_gettime`, and `clock_nanosleep` through the `libc` crate (MIT OR
  Apache-2.0), on Linux only. Elsewhere the clock falls back to `std` and
  asking for a real-time setting is an error.
- Real-time settings are opt-in (`RtConfig`, `vc-bench --rt`), so tests
  and development machines run as ordinary threads. On the target:
  `SCHED_FIFO` priority 80 (above the kernel's threaded interrupt
  handlers at 50), pinned to isolated core 3, all memory locked, stack
  pre-faulted.
- If memory locking, the scheduling class, or the affinity cannot be set,
  the cyclic thread does not start. Not being able to hold
  `/dev/cpu_dma_latency` at 0 is a warning, because it needs a udev rule
  that older installations lack.
- The loop sleeps to absolute deadlines on `CLOCK_MONOTONIC`
  (`clock_nanosleep` with `TIMER_ABSTIME`); a late wake-up does not move
  the grid.
- Audit of the cyclic path against the real-time rules: no allocation
  (the `assert_no_alloc` test covers the task and the link; the runner
  loop and the IgH backend's cyclic methods were read and use only fixed
  storage); no locks (one atomic load per cycle; the start-up channel is
  used once before the loop); no file, socket, or logging calls; commands
  in and snapshots out through the wait-free link only. One thing outside
  the rules by nature: a panic in the loop unwinds, and unwinding may
  allocate; the task's drop still writes safe outputs.
- `crates/vc-rt/examples/soak.rs` measures timing without a panel or bus.

**D24 (2026-11-17) — Fault and shutdown behaviour (Goal 1 step 1.8).**
- Bus loss is decided in the cyclic task, not the backend: after
  `BUS_LOSS_CYCLES` (3) consecutive cycles without a complete working
  counter, every output goes to its safe value, once, and
  `Snapshot::bus_losses` counts it. 30 ms at 10 ms is inside the 100 ms
  sync-manager watchdog, and one lost frame does not switch anything off.
- Outputs resume only on command: commands that set an output are
  refused (and counted as rejected) while the working counter is
  incomplete, so nothing queued during an outage drives the bus when it
  returns. `AllOff` is always accepted. A bus still starting up is not
  counted as lost.
- Inputs from an incomplete exchange are shown as invalid ("no process
  data"), not as stale values; this settles the note from step 1.6.
- SIGINT, SIGTERM, SIGHUP, and SIGQUIT run the shutdown cycles and exit
  (`signal-hook`, MIT OR Apache-2.0, in `vc-bench` only;
  `vc_rt::Stopper`). SIGKILL and a hung process are left to the terminal
  watchdog.

**D25 (2026-11-17) — IgH backend from the bus file (Goal 2 step 2.5).
Supersedes the static layouts and discovery in D18, and the interim
adapter in D22.**
- `IghBackend::open(index, bus, catalogue)` checks the bus against the
  file (D19), configures every slave from its catalogue entry (couplers
  too, so the master takes them to OP), queues its startup SDOs with
  `ecrt_slave_config_sdo8/16/32`, registers every signal in one domain,
  and activates. It implements the process-image `IoBackend` directly.
- A mismatch stops startup with one table of every position: what the
  file says, what is on the bus (by catalogue name where known), and
  `ok`, `wrong type`, `missing`, or `not in the file`.
- Signals are read and written by `vc_ethercat::pdo`, little-endian. A
  value wider than one bit must start on a byte boundary and fit in the
  domain; anything else is a startup error. Output values are clamped to
  their type when written.
- Every output is written with its safe value into the domain before the
  first frame.
- Per-slave state comes from `ecrt_slave_config_state`, one slave per
  cycle, and reaches the panel as `Snapshot::slaves`.
- `vc-bench --scan` prints a bus file for the slaves found. Terminals not
  in the catalogue are left as comments.
- Removed: `vc_ethercat::terminal`, `discover`, the `goal1` modules of
  `vc-api` and `vc-io`, and `vc-bench/src/goal1_igh.rs`.

**D26 (2026-11-19) — The bench target runs Debian 13. Supersedes D11.**
The target moved to a new machine with Debian 13 (trixie) and its packaged
PREEMPT_RT kernel (`linux-image-rt-amd64`, 6.12 series). IgH stays pinned
at 1.6.13 (D17) and is built the same way. One packaging difference:
systemd's pkg-config file is in `systemd-dev` on Debian 13, and without it
IgH's configure skips `ethercat.service`. The setup script installs
`systemd-dev` and passes `--with-systemdsystemunitdir=yes` so the gap shows
up at configure time. Secure Boot is off on the target: the IgH modules
are built locally and unsigned, and signing them would have to be redone
after every IgH build and kernel update. The cyclic task runs on core 2,
with its hyper-thread sibling 8 also isolated (`isolcpus=2,8`). The
cyclictest baseline has been repeated on the new machine; the other timing
measurements in `docs/target-setup.md` are from the Debian 12 machine and
are repeated before they are relied on.

**D27 (2026-11-23) — Tool → System → Device; systems run behavior trees,
devices run state machines.** Supersedes the "device behavior tree" wording
in `docs/architecture.md` and in D14.
A device has a small, fixed set of states and commands (a valve: Open,
Closed, Opening, Closing, Fault), which a state machine states directly and
which can be tested exhaustively. Sequencing, where behavior trees earn
their keep, happens one level up, in systems. Device state machines live in
`vc-device`, which depends on no I/O crate, so they are tested with no bus.
The channel logic D14 expected to move out of `vc-rt` stays for signals no
device owns; `CyclicTask` steps devices as well.

**D28 (2026-11-23) — Goal order from Goal 3, and the operator application
is in this repository, in Rust and egui.** Closes Q5; narrows Q4.
Goal 3 is device state machines and their connection to I/O. Goal 4 is the
operator application (`apps/vc-operator`; the name is provisional) with
Run, Manual, Recipe, and Alarms tabs. Goal 5 is systems and behavior
trees, Goal 6 whole-tool configuration, alarms, and recipes, Goal 7 the
split into service and client. The split moves from Goal 3 to Goal 7
because devices and a usable operator screen are worth more now than IPC,
and D2's boundary (clients use only `vc-api`) keeps the split cheap later.
Until then the operator application hosts the cyclic task in-process, so
closing it stops control; the rule in `docs/architecture.md` that a client
crash never affects control holds from Goal 7.

**D29 (2026-11-23) — Devices and trees measure time in EtherCAT bus time.**
`IoBackend::bus_time()` returns nanoseconds since the cyclic task started,
advanced by one cycle period per bus cycle. State machines are handed this
value and never read a clock, which makes them deterministic under test.
Timeouts and reported transition times therefore have a resolution of one
cycle (10 ms on the bench). Alternative considered: the distributed-clock
reference time. Not used yet because DC is not enabled (Q6); if it is, the
IgH backend returns the reference clock's time from the same method.

**D30 (2026-11-23) — The operator application is themed through semantic
design tokens.**
Code in `vc-operator` names tokens, never colours or sizes. Tokens are in
three layers: colour ramps (an accent ramp of ten steps), semantic colours
(panel, text, border, control, accent, selection, error, warning, success,
viewport), and metrics (spacing, radius, sizes). A theme is a JSON file. It
names a base theme and gives only the tokens it changes; the rest are
inherited. Light and dark are built in, complete, and in the same format.
Users pick a theme by name, switch at runtime with no restart, and import
and export theme files. The code is a separate crate, `vc-theme`. Themes
are JSON, not TOML like the bus and device files, because they are
exchanged between users and tools rather than written by hand next to a
tool's configuration; and an unknown key in a theme is a warning, not an
error, because a theme never affects control. Details in
`docs/goals/goal-04-operator-application.md`.

**D31 (2026-11-23) — `vc-device` shape (Goal 3 steps 3.2 and 3.3).**
- The crate has no dependencies, `forbid(unsafe_code)`, and no allocation
  after construction. `BusTime` and `BusDuration` are nanosecond newtypes.
- `TwoPositionInputs` carries `bus_lost` as well as `valid`. The plan
  needs the difference: bus loss forces the output off whatever `on_fault`
  says, while a single flagged input follows `on_fault`.
- A missing position input is `rest_travel` / `actuated_travel` in
  `TwoPositionConfig` (`open_travel` / `close_travel` on the valve). That
  direction completes after the travel time, ignores its input, and cannot
  time out.
- Boundary rules, so tests and the cyclic task agree: a timeout fires when
  `elapsed >= timeout`; arrival on that same step wins; an input anomaly
  faults when it has lasted *more than* `input_filter`; `Reset` into a
  position already reached, and a reversed move, record no transition time.
- A `Reset` whose cause is still present faults again in the same step,
  applying `on_fault` (or bus loss) afresh, so output may change on a step
  that stays in `Fault`. (Since D172 only a lost bus changes it, to off.)

**D32 (2026-11-23) — Device file resolution (Goal 3 step 3.4).**
`vc_config::resolve_devices(file, text, &ResolvedBus)` returns
`ResolvedDevices`; `vc-config` depends on `vc-device` for the configuration
types, so a resolved device carries a ready `ValveConfig` or
`TwoPositionConfig` plus signal indices into the bus. Device files are named
`*-devices.toml` in `configs/`. `on_fault` is required, not defaulted, so a
file always states what the output does in a fault. A timeout given
alongside a travel time (or the reverse) is an error rather than ignored.
Travel times follow the two-cycle minimum too.
Device names are unique within a system, not across the tool: a device has
an optional `system` key and its full name is `<system>.<name>`, so
identical chambers can each have a `foreline` valve. Neither name contains
`.`. Systems are only a label until Goal 4 declares them with `[[system]]`
entries, which is where system names get checked for uniqueness.

**D33 (2026-11-23) — Devices in the cyclic task (Goal 3 step 3.5).**
- Cycle order: receive, read `bus_time`, apply commands, read inputs, step
  devices, compute unowned outputs, write, send, fill the snapshot.
  `IoBackend::bus_time()` is a required method returning `BusTime`:
  exchanges so far minus one, times the cycle period, so the first cycle
  is 0. Both backends count `receive` calls.
- A signal a device owns is written only by the device; a raw
  `SetDigital` for it is rejected and counted. `SignalDescription::owner`
  tells clients.
- While process data is missing for fewer than `BUS_LOSS_CYCLES` cycles,
  and while the bus is still starting up, devices are not stepped and
  their outputs stay as they were. Once the bus is declared lost every
  device is stepped with invalid inputs and the bus-lost flag, so it
  faults `IoInvalid` with its output off. When process data returns the
  devices stay in `Fault` until `Reset`.
- A device holds one pending command per cycle; a second one in the same
  cycle is rejected and counted. `AllOff` is separate: it switches every
  device output off at once, tells each machine to come to its
  de-energised position, and clears the output of a device in `Fault`
  (which stays in `Fault`). It does not count as a rejected command.
- The simulator's actuator is `[[sim.actuator]]` in the bus file
  (`output`, `actuated_input`, `rest_input`, `travel_ms`), moving one cycle
  of travel per cycle. It drives the same inputs a `[[sim.link]]` would, so
  the two cannot share an input. `configs/bench.toml` therefore has the
  actuator for the bench valve and not the earlier `do.ch2`/`do.ch3`
  links; on the real bench the switches are played by hand through those
  outputs.
- `CyclicTask::with_devices` and `spawn_with_devices` add devices;
  `CyclicTask::new` and `spawn` are the no-device forms.

**D34 (2026-11-23) — Goal 4 plan settled (step 4.1).**
`vc-operator` stays the application's name. It gets a fifth tab,
Maintenance, which reuses the bench panel (moved into a shared crate in step
4.3) so unowned signals can be driven from it. Built-in themes show an open
device in the success colour, closed in a sunken neutral, fault in the error
colour, with a different shape for each. System pop-out windows stay in
scope until 4.11. Systems are declared with `[[system]]` entries while
membership stays on each device's `system` key. The RF generator's
interface is taken from the Advanced Energy RFG 1251 user manual, with the
1250 on the same 25-pin interface per Advanced Energy's retrofit data sheet;
its state machine is written against signal roles, so differences are
device-file changes.

**D35 (2026-11-23) — `vc-theme` (Goal 4 step 4.2).**
- Dependencies: `egui` (default features off, the version `eframe` uses),
  `serde_json` for theme files, and `thiserror`. Theme files are read as a
  generic JSON tree, so unknown keys can be warnings; no `serde` derive.
- The token set is one struct, `Theme`, plus two macro-generated lists
  (`COLOR_TOKENS`, `METRIC_TOKENS`) that give each token its dotted path
  and its field, so the file format and the struct cannot disagree. Tests
  check that both built-in files carry every token and nothing else.
- The accent and neutral ramps come from a seed in OKLCH: ten steps with
  lightness 0.97 down to 0.22 and chroma reduced to 35 % at both ends, the
  hue kept, out-of-gamut chroma reduced to fit. Step 500 is therefore not
  the seed itself.
- A theme named like a built-in (an exported template) may be a base's
  child but never shadows the built-in when something names it as a base.
- Contrast rule: `text.primary` and `text.secondary` on every `panel`
  token, `text.on_accent` on the accent colours, `control.text` on the
  control backgrounds, each 4.5:1. Built-in themes pass; a user theme that
  does not loads with warnings. `text.disabled` is exempt.
- `apply` sets both of egui's light and dark style slots, so the result
  does not follow the system theme.

**D36 (2026-11-23) — Shared crates for the two applications (Goal 4
step 4.3).**
- `vc-host` holds what both applications do at startup: the common
  arguments (each application adds its own through a list of extra
  options), loading the catalogue, bus file and device file, opening the
  backend, the runner configuration, and the signal handling that switches
  outputs off. It carries the `igh` feature; `vc-bench/igh` and
  `vc-operator/igh` forward it.
- `vc-panel` holds the bench panel: the Devices section, the group per
  slave, and the status bar, as a `Panel` that owns no client. The caller
  refreshes it from a `ClientEnd`, draws it, and flushes its commands.
  `vc-bench` draws it as its whole window and `vc-operator` as the
  Maintenance tab; each application hosts the cyclic task and the
  `eframe` plumbing itself.
- The operator application keeps its settings (the theme choice) in
  `operator.json` in the per-user configuration directory, and never fails
  to start because of them. Start-up order for the theme: `--theme`, then
  the saved choice, then dark.
- The literal check in `cargo xtask ci` is line-based and approximate: it
  rejects `Color32::` and `Rgba`, and numeric arguments to a few size and
  spacing calls, in `apps/vc-operator/src` outside test code. Window sizes
  are not checked.

**D37 (2026-11-23) — User themes (Goal 4 step 4.4).**
- `vc_theme::Library` holds the built-in themes plus one JSON file each
  from `themes/` in the per-user configuration directory, read at startup
  and on "Reload themes".
- A theme's id is its lower-case name. A user theme with a built-in's name
  replaces it in the picker only if it resolves, so a broken file can never
  take away the fallback. When something names `light` or `dark` as a base
  it always means the built-in. Of two files with one name, the first by
  file name wins and the other is listed as unavailable.
- A chain of bases must now end at a built-in, as the plan says, even if a
  file with no base gives every token.
- Import never overwrites: a theme whose name is taken is refused, and file
  names are derived from the theme name so they stay inside the directory.
- If the active theme's file stops loading on reload, the theme stays on
  screen and the reason is shown.
- File dialogs use `rfd` (MIT) with its default XDG portal backend, which
  adds no GTK build dependency, and `pollster` to wait for them. They run on
  their own thread so the screen keeps updating while one is open.

**D38 (2026-11-23) — Systems, layout, and the demo tool (Goal 4 step 4.5).**
- `[[system]]` declares a name and a title. A device joins through its
  `system` key (D32, D34). Once any system is declared, every device must
  name a declared one. A file with none still loads: devices are grouped by
  their label, and those with no label form an implicit group with an empty
  name, titled "Tool".
- The layout is `vc_config::resolve_layout`, read by the GUI only. Unknown
  keys, bad cells, and bad shapes stop startup like the other files. A
  stale entry for a device no longer in that system is a warning, so
  moving a device needs only the device file; the device then appears
  along the bottom of its new system until it is given a place.
- A system with no layout entry, or a tool with no layout file, is a plain
  grid of icons.
- `configs/demo-tool/` is compiled into the binary. `vc-operator` uses it on
  the simulator when neither `--config` nor `--devices` is given. On the
  real bus the default stays the bench and its valve, so the demo can never
  be started against hardware by default.

**D39 (2026-11-23) — Manual tab, tray, and Alarms (Goal 4 step 4.6).**
- Which commands a state accepts is one rule per state machine
  (`TwoPositionState::refusal`, `ValveState::refusal`), which `step` itself
  uses. `DeviceStatus::refusal` exposes it, and the tray and the bench panel
  disable buttons from it, with its text as the reason.
- Icons are painted from theme tokens. A valve is a bowtie: open has the active
  fill, closed the inactive fill, moving has one half filled, and fault has
  a cross. Open and closed therefore differ by fill alone, at the operator's
  request (a bar across the closed valve was tried and removed). A valve
  missing a switch carries a small ring. A selected icon has a solid frame;
  one under the pointer has a dotted frame.
- The selection is kept per system. The tray shows Reset only in fault;
  commands refused in the current state are shown disabled. Its timing
  lines are always present, so nothing moves when a timer starts or ends.
  (Its timing bar was removed in step 4.8, D45.)
- "Time in fault" is counted in cycles from the first snapshot the screen
  saw the fault in, so it can be late by up to one frame. The state machines
  do not report when a fault began.

**D40 (2026-11-23) — Pressure gauge (Goal 4 step 4.7).**
- `Gauge` has no commands, no output, and no latched fault. `Invalid`,
  `UnderRange`, and `OverRange` are readings: it follows its input and
  recovers by itself, so it needs no Reset (but see the revision below).
- Out of range, the status holds the limit, shown as `< 1.00e-4 mbar` or
  `> 1.00e2 mbar`. Invalid has no pressure at all, so a stale value cannot be
  read as current.
- Revised 2026-11-24 at the operator's request: an invalid gauge is listed
  in Alarms (`DeviceStatus::is_alarm`) for as long as it is invalid, with
  the cause "No valid reading" and no Reset, and the Alarms count includes
  it. It is still not a fault: `is_fault` stays false, nothing latches, and
  out of range is not an alarm. A gauge reads invalid until its first
  valid input, so it is in Alarms until the bus is up.
- The device file takes `input`, `min`, `max`, and `conversion` (`linear`,
  the default, or `log` with `volts_per_decade`, `offset_v`, and a required
  `unit`). A log conversion needs an input scaled in V.
- A device may now have no output, and `DeviceStatus` is no longer `Eq`.
  `DeviceDescription` carries the unit, because a status must stay `Copy`.
- The simulator's `[[sim.input]]` gives an input with no model a fixed raw
  value, which `--sim-force` can override.

**D41 (2026-11-24) — Device readings on the canvas (Goal 4 step 4.7).**
- A gauge's dial is drawn at its own token, `size.gauge_icon`, smaller than
  `size.device_icon`, so the reading is what the eye finds first.
- A reading uses its own token, `font.device_value`, larger than the name
  under the icon (`font.small`).
- The layout file says where each device's reading goes: `value = "right"`
  (the default), `"left"`, `"above"`, or `"below"` (under the name). It is
  per device because the right side depends on the drawing around it. A
  device with no reading ignores it.

**D42 (2026-11-24) — Torr is the default pressure unit (Goal 4 step 4.7).**
- A gauge's `unit` in the device file must be a known pressure unit
  (`Torr`, `mTorr`, `mbar`, `Pa`, any case) and defaults to Torr. It is the
  unit the gauge's own curve and range are written in, so a gauge sold with
  an mbar curve keeps `unit = "mbar"` and the numbers from its manual. A
  linear gauge with no `unit` takes its bus scale's unit if that is a
  pressure unit.
- Conversion is for display only and happens in the GUI; the cyclic task
  and the snapshot carry the pressure in the gauge's own unit. 1 Torr is
  101325 / 760 Pa.
- How pressures are shown is one operator setting, saved in
  `operator.json` with the theme: "Torr and mTorr" (the default), or
  scientific notation in Torr, mbar, or Pa. Torr and mTorr shows three
  figures in Torr from 1 Torr up, three in mTorr from 1 to 999 mTorr, and
  scientific notation in Torr below 1 mTorr. The bounds are where three
  figures round over, so 0.9996 Torr reads `1.00 Torr`. The bench panel
  always uses the default.
- The gauge icon's reading mark is the vacuum symbol, a V with a bar across
  it, at the operator's request; it replaced a needle.
- The demo tool's gauge is in Torr; the bench gauge stays in mbar, its
  bench results having been taken in mbar.

**D43 (2026-11-24) — Mass flow controller (Goal 4 step 4.8).**
- Settled with the operator: tolerance is in % of full scale
  (`tolerance_pct`), as MFC accuracy is usually specified; a new non-zero
  setpoint while controlling settles again; Reset leaves the MFC idle at
  zero; `on_fault` defaults to `"zero"`.
- The reported settling time runs from the setpoint to the start of the
  stretch within tolerance that completed settling, so it does not include
  `settle_ms` itself. The band is inclusive.
- An invalid readback faults the MFC (`IoInvalid`) only while it is
  settling or controlling. An idle MFC with no readback shows no flow and
  stays idle, so a cable pull does not leave idle MFCs needing Reset. Bus
  loss zeroes the setpoint whatever `on_fault` says.
- Linear scaling stays in the bus file (D21): both signals are scaled in
  flow units there, and the device file refuses two ends in different
  units. A setpoint is clamped to 0..`full_scale`; not a finite number is
  rejected and counted.
- `DeviceCommand::SetFlow(f32)` makes the command `PartialEq` only.
  `DeviceKind::commands()` lists it with a placeholder value, and
  `accepts` compares variants. `DeviceDescription.range` gives the tray
  and the bench panel the bounds of their number field.
- A device's output in the cyclic task is now a raw value, so an MFC
  writes its setpoint through the output's scale.
- The simulator's MFC model is a first-order lag on an analog
  `[[sim.link]]` (`lag_ms`), rather than a new model kind; `--sim-force` on
  the readback holds or breaks it. The demo tool's gas box has an argon and
  an oxygen MFC on a new EL4002 and a second EL3062.
- An MFC fault is an alarm with Reset, like a valve's.
- At the operator's request, the tray and the bench panel have a Flow off
  button beside Set flow. It sends `SetFlow(0)`, so it needs no command of
  its own, and is disabled while the MFC is idle.

**D44 (2026-11-24) — Alarm times are times of day (Goal 4 step 4.8).**
- The Alarms tab shows when each alarm began, as `HH:MM:SS` local time,
  instead of a timer counting up, at the operator's request.
- The time is when the screen first saw the alarm, read from the
  computer's clock by the GUI. The cyclic task has only bus time, which
  starts at zero; stamping alarms in the task, and keeping them across a
  restart, belongs with alarm history in Goal 6.
- Local time comes from `chrono` (MIT or Apache-2.0) with only its `clock`
  feature, in `vc-operator` alone.

**D45 (2026-11-24) — Tray timing as text, and an MFC's canvas reading
(Goal 4 step 4.8).** At the operator's request:
- The tray has no timing bar, for valves and MFCs alike; the elapsed and
  timeout text is enough. `DeviceText.progress` went with it.
- What an MFC's icon shows on the canvas is a setting, saved in
  `operator.json`: flow and setpoint (the default, `98.4 / 100.0 sccm`) or
  flow only (`98.4 sccm`). It is one setting for every MFC, like the
  pressure display, rather than a layout key, because it is the operator's
  preference and not part of the drawing. The tray always shows both.

**D46 (2026-11-24) — Turbo pump (Goal 4 step 4.9).**
- Settled with the operator:
  - The accelerating input is optional. It is shown, and both inputs on is
    `InputConflict`, but only at speed ends `Accelerating`, so a controller
    that never raises accelerating works.
  - Stop while accelerating waits the whole `rundown_ms`: there is no
    stopped input, and the speed is unknown.
  - Start during a rundown accelerates again with a fresh timeout.
  - Reset switches the output off and goes to `Decelerating` for the
    rundown, even after a fault with `on_fault = "hold"`, because the pump
    may still be spinning.
- `on_fault` defaults to `"off"`, as an MFC's defaults to zero.
- Invalid inputs fault the pump (`IoInvalid`) only while it is
  accelerating or at speed. A rundown is timed, so it ends on time whatever
  the inputs say. `InputConflict` applies in every state but `Fault`, so
  both contacts stuck on are seen on a stopped pump too.
- Start while running and Stop while stopped or stopping are accepted and
  change nothing, as for a valve.
- Reset starts the conflict filter again. Found on the bench: Reset sent
  in the same cycle as the relays playing both contacts were switched off
  faulted the pump again at once, because the contacts take a few cycles
  to open and the conflict was still timed from before the fault. A
  conflict that is still there faults again after a whole filter.
- The device type is `turbo_pump`. `DeviceCommand` gains `Start` and
  `Stop`.
- The icon's lines follow `device_icons/turbo_pump.svg` in the
  OpenToolController `OTC_Icons` repository, at the operator's request. The
  operator wrote that icon set, so following it is within the clean-room
  rule. Its proportions are reused, drawn from theme tokens; colours and
  the fault cross follow the other VacuumCore icons. It replaced a first
  draft, a circle with a triangle.
- The simulator's model is `[[sim.pump]]`: spin-up over `accel_ms` while
  the output is on, spin-down over `rundown_ms` while off. The demo
  chamber has a turbo pump on `do.ch5`, `di.ch7`, and `di.ch8`. On the
  bench the hardware test plays the two contacts through `relay.ch2` and
  `relay.ch3`.

**D47 (2026-11-25) — RF generator (Goal 4 step 4.10).**
- Settled with the operator:
  - Tolerance is `tolerance_pct` of the setpoint, never tighter than
    `min_tolerance_w`, so it works at 1250 W and at 20 W alike.
  - Forward power out of tolerance for `deviation_ms` while `On` is a
    `PowerDeviation` fault, which the plan did not have.
  - `SetPower` while off only stores the setpoint. Every fault and Reset
    set it back to 0 W, so RF never comes back at an old power without the
    operator setting it again. (At first `RfOn` was refused until a power
    was given; see D48.)
  - A new `SetPower` while on ramps again with a fresh timeout.
- Every fault switches RF off and zeroes the setpoint, and so do RF off,
  "All off", bus loss, shutdown, and dropping the task. There is no
  `on_fault`; the device file refuses one.
- A ramp completes on the first cycle forward power is within tolerance
  with RF status (if wired) asserted; it has no settle time. RF status lost,
  AC not on, and overtemperature ride out `input_filter_ms` (default 50).
  Reflected power has its own time, `reflected_ms`.
- `Overtemp` faults in any state, so it is seen before RF is asked for.
  `NotReady`, `RfLost`, `ReflectedHigh`, `PowerDeviation`, and `IoInvalid`
  apply only with RF on. `at_limit` is shown, not acted on.
- `active_low` is one list naming the inverted status inputs, rather than
  a key per input; naming one that is not wired is an error.
- The cyclic task's device record grew to two outputs (RF on and the
  analog setpoint) and six inputs, each with its own scale and inversion.
- The simulator's model is `[[sim.rf]]`. The demo chamber has an RF
  generator on three more simulated terminals (an EL4002, an EL3062, and an
  EL1008). On the bench, `configs/bench-rf.toml` scales the analog
  loopbacks in watts, and the relays play all four status contacts; the
  forward-power loopback shows each fault zeroing the setpoint on the wire.
- There is no RF generator icon in the operator's OTC_Icons set, so the
  icon is the AC source symbol.

**D48 (2026-11-25) — RF generator: 0 W and the regulation mode (Goal 4
step 4.10).** At the operator's request:
- 0 W is a real setpoint. The setpoint starts at 0 W, `RfOn` at 0 W is
  `On` at zero output, and the "set a power first" rule is gone. A value
  between 0 and `min_power` is raised to `min_power`. RF status is
  expected (for the ramp and for `RfLost`) only above 0 W, since a
  generator at 0 W does not report RF power present. The tray and bench
  panel fields run from 0 W.
- `regulation` in the device file: `"forward"` (the default; pin 8 left
  open on an RFG), `"load"`, or `"selectable"`, where a digital output,
  `regulation_output`, selects load regulation, as an Advanced Energy
  Paramount allows. `regulation_load_level = "off"` inverts it.
- Settled with the operator: a selectable mode switches only while RF is
  off (`SetMode` is refused otherwise, with "switch RF off first"); it
  starts at forward and goes back to forward on a fault or Reset; in load
  mode the power monitor input, which the generator switches to delivered
  power, is the value compared with the setpoint.
- `SetMode` appears in a device's commands only when its regulation is
  selectable. The cyclic task's device record grew to three outputs.

**D49 (2026-11-25) — Goal 4 on the target (step 4.11).** Settled with the
operator:
- Pop-out system windows are dropped from Goal 4. The target has one
  screen, and subtabs serve it. The idea moves to the Goal 7 sketch in
  `ROADMAP.md`, where a second window can be a second client.
- The on-target check runs the bench as a small tool: the valve, gauge,
  MFC, and turbo pump in one device file (`configs/bench-tool-devices.toml`
  on `configs/bench-mfc.toml`), their other sides played from the
  Maintenance tab. The RF generator is left out because it needs `ao.ch1`
  as the MFC does.
- Goal 4's timing criterion: 30 minutes under `stress-ng --cpu 2 --io 1
  --vm 1` with the operator running and the Manual tab visible, zero
  overruns and a maximum wake-up latency under 200 µs. Goal 1's figure,
  an hour under 100 µs, was for the much lighter bench panel.
- `vc-operator` prints the run's timing when it closes, as `vc-bench`
  does.

**D50 (2026-11-25) — Step 4.11 accepted with timing work left.** At the
operator's request, Goal 4 closes with its timing criterion (D49) not met:
the operator reached 230 µs maximum latency over 30 minutes under load,
against 200 µs, with zero overruns. The bench panel on the same core,
files, and load reached 267 µs, so the operator is not the cause; the
spikes, and the bus losses seen in two runs, came when the desktop woke.
In every bus loss the outputs went to their safe values and stayed there,
as specified. The follow-up list is in the Goal 4 document, "Follow-up
after Goal 4", and must be done before VacuumCore drives real equipment.

**D51 (2026-11-25) — Access levels and the command log become Goal 5;
later goals move up one.** Supersedes the goal order in D28 from Goal 5 on.
Goal 5 is the command registry, access levels, and the command log
(`docs/goals/goal-05-access-levels-and-command-log.md`). Systems and
behavior trees move to Goal 6, whole-tool configuration, alarms, and
recipes to Goal 7, and the service split to Goal 8. The registry and the
gateway come before the split because scripts, tests, and the log are
useful now, and the split then only moves the gateway behind a socket.
Goal numbers in entries before this one use the old numbering (5, 6, 7
are now 6, 7, 8). The other documents and code comments were updated.

**D52 (2026-11-25) — One command registry in `vc-api` (Goal 5).**
Every command has a stable string id (`valve.open`, `rf.on`,
`io.set_digital`, `all_off`), a label, its parameter, and a default
access level, in one static table. Ids name the kind and the verb, not
the device; the device is the command's target. The tray, the panel, the
command log, and later `vc-cli` and the MCP server (Goal 8) take their
names from it. Modelled on SolidCraft's command registry, which all its
interfaces share. The cyclic task never uses the registry.

**D53 (2026-11-25) — The access check happens in a gateway, before the
queue; the cyclic task reports outcomes (Goal 5).** `vc-gateway` is the
only way a client reaches the command queue. It resolves the command,
checks the tab, the level, and the device's state, logs the request, and
only then queues it. Users, levels, and names never cross into the
real-time side, so the real-time rules are unchanged. The queue carries a
`Request` with a sequence number, and a second wait-free ring returns one
`Outcome` per request (applied, or rejected with a reason), so the log
records what happened. A full outcome ring drops and counts; the task never
waits. Alternative considered: checking levels in the cyclic task.
Rejected: it would put strings and users into the real-time code for no
gain, since every request already passes through the non-real-time side.

**D54 (2026-11-25) — People log in with Linux accounts through PAM; their
level comes from Linux groups (Goal 5).** *Superseded by D60.* Five levels, Viewer < Operator <
Engineer < Maintenance < Admin, from the groups `vc-viewer` … `vc-admin`;
the highest wins, and a user in none cannot log in. PAM has its own
service file, `/etc/pam.d/vacuumcore`, and groups are read through NSS,
so a site can use LDAP or SSSD. With nobody logged in the station is at
Viewer, and it logs out after an idle time (default 15 minutes). The
simulator has a dev login with no password; the real bus has only PAM.
`vc-bench` takes its level from the OS user running it. These groups are
separate from `vacuumcore`, which grants real-time limits and bus
access to the account that runs the program. Alternative considered:
VacuumCore's own account file. Rejected: PAM reuses the site's accounts
and password rules and is less to build. How an unprivileged process
checks another user's password is D59.

**D55 (2026-11-25) — Levels per command and per tab; All off always
(Goal 5).** *Tab levels, the default levels, and the safe-state rule superseded by D61; All off stands.* Each command needs a minimum level, and each tab needs a level
to open (defaults: Run, Alarms, Datalog, and Settings at Viewer, Manual at
Operator, Recipe at Engineer, Maintenance at Maintenance). Opening a tab does not
grant its commands. A locked tab is greyed with the level it needs, not
hidden. Commands that take a device towards its safe state (`turbo.stop`,
`rf.off`) default one level below the command that started it. All off is
allowed at every level and with nobody logged in, cannot be named in
`access.toml`, and moves to a header button visible on every tab. Access
levels are an operational control, not a safety function.

**D56 (2026-11-25) — `access.toml` raises freely and lowers only with a
reason (Goal 5).** *Its `[tabs]` and `[groups]` tables are gone (D60, D61); the rest stands.* The file can set levels for tabs and for commands, by
exact id, `kind.*`, or `*.verb`, at the scopes `commands`, `system`, and
`device`; the most specific wins. An entry that gives a lower level than
would apply without it must be written as `{ level = …, lower = "<reason>" }`,
or the file does not load, so a typo can never open anything up. Every
lowering is printed at startup, written to the command log with its reason,
and listed in the Maintenance tab. On the real bus the file must be owned
by root and not writable by group or others. Any error stops startup,
unlike a theme, because running on the defaults could be looser than the
site intended. Alternative considered: a cryptographic signature on the
file. Rejected for now: key management for little gain, since root can
replace the program anyway.

**D57 (2026-11-25) — Every command is logged; a Datalog tab shows them
(Goal 5).** Every request, whatever its result (applied, rejected by the
cyclic task, refused by the device's state, denied by level or tab), plus
logins, logouts, failed logins, startup policy entries, and shutdown, is
written as one JSON line to a daily file (`/var/log/vacuumcore/` on the
target). A writer thread does the disk work, so the UI and the cyclic
task never wait for it. When the log cannot be written, commands and All
off keep working and the status bar says so: stopping control because a
disk is full would be worse than a gap in the log. The log is not
tamper-evident. A new Datalog tab, between Alarms and Maintenance, has a
Commands subtab with filters by day, user, device, and result; process
data and trends join it as subtabs in Goal 7.

**D58 (2026-11-25) — Agents are read-only unless a person at the station
confirms (for Goal 8).** Decided now so the gateway is shaped for it; built
with the MCP server in Goal 8. An AI agent connects with its own token and
is its own kind of user, never a person's login. By default it can list
and describe commands and read the tool's state, but not change anything.
A command from an agent that changes the tool is held until a person
logged in at the station, with the level that command needs, confirms it
there. All off from an agent is accepted, like All off from anyone. Every
agent request is logged with the agent's name and the confirming person.

**D59 (2026-11-25) — Logins are checked by `vc-authd`, a socket-activated
root helper (Goal 5).** *Superseded by D60: `vc-authd` was built and then removed.* Closes Q7. Step 5.1 confirmed on the target that
the station account cannot check another user's password through PAM
(`unix_chkpwd` allows only the caller's own), and that root can. A small
helper, `vc-authd`, is started by systemd for each connection on
`/run/vacuumcore/authd.sock` (mode 0660, group `vacuumcore`), checks the
caller's group again with `SO_PEERCRED`, runs `pam_authenticate` and
`pam_acct_mgmt` on the `vacuumcore` service, and returns the user's name
and groups. It decides no levels and keeps no state. Alternative
considered: the station account in the `shadow` group. Rejected: it would
let the operator's process, and anything that compromises it, read every
password hash on the machine. The helper is less to trust, and Goal 8's
service uses it unchanged.

**D60 (2026-11-26) — Login is VacuumCore's own: six levels, one account
per level, passwords in our own file (Goal 5).** Supersedes D54 and D59.
The levels are Viewer < Operator < Process < Service < Engineer < Admin.
Viewer is the logged-out state. Each other level has one account, named
after it, so the login screen has a name and a password and the name
sets the level. Passwords are Argon2id hashes in a TOML file that
VacuumCore writes (`/var/lib/vacuumcore/users.toml` on the target). The
first is set from a terminal with `--set-password <level>`; after that
Admin sets each level's in Settings. `vc-bench` logs in the same way.
PAM, `vc-authd`, the `vc-*` Linux groups, `nix`, and the dev login are
removed. Consequences accepted: the command log names a level, not a
person; and the file is no defence against someone with a shell on the
station, because the station account writes it. Access levels remain an
operational control, not a safety function.

**D61 (2026-11-26) — Every tab is always visible; only actions are
locked (Goal 5).** Supersedes the tab levels of D55. Anyone, logged in or
not, can open every tab and see what it shows. Each action needs its
command's level, and a control the session may not use is greyed with
the level it needs. What the levels are for: Operator runs the tool from
the Run tab; Process adds what recipe editing needs; Service has every
device control on the Manual tab and resets faults; Engineer controls
the I/O directly; Admin changes the tool's definition and the passwords.
So every device command and every reset defaults to Service and the raw
I/O commands to Engineer; the other levels get their commands as the Run
tab, recipes, and tool editing are built. The rule that a command
towards the safe state defaults one level lower is dropped; All off
stays open to everyone. `access.toml` loses `[tabs]`, and the gateway
records the tab a request came from without checking it.

**D62 (2026-11-26) — Settings is a window with categories (Goal 5).** The
Settings menu becomes a window opened from the header, with a panel on
the left for its categories: Login (the session, and for Admin the
passwords), Appearance (themes), and Manual canvas (pressure and MFC
display). New settings get a category rather than a longer menu.

**D63 (2026-11-26) — Idle logout is set per level (Goal 5).** Each level
has its own idle logout, on with a number of minutes or off, kept beside
its password in the password file and set by Admin in Settings. A service
engineer working inside the tool should not be logged out after the time
that suits an operator's station. A level with nothing set uses
`idle_logout_min` from `access.toml`, which becomes the default rather
than the one setting. A change applies at once to a session of that
level.

**D64 (2026-11-27) — Software interlocks become Goal 6; later goals move
down one.** Interlocks between devices were part of the Goal 6 sketch
together with systems and behavior trees. They come first, as their own
goal, because trees will send their commands through the same check.
Systems and behavior trees become Goal 7; whole-tool configuration,
alarms, and recipes Goal 8; the service split and agents Goal 9.
ROADMAP.md, AGENTS.md, `docs/architecture.md`, and the open questions
follow the new numbers. Goal documents written before this decision keep
the numbers they were written with: in them, Goals 6, 7, and 8 mean the
new 7, 8, and 9.

**D65 (2026-11-27) — Interlocks are permissives in the device file,
decided in the cyclic task (Goal 6).** An interlock belongs to the device
whose commands it blocks, as `[[device.interlock]]` under that device:
the commands it blocks, and conditions that must all hold. A condition is
another device's settled state, a gauge's pressure below or above a
threshold, or a digital input's level, and it holds only when positively
true: a fault, an invalid reading, or a lost bus fail it. Interlocks only
block in this goal; one that stops holding while the device is already
moved does nothing (a trip, `on_lost`, can come later). The cyclic task
checks a device's interlocks just before the device takes a command,
against the other devices' states at that moment of the cycle, so two
requests in one cycle cannot both pass; its `Interlocked` outcome is
final. The gateway makes the same check first, after the level and state
checks, so buttons are disabled with the interlock's reason.

**D66 (2026-11-27) — Which commands can be interlocked, and which states
a condition can name (Goal 6).** Reviewed with the user. A command that
moves a device away from its safe state can be interlocked; a stop, an
off, and Reset cannot. Valves and two-position devices are the exception:
both directions can be the dangerous one (a gate valve must not close on
a robot arm), so open and close, actuate and return can all be
interlocked. MFC: set flow above zero. Turbo: start. RF: RF on only;
set power only stores a setpoint (only while RF is off: corrected in
D175), and the regulation mode changes only while off. Conditions name settled states only: valve open or closed,
two-position actuated or rest, MFC idle or controlling, turbo stopped or
at speed, RF off or on; a gauge through `below` and `above`; a digital
input through `on`. Signal conditions stand in for a robot's home switch
until there is a robot device. Both lists are data in `vc-api`, and the
add-device skill says how a new kind fills them in.

**D67 (2026-11-27) — Override is a latch in the cyclic task, at Service by
default (Goal 6).** *A logout no longer releases it: D252.* `interlock.override` and `interlock.release` are
registry commands with a device as their target and Service as their
default level, so `access.toml` sets them like any other command and
levels stay in one file. The device file marks an interlock
`override = false` when it must never be bypassed. The latch is held in
the cyclic task, one per device, so the task's check stays final. It
clears on release, All off, a bus loss, and when the station drops below
the level the override needs for that device (the gateway sends the
release, logged with its cause). It is never saved. It is shown on the
device's icon and in the header on every tab, and logged. The user chose
a latch over a one-shot bypass, and no typed reason for now.

**D68 (2026-11-27) — All off and fault reactions are never interlocked
(Goal 6).** All off, a device's own fault reaction, a bus loss, shutdown,
and `kill -9` turn outputs off whatever the interlocks say, as the
outputs-off rule in AGENTS.md requires. So a normally-closed gate valve
with a close interlock still closes on a robot arm in those cases;
protecting the arm needs hardware. The goal document and the tray say so.

**D69 (2026-11-27) — Step 6.8's timing accepted on a 15-minute run.** The
first 30-minute run gave 387 µs with the monitor allowed to blank, the
condition behind Goal 4's spikes (D50), so it was not counted. A second
run, with blanking off, `stress-ng` beside it, and an interlock override
held throughout, gave 150 µs and 0 overruns over about 15 minutes, better
than Goal 5's 181 µs. The operator accepted it without a full 30 minutes.
Recorded so a later goal does not read 6.8 as a full D49 run; the desktop
wake stalls stay on Goal 4's follow-up list.

*Revised 2026-11-27:* the full 30-minute run, made after Goal 6 merged with
the same setup (blanking off, `stress-ng` beside it, the override held
throughout), gave 271 µs and 0 overruns. Goal 6 stays done, but its timing
criterion is recorded as **not met**, as Goal 4's was (D50). Since the
screen could not blank, the spikes are not only the desktop waking. The
follow-up is on Goal 4's list: a run that records when each spike
happens, so it can be matched with what else the machine was doing.

**D70 (2026-11-27) — A lost bus faults every device, including one with no
inputs.** Found on the target in Goal 6 step 6.8: the cyclic task faulted a
device on a lost bus only through its inputs going invalid, so a valve
with travel times and no switches stayed `Open` with its output asked
on, and drove it again when the cable was plugged back in. That broke the
rule that outputs stay off after a lost bus until commanded (Goal 2). Now
a lost bus counts as invalid input for every device: it faults with its
outputs off (bus loss never holds) and stays in Fault until Reset, as a
valve with switches always did. The Goal 2 to 5 cable pulls used devices
with inputs, which is why it was not seen before.

**D71 (2026-11-28) — Goal order from Goal 7: behavior trees, the recipe
editor, the run screen.** Supersedes the goal order in D64 from Goal 8 on.
Goal 7 is system and tool behavior trees with their editor, a Behaviors
tab. It no longer fills the Run tab. Goal 8 is the recipe editor and
Goal 9 the run screen, each a goal of its own because each is a screen
people work in, and the run screen needs recipes and behaviors to exist
first. What the old Goal 8 held besides recipes (whole-tool
configuration, alarms, process data) becomes Goal 10, and the service
split and agents Goal 11; the user gave Goals 7 to 9, and the two numbers
after them are to be confirmed in step 7.1. ROADMAP.md,
`docs/architecture.md`, and the open questions follow the new numbers.
Goal documents and decisions written before this one keep the numbers
they were written with: in Goals 5 and 6 and in D51 to D70, "Goal 8"
(configuration, alarms, recipes) and "Goal 9" (the service split) mean
the new 10 and 11, with recipes now Goal 8 and the Run tab Goal 9.

**D72 (2026-11-28) — Behavior trees at two levels, system states, and a
manual or behavior mode per system (Goal 7).** Given by the user; the
detail is in `docs/goals/goal-07-behavior-trees.md`, and what that
document proposes beyond this entry is settled in its step 7.1.
- A behavior is a named behavior tree. Each system has its own behaviors
  and so does the tool. Trees have the standard nodes: sequence, selector,
  repeat, success, failure.
- A system tree has a node that sends device commands and can wait for
  their states: set a flow on two MFCs and wait until both are
  controlling.
- A system has a state of its own. Tool trees run system behaviors and
  look at system states; they do not reach past a system to its devices,
  which is the rule in `docs/architecture.md` that a node only commands
  its direct children.
- Each system has a toggle: its devices are controlled by hand, or it
  runs behaviors. Not both at once.
- The operator application gets a Behaviors tab next to Manual, with a
  subtab for the tool and one per system. A panel on the right lists that
  owner's behaviors, and a canvas draws the selected one as a graphic,
  both to edit it and to watch it run.
- This settles the tool's row in the tool tree: the tool runs behavior
  trees over its systems, from Goal 7, in place of "top-level modes" from
  the old Goal 8.

**D73 (2026-11-28) — The nodes of a behavior tree (Goal 7).** Settled
with the user in step 7.1. Beyond D72's sequence, selector, repeat,
success, and failure: parallel, invert, wait, check, wait until, and set
state. No reactive nodes, retry, or timeout decorator in this goal; a
waiting leaf has its own timeout. Sequence and selector remember: while a
child is Running the next tick goes back to it, and children already
finished are not run again, so a condition is checked when its node is
reached and not watched afterwards. A `command` node that has one command
refused fails and undoes nothing; the tree decides what follows. A tree
may send every command of its system's own devices, Reset included. It
cannot set or release an interlock override, which stays a person's
decision. When an interlock refuses a tree's command, the cyclic task
reports which interlock, so the failed node can give its reason.

**D74 (2026-11-28) — System states are claims made by behaviors (Goal
7).** A tool tree reads system states only, never a device or a signal
(D72). An owner declares its states in its behavior file; `unknown` is
built in, is the state at startup, and cannot be named in a file. Only a
`set_state` node sets a state. A system's state goes back to `unknown`
when the claim can no longer be trusted: the system is switched to
Manual, its behavior fails or is stopped, All off, a lost bus, and when
one of its devices goes to Fault, whether a behavior is running or not
(added by the user's review: a chamber idle at `high_vacuum` whose turbo
faults must not go on saying so). Starting a behavior does not change the
state. A behavior therefore begins with a `set_state` to an in-between
state of its own (`pumping_down`, `venting`) and ends with the state it
reached, so the state always says what the system is doing. The demo
tool's behaviors are written this way.

**D75 (2026-11-28) — Manual and Behavior (Goal 7).** The two modes of a
system are named Manual and Behavior. Every system starts in Manual and
the mode is never saved. In Behavior, device commands from people are
refused, Reset and the interlock override included; clearing a fault by
hand means switching to Manual first. Switching to Behavior is refused
while one of the system's devices has an override on. Switching to Manual
is always allowed and stops a running behavior first. Switching moves no
device. All off and a lost bus put every system in Manual.

**D76 (2026-11-28) — Stop, failure, and device faults (Goal 7).** An
owner runs one behavior at a time: one per system and one for the tool,
with parallel work inside one tree. Stop and a failure leave devices as
they are; All off is the button that switches things off. A failure can
be caught by a selector in the tree. A Stop cannot, so stopping a
behavior halfway can leave gas flowing with the state `unknown`; this is
accepted for Goal 7 and written in the goal document, and a behavior to
run on Stop can come with the Run tab (Goal 9). A device of the system
going to Fault while its behavior runs fails the behavior, unless the
behavior is marked `"on_device_fault": "ignore"`.

**D77 (2026-11-28) — Levels for behaviors (Goal 7).** `system.set_manual`,
`system.set_behavior`, `behavior.start`, and `behavior.stop` default to
Service. `behavior.save` and `behavior.delete` default to **Admin**: the
user counts a behavior as part of the tool's definition (D61), where the
goal document had proposed Engineer. A tree's own device commands are
not checked against a level; the person who started it needed
`behavior.start`. A behavior keeps running when the station logs out or
drops below the level that started it.

**D78 (2026-11-28) — Behavior files and the canvas (Goal 7).** Behaviors
are JSON, one file per owner in a behaviors directory: `tool.json`, and
one file named after each system. A file holds that owner's states and
all of its behaviors, so states and the behaviors that name them are
always saved together; one file per behavior was considered and not
taken. The directory is written by the station account (as the password
file, D60). Node positions on the canvas are computed by the program and
never saved.

**D79 (2026-11-28) — Our own engine, ticked every cycle (Goal 7).** The
engine is a new crate, `vc-bt`. The existing Rust crates were looked at
first. `bonsai-bt`, the most used, allocates during a tick (its `If` and
`While` nodes rebuild a child's state from a clone of the behavior, read
in its `state.rs` on 2026-11-28) and takes its time from update events.
`behaviortree` has an async `tick` and loads XML. Neither gives a flat
array of `Copy` nodes that can be swapped whole, a status per node by a
stable index for the canvas, or bus time as the clock. Every running tree
is ticked every cycle. An edited tree is compiled outside the real-time
thread, reaches the task boxed on a wait-free ring, is swapped in only
while that behavior is not running, and the old box goes back on a second
ring to be freed outside the cycle.

**D80 (2026-11-28) — The simulator's vessel; a physical chamber model is
an optional step of Goal 7.** Goal 7 adds `[[sim.vessel]]` as its document
describes (a pressure that falls and rises at rates in decades per
second) and a vent valve, `chamber.v_vent`, so the demo tool can pump
down and vent. At the user's request, Goal 7 gains an optional last
step, 7.13: a chamber modelled with a volume, a backing pump and a turbo
pump each with a pumping speed and a base pressure, a vent line, and one
MFC. Its details are settled with the user when the step is reached, and
the goal can be accepted without it, as Goal 2 was without step 2.8.

**D81 (2026-11-28) — Goals 10 and 11 confirmed.** As D71 proposed: Goal
10 is whole-tool configuration, alarms, and process data; Goal 11 is the
split into service and client, and agents.

**D82 (2026-11-28) — Goal 7's timing criterion compares two runs made on
one day.** The goal document first asked for no worse than Goal 5's
181 µs. Goal 6's full 30-minute run gave 271 µs (D69, revised), so that
figure no longer says anything about trees. Step 7.12 makes two
30-minute runs on the same day with Goal 6's setup, one with no behavior
and one with a behavior repeating on the bench and the Behaviors tab
visible. The criterion is 0 overruns and a maximum latency with the
behavior no worse than without. The 200 µs figure stays not met from
Goals 4 and 6 and stays on Goal 4's follow-up list. The user has also
tried other BIOS settings on the target, without much gain. Replaced by D165
(2026-12-20), which allows the spread between two runs.

**D83 (2026-11-28) — The demo chamber starts at atmosphere.** With the
vessel of D80 built (step 7.7), the demo tool's chamber gauge is no longer
the fixed 1 mTorr of D40: the vessel starts at 760 Torr, falls a decade a
second towards 1 mTorr while the roughing valve's output is on, and rises
two decades a second while the vent valve's is. So on the simulator the
gate valve's interlock (chamber below 0.1 Torr) holds only after a pump
down, by hand or by `pump_down`, as on a real tool. A vessel can be given
another starting pressure with `start`. The vessel knows a valve by its
output, not by how far it has travelled, and has one rate each way; a
physical model is optional step 7.13. Tests that are not about pumping
down hold the gauge at 1 mTorr with a forced input.

**D84 (2026-11-28) — How the Behaviors tab shows a tree.** As built in
step 7.8:
- A status is shown by a drawn mark as well as a colour: a ring for idle,
  a dot for running, a tick for success, a cross for failure. Drawn, not
  typed, so a font without the symbol cannot show a box instead. Subtab
  marks use the dot and the cross.
- The layout gives each leaf a column of its own and centres each parent
  over its children, a row per depth as tall as its tallest box. Wider
  than a compact layout, but no two boxes can overlap and a node never
  moves when a sibling's sub-tree grows.
- A client draws from the description: each behavior's compiled tree is
  now in `BehaviorDescription`, and the gateway's copy follows each save.
  For elapsed times the snapshot carries the cycle's bus time and, per
  owner, when each node was last entered.
- The mode switch reads "Manual mode" and "Behavior mode", on the
  Behaviors tab and the Manual tab alike.
- When an owner starts a behavior, by a person or by the tool's `run`
  node, its subtab shows that behavior; otherwise the one picked stays.
- The colours: `behavior.running` is the accent's 700 step in the light
  theme and its 300 step in the dark one, and `behavior.succeeded` in the
  light theme is `#14632f`, darker than `success.text`, which misses 4.5:1
  on `panel.sunken`.

**D85 (2026-11-29) — How a behavior is edited on screen.** As built in
step 7.9:
- A draft is the behavior as written (its JSON definition) with its
  owner's states. It is checked by the same code as a save, against every
  other owner's saved file, after each change, so the problem shown is
  the one a save would give. A problem inside the draft is marked on its
  node by the failure mark and its message; one in another owner's file
  (a tool behavior that runs what the draft takes away) is shown above
  the fields.
- A new node is usable at once: a `command` names the owner's first
  device that takes a command, with its first command; a `check` or
  `wait_until` has one condition on the first thing the owner can read; a
  `run` names the first system behavior. The person changes them.
- One draft at a time. While it is open, the other subtabs and the list
  are locked and the tab reads "Behaviors (editing)", so a draft is not
  forgotten behind another tab.
- Opening a draft needs only the level of `behavior.save`; the save is
  refused while the behavior runs.
- A behavior's name is set before its first save; after that it changes
  only by Rename, a gateway edit of its own (`Edit::Rename`, at the level
  of a save). A rename is refused while a tool behavior names it, as a
  state's rename or delete is refused while a behavior names the state:
  nothing is renamed behind a person's back.
- Undo and redo keep every change the draft has seen, a keystroke in a
  title included.
- A number typed into a field (a wait, a timeout, a count, a value, a
  threshold) is applied only on Enter, not on each keystroke, so typing
  1000 is not checked at 1. Esc or clicking away puts back the number the
  field had. Dragging the number applies as it goes. At the user's
  request after trying it on screen.

**D86 (2026-11-29) — The bench's behaviors and its system rows.** As
built in Goal 7 step 7.10.

- `vc-bench` shows a Systems section above the devices: a row per system
  (and for the tool, only when it has behaviors) with the mode and its
  switch, the state, the behavior running or last run and how it ended
  (`exercise: Failed at Open v2: …`), a picker, Start behavior, and Stop
  behavior. Every control is enabled by the gateway's check, with its
  reason on hover, as on the device rows. The buttons say "behavior"
  because a turbo pump's row has Start and Stop of its own. No canvas:
  that is the operator application's Behaviors tab, so the operator's
  Maintenance tab, which draws the same panel, leaves the section out.
- The bench tool (`configs/bench-tool-devices.toml`) gains a second
  valve, `v2` on `do.ch5`, with no switches: it takes its 300 ms travel
  time. A behavior can then cycle a valve with nobody at the bench to
  play its switches, which the 30-minute timing run with a behavior
  (Goal 7 acceptance) needs. `v1` stays as it was, and its closed switch
  must still be played on (`do.ch3`), or `v1` faults on its startup close
  and the fault fails every behavior of the system (D76). The simulated
  bench (`configs/bench-mfc.toml`) gains the two wires of the valve test,
  `do.ch2` to `di.ch2` and `do.ch3` to `di.ch3`, so the switches are
  played there as on the real bench.
- `configs/bench-behaviors/bench.json` has three behaviors: `exercise`
  (v2 open, 100 sccm, half a second, flow off and v2 closed), `cycle`
  (forever: v2 open with 100 sccm, a second, v2 closed with 200 sccm, a
  second), and `rest` (flow off, v2 closed). Its states are `stopped`,
  `exercising`, and `cycling`. Both files are built in as
  `vc_config::BENCH_TOOL_DEVICES` and `BENCH_BEHAVIORS` for the tests.
- The bench test of a behavior (`apps/vc-bench/tests/bench_behavior.rs`)
  is one test body over any backend: it runs with every `cargo test` on
  the simulator, and on the real bus with `--features igh -- --ignored`,
  unlike the earlier bench tests, which run only on the real bus.

**D87 (2026-11-29) — How a new device kind reaches behaviors.** As
built in Goal 7 step 7.11. Behaviors take a kind's commands from
`DeviceKind::commands` and their registry ids, and its states from
`DeviceKind::condition_states`, the tables a kind already fills for the
screens and for interlocks, so a new kind needs no behavior code; the
states a behavior can wait for are the settled states approved for its
interlocks (D66). The add-device skill gains a step for it (step 7):
`every_command_and_settled_state_of_every_kind_reaches_a_command_node` in
`crates/vc-config/tests/behaviors.rs` compiles every command and state of
every demo-tool device into a behavior, and its `kind_index` does not
compile until a new kind is listed; the demo tool has no two-position
device, so the test adds one. The kind is then added to a bench behavior
and to `apps/vc-bench/tests/bench_behavior.rs`. Walking the skill against
the turbo pump gave the bench file a fourth behavior, `spin` (start until
at speed, a second, stop until stopped, with the state `spinning`), and
the bench test plays its at-speed relay.

**D88 (2026-11-29) — Goal 7's target results, timing accepted 11 µs
over.** As run in step 7.12 (`docs/target-setup.md`, "Behaviors on the
target"). The startup checks of bad behavior files, the real-bus bench
test, the demo-tool checks at the screen, and the faults during a running
behavior all passed. Timing, same day, cyclic task on isolated core 5,
`stress-ng` beside it: run A, no behavior, 25.9 minutes, 141 µs maximum
latency, 0 overruns; run B, `cycle` running and the Behaviors tab showing,
36.4 minutes, 152 µs, 0 overruns. D82's criterion as written is not met.
The user accepted it as close enough: the runs differ in more than the
behavior (A was cut short and had the screen blank partway through; B was
longer, with blanking and the XFCE lock off), and both are well under
Goal 6's 271 µs (D69). The criterion stays as written for later goals.
The XFCE desktop blanks past `xset`, through `xfce4-power-manager` and
`light-locker`; timing runs turn both off.

**D89 (2026-11-29) — A physical chamber in the simulator, with a
foreline.** Step 7.13 as settled with the user. `[[sim.chamber]]`
replaces `[[sim.vessel]]` (D80, D83): a chamber and a foreline, each a
volume with a log gauge. The roughing pump, always running in the
simulator, pumps the foreline; the roughing valve joins the foreline to
the chamber; the turbo pumps from the chamber into the foreline while
the gate valve and a new foreline valve are both open, scaled by its
spin, at most 2 Torr·l/s (so it cannot empty a chamber at atmosphere),
and stops pumping with the foreline at 1 Torr or more. The vent,
a leak, and every listed MFC's flow, while its gas valve is on, come
into the chamber. One implicit step a cycle keeps it stable at any
speed. Numbers are chosen so a demo pump down takes about half a
minute. The demo tool gains `v_fore` and `g_fore`, three interlocks
(turbo start needs the foreline below 1 Torr; the roughing and foreline
valves each open only with the other closed), `pump_down` and `vent`
that use the foreline valve and the gate (`pump_down` crosses over at
0.05 Torr, under the gate's 0.1), and a chamber drawing with
the turbo below the chamber and the roughing pump, a labelled shape, at
the bottom. The roughing pump gets no device kind in this goal. As
before, the interlocks are equipment protection, not a safety function.

**D90 (2026-11-29) — Device names on the Manual canvas can be hidden.**
Asked for by the user once the redrawn chamber (D89) grew busy. Settings,
Manual canvas, has a "Show device names" checkbox, on by default and
saved in `operator.json` as `hide_device_names`. Hidden, the canvas draws
each icon and its reading without the name under it; a reading placed
below goes under the icon. Each icon keeps its accessible label, and the
tray still names the device.

**D91 (2026-11-30) — Interlock trips become Goal 8; later goals move
down one.** The user raised a turbo pump joined to a chamber by a gate
valve: Goal 6 can keep the valve from opening above a pressure, but
cannot close it when the pressure rises afterwards. D65 left that for
later. It comes before the recipe editor, as its own goal, because it
changes what the cyclic task does to devices, and recipes and the run
screen will be built on tools that need it. The recipe editor becomes
Goal 9, the run screen Goal 10, whole-tool configuration, alarms, and
process data Goal 11, and the service split and agents Goal 12.
ROADMAP.md, AGENTS.md, `docs/architecture.md`, `docs/target-setup.md`,
and the forward references in code follow the new numbers. The Goal 7
document and D71 to D90 keep the numbers they were written with: in
them, Goals 8, 9, 10, and 11 mean the new 9, 10, 11, and 12.

**D92 (2026-11-30) — `on_lost`: a trip is a command of the interlock's
own device, sent while its conditions do not hold (Goal 8).** Settled with the user
in step 8.1. Revises D65, where interlocks only block. An
interlock can carry `on_lost`, the registry id of one command of its
device: valve close or open, two-position return or actuate (narrowed by
D95), MFC flow zero, turbo stop, RF off; never Reset. The list is data in `vc-api`
beside D66's. The cyclic task sends the command when the conditions have
failed for `on_lost_delay_ms` (default 0, at most 60 s) and the device is not already
there or in Fault. (In Fault: D173.) It follows the level, not the edge: while the
conditions fail, the command the trip undoes is blocked as well, whether
or not `commands` lists it, so `commands` becomes optional. Nothing moves
back when the conditions return. Because a condition holds only when
positively true, an invalid reading trips. A trip acts on its own device
only, and all of a device's trips send the same command. A second
threshold is a second interlock.

**D93 (2026-11-30) — The override suspends a trip, and a trip goes
through the device's other interlocks (Goal 8).** *A logout no longer releases it: D252.* Chosen by the user.
While a device's override latch is on,
its overridable interlocks neither block nor trip; otherwise an
overridden valve would open and close again a cycle later. When the
latch clears, by release, All off, a bus loss, or a level drop (D67),
the trip is live at once, so a logout can close a valve; the override's
confirmation says so. A trip is a command, not a fault reaction: another
interlock of the device can block it (the gate valve's close while the
robot arm is not home). It is then held, logged once, shown, and retried
every cycle. D68 is unchanged: All off, fault reactions, a lost bus, and
shutdown are never interlocked, and no trip delays them.

**D94 (2026-11-30) — A trip fails the system's running behavior and is
reported like one (Goal 8).** Chosen by the user. As a device fault does (D76): the behavior of the tripped
device's system fails with a reason naming the device and the interlock,
and the system's state goes to `unknown`, running or not. There is no
`ignore` for trips yet. A trip acts in Manual and in Behavior, since it
is the task's command and not a person's. The task reports it on the
Goal 7 event ring as an event with a device and no owner; the gateway
writes a `trip` entry with the interlock's reason. The snapshot carries
a tripped bit per interlock, cleared when the device next takes a
command, for the icon's badge, the tray, and the Alarms tab. Trips are
equipment protection, not a safety function: a turbo pump also needs its
own protection.

**D95 (2026-11-30) — A trip never switches an output on (Goal 8).**
Narrows D92. A trip follows the level of its conditions, so one that
switched an output on did so again one cycle after All off, and after a
lost bus once the device was Reset, against D68 and the outputs-off rule
in AGENTS.md. Found on the simulator in step 8.7, after it had been
merged. The user chose to refuse such an `on_lost` when the device file
is loaded, so the rule holds by construction, over disarming it until the
next command, which would leave a protection silently off. What is left
is close for a normally-closed valve, open for a normally-open one,
two-position return, MFC flow zero, turbo stop, and RF off. Each device
then has one trip command, so the check that a device's trips agree is
gone.

**D96 (2026-12-01) — A recipe names parameters, never devices; a
device's limits reach it through the behavior (Goal 9).** Settled with
the user in step 9.1, who had left open whether a recipe's definition
should be tied to the device file. It is not. A recipe's rows are named
parameters (`ar_flow`, `rf_power`, `time`). The tree names the device,
where it reads the parameter, and the behavior decides when each
parameter is used. Each kind says what range a command's value has on a
given device (an MFC's flow up to its full scale), as data in `vc-api`
beside D66's tables. A parameter's effective range is its own `min` to
`max` made narrower by every place the tree reads it; an empty range
refuses the behavior file. A device file changed later makes the recipes
that no longer fit invalid, with the device named. Nothing is clamped to
fit. Rows that were device commands were considered and not taken: a
step time and a choice of mode are not device commands, a renamed device
would break every recipe, and the recipe would begin to decide
sequencing. Recipe limits are process correctness, not a safety
function; the device and its interlocks still check every command.

**D97 (2026-12-01) — A system behavior declares the shape of its recipe;
the recipe is chosen at the start (Goal 9).** Settled with the user. The
shape is a `recipe` key on a system behavior in its behavior file: a
list of run parameters, which have one value for the whole run (usually
something slow, such as a chuck temperature), and a list of step
parameters, which have one per step; each with a type, limits, and a
default. It is saved with the behavior, at Admin (D77), so the limits
are set by whoever defines the tool; in Goal 9 it is edited in the file.
A file of its own for a shape, shared between behaviors, was considered
and not taken. A behavior does not name a recipe file: one behavior runs
any recipe written for it, picked when it is started. A recipe belongs
to a system behavior, since a simple tool is one system (D102). A tool
behavior that runs a recipe behavior is started with a recipe and passes
it on through its `run` node, one recipe behavior per tool behavior; it
reads no value, so D74 holds. Revises Goal 7, where every value in a
tree was a constant.

**D98 (2026-12-01) — Parameter types, how a tree reads them, and the
`steps` node (Goal 9).** Settled with the user. Three types: `float`
with a unit, `time` in seconds, and `choice` from a list of 2 to 8
options. `{ "param": "<name>" }` stands where a number was: a command's
value, a gauge threshold, a wait, a timeout. A choice is read by a
condition, `{ "param": "rf_mode", "is": "load" }`, and picks a branch:
forward and load regulation are two commands with no value, and a branch
can do more than send one command. A `steps` node, at most one in a
behavior, runs its child once per step; step parameters are read only
inside it. A recipe reaches the cyclic task compiled to a fixed table (at
most 32 steps, 32 step parameters, 16 run parameters), boxed on the load
ring into the system's recipe slot, as a tree is (D79). Unrolling the
tree once per step was not taken: it breaks the node limit and the
canvas. Integer and yes/no types wait until something needs them.

**D99 (2026-12-01) — One JSON file per recipe, checked whenever it is
used; a changed shape blocks it until it is saved again (Goal 9).** The
user's own: each recipe is its own file, verified when used. The file is
JSON in a recipes directory (`--recipes`), written by the program as
behavior files are (D78), with the steps as a list so that adding,
removing, copying, and moving a step each change one entry. It is checked
when the directory is read, when it is opened, when it is saved, and
when it is started. An invalid recipe does not stop startup; it is
listed with what is wrong and cannot be started. When the shape or a
device's range has changed, the person is told on opening the recipe,
row by row, and the recipe cannot run until it is saved again: chosen by
the user over running with defaults for new parameters, so that a
default never enters a process unseen. A run uses the recipe as it was
at the start; saving or deleting it during the run is allowed and does
not reach the run.

**D100 (2026-12-01) — "Ask at run" is in the file and the editor now;
the prompt comes with the Run tab (Goal 9).** The user wants a parameter
that can be marked to be asked for when a run starts. A cell can be
`{ "ask": true, "default": v }`, and the Recipe tab can mark one. Until
the Run tab (Goal 10) a start uses the default, and the log's start
entry lists each such cell, so Goal 10 adds a prompt and not a format.

**D101 (2026-12-01) — Levels for recipes, and what the log keeps (Goal
9).** `recipe.save` and `recipe.delete` default to Process, the level
D61 gave recipe editing. The shape, with its limits, stays at Admin with
its behavior (D77, D97). Starting a recipe behavior is `behavior.start`,
at Service as before; Operator starts runs from the Run tab in Goal 10.
The start entry in the command log has the recipe's name, a hash of its
file, and every value the run used, and each step's start has an entry,
so the log says what ran after the recipe has been changed or deleted.
Setpoints and readbacks against time are Goal 11's; Goal 9 leaves the
recipe and step in the snapshot and the bindings of D96 for it.

**D102 (2026-12-01) — The demo tool becomes one system; Goal 9 adds no
device kinds.** The user: a simple etch tool with no load lock is a
single system, a load lock with a loading arm would be a second, and the
demo tool's split into `chamber` and `gasbox` (since Goal 4) was never
meant. Step 9.2 moves the gas box's devices and behaviors into
`chamber`, before anything about recipes, because the demo recipe needs
the MFCs and the RF generator under one behavior. The tool's behaviors
then run chamber behaviors only. More device kinds are coming (a
pressure controller and a temperature controller among them) but not in
this goal: a new kind fills in its value ranges (D96) and needs no
recipe code, which the add-device skill will say.

**D103 (2026-12-01) — The RF regulation is a run parameter in the demo,
and asking for the mode a generator is already in is accepted (Goal
9).** Found on looking at the code after step 9.1 and settled with the
user. The generator refuses a change of mode while RF is on, and the
demo's `process` keeps RF on from its first step to its last, so a
regulation per step would fail at the first step that changed it.
Switching RF off between steps was considered and not taken: it puts the
plasma out. `rf_mode` is therefore a run parameter, set before RF comes
on. The generator also refused a mode it was already in, which a tree
cannot avoid: no condition reads the mode. That command, while RF is
off, is now accepted and changes nothing (step 9.8); with RF on it is
still refused.

**D104 (2026-12-01) — The demo tool gets a load lock, a second system
with its own pump (Goal 9).** Asked for by the user after step 9.2: a
chamber, a vacuum gauge, a vent line and valve, and one valve to a
roughing pump. The user chose a pump of its own over sharing the
process chamber's, and a system of its own: the load lock pumps and
vents while the chamber does anything else, and no interlock reaches
across the two. Its vent and roughing valves block each other, so it is
never vented into its pump. A transfer valve and arm between it and the
chamber, and tool behaviors that use it, were not asked for and are
left out. The simulator's chamber model takes a chamber with no turbo
and no foreline gauge for it. The two-system fixture of step 9.2 stays:
its tests are about a second system that commands gas valves.

**D105 (2026-12-02) — How the Recipe tab looks and is edited (Goal 9).**
Settled with the user on screen in step 9.7.
- A value is typed, never dragged: a click selects it, Enter applies,
  and Esc or clicking away puts it back (D85). Dragging a number left or
  right is not deliberate enough for a process value. A value reads as
  the file writes it (0.5, 100, 0.00005), with no trailing zeros.
- Every value and each step's number and name are centred in a column
  of fixed width. The unit is not a column of its own: a value shows it
  in view, and the range beside it, in the secondary colour, gives it
  with the limits ("5 to 150 sccm").
- The list gives one line per recipe: its name, its title, and "invalid"
  (the reason on hover and on the cells) or "running".
- The recipe folder is a setting. Admin changes it in Settings →
  Recipes; it is read at once and kept for the next start.
  `--recipes` comes first.
- Viewing is open to everyone. Edit, like the Behaviors tab's, needs the
  level of a save (Process) and says so.
- The marks have tokens of their own, `recipe.marked`, `recipe.ask`, and
  `recipe.running`, each with a word or a tooltip besides its colour.

**D106 (2026-12-02) — How a run on a recipe is shown, and the demo's
recipes (Goal 9).** Settled with the user on screen in step 9.8.
- A run on a recipe is shown as `Run process: Running 75.2 s ·
  oxide_etch · step 2 of 2: Etch (23.4 / 60 s)`, on the Behaviors tab and
  beside the system's state on the Manual tab, in the run's colour.
- A step's time is counted from the start of the wait in the `steps`
  node that reads a time parameter, and stops at that parameter's
  value. What comes before it, such as flows settling and RF coming on,
  reads "setting up". The tree says what is timed by where it puts that
  wait; in the demo, the wait follows RF on, so the time is RF-on time.
  A wait that counts only while a condition holds, a `timed` node, and
  recording each step's real times are on the roadmap to revisit.
- Stop is unchanged (D76): it leaves RF and the gases on. Reviewing it is
  on the roadmap.
- The demo's two recipes are written into the recipe folder when it has
  no recipes, and then edited like any other; a folder with recipes is
  never changed. `descum` has a Purge step with plasma off before its
  Descum step, so both branches of the step's `plasma` choice run.
- The tray still greys the regulation the generator is already in, though
  the generator accepts it with RF off (D103): a person pressing it would
  expect a change.

**D107 (2026-12-05) — The Run tab is a canvas of objects, kept in
`run.json` (Goal 10).** From the user's description. An Admin lays the
Run tab out and an Operator runs the tool from it. The screen is a grid
and a list of objects, each with a type, a place, and a size in whole
cells, drawn on the Manual tab's dot grid. It is one JSON file,
`run.json`, written only through the gateway, as behaviors are (D78):
`layout.toml` is written by hand and only read, so the run screen is
not part of it. The file has no sizes in points and no colours. Objects
may not overlap, on a drop or in the file. One screen for now; pages
can come later. A file with an object outside the grid, too small, or
overlapping is refused; an object whose behavior, recipe, reading, or
owner has gone is marked and the rest of the screen works. The default
grid is 48 × 27, and below one line of text per cell the canvas scrolls
instead of shrinking. The dots are drawn in edit mode only: the user
chose, on screen in step 10.5, to drop them in run mode, where nothing
is placed. A button's text is centred on it. The variable table's
column names are bold (drawn twice a border apart, as egui has no bold
face), and every other row is on `table.stripe`, a little lighter than
the table in the dark theme.

**D108 (2026-12-05) — The run screen's five object types (Goal 10).**
A behavior button; a recipe button, on one fixed recipe; a recipe
selector, a button with a list of its behavior's recipes; a variable
table; and a status line, which the user added when it was proposed. A
button runs a tool behavior or a system behavior. Its text is the
Admin's, and otherwise the behavior's title, or its name when it has
none, so a later retitle is followed. A confirmation before the start
is off, and a tick box per button turns it on. A selector's choice is
not kept through a restart: nothing is chosen until a person chooses.
The status line shows an owner's state and its run as the Manual tab
does (D106). A new type is a ribbon entry, a section of the edit panel,
and a drawing; placing, sizing, and saving are shared.

**D109 (2026-12-05) — Operator starts only what is on the run screen
(Goal 10).** `run.start` and `run.stop` join the registry at Operator
and `run_screen.save` at Admin (D61). `run.start` is `behavior.start`
with one more check, made in the gateway (D53): the behavior, and for a
recipe button the recipe, is on the saved run screen. Putting an object
on the screen is how an Admin opens a behavior to Operator;
`behavior.start` stays at Service (D77). `access.toml` sets
`run.start` per behavior as it does `behavior.start`, so a Vent button
can need Service while Prepare needs Operator; the user chose this at
step 10.2 over raising `run.start` only as a whole. A system behavior's button needs its system in
Behavior, and switching the mode stays at Service on the other tabs.
Alternative considered: lowering `behavior.start` to Operator.
Rejected: it would open every behavior on the Behaviors tab.

**D110 (2026-12-05) — On the Run tab a running behavior's button is
Stop, for now (Goal 10).** It is the Stop of D76 and leaves devices as
they are. The user wants how a running behavior is stopped or aborted
looked at in a later goal; it joins the roadmap's note on what Stop
leaves running. A behavior to run on a Stop or on an interlock trip
(D76, D94) is not in Goal 10 either and stays on the roadmap.

**D111 (2026-12-05) — Asked values are given on the object or in a
window (Goal 10).** Completes D100. For each recipe button and recipe
selector the Admin chooses where a recipe's "ask at run" cells are
given: in a table on the object, always in view (the user's case is an
etch time), or in a window that opens at the start. The window is the
default. A value is typed and checked as on the Recipe tab (D105), and
again in the gateway with the start. A value typed in an object's table
is kept for the next run, until the recipe is saved again, another is
chosen, or the application closes; the user chose this over going back
to the default after each run. A table with more values than fit
scrolls, with its scroll bar always shown and the number of values
written on the object. The log says of each value whether the operator
typed it or it was the default. A start on the Behaviors tab opens the
same window, so no start runs an asked cell unseen. On a recipe
selector the table goes beside the list and the button, not under them,
so its values have room. Settled on screen in steps 10.6 and 10.8: a
selector is one border with its list at the top left and its button
under it filling the rest of the height, both as wide as the selector,
or beside a table the left half with the values in the right half. It
is laid out from its own size only: an earlier version took its width
from the screen's other buttons, so resizing one button moved every
selector. Its minimum is 5 × 2. The Admin can set the split between
the list's column and the values: `list`, the column's width in whole
cells (at least 5, the values keeping at least 8), typed in the panel or
set by dragging the divider; without it, half each. A resize that would
leave the values fewer than 8 cells is refused with the reason, not
taken out of the list's column (the user's choice, step 10.8). An asked value's field
is six characters wide.

**D112 (2026-12-05) — The variable table shows device readings, not
signals (Goal 10).** Its Setpoint and Readback lists offer the devices'
readings in engineering units: a gauge's pressure, an MFC's flow and
its flow setpoint, a generator's powers. A reading is a number; a
turbo has none, since its at-speed is a state. Raw signals
stay on the Maintenance tab. A chamber pressure is not a signal: the
gauge makes it from volts. Each kind lists its readings as data in
`vc-api`, beside its commands and conditions (D66, D87), so the run
screen code names no kind. The table is read only.

**D113 (2026-12-05) — How the run screen is edited (Goal 10).** Edit
mode needs `run_screen.save` and is a draft as on the Behaviors and
Recipe tabs (D85): one at a time, checked after each change by the code
a save uses, undo and redo, the tab reading "Run (editing)". In edit
mode no object starts or stops anything. An object is moved by dragging
it and resized by a corner anchor, on whole cells; the same numbers can
be typed in the panel. Nothing is clamped or nudged: a drop or a number
that would overlap, leave the grid, or go below the type's minimum is
marked with the reason and not applied. A ribbon across the top holds
actions only (add by type, undo, redo, duplicate, delete, preview,
discard, save) in a fixed order, with nothing hidden and what cannot be
used greyed with the reason. A panel on the right, always there in edit
mode and of fixed width, holds every setting of the selected object in
the same order for every type, ending in its place and size. The rules
are listed in the goal document. The ribbon runs across the whole tab,
over the panel too, so its one row has room (step 10.8). Its icons are
painted from the theme, as the device icons are: egui 0.37 ships no icon
font.

**D114 (2026-12-06) — The command log does not wait for the window.**
Step 10.10's timing runs lost 469 s and 1346 s of steps while the
screen was blank: `Gateway::poll`, called once a frame, was the only
thing that emptied the behavior event ring, eframe stops drawing a
window that cannot be seen, and the ring (1024) filled. The kept events
were then written with the time the screen woke. Three changes:

- The gateway starts a thread, the ring drain, that empties the outcome
  and event rings every 10 ms into a queue in memory, and `poll` logs
  from that queue. The ring takes a quarter of a second or more to
  fill, so it never does while the thread runs. The queue holds
  262 144 events (about a day and a half of steps at the bench's rate,
  16 MB at most); `Gateway::shutdown` logs what is in it. Only the
  rings moved: the rest of the gateway stays on the UI thread, so the
  applications are unchanged. Writing the entries from the thread as
  well would need the whole gateway behind a lock, used in some 150
  places; until the service (Goal 12) runs the gateway on its own
  loop, the entries reach the file when the window is next drawn.
  (Changed 2026-12-31: a thread writes them, D227.)
- Each behavior and trip entry is dated by its cycle: the drain reads
  the cycle of the last published snapshot and the clock together, and
  takes off one period for each cycle since the event's. The cyclic
  task writes no clock; `CoreEnd::exchange` copies the snapshot's cycle
  and its two loss counts into three atomics, three stores a cycle,
  with no wait and no allocation. Dating at the moment of taking would
  be off by however long the thread was held up.
- Whatever never reached the log, dropped by the task (the snapshot's
  `events_lost` and `outcomes_lost`) or beyond the queue, is written in
  its place as `{"kind":"lost","events":…,"outcomes":…,"cycle":…}`. The
  task drops an event only while its ring is full, so the entry sits
  after everything kept before the gap.

Not chosen: dating alone, which leaves the loss; a larger ring, which
only moves it; asking eframe to keep drawing, which depends on the
window system and costs drawing while nobody looks.

**D115 (2026-12-11) — Abort, hold, and retry become Goal 11; later goals
move down one.** The user described four cases: aborting a vent should
close the vent valve; a turbo fault with RF and gas on should switch
them off; a descum step out of tolerance should pause and offer a retry
for the time left; and a tool that loads, processes, and unloads should
still unload after an aborted process. They take up the roadmap's notes
on what Stop leaves running and on what a step's time counts (D76, D110,
step 9.8). It comes before whole-tool configuration because it changes
what a behavior is, and alarms and process data will be built on it.
Whole-tool configuration, alarms, and process data become Goal 12, and
the service split and agents Goal 13. ROADMAP.md, AGENTS.md,
`docs/architecture.md`, and `docs/target-setup.md` follow the new
numbers. The goal documents of Goals 7 to 10 and D1 to D114 keep the
numbers they were written with: in them, Goals 11 and 12 mean the new
12 and 13.

**D116 (2026-12-11) — Abort runs `on_abort`; the old Stop is Halt (Goal
11).** Revises D76 and D110. A behavior can carry a second tree,
`on_abort`, and an owner's file a default for behaviors without one. A
person's stop becomes Abort and runs it; the run status is Aborting
until it ends. Halt is the Stop of D76, kept at Service for a tree or
an `on_abort` that hangs; switching to Manual halts; All off and a lost
bus halt, since outputs are off. Alternatives considered: naming
another behavior to run (`"on_abort": "gas_off"`), rejected because it
cannot read the aborted behavior's recipe and needs rules against
chains; a scope node whose cleanup runs however its body ends, rejected
for now because a halt becomes a walk over many ticks in `vc-bt`, the
largest engine change of the three; a list of safe commands per system
only, kept as the owner's default but not enough alone, since one list
does not suit every behavior.
In the behavior file (step 11.6): `on_abort` is compiled into the
behavior's tree, after the root's nodes in the same array, and counts
towards the node limit with it. The file's `on_abort` reads no recipe
parameter, since it serves behaviors with different recipes (chosen by
the user); it is checked once, so its problems name no behavior. Neither
`on_abort` nor `on_hold` may hold a `hold` or a `steps` node, also the
user's choice: they run once to bring things to rest. A tool's
`on_abort` or `on_hold` cannot run a behavior that takes a recipe. A
problem names its node from `root` or `on_abort`, through a hold's
`child` and `on_hold` (`root.children[1].on_hold.children[0]`).
In the system (step 11.7): the run statuses are Idle, Running, Held,
Aborting, Succeeded, Failed, Aborted, and Halted; the old Stopped and
`StopCause` became Halted and `HaltCause`. An abort halts the root, or
the held `hold` node with its `on_hold`, makes the state `unknown`, and
runs `on_abort` from the next tick (`Run::start_at`). The snapshot keeps
why it failed (`failure`) apart from where `on_abort` failed
(`abort_failure`). An abort of a behavior with no `on_abort` halts it,
with the cause `abort`; a failure, a fault, or a trip with none fails
it as before. Halt ends a behavior that is Running, Held, or Aborting.
Until step 11.8 an Abort of the tool's behavior halts it, and until
step 11.9 Abort and Retry share Halt's registry id.

**D117 (2026-12-11) — A failure, a device fault, and a trip abort, or
hold (Goal 11).** Revises D76 and D94. Each of them ran no action
before; now each runs `on_abort`, and the behavior ends Failed after
it, unless a `hold` node is running, which catches it (D118). The
device files already make flow, pressure, and RF power out of tolerance
a device fault, so no new condition is needed. A trip holds as a fault
does, chosen by the user over always aborting: "RF on needs the
pressure in a window, else RF off" is a trip, and it is the descum
case. Because a trip follows the level of its conditions (D92), Retry
is refused while the conditions are still lost, and that refusal does
not count as a retry. `"on_device_fault": "ignore"` is unchanged.
In the system (step 11.7): only a Running root reacts to a fault or a
trip; while Held or Aborting they change nothing but the state. A
Retry is refused while an interlock that tripped during the run has its
conditions lost. The system keeps those trips itself, since a device's
own tripped bits are cleared by the next command it takes, which may
be `on_hold`'s; an interlock that has lost its conditions without
tripping, such as a gate valve already shut in a vented chamber,
refuses nothing.

**D118 (2026-12-11) — The `hold` node, a retry limit, and the `all`
node (Goal 11).** Revises D73, which had no retry. `hold` has a child,
an `on_hold` tree, and `max_retries`. On a failure, fault, or trip
under it, it halts its child, runs `on_hold`, and the owner is Held
until a person answers Retry or Abort; there is no timeout. Retry sends
Reset to the system's faulted devices and runs the child again. The
user asked for the limit to be in the behavior, having seen operators
break hardware with dozens of retries: it is required, and counted for
the node over the whole run, not per step, so a 20-step recipe does not
allow 20 times as many. A `hold` cannot be inside a `parallel` or
another `hold`. `on_abort` and `on_hold` must go on when part of them
fails, so `all` runs every child and fails at the end if one did, and
a `command` node in them passes over a device that is in Fault, whose
own `on_fault` has acted. Alternatives considered: hold built into the
`steps` node, rejected because a pump-down that times out wants it too;
a full Holding, Held, Unholding state model with handlers per behavior,
rejected as more than the cases need.
In the engine (step 11.5): a `hold` node's child is the next node and
its `on_hold` the child's next sibling. A failure of the child starts
`on_hold` in the same tick; a fault or trip reaches the node through
`Run::catch`, which halts the child and starts `on_hold` on the next
tick, and changes nothing while `on_hold` runs or the node waits.
`on_hold` failing fails the whole run, whatever is above the node (a
selector does not try its next child, an invert does not turn it
round). Retry is also refused while `on_hold` is still running, and
that refusal, like the others, does not count. `max_retries` is at
most 100 (`MAX_RETRIES`), checked when the tree is built, as are a
`hold` in a `parallel` and in another `hold`.
In the system (step 11.7): the run is Held from the moment the node
catches something, while `on_hold` runs too; the snapshot's `held` says
whether `on_hold` has ended (Retry possible), what was caught, the
retries left, and the time the child's counting wait had counted. The
state becomes `unknown` when it is caught, and a `set_state` in
`on_hold` stands. Retry sends Reset to each device of the system that
is in Fault and has a Reset, and the child starts again on the tick
after, once the devices have taken it. In `on_abort` and `on_hold` a
`command` node sends nothing to a device in Fault and does not wait for
its `until`.
In the behavior file (step 11.6): `"kind": "hold"` with `max_retries`
(required), `child`, and `on_hold`, each one node; the file's check
refuses a `hold` in a `parallel`, in another `hold`, and in `on_abort`
before the engine would.

**D119 (2026-12-11) — A `wait` can count only while conditions hold
(Goal 11).** Settles the roadmap's note of 2026-12-02. With `while` a
`wait` counts the cycles in which its conditions hold and fails when
they have been lost for `grace_ms`. Its count survives a retry of the
`hold` node around it, which is how a retried step runs for the time
that was left. A step's time on the screens and in the log is this
count, replacing the rule of step 9.8. A `timed` node was the other
option on the roadmap; one key on `wait` is less.
In the engine (step 11.5): a tick in which the conditions hold counts
the time since the wait's last tick, so a gap counts when the tick
that ends it finds the conditions held; the time a node waits Held is
never ticked, so never counted. It fails on the tick its conditions
have been lost for `grace_ms`, so with 0 on the first tick they are
not held. Its count is cleared when it succeeds, when its `steps` node
moves to the next step, and when the run starts again; `Run::waited`
gives it to the screens.
In the behavior file (step 11.6): `while` takes the same conditions as
`check`; `grace_ms` is a number, not a parameter, 0 or at least one
cycle, and applies only with `while`.

**D120 (2026-12-11) — After an abort the system stays in Behavior, and
a state set by `on_abort` stands (Goal 11).** Chosen by the user.
Revises D74, where a failure or a stop left `unknown`. The state still
goes to `unknown` when the failure, fault, trip, or halt happens; a
`set_state` in `on_abort` or `on_hold` after it stands when the
behavior has ended, and a failed `on_abort` ends `unknown`. The tool
reads system states only (D74), so this is how its tree knows a process
was aborted and brought to rest. D75 is unchanged: All off and a lost
bus still put every system in Manual.

**D121 (2026-12-11) — Abort run and abort process (Goal 11).** The user
wants both. An abort of the tool's behavior aborts the system behavior
it started, waits for that `on_abort`, then runs its own. An abort of
the system's behavior alone fails the tool's `run` node once the
system's `on_abort` has ended, and the tool's tree goes on or not:
selector(run process, check the chamber is `process_aborted`), then the
unload. Which of the two an operator has is the run screen's (D109): a
button for the tool's behavior, and a button for the system's if the
Admin put one there.
In the tool (step 11.8): an abort of the tool halts its run, which
aborts each system behavior a `run` node started (cause `tool`), and
waits until none of them is running, held, or aborting before its own
`on_abort`. With no `on_abort` it still waits, then ends Aborted, so it
is not started again while a chamber is still coming to rest (the
user's choice). Its tree halting a `run` node by itself, as a
`parallel` does when a sibling fails, aborts that system behavior too.
A Halt of the tool halts the system behaviors it started, during that
wait as well. A failure of the tool's root runs its `on_abort` the same
way, after the wait; with none it fails at once, as before. The tool's
`hold` catches a `run` node that fails, as after an abort of the
process alone, and its Retry starts the child again; it has no devices
to reset. In a system and in the tool, a state `on_hold` sets in the
tick the child fails in stands: the state is made `unknown` before
`on_hold`, not after it.

**D122 (2026-12-11) — `"interruptible": false` (Goal 11).** The user
asked for a flag per behavior for one that must not be interrupted at
all, such as a transfer. Abort is refused for everyone while it runs,
and for the tool's behavior while it runs such a child. A fault, a
trip, and a failure still end it through `on_abort`, and Abort is
accepted while it is Held. Halt and switching to Manual, at Service,
and All off still work, confirmed by the user: they are the way out of
a tree that hangs. A level per behavior in `access.toml` was the other
reading ("who may abort"); the user meant this one. An abort that waits
for the behavior to end was left out as more state to show and test.
In the behavior file (step 11.6): a key of the behavior, `true` when
left out, in tool and system files alike; it reaches the cyclic task
as `Behavior::interruptible`.
In the system (step 11.7): an abort by the tool is refused like a
person's.
In the tool (step 11.8): when the tool's tree halts a `run` node whose
system behavior cannot be interrupted, that behavior runs on to its
end, and an aborting tool waits for it (the user's choice).

**D123 (2026-12-11) — Commands and levels for abort, retry, and halt
(Goal 11).** Revises D77 and D109. `behavior.abort`, `behavior.retry`,
and `behavior.halt` (the old `behavior.stop`) at Service. `run.abort`
and `run.retry` at Operator replace `run.stop`, with the check of D109
that the behavior is on the saved run screen. There is no `run.halt`.
In `access.toml` they are set for a system or in `[commands]`, as stop
was; a file that still names `behavior.stop` or `run.stop` stops
startup and names the new ids, so that abort is never left at a level
nobody chose.
In the gateway (step 11.9): the gateway refuses what the task would,
from the snapshot: an abort while aborting, of a behavior that cannot
be interrupted, or of the tool while a system behavior it started
cannot be; a retry when nothing is held, while `on_hold` runs, with no
retries left, and while a trip of the run is lost, then with the
interlock's reason. For that the snapshot gains `retry_blocked` (a
cycle behind the task's own check) and `from_tool`, and a behavior's
description `interruptible` and `has_on_abort`. A Halt from the Run
tab is no `run` command: it is checked as `behavior.halt`. The log's
`stopped` is now `halted`, with the cause `halt`; `held` carries the
node where the child failed, why, the step from 1, `counted_ms`, and
`retries_left`; `retried` carries `retry` and `max_retries`.

**D124 (2026-12-11) — A basic throttle valve, on the MKS 153E's analog
interface (Goal 11).** The descum case needs pressure control, and the
user asked for a basic device in this goal to test with, built on the
153E. Kind `throttle_valve`: the valve closes its own loop; VacuumCore
writes a pressure set point (0 to 10 V, a share of the transducer's
full scale), reads pressure and position, drives the manual open and
close lines, and reads the two limit switches. The interface has no
alarm output, so travel timeout, settle timeout, and pressure deviation
are VacuumCore's own faults, with the MFC's tolerance keys. Position
control and everything that needs RS-232 are left out. It has no trip
command: open and close both drive an output on (D95). From MKS's
public manual and pin-out sheet; the polarity of the command lines,
what the valve does with every output off, and which line wins are
checked at the bench in step 11.3.

Settled with the user in step 11.2: a state **Idle**, every output off
and the valve left to itself, where it starts and where Reset and All
off leave it (All off leaves a fault for Reset); the tolerance a share
of the set point with a floor (`tolerance_pct`, `min_tolerance`), as
the RF generator's, since a share of full
scale is as large as a low set point; `apc.open`, `apc.close`, and
`apc.set_pressure` all interlockable, with `open`, `closed`, and
`controlling` its condition states; and a **set point of 0 accepted
and opening the valve**, for processes below what the valve and
transducer can regulate, the transducer perhaps reading slightly
negative. My choices: at 0 the open line is driven as well as 0 V, so
the valve opens whatever its own loop does, and Settling ends at the
open limit switch (within the travel timeout), so a recipe step at 0
still reaches `controlling`, which has no deviation there; both limit
switches made past `input_filter_ms` is a fault; open or close asked
again on the way does not restart the travel time; position is a
reading in % (`Reading::unit`), the one reading not in its device's
unit. The device's unit is the pressure unit its set point and
pressure are scaled in, Torr unscaled, as an MFC's comes from its
scale: the user asked for the set point in mTorr, as the pressure is
shown, and the demo scales both in mTorr. The simulator models the 153E
in volts, closing its own loop on
the chamber's pressure; with both lines on it holds, a guess until the
bench says which line wins. No icon in the user's set; the user asked
for a square with a vane through it, across the flow shut and along it
open, turned by the share open in between: it follows the position
reading (one sine and cosine a frame), and the state when there is
none.

**D125 (2026-12-11) — The Manual canvas scales as a whole.** Until now a
device icon was its theme size (48 pt, a gauge 32) and shrank only below
2.5 cells, while positions followed the cell, so a smaller window drew
the icons closer together rather than smaller; the user, looking at the
throttle valve's place in the pumping stack, asked for the drawing to
scale as one. Every size on the canvas is now its token times
`cell × 1.75 / size.device_icon`: a device icon is 1.75 cells wide at
any window size, and gauges, interlock badges, the spaces beside an
icon, and the names, readings, and shape labels follow. Text is rounded
to whole points, so a resize renders only a few font sizes into egui's
glyph cache, and is never smaller than `font.small`. Line widths keep
their tokens, so lines stay visible when small. The cost is that one
multiplication per size; the glyph cache fills once per size while a
window is resized. Nothing of it reaches the cyclic task. The Run tab's
grid, which scrolls below its smallest cell (D111), is unchanged.

**D126 (2026-12-12) — Abort, hold, and retry on the screens (Goal 11,
step 11.10).** Settled with the user: while its behavior is held a Run
tab button is Retry above Abort, each half its height, so a button's
smallest size grows from 3 × 1 cells to 3 × 2, and a recipe selector's
from 5 × 2 to 5 × 4 (16 × 4 with its asked values beside it), its
button under its list holding the two the same way. A saved screen with
a smaller object is refused with the new minimum, as any too-small
object is (D107); every shipped screen fits. Each of Start, Abort, and
Retry asks first on a flag of its own, `confirm` (as before),
`confirm_abort`, and `confirm_retry`, each a tick box in the edit
panel. Chosen here: while its behavior runs a button is "Abort …",
greyed with the gateway's reason for one that cannot be interrupted;
while `on_abort` runs it is a greyed "Aborting …"; while held, why it
is held, the retries left, and the time counted are on hover and on the
status line. One text says it everywhere (`vc_gateway::log::run_detail`):
the status line, the Manual tab, the Behaviors tab's header, and
`vc-bench`'s rows. Four colour tokens, `behavior.held`,
`behavior.aborting`, `behavior.aborted`, and `behavior.halted`, each
checked for 4.5:1 on every panel; held is `warning.text` in the dark
theme and a darker amber in the light one, where `warning.text` misses
on `panel.sunken`. A run status has a mark of its own beside its word
(two bars held, a filled square aborting, an open square aborted, a bar
halted), so it does not rest on colour. On the Behaviors tab an
`on_hold` is drawn on its hold's row, to the right, on a dashed line
captioned `on_hold`, the hold centred over its child alone; `on_abort`
is drawn in rows of its own under the root tree, captioned. The editor
addresses nodes by `vc_config::NodePath`, so a hold's `child` and
`on_hold` and the behavior's `on_abort` are edited like any tree: a
hold added from the palette has one retry and an `on_hold` that
succeeds, and the first node added to it is its child; wrapping a node
in a hold makes it the child; neither `hold` nor `steps` is offered in
an `on_abort` or an `on_hold` (D118); Add and Remove `on_abort`, and
"Can be interrupted", are in the behavior's properties; a `wait` gains
"Count only while" with its conditions and a grace. The header has
Start, Abort, Retry, and Halt, each at its level; `vc-bench` has Abort,
Retry, and Halt on a system's row in place of Stop. Asked for by the
user on seeing it: with no device selected, the Manual tab's right side,
where a device's tray goes, is the system's: its title, the Manual and
Behavior buttons, its state, Start, Abort, Retry, and Halt of the
behavior picked, what it runs (as the line above the canvas said), and
the list of its behaviors to pick from, as on the Behaviors tab and
sharing its pick. A start on a recipe opens the Behaviors tab's recipe
picker. The line above the canvas with the mode and state is shown only
while a device is selected, so they are on screen once (the user's
choices).

**D127 (2026-12-12) — The demo tool's abort, hold, and retry (Goal 11,
step 11.11).** As the design has it: `chamber.vent`'s `on_abort` closes
the vent valve; `chamber.pump_down` cannot be interrupted, so neither
can `tool.prepare` and `tool.run_recipe` while they run it; and
`chamber.process` holds each step (`max_retries` 3) and has an
`on_abort` that ends in `process_aborted`. Chosen here: the step sets
the flows, then the pressure (a new step parameter, `pressure`, 5 to
500 mTorr, default 20), then the power and RF, and counts its time only
while both flows and the throttle valve are `controlling`, riding out
2 s of their loss; an RF fault is caught by the hold as a fault. The
`on_hold` and the `on_abort` are `all` nodes, so RF off, the flows, and
the throttle valve are each tried whatever the others do; in `on_abort`
the gas valves close after the flows in one branch of it, and
`process_aborted` is set only when all of it succeeded. A normal end now
opens the throttle valve too. The O2 flow's limit is 50 sccm, the MFC's
full scale. `tool.run_recipe` reads `process_aborted` in a selector and
then runs `chamber.gas_off` in place of an unload. The descum recipe is
a 5 s purge and 60 s of 50 sccm O2 at 10 mTorr and 500 W; oxide etch
runs at 20 mTorr. To show a step's time done across a retry, the
snapshot gains `OwnerStatus::counted`, what the run's counting wait has
counted (`Run::counted`), which the screens read in place of the time
since the wait started.

**D128 (2026-12-12) — A tool's button answers the hold of the process
it started (Goal 11, step 11.13).** Revises D110 and D123. Found at the
screen: the demo's run screen has buttons for the tool's behaviors
only, and while `tool.run_recipe` ran a held `chamber.process` its
button offered only an Abort of the whole run, so an Operator could not
retry the step from the Run tab. Chosen by the user: while a system
behavior that the tool's running behavior started is Held, the tool's
button shows that behavior's Retry above its Abort, and that Abort
aborts the process alone, so the tool's tree goes on to unload (D121).
The gateway lets `run.retry` and `run.abort` of such a behavior through
as if it were on the screen, only while it is held and only while the
tool behavior running is; the level is still that of the system's
`run.retry` and `run.abort`, and the log names the system behavior. The
other choices were an Abort of the whole run under the Retry, which on
the demo would not unload, and leaving it to the Admin to add a recipe
button for `chamber.process`.

**D129 (2026-12-12) — An Abort, a Retry, or a Halt names the behavior
it acts on (Goal 11, step 11.13).** Found on the bench: the cyclic task
and the gateway acted on the owner's running behavior whatever behavior
the command named, so while `bench.hold_cycle` was held, the Behaviors
tab's Retry of the selected `bench.exercise` was enabled, retried
`hold_cycle`, and was logged as a retry of `exercise`. Now both refuse
one that names any other behavior than the one running, held, or
aborting, with `RejectReason::NotRunning` in the task and "not running"
in the gateway, so the Behaviors tab greys those buttons. All off,
switching to Manual, and a lost bus halt through their own commands and
are unchanged. The user asked for the fix.

**D130 (2026-12-13) — Process data is Goal 12; future goals have no
number until one is current.** Revises D115. The user: add process data
logging next, a log of setpoints and readbacks for each run and a chart
to compare a run with earlier ones, because finding what differs
between a good run and a bad one is the first thing the tool is asked
once it runs recipes. Whole-tool configuration, alarms, and the service
split, which D115 numbered 12 and 13, are listed in ROADMAP.md as
future goals without numbers, so that placing a goal before them no
longer renumbers them; the user asked for that. AGENTS.md,
`docs/architecture.md`, `docs/target-setup.md`, and Q4 say "the service
split" and "a future goal" where they said Goal 12 or 13. The goal
documents of Goals 1 to 10 and D1 to D129 keep what they were written
with, as D115 ruled: in them, Goal 12 means process data where it says
process data, and a future goal otherwise, and Goal 13 means the
service split. The Goal 11 document's note on alarm history, its one
forward reference that changed meaning, says "a future goal". Six code
comments still name Goals 12 and 13; step 12.13 changes them.

**D131 (2026-12-13) — A file per run, in VacuumCore's own format, a
folder per system (Goal 12).** The user's first thought, and chosen by
the user from five options. A chamber with about 30 logged values is
132 bytes a row: at 10 rows a second for ten hours of every day, 48 MB
a day and 17 GB a year, so size does not decide. A file per run is
append-only, loses at most its last rows in a crash, is copied or
deleted one run at a time, and needs no dependency. Against: it needs a
reader of ours, which CSV export answers (D140). The others: CSV or
JSON lines per run (2 to 3 times the size, slow to read ten of for a
chart); SQLite (a C dependency, and one damaged file holds every run);
Parquet (a large dependency, written when the run ends, so a crash
loses the run); a time-series database (a second service on every
tool). Files are `<runs dir>/<system>/<year>/<month>/<run id>.vcrun`;
the runs directory is `/var/lib/vacuumcore/runs` on the target, under
the data directory with the simulator, or `--runs-dir`. A run's id is
its local start time, system, and behavior, and the command log's start
entry carries it.

**D132 (2026-12-13) — Run files are not compressed (Goal 12).** The
user asked whether a delta compression would make sense. Not now: a
decade at the default period fits a 256 GB disk as it is; an XOR delta
makes a constant setpoint nearly free and does much less for a readback
with noise; and recording only changes loses data and makes runs
harder to line up, which is what the log is for. The header's
`encoding` key is `"raw"`, so a later release can compress finished
files and read old ones. Step 12.12 measures a general compressor on
bench files for that later decision.
Step 12.12: on 58 minutes of bench runs (three entries at 100 ms,
1.1 MB an hour), gzip -6 takes a file to a seventh, zstd -19 to a
tenth, xz -6 to a twelfth. The bench's loopback flow and constant gauge
make that an upper bound. Still not compressed in this goal; worth a
later release, with no change to the format.

**D133 (2026-12-13) — The log shape is a key of the behavior, and its
entries are variables (Goal 12).** The user's first idea was a log
shape on the `steps` node. Chosen by the user instead: `log` on the
behavior, beside `recipe`, recorded from the behavior's start to its
end. The wait for base pressure before the steps and the way down in
`on_abort` after them are then in the run, and a behavior with no
recipe can log (a pump-down's pressure against time); the step column
is empty outside the steps. An entry is a variable, `device.reading`,
as the run screen's table names them (D112), of the behavior's own
system (D74); a tool behavior has no log. A setpoint entry is what the
device was told, so a hold taking the flows to zero shows; what the
recipe asked for is constant in a step and is in the file's header
(D101). The shape is written by hand, with a helper that adds the
readings of every device the recipe is bound to, since reflected
power, a valve's position, and a gauge belong to no parameter. At most
64 entries, so a row has a fixed size. Readings only: a device state as
a trace is left for later. Saved with the behavior, at Admin. Step 12.11:
the Behaviors tab edits it in a system behavior's properties; the
helper adds the readings of every device the behavior commands, which
takes in those its recipe sets.

**D134 (2026-12-13) — When a row is written: two periods and the edges
(Goal 12).** `period_ms`, 100 by default (the user: 10 a second is
plenty for most applications), a whole number of cycles from one cycle
to 60 s. A row is also written in any cycle where the step, the run
status, or the retry count changes, and in the last cycle, so a step's
edge is exact at any period. While Held with `on_hold` ended, the
period is `held_period_ms`: a hold has no timeout (D118), and at 100 ms
one left over a weekend writes a few hundred MB of a chamber at rest.
Proposed as a fixed 1 s; the user made it a setting of the shape, 1 s
by default, with the limits of `period_ms`. It may be shorter than the
sample period, and nothing is changed silently. While `on_hold` still
runs, rows keep the sample period. Every row has the bus time since the
run started, so uneven spacing loses nothing. Step 12.4 added one edge: the
cycle `on_hold` ends is a row too (the row's `flags` change), so the
change to the held period is exact. Periods count cycles; a row's time
is the bus time.

**D135 (2026-12-13) — Rows leave the cyclic task on a ring of their
own, and a full disk never stops a run (Goal 12).** Snapshots reach a
client latest-only, so a recorder that polled them would skip and
repeat cycles. The task pushes a fixed-size `Copy` row on a bounded
wait-free ring when one is due; a row that does not fit is counted in
the snapshot, as an event is. The ring drain (D114) empties it whether
or not the window is drawn, and a recorder thread in `vc-gateway`
writes the files, as the command log's writer does (D57). When it
cannot write, rows wait in memory up to a bound and are then counted;
the status bar says so, the footer has `lost_rows`, the chart shows the
gap, and commands, runs, and All off go on. Nothing in control reads
process data. Nothing is deleted in this goal: below 5 GB free, a
station setting, the status bar says so. Step 12.5 settled how: the
ring drain also turns the rows and the `started` and ending events into
the recorder's messages, on its own thread, so a run the tool starts
while the screen is blank opens its file then (D114); `poll` is not
waited for. What the task does not know of a start (who asked, the
recipe and its values) the gateway hands the drain as it sends the
start, and the drain keeps it once the task's outcome says the start
was applied. The drain gives a run its id from its event's time and
puts it in the log's `started` entry. Each owner numbers its own starts
(revising step 12.4's count over every system), and the `started` event
and the run's rows carry the number, so rows are matched to their run
exactly. A recorder that closes is sent a message to stop, since the
drain still holds a way to it. Step 12.7: the free-space amount is `[process_data] warn_free_gb` in
`access.toml`, whole GB, 0 for no warning. The access file is the one
station-wide file a person sets with sudo and that is read at startup,
and it already holds `[session] idle_logout_min`, which is not about
levels either; the per-user settings file was not chosen, since the
amount is the station's, not a person's.

**D136 (2026-12-13) — The run file: a line of JSON, fixed-width rows, a
footer (Goal 12).** `VCRUN 1`, then a one-line JSON header (the run,
who started it, the recipe with its hash and every value, the steps'
names, the periods, and each column's name, title, unit, device, and
reading), then little-endian rows of 12 bytes (time, counted time,
step, status, retries, flags) and an `f32` per entry, NaN where the
device has no valid value. When the run ends, a JSON footer: how it
ended and why, retries, rows, lost rows, and each step's start,
counted time, and retries, which is the record of a step's real times
that Goals 9 and 11 left open. A file with no footer was cut short and
is read up to its last whole row. Each file carries its own columns, so
runs recorded under an older shape are still read, and runs are matched
by column name. `head -2` shows the header without any tool of ours.
Step 12.5: the header's `started` has the local time and the cycle of
the `started` event, which the drain has, in place of the bus time.
Each index line has `"line": "start"` or `"end"`; a file that would
take a name already on disk takes `-2`, and its index lines name it.

**D137 (2026-12-13) — Runs are found through an index per month that
the files can rebuild (Goal 12).** The user: runs are selected by
filters such as the recipe's name. `index.jsonl` in each month's folder
has a line when a run starts and one when it ends; the list reads the
months in its date range and filters by system, behavior, recipe, date,
how the run ended, and whether it had retries. The run files are the
record: an index that is missing or does not parse is written again
from its folder. A run on a recipe whose file has changed since is
marked, by its hash. A running behavior's run is listed and drawn up to
its last flushed row, with Refresh; a chart that follows live is left
out. Reading is through the gateway, off the UI thread, and open to
everyone (D61). Step 12.6: the gateway hands out a reader, `Runs`,
cheap to clone and reading only files, with `list(filter)` and
`read(id)`, so a screen calls it on a thread of its own; `RunSummary`,
`RunFilter`, and `RunEnd` are in `vc-api`, and a run as read stays in
`vc-gateway` (`run_file::RunFile`), since its recipe values are JSON.
An index start line has `"format"`, so a run in a format this release
cannot read is listed as unreadable without opening its file; a file
that cannot be read when an index is written again gets a start line
from its name. An index with a run still being recorded is not
written again. Step 12.7: the subtab reads the list for its dates only, and
filters the rest on screen, so the system, behavior, and recipe choices
are those of the runs in range; it reads again every 5 s while shown,
when a run ends, and on Refresh. A selected run stays selected when a
filter hides it.

**D138 (2026-12-13) — The chart: a pane per unit, up to 12 runs, lined
up by step (Goal 12).** The user asked for a line chart with axes
scaled automatically or by hand, a tray on the right to show or hide
each entry of the log shape, and a way to pick the run. Chosen by the
user: one pane per unit sharing an X axis, since 500 W and 10 mTorr on
one axis flatten the smaller, to be tried first, with one pane and
scaled lines as the other choice if it does not read well; runs lined
up by step by default, each part of the run starting at the same X for
every run, with a switch to time since the start, since settling takes
a different time in every run; and several runs at once, not two (the
pressure readback of ten runs to see how consistent the response is).
Proposed and accepted: at most 12 runs, a thirteenth refused with the
reason; a colour per entry with one run and per run with several, with
a switch; setpoints dashed; each pane's Y axis linear or logarithmic;
step edges drawn, and the time Held shaded. A line is drawn from the
minimum and maximum of each pixel column.
Step 12.9: a gap where rows are missing is a break, not a straight
span: a span draws values that were never measured, and a break reads
at a glance; under the pointer, the tray says "no rows" in a gap. Lined
up by step, a run's line also breaks where its part ends, so a run that
finished a step sooner than the longest stops there. The time Held and
the retries are drawn only with one run shown, as several runs' would
cover the chart; with several lined up by time, no step edges are
drawn, as each run's are elsewhere.
Step 12.12, from the bench's repeating `flow_steps` runs: the parts
lined up are in the order the runs went through them, not sorted by
step number, which put every first step of a repeating behavior before
every second; a part no earlier run had goes after the part the run was
in before it. A run with no steps, such as a pump-down, takes no part
of the line-up and is drawn on its own seconds from 0 (Q8, closed): its
length no longer pushes every other run's steps along. A step edge is
drawn where a step starts and where the steps end, not at the row with
no step a repeating behavior writes between rounds. The step edges and
names can be turned off in the tray, and at most three rows of names
are drawn, a name that needs a fourth left for zooming in. A drag with
Ctrl held moves along time. Each line is drawn as a line: `egui_plot`'s
own band for a dense line overshot where a value stepped, drawing
spikes the data did not have.
Step 12.14, a 36-minute run at a row every 10 ms: with the whole run in
view a frame took 98 ms lined up by step and 14 ms by time, as each of
2 200 step edges was a plot item in each pane and the line broke at
every part, each piece kept whole. Now the edges in view are drawn
unless they would be closer than 4 pixels, a line lined up breaks only
where the next part is moved by a different amount (one run alone,
never), each piece is cut to the columns it covers, and a piece out of
view is not drawn but for each line's first and last, which keep the
automatic bounds on the whole run: 0.6 ms a frame either way.
After 0.12.0 (2026-12-14), an hour at a row every 10 ms with 11 lines,
timed in a test with no screen, on lines with noise: with the whole run
in view a frame took 70 ms, as every line was cut from every row in
view on every frame, and the window is drawn at display rate; and the
run took about 160 frames to come into view, as `egui_plot` fits an
automatic axis to the points it is given, which were those in view and
one either side. Now the points a piece was cut to are kept, and it is
cut again only when its view, its columns, or the pane's scale changes;
and the automatic time axis is given the first and the last time of the
runs drawn, so a run is whole on its first frame and a piece out of
view is not drawn at all, the first and the last included: 2.2 ms a
frame. A drag or a zoom still cuts each line from the rows in view on
every frame it moves.

**D139 (2026-12-13) — The chart is drawn with `egui_plot` (Goal 12).**
A new dependency, at the release that goes with the workspace's egui.
It has the axes, zooming, and linked panes the chart needs, and
writing them is not this project's work. Its colours and sizes are set
from theme tokens (D30), twelve series colours among them; if it cannot
keep the theme rules, step 12.8 says so before the chart is built on
it. Step 12.8: 0.38, the release for egui 0.37. It keeps the rules: it
draws on egui's visuals, which the theme sets, and the chart gives it
its grid, cursor, and line colours from tokens. The series colours are
`chart.series_1` to `chart.series_12`, held to 3:1 on `panel.sunken`,
the plot's background, as graphics rather than text. A logarithmic pane
draws `log10` of the value with its decades labelled, since `egui_plot`
has no logarithmic axis.

**D140 (2026-12-13) — CSV export, and the recipe values that differ
(Goal 12).** The user wants CSV. `run_data.export`, at Operator, writes
`<run id>.csv`, one row per sample with each column named with its
unit, and `<run id>.json`, the header and footer. With more than one
run selected, a table lists each recipe value that is not the same in
all of them, from the headers alone: often the answer to what is
different, before a line is looked at. Step 12.6: in the CSV a step is
numbered from 1, as in the command log, and a cell outside the steps is
empty; the export is logged with the folder it wrote to. Step 12.10:
Export in the tray writes every selected run into a folder asked for
with the system's dialog, as theme export asks for its file, opening on
the folder last used.

**D141 (2026-12-14) — System settings and check results are Goal 13;
settings are declared with a system's behaviors and valued apart
(Goal 13).** The user described two checks, a chamber's leak-up rate
and an MFC's flow by rate of rise, and wants their numbers kept and
watched over months; the values they share, a chamber's volume and the
base it is pumped to, are settings of the system that an Engineer edits
on a screen without opening a behavior. Goal 13 takes both; whole-tool
configuration, alarms, retention, and the service split stay future
goals without numbers (D130). A setting is declared in its system's
behavior file, beside `states`, with a name, title, type (`float` or
`time`), unit, range, and default, saved at Admin with the behaviors,
because what a setting is belongs to the tool's definition. At most 32
for a system; `tool.json` has none. A tree reads one as
`{ "setting": … }` wherever it reads `{ "param": … }` of that type, and
in `on_abort` and `on_hold` too; it is checked as a recipe parameter is,
against the range of every place it is bound to. Values are in
`settings.json`, beside the behaviors directory, one file for every
system, written only by the gateway's `settings.save` (target a system,
Engineer by default, the user's choice). A missing value is the
default; a value out of range, an unknown name, or an unknown key stops
startup with the system and the name, and nothing is clamped (D99).
A run file's header lists every setting of its system with its value.
In the demo, `chamber.pump_down` reads `crossover_pressure` where it had
0.05, and `chamber.process` keeps `base_pressure` as a recipe value, so
a recipe may ask for its own. Not chosen: settings in the device file,
which describes hardware; values in the behavior file, which would put
an Engineer's edit under Admin's file.

**D142 (2026-12-14) — A setting never changes under a run (Goal 13).**
`settings.save` is refused while a behavior of that system is Running,
Held, or Aborting, as a behavior load is, with the reason. In the
cyclic task a system's settings are a fixed array of 32 numbers that
arrives on the load ring; reading one in a tick is an index, and
nothing allocates. The log entry names each setting that changed with
its old and new value. Not chosen: applying at the next start, which
leaves a saved value that is not yet in force with nothing on screen
to say so. Step 13.9 added: the task starts each system at its
settings' defaults, from the behavior files, so a system reads a value
even before a settings file's arrive.

**D143 (2026-12-14) — A window is a named `wait` (Goal 13).** A `wait`
can carry `window`, with or without `while`. While it runs, bits 1 to 4
of the row's `flags` hold the window's number from 1, and 0 outside;
the flags already make a row an edge (D134), so a window's first and
last rows are exact at any period. A name is unique in a behavior, but
under `steps` each step has its own window of that name; at most 15 in
a behavior; none in `on_abort` or `on_hold`. The header gains
`windows`, the names in order. For a counting wait the window is the
rows where it counts and where it waits out a grace time, and a result
uses only the rows whose counted time advanced. The run file stays
format 1, since the bits were written as 0 and no 0.12 reader looks at
them; step 13.4 checks that the 0.12 reader draws such a file, and the
format becomes 2 if it does not. The window is a fixed time (the
user's choice), not the time between two pressures. The chart shades a
window and names it, as it does a hold.

**D144 (2026-12-14) — Results are a record, calculated by the recorder
when a run ends (Goal 13).** The user: nothing in control acts on a
result; it is a number with a trend. D135 stands: a run's calculated
number never fails it, refuses a start, or reaches the tool's tree. A
system behavior with a `log` can carry up to 16 `results`, each of a
variable in its log and a window: `rate`, the signed least-squares
slope, and `flow`, the flow by rate of rise. The recorder calculates
them in its own thread when the run ends, from the file's rows, in
`f64`, as a function of a header and rows with no clock and no screen,
so it is tested with files. A result under `steps` has a value for
each step. The header gains the specs with every setting and parameter
already a number; the footer and the index's end line gain the values.
All are keys a 0.12 reader ignores. Not chosen: calculating in the
cyclic task, which would cost cycle time for a number nobody waits on.

**D145 (2026-12-14) — What the checks measure, and what fails one
(Goal 13).** A leak-up rate is the slope of a least-squares line
through every row of its window, not the two ends, so one noisy sample
does not set it; the tree waits a settle time first. A flow is
`V × (dP/dt − leak) / 760 × 60 000 × (273.15 + reference) /
(273.15 + T)` in sccm: the volume a system setting, the gas
temperature a recipe value (the user's choice), and `reference_c`, the
temperature the MFC's sccm is defined at, 0 °C unless a result says
20; the two differ by 7 %. The leak-up is measured in the same run and
subtracted (the user's choice). After the fill the chamber is held
isolated with the flow at zero and the signed rate recorded (the
user's idea): falling is gas leaving past the gate, rising an MFC or
valve letting by. What fails a check while it runs is a gauge
threshold in its tree, a setting of its own (the pressure allowed at
the end of the leak-up window), so a too-high leak-up runs `on_abort`
before a gas valve opens. That threshold and the recorded rate's limit
are two settings shown side by side. A leak-up rate is a maintenance
measurement for the equipment and the process, not a safety function:
whether a gas line is tight enough for a hazardous gas is settled by
hardware and procedure.

**D146 (2026-12-14) — A result keeps its limit and its verdict (Goal
13).** The user: limits are stored with the result, and each run keeps
its verdict. A limit is a number or a setting, read when the run
starts. The record keeps the limit beside the value and a verdict: in
limit, out of limit, or no limit. A later change of the limit leaves an
old run's verdict as it was, and the trend draws the limit as it was
recorded. A verdict marks a record; it never fails a run.

**D147 (2026-12-14) — When a result has no value (Goal 13).** No value,
with the reason in words, when the run did not end Succeeded, rows were
lost inside the window, the window has fewer than 10 rows, a value in
it is NaN, or a result it subtracts has none. Never a number from part
of a window. Step 13.6 settled the details: a result reads the last
stretch of its window in its scope (the run, or the step), so a step
tried again counts the try that ended it; a row of the running behavior
outside the window ends a stretch, a held row does not. Of the stretch
it uses rows where the behavior ran, not held, and where a counting
wait's counted time moved. Rows were lost inside the window when the run
lost any and two rows from the one before the window to the one after
are further apart than the period in force and a cycle. A number the
result needs (a volume, a temperature) with no value when the run
started is no value too, and so is a run longer than the 32 MB of rows
the recorder keeps per run to calculate from. The index's end line has
each result's name, step, value, unit, expected value and error,
limits, verdict, and reason; what went into it (slope, rows, window,
volume, temperature, reference, what was subtracted) is in the footer
only.

**D148 (2026-12-14) — Results in the run list and under the chart
(Goal 13).** A run's row gains the number of its results and a mark
when one is out of limit or has no value, with a filter "out of
limit". With one run selected, a table under the chart lists each
result by step with what went into it. `run_data.export` writes the
results into the run's JSON and a `<run id>-results.csv`. The fitted
line is not drawn over the window: the chart draws what was recorded
(Goal 12); the window is shaded.

**D149 (2026-12-14) — A Results subtab draws a result against the date
(Goal 13).** A subtab of Datalog, after Process data: a system, a
behavior, a result, the value or the error in %, a date range (90 days
at first), a series for each setpoint or step, limits as lines that
step where a run recorded another, a point out of limit in the error
colour, and a run with no value as a mark on the axis. It reads the
indexes only; a month's index written again from its files (D137)
carries the results from the footers. Drawn with `egui_plot` and the
series colours of Goal 12; new theme tokens only for the limit line and
the out-of-limit point.

**D150 (2026-12-14, revised 2026-12-15) — The demo tool's checks (Goal
13).** A capacitance manometer, `g_baratron`, reads the fill and the
hold, because it reads every gas the same (the user's choice). The
bench has only 12-bit inputs, so it is a 1 Torr gauge, 0.24 mTorr a
count, not a 10 Torr one at 2.4 (the user's choice, 2026-12-15); fills
end near 0.6 Torr, with fill times per flow in the recipe. The
interlock of `mfc_ar` and `mfc_o2` becomes a pressure ceiling (the
user's choice): `mfc.set_flow` requires `g_baratron` below 0.9 Torr,
and its trip sets the flow to zero. It reads the manometer, not the
wide-range gauge, whose reading at that pressure depends on the gas
(the user's choice, 2026-12-15). It no longer requires the gate valve
open and the turbo at speed, which made a flow check impossible; RF
keeps that interlock. Equipment protection, not a safety function. A
behavior for each MFC, `flow_check_ar` and `flow_check_o2`, not one
shared tree; each recipe step is whole, with its own base, leak-up,
fill, hold, and pump-out, so pressure never adds up and each flow has
its own leak-up subtracted. Their `on_abort` sets the flow to zero,
closes the gas valve, and leaves the chamber isolated in
`check_aborted`, for `pump_down` to recover: roughing from any point of
the tree is not toward rest. The simulator's chamber gains a linear
gauge output and a gas temperature, 20 °C, and its gas line two
simulator-only faults, `delivers_pct` and `passing_sccm`, so an MFC's
error and gas letting by can be shown (2026-12-15). The leak-up and the
hold default to 10 s each, not 60 and 30 s, so a check takes minutes
(the user's choice, 2026-12-15).

**D151 (2026-12-16) — Editors are Goal 14, tool folders and files are
Goal 15, and the device and I/O editor comes after (Goals 14 and 15).**
The user wants the Behaviors tab edited as the Run tab is, an editor
for the Manual tab's drawing, a way to keep several simulated tools
apart, and the file locations shown on a real system. Editing devices
and what I/O each connects to needs a mode with the cyclic task stopped
and no live I/O, since the bus and device files are compiled into the
task at startup; the user left it out of both goals, and it joins
whole-tool configuration, which stays a future goal without a number
(D130). File organization is a goal of its own, split from Goal 14 on
the user's suggestion: it moves every file under `configs/`, which
about 30 paths in code and tests name, and the two documents stay
short. Goal 15 has its number before it is current because its design
was settled in the same conversation; the two goals touch only at the
layout file, and either can be done first. Neither goal adds to the
cyclic task. The simulated tools themselves (an evaporator, a PECVD
tool, a track coater) are later goals: each needs device kinds and a
simulator model.

**D152 (2026-12-16) — One ribbon for every editor (Goal 14).** The
ribbon rules and the edit-panel rules of D113 hold for every editor,
and the code that draws a ribbon (an entry, the row that becomes menus
when it does not fit, the Draft group, arming) moves from `run.rs` to a
module the editors share. The Run tab is drawn from it with no change a
person can see, and its screen tests pass unchanged before anything is
built on it. Two rules are widened. Rule 2: the entries of Add and Edit
are the editor's own, and Draft is the same everywhere: the problem
count, the editor's view entry (Preview or Fit), Discard, Save. Rule 9:
an Add group with more entries than fit one row may be several menus
from the start. Not chosen: a ribbon of its own for each tab, which
would let three editors drift apart.

**D153 (2026-12-16) — The Behaviors tab's ribbon and insert points
(Goal 14).** The user chose the Run tab's three groups with Add as
menus and insert points, over a palette strip beside the canvas and
over "+" handles alone. Add is three menus: Control (Sequence,
Selector, Parallel, All), Decorator (Repeat, Invert, Steps, Hold), and
Leaf (Command, or Run in the tool's trees; Wait, Wait until, Check, Set
state, Success, Failure); a kind this tree may not have is listed
greyed with the reason. Edit has Undo, Redo, Cut, Copy, Paste, Delete,
Move left, Move right, and a Wrap menu. A click on a kind arms it, and
every place it may go is drawn on the tree: before, between, and after
the children of a node that takes any number, and each empty place. A
click on a mark puts the node there, disarms, and selects it. With a
node selected the mark after its last child is the default, and Enter
places there, so a sequence is built arm, Enter, arm, Enter. One node
per arming, as on the Run tab. A dragged node and Paste use the same
marks; a node is never dropped into itself. The panel shows one thing:
the selected node's fields, or with nothing selected the behavior's
own (name, "can be interrupted", recipe shape, log shape, results, the
owner's states); every action that was a button in the panel is in the
ribbon and nowhere else. This replaces a panel that put about thirty
buttons above the selected node's fields, and a new node that could
only go last among its parent's children. Where a node is drawn is
still never saved (D78). The tree's rules stay in `editor.rs` and the
file's check; the screen draws only the places they allow.

**D154 (2026-12-16) — A layout editor on the Manual tab (Goal 14).**
The layout is read by the application only and the cyclic task never
sees it, so it is edited live, as the run screen is: icons and readings
follow the tool, a click selects and never commands, the mode switch,
the tray's commands, and the behavior buttons are not drawn, and All
off works. Edit is at `layout.save`, target the tool, Admin by default,
through the gateway, and a save is allowed while a behavior runs. The
ribbon's Add has Line, Rectangle, Text, and a Device menu of the
system's devices with no place; Edit has Undo, Redo, Duplicate, Delete,
and Rotate. A line is drawn point by point with each segment held
horizontal or vertical (the user's choice), over a pipe that routes
itself with one elbow and over lines attached to devices, which need a
new file format and a port for each device kind and are left for
later. Alt lets a segment go at any angle, which the file has always
allowed. A selected line has a handle on each vertex and one at the
middle of each segment that makes a vertex; dragging the line moves
the whole of it. A guide is drawn when a dragged vertex is level with
a neighbour, and nothing is pulled there: as in D113, nothing is
clamped or nudged, and a place that is not allowed is marked and not
applied. One selection at a time. A deleted device goes back to the
Device menu; a device with no place is a warning and does not stop a
save, as it does not stop startup. Editing a layout is not control and
is never documented as a safety function.

**D155 (2026-12-16) — The layout file is JSON, with notes (Goal 14).**
`layout.toml` becomes `layout.json`, written only by the gateway, as
`run.json` is: a file a screen saves cannot keep hand-written comments,
and every other file the gateway writes is JSON. TOML stays for the
files a person writes (the bus, the devices, access). The user asked
whether the comments help an agent that generates a layout: they do
not, since it reads the device file and not an old layout; they help
whoever edits the text next. So what they said is kept as data: a
device's place and a shape may carry a `note`, a string kept through a
save, edited in the panel, and never drawn, and the file's order is
kept through a save. The keys are otherwise those of the TOML file; an
unknown key is an error; whole cells, with no points, colours, or
sizes. The file is at `--layout`, or `layout.json` beside the behaviors
directory, where `run.json` and `settings.json` are, with the demo
tool's own until one is saved; Goal 15 gives it its place in a tool
folder. The layout files in the repository (two; first counted as
three) are converted once,
their comments becoming notes, the TOML reader is removed, and
`cargo xtask` converts a station's file: a format change of 0.14.0. A
0.13 layout file is not read, and startup names it and the converter.
Not chosen: keeping TOML and losing the comments at the first save;
reading both formats, which keeps two readers for one drawing.

**D156 (2026-12-16, revised 2026-12-17) — The light theme's neutral
colours are a warm grey (Goal 14).** The user found the light theme's background a little
too blue. Its neutral seed, `#8a929c`, is a blue-grey at an OKLCH hue
of 254, and every neutral colour takes that hue: the background was
`#f2f5f9`. The seed becomes `#93918c`, a slightly warm grey, so the
background is `#f6f5f3`, a sunken panel and a control `#dbd9d6`, the
default border `#c0bfba`, and primary text `#1b1a19`. The user chose
a plain `#909090` to start with, over half the blue, `#8e9196`, and
this warm grey; on the simulator in step 14.2 (2026-12-17) the user
tried the warm grey and kept it. (The plain grey's default border was
first written as `#d9d9d9`, which is the step below it.) Every other
token refers to the ramp and follows; the contrast rule must still pass. The dark theme keeps its
seed. The user looks at it on the target's screen before the goal is
done, and the seed is changed again there if grey reads cold or flat.

**D157 (2026-12-16) — A tool is a folder (Goal 15).** The user wants
several simulated tools kept in order. A tool is `tools/<name>/`:
`tool.toml` (format, name, title, and optionally the names of its bus
and device files and extra catalogue files), `bus.toml` with its
`[sim]` section, `devices.toml`, the layout, `run.json`, `behaviors/`,
and `recipes/`. The terminal catalogue and the themes are shared by
every tool. `--tool <name>` starts a built-in tool and `--tool
<folder>` one on disk; with none, the simulator runs `rie` and the real
bus `/etc/vacuumcore/tool` if it exists, and otherwise what 0.13 does.
Every flag of 0.13 still works and comes first, file by file, so a
station's command line starts the same. Built-in tools are compiled
in, as the demo is, from a list in `vc-config` that a test holds to
the files under `tools/`, and run on the simulator only. `configs/`
goes away: the demo tool becomes `tools/rie` (the documents go on
calling it the demo tool), the bench files `tools/bench` with a folder
for each set-up, `test-two-systems` moves as it is, and the access
example goes to `docs/examples/`; a list of every file and every
mention is read by the user before anything moves. `tool.toml` is the
folder's and `behaviors/tool.json` the tool's behaviors as an owner.
A tool is chosen at start, never changed while the application runs.
Not chosen: one flat folder of files with a prefix per tool, which is
what the bench files are today.
*Added 2026-12-18, the user's answers at step 15.2:* `bus` and
`devices` in `tool.toml` are paths relative to the folder and may name
a file outside it (`bus = "../bus.toml"`), so bench set-ups that share
a bus file keep one copy of it; not chosen: a copy in each folder,
kept in step by hand. The bench is not a built-in tool: the built-in
tools are `rie` and `test-two-systems`, the bench is a folder on disk
on the target (`--tool tools/bench/small-tool`), and the bench files
compiled in today stay only as the 0.13 default with no flags and for
tests. The three bus files that have no device file (`sccm`, `tc-j`,
`ao-hold`, one Goal 2 check each) are plain files in `tools/bench/`,
used with `--config`, not tool folders.

**D158 (2026-12-16) — What ships is apart from what a station writes
(Goal 15).** The rules of today, with "built in" read as "the tool
folder's". The bus and device files are read from the tool folder and
never written. A station's behavior file for an owner is used in place
of the tool folder's; the run screen and the layout are the tool
folder's until one is saved; settings values are the station's;
recipes are copied into an empty recipe folder at the first start;
runs and the command log are the station's; users and access are the
station's for every tool it runs. On the simulator, station data is
per tool: saved files under `tools/<name>/` in the per-user
configuration directory, runs and the command log under `tools/<name>/`
in the data directory. Until now every tool on the simulator shared
one set of folders, and two tools that both have a `chamber` would
have loaded each other's file. On the real bus a station is one tool
and nothing moves: `/var/lib/vacuumcore`, `/var/log/vacuumcore`, and
`/etc/vacuumcore/access.toml` are as in 0.13. A tool started from
flags alone keeps the 0.13 places. Files left from 0.13 on the
simulator are not moved and not read; when they exist and the tool's
own folders do not, the terminal and the Files section name both
places, and nothing is copied silently. The recipe folder chosen in
Settings is kept per tool. Not chosen: copying the whole tool folder
into the station at the first start, after which an updated tool
folder would change nothing.

*Added 2026-12-19, the user's choice at step 15.8:* the Files section
and `--where` name a file left from 0.13 for as long as it is there,
saying whether the tool has its own copy; the terminal names one only
while the tool's own place does not exist, when there is something to
do about it. Not chosen: naming them on the terminal at every start,
which would repeat on every tool until the 0.13 files were deleted.

**D159 (2026-12-16) — Every location is resolved once and shown (Goal
15).** The user wants a real system to show where its files are. A
`Locations` value in `vc-host` holds every file and folder the
application reads or writes, resolved once at startup from the
arguments, the tool folder, and the saved settings; startup and the
screen read the same value, and the functions that each worked a path
out from the arguments take it from there, so a location cannot be
shown from one place and used from another. The Settings tab gains
Files: the tool's title, name, and where it came from, the version and
the backend, and a row for each location with where it is, where that
came from (a flag by name, the tool folder, built in, the station, a
setting, the default), and its state: missing, read, the number of
files, writable or not, the free space of the runs directory. A
station file that differs from the tool folder's is marked. Open to
everyone to read (D61); each row has Copy; a path is shown whole. The
recipe folder keeps the controls it has, and no other location is
changed from the screen. `--where`, in both applications, prints the
same table and exits without opening a bus.

**D160 (2026-12-17) — The Run tab's buttons are in the accent colour
(Goal 14).** Trying the light theme's warm grey on the simulator, the
user asked for the run screen's behavior buttons in the accent colour,
and kept them. A start, Abort, or Retry that can be pressed is filled
with `accent.default` (`accent.hovered`, `accent.pressed`) with
`text.on_accent`; one greyed with why stays a plain control, so a
button that cannot be pressed still reads as one. The ribbon, menus,
and windows are unchanged. The existing accent tokens are used, and no
token is added for now. Kept "for now": the user wants their look
revisited later (the roadmap's "Run tab buttons"), which may give them
tokens of their own, or tell a start from an Abort.

**D161 (2026-12-17) — A Behaviors ribbon too wide for its window
(Goal 14).** Chosen by the user on the simulator. The Behaviors tab's
ribbon has three Add menus, nine Edit
entries, and the Draft group, about 1300 points in one row: wider than
the operator's default window of 1100. Rule 9 (D113, D152) keeps it one
row, and the Add group is menus already. So when the row would not
fit with every word, the Edit group's entries are drawn as their icons
alone. Each keeps its word as its accessible name, shows it on hover,
and gives the reason it is greyed after it. Add, Wrap's menu, and the
Draft group keep their words. Not chosen: the Edit group as one more
menu, which would put Undo and Delete two clicks away, and a second
row, which rule 9 rules out.

**D162 (2026-12-18) — How the layout editor finds and checks what it
moves (Goal 14).** Proposed with step 14.9, within D154. A shape is
found by its outline: a rectangle by its four sides, a line by its
segments, a text by its words, each to a third of a cell either side.
A click inside a rectangle is a click on the canvas, so the chamber's
outline never covers the empty space a click clears the selection in;
devices are found over shapes. Every change, a drag, a key, or a typed
value, is checked by `vc_config::check_layout`, the code a save and
startup use, and refused when it would add a problem, with that problem
as the reason (D113: nothing nudged). So the draft never gains a
problem it did not open with, and the outline while dragging asks the
same question. A device with no place is not drawn in edit mode; it is
in the Device menu, and counted beside the problems as a warning. Not
chosen: a whole rectangle as its hit area, which would take every click
on the chamber's inside; checks of the editor's own beside the file's,
which would drift.

**D163 (2026-12-18) — Shift draws a segment at an angle (Goal 14).**
Found by the user on the simulator. D154 lets a line's segment go at
any angle with Alt held. On the desktop, XFCE moves a window on Alt and
a click, so the click never reaches the application and no vertex is
put down; KDE and other window managers do the same by default, and the
target may run one. So Shift frees a segment too, and is the key the
documents name; Alt still works where the window manager lets it
through. Not chosen: Alt alone, which fails on these desktops; Ctrl,
which egui and the editors use for shortcuts.

**D164 (2026-12-19) — The recipe folder is the station's, changed on
its Files row (Goal 15).** The user's choice, after the Files section
(D159) left the recipe folder's controls in a category of their own.
Since Goal 9 (D105) the chosen folder was kept in `operator.json`, the
operator screen's own settings: a fact about a station sat in one
person's home directory, `vc-bench` never read it, and the Files table
showed a location that was changed somewhere else. Now the choice is
in a station file, `station.json`, beside the behaviors directory with
the rest of the tool's station data: `{ "format": 1, "recipes_dir":
"…" }`, where an unknown key or another format stops startup naming
the file. `Locations` reads it, so `vc-operator`, `vc-bench`, and
`--where` give one answer; `--recipes` still comes first. The Recipes
category of Settings is gone: Change… on the Recipes row of Files
opens the folder's controls, at Admin as before, and a choice is
written to the station file and read at once. It is the one location
changed while the application runs, and `Locations::choose_recipes`
is the one place that does it. This changes D158's last sentence on
the recipe folder and D159's "keeps the controls it has". A recipe
folder an earlier version kept in `operator.json` is named on the
terminal while the station has no station file, never used, and
written back as it was read; nothing is copied silently (D158). The
change is not a gateway command and is not in the command log, as it
was not before. Not chosen: removing the choice and leaving
`--recipes` alone, which would put a station's recipe folder on a
command line; keeping it per tool in `operator.json`, which `vc-bench`
does not read.

**D165 (2026-12-20) — The timing criterion allows the spread between two
runs (Goal 15).** *Its third point is replaced by D216.* D82 asked that run B's maximum latency be no worse
than run A's. Since Goal 7 the runs have been made the same way: the
cyclic core on the isolated core 5, `stress-ng --cpu 5 --io 1 --vm 1
--timeout 1800` beside it, about 30 minutes each. From Goal 7 to Goal 15
there are 19 such runs. Their maximum latencies lie between 133 and 185
µs, with a mean of 152 µs and a standard deviation of 15 µs. In nine
same-day pairs, run B minus run A ranged from −27 to +30 µs (standard
deviation 18 µs). Each run's maximum is one sample of its single worst
cycle, so it moves that much between runs even when nothing differs:
Goal 8's two runs with no trip peaked at 150 and 143 µs, and `flow_steps`
alone peaked at 185 µs in 13.15 and at 138 µs in 14.12. Four times
(7.12, 12.14, 14.12, 15.10) the criterion was not met by 6 to 30 µs and
was accepted as that spread. The criterion is now:

- 0 overruns in both runs;
- each run's maximum latency under 200 µs, D49's figure, which is about
  the mean plus three standard deviations and which no run on core 5 has
  reached;
- run B's maximum no more than 35 µs above run A's, about two standard
  deviations of the difference between two runs.

A run B more than 35 µs above run A is run again with run A, on the same
day; the step passes if the second pair meets the criterion. All nine
pairs from Goal 7 to Goal 15 meet it. Pairs of 30-minute runs cannot see a
cost smaller than about 35 µs. A step that adds work to the cyclic core
also states that work's cost per cycle, as 12.14 did for a logged row
(about 0.3 µs). Not chosen: a pair of hour-long runs, which halves the
number of runs a day and does not change the spread of a single worst
cycle much; the mean or a percentile instead of the maximum, which the
timing line does not print and which is not what an overrun depends on. Accepted by the
user the same day.

**D166 (2026-12-21) — Every device kind has a built document (Goal 16).**
The user wants what a device does, is meant to do, and assumes written
in one place, the same way for every kind, and made by a command rather
than by asking an AI. `cargo xtask device-docs` builds
`docs/devices/<kind>.md` for the seven kinds and `docs/tools/<name>.md`
for each tool folder, from three layers: facts printed from the tables
the applications use, timelines recorded from the kind's own `step`, and
an authored file for what a program cannot print. The template is fixed
and in code, in a crate `vc-devdoc` that `xtask` calls. The same code
gives the same bytes: no date, clock, host, or outside path. Built files
are Markdown kept in the repository, so a change to a device shows its
change to the document in the same diff. Where the code and the intent
disagree, the document says what the code does and the finding is
listed; a fix is a change of its own. A document is not a safety case,
and says so. Not chosen: documents written by an AI from a prompt, which
differ each time and cannot be checked; documents built on demand and
not kept, which no reviewer sees change.

**D167 (2026-12-21) — A kind's lists are data the code itself reads (Goal
16).** The kinds, the kind's word in a device file, its states, its
faults, and its device-file keys with their types and defaults become
lists. A list of variants and the `match` that names them are written
once, by one macro, so a new variant does not compile until it is
listed. The device-file parser reads which keys a kind takes, a choice's
words, and every default from the key table, so a key cannot be accepted
and left out of the document, nor documented with a default the code
does not use. No file changes its meaning. Not chosen: a second list
kept for the documents and compared by a test, which is one more thing
to keep.

**D168 (2026-12-21) — Behaviour is recorded from scenarios (Goal 16).**
Chosen by the user. A scenario is a named list of inputs and commands at
given times, in the words of a device file and the registry, run through
the real `step` every 10 ms of bus time, with no bus, simulator, or
clock. It is written into the document as a timeline, a row for each
cycle in which something changed, and the state diagram is drawn from
the transitions the timelines show, with the words that an edge not
drawn is not shown, and not proved impossible. Every state, fault,
command, and `on_fault` choice of a kind is reached by a scenario, and
every kind has one for a lost bus, for All off, and, where it has
faults, for Reset. Not chosen: a diagram drawn by hand, which drifts;
scenarios through the simulator, which would document its models as well
as the device.

**D169 (2026-12-21) — Intent and assumptions are authored, checked, and
approved (Goal 16).** The user chose that an agent drafts them and the
user approves each kind's assumptions. `docs/devices/<kind>.toml` has a
line for every state, fault, key, command, and reading the facts list,
and none for one that is gone. An assumption has an id kept for good, a
source that exists (a decision, a goal, a public manual, a bench
result), and the test or scenario that checks it, or `not_checked` with
the reason, which the document shows in plain words. `cargo xtask
device-docs --approve <kind>`, run by the user and never by an agent,
writes the date and a digest of the assumptions; the check fails while
they differ. It refuses a file with any other problem, so what is approved
is whole (step 16.6). Not chosen: assumptions in the code's comments, which
nothing can require or approve.

**D170 (2026-12-21) — A sheet per tool folder (Goal 16).** Chosen by the
user. `docs/tools/<name>.md` lists a tool's devices by system with their
settings, signals, ranges, and interlocks, the devices whose interlocks
name them, and the behaviors, log shapes, and results that use them.
It is built from the tool folder alone by the code that loads it;
nothing in it is authored, and the comments of `devices.toml` stay
there. A folder outside the repository gets its sheet with `--tool` and
`--out`; nothing is written into a tool folder (D158).

**D171 (2026-12-21) — CI keeps the documents true, and a skill writes the
authored part (Goal 16).** The user chose that `cargo xtask ci` fails on
a stale or incomplete document. It runs `device-docs --check`, whose
messages name the kind or tool, the file, and what to add. The skill
`document-device`, beside add-device, is the one place an AI writes, into
the authored file and under those checks. The MFC is done first, end to
end, and read by the user before the skill is written and the other six
kinds follow, so that the template is changed once. Not chosen: a
warning, which nobody would act on.

**D172 (2026-12-22) — A fault never switches an output on, and a lost bus
switches off one that was held.** For valves and two-position devices;
found while documenting the valve (Goal 16 step 16.8), and fixed as a
change of its own.
- **Fixed:** a device already in `Fault` with its output held on kept it on
  when the bus was then lost, and drove it again when the bus came back,
  with no command. That was against D24, D33, and D70. A lost bus now
  switches the output off in every state, as for the MFC and the turbo
  pump. The first fault stays the one shown, and Reset finds the output
  off.
- **Removed:** `on_fault = "on"` (the user's choice). It differed from
  `"hold"` only when the output was off at the fault: it then moved a
  device at rest or on its way there with no command, past its interlocks,
  and a Reset could do it again. What must be open when things go wrong is
  a normally open valve, which is right on a power cut too; what must stay
  open through a bad switch is `"hold"`. With it gone, Reset switches
  nothing on, as Goal 6 says.
- A device file with `"on"` is refused by name, from 0.16.0. No tool in the
  repository had it.

**D173 (2026-12-22) — A trip switches off an output that a fault held on.**
Chosen by the user; narrows D92, which left a device in `Fault` alone
because its own fault reaction had acted. With `on_fault = "hold"` that
reaction leaves the output on, so an MFC held in a fault went on flowing
after the interlock that should stop it was lost. Found while documenting
the two-position device (Goal 16 step 16.9), and changed on its own.
- When an interlock with `on_lost` is lost and the device is in `Fault`
  with an output on, the output goes off. No command is sent, the fault
  stays until Reset, and Reset finds the output off. It is reported and
  shown as any trip (D94).
- The delay, the override, and the device's other interlocks count as for
  any trip (D92, D93). A trip never drives an output on (D95), so off is
  where every trip leads.
- It reaches every kind with `"hold"`: valve, two-position, MFC, and turbo
  pump. No tool in the repository has `"hold"` on a device with `on_lost`.
- An interlock without `on_lost` still only blocks commands, and leaves a
  held output on.

**D174 (2026-12-23) — A turbo pump begins with a rundown, and a command in
the cycle of a fault switches nothing on.** Chosen by the user. Both were
found while documenting the turbo pump (Goal 16 step 16.9), and are changed
on their own.
- **The rundown.** After a program start the pump was `stopped` in the first
  cycle, also while it still turned from the last run, so an interlock or a
  behavior that waits for `stopped` went on at once: the demo tool's `vent`
  would have opened the vent valve. It now begins `decelerating` for the
  whole `rundown_ms`, for the reason that Reset does (D46): no input says
  that it has stopped. Start is taken in the rundown, so nothing else waits.
- **The command.** With `on_fault = "hold"`, a Start in a cycle in which an
  input was invalid switched the output on and then held it on in the fault,
  against D172; an MFC did the same with its setpoint. A fault now leaves
  the output no higher than it was before that cycle, or than was asked for
  in it. `"hold"` keeps an output that was on, as before.
- Valves and two-position devices look at their inputs before the command,
  and the RF generator and the throttle valve clear their outputs in every
  fault, so none of them did this.

**D175 (2026-12-23) — RF generator: regulation goes back to forward on All
off and a lost bus, the time of reflected power is not put off, and why set
power has no interlock.** Chosen by the user. Found while documenting the
RF generator (Goal 16 step 16.9), and changed on its own.
- **Regulation.** With load regulation selected and RF off, All off and a
  lost bus left `regulation_output` on, or drove it again when the bus came
  back, against D24. A selectable regulation now goes back to forward, as
  it does on a fault and Reset (D48). RF off alone still keeps it. With
  `regulation_load_level = "off"` forward is the output on, so it is on at
  rest, by the choice of whoever wired it.
- **Reflected power.** The time of `reflected_high` started again when the
  ramp ended and at each `SetPower`, also one of the same power, so the
  fault could be put off. It now runs for as long as RF is on and reflected
  power is above the limit, as Goal 4 says. The other times that a new
  setpoint starts again are as they were.
- **Set power and interlocks: corrects D66,** which left `rf.set_power` out
  because it "only stores a setpoint". That is so only while RF is off:
  with RF on it goes to the output, so power can be raised while an
  interlock of `rf.on` that has no `on_lost` is not met. It stays out: with
  `on_lost = "rf.off"`, as the demo tool has, RF goes off when the interlock
  is lost and there is no power to raise. A tool that would keep RF on, and
  only refuse more power, would need it; none does today.

**D176 (2026-12-24) — A serial line is a port on an EL6021, with Modbus in
the cyclic task (Goal 17).** Accepted by the user. An RS-485 instrument is
reached through a terminal on the bus, and the Modbus RTU master is stepped
once a cycle, with bounded work: at most 22 bytes each way, one check, one
step of one transaction, and no allocation. An instrument type is a
catalogue file that names its registers, and its registers are signals of
the process image, so devices, interlocks, recipes, and logs need nothing
new. Several instruments share a port and are polled in turn; one that is
lost is tried once a second. An input with no good answer for 1 s (by
default) is not valid, as a terminal's faulted input is; an instrument that
does not answer never stops startup. In Goal 17: RTU only, 16-bit
registers, requests of at most 22 bytes. The E5CC is put in RAM write mode,
and every output register is sent again when it comes back. Not chosen: the
protocol in a thread outside the task, which still needs the terminal's
handshake in it; a serial port or a gateway on the host, a second I/O path
with no bus time.

**D177 (2026-12-24) — A register is not an output, and a heater is two
devices (Goal 17).** Chosen by the user. A register is what an instrument
was last told: it stands when the bus is lost, the program ends, or the line
is cut. What must be off is switched by a real output, which is a device of
its own: a heater's contactor is a two-position device on a digital output.
Stop is also sent over the line and never relied on. The two are tied by
interlocks: the contactor needs a valid temperature below a limit and opens
when it is lost; `temp.set` needs the contactor closed, and the controller
goes off when it opens. This is equipment protection, not a safety function;
over-temperature protection is hardware outside VacuumCore.

**D178 (2026-12-24) — A chiller is a kind of its own, in a later goal, and
keeps running (Goal 17).** Chosen by the user. A chiller goes on when
VacuumCore stops or restarts, and its symbol and readings are not a
heater's. Goal 17 builds none of it, but keeps room: framing belongs to the
port, and an output register may take the instrument's own value at the
start (`at_start = "adopt"`), which only the port's tests use for now.

**D179 (2026-12-24) — A port's stored settings are checked at start, not
written (Goal 17).** Chosen by the user. The older EL6021 keeps its baud
rate and data frame through a power cycle. VacuumCore reads them back before
the cyclic thread starts, and refuses to start when they differ from the bus
file, naming both values; a person sets the terminal once, with a command
the setup notes give. So a start never writes the terminal's stored memory,
and a wrong terminal is seen. Not chosen: writing only what differs, or
writing at every start as other catalogue parameters are. Added the same day, at
the user's word: half duplex is checked too, whatever the bus file says.
Without it the terminal hears its own requests, and a Modbus write, which is
answered by its own repetition, looks taken with no instrument there.

**D180 (2026-12-24) — A temperature controller kind and a temperature
condition (Goal 17).** Accepted by the user as the starting point; the
add-device skill's questions settle the details in steps 17.9 and 17.10. The
kind has a setpoint, a temperature, and run and stop: Off, Settling, At
temperature, Fault. An interlock may require `temperature_below` or
`temperature_above` of any kind with a temperature; one that is not valid
does not meet it. It is shown in a bench set-up, `tools/bench/heater`, and
not in the demo tool, which stays as it is.

**D181 (2026-12-24) — How the temperature controller behaves (Goal 17).**
Chosen by the user: `on_fault` is `off` by default, and `hold` can be
chosen; while off, the set point stays the last one given (0 °C after a
start), so an E5CC started from its own panel would heat to it, and the
contactor is what prevents that; `run_output` is required, and an optional
`alarm_input` is a fault in every state, off too, and always stops the
controller, whatever `on_fault` says. The interlock tables, as
approved: `temp.set` can be interlocked, `temp.off` and `temp.reset` never;
a condition may require `off` or `at_temperature`; `on_lost` may send
`temp.off`. `off` means told to stop, not cool: a tool that needs a cool
part asks for a temperature (`temperature_below`, step 17.10). As for the
other kinds: a new set point settles again, Reset leaves it off, and a lost
bus asks for stop whatever `on_fault` says. Smaller choices made in the
work: zero is a temperature, held to `min`, and never off; `hold` runs on
also while the temperature is unknown; an alarm that comes on in a held
fault takes that fault's place; the power (`power`,
in %) is only shown, so its input is never a fault; temperatures are in °C
only. The icon follows the infrared heater of the user's own set.

**D182 (2026-12-24) — A contactor is a kind of its own (Goal 17).** Chosen
by the user after seeing the heater's contactor on the simulator as a
`two_position` device, with a valve's icon and Actuate and Return. The kind
`contactor` has On, Off, and Reset, the states `off` and `on`, and a switch
for an icon, after the user's own set. It is the two-position device under
its own words, as the valve is. An auxiliary contact is optional: with one,
a contactor that does not close, does not open (welded), or moves by itself
is a fault; without one, on and off are assumed after `switch_ms`, and the
icon has the ring of an assumed position. The interlock tables, as
approved: `contactor.on` can be interlocked, `contactor.off` and
`contactor.reset` never; a condition may require `off` or `on`; `on_lost`
may send `contactor.off`. Made in the work: one time for both directions,
and `on_fault` is `off` with no other choice, since this is the device that
cuts the power (D177). This is the second kind of Goal 17, which was to add
one. With it, the faults of the temperature controller and the contactor
are shown in words ("no valid temperature").

**D183 (2026-12-24) — The heater's temperature limit cannot be overridden
(Goal 17).** Chosen by the user. On the bench heater the contactor's
interlock on `temperature_below` has `override = false`: with a temperature
that is too high or not known, nobody can close it, at any level. The
interlock of `temp.set` on the contactor keeps the default, which can be
overridden, since without the contactor there is no heat. As for every
interlock, this is a setting of the device file and not a rule of the kind.
It is equipment protection, not a safety function.

**D184 (2026-12-24) — What `at_start = "adopt"` does (Goal 17).** It
carries out D178, and is used only in tests. An output register with it
names an input as its `readback`, of the same type and scale. Nothing is
written to it until that input is valid; then the output takes its value
and goes on from there. Made in the work: it does so again after a lost
bus, whose safe values are not sent to it; after the instrument alone was
lost it is told the last value again, as any output is. The program's own
All off on the way out is not sent to it, so the instrument runs on. An All
off or a command from a person is sent, also when it comes before the first
answer. A device file that gives such a register to a device is refused:
every kind of today starts at rest and would say so. The kind that needs it
is the chiller's.

**D185 (2026-12-24) — The first read of an instrument goes first (Goal
17).** Chosen by the user, after the simulator showed that three healthy
E5CCs on one line let temperatures go stale, which faults a controller. The
first `[[read]]` of an instrument file is the one that matters, for the E5CC
the temperature with its status. When it has waited for half of `stale_ms`
it goes before the slower reads and the refreshes; after each round of first
reads one of those still gets its turn, the reads by which is most
overdue on the whole line, so a stop that is sent again gets
later on a full line and never ends. A new value goes before the refreshes
of every instrument; until now it could wait for another's. The default
`stale_ms` stays 1 000: the user would accept a longer one, but it is also
how long a cut line goes unnoticed before the contactor opens. Three E5CCs
fit on a line with it, and four with 2 000.

**D186 (2026-12-24) — Goal 18 is the simulated plant, in a crate of its
own.** Accepted by the user. The simulator moves from `vc-io` to `vc-sim`;
`vc-io` keeps the `IoBackend` boundary, and nothing above it changes. The
goal gives the simulator what judging behaviors under faults will need, and
judges nothing itself. It started while Goal 17's last steps wait for the
E5CC, so its last step waits too: 0.18.0 comes after 0.17.0.

**D187 (2026-12-24) — The simulator has three layers (Goal 18).** Accepted
by the user. Each cycle does actuation, then physics, then sensing. The
chamber follows where a valve is, not what its output says, so a stuck valve
and a failed switch are different faults. A valve conducts while it is off
its seat, not in proportion to its position. A valve a chamber names with no
`[[sim.actuator]]` entry gets a position with no travel time.

**D188 (2026-12-24) — A simulator fault is data (Goal 18).** Accepted by the
user. A fault is a target, a kind from one table, and at most one value;
several may be in force. A target is named as the bus file names its model,
by signal, and never by device. A fault is set and cleared while the task
runs, or at a bus time given by `@<seconds>` or `after_s`. A value out of
range is refused, never clamped. The older `--sim-` flags stay, each an entry
of the table.

**D189 (2026-12-24) — A lost bus and lost air in the simulator (Goal 18).**
Chosen by the user. `lost` is a pulled cable: the working counter is wrong,
inputs keep their last values, nothing sent arrives, and every output goes
off after 100 ms, as the terminals' watchdogs do. A terminal set to hold its
last value is not modelled. `air_lost` sends every valve to rest, those with
no `[[sim.actuator]]` entry too; the throttle valve is motor driven and stays.

**D190 (2026-12-24) — An MFC's real flow and its reading are apart (Goal
18).** Chosen by the user, from a list of the ways an MFC fails. Gas enters
the simulated chamber at the MFC's real flow; until now it followed the
reading, so a broken wire looked like a missing gas supply. Real flow:
`max_sccm`, `stuck`, `wide_open`, `leaks_sccm`, and `delivers_pct` of D150.
Reading only: `dead`, `frozen`, `offset_v`, as for a gauge. `passing_sccm`
stays a fault of the line. A slow MFC and noise are left out. So
`--sim-force` on a flow no longer changes the gas, which is the one thing an
older flag does differently.

**D191 (2026-12-24) — The way into and out of a running simulator (Goal
18).** Accepted by the user. Commands go in on a bounded wait-free ring,
taken at the start of a cycle; the plant's true values come out as a
fixed-size snapshot through a triple buffer. Nothing in control is given
either. `vc-sim` logs no fault; the window's goal decides whether the command
log does. On the demo tool the simulator stays under 10 µs a cycle, and the
task with it above 1,000 times real time. What a fault shows about the tool
is listed as a finding, and a fix is its own change.

**D192 (2026-12-24) — Goal 19 is the RF auto match, on analog and digital
lines.** Chosen by the user, after reading the manuals of matches by ENI,
RFPP, Seren, and Advanced Energy. One kind for a match that tunes by its own
magnitude and phase loop; VacuumCore closes none. Its two set position
outputs are optional as a pair: with them it holds at the positions it is
given, as an ENI MW-5D or an RFPP AMN PS-2A does, and without them where it
is, as an AE Navio. Raise and lower contacts are not driven: that would be a
loop on a position, through relays held to one change a second. Serial and
fieldbus matches are not in it.

**D193 (2026-12-24) — A match is told to hold, not to tune (Goal 19).**
Accepted by the user. The digital output is `hold`, off for auto. The
manuals that say what an open mode line does say that the match tunes, so
off, which is where a fault, All off, a lost bus, and a crash leave an
output, is a match left to itself. The draft had it the other way round.
Whether an RFPP PS-2A set to REM does the same is not stated and is checked
on a real one. The line is switched by a relay contact, never by 24 V.

**D194 (2026-12-24) — A match's magnitude and phase errors are readings only
(Goal 19).** Accepted by the user. They are optional, shown, and logged; no
state, fault, or interlock uses them. They are zero with RF off and grow
with RF power, so a small one does not say that the match is tuned. That is
judged where reflected power is read, by the generator.

**D195 (2026-12-24) — What the match kind does (Goal 19).** Accepted by the
user, row by row in the goal document. `rf_match` starts in `auto` and has
`auto`, `moving`, `holding`, and `fault`. `ready`, which is `auto` or
`holding`, is a word for conditions only, since a condition names one state
and a strike goes from one to the other with RF on. Every fault lets go;
there is no `on_fault`. The set position outputs keep their values in auto,
so that letting go does not pull a capacitor towards 0, and are 0 after a
fault, All off, and a lost bus. Motors that run are shown and are no fault.
In the demo a step starts in `auto` or with a `strike`, and `rf.on` requires
`ready`, with `rf.off` when it is lost.

**D196 (2026-12-24) — A match's icon is green in auto and has a colour of its
own while it holds (Goal 19).** Asked for by the user. Auto is where a match
works, so it has the fill that on has elsewhere, `viewport.device.active`,
also with RF off. Held, it has the new `viewport.device.manual`, from the
accent. The capacitors are drawn in the inactive fill on either, to be seen
on them. Moving and fault are as for the other icons.

**D197 (2026-12-25) — Goal 20 is a simulated plasma, lit or dark.** Accepted
by the user. In the simulator RF was a plasma at any pressure, so a strike
could not fail. It now lights at or above a pressure and a forward power,
with the match near a strike position, once all of that has held for a fixed
delay; it goes out below a lower pressure, below a lower delivered power
(forward less reflected), and above a highest pressure. Dark, nearly all
power is reflected and a match in auto does not find its matched point. The
matched point does not move with pressure or power, and there is no DC bias,
until there is a match to compare with. It is no plasma model. With no
`[[sim.plasma]]` in the bus file nothing changes.

**D198 (2026-12-25) — The demo strikes before it processes (Goal 20).**
Accepted by the user: 15 mTorr to strike and 5 to sustain. `descum` gains a
strike step at 20 mTorr and 150 W before its 10 mTorr, and `oxide_etch`
strikes at 150 W where it was 50, above the 100 W its generator may have
reflected, so that a failed strike is held in the step it fails in.

**D199 (2026-12-25) — A dark plasma is two faults (Goal 20).** Accepted by
the user. `dark` puts it out and keeps it out; `strikes_at` takes the place
of its strike pressure. Both are set on the generator's RF output.

**D200 (2026-12-25) — A step of the demo's process has a strike pressure
(Goal 20).** Chosen by the user; revises D198. A step that is held has its RF
off and its plasma out, and Retry at the step's own pressure found nothing to
light it. With `match_start = "strike"` and RF off, a step now holds the match
at its strike position, goes to `strike_pressure`, switches RF on at the
step's own power, and after the strike time lets the match go and goes to its
own pressure. With RF on already it does none of that. So `descum` needs no
strike step, and the etch of `oxide_etch` strikes only when it is retried. A
strike pressure that is not reached holds the step before RF. A recipe saved
before it lacks `strike_pressure`, and has to be opened and saved again
(D99).

**D201 (2026-12-26) — Goal 21 is a cryo pump, a Geneva indexer, and a dome
drive (Goal 21).** Accepted by the user: one goal, in that order, then the
tool folder; it can be cut after any kind, and its release is 0.21.0. The
simulated cryo pump pumps at a constant speed while it is cold, never fills up,
and gives back no gas; it warms by itself when its compressor stops.
`tools/evaporator` is built in and simulated, with the terminals and signals
of the user's SJ-26, vacuum and motion only. The e-beam supply, the
deposition controller, the ion gauge, and the substrate heater are a later
goal.

**D202 (2026-12-26) — What a cryo pump is (Goal 21).** Chosen by the user. A
compressor's output and a temperature, with the states `off`, `cooling`,
`cold`, and `fault`; regeneration is behaviors of its system. The compressor
is an output like any other: All off, a lost bus, and any exit stop it, and
the pump warms, which costs hours. `on_fault` is `hold` by default, since a
pump that is too warm is not helped by stopping it, and `off` can be chosen;
in either the pump is no longer `cold`, so what requires it is lost. Reset
leaves a running compressor running and goes to `cooling`, unlike every
other kind, so that a Retry never warms the pump. The interlock tables, as
approved: `cryo.start` can be interlocked, `cryo.stop` and `cryo.reset`
never; a condition may require `off` or `cold`; `on_lost` may send
`cryo.stop`. There is no least time off, since it is not known whether the
Helix 9600 needs one.

**D203 (2026-12-26) — A temperature in kelvin in a condition (Goal 21).**
Accepted by the user; widens D181, which says °C only. A cryo pump takes
part in conditions through `temperature_below` and `temperature_above`, read
in the device's own unit, which for a cryo pump is K.

**D204 (2026-12-26) — A sensor's curve is a file (Goal 21).** Accepted by the
user. A table of volts against kelvin in `catalog/`, from a public manual the
file names, which a cryo pump's `curve` names. Straight lines between points,
and not valid off either end: nothing is carried on past the table. Only the
cryo pump takes one in this goal. Both curves of the DRC-80's manual are
there, D and E1, since which one the user's monitor has is not known yet.

**D205 (2026-12-26) — The Geneva indexer (Goal 21).** Accepted by the user.
VacuumCore ends the move itself, in the cycle the index comes on, with no time
added for coasting. A move is judged by a count of index pulses, one to a
pocket, and at each one the sensors' code must be the pocket the count says,
or the motor stops with a fault. It turns
forward only unless `reverse` is given, and the shorter way with `shortest`.
At the start it is what its inputs show; from between pockets, Go runs to the
next index first. A condition may name a pocket, `position = n`. The kind is
`geneva_indexer`, after its mechanism, so that an indexer of another build is
a kind beside it.

**D206 (2026-12-26) — The dome drive (Goal 21).** Accepted by the user. The
kind is `rotation_drive`: a speed and a sensor that pulses once a turn. Park
is a command and a settled state; a jog is a behavior. Its contactor is a
`contactor` device tied to it by interlocks, and the kind has no reverse. The
speed is in the unit of its signal, and the measured speed in turns a minute.

**D207 (2026-12-26) — The simulated cryo pump and its faults (Goal 21).**
Accepted by the user. `[sim.chamber.cryo]` takes the place of a chamber's
turbo. It cools and warms at even rates, and pumps at one speed at or below
`pumps_below_k` while its valve is off its seat. Its faults: `compressor_off`,
`heat_load`, `saturated`, and `dead` and `frozen` on its temperature. The
device sees neither a pump that is saturated nor a reading that is frozen: it
says `cold`, and only the chamber's pressure shows it.

**D208 (2026-12-27) — What a cryo pump does not believe, and what it leaves
to the builder (Goal 21).** Accepted by the user: a reading near 0 K is no
temperature. An input in kelvin with its wire off reads about 0 K, which was
taken for cold; now it is `io_invalid`, as 0 V is with a curve. The limit is
1 K and not 0, since a loose input reads a little noise; no cryo pump gets
that cold, and the limits in a device file cannot be below it. Chosen in the
work: a cool-down time-out that is too short for a real pump is not refused,
since the bench needs a short one and no one figure is right for every pump;
it is an assumption of the document. The pump's times are shown in minutes and
hours. Its icon follows the user's OTC_Icons: the snowflake is whole only when
the pump is cold.

The user also settled what D202 left open: the SJ-26's compressor needs no
time off before it is started again, so there is no key for one.

**D209 (2026-12-27) — How the Geneva indexer behaves (Goal 21).** Adds to
D205. Chosen by the user: `geneva.go` in a move is refused; an abort lets the
move end, so the pocket is known, and a behavior that is to stop it says so
with `geneva.stop`. The interlock tables, as approved: `geneva.go` can be
interlocked, `geneva.stop` and `geneva.reset` never; a condition may require
`at_position`, or a pocket with `position = n`; `on_lost` may send
`geneva.stop`, which stops the motor at once. Which way the pocket numbers go
is not known yet for the SJ-26, so it is a key, `forward_counts`, `up` unless
the file says `down`. The simulator's faults, accepted by the user:
`motor_dead`, `runs_on`, `no_reverse`, and `dead` and `frozen` on the index and
on each pocket sensor. Chosen in the work: with no `reverse` at rest, that
output is off, and a direction that has changed is waited for also after All
off; the index counts as left once it has been off for `input_filter_ms`, so a
contact that bounces is not two pockets; a pocket lost within `step_timeout_ms`
of the motor going off is `overran` and later `position_lost`; an invalid input
at rest is `unknown`, and in a move a fault. A pocket is a whole number
wherever it is written, and a fraction is refused in a behavior, a recipe, and
a setting. `position` takes a number, not a recipe's parameter.

**D210 (2026-12-27) — How the rotation drive behaves (Goal 21).** Adds to
D206. Asked for by the user: parking stays simple. It turns at one speed,
`park_speed`, its speed goes to zero when the sensor comes on, and a little
past the sensor is fine; `parked` says where it was stopped, and holds with the
sensor off. Chosen by the user: from a standstill it stops at the first pulse,
and when it may be turning at the second, so that it has slowed down. The
interlock tables, as approved: `drive.start` and `drive.park` can be
interlocked, `drive.stop` and `drive.reset` never; a condition may require
`stopped`, `parked`, or `running`; `on_lost` may send `drive.stop`. In the
evaporator's behaviors a hold leaves the dome turning and an abort stops it.
The simulator's faults, accepted by the user: `stalled`, `runs_on`, and `dead`
and `frozen` on the sensor. Chosen in the work: the time a turn may take is
`turn_timeout_ms` at `min_speed` and less in proportion above it, at least a
second, with the whole of it for the two turns after a new speed; two pulses at
rest within `turn_timeout_ms` are `turns_when_stopped`, and one is nothing; a
speed outside its range is refused, not held to the range as an MFC's is,
since zero would otherwise turn it; a program start begins with `stop_ms`, as a
turbo pump's does (D174). An interlock's `on_lost` may now undo several
commands, and `drive.stop` undoes both Start and Park.

**D211 (2026-12-27) — An icon may have a size of its own (Goal 21).** Asked for
by the user, for a dome that is nearly as wide as its chamber. A device's place
in `layout.json` takes `size`, `[width, height]` in cells as seen on the
screen; without it an icon has the size every icon has, so no layout changes. A
dome and a crucible fill it, whatever its shape; every other icon keeps its
shape, as large as fits. What is wide is high once it is turned a quarter. The
larger icons are drawn first, so that one does not cover, or take the clicks
of, a smaller one that stands on it. Lines keep their width. The layout editor
has the two numbers; dragging a corner is not there. AGENTS.md said that the
layout file has no sizes: it has none in points, and may have them in cells.

**D212 (2026-12-27) — The evaporator's interlocks and behaviors (Goal 21).** The
interlocks of `tools/evaporator`, as approved by the user. The high-vacuum valve
opens only with the pump `cold`, the chamber below 0.1 Torr, and Rough, the
vent, Regen, and Cryo Purge closed; it closes by itself when the pump is no
longer cold or the chamber is above the limit. Rough opens only with the
high-vacuum valve, Regen, and the vent closed; the vent only with the
high-vacuum valve and Rough closed; Regen only with Rough and the high-vacuum
valve closed; Cryo Purge only with the high-vacuum valve closed and the
compressor off. The compressor starts only with Cryo Purge closed. It is cooled
by air, so Water Ok is no condition. The dome starts and parks only with its
contactor on and the door closed, and stops by itself when either is lost: it
never turns with the door open, so for loading it is parked and turned by hand,
and there is no jog. This takes the place of the jog in A5. The crucible has no
interlock (question 9) until there is a beam.

Asked for by the user after a look at it: the chamber and the cryo pump are one
system, on one screen, where the goal had two; and the dome may be parked under
vacuum. So one behavior runs at a time: while the pump cools down or
regenerates, which takes hours on a real tool, the chamber cannot be vented or
pumped down by a behavior. There is no tool behavior: `pump_down` itself checks
that the pump is `cold`, and `regenerate` closes the high-vacuum valve itself.

Chosen in the work: `cool_down` first pumps the cryo pump out through Regen, and
does nothing when the pump is cold already. `park_dome`, the goal's `load`,
switches the drive's power on, parks, and switches it off, and leaves the
system's state as it is.

**D213 (2026-12-27) — The room inside a cryo pump, in the simulator (Goal 21).**
From the user: the gauge on the Regen port is on the same volume as the front of
the cryo pump, so a pump roughed to 50 mTorr and then cooled pumps that space
out. `[sim.chamber.cryo.inside]` is that volume, with its gauge, leak, purge, and
Regen. The cold pump pumps it at `speed`, with the high-vacuum valve open or
shut, and the chamber through that valve (`valve_conductance`) and then this
volume; Regen joins it to the foreline that Rough is on, so that gauge moves too.
It is a third pressure, put into the two there were. Left out, a cryo pump is as
it was, so no other bus file changes. Its leak can be set as a fault, `leak` on
its gauge, as a chamber's can. A pump that warms still gives back nothing.

In the layout editor an icon that keeps its shape has one number for its size,
not two (adds to D211): it is drawn at the smaller, so a change of one of them did
nothing that could be seen.

**D214 (2026-12-27) — A typed raw output is sent on Enter (Goal 21).** Found by
the user on the bench: the number beside an analog output's slider on the
Maintenance tab would not take 0.405. The slider's own field sent each digit as
it was typed, so an output went to 0 V and then to 0.4 on the way, and dropped the
text when the value came back rounded. It is now a field of its own: Enter sends
the whole value, Esc or clicking away sends nothing, as in the editors (D113).
The slider, and a drag on the number, send as they move, as before.

**D215 (2026-12-27) — A run also says how its delays spread, and how long its
work takes (Goal 21).** Asked for by the user, after two timing pairs that did not
meet D165 and did not say why. The cyclic task was known by one figure a run, its
latest wake-up. When a run ends the program now prints a second line: the mean
delay, the µs that 99.9 % are within, how many were over 100, 150, and 200 µs, and
the mean and longest time from a wake-up to the end of that cycle's work, the
exchange with the bus included. The counting costs about 45 ns a cycle and nothing
is allocated or searched. The criterion of D165 was left as it was, and changed the
same evening (D216). The counts are from
the program's start, so a bus that is still coming up is in them.

**D216 (2026-12-27) — Two timing runs are compared by the 99.9 % level (Goal
21).** Chosen by the user. It replaces the third point of D165; the rest of that
stands. The criterion is now:

- 0 overruns in both runs;
- each run's maximum latency under 200 µs;
- the delay that 99.9 % of run B's wake-ups are within no more than 35 µs above
  run A's. If it is more, the pair is run again the same day, as D165 has it.

It was changed after two pairs had failed the old one, and before the pair that is
to decide step 21.9. Those two stay failed: the first is over 200 µs and fails
this one as well, and the second, 49 µs apart by its maxima, has no 99.9 % level to
judge. The reason: on that evening the old program alone had maxima of 181, 149,
and 199 µs, so two worst cycles can be further apart than 35 µs with nothing
changed. D165 did not take a percentile because the program printed none, which it
does since D215, and because an overrun comes from the worst cycle; the 200 µs on
each maximum still covers that.

What is not known is how much the 99.9 % level itself differs from run to run. In
the three 10-minute runs it was 154, 123, and 106 µs, the first two on the same
set-up, so 35 µs may be tight for it too. The figure is to be looked at again when
there are more runs.

**D217 (2026-12-27) — Goal 22 is the simulator window (Goal 22).** Chosen by
the user. A second window of `vc-operator` and `vc-bench`, only with the `sim`
backend, for a person who does not know the project. It shows the plant and not
the tool: each part of the simulator's description with its true value beside
what its sensor reads, and in plain words what is not simulated. It lives in a
crate of its own, `vc-simview`, which depends on egui, `vc-sim`, and `vc-theme`,
and is given the simulator's handle, names and readings to read only, and a
place to report what it did. It is given no gateway and no session, so it cannot
command the tool. Trials, hazards, verdicts, and running faster than real time
are not in it.

**D218 (2026-12-27) — How the plant is drawn (Goal 22).** The user chose a
diagram made from the description, with no file; the rest was accepted by the
user. A tab for each system, asked for by the user after a first look; on it a
box for each chamber with its parts around it by fixed rules, and what belongs
to no chamber in a strip below. The two values are labelled "actual" and "tool
reads". For that a part of the description
says which part it belongs to, and as what. A part is named by the device that
has its signal, with the signal beneath, and the application looks the device up
(D188). A reading is the tool's own text, from its own snapshot. The window does
not say that a reading is wrong: it puts two values side by side. A kind with no
symbol is a plain box, so a new model is on screen before anyone draws it.
No part is moved by hand and nothing is remembered from one start to the next.
The picture is dragged and scrolled to zoom (asked for by the user 2026-12-28).
Each gas line shows its flow and which way it goes (asked for by the user
2026-12-28): the simulator keeps them from its own step, so the window computes
no physics.
`vc-operator` draws it in the theme in use and `vc-bench`, which has none, in the
built-in light theme.

**D219 (2026-12-27) — Faults from the window, and their log (Goal 22).** The
user chose that a fault is logged; the rest was accepted by the user. A click on
a part offers the rows of the fault table that it takes, and an input that no
part has can be forced. Anyone at the station may do it, logged in or not: a
fault is no command of the tool and exists only on the simulator. The command log
gains the kind `sim`, written by the application through one method of the
gateway that only writes, when the fault is sent, and once at the start for each
fault of the command line and the bus file. Faults given with a time are shown
and not edited. It settles what D191 left open.

**D220 (2026-12-27) — Pause and step, on the simulator only (Goal 22).** Chosen
by the user: pause and step, and not faster than real time. Paused, the cyclic
thread wakes at each deadline and runs no cycle, so bus time stands still; a step
is 1 cycle, 10 cycles, or 1 s of them, each at its deadline. A command sent while
paused, All off among them, waits in the queue and acts in the first cycle that
runs, and both windows say "paused". It is a second loop in `vc-rt`, used only
when the backend is the simulator; the loop of the real bus is not changed.

**D221 (2026-12-28) — Goal 23 is the trials (Goal 23).** The user went through
the goal's rows one by one. A headless runner, `vc-trials`, steps the real cyclic
task on the simulator, sets one fault at one cycle, and judges the run with nobody
reading it. Control is not changed, no fault or model is added, and what a trial
finds is listed and fixed in a change of its own. A table of passes shows the
logic against the model: it is not proof of the hardware and not a safety case.
Nothing in `vc-rt`, `vc-system`, or `vc-gateway` depends on the crate or is given
the plant. Its release is 0.23.0, after 0.22.0.

**D222 (2026-12-28) — What we want, written down (Goal 23).** Accepted by the
user. Three things are authored, drafted by anyone and approved by the user alone.
Hazards, per tool, in `trials.toml`: conditions on the plant's true values that
must not hold together (with `any`, at least one of a second list), each with an id kept for good, a source, and `for_ms`, how
long it may, with no default. One on a device that nothing simulates names its
output, and the document says so. A hazard that the simulator has no part for is an `unseen`
line, which the document lists. Definitions, per system, in its behavior file: a
state that a behavior ends on with success has conditions, or a `none` with its
reason. Rest, per behavior, beside `on_abort`. The tool's states are defined by its
systems' states, and its behaviors have no rest of their own, since a tool's tree
names no device (D74). The task reads none of them in this goal; the Behaviors tab
shows them and keeps them through a save.

**D223 (2026-12-28) — How a run is judged (Goal 23).** Accepted by the user. Six
classes, the worst first: hang; detected with a hazard; detected and not at rest;
detected at rest; silent; masked. (That is the order they are asked in. From
2026-12-29, step 23.5: of a cell's points any fail is worse than any pass, so
silent comes before detected at rest.) The third is new since the roadmap's sketch, and
a fail. Definitions are asked by the readings and by the plant, rest and hazards of
the plant; what the plant cannot answer is by its reading, and listed. Rest is not
asked of the very part that the fault holds; a hazard is never excused. A result
out of its limit, or with no value, is noticed. The plant differs when a true value
behind the log shape is more than 5 % from the run with no fault, or 1 % of its
largest value where that is more, at the end of a wait or of the run. A held run is
aborted. A run hangs past the time of the one with no fault, the longest time-out
in its trees, and 60 s; it is watched for 30 s after its end.

**D224 (2026-12-28) — What is tried (Goal 23).** Accepted by the user. Every fault
of the table against every behavior it can reach, before the start, at each node's
start in a recipe's first and last steps, at 10, 50, and 90 % of what lasts longer than 1 s, and 1 s
after a success. Values are written per tool, or the fault is `untried` with a
reason; a digital input is forced to 0 and to 1, and a terminal's status bit to 1
alone, unless the task cannot tell that bit from no fault or from another bit,
which is shown from the tool's files. The steps between the first and the last,
and those bits, were cut by the user when step 23.3 had measured the times: they
halve them. Two faults at once only as a case named by hand. So that nothing before a
point is run twice, a task can be copied: the control crates gain that and nothing
else, it is used by the trials alone, and a test holds a copy to its original.

**D225 (2026-12-28) — The trials' document, approval, and CI (Goal 23).** Accepted
by the user. `docs/trials/<tool>.md` is built, and `<tool>.approved` beside it is
written only by `--approve`, which only the user runs (D171): one approval for the
authored lines and the classes. A failing cell can be approved, and is then pinned.
For a tool elsewhere both are in the `--out` folder, never in the tool folder. A
changed tree is compared by class, and "points changed" is said apart from "a class
moved". The check is a job of its own on Linux; elsewhere it compares classes and
not bytes, and does not approve. `--approve` runs the trials itself, and refuses
while the document is not the one they give, so that what is approved is what was
read (step 23.6). The job may take 15 minutes, its build apart: by
step 23.3 the trials take about 10 on four threads of the target. (Changed
2026-12-30: CI has a job for each tool, each with the 15 minutes, since one job for
both came to the limit on a slow machine.)

**D226 (2026-12-28) — Which files, and replay (Goal 23).** Accepted by the user.
A trial reads the tool folder; with `--as-started`, what an application would start
with on the simulator, through `Locations`. The output names every file it read.
`--behavior` runs one behavior and the tool behaviors that run it. A cell is
replayed by `vc-operator --replay`, on the simulator only: the trial's own cycles,
then paused one cycle before its fault, with one line in the log. Which faults are
made by hand at the bench is chosen at that step. (Added 2026-12-29. `--as-started` checks
and never approves or builds a document: what is approved is a tool folder, step
23.8a. A replay reads the tool folder unless `--as-started` is given, and starts from
a copy of the task, so an application too uses the copy of D224, before its cyclic
thread starts, step 23.9. The four faults and their results are in
`docs/target-setup.md`, step 23.10.)

**D227 (2026-12-31) — The command log is written while the window is not drawn.**
D114 kept what the task reported while the window was not drawn, but in memory: only
the window's next frame wrote it. On 2026-12-30 the screen locked during a timing run,
the drawing thread stood still, SIGTERM ended the program after 3 s without it, and the
log's last six minutes and its `shutdown` entry were gone. Three changes:

- An application has its gateway only for as long as a frame takes. Between frames it
  is left in a `Seat` (`vc-gateway`), whose thread polls it when it has been left for
  250 ms, and every 250 ms from then on. So an entry is in the file, and synced, within
  about a second and a half, drawn or not, and a crash or a power cut loses no more.
- When the window has not closed 3 s after a signal, the signal thread ends the log
  itself: the last entries, `shutdown`, the run files, and the timing lines. It gets 2 s,
  so a disk that hangs cannot keep the program from ending. The outputs are off before
  any of this, as they were.
- If the application is stuck in the middle of a frame it still has the gateway, and
  nothing can be written for it. The program says so as it ends.

This is the lock D114 did not want in some 150 places: the applications use the
gateway as before, and it changes hands twice a frame. A recipe's start that waits for
its table is now also sent on while the window is not drawn. What belongs to the window
still waits for it: the idle logout, the times in the Alarms tab, the live charts, and
the log entries of what was done to the simulator. Not chosen: writing the log from the
ring drain, since an entry needs the records and names that the gateway holds.

**D228 (2026-12-31) — Goal 24 is an Omega CN16DPT on the serial line (Goal 24).**
Accepted by the user, and put before the clean-up of the demo tool's behaviors. A
second make of temperature controller, for the kind that is there, which is not
changed. The one on the bench is borrowed from an evaporator that is being rebuilt
and will come back under VacuumCore: its heater, output, and PID settings are
recorded first and put back, and its serial settings may stay. It is a -305, whose
relay is to switch the SSR. A model with a DC pulse output would suit an SSR
better, and needs no other code; the user stays with the -305 for now.

**D229 (2026-12-31) — Floating point registers and states in an instrument file
(Goal 24).** Accepted by the user; widens D176, which has 16-bit registers only. An
`f32` is a register and the next, the upper half first. The image keeps whole
numbers: the slot holds steps of the size the file gives (`step`). It is written
with one request for both registers (function 16), never in halves. An answer with a
value that is no number, or does not fit, is not taken, and its read goes stale.
`equals` makes a one-bit input that is on while a register is one number. An input
whose fault signal is in another read is not valid while that read is stale: a
temperature must not be believed after the answer that says whether it is good has
stopped coming. Not chosen: an image slot that can hold a float, which touches
everything that reads the image; and two single writes, of which the second can be
lost.

**D230 (2026-12-31) — How the Omega is run (Goal 24).** Accepted by the user. Off is
its `stop` mode, which keeps its own alarms, and not `standby`. While it is in its own
fault mode its temperature is not valid, so the device faults. On its panel it is set
to wait for a person after a power cut, its sensor error latch is off, and the line
stays at 9 600 baud, 8E1. Its catalogue name is `CNPT`, Omega's for the series, of
which only the CN16DPT-305-C24 is tried. (Added the same day, from the bench: its set
point is written to the register its PID uses, `0x0224`, since it does not follow set
point 1, and its own limits do not hold there.)

**D231 (2027-01-01) — Separate observation from actuation in the
cyclic task.** *In force.* Chosen by the user for the first production-hardening
goal. Each device kind has an observation phase and an actuation phase.
A decision on a reading available this cycle must not depend on which
device comes first in the file. Running the gauges first would settle
the demo gate case alone. The next kind could have the same problem.
[Goal 25](goals/goal-25-cyclic-control-integrity.md) records the
settled design in D235–D250. Implementation follows separately.
It leaves D75 and D118 on Manual, Reset and Retry in force.

**D232 (2027-01-01) — A system has one owner for new work.**
Chosen by the user for the [system availability draft](goals/system-availability-initialization-and-recovery.md).
In Manual a person commands devices. In Offline a person starts system
behaviors locally. In Online only the tool may start system behaviors,
even when the system is idle. A person may start the tool. Answering a
held child under D128 is intervention in the existing run. A chamber
can be at high vacuum yet unavailable to the tool for maintenance.
This will revise D75's single Behavior mode. Transition and migration
rules are open. D75 still describes the implementation.

**D233 (2027-01-01) — Acknowledge, Reset, Retry and Abort are
separate actions.** Chosen by the user for the same draft. Acknowledge
records that an alarm was seen and causes no equipment action. Allow
a restricted reset of an eligible idle fault without switching the
system to Manual. Retry can request the necessary resets, check recovery
and repeat the permitted work in one operator action. Abort abandons
the interrupted work and follows its defined handling. Keep direct
device control out of a held run. The scope of resets, authority while
Online and treatment of failed attempts are open. D75 and D118 still
describe the existing reset and retry paths.

**D234 (2027-01-01) — Determine readiness at the system level.**
A system may already be ready, or it may need initialization. Device
feedback contributes to that determination. It does not by itself
describe the state of a chamber or a transfer. Do not require every
system to run an initialize behavior. How evidence is combined, what
actions initialization may take and how it is authorized remain open
in the [draft](goals/system-availability-initialization-and-recovery.md#to-settle).

**D235 (2027-01-01) — One observation for each cycle.** *In force, narrowed by D251.* The user
accepted [decision 1 of cyclic control integrity](goals/goal-25-cyclic-control-integrity.md).
Building on D231, establish current observations before ticking the
tool or systems. Trees, interlocks and trips use the same fixed view
of feedback, validity, filtered conditions, observable faults and
previously committed demands. Device file order cannot decide the result.
Keep D74's limits on what each tree may read.

A tree can advance through several satisfied nodes in one tick. The
tool can start a system behavior that ticks in the same cycle. Neither
tree ticks twice. A pending command cannot establish its own success.
The requesting tree reads the command result on a later tick. A parent
sees a child's completion on a subsequent parent tick. Physical
completion needs the appropriate evidence. This is the contract for
Goal 25. D236 settles fault precedence.

**D236 (2027-01-01) — Judge the previous operation before a new
ordinary command.** *In force, narrowed by D251.* The user accepted [decision 2 of cyclic control
integrity](goals/goal-25-cyclic-control-integrity.md). In the observation
phase of D231 and D235, check communication and input validity, then
confirmed equipment faults and contradictory feedback, then valid
completion, then expiry of the existing operation's timeout. Evaluate
Reset of a previously latched fault and finally new ordinary commands.
Each kind defines the evidence, filters, fault priorities and reset
conditions. Preserve the initiating cause when other symptoms follow.

Valid completion exactly at the deadline wins over timeout. Without
valid completion or a higher-priority fault, latch the timeout even
when a reversal arrives in that cycle. A permitted reversal before the
deadline may supersede the movement. A new command cannot erase a
failure. A Reset received in the cycle of a new fault cannot clear it.
Accepting Reset is not proof of recovery. Require subsequent evidence
appropriate to the device. This ordering preserves the separate
priority of All off and protective actions under their own rules.

**D237 (2027-01-01) — Refuse conflicting ordinary commands before
actuation.** *Dropped by D251. D65 stands.* The user accepted [decision 3 of cyclic control
integrity](goals/goal-25-cyclic-control-integrity.md). This revises
D65's reliance on sequential device steps for the planned task.
Evaluate otherwise eligible demands together against D235's fixed
observations. A pending command cannot establish a prerequisite.
A demand withdrawing a prerequisite can prevent another command
from relying on it.

In a mutual conflict refuse both ordinary commands. In a one-way
conflict refuse only the dependent command. The other must still pass
its own checks. Neither file order nor request order within the same
cycle breaks a tie. Report each refusal without replay. Protective
interventions retain their own precedence. A behavior that needs a
sequence waits for confirmation between operations.

**D238 (2027-01-01) — Withdraw invalid system states before the
parent ticks.** *In force, narrowed by D251.* The user accepted [decision 4 of cyclic control
integrity](goals/goal-25-cyclic-control-integrity.md). Apply D74 and
D94 system-wide for now. After observing devices and before ticking the
tool, invalidate the owning system's declared state on a new device
fault or a newly due trip, even if another interlock blocks the trip.
Keep the blocked action visible and distinguish it from a sent trip.
Ignoring a fault for execution does not preserve the previous claim.

Apply the invalidation once for that event, including on an idle
system. A behavior, including a hold or abort handler, can subsequently
declare a new state (D120). The parent can read it on its next tick,
subject to intervening invalidation. Child completion follows D235.
Do not tick a tree twice. Revisit narrower dependencies when continuous
state definitions are available.

**D239 (2027-01-01) — Require valid, fresh evidence for control.** *Put off by D251.*
The user accepted [decision 5 of cyclic control integrity](goals/goal-25-cyclic-control-integrity.md).
Retain existing source defaults. Allow a stricter maximum age on a
signal or instrument read. Apply the shortest applicable limit,
inclusive, to every consumer. Serial age runs from the last good
reply, independently of EtherCAT success. Missing, invalid or stale
evidence cannot satisfy a prerequisite, prove completion or earn
condition-dependent process time. Elapsed equipment deadlines still
apply.

An incomplete exchange immediately makes affected process data
unavailable. Keep short-loss handling, the three-consecutive-miss
bus-loss threshold and existing device fault and trip policies.
Re-evaluate faults, trips and state validity from current observations
before resuming normal execution. Never automatically restart a lost run.

**D240 (2027-01-01) — Reserve admission for six interventions.** *Narrowed by D251 to All off.*
Amended by D248. Five interventions remain after removing release.
The user accepted [decision 6 of cyclic control integrity](goals/goal-25-cyclic-control-integrity.md).
Ordinary queue saturation cannot prevent a timely controller decision.
Give highest priority to All off, mandatory override revocation and
explicit override release. Apply all three locally even without an
exchange. Physical confirmation remains separate.

Also reserve admission for Halt, switching to Manual and Abort.
Preserve authorization, target checks and D122. Halt and Manual remain
available without communication. Abort requires communication and an
eligible run. Report a refusal without replay or substitution of Halt.
Start, Retry, Reset, override grants and device commands remain ordinary.
All off cancellation and re-enable rules are a separate decision.

**D241 (2027-01-01) — Latch All off until explicit Enable Control.** *Narrowed by D251: no Enable Control.*
The user accepted [decision 7 of cyclic control integrity](goals/goal-25-cyclic-control-integrity.md).
All off takes precedence throughout its cycle regardless of request
order. Retain D75, clear overrides, request configured rest outputs
and latch a visible, controller-owned inhibit across the tool. Cancel
incompatible queued and in-flight work. Never replay commands issued
during the inhibit. Preserve protective actions.

Require a fresh, authorized Enable Control for this inhibit in a later
cycle with healthy communication and current observations. Reconnection,
login, acknowledgement and Reset cannot clear it. Enabling alone causes
no equipment action. Systems stay in Manual, behaviors stopped, faults
retained and overrides cleared. New commands undergo normal checks.
Keep ordinary startup unchanged and system availability separate.
The inhibit provides no physical isolation guarantee.

**D242 (2027-01-01) — Session changes affect command authority only.** *In force, narrowed by D251.*
The user settled part of [decision 8 of cyclic control integrity](goals/goal-25-cyclic-control-integrity.md).
Login, logout, automatic logout and privilege changes must not cause
equipment movement, including indirectly by restoring a suppressed
trip. Revoke lost command permissions and reject pending requests that
depend on them. Keep active suppression separate from those permissions.

This revises D67 and D93 where a session change cleared a shared latch.
D240 still reserves admission for mandatory revocation and explicit
release. Independent trips, faults, bus loss and All off retain their
own rules. D248 subsequently removed persistent suppression.

**D243 (2027-01-01) — Confirm immediate and pending trip actions.**
Superseded by [D248](goals/goal-25-cyclic-control-integrity.md).
The user chose Option A for deliberate restoration of trip protection
in decision 8. An authorized operator may end maintenance suppression
with the condition still violated. Explicitly confirm the resulting
action whether it can occur immediately or later, including after a
delay or once another interlock permits it. Show what is holding it.
Use ordinary release when there is no resulting action.

Recheck the consequences in the cyclic task before release. Refuse
unknown consequences and require fresh confirmation if they change
materially. Respect D93 and keep pending trips visible. D242 stands.
D250 covers interruptions and controller restart under the new policy.

**D244 (2027-01-01) — Bound ordinary commands and configuration loads separately.** *Narrowed by D251.*
The user accepted [decision 9 of cyclic control integrity](goals/goal-25-cyclic-control-integrity.md).
Give each queue its own internal per-cycle budget. Process in FIFO order
within each queue, limited to work waiting at its cutoff. Count refusals
and defer excess work. Reserve D240 interventions independently. Bound
individual load cost and defer loads when return capacity is unavailable.

Select numerical limits through performance tests on supported targets.
Include concurrent queue refill, refusals, return handling and the rest
of the control cycle. The example counts were not adopted.

**D245 (2027-01-01) — Reserve ordinary command results and keep interventions independent.** *Put off by D251.*
The user accepted [decision 10 of cyclic control integrity](goals/goal-25-cyclic-control-integrity.md).
Reserve acknowledgement capacity for each ordinary command before
admission and hold it through gateway collection. Refuse new ordinary
commands when full. Continue control and accepted work without waiting.
Account for applied, rejected and superseded commands. Never replay a
command solely because its result is unknown.

Preserve independent admission and status reporting for the D240
interventions as amended by D248. Keep the latest decision and effective state visible
even if intervention history has gaps. Report those gaps explicitly.
Controller acknowledgement, physical completion and durable logging
are separate.

**D246 (2027-01-01) — Limit maximum measured cyclic work to 50% of the period.** *In force.*
For [decision 11 of cyclic control integrity](goals/goal-25-cyclic-control-integrity.md),
keep D216 unchanged. In each target qualification run, the longest
measured cycle work time (`work_max_ns`, including bus exchange) must
not exceed half the configured period. At 10 ms the limit is 5 ms.

**D247 (2027-01-01) — Allow alternative groups of interlock conditions.** *Put off by D251.*
The user accepted [grouped AND/OR conditions](goals/goal-25-cyclic-control-integrity.md)
as part of decision 8. Keep `require` unchanged. Alternatively,
`require_any` passes when at least one nonempty group has all its
conditions satisfied by valid, fresh evidence. Use that result for
command permissions and loss of the interlock, with one delay for the
whole interlock. Other interlocks remain independent requirements.
Override policy and any change to D95 are separate decisions.

**D248 (2027-01-01) — One-time manual command overrides only.** *Replaced by D252.*
The user accepted [the override policy in decision 8](goals/goal-25-cyclic-control-integrity.md).
Default to `override = false`. Allow explicit opt-in only for command
permissives. Reject `override = true` with any `on_lost`. Review existing
tool files before migration. Do not preserve implicit grants.

Bind an authorized Manual exception to one attempt, the device, exact
command and value, and the confirmed interlocks. Recheck authority and
remaining conditions at execution. Audit the exception and disposition.
No reuse after refusal or cancellation. Existing demand can persist.
No behavior or trip can use the exception. Trips remain active.

Replace D67's device latch and D93's suppression rule. D242 stands.
D243 is superseded because there is no suppression to release. Amend
D240 and D245 to remove explicit override release. Keep independent
authority revocation for pending requests. See D249 for the narrow
exception to D95.

**D249 (2027-01-01) — Permit explicitly supported active protective trips.** *Put off by D251. D95 stands.*
The user accepted [active protective trip commands](goals/goal-25-cyclic-control-integrity.md)
as part of decision 8. Narrow D95 to allow an output to energize for
a protective action only where the device implementation explicitly
supports that trip. A manual command alone does not qualify. Keep all
other interlocks, D248's prohibition on trip overrides and the existing
outputs-off requirements for All off, bus loss and shutdown. Verify
completion from available feedback separately from issuing the command.

D241 still applies. Enable Control alone must not initiate movement.
D250 settles activation at startup, after All off and on recovery.
No specific hardware is approved here.

**D250 (2027-01-01) — Distinguish a new loss from a condition found on recovery.** *Put off by D251.*
The user settled [active trip timing](goals/goal-25-cyclic-control-integrity.md)
in decision 8. Evaluate protection whenever evidence permits. Establish
active protection from valid observations of a permissible condition,
including on a warm start with no prior command from VacuumCore. A
subsequent loss during established operation invokes the normal trip
rules, including delays and blocking interlocks.

At startup, after declared bus loss, after a fault interrupts control
of the device or after All off, reconcile from current observations.
If an active action is already required, report Recovery required and
block ordinary use of the affected equipment pending deliberate
reconciliation. Never energize from the old condition or replay a
pending action. Unknown evidence cannot establish permission. Enable
Control clears only the tool inhibit (D241). Brief missed exchanges
retain context under D239. Passive protection is unchanged.

## Open

- **Q4 — API transport for the service split.** Unix socket with a compact binary
  protocol, gRPC, or something else. The operator application is Rust
  (D28), so it can share the `vc-api` types; whether it runs on the same
  machine is still open.
- **Q6 — Distributed clocks.** Not needed for simple digital terminals.
  Revisit when a terminal that needs DC appears.

**D251 (2027-01-01) — Goal 25 is cut down.** Asked for by the user after the plan
and the production review were read again against the code, weighing what each part
gives against what it adds. The user reads this form before step 25.1. The findings are real. Most of them need two things
within one cycle of 10 ms, and the plan answered them with more states, queues,
and rules than they need. What is built:

- D231, D235, D236: every device is stepped once without a command before the
  trees tick; then, device by device, its trips, its interlocks, and its command.
  That last part stays in the order of the file, so D65 settles two commands that
  exclude each other, and D237 is not needed.
- D238: a new fault or trip withdraws the system's state before the tool ticks.
  A trip is found after the trees, so the tool sees that one a cycle later. A
  held trip changes nothing (D93).
- D240, D241: All off alone has a place outside the queue. It goes first in its
  cycle and refuses what was waiting. There is no inhibit to lift afterwards.
- D244: a cycle takes the commands and loads that were waiting when it began.
  The rings' sizes are the limits.
- A start carries the version of the behavior it was checked against, and the
  task refuses another (F033). The first plan had left this out.
- The override: see D252. A command already in the queue at a logout is still
  taken: it is there for one cycle.

Put off until a tool needs them: age limits (D239), reserved results (D245),
`require_any` (D247), and trips that switch an output on, with their recovery
(D249, D250). D232 to D234 stay the direction of the
[availability draft](goals/system-availability-initialization-and-recovery.md),
which is put off as well; the Reset of an idle fault in D233 is a roadmap item of
its own.

**D252 (2027-01-01) — An override stays on until someone releases it, and a logout
moves nothing (Goal 25).** Chosen by the user, over ending it by itself when the
conditions are good again, a time limit, and a maintenance mode for a system.
Maintenance has to be able to hold off a trip, or some tasks would have people
jumper wires. An automatic logout must never cause motion; that it leaves an
override on matters less. Replaces D248, and revises D67 and D93, where a drop in
level released the latch and made the trip live. The latch, its level, and what it
holds off are as they were. It ends by Release, which asks first and says what will
move, by All off, a lost bus, or the end of the program. It is shown on every tab
with who set it and since when; a logout by hand asks about it, and an automatic one
logs what it leaves on. D242 stands. An override that ended by itself would move a
device at a moment nobody chose, so none does.
