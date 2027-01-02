# Goal 4 — Operator application

Status: current (step 4.1 done 2026-11-23). Revised against Goal 3 as built;
the changes are listed under "Revisions in step 4.1" below.

## Outcome

`vc-operator`, the main GUI, exists and can operate every device on a tool
by hand.

1. A Rust and egui application with five tabs: **Run**, **Manual**,
   **Recipe**, **Alarms**, and **Maintenance** (the raw I/O panel).
2. **Manual** is a graphic of the tool. Each system has its own subtab.
   Each device is one clickable icon that changes with the device's state.
3. Clicking a device opens a **tray** on the right with the commands the
   device accepts, its current state, and its timing.
4. The whole application is drawn from a **theme**: a set of semantic
   design tokens loaded from JSON, with built-in light and dark themes,
   user themes that override part of a base theme, switching at runtime,
   and import and export.
5. Six device types work end to end, state machine to icon:
   valve with open and closed inputs, valve with no inputs, pressure
   gauge, MFC, turbo pump, RF generator.
6. A **demo tool**, described entirely in configuration files, runs on the
   simulator on any development machine.

## Not in this goal

Behavior trees and anything a system does on its own (Goal 6). Interlocks
between devices (Goal 6). The contents of the Run and Recipe tabs; alarm
history and acknowledgement; logging and trends (Goal 7). A separate
daemon or IPC (Goal 8). User accounts and access levels (Goal 5). Translations. A
graphical editor for layouts or themes: both are files.

## Bench hardware

No new hardware. The bench has two analog outputs and two analog inputs,
which is not enough for every device type at once, so each type is checked
on the bench with its own small device file, and the full set runs on the
simulator.

| Device | Bench signals | Other side played by |
|---|---|---|
| Valve, two inputs | as Goal 3 | hardware test, through `do.ch2` and `do.ch3` |
| Valve, no inputs | `do.ch1` | nothing needed |
| Pressure gauge | `ai.ch2` | hardware test, through `ao.ch2` |
| MFC | `ao.ch1` → `ai.ch1` | the existing loopback wire |
| Turbo pump | start `do.ch4`; at speed `di.ch6`; accelerating `di.ch7` | hardware test, through `relay.ch2` and `relay.ch3` (already wired to those inputs) |
| RF generator | RF on `do.ch5`; setpoint `ao.ch1`; forward power `ai.ch1` (the existing loopback wire); reflected power `ai.ch2`; RF present `di.ch5`; AC on `di.ch6`; overtemp `di.ch7`; at limit `di.ch8` | hardware test, through `ao.ch2` (reflected power) and `relay.ch1` to `relay.ch4` (the status contacts). Not run together with the MFC, which also uses `ao.ch1`, or the turbo pump, which also uses `di.ch6` and `di.ch7` |

The safety rule still holds: outputs drive LEDs, loopback inputs, and a
meter. No real pump, MFC, or generator is connected in this goal.

## Design for this goal

### Where things live

```
apps/vc-operator        the application: tabs, Manual canvas, tray, icons
crates/vc-theme         tokens, theme files, resolution, mapping onto egui
crates/vc-device        + gauge, MFC, turbo pump, RF generator state machines
crates/vc-config        + systems in the device file; the layout file
crates/vc-api           + system descriptions; more device commands and statuses
crates/vc-io            + simulator models for the new device types
configs/demo-tool/      bus.toml, devices.toml, layout.toml (layout.json
                        from Goal 14, D155)
themes/                 light.json, dark.json (compiled into the binary)
```

- `vc-operator` hosts the cyclic task in-process, as `vc-bench` does, and
  reaches it only through `vc-api` (D28). Startup code that both
  applications need (arguments, backend choice, signal handling) moves
  from `vc-bench` into a shared module when the second user appears, not
  before.
- `vc-theme` depends on `egui`, `serde`, and `serde_json` and on no other
  VacuumCore crate, so `vc-bench` can use it later.
- The layout file is read by the GUI only. The cyclic task never sees it.

### Application shell

```
┌──────────────────────────────────────────────────────────────────────┐
│  Run │ Manual │ Recipe │ Alarms (2)                        ⚙ Settings │
├──────────────────────────────────────────────────────┬───────────────┤
│  Chamber │ Loadlock │ Gas box                        │  V1           │
│                                                      │  Valve        │
│        ┌─────────┐                                   │  Opening      │
│   ──⋈──┤ chamber ├──⋈──◎── ...                       │  0.42 / 2.00 s│
│    V1  └────┬────┘  V2  TP1                          │               │
│             ⊙ G1                                     │  [Open][Close]│
│                                                      │  [Reset]      │
├──────────────────────────────────────────────────────┴───────────────┤
│  Bus OP · 100 Hz · 0 overruns · demo-tool · theme: Dark              │
└──────────────────────────────────────────────────────────────────────┘
```

- **Tab bar.** Run, Manual, Recipe, Alarms. The Alarms tab carries the
  count of devices currently in Alarms.
- **Status bar.** Bus state, cycle rate, overruns, rejected commands, the
  tool's name, the active theme.
- **Settings.** Theme picker, import, export, reload; pressure display;
  what an MFC's icon shows (flow and setpoint, or flow only).
- **Run** and **Recipe** are placeholders in this goal: the tab exists and
  says which goal fills it.
- **Alarms** lists the devices that need attention right now: those in
  `Fault`, and gauges with no valid reading. Columns: device, system,
  cause, the time of day the alarm began, and a Reset button for a fault. An invalid gauge has no
  Reset; it leaves the list by itself when its input is valid again. It is
  a live view of the snapshot. History and acknowledgement are Goal 7.

### Manual tab

- One subtab per system, in the order the device file lists them. A
  system can be popped out into its own window (step 4.11).
- The canvas is a grid. The layout file places device icons on it, plus
  static drawing: lines for pipes, rectangles for vessels, text labels.
  The canvas scales to fit the space; it does not scroll.
- One icon per device. Icons are drawn with the egui painter from theme
  tokens, not loaded from image files, so they scale cleanly and follow
  the theme.
- An icon shows the device's state by shape and by colour, never by
  colour alone, with one exception: an open valve and a closed valve
  differ by fill (D39). Each icon also carries the device name and, for analog
  devices, its main value.
- Clicking an icon selects it and opens the tray. Clicking the empty
  canvas closes the tray. The selection survives a change of subtab and
  back.
- Every icon has an accessible label, `<name> <state>`, which is also
  what the tests look for.

Icon states:

| Device | States shown |
|---|---|
| Valve | open, closed, opening, closing, fault |
| Pressure gauge | value and unit; under range, over range, invalid |
| MFC | idle, settling, controlling, fault; setpoint and flow |
| Turbo pump | stopped, accelerating, at speed, decelerating, fault |
| RF generator | off, ramping, on, fault; forward power |

### Tray

The tray is built from the device's description and status, like the
bench panel's rows. Top to bottom:

1. Name, kind, system.
2. State, and the fault cause when faulted.
3. Timing, as text. While a timed state is running: elapsed and timeout.
   Otherwise the last transition times. (A progress bar was tried and
   removed at the operator's request, D45.)
4. Values, for analog devices: setpoint, readback, unit.
5. Commands. One button per command the device accepts. A command that
   takes a value has a number field beside its button and is sent on the
   button or Enter, never while typing.
6. The signals the device owns, with their live values, collapsed by
   default.

A valve shows Open and Close, and Reset when it is in fault. Buttons that
the state machine would reject in the current state are disabled, with
the reason as hover text. The rule lives in `vc-device`
(`accepts(command)`), not in the GUI, so the two cannot disagree.

### Theme system

Nothing in `vc-operator` names a colour, a spacing, or a size directly.
It names a token, and the active theme says what the token is.

#### Tokens

Three layers:

1. **Ramps** — raw colour scales. The accent ramp has ten steps, `50` to
   `900`, and there is a neutral ramp of the same shape. (Goal 14,
   D156) The light theme's neutral seed is `#93918c`, a warm grey, so
   its background is `#f6f5f3`; the dark theme's is `#8a929c`.
2. **Semantic colours** — what the application asks for. They usually
   refer to a ramp step.
3. **Metrics** — spacing, border radius, and sizes.

Semantic colours:

| Group | Tokens |
|---|---|
| `panel` | `background`, `raised`, `sunken`, `overlay` |
| `text` | `primary`, `secondary`, `disabled`, `on_accent` |
| `border` | `default`, `strong`, `focus` |
| `control` | `background`, `hovered`, `pressed`, `disabled`, `text` |
| `accent` | `default`, `hovered`, `pressed`, `subtle` |
| `selection` | `background`, `text`, `border` |
| `error` | `text`, `background`, `border` |
| `warning` | `text`, `background`, `border` |
| `success` | `text`, `background`, `border` |
| `viewport` | `background`, `grid`, `line`, `label`, (Goal 14) `guide`, the layout editor's guide when a vertex is level with a neighbour, `{selection.border}`; and the device colours below |
| `log` | `denied` (Goal 5): a denied, refused, or rejected row in the command log; default `{warning.text}` |
| `interlock` | `blocked` (Goal 6): an interlock that does not hold, in the tray and as an icon badge; default `{text.secondary}`. `overridden`: a device whose interlocks are overridden; `{warning.text}` in the dark theme, `{log.denied}` in the light one, where `warning.text` misses 4.5:1 on `panel.sunken`. `tripped` (Goal 8): a device an interlock has moved, or is kept from moving; the same two references |
| `behavior` | (Goal 7) a node's status on the Behaviors tab, each also with its own mark: `idle` `{text.secondary}`, `running` `{accent.700}` (light) and `{accent.300}` (dark), `succeeded` `{success.text}` in the dark theme and `#14632f` in the light one, where `success.text` misses 4.5:1 on `panel.sunken`, `failed` `{error.text}`; (Goal 11) `held` `{warning.text}` in the dark theme and `#7a4f00` in the light one, where `warning.text` misses 4.5:1 on `panel.sunken`, `aborting` `#ff9e6b` and `#a33f00`, `aborted` `#d7a6ff` and `#6c2f99`, `halted` `#9fc6de` and `#2b5873` (dark and light); all checked for 4.5:1 on each `panel` token; `link`, the lines of a tree, `{viewport.line}`; (Goal 14) `insert`, an insert point, `{accent.700}`, the step `accent.default` names in both themes |
| `recipe` | (Goal 9) the Recipe tab's cells, each mark also with a word or a tooltip: `marked`, a value outside its range or a row filled with a default, `{error.text}`; `ask`, a cell asked for at the start of a run, `{accent.700}` (light) and `{accent.300}` (dark), both checked for 4.5:1 on each `panel` token; `running`, the background of the step being run, `{accent.100}` (light) and `{accent.900}` (dark), as `accent.subtle`, with `text.primary`, `marked`, and `ask` checked for 4.5:1 on it |
| `table` | (Goal 10) `stripe`, every other row of the run screen's variable table, under the object's `panel.raised`: `{neutral.50}` (light) and `#343940` (dark), a little lighter than `neutral.800`; `text.primary` and `text.secondary` checked for 4.5:1 on it |
| `chart` | (Goal 12) the process data chart: `series_1` to `series_12`, a line's colour, by entry or by run, each checked for 3:1 on `panel.sunken`, the plot's background, as a graphic; `held`, the shading of the time a run was Held, `warning`'s hue at low alpha |
| `sim` | (Goal 22) the simulator window: `truth`, a true value, `{text.primary}`; `reading`, what the tool reads beside it, `{text.secondary}`; the mark of a fault in force by its layer, each also with the layer's first letter: `actuation`, `{log.denied}` (light) and `{warning.text}` (dark), `physics`, `{error.text}`, and `sensing`, `{accent.700}` (light) and `{accent.300}` (dark); `not_modelled`, what is not simulated, `{text.secondary}`; all of these checked for 4.5:1 on every panel; and `flow`, a line that carries gas or power, `{viewport.device.active}` |

The **viewport** is the Manual canvas. Its device colours are separate
tokens so a theme can follow a site's convention for what colour "open"
is, and by default they refer to the semantic colours:

| Token | Default |
|---|---|
| `viewport.device.outline` | `{text.primary}` |
| `viewport.device.inactive` | `{panel.sunken}` |
| `viewport.device.active` | `{success.text}` |
| `viewport.device.manual` | `{accent.300}` dark, `{accent.700}` light (D196) |
| `viewport.device.moving` | `{warning.text}` |
| `viewport.device.fault` | `{error.text}` |
| `viewport.device.selected` | `{selection.border}` |

Metrics:

| Group | Tokens |
|---|---|
| `space` | `xs`, `s`, `m`, `l`, `xl` |
| `radius` | `none`, `s`, `m`, `l` |
| `size` | `control_height`, `icon`, `device_icon`, `gauge_icon`, `tab_height`, `tray_width`, `dialog_width` (Goal 25), `interlock_badge` (Goal 6), `behavior_node`, `behavior_gap`, `behavior_panel_width` (Goal 7), `behavior_insert` (Goal 14), `recipe_list_width`, `recipe_label`, `recipe_cell` (Goal 9), `run_cell`, `run_anchor`, `run_panel_width` (Goal 10), `layout_handle`, `layout_panel_width` (Goal 14), `run_list_width`, `chart_tray_width`, `chart_pane`, `chart_line`, `chart_axis`, `field` (Goal 12), `sim_part`, `sim_panel_width` (Goal 22), `border_width`, `focus_width` |
| `font` | `small`, `body`, `heading`, `value`, `device_value` |

Sizes are tokens so that a theme can suit a touch screen: a "Touch" theme
is the dark theme with a larger `control_height` and `space`.

#### Theme files

A theme is one JSON file.

```json
{
  "format": 1,
  "name": "Fab Amber",
  "base": "dark",
  "accent": { "seed": "#ffb000" },
  "color": {
    "panel": { "background": "#101214" },
    "selection": { "background": "{accent.700}" },
    "viewport": { "device": { "active": "#00c060" } }
  },
  "size": { "control_height": 40 }
}
```

- `base` names the theme this one inherits from: `light`, `dark`, or any
  other theme by name. **Any token a theme does not give comes from its
  base**, and so on down the chain. The chain must end at a built-in
  theme. A loop or a missing base is an error.
- A colour is `#rrggbb`, `#rrggbbaa`, or a reference to another colour
  token in braces, `{accent.500}` or `{text.primary}`. References are
  resolved after inheritance, so a theme that changes only the accent
  changes everything that refers to it.
- **Accent ramp.** Either all ten steps, `"accent": { "50": "#...", ... }`,
  or one `seed` colour from which the ten steps are computed: same hue,
  lightness stepped evenly in OKLCH, chroma reduced at the ends. A theme
  may give a seed and then override single steps.
- Metrics are numbers, in egui points.
- The built-in light and dark themes are files in this same format,
  compiled into the binary, with every token present. A test fails if a
  token is added to the code and not to both.
- An unknown key is a warning, not an error, so a theme written for a
  newer version still loads. This is deliberately different from the bus
  and device files, where an unknown key stops startup.
- `format` lets the layout change later. A file with a higher format than
  the program knows is refused with that reason.

#### Resolution

```
theme file ─> ThemeSource (partial, as written)
                 │  merge onto base chain, then resolve references and the ramp
                 v
              Theme (every token a concrete value) ─> egui Style + custom widgets
```

- `Theme` is a plain struct with one field per token. Code reads
  `theme.color.panel.raised`; a misspelt token does not compile.
- Resolution is a pure function with specific errors: bad colour, unknown
  reference, reference loop, base loop, base not found, wrong type,
  format too new. Every error names the file and the token.
- A theme that fails is not applied. It is listed in the picker as
  unavailable, with the reason. The application never fails to start
  because of a theme: it falls back to the built-in dark theme.
- Built-in themes must meet a contrast ratio of 4.5:1 for `text.primary`
  and `text.secondary` on each `panel` token, for `text.on_accent` on the
  accent colours, and for `control.text` on the control backgrounds
  (`text.disabled` is exempt by convention); a test checks it. A user theme that falls short loads,
  with a warning in the picker.

#### Applying a theme

- Standard egui widgets are themed by mapping tokens onto `egui::Style`:
  panel and window fills, the five widget states, selection, text
  colours, error and warning colours, spacing, corner radius, and text
  sizes. One function does this, and it is the only place that knows
  egui's style structure.
- Custom drawing (canvas, icons, tray, status bar) reads the `Theme`
  directly.
- **Switching at runtime.** Choosing a theme resolves it, stores the
  result, and sets the egui style; the next frame is drawn with it.
  Nothing is restarted and the cyclic task is not involved. The choice is
  saved and restored at the next start.
- The picker lists built-in themes first, then user themes by name. Two
  themes with the same name: the user's wins and the picker says so.
- No colour or size literal appears outside `vc-theme`. `cargo xtask ci`
  gains a check that fails on `Color32::from_*`, named `Color32`
  constants, and bare numeric spacings in `apps/vc-operator`.

#### User themes, import, export

- User themes live in the per-user configuration directory
  (`~/.config/vacuumcore/themes/` on Linux, the platform equivalent
  elsewhere), one file each. They are read at startup and by "Reload
  themes"; files are not watched.
- **Import** takes a JSON file from a file dialog, checks that it
  resolves, and copies it into that directory. A file that does not
  resolve is not copied, and the reason is shown. An existing user theme
  of the same name is never overwritten: the import is refused.
- **Export** writes a theme to a chosen path in one of two forms:
  *as written* (the partial file, still depending on its base) or
  *standalone* (every token, concrete, with `base` set to the nearest
  built-in so it loads anywhere). Exporting a built-in theme standalone
  is how a user gets a complete template to edit.
- New dependencies, to be recorded in `docs/decisions.md` in 4.2 and 4.4:
  `serde_json` for theme files, a file-dialog crate (`rfd` is the
  candidate; check that it works under both X11 and Wayland on the
  target), and either `directories` or a few lines reading
  `XDG_CONFIG_HOME`.

### Systems and layout

Goal 3's device file is a flat list of devices, each with an optional
`system` key that names the system it belongs to; a device's full name is
`<system>.<name>` and device names are unique within a system. Goal 4 adds
`[[system]]` entries that declare those systems. Membership stays on the
device, so existing device entries do not change and a device is moved to
another system by changing one key.

```toml
# configs/demo-tool/devices.toml
[[system]]
name = "chamber"
title = "Chamber"

[[system]]
name = "gasbox"
title = "Gas box"

[[device]]
name = "v_gate"
system = "chamber"
type = "valve"
# ...
```

Checked at load: system names are unique and contain no `.`; a device
that names a system names a declared one; once any `[[system]]` is
declared, every device names one. Systems are listed in file order. A
file with no `[[system]]` entries loads as in Goal 3, and the GUI shows
its devices grouped by their `system` label, or in one system called
"Tool" for those with none.

A system has no behaviour in this goal. It is a group and a drawing.

From Goal 14 the layout is `layout.json`, saved through the gateway by
the Manual tab's layout editor, with the same keys and a `note` in place
of comments (D154, D155); a `layout.toml` is converted once with
`cargo xtask`. This section describes the file as Goals 4 to 13 have it.

```toml
# configs/demo-tool/layout.toml
[system.chamber]
grid = [24, 14]

[[system.chamber.device]]
name = "v_gate"                   # the device's name within the system
at = [9, 6]
rotate = 90                       # 0, 90, 180, 270
value = "right"                   # where a reading goes: right (default),
                                  # left, above, below

[[system.chamber.shape]]
kind = "rect"                     # rect | line | text
from = [10, 3]
to = [16, 9]
label = "Chamber"

[[system.chamber.shape]]
kind = "line"
points = [[4, 6], [9, 6]]
```

- The format is VacuumCore's own (clean-room rule).
- A device in a system with no place in the layout is put in a row along
  the bottom of the canvas and reported once at startup, so a missing
  layout entry never hides a device. A layout entry for a device that is
  not in that system is ignored with the same report, so moving a device
  to another system needs a change to the device file only.
- With no layout file at all, every system is drawn as a plain grid of
  icons. The application is usable before anyone draws anything.

### Device types

Each type follows the Goal 3 pattern: a state machine in `vc-device` with
its own tests and no bus, a section of the device file, a simulator
model, then an icon and a tray. Any state with a timeout reports how long
the transition took.

**Valve with open and closed inputs; valve with no inputs.** From Goal 3.
This goal adds their icons. A valve without inputs is drawn with a marker
that its position is assumed, not sensed.

**Pressure gauge.** One analog input.

- No commands. States: `Ok`, `UnderRange`, `OverRange`, `Invalid`.
- Converts the input to pressure. Either the linear scale from the bus
  file, or a log conversion in the device (`volts_per_decade`,
  `offset_v`), which is where Goal 2 said non-linear conversions belong.
- Status: pressure, unit, state. The device file's `unit` is the unit the
  gauge's curve is written in: `Torr` (the default), `mTorr`, `mbar`, or
  `Pa`.
- The icon is a dial. Reading, it carries the vacuum symbol, a V with a bar
  across it; under range a V, over range an inverted V, invalid a cross.
- The value is shown beside the icon and in the tray, converted to the
  operator's choice in Settings. The default is Torr and mTorr: three
  figures in Torr from 1 Torr up (`760 Torr`, `1.23 Torr`), three figures
  in mTorr from 1 to 999 mTorr (`12.5 mTorr`), and scientific notation in
  Torr below 1 mTorr (`5.00e-4 Torr`). The other choices are scientific
  notation in Torr, mbar, or Pa.

**MFC.** Analog setpoint out, analog readback in.

- Commands: `SetFlow(value)`, `Reset`. A setpoint of zero is off.
- States: `Idle`, `Settling`, `Controlling`, `Fault`.
- `Settling` is timed. It ends when the readback has been within
  `tolerance` of the setpoint for `settle_ms`, and the device reports the
  settling time. `settle_timeout_ms` without that is `SettleTimeout`.
- In `Controlling`, a readback outside tolerance for longer than
  `deviation_ms` is a `Deviation` fault. A new non-zero setpoint goes back
  to `Settling`.
- An invalid readback while flowing is an `IoInvalid` fault; while idle it
  only shows as no flow.
- `on_fault`: `"zero"` (the default) or `"hold"`. Bus loss zeroes the
  setpoint either way. Reset leaves the MFC `Idle` at zero.
- Config: `setpoint` (analog output) and `flow` (analog input), both scaled
  in flow units in the bus file; `full_scale`; `tolerance_pct`, in % of
  full scale; `settle_ms`, `settle_timeout_ms`, `deviation_ms`; `unit`
  (default: the scale's).

```toml
[[device]]
name = "mfc_ar"
system = "gasbox"
type = "mfc"
setpoint = "ao.ar_setpoint"
flow = "ai_mfc.ar_flow"
full_scale = 200.0             # sccm; a setpoint is clamped to 0..full_scale
tolerance_pct = 2.0            # of full scale: here ±4 sccm
settle_ms = 300
settle_timeout_ms = 5000
deviation_ms = 1000
on_fault = "zero"              # or "hold"
```

- The icon is a box with a flow arrow: inactive fill idle, the moving
  colour while settling, the active fill controlling, a cross in fault.
  The reading is flow over setpoint, `98.4 / 100.0 sccm`. The tray has a
  setpoint field beside Set flow, sent on the button or Enter; it shows the
  device's setpoint until edited. Flow off sends a setpoint of zero and is
  disabled while the MFC is idle.

**Turbo pump.** One digital output (start), two digital inputs (at speed,
accelerating).

- Commands: `Start`, `Stop`, `Reset`.
- States: `Stopped`, `Accelerating`, `AtSpeed`, `Decelerating`, `Fault`.
- `Accelerating` is timed by `accel_timeout_ms` and reports the time to
  reach speed. There is no input for "stopped", so `Decelerating` lasts a
  configured `rundown_ms`, the same way a valve with no inputs travels.
- Faults: `AccelTimeout`; `SpeedLost` (at speed drops while `AtSpeed`);
  `InputConflict` (both inputs on); `IoInvalid`. `SpeedLost` and
  `InputConflict` ride out `input_filter_ms` (default 50 ms).
- `on_fault`: `"off"` (the default) or `"hold"`. Bus loss switches the
  output off either way.
- Settled with the operator (D46): the accelerating input is optional and
  only shown and checked for conflicts, so only at speed ends
  `Accelerating`; Stop while accelerating still waits the whole rundown;
  Start during the rundown accelerates again with a fresh timeout; Reset
  switches the output off and runs down before `Stopped`. Since D174 it
  begins with a rundown after a program start too.

```toml
[[device]]
name = "tmp"
system = "chamber"
type = "turbo_pump"
output = "do.ch5"                 # start
at_speed_input = "di.ch7"
accelerating_input = "di.ch8"     # optional
accel_timeout_ms = 15000
rundown_ms = 5000
on_fault = "off"                  # or "hold"
```

- The icon follows the turbo pump icon of the operator's own
  OpenToolController icon set: a circle, a line on each side from low on
  the circle up to its side, and two circles at the centre. The inactive
  fill stopped, the active fill at speed, the rotor circle filled
  accelerating and hollow decelerating (both in the moving colour), a
  cross in fault. The tray has Start and Stop, Reset in fault, and the time it last
  took to reach speed.

**RF generator.** The Advanced Energy RFG 1250 is the first example. Its
interface here is taken from the public Advanced Energy RFG 1251 user
manual (5706058-A), because the 1250 manual was not found online; Advanced
Energy's retrofit data sheet lists the RFG/RFDS 1250 with the same 25-pin
"RFG type" analog interface. The state machine is written against signal
roles, not the model, so any difference found on the real unit is a
device-file change (a different scale, a missing optional input), not a code
change.

Interface as the manual describes it (rated 1250 W into 50 Ω, output range
6.25 to 1250 W). Analog signals are 0 to 10 V; digital signals are
opto-coupled, with inputs high at 4 to 30 V and outputs open-collector
transistors that conduct when asserted:

| Role | Direction | Signal | Meaning |
|---|---|---|---|
| `rf_on` | out (digital) | RF PWR ON, pin 4 | RF enabled while high; open or low disables |
| `setpoint` | out (analog) | SETPOINT, pin 5 | 0 to 10 V is 0 to 1250 W |
| `forward` | in (analog) | FWD/DELV PWR MONITOR, pin 3 | 0 to 10 V is 0 to 1250 W |
| `reflected` | in (analog) | REFL PWR MONITOR, pin 2 | 0 to 10 V is 0 to 1250 W |
| `rf_status` | in (digital) | RF STATUS, pins 20 and 7 | asserted: RF power is present at the output |
| `ac_on` | in (digital, optional) | AC ON, pins 24 and 11 | asserted: ac power is available in the generator |
| `overtemp` | in (digital, optional) | OVERTEMP, pins 22 and 9 | asserted: overtemperature detected |
| `at_limit` | in (digital, optional) | SETPOINT STATUS, pins 14 and 1 | asserted: an internal power limit is active; with RF on, released means at setpoint |

Not modelled: the interlock loop (pins 10 and 23), which is hardwired and
belongs to the machine's safety circuit, not to VacuumCore; the CEX lock
output; and the power regulation mode input (pin 8), which is left open so
the generator regulates forward power. Whether an asserted output reads
as 1 or 0 at the terminal depends on how it is wired, so each digital
input has an `active_low` key in the device file.

The bench has two analog inputs, so on the bench forward power uses the
existing `ao.ch1` to `ai.ch1` loopback wire, reflected power is played
into `ai.ch2` through `ao.ch2`, and RF present is played by a relay (see
the table at the top).

- Commands: `SetPower(value)`, `RfOn`, `RfOff`, `SetMode(forward | load)`,
  `Reset`. `SetPower` is in watts: 0 W, or clamped to 6.25 to 1250 W.
  `RfOff` switches RF off; 0 W with RF on is on at zero output.
- States: `Off`, `Ramping`, `On`, `Fault`.
- `Ramping` is timed: forward power within `tolerance` of the setpoint
  and, if present, `rf_status` asserted, inside `ramp_timeout_ms`; the time
  is reported.
- Faults: `RampTimeout`; `ReflectedHigh` (reflected power above a limit
  for longer than a set time); `Overtemp` and `NotReady` (from the optional
  inputs; `NotReady` is `ac_on` released when RF is commanded on); `RfLost`
  (`rf_status` released while `On`); `IoInvalid`.
- A fault always switches RF off and sets the setpoint to zero. There is no
  `"hold"` or `"on"` for this device. Shutdown, bus loss, and every other
  exit path do the same.
- This is equipment protection. The generator's own interlock and the
  machine's safety circuit remain the safety functions.
- Settled with the operator (D47): the tolerance is a share of the setpoint
  with a floor in watts; forward power out of tolerance for `deviation_ms`
  while `On` is a `PowerDeviation` fault; `SetPower` while off only stores
  the setpoint; a new `SetPower` while on ramps again. Revised at the
  operator's request: 0 W is a real setpoint, the one it starts with and
  returns to after a fault or Reset, so `RfOn` is always accepted outside a
  fault; RF status is expected only above 0 W.
- Regulation (D48): `regulation = "forward"` (the default) or `"load"` when
  the generator is wired for one, or `"selectable"` with a
  `regulation_output` that selects load, as on an Advanced Energy
  Paramount. A selectable mode switches only with RF off, starts at
  forward, and returns to forward after a fault, a Reset, All off, or a
  lost bus (the last two since D175). In load mode the
  power monitor input reads delivered power, so the same input is compared
  with the setpoint and the reading is labelled `load`.
- `at_limit` is shown, not acted on. `Overtemp` faults in any state;
  `NotReady`, `RfLost`, and `ReflectedHigh` only with RF on.

```toml
[[device]]
name = "rf"
system = "chamber"
type = "rf_generator"
rf_on = "do.ch6"
setpoint = "ao_rf.setpoint"       # all three scaled in W in the bus file
forward = "ai_rf.forward"
reflected = "ai_rf.reflected"
rf_status = "di_rf.ch1"           # the four status inputs are optional
ac_on = "di_rf.ch2"
overtemp = "di_rf.ch3"
at_limit = "di_rf.ch4"
active_low = ["overtemp"]         # inputs that read 0 when asserted
regulation = "selectable"         # or "forward" (default) or "load"
regulation_output = "do.ch7"      # on selects load...
regulation_load_level = "on"      # ...or "off" for the other way round
min_power = 6.25
max_power = 1250.0
tolerance_pct = 2.0               # of the setpoint...
min_tolerance_w = 5.0             # ...but never tighter than this
ramp_timeout_ms = 3000
deviation_ms = 1000
reflected_limit_w = 100.0
reflected_ms = 500
```

- The icon is the AC source symbol, a circle with one cycle of a sine: the
  inactive fill off, the active fill on, the moving colour ramping, a cross
  in fault. The reading is forward over setpoint and reflected,
  `fwd 498 / 500 W, refl 15 W` (`load` in load mode). The tray has a
  setpoint field beside Set power, RF on, RF off, Regulate forward and
  Regulate load for a selectable mode, and Reset in fault.

### API types (in `vc-api`)

```rust
enum DeviceCommand {
    // Goal 3: Actuate, Return, Open, Close, Reset
    Start, Stop,
    SetFlow(f32),
    SetPower(f32), RfOn, RfOff,
}

enum DeviceKind { TwoPosition, Valve, Gauge, Mfc, TurboPump, RfGenerator }

enum DeviceStatus {            // still Copy and fixed size
    // Goal 3: TwoPosition(..), Valve(..)
    Gauge(GaugeStatus), Mfc(MfcStatus), TurboPump(TurboStatus), RfGenerator(RfStatus),
}

struct SystemDescription { name: String, title: String, devices: Vec<DeviceId> }
```

- `DeviceDescription` gains, for commands that take a value, the unit and
  the allowed range, so the tray can label and limit its number field.
  The cyclic task clamps the value regardless.
- A value that is not a number is rejected and counted, as for
  `SetAnalog`.
- `DeviceCommand` holds `f32` from this goal, so it stops being `Eq`
  (`PartialEq` only); the cyclic task's pending-command comparison changes
  to match.
- The descriptions cross once at startup. The layout does not cross: it
  is a GUI file.

### Simulator

One model per device type, configured next to the existing links, so the
demo tool behaves plausibly with no hardware:

- valve: the Goal 3 actuator model
- MFC: readback follows setpoint with a first-order lag, an analog
  `[[sim.link]]` with `lag_ms` (its time constant)
- turbo pump: accelerating on while spinning up, at speed after a set time
  (`[[sim.pump]]` with `accel_ms` and `rundown_ms`)
- RF generator: forward follows setpoint while RF is on; reflected is a
  set fraction of forward (`[[sim.rf]]` with `reflected_pct` and `lag_ms`;
  RF status follows RF on)
- gauge: a value set from the command line or a test

Each model has a way to be held or broken so every fault can be produced
without hardware. There is no model of the vacuum itself: opening a valve
does not change a gauge. That needs a chamber model and is not in this
goal.

### Tests

- State machines: unit tests in `vc-device`, as in Goal 3.
- Theme: unit tests for parsing, inheritance, references, the ramp,
  every error, and the contrast rule. A round-trip test: export
  standalone, import, resolve, and compare with the original.
- Application: `egui_kittest` against the demo tool on the simulator,
  through accessible labels. Each test runs under both built-in themes.
- No image snapshot tests: they need the `wgpu` renderer, which D15
  leaves out. Revisit if visual regressions become a problem.

## Steps

- [x] **4.1 Decisions and the RF generator's signals.** Done 2026-11-23.
  The RF interface and bench mapping are written above, the open questions
  are settled (decision D34), and the plan is revised against Goal 3.
  *Check:* this document leaves no signal, scaling, or decision open.
- [x] **4.2 `vc-theme`.** Done 2026-11-23. Tokens, the file format, the built-in light and
  dark themes, inheritance, references, the accent ramp, resolution
  errors, the contrast rule, the mapping onto `egui::Style`.
  *Check:* unit tests as listed under Tests; a partial theme that sets
  only an accent seed resolves to a complete theme.
- [x] **4.3 Application shell.** Done 2026-11-23, apart from the manual
  check on a development machine. `apps/vc-operator`: the five tabs
  (Maintenance embeds the raw I/O panel, which moves out of `vc-bench` into
  a shared crate, `vc-panel`, so both applications draw the same panel),
  the status bar, the cyclic task hosted in-process on the simulator, the
  theme applied everywhere, the theme picker, the saved choice. The
  literal check in `cargo xtask ci`.
  *Check:* `egui_kittest`: every tab opens; switching theme changes the
  style in the next frame with the task still running; the choice is
  restored on restart. Manual check on a development machine.
- [x] **4.4 User themes.** The themes directory, reload, import, export
  in both forms, the unavailable-theme listing.
  *Check:* tests against a temporary directory: a partial theme appears
  in the picker and applies; a broken one is listed with its reason; an
  exported standalone theme imports and resolves to the same values.
  *Result (2026-11-23):* the tests above pass. Import, both exports, and
  cancelling a dialog were checked by hand on the target (X11, XFCE, with
  `xdg-desktop-portal-gtk`). Not checked: the dialogs under a Wayland
  session, because the target runs X11.
- [x] **4.5 Systems, layout, and the demo tool.** `[[system]]` in the
  device file, the layout file, `SystemDescription`, `configs/demo-tool/`
  with a chamber and a gas box using the Goal 3 valves.
  *Check:* unit tests for each kind of bad file; a Goal 3 device file
  still loads; the demo tool starts on the simulator.
- [x] **4.6 Manual tab, tray, and valves.** Done 2026-11-23; checked
  on screen on the target. The canvas, subtabs, static
  shapes, the valve icons, selection, the tray, the Alarms list.
  *Check:* `egui_kittest`: clicking a valve opens the tray with Open and
  Close; Open shows Opening with elapsed and timeout, then Open with a
  time; a forced fault shows on the icon, in the tray with Reset, and in
  Alarms; Reset clears all three.
- [x] **4.7 Pressure gauge.** Done 2026-11-24; bench-checked and checked
  on screen. State machine and tests, config, simulator model, icon,
  tray, pressure display, and an alarm while invalid (D40 to D42).
  *Check:* unit tests including the log conversion at known points;
  the icon follows a simulated value; bench check through `ao.ch2`.
- [x] **4.8 MFC.** Done 2026-11-24; bench-checked with a meter and checked
  on screen (D43 to D45). As 4.7.
  *Check:* unit tests for settling, the reported settling time, both
  faults, and both `on_fault` settings; setpoint entry from the tray;
  bench check on the loopback with a meter on the output.
- [x] **4.9 Turbo pump.** Done 2026-11-24; bench-checked and checked on
  screen (D46). As 4.7.
  *Check:* unit tests for every state and fault and the reported
  acceleration time; bench check with the hardware test playing the two
  inputs through the relays.
- [x] **4.10 RF generator.** Done 2026-11-25; bench-checked with a meter,
  `kill -9` checked, and checked on screen (D47, D48). As 4.7, against the
  signal list from 4.1.
  *Check:* unit tests for every state and fault; RF is off in every
  fault and on every exit path; bench check.
- [x] **4.11 On the target.** Run `vc-operator` on the bench machine with
  `--rt`, with the bench as a small tool (`configs/bench-mfc.toml` and
  `configs/bench-tool-devices.toml`). Results into `docs/target-setup.md`.
  Pop-out windows were dropped here (D49). Accepted 2026-11-25 with the
  timing criterion **not met**: 230 µs against 200 µs, 0 overruns. The
  bench panel did no worse (267 µs), so the operator is not the cause; the
  spikes and two bus losses followed the desktop waking. More testing is
  owed: see "Follow-up after Goal 4" below.
  *Check:* the acceptance criteria below.

## Acceptance criteria

Application:

- `vc-operator` starts on the simulator with the demo tool on macOS and
  Linux, with no hardware and no configuration beyond the files in
  `configs/demo-tool/`.
- The five tabs are present. Manual shows one subtab per system and one
  icon per device.
- Clicking any device opens a tray showing its state and exactly the
  commands that device accepts. A valve shows Open and Close, and Reset
  when it is in fault.
- A valve commanded open shows Opening with elapsed time against its
  timeout, then Open with the time it took. Its icon changes at each
  step.
- Every device type can be driven through each of its states and each of
  its faults on the simulator, and recovers with Reset.
- A device moved from one system to another in the device file appears
  under the other subtab with no rebuild.

Theme:

- Light and dark themes are built in and selectable.
- Switching theme takes effect on the next frame, with the cyclic task
  running and no command lost.
- A JSON file that sets only `name`, `base`, and an accent seed gives a
  complete, usable theme.
- A JSON file with an error is listed with a reason that names the token,
  and the application keeps running on the previous theme.
- A theme exported from one machine and imported on another looks the
  same.
- The check in `cargo xtask ci` finds no colour or size literal in
  `apps/vc-operator`.

Timing and faults:

- On the target, with `vc-operator --backend igh --rt` running and the
  Manual tab visible, the 10 ms cycle holds for 30 minutes under
  `stress-ng --cpu 2 --io 1 --vm 1`: zero overruns and a maximum wake-up
  latency under 200 µs (D49; Goal 1 asked for an hour under 100 µs from
  the bench panel).
- Closing the application, `kill -9`, and a cable pull leave every output
  off, as in Goals 2 and 3.

## Follow-up after Goal 4

Left open when step 4.11 was accepted (D50); details in
`docs/target-setup.md`, "The operator on the target":

- Repeat the 30-minute operator run with screen locking and blanking off
  and nobody at the machine, to see whether the 200 µs criterion holds
  without the desktop waking. Goal 6's full run (2026-11-27, blanking off)
  gave 271 µs (D69), so it does not hold even with the screen kept on.
- Record when each latency spike happens (time and cycle, with the
  maximum per minute or every wake-up over a threshold), so a spike can be
  matched with what else the machine was doing. The operator prints only
  the run's single maximum today.
- Find what stalls the machine when the desktop wakes (display, graphics
  driver, or firmware power management), since it can drop the bus.
- Make the EtherCAT reply path robust under load: move the network card's
  interrupt to an isolated core at a higher priority, or build IgH's native
  igb driver for this kernel. Clear the terminals' error counters
  (`ethercat crc`) and watch them during a run.
- `--rt` alone pins the cyclic thread to core 3, the J1900's isolated core;
  this machine needs `--rt-cpu 2`. Make the default fit the target, or
  require the core.

## Settled in step 4.1 (D34)

- **The application's name.** `vc-operator` stays.
- **A raw I/O page.** Yes: a Maintenance tab that reuses the `vc-bench`
  panel, so a signal no device owns can be driven from the operator
  application. The panel moves into a shared crate in step 4.3.
- **What colour "open" is.** Open (active) is the success colour, closed
  (inactive) a sunken neutral, fault the error colour, and shape differs as
  well. Still tokens, so a site can change it in a theme.
- **Pop-out windows.** Kept in scope; built last in 4.11 and dropped there if
  they are not useful on a single-screen tool.

## Revisions in step 4.1

Against Goal 3 as built:

- Systems: Goal 3 already gives each device an optional `system` key and a
  full name `<system>.<name>`. Goal 4 declares systems with `[[system]]`
  entries and keeps membership on the device, instead of a `devices` list
  on the system.
- `DeviceCommand` gains value-carrying variants and loses `Eq`.
- The rule for which commands a device accepts in its current state
  (`accepts`) does not exist yet: Goal 3 has only a per-kind list. It is
  added to each state machine in `vc-device` in step 4.6, for the valve
  first.
- Re-opening the master right after another session can leave devices in
  `Fault` (`IoInvalid`) until Reset (see `docs/target-setup.md`). The
  operator application shows this in Alarms like any fault and does not
  hide it; whether to offer a Reset-all is a Goal 7 question.

## Risks

| Risk | Mitigation |
|---|---|
| The RFG 1250 interface differs from the shape assumed here | Nothing about it is coded before step 4.1 writes the real signal list down |
| Theme tokens multiply until nobody can write a theme | Three layers only; a new token needs a use in the application; a partial theme with one seed colour must stay enough |
| egui's style does not expose something a token wants to control | The mapping is one function; anything it cannot reach is drawn as a custom widget or the token is dropped |
| A user theme makes a fault hard to see | State is shown by shape as well as colour; the contrast warning; the Alarms tab does not depend on the canvas |
| The GUI disturbs the cyclic task | Same separation as `vc-bench`, which has soaked clean; measured again in 4.11 |
| Six device types make the goal too large | Each of 4.7–4.10 is independent and can move to a later goal without touching the others |
| The layout format grows into a drawing program | Three shape kinds; anything more needs a tool that needs it |
| Closing the operator application stops control | Known and accepted until Goal 8 (D28); the status bar says the task is hosted in this process |
