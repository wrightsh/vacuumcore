# Goal 13 — System settings and check results

Status: done (2026-12-16, version 0.13.0). Written 2026-12-14 (D141 to D150)
from two checks the user described: a chamber leak-up rate, and an MFC
flow check by rate of rise. The direction was settled with the user the
same day, in conversation. The table under "Settled so far" says which
choices are the user's and which are proposals of this document. The
user accepted the proposals as written on 2026-12-14, and on 2026-12-15
answered three questions raised when work started (rows 24 to 26): the
fill gauge is a 1 Torr capacitance manometer on a 12-bit input, the MFC
ceiling reads it, and the simulator gains two faults of a gas line.

Written against the repository at 0.12.1 (Goal 12 done on the target
2026-12-14).

## Outcome

A behavior that measures something records the number, and a person can
see how that number has moved over months. The values such behaviors
share (a chamber's volume, the base pressure it is pumped to) are
settings of the system, edited on a screen.

1. **System settings.** A system declares named values with a unit and
   a range: chamber volume, base pressure, the leak-up limit. A tree
   reads one wherever it reads a number today. An Engineer edits them
   on a screen, without opening a behavior.
2. **Windows.** A `wait` can name the window it times ("leak", "fill",
   "hold"), and the run file marks the rows inside it.
3. **Results.** A behavior with a log shape can carry `results`: a rate
   of rise fitted over a window, or a flow calculated from one, each
   with an optional limit. The recorder calculates them when the run
   ends and writes them into the run file and the index.
4. **A leak-up check.** `chamber.leak_check` pumps to base, isolates
   the chamber, times a window, fails if the pressure went too high,
   and records the rate in mTorr/min.
5. **An MFC flow check.** `chamber.flow_check_ar` and `_o2`: for each
   recipe step, pump to base, isolate, measure the leak-up, flow the
   MFC for the step's time, hold, and pump out. Recorded per step: the
   leak-up rate, the flow in sccm with the leak-up subtracted and its
   error against the setpoint, and the rate while holding.
6. **History.** The run list shows a run's results and whether they
   were in limit. A new subtab of Datalog, Results, draws one result
   against the date, with its limit, across every run that has it.

## Not in this goal

Anything in control acting on a result: D135 stands, and a run's
calculated number never fails it, refuses a start, or reaches the
tool's tree. What fails a check while it runs is a gauge threshold in
its tree. A temperature device kind: the gas temperature is a recipe
value. A window between two pressures instead of a time. A rate of rise
as a live reading of a gauge. Results for runs recorded before this
goal. Calculated traces on the chart, and the fitted line drawn over a
window (the chart draws what was recorded). One flow-check tree shared
by every MFC: a behavior per MFC in this goal (see "Risks"). A behavior
that calibrates the chamber volume: the formula is below, to do by
hand. Settings of the tool, and settings that are a choice. An alarm or
a message when a result is out of limit. Retention, trends of readings
outside a run, alarms, whole-tool configuration, and the service split
stay future goals.

A leak-up check says how fast an isolated chamber's pressure rises. It
is a maintenance measurement for the equipment and the process. It is
not a safety function and is never documented as one: whether a gas
line is tight enough for a hazardous gas is settled by hardware and by
procedure, not by this number.

## The measurements

### Leak-up rate

The slope of the pressure over the window, by a least-squares line
through every row in it, in the gauge's unit per minute. A line, not
the two ends, so that one noisy sample does not set the answer. The
first seconds after isolating are mostly the valve's own burst and
outgassing; the tree waits a settle time before the window starts.

In Torr·l/s it is the slope times the volume. The result is recorded in
mTorr/min, which needs no volume and is how a limit is usually written.

### Flow by rate of rise

```
Q [sccm] = V [l] × (dP/dt − leak) [Torr/s] / 760 × 60 000
           × (273.15 + reference) / (273.15 + T)
```

`V` is the system's volume setting, `T` the gas temperature in °C from
the recipe, and `reference` the temperature the MFC's sccm is defined
at: 0 °C by default, a key of the result for an MFC calibrated at
20 °C. The two conventions differ by 7 %, so the key must match the
MFC's data sheet.

What it is worth, for a 50 l chamber at 20 °C:

| | |
|---|---|
| 1 mTorr/min of leak-up | reads as 0.06 sccm |
| 2 mTorr/min against a 100 sccm setpoint | 0.12 % |
| 2 mTorr/min against a 5 sccm setpoint | 2.5 % |
| 1 °C of temperature error | 0.34 % |
| 1 % of volume error | 1 % |

So the leak-up is measured in the same run and subtracted, and the run
fails before any gas flows if it is too high.

### Gauges and resolution

- **Leak-up at base** is read from the chamber's wide-range gauge
  (`g_chamber`). A 1 Torr capacitance manometer on a 12-bit input sees
  only some tens of counts of it, and nothing of the base.
- **The fill and the hold** are read from a 1 Torr capacitance
  manometer (`g_baratron`), which reads the same for every gas. The
  wide-range gauge does not.
- The bench has only 12-bit inputs (EL3062, EL3064). One count of a
  1 Torr gauge is 0.24 mTorr; of a 10 Torr gauge it would be 2.4 mTorr.
  5 sccm into 50 l at 20 °C for 60 s rises 82 mTorr: 340 counts on the
  1 Torr gauge, 34 on a 10 Torr one. So the gauge is the 1 Torr one, and
  the price is that a fill stays below about 0.7 Torr: the MFC's
  interlock stops the flow at 0.9 Torr on the same gauge. The fill time
  is a step parameter, shorter for large flows: 100 sccm into 20 l rises
  0.068 Torr/s, so 7 s; into 50 l, 0.027 Torr/s, so 20 s. A process is
  not limited by this: the throttle valve controls to at most 1 Torr.

### The hold after the fill

With the MFC at zero and its gas valve closed, the chamber is held
isolated and the signed rate recorded. Falling: gas is leaving past the
gate valve, which the leak-up at base cannot show, since that leak
grows with the chamber's pressure. Rising: the MFC or its valve is
letting gas by. A rate outside its limit marks the step's results; it
does not correct the flow.

### Calibrating the volume by hand

Run a flow check with an MFC that is trusted, with the volume setting
at a first estimate. The true volume is the estimate times setpoint
over recorded flow. Enter it, run again, and the error is near zero.
Fixtures and a chuck change the volume; the setting belongs to the
chamber as it is used.

## Design for this goal

### Where things live

```
crates/vc-api           + settings: the declaration, the table, the
                          registry id; a window's number in the row;
                          the result spec and record; results in
                          RunSummary
crates/vc-bt            + a `wait` carries a window number and hands it
                          to the caller while it runs
crates/vc-config        + `settings` in a system's behavior file,
                          `{ "setting": … }` where a number is read,
                          `window` on a wait, `results`: parse, check,
                          compile; settings.json
crates/vc-system        + reading a setting in a tick; the window in
                          the row's flags
crates/vc-rt            + the settings table on the load ring
crates/vc-gateway       + settings.rs: the library and `settings.save`;
                          results.rs: the calculation; recorder: the
                          results in the footer and the index; runs:
                          listing results
crates/vc-io            + the simulator: a linear gauge on the chamber,
                          a gas temperature, a gas line's two faults
apps/vc-operator        + Settings: a table per system; datalog: the
                          results of a run, the Results subtab;
                          behaviors: settings, windows, and results in
                          the properties
configs/demo-tool       + settings, `g_baratron`, the MFC interlocks,
                          `leak_check`, `flow_check_ar`, `flow_check_o2`,
                          two recipes
```

No new dependency.

### Words

| Word | Meaning |
|---|---|
| Setting | A named value of a system, declared with the system's behaviors and edited at Engineer |
| Window | The rows of a run while one named `wait` runs |
| Result | A number calculated from a window's rows when the run ends |
| Verdict | In limit, out of limit, or no limit: written with the result, from the limit in force when the run ended |
| Check | A behavior whose purpose is its results. Not a new kind of behavior |

### System settings (D141, D142)

**Declared** in the system's behavior file, beside `states`, and saved
with it at Admin: what a setting is belongs to the tool's definition.

```json
{ "states": [ … ],
  "settings": [
    { "name": "volume", "title": "Chamber volume", "type": "float",
      "unit": "l", "min": 1, "max": 500, "default": 20 },
    { "name": "base_pressure", "title": "Base pressure", "type": "float",
      "unit": "Torr", "min": 1e-7, "max": 1e-3, "default": 5e-5 },
    { "name": "leak_time", "title": "Leak-up time", "type": "time",
      "min": 10, "max": 3600, "default": 60 }
  ],
  "behaviors": [ … ] }
```

- Types `float` and `time`, with the keys a recipe parameter has. At
  most 32 for a system. `tool.json` has none.
- **Read** as `{ "setting": "base_pressure" }` wherever a tree may read
  `{ "param": … }` of the same type: a command's value, a gauge
  threshold, a wait's time, a timeout. Also in `on_abort` and
  `on_hold`, which read no recipe parameter. A result reads one too.
- **Checked** as a recipe parameter is: its range must lie inside the
  range of every place it is bound to (`DeviceKind::value_range`), and
  the file's check refuses an unknown setting, another system's, and
  the wrong type, with the owner, the behavior, the node, and the key.

**Valued** in `settings.json`, beside the behaviors directory, one file
for every system, written only by the gateway:

```json
{ "chamber": { "volume": 48.5, "base_pressure": 5e-5 } }
```

- A setting with no value in the file has its default, and the screen
  says "default" beside it. A value outside its range, an unknown name,
  or an unknown key stops startup with the system and the name: nothing
  is clamped.
- **`settings.save`**, target a system, default level **Engineer**
  (the user's choice); `access.toml` can change it like any command. It
  checks every value, writes the file, and loads the task in one step.
  The log entry names each setting that changed with its old and new
  value.
- **Refused** while a behavior of that system is Running, Held, or
  Aborting, as a behavior load is: a value never changes under a run.
- **In the cyclic task** a system's settings are a fixed array of 32
  numbers, arriving on the load ring. Reading one in a tick is an
  index. Nothing allocates.
- **In a run file** the header gains `settings`: every setting of the
  system with its value at the start. The table of values that differ
  between runs (D140) lists them with the recipe's.
- **The screen:** the Settings window gains a category, "System
  settings": for each system a table of title, value, unit, range, and
  default, with Save. Open to everyone to read (D61).

### Windows (D143)

```json
{ "kind": "wait", "title": "Leak-up", "ms": { "setting": "leak_time" },
  "window": "leak" }
```

- A key of a `wait`, with or without `while`. A name is unique within a
  behavior, unless the wait is under a `steps` node, where each step
  has its own window of that name. At most 15 names in a behavior. Not
  in `on_abort` or `on_hold`.
- While the wait runs, bits 1 to 4 of the row's `flags` hold the
  window's number, from 1; 0 outside a window. The flags are already
  part of what makes a row an edge (D134), so a window's first and last
  rows are exact at any period.
- The header gains `windows`: the names in order.
- The run file stays **format 1**: the bits were written as 0 and no
  reader of 0.12 looks at them. Step 13.4 checks that the 0.12 reader
  draws a file with windows; if it does not, the format is 2.
- For a counting wait the window is the rows where it counts and where
  it waits out a grace time, both. Results use only rows whose counted
  time advanced.
- The chart shades a window and names it, as it does a hold.

### Results (D144 to D147)

```json
"results": [
  { "name": "leak_rate", "title": "Leak-up rate", "kind": "rate",
    "variable": "g_chamber.pressure", "window": "leak",
    "unit": "mTorr/min", "max": { "setting": "leak_rate_limit" } },
  { "name": "flow", "title": "Flow", "kind": "flow",
    "variable": "g_baratron.pressure", "window": "fill",
    "subtract": "leak_rate",
    "volume": { "setting": "volume" },
    "temperature": { "param": "temperature" },
    "reference_c": 0,
    "expected": { "param": "flow" },
    "tolerance_pct": { "setting": "flow_tolerance" } },
  { "name": "hold_rate", "title": "Rate while holding", "kind": "rate",
    "variable": "g_baratron.pressure", "window": "hold",
    "unit": "mTorr/min",
    "min": { "setting": "hold_rate_min" }, "max": { "setting": "hold_rate_max" } }
]
```

- A key of a system behavior that has a `log`; each `variable` must be
  an entry of that log. At most 16 results.
- **`rate`:** the least-squares slope over the window, signed. `unit`
  is the variable's pressure unit, or mTorr or Torr for either, per
  `s` or `min`. Optional `min` and `max`.
- **`flow`:** the formula above, in sccm. The variable must be in Torr
  or mTorr. `subtract` names a `rate` result of the same run and step.
  `volume` in litres and `temperature` in °C are each a number, a
  setting, or a recipe parameter. With `expected`, the error in % is
  recorded too, and `tolerance_pct` is its limit.
- **Per step.** A result whose window is under the `steps` node has one
  value for each step; otherwise one for the run.
- **Calculated by the recorder** when the run ends, in its own thread,
  from the file's rows, in `f64`. A function of a header and rows with
  no clock and no screen, so it is tested with files.
- **No value**, with the reason in words, when: the run did not end
  Succeeded; rows were lost inside the window; the window has fewer
  than 10 rows; a value in it is NaN; a result it subtracts has none.
  Never a number from part of a window.
- **Limits and verdicts (D146).** A limit is a number or a setting,
  read when the run starts. The record keeps the limit beside the
  value and a verdict: in limit, out of limit, or no limit. An old run
  keeps its verdict when the limit is changed later. A verdict marks a
  record. It never fails a run.
- **In the file.** The header gains `results`: the specs, with every
  setting and parameter already a number, so a file says how its
  numbers were made. The footer gains `results`: for each result and
  step its value, unit, expected value and error, limit, verdict or
  the reason for no value, and what went into it (the slope, the rows
  used, the window's length, the volume, the temperature, what was
  subtracted). The index's end line gains the names, steps, values,
  units, expected values and errors, limits, verdicts, and reasons.
  All are keys an older reader ignores.

### What fails a check while it runs

The tree, with nodes it already has: after the leak-up window a `check`
that the gauge is below a setting, the pressure allowed at the end of
the window. A failure runs `on_abort` before a gas valve opens. This
threshold and the recorded rate's limit are two settings, and a person
sets them to agree: with a base of 5e-5 Torr and 60 s, 2 mTorr/min is
2.05e-3 Torr. The Settings screen shows them next to each other.

### The demo tool

**Devices.**

- `g_baratron`: a gauge, linear, 0 to 1 Torr, on the chamber, on a
  free 12-bit channel (`ai_ll.ch2` in the demo). The simulator's chamber
  gains a second, linear gauge output.
- The interlock of `mfc_ar` and `mfc_o2` changes (the user's choice):
  `mfc.set_flow` requires `g_baratron` below 0.9 Torr, and its trip sets
  the flow to zero above it. The capacitance manometer, not the
  wide-range gauge, whose reading of argon at that pressure depends on
  the gas and could stay below the limit. It no longer requires the gate
  valve open and the turbo at speed, which made a flow check impossible.
  RF keeps its interlock. Equipment protection, not a safety function.
- The simulator's chamber gains `temperature_c`, 20 by default: a gas
  line's sccm is taken at 0 °C and enters at that temperature. Today
  it has none, which is 0 °C.
- The simulator's gas line gains two faults, simulator only, for the
  acceptance runs: `delivers_pct` (100 by default), the share of its
  readback that enters the chamber, so an MFC can read 5 % above what it
  delivers; and `passing_sccm` (0 by default), gas that enters whatever
  the MFC and the valve do, as an MFC or valve letting by. Each can also
  be set from the command line, as `--sim-force` is.

**Settings of the chamber.** `volume` (20 l, the simulator's),
`base_pressure` (5e-5 Torr), `crossover_pressure` (0.05 Torr),
`leak_settle` (5 s), `leak_time` (10 s), `leak_max_pressure`
(1.2e-2 Torr), `leak_rate_limit` (10 mTorr/min; the simulator leaks
7.5), `hold_time` (10 s), `hold_rate_min` and `hold_rate_max`
(−5 and 15 mTorr/min, around the simulator's 7.5), `flow_tolerance`
(2 %).
The leak-up and the hold are 10 s each (the user's choice, 2026-12-15,
after the first look at the screens; first designed as 60 and 30 s), so
a check of four points takes about three minutes; a tool that wants
more rows in a window raises them on the Settings screen.

`chamber.pump_down` reads `crossover_pressure` where it has 0.05.
`chamber.process` keeps `base_pressure` as a recipe value: a recipe may
ask for its own.

**`chamber.leak_check`**, no recipe, logging `g_chamber.pressure`:

```
sequence
  set_state leak_checking
  check       gate open, turbo at speed
  wait_until  g_chamber below base_pressure
  command     close gate valve
  wait        leak_settle
  wait        leak_time                      window "leak"
  check       g_chamber below leak_max_pressure
  command     open gate valve
  set_state   high_vacuum
on_abort: all( open gate valve ), set_state check_aborted
```

The gate valve's own interlock (below 0.1 Torr) still decides whether
it opens; if it does not, `on_abort` fails and the state is `unknown`.

**`chamber.flow_check_ar`** and **`_o2`**, logging `g_chamber.pressure`,
`g_baratron.pressure`, and the MFC's setpoint and flow. Recipe shape:
run `temperature` (°C, 0 to 100, default 20) and `settle` (time); step
`flow` (sccm, the MFC's range) and `time` (the fill time).

```
sequence
  set_state flow_checking
  steps
    sequence
      wait_until  g_chamber below base_pressure
      command     close gate valve
      wait        leak_settle
      wait        leak_time                    window "leak"
      check       g_chamber below leak_max_pressure
      command     open gas valve
      command     mfc.set_flow {flow}, until controlling
      wait        {settle}
      wait        {time}  while mfc controlling  window "fill"
      command     mfc.set_flow 0, until idle
      command     close gas valve
      wait        2 s
      wait        hold_time                    window "hold"
      pump out: close foreline valve, open roughing valve,
                wait_until g_chamber below crossover_pressure,
                close roughing valve, open foreline valve,
                open gate valve
  set_state high_vacuum
on_abort: all( flow to zero, close gas valve ), set_state check_aborted
```

- Each step is whole: its own base, leak-up, fill, hold, and pump-out,
  so the pressure never adds up over steps and each step's flow has its
  own leak-up subtracted.
- A fill that reaches 0.9 Torr trips the flow to zero, the counting
  wait loses `controlling`, the run fails, and there is no result. The
  fill time is chosen for the flow, to end near 0.6 Torr with the
  settle time: 100 sccm into 20 l rises 0.068 Torr/s, so 7 s.
- `on_abort` leaves the chamber isolated with gas in it, in
  `check_aborted`. `chamber.pump_down` brings it back. It does not pump
  out itself: an `on_abort` that opens a roughing valve from any point
  of the tree is not "toward rest".
- The pump-out leaves the turbo running on a closed foreline while the
  chamber is roughed, as the demo's one pump requires. A real tool has
  its own way; the tree is the tool's to write.

**Recipes.** `ar_points` (20, 50, 100, 150 sccm, with fill times of
40, 15, 7, 4 s) and `o2_points` (10, 25, 40, 50 sccm, with 75, 30, 18,
15 s), both with a settle of 2 s, for the simulator's 20 l. At 150 sccm
the window is 40 rows at 100 ms. A bench or a tool with another volume
writes its own fill times.

### Screens

**The run list and a run (D148).**

- A row gains its results in short: the number of results, and a mark
  when any is out of limit or has no value. A new filter: "out of
  limit".
- With one run selected, a table under the chart lists each result by
  step: value, unit, expected, error, limit, verdict, and on a second
  line what went into it.
- `run_data.export` writes the results into the run's JSON file, which
  already has the footer, and a `<run id>-results.csv`.

**The Results subtab (D149).**

```
┌ Commands │ Process data │ Results ─────────────────────────────────┐
│ System   [chamber ▾]     ┌ Flow error, % ───────────────────────┐  │
│ Behavior [flow_check_ar▾]│  2 ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─   │  │
│ Result   [Flow        ▾] │      •   •  •    •   •  •   ○        │  │
│ Show     [error %     ▾] │ −2 ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─   │  │
│ From … to …              │   Sep      Oct      Nov      Dec     │  │
│ Series   ☑ 20 ☑ 50 ☑ 100 └──────────────────────────────────────┘  │
│ Date        Recipe     Step  Value   Expected  Error   Verdict     │
│ 12-14 09:02 ar_points  100   99.2    100       −0.8 %  in limit    │
└────────────────────────────────────────────────────────────────────┘
```

- A point for each run and step that has the chosen result, against
  the run's start. The last 90 days at first.
- **Series:** one for a result of the run. For a result per step, one
  for each expected value (each setpoint), or for each step number when
  the result has no `expected`.
- **Show:** the value, or the error in % for a result with `expected`.
- **Limits** are drawn as lines that step where a run recorded a
  different limit. A point out of limit is drawn in the error colour
  and a run with no value as a mark on the axis with its reason.
- Selecting a point selects its row in the table; "Open run" goes to
  Process data with that run selected.
- Export writes the table as CSV, through `run_data.export`.
- It reads the indexes only. A month's index written again from its
  files (D137) carries the results, since they are in the footers.
- Drawn with `egui_plot` and the series colours of Goal 12. New theme
  tokens only for the limit line and the out-of-limit point.

**The Behaviors tab.** A system's properties gain its settings (declare,
remove, reorder, at Admin). A behavior's properties gain its results
under the log shape, and a `wait` node's its window. A number field
that can be a parameter can be a setting.

### Files that change

Behavior files gain `settings` at the top, `{ "setting": … }`, `window`
on a wait, and `results`; every file of 0.12 loads unchanged.
`settings.json` is new and may be missing. Run files gain header keys
(`settings`, `windows`, `results`), footer and index keys (`results`),
and the window bits; format 1 unless step 13.4 says otherwise. The demo
tool's device file changes the MFC interlocks and adds `g_baratron`.
The release is 0.13.0.

### Tests

- `vc-config`: settings declared, read in each place, each refusal;
  `settings.json` with a default, out of range, unknown; `window` and
  its rules; `results`, each kind and each refusal; every shipped file
  still loads.
- `vc-bt`, `vc-system`, `vc-rt`: a setting read in a tick; a window's
  number in the rows with an exact first and last row; a save refused
  while a behavior runs; `no_alloc`.
- `vc-gateway`, results as a function of files: a known slope
  recovered; noise; a flow from a made file within 0.1 %; the
  subtraction; a reference of 20 °C; each "no value"; verdicts at and
  beside a limit; a per-step result; the index written again with
  results; a 0.12 file listed with none.
- `vc-gateway`: `settings.save` at its level, logged with old and new;
  the demo's checks on the simulator.
- Screens with `egui_kittest`, by label.

## Steps

- [x] **13.1 Decisions and this document.** D141 to D150; the roadmap;
  AGENTS.md's scope rule; forward references.
  *Check:* the user has accepted or changed each proposal below, and
  this document leaves nothing open.
- [x] **13.2 Settings in files:** the declaration, `{ "setting": … }`,
  `settings.json`; parse, check, compile.
  *Result (2026-12-15):* `SettingDef` as written and `ResolvedSetting`
  checked (`vc-config`), on `OwnerBehaviors::settings`, with every place
  a tree reads one on a device (`bindings`, by behavior). `Number` gains
  `Setting`; a reference is `{ "param": … }` or `{ "setting": … }`,
  never both. Compiled as `SettingId` in `Time::Setting` (`vc-bt`),
  `Value::Setting`, and `NodeCommand::setting` (`vc-api`, with
  `MAX_SETTINGS`); `OwnerDescription::settings` names them. A setting
  read on a device must have the device's unit and limits inside what
  the device takes; an unread setting is allowed, since a result may be
  its only reader (step 13.5). `settings.json`: `parse_settings` and
  `SettingValues` (`vc-config/src/settings.rs`), with the defaults, which
  values were saved, and `to_json`, which writes only saved values. The
  task reads no setting yet (`None`) until step 13.3 loads the table;
  the Behaviors tab shows a setting as "setting n" until step 13.13.
  Tests in `crates/vc-config/tests/settings.rs`; every shipped file
  loads.
- [x] **13.3 Settings in the task and the gateway:** the table on the
  load ring, `settings.save`, the log entry, the header's `settings`.
  *Check:* a value saved on the simulator is the threshold the next
  pump-down waits for.
  *Result (2026-12-15):* `SettingsTable` (a fixed array of 32, a `time`
  in ms) and `SettingsEntry` on `Load::settings` (`vc-api`); the task
  copies a system's table in, and refuses the whole load while that
  system runs, holds, or aborts (`System::can_load_settings`). The
  gateway's `SettingsFile` (`vc-gateway/src/settings.rs`) reads
  `settings.json` at startup, before the cyclic thread starts
  (`vc_host::settings`, beside the behaviors directory), and sends every
  system's table; `settings.save` (registry, Engineer, settable per
  system in `access.toml`) checks each value, writes the file, and loads
  the table, logged with each change (`settings` in the entry: old, new,
  unit, and whether each was the default). A behavior file whose
  declarations change keeps saved values by name, refuses one outside
  its new limits, drops a removed one from the file, and loads the new
  table (`Edit::Settings`, for the Behaviors tab in step 13.13). A run
  file's header has `settings`. The check is in
  `crates/vc-gateway/tests/settings.rs` with a threshold read by a
  `wait_until`; `chamber.pump_down` reads `crossover_pressure` from step
  13.9. The table of values that differ between runs (D140) gains the
  settings with the results screens (step 13.11).
- [x] **13.4 Windows:** the key, `vc-bt`, the flags, the header.
  *Check:* the task tests; the 0.12 reader draws a file with windows.
  *Result (2026-12-15):* `window` on a `wait` (`NodeDef::window`),
  numbered from 1 in the order a behavior names them
  (`ResolvedBehavior::windows`); refused twice, past 15, with a bad
  name, on another kind of node, in `on_abort` and `on_hold`, and in
  the tool's trees, which record no rows. In `vc-bt` it is
  `Spec::Window`, which adds no node, so paths and titles are as
  before: the wait carries the number (`Tree::window`), and
  `Run::window` says which runs, a counting wait's through its grace
  time. Bits 1 to 4 of a row's flags hold it (`FLAG_WINDOW_MASK`,
  `window_of`, `with_window`); a change of window is an edge, so the
  first and last rows are exact (`vc-system/tests/rows.rs`). The header
  gains `windows`. The run file stays format 1: a file written by this
  step, read and drawn by the 0.12.1 chart code (`ChartData::from_file`
  at e7ebc53), draws the same lines, steps, and holds as with the bits
  cleared, with no gap. Shading a window on the chart goes with the
  results screens (step 13.11).
- [x] **13.5 Results in files:** `results`: parse, check, the header.
  *Result (2026-12-15):* `ResultDef` as written; `ResolvedResult`
  checked (`vc-config/src/results.rs`) on `ResolvedBehavior::results`,
  with its log column, its window's number, and whether it is per step
  (its window is under `steps`). A `rate`'s unit is the variable's, or
  Torr or mTorr for a pressure, per `s` or `min` (`rate_scale`); its
  `min` and `max`, and a flow's `tolerance_pct`, are a number or a
  setting in the result's unit, never a parameter (D146). A flow's
  `volume` (l), `temperature` (°C), and `expected` (sccm) may also be a
  recipe parameter, a step parameter only per step; `subtract` names a
  rate of a pressure, per step only for a flow per step. Each is
  refused with the owner, the behavior, and the key, as are keys of the
  other kind, more than 16, and results without a `log`. The run file's
  header gains `results` (`ResultHeader`), each setting and parameter
  made a number at the start (`SpecNumber`: a setting with its value, a
  parameter with its value or one per step), with no number made up
  where none was known. Tests in `crates/vc-config/tests/results.rs`,
  `process.rs`, and the header in `crates/vc-gateway/tests/settings.rs`.
- [x] **13.6 The calculation and the recorder:** `results.rs`, the
  footer, the index.
  *Check:* the results tests.
  *Result (2026-12-15):* `vc-gateway/src/results.rs`: `calculate`, a
  function of the header, the rows, the outcome and the lost rows, and
  `no_values`. A rate is the least-squares slope in `f64`; a flow is
  D145's formula with the subtracted rate (the step's, or the run's in
  every step). A result reads the last stretch of its window in its
  scope, so a step tried again counts its last try; held rows and a
  counting wait's grace rows are left out. Lost rows are found from
  the gaps between rows when the run lost any. Verdicts are in limit at
  the limit; a limit with no value is no limit. The footer gains
  `results` (`ResultRecord`, `Verdict`); the index's end line has them
  without what went into them. The recorder keeps a copy of the rows of
  a run with results, up to 32 MB a run (`RecorderLimits::result_rows`),
  and past it records no value with the reason (D147). Tests in
  `crates/vc-gateway/tests/results.rs` and, on the simulator, in
  `tests/settings.rs`: a run's footer and index with a value in limit,
  and a failed run's with its reason.
- [x] **13.7 Listing results:** `RunSummary`, the filter, the export.
  *Result (2026-12-15):* `RunSummary::results` (`RunResult`, read from
  the index's end line) with `out_of_limit()` and `without_value()`;
  the verdict moved to `vc-api` (`Verdict`, written by its name, as
  before). `RunFilter::out_of_limit`, and an "Out of limit" box beside
  "With retries" on Process data. `run_data.export` writes
  `<run id>-results.csv` for a run with results: a row per result and
  step, the value, limits, verdict or reason, and what went into it; the
  JSON had them already. A run's count and mark in the list and the
  table under the chart are step 13.11. Tests in
  `crates/vc-gateway/tests/results.rs`.
- [x] **13.8 The simulator:** the linear gauge, the gas temperature,
  `delivers_pct` and `passing_sccm`.
  *Result (2026-12-15):* `[[sim.chamber]]` gains `linear_gauge`
  (`input`, `full_scale`: 10 V at full scale, up to 10.5 V over it) and
  `temperature_c` (20 when left out); `[[sim.chamber.gas]]` gains
  `delivers_pct` (100) and `passing_sccm` (0), each checked. Gas enters
  at the chamber's temperature: a line's sccm times (273.15 + T) /
  273.15. `SimBackend::set_gas_fault` sets a line's faults by its MFC
  readback, and `--sim-gas <flow>:<fault>=<value>` from the command line,
  beside `--sim-force`. The demo bus's chamber has the 1 Torr gauge on
  `ai_ll.ch2.value` and 20 °C; the device `g_baratron` is step 13.9.
  Tests in `vc-io` (the gauge against the log gauge, the rise of 100 sccm
  at 20 °C within 1 %, 95 % delivered, 2 sccm passing a shut valve),
  `vc-config` (the keys and each refusal), and `vc-host` (the option).
- [x] **13.9 The demo tool:** `g_baratron` and its channel, the MFC
  interlocks, the settings, the three behaviors, the recipes.
  *Check:* the numbers under "Acceptance criteria" on the simulator.
  *Result (2026-12-15):* `g_baratron` (linear, 0 to 1 Torr, on
  `ai_ll.ch2.value`, scaled in Torr on the bus, placed above
  `g_chamber` on the canvas); both MFCs' interlock now requires it below
  0.9 Torr and trips the flow to zero above it, and no longer requires
  the turbo or the gate. The chamber's eleven settings; `pump_down`
  reads `crossover_pressure`. `leak_check`, `flow_check_ar` and
  `flow_check_o2` as designed, with the states `leak_checking`,
  `flow_checking` and `check_aborted`; recipes `ar_points` and
  `o2_points`. `DEMO_PUMPED` holds the manometer at 1 mTorr too. The
  task starts each system at its settings' defaults (D142), so a test
  rig or a startup with no settings file reads them. On the simulator
  (`crates/vc-gateway/tests/demo_checks.rs`, from a real pump-down):
  the leak check records 7.5 mTorr/min within 2 % in limit, out of
  limit against 5 and still Succeeded, failed at 1e-3 Torr with the gate
  valve open and no value, and aborted with no value; `ar_points` and
  `o2_points` record each flow within 0.01 % here, 1 % asked, and a hold
  rate of 7.5 mTorr/min; a temperature of 0 reads +7.3 %, a volume of
  22 l +10 %, an MFC delivering 95 % −5 % out of limit; a fill left to
  0.9 Torr trips the flow, fails, and has no value; 0.3 sccm passing
  reads in the hold, out of limit. Existing demo tests: the turbo's
  trip now switches RF only, and the manometer's trips the gases. A
  demo whose recipe folder already has files does not get the two new
  recipes: they are written only into an empty folder.
- [x] **13.10 The Settings screen.**
  *Check:* the screen tests; the user looks at it.
  *Result (2026-12-15):* the Settings window's fifth category, "System
  settings" (`apps/vc-operator/src/system_settings.rs`): for each system
  that declares settings, a table of title, value, unit, range, and
  default, in declaration order, so `leak_max_pressure` and
  `leak_rate_limit` sit next to each other. Everyone reads it; below
  `settings.save`'s level the values are text and the table says what
  level saves. A field left empty is the default, shown as its hint and
  marked "default". A value is checked as it is typed (not a number,
  outside the range), and Save waits for every field. Revert takes back
  what is typed; a login or logout drops it. While a behavior of the
  system runs, Save is off with the reason. The window is wider for
  this category. Tests: `system_settings_are_read_by_everyone_and_saved_at_engineer`
  and `a_system_setting_cannot_be_saved_while_the_system_runs` in
  `app.rs`; on the simulator, a saved `crossover_pressure` of 0.08 is
  where the next `pump_down` stops roughing
  (`crates/vc-gateway/tests/demo_checks.rs`).
- [x] **13.11 A run's results and the run list.**
  *Result (2026-12-15):* Process data's run list gains a Results
  column: the number of results, and "out of limit" or "no value" in the
  warning colour, its hover naming which (D148). With one run selected,
  a Results table under the chart: result, step, value, expected, error,
  limit, and the verdict or "No value:" with the reason; under each, a
  line that runs across the table with what went into it (slope over
  the rows and seconds, volume, the gas's and the sccm's temperatures,
  what was subtracted), four significant figures. The chart shades each
  window with a new theme colour, `chart.window`, and names it above
  the panes as it does a hold (deferred from step 13.4). With several
  runs, "Values that differ" lists the settings that differ after the
  recipe's values, marked "(default)" where a run had the default
  (deferred from step 13.3). Tests: `chart.rs` (windows, result lines,
  figures, settings among the differences) and
  `a_checks_results_are_in_the_list_under_the_chart_and_its_windows_shaded`
  in `app.rs`, on a check run whose results the recorder's calculation
  made.
- [x] **13.12 The Results subtab.**
  *Check:* the user looks at twenty flow checks.
  *Result (2026-12-16):* Datalog's third
  subtab, Results (`apps/vc-operator/src/results_tab.rs`, the data in
  `trend.rs`): system, behavior, result, Value or Error %, and dates (the
  last 90 days), from the runs' indexes only. A series for each expected
  value, else each step, else one for the run, each with a box to hide
  it. Points in the series colours, a point out of limit a diamond in
  the new `chart.out_of_limit`; the limits as dashed staircases in the
  new `chart.limit`, stepping where a run recorded another (a value's
  min and max or expected ± tolerance, an error's ± tolerance); a run
  with no value a cross on the axis. Under the chart a table, newest
  first; a click on a point or a row's date chooses it, ringed on the
  chart. Open run shows it in Process data, the dates widened to take
  it. Export writes the table as CSV through `Gateway::export_table`,
  allowed and logged as `run_data.export`. Tests: `trend.rs` (series,
  limits stepping, CSV) and
  `the_results_subtab_draws_a_result_by_date_and_opens_a_run` in
  `app.rs`. For the look: `cargo run --release -p vc-gateway --example
  record_checks -- <runs dir> [count]` runs `flow_check_ar` on
  `ar_points` on the simulator at full speed, twenty times by default,
  with an MFC drifting ±0.8 %, one run delivering 95 %, one passing
  0.3 sccm, and the tolerance 1.5 % from the middle on, and writes them
  into the runs folder one a day back from today, as the recorder wrote
  them with only their dates moved.
- [x] **13.13 The Behaviors tab:** settings, windows, results.
  *Result (2026-12-16):* Under a system's behaviors, "Settings: n"
  lists each declared setting with its range and default; "Declare
  settings" (the level of a behavior save, Admin) opens a window to add,
  remove, reorder, and change them (`apps/vc-operator/src/setting_decls.rs`),
  checked against the owner's file as it is typed, saved as
  `Edit::Settings`; a setting a behavior reads cannot go. Every number
  field that offers a recipe parameter offers the system's settings of
  its type too, as "setting <title>". A `wait` outside `on_abort` and
  `on_hold` has a Window field. Under the log shape, "Results: n" adds,
  removes, and reorders results (`edit_panel/result_fields.rs`): kind,
  the log entry read, the window, a rate's unit from the reading's (Torr
  or mTorr for a pressure), its limits as numbers or settings, a flow's
  rate to subtract, volume, gas temperature, the reference 0 or 20 °C,
  expected value, and tolerance. The canvas names a setting by its name
  where it showed "setting n", and a wait's window
  (`BehaviorDescription::windows`, `vc-api`). Screen tests:
  `a_systems_settings_are_declared_on_the_behaviors_tab_at_admin`,
  `a_result_is_made_on_screen_from_a_window_and_a_setting`.
- [x] **13.14 Documents:** architecture, AGENTS.md (sections "System
  settings" and "Results"), `docs/target-setup.md`.
  *Result (2026-12-16):* `docs/architecture.md` gains "System settings
  and check results (Goal 13)" and the workspace line; AGENTS.md gains
  "System settings" and "Results"; `docs/target-setup.md` gains
  section 9, where `settings.json` is, what stops startup, a behavior
  file that replaces the built-in one, and `record_checks`.
- [x] **13.15 On the target.** The version, 0.13.0.
  *Result (2026-12-16):* version 0.13.0. The bench system gains three
  settings and `flow_check`, a window and two rates, run first on the
  simulator (`crates/vc-gateway/tests/bench_checks.rs`). On the real
  bus: two 30-minute runs under `stress-ng`, 185 µs with the Goal 12
  files and 167 µs with `flow_check` run over and over, 0 overruns in
  both; 323 runs, each with its results or the reason it has none; a
  saved check time and limit took effect at the next run and left the
  earlier verdicts as they were; the Results subtab and Open run
  checked at the screen; closing, `kill -9`, and a cable pull left
  every output off. In `docs/target-setup.md`, "System settings and
  check results on the target". This closes Goal 13.

## Acceptance criteria

Settings:

- Changing `crossover_pressure` on the Settings screen at Engineer
  changes where the next `pump_down` closes the roughing valve. The log
  has the old and the new value. At Service the Save is refused.
- A save while `chamber.process` runs is refused with the reason.
- A run file's header has every setting of its system.
- A `settings.json` with a value out of range stops startup with the
  system and the name.

The leak-up check, on the simulator (20 l, 2.5e-3 Torr·l/s):

- `chamber.leak_check` ends Succeeded with the gate valve open, and
  records 7.5 mTorr/min within 2 %, in limit against 10.
- With `leak_rate_limit` at 5 the same run records out of limit, and
  still ends Succeeded.
- With `leak_max_pressure` at 1e-3 the run fails at its check, the gate
  valve opens, and there is no value, with the reason.
- An aborted check has no value.

The flow check:

- `flow_check_ar` on `ar_points` ends Succeeded with the chamber back
  at high vacuum. Each step records a flow within 1 % of its setpoint,
  its leak-up rate, and a rate while holding near the leak-up's.
- With the recipe's temperature at 0 on the simulator at 20 °C, each
  flow reads 7.3 % high.
- With the volume setting 10 % high, each flow reads 10 % high.
- A simulated MFC that delivers 95 % of what it reads
  (`delivers_pct = 95`) records −5 %, out of limit against 2 %.
- A fill left to reach 0.9 Torr sets the flow to zero, fails the run,
  and records no value.
- A gas line passing gas in the hold (`passing_sccm`) records a rising
  rate, out of limit.

History:

- After twenty flow checks, Results draws twenty points for each
  setpoint, the limits as lines, and the out-of-limit run in the error
  colour. "Open run" shows that run's pressure with its three windows
  shaded.
- Changing `flow_tolerance` and running once more steps the limit
  line; the earlier verdicts are as they were.
- Deleting a month's `index.jsonl` and opening Results draws the same
  points.
- A run file of 0.12 is listed and drawn, with no results.

Files:

- A behavior file with a result on a variable that is not in its log,
  a window named twice, a `{ "setting": … }` that the system does not
  declare, or a `results` with no `log` stops startup with the owner,
  the behavior, and the key.

Timing and faults:

- Two 30-minute runs on one day, as in D82: one with the Goal 12 files,
  one with a flow check running throughout. 0 overruns, and a maximum
  latency no worse with.
- Closing the application, `kill -9`, and a cable pull leave every
  output off, as in Goals 2 to 12.

## Settled so far

"Chose" is the user's answer or own idea, 2026-12-14. "Proposed" is
this document's, accepted by the user the same day without change.

| # | Question | Settled | How | Decision |
|---|---|---|---|---|
| 1 | Whether control acts on a result | No: a recorded number with a trend | Chose | D144 |
| 2 | System settings | In this goal; edited on a screen at Engineer or higher | Chose | D141 |
| 3 | Where volume and temperature come from | Volume a system setting; temperature a recipe value with a default | Chose | D145 |
| 4 | Leak-up and the flow | Fail the run when it is too high, and subtract what was measured | Chose | D145 |
| 5 | A check after the fill | A hold with its signed rate recorded | Chose (the user's idea) | D145 |
| 6 | The window | A fixed time; the fill time a step parameter | Chose | D143 |
| 7 | Limits | Stored with the result; each run keeps its verdict | Chose | D146 |
| 8 | The MFC interlock | A chamber pressure ceiling | Chose | D150 |
| 9 | The fill's gauge | A capacitance manometer (1 Torr, row 25) | Chose | D150 |
| 10 | Where settings are declared and valued | Declared in the system's behavior file at Admin; values in `settings.json` | Proposed | D141 |
| 11 | A save while a behavior runs | Refused | Proposed | D142 |
| 12 | How a window is marked | A `window` key on a `wait`; four bits of the row's flags; format 1 kept | Proposed | D143 |
| 13 | Where results are calculated | The recorder, at the run's end, from the file | Proposed | D144 |
| 14 | When there is no value | Any run that did not succeed, lost rows, a short window, NaN | Proposed | D147 |
| 15 | What fails a check | A gauge threshold in the tree, a setting of its own | Proposed | D145 |
| 16 | The sccm reference | 0 °C by default, `reference_c` per result | Proposed | D145 |
| 17 | One flow check or one per MFC | A behavior per MFC | Proposed | D150 |
| 18 | Each step whole, with its own pump-out and leak-up | Yes | Proposed | D150 |
| 19 | `on_abort` of a flow check | Flow to zero, gas valve closed, chamber left isolated; `pump_down` recovers | Proposed | D150 |
| 20 | `chamber.process` and `base_pressure` | Stays a recipe value; `pump_down` reads the crossover setting | Proposed | D141 |
| 21 | Results in the run list and a run | A mark, a filter, a table under the chart | Proposed | D148 |
| 22 | The trend | A Results subtab of Datalog, from the indexes | Proposed | D149 |
| 23 | The fitted line on the chart | Not drawn; windows shaded | Proposed | D148 |
| 24 | The gauge the MFC ceiling reads | `g_baratron`, which reads every gas the same | Chose, 2026-12-15 | D150 |
| 25 | The Baratron's range on a 12-bit input | 1 Torr, ceiling 0.9 Torr; fill times sized to it | Chose, 2026-12-15 | D150 |
| 26 | Testing an MFC's error and a gas line letting by | Two simulator-only keys of a gas line | Chose, 2026-12-15 | D150 |

## Risks

| Risk | Mitigation |
|---|---|
| Someone treats a leak-up result as proof a gas line is safe | This document and AGENTS.md say what it is; hardware and procedure stay underneath |
| A result is trusted more than its inputs deserve | Each record keeps its volume, temperature, slope, rows, and what was subtracted; the table above says what each error costs |
| The sccm reference does not match the MFC | `reference_c` per result, written in the file; the 7 % is in this document and beside the field |
| The gas is not at the temperature entered | A recipe value a person sets; a temperature reading is noted for later |
| A setting changed between two checks moves the trend | Every run's header has its settings; limits are drawn as recorded; the differing-values table lists settings |
| The threshold in the tree and the rate's limit disagree | Shown together on the Settings screen; the document gives the arithmetic |
| A tree per MFC is copied eight times and drifts | Results and the trend are per behavior, so a difference shows; a shared tree is noted for later |
| The window bits are misread by an old reader | Step 13.4 tests the 0.12 reader; format 2 if it fails |
| The MFC interlock no longer needs the gate valve open | The pressure ceiling trips the flow; RF keeps its own; the device file's comment says why |
| A 12-bit input makes small flows coarse | A 1 Torr gauge, 0.24 mTorr a count; the fill time is a step parameter |
| A 1 Torr ceiling limits a fill | Fill times sized per flow and volume; the MFC trip ends a fill that overshoots, with no value |
| The turbo runs on a closed foreline during the pump-out | A demo's sequence on one pump; said in the tree's titles and here; a real tool writes its own |
| Calculating results costs cycle time | It runs in the recorder's thread after the run; the task gains one index for a setting and four bits in a row |
