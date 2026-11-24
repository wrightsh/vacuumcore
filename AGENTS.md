# Rules for contributors and coding agents

Read this before changing anything. Then read the current goal document in
`docs/goals/`.

## Scope discipline

- Work only on the current goal. If something belongs to a later goal, add a
  note to that goal's sketch in `ROADMAP.md` and leave the code alone.
- Do not build abstractions for the Tool / System / Device layers before the
  goal that needs them. Goals 1 and 2 have I/O only; devices arrive in
  Goal 3, systems in Goal 4 (grouping) and Goal 5 (behavior trees).
- When a decision changes, update `docs/decisions.md` in the same change.

## Clean-room rule

VacuumCore is designed from public documentation: Beckhoff terminal
documentation and ESI files, the IgH EtherCAT Master documentation, SEMI and
general industry conventions, and user feedback. Do not copy code, screens,
recipe formats, or file formats from proprietary tool-control software, and
do not use decompiled or leaked material.

## Real-time rules

These apply to everything that runs inside the cyclic task.

- No heap allocation, no blocking locks, no file or socket I/O, no logging
  calls that can block.
- All memory is allocated and locked (`mlockall`) before the loop starts.
- The cyclic task talks to the rest of the program only through bounded,
  wait-free channels (commands in, snapshots out).
- The UI never writes process data directly. It sends commands.
- Timing behaviour (toggling, later ramps and timeouts) is computed in the
  cyclic task from the cycle counter, never from UI timers.

## Safety rules

- Outputs default to off. Any exit path — clean shutdown, panic, signal —
  must leave outputs off. The terminal watchdog is the backstop, not the
  mechanism.
- Software interlocks in VacuumCore are for equipment protection and process
  correctness. Personnel safety belongs in hardwired interlocks and safety
  relays. Never document a software feature as a safety function.
- Bench hardware in early goals drives indicator loads only.

## Code conventions

- Rust stable. `cargo fmt` and `cargo clippy -- -D warnings` clean.
- `unsafe` only at the FFI boundary (`vc-igh-sys` and the `master` module of
  `vc-ethercat`) and in the RT setup module, each block with a comment
  saying why it is sound.
- Everything except the IgH backend must build and test on macOS and
  non-RT Linux. Hardware-dependent code sits behind the `igh` feature.
- One CI entry point: `cargo xtask ci` (fmt, clippy, tests, feature matrix).
- Errors: `thiserror` in libraries, `anyhow` in binaries. No `unwrap` outside
  tests and startup code.

## Layout

```
apps/        binaries
crates/      libraries
catalog/     terminal type descriptions (data)
configs/     bus configuration files
xtask/       CI and developer tasks
docs/        architecture, goals, setup, decisions
```
