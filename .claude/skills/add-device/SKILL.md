---
name: add-device
description: Add a new device type to VacuumCore — a state machine in vc-device with its config section, simulator model, cyclic-task wiring, panel and operator screens, demo-tool entry, docs, and a bench hardware test. Use when a goal step says to add a device (a pump, gauge, controller, generator, heater, …), when someone asks for a new device type, or when an existing device needs a new signal role or command. Written from Goal 4 steps 4.7 to 4.10 (gauge, MFC, turbo pump, RF generator).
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
inputs, a value command, a mode output).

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
- Ask whether the user's icon set has one: `gh api
  repos/OpenToolController/OTC_Icons/contents/device_icons`. The user owns
  that repository, so following its icons is within the clean-room rule;
  note that in the decision.
- Smaller choices you make yourself: say so in the reply and in the
  decision.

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
- Unit tests in the same file: every state, every fault, each `on_fault`
  setting, refusals, Reset, bus loss, invalid inputs, filters riding out a
  short glitch and firing on a long one. Export the types in `lib.rs`.

## 2. API (`crates/vc-api/src/device.rs`)

- `DeviceKind::<Device>`, its `commands()` list (a value command appears
  once with a placeholder value; `accepts` compares variants), new
  `DeviceCommand` variants (`value()` and `with_value()` for value
  commands), and `DeviceStatus::<Device>` in `is_fault`, `is_alarm`,
  `refusal`, `initial`, and `setpoint`.
- `DeviceDescription.range` gives a value command's bounds to the screens.

## 3. Device file (`crates/vc-config/src/devices.rs`)

- A `DeviceSpec` variant, its `signals()` roles (these become ownership:
  a raw command to an owned output is rejected), new `RawDevice` keys
  added to `given()` (bump the array length), and a `<device>_spec` that
  starts with `d.only(cx, &[…allowed keys…])` so every other type's key is
  refused by name.
- Use `cx.signal` / `cx.signal_of` (they check direction, kind, and that
  no other device claims the signal), `cx.required`, `cx.duration` (at
  least two cycles). Linear scaling stays in the bus file; check that
  related analog signals share a unit.
- Add the type to the dispatch in `build` and to the "is not …" message.
- Tests: the bench file resolves to the expected spec; a table of bad
  files, each saying which key is wrong; the new keys refused on another
  type.
- A bench device file `configs/bench-<device>-devices.toml` (and a bus
  file if signals need scaling), with constants in `lib.rs` and the bus
  file in the watchdog test in `tests/configs.rs`.

## 4. Description and simulator (`crates/vc-io`)

- `describe.rs`: the kind, unit, `range`, and any command filtering.
- A simulator model if the device needs one: a `Sim<Model>` in
  `vc-config/src/bus.rs` (raw struct, checks, and `driven()` so no input
  has two sources) and its behaviour in `vc-io/src/sim.rs`, each with a
  test. An analog link can lag (`lag_ms`). `--sim-force` must be able to
  hold or break the model so every fault can be produced with no
  hardware.

## 5. Cyclic task (`crates/vc-rt/src/task.rs`)

- A `Machine` variant; in `Device::new`, map the spec onto `outputs`,
  `output_scales`, `invert_outputs`, `inputs`, `scales`, and `invert`
  (raise `INPUTS`/`OUTPUTS` if needed); cover it in `all_off`, `status`,
  and `step`, where `Pending::AllOff` becomes the safe command.
- `crates/vc-rt/tests/<device>.rs` on the simulator with a `Pullable`
  backend (copy one): every fault, All off, bus loss, and for an output
  device, shutdown and drop leaving outputs safe on the wire.
- A case in `tests/no_alloc.rs` that drives every state and fault.

## 6. Screens

- `crates/vc-panel/src/devices.rs`: the row text (state, fault, timing,
  last time), `value_text` for a reading, `command_label`; `kind_text` in
  `panel.rs`. A value command gets a field beside its button through
  `value()`/`with_value()`.
- `apps/vc-operator`: an icon in `icons.rs` (theme tokens only; state shows
  in shape as well as colour; shares of the icon's size as named
  constants, since `cargo xtask ci` refuses `Vec2::new(<number>, …)`), its
  dispatch in `manual.rs`, the kind label in `tray.rs`, and an
  `egui_kittest` test that drives it from the tray under both themes.

## 7. Demo tool (`configs/demo-tool/`)

- Simulated terminals in `bus.toml` (renamed, scaled signals) and the
  model; the device in `devices.toml`; a place in `layout.toml`.
- Then fix the counts this breaks: the layout tests in
  `vc-config/src/layout.rs` (the `chamber()` helper and the device counts)
  and the device count in `vc-config/tests/configs.rs`.

## 8. Docs, then CI

- The goal document's device section: what was settled, a device-file
  example, the icon and tray. The simulator section if a model was added.
- A decision in `docs/decisions.md` (next D number) with the settled
  choices, the ones you made, and anything the bench found.
- `cargo fmt`, then `cargo xtask ci` clean.

## 9. Bench check (the user runs it)

- `apps/vc-bench/tests/bench_<device>.rs`, `#![cfg(feature = "igh")]`,
  `#[ignore]`: wait for 100 quiet cycles after opening, play the device's
  other side through the loopback wires and relays, check every state and
  fault, print what a meter or LED should show, and **report the bus-loss
  count against a baseline at every step**, so a loss names its step.
- Give the user the command; only one program may hold the master
  ("Device or resource busy" means another one does). On the Debian 13
  bench machine pass `--rt-cpu 2`; plain `--rt` uses core 3.
- Ask for what only they can see: meter readings, LEDs, the screen. For a
  device with outputs, a `kill -9` with the outputs on.
- Record every run in `docs/target-setup.md`, failures and unexplained
  results included, as they happened.

## 10. Closing the step

- Tick the step in the goal document only after the user confirms the
  screen and the bench.
- Commit only when asked; never stage vim `.*.swp` files.
- Before pushing or editing a pull request, check it is still open (`gh
  api repos/wrightsh/vacuumcore/pulls/<n> --jq .state`). The user merges
  without saying so, and a merged PR does not take new commits.
