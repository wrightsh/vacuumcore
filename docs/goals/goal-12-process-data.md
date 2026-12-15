# Goal 12 — Process data

Status: current; steps 12.1 to 12.6 done. Written 2026-12-13 (D130 to D140) from
the user's description of the goal. The design was gone through with
the user the same day, in conversation: one round of questions, then
the proposals that came with this document, which the user accepted
with one change (the logging period while Held is a setting of the log
shape). The table under "Settled in step 12.1" says which decision
holds each choice.

## Outcome

A behavior records what its devices did while it ran, and a person can
draw one run, or several over each other, to see what is different.

1. **A log shape.** A system behavior can carry a `log`: a list of its
   system's readings (an MFC's setpoint and flow, a generator's
   setpoint, forward, and reflected power), a sample period, and a
   second period for while it is Held.
2. **A file per run.** While that behavior runs, the cyclic task hands
   a row of those readings to a recorder outside it, 10 times a second
   by default, with the time, the step, the run status, the retries so
   far, and the step's counted time. The recorder writes one file per
   run, in a folder per system.
3. **A list of runs.** A new subtab of Datalog, Process data, lists the
   runs and filters them by system, behavior, recipe, date, and how
   they ended.
4. **A chart.** The selected run is drawn as lines against time, one
   pane per unit, with the X axis and each pane's Y axis scaled
   automatically or by hand. A tray on the right lists every entry of
   the log shape with a box to show or hide it.
5. **Several runs at once.** Up to 12 runs are drawn over each other,
   lined up step by step or by time since the start: the pressure
   readback of ten runs of one recipe on one pane.
6. **What differs before looking at a line.** With more than one run
   selected, the recipe values that differ between them are listed.
7. **CSV.** A run is exported as a CSV file for a spreadsheet or
   Python.

## Not in this goal

Trends: readings recorded all the time, outside a run (a chamber's
pressure overnight). A log for a tool behavior, which names no device.
Device states as log entries (RF on or off as a trace): readings only;
the run status and step are in every row. Recipe values as traces: they
are in the file's header. Lining runs up at the start of a step's
counted time rather than at the start of the step. Calculated traces
(the difference of two runs, a mean of ten). A chart that follows a
running behavior live. Deleting runs from the screens, and any
automatic deletion. Compressing run files (see "Storage"). Retention
for the command log. A lot or wafer name on a run. Whole-tool
configuration, alarm handling and history, and the service split:
future goals, no longer numbered (D130).

Process data is a record. Nothing in control reads it, and a run never
waits for it: with the disk full, the run goes on and the file has a
gap (D135).

## Storage

### The numbers

A row is 12 bytes of fixed columns and 4 bytes per entry. A RIE chamber
with 8 MFCs, 2 generators, a throttle valve, and a few more devices has
about 30 entries: 132 bytes a row. Recorded for all of a 10-hour day,
every day, which is more than any tool runs:

| Sample period | A day | A year | 10 years |
|---|---|---|---|
| 1 s | 4.8 MB | 1.7 GB | 17 GB |
| 100 ms (default) | 48 MB | 17 GB | 173 GB |
| 10 ms (every cycle) | 475 MB | 173 GB | 1.7 TB |

A 3-minute descum at the default is about 240 KB; an hour's etch is
4.8 MB. At 60 runs a day there are about 22 000 files a year, at most
about 1 900 in a month's folder.

### What was considered

| Option | For | Against |
|---|---|---|
| A file per run, own binary format | Append-only; a crash loses the last rows only; small; fast to draw; no dependency | Needs our reader, and CSV export for everything else |
| A file per run, CSV or JSON lines | Opens anywhere | 2 to 3 times the size; slow to read for a chart of ten runs |
| SQLite | Filtering comes with it | A C dependency; one damaged file holds every run |
| Parquet | Compresses well; opens in Python | A large dependency; written when the run ends, so a crash loses the run |
| A time-series database | Made for this | A second service to install and look after on every tool |

Settled: a file per run in our own format, each system in its own
folder (D131).

### Delta compression

Not in this goal (D132). At the default period a decade fits on a
256 GB disk uncompressed. An XOR delta makes a setpoint that does not
change nearly free and does much less for a readback with noise in it.
Recording only changes (a deadband) loses data and makes two runs
harder to line up, which is the main use of this log. The file's header
has an `encoding` key, `"raw"` in this goal, so a later release can
compress a finished file and still read every old one. Step 12.12
measures what a general compressor would save on real bench files, for
that later decision.

Measured in step 12.12 (2026-12-14) on the bench, on the real bus:
five runs of `recipe` with `flow_steps`, 58 minutes in all, three
entries (the MFC's setpoint and flow, the gauge `g1`) every 100 ms,
1.07 MB raw, about 1.1 MB an hour. Each file compressed on its own, as
a later release would compress a finished one:

| Method | Ratio | Least, most | Speed |
|---|---|---|---|
| gzip -6 | 7.2 | 6.7, 7.4 | 32 MB/s |
| gzip -9 | 7.4 | 7.1, 7.6 | 2 MB/s |
| zstd -3 | 7.0 | 6.5, 7.2 | (process start) |
| zstd -19 | 9.5 | 8.6, 9.9 | (process start) |
| xz -6 | 12.4 | 11.0, 13.4 | 0.8 MB/s |

zstd was run as a program per file, so its speed here is mostly the
program starting. These are an upper bound: the bench's MFC is wired
back on itself, so the flow is exactly the setpoint and steps between
three values, and the gauge reads a constant 1e-4 mbar. A chamber's
readbacks have noise in their low bits and will compress less. Even so,
a plain gzip at its default level takes a file to about a seventh, so
compressing finished files is worth a later release's time; nothing in
the format has to change for it (`encoding`). An hour of an 11-entry
demo descum shape is about 2 MB raw.

### Folders

```
<runs dir>/
  chamber/
    2026/
      12/
        index.jsonl
        20261213-101455-chamber-process.vcrun
        20261213-103210-chamber-pump_down.vcrun
  loadlock/
    ...
```

- The runs directory is `/var/lib/vacuumcore/runs` on the target,
  `runs` under the data directory with the simulator, or `--runs-dir
  <dir>`.
- A run's id is its file name without the ending: the local start
  time, the system, the behavior. A second run in the same second gets
  `-2`.
- The command log's start entry gains the run id, so the two logs
  point at each other.

### The run file (`.vcrun`, format 1)

```
VCRUN 1\n
{ one line of JSON: the header }\n
row, row, row, ...            fixed width, little-endian
{ one line of JSON: the footer }\n
footer length (u32), "VCEN"
```

**Header**, written when the run starts:

| Key | Holds |
|---|---|
| `run`, `system`, `behavior`, `behavior_title` | Which run of what |
| `started` | Local time with its offset, and the cycle of the `started` event |
| `user`, `level` | Who started it; for a run the tool started, who started the tool's |
| `tool_run` | The tool's behavior and its start, when a `run` node started this one |
| `recipe` | Name, title, the hash of its file, every value of the run and of each step, and which were asked (as the start entry of D101) |
| `steps` | The steps' names |
| `period_ms`, `held_period_ms`, `cycle_ms` | The sample period, the period while Held, and the bus cycle |
| `columns` | For each entry in order: `name` (`mfc_ar.flow`), `title`, `unit`, `device`, `reading` |
| `encoding`, `row_bytes` | `"raw"`; 12 + 4 × the number of columns |
| `version` | VacuumCore's version |

**A row:**

| Bytes | Column | |
|---|---|---|
| 4 | `t_ms` | Bus time since the run started, in ms |
| 4 | `counted_ms` | The step's counted time (D119) |
| 1 | `step` | From 0; 255 outside the steps |
| 1 | `status` | Running, Held, or Aborting |
| 1 | `retries` | Retries so far in the run |
| 1 | `flags` | Bit 0: `on_hold` is running. The rest 0 |
| 4 each | the entries | `f32`; NaN where the device has no valid value |

**Footer**, written when the run ends: `ended`; `outcome` (succeeded,
failed, aborted, halted); the failure or the abort's cause, in words
as the command log has them; `retries`; `rows`; `lost_rows`;
`duration_ms`; and for each step its name, when it started, its
counted time, and its retries. This is the record of each step's real
times that Goals 9 and 11 left for this goal.

- A file with no footer was cut short (power, `kill -9`). Its rows are
  the whole rows between the header and the end of the file, and the
  list shows the run as "cut short".
- A reader refuses a format number it does not know, by name, and
  ignores a header key it does not know.
- Each file carries its own columns, so a run recorded before a log
  shape was changed is still read and drawn. Runs are matched entry to
  entry by column name.

### The index

`index.jsonl` in each month's folder has one line when a run starts
(the header without its columns and recipe values, with `"line":
"start"`) and one when it ends (the footer without its steps, with
`"line": "end"` and the run's id). A run with a start and no end is
cut short.

- The index is only a faster way to list runs. The run files are the
  record: a month's index that is missing, or does not parse, is
  written again from the headers and footers in its folder.
- The list reads the months inside its date filter. Ten years of every
  month is about 220 000 short lines.

## Design for this goal

### Where things live

```
crates/vc-api           + the log spec of a behavior, the row, the row
                          ring, lost rows in the snapshot; RunSummary,
                          RunFilter, RunData; the registry id
crates/vc-config        + `log` in a behavior file: parse, check, compile
crates/vc-system        + making a row when one is due
crates/vc-rt            + the row ring in the task
crates/vc-gateway       + ring_drain: the row ring; recorder.rs: the
                          writer thread, files, index; runs.rs: listing,
                          reading, CSV; the run id in the start entry
crates/vc-host          + --runs-dir and its defaults
apps/vc-operator        + datalog: the Process data subtab (list, chart,
                          tray); behaviors: the log shape beside the
                          recipe shape
crates/vc-theme, themes + the series colours and the chart's tokens
configs/demo-tool       + `log` in `chamber.process` and `pump_down`
```

A new dependency: `egui_plot`, at the release that goes with the
workspace's egui, for the chart (D139).

### Words

| Word | Meaning |
|---|---|
| Log shape | The `log` of a behavior: its entries and its two periods |
| Entry | One reading in a log shape; one column of a run file; one line on the chart per run |
| Row | The entries' values in one cycle, with the fixed columns |
| Run | One start of a behavior that has a log shape, to its end |
| Recorder | The thread outside the cyclic task that writes run files |

### The log shape (D133)

```json
{ "name": "process", "title": "Run process",
  "recipe": { ... },
  "log": {
    "period_ms": 100,
    "held_period_ms": 1000,
    "entries": [
      { "variable": "mfc_ar.setpoint" },
      { "variable": "mfc_ar.flow" },
      { "variable": "apc.setpoint" },
      { "variable": "apc.pressure" },
      { "variable": "apc.position" },
      { "variable": "rf.setpoint" },
      { "variable": "rf.forward" },
      { "variable": "rf.reflected" },
      { "variable": "g_chamber.pressure", "title": "Chamber pressure" }
    ] },
  "root": { ... } }
```

- A key of a system behavior, beside `recipe`, saved with the behavior
  at Admin. A behavior with no recipe may have one (a pump-down's
  pressure against time). A tool behavior may not.
- **An entry is a variable**, `device.reading`, as the run screen's
  table names them (D112): any reading of a device of the behavior's
  own system. A setpoint entry is what the device was told, so it
  shows a hold taking the flows to zero; what the recipe asked for is
  in the header.
- The log shape is written by hand, not made from the recipe's
  bindings: reflected power, a valve's position, and a gauge belong to
  no recipe parameter. The Behaviors tab offers "add the readings of
  every device the recipe is bound to" to start one.
- `title` is optional; without it the title is the device's and the
  reading's. The unit is the reading's.
- `period_ms` is optional, 100 by default, a whole number of cycles,
  from one cycle to 60 000.
- `held_period_ms` is optional, 1 000 by default, with the same
  limits: the period while the behavior is Held and waiting for a
  person. It may be shorter or longer than `period_ms`; nothing is
  changed silently.
- At most 64 entries. No variable twice.
- The file's check refuses an unknown variable, another system's
  device, either period when it is not a whole number of cycles or is
  out of its limits, and a `log` in `tool.json`, each with the owner,
  the behavior, and the key.
- Nothing in the log code names a device kind: an entry is a
  `(DeviceId, Reading)`, read with `DeviceStatus::reading`. A new kind
  that lists its readings can be logged; the add-device skill says so.

### When a row is written (D134)

- From the cycle the behavior starts to the cycle it ends: before the
  steps, in them, while Held, and while `on_abort` runs.
- Every `period_ms`; and also in any cycle where the step, the status,
  or the retry count changes, so a step's edge is exact at any period;
  and in the last cycle.
- While Held with `on_hold` ended, every `held_period_ms` instead. A
  hold has no timeout (D118), and at the sample period one left over a
  weekend would write a few hundred MB of a chamber at rest. While
  `on_hold` still runs, rows keep the sample period, so the way down
  is recorded in full.
- A run the recorder could not open a file for is not recorded; the
  behavior runs as always.

### In the cyclic task

- The log spec is part of the compiled behavior: a fixed array of up
  to 64 `(DeviceId, Reading)` and the two periods in cycles, arriving
  on the load ring with the tree.
- A row is a `Copy` value of a fixed size: the owner, the run's number
  since startup, the fixed columns, and 64 `f32`. It is made after the
  devices are stepped, so it holds that cycle's values, and pushed on
  a bounded wait-free ring of its own.
- A row that does not fit is counted in the snapshot and never waited
  for, as an event is. The ring holds 1 024 rows; step 12.4 checks
  that against four systems at one row a cycle each.
- Nothing allocates. `no_alloc` covers a run with a log.
- A load is refused while the behavior it replaces runs, as now, so a
  run's columns never change under it.

### The recorder (D135)

- **The ring drain** (D114) empties the row ring on its 10 ms thread
  with the others, whether or not the window is drawn, and passes rows
  to the recorder through a bounded channel.
- **The recorder** is a thread of its own, as the command log's writer
  is, so nothing waits for the disk. It opens a file at a behavior's
  `started` event, with what the gateway knows of the start (the user,
  the recipe and its values, the tool's run); writes rows as they
  come, flushing once a second; and writes the footer and the index's
  end line at the event that ends the behavior.
- Rows that arrive before their `started` event wait in memory, up to
  a bound.
- **When it cannot write** (a full disk, permissions): rows wait in
  memory up to a bound, are then counted, and the status bar says
  "Process data not writing: …", as it does for the command log.
  `lost_rows` in the footer has the count, and the chart draws a gap
  where the times jump. Commands, runs, and All off are not affected.
- **Free space.** Below 5 GB free in the runs directory the status bar
  says so; the amount is a station setting, `[process_data]
  warn_free_gb` in `access.toml`. Nothing is deleted.
- **At startup** the recorder adds an end line "cut short" to the
  index for each run that has none.

### The gateway

- `Gateway::runs()` hands out a reader, `Runs`: `list(filter)` gives
  `RunSummary` values from the indexes, newest first; `read(id)` one
  run's header, rows, and footer. It reads only files and is cheap to
  clone, so the screens call it off the UI thread. The screens reach
  run files only through it, so it moves onto the socket of the
  service split unchanged.
- Looking at runs is open to everyone, as every tab is (D61).
- **`run_data.export`**, default level Operator: writes
  `<run id>.csv` and `<run id>.json` (the header and footer) into a
  folder. The CSV has one header row and one row per sample: time in
  seconds, step number, step name, status, retries, step time, then
  each entry as "title (unit)". An empty cell where the value was NaN.
  Logged like any command.

### The Process data subtab

```
┌ Commands │ Process data ───────────────────────────────────────────┐
│ ┌ Runs ───────────────┐ ┌ chart ─────────────────────┐ ┌ tray ──┐ │
│ │ System   [chamber ▾]│ │ sccm  ───────────────────  │ │ ☑ Ar SP │ │
│ │ Behavior [process ▾]│ │       ─ ─ ─ ─ ─ ─ ─ ─ ─ ─  │ │ ☑ Ar    │ │
│ │ Recipe   [Descum  ▾]│ │ mTorr ───────────────────  │ │ ☐ O2 SP │ │
│ │ From … to …         │ │                            │ │ ☑ O2    │ │
│ │ Ended    [any     ▾]│ │ W     ───────────────────  │ │ ☑ Press │ │
│ │ ☐ with retries      │ │       Purge │ Descum       │ │ …       │ │
│ │ ☑ 12-13 10:14 Descum│ │       0   20   40   60  s  │ │ X axis  │ │
│ │ ☑ 12-12 16:02 Descum│ └────────────────────────────┘ │ Y axes  │ │
│ │ ☐ 12-12 15:40 Oxide │  Recipe values that differ: …  │ Export  │ │
│ └─────────────────────┘                                └─────────┘ │
└────────────────────────────────────────────────────────────────────┘
```

**The run list (D137)**

- Filters: system; behavior; recipe, by name, from the recipes the
  runs in range used; a date range, the last 30 days at first; how it
  ended (succeeded, failed, aborted, halted, cut short); "with
  retries". A text box filters by any of the names.
- A row: start time, behavior, recipe, duration, how it ended, and
  retries if any. A run on a recipe whose file has changed since (its
  hash differs from the newest run of that name in the list) is
  marked.
- A box on each row selects it for the chart. At most 12 are selected;
  a thirteenth is refused with the reason, and nothing is dropped
  silently.
- A running behavior's run is in the list, marked, and can be drawn up
  to its last flushed row. It does not follow live in this goal; a
  Refresh button reads it again.

**The chart (D138, D139)**

- One pane per unit among the shown entries (sccm, mTorr, W, Torr, %),
  stacked, sharing one X axis: 500 W and 10 mTorr on one Y axis would
  flatten the smaller. A pane with nothing shown is not drawn.
- **X axis:** automatic, or a minimum and maximum in seconds typed in
  the tray. **Each pane's Y axis:** automatic over the shown lines, or
  a typed minimum and maximum; and linear or logarithmic, for a
  pressure across decades. Drag to zoom, scroll to zoom X, double-click
  for automatic again.
- Step edges are vertical lines with the steps' names. With one run
  drawn, the time it was Held is shaded and each retry marked.
- A setpoint is a dashed line and a readback a solid one.
- **Colour:** with one run, a colour per entry. With several, a colour
  per run by default, with a switch for a colour per entry. Twelve
  series colours are new theme tokens.
- Under the pointer, the tray shows each shown line's value at that
  time.
- A line is drawn from at most a few thousand points, the minimum and
  maximum of each pixel column, so an hour at 10 ms draws as fast as a
  minute.
- A gap in the rows (lost rows, or a longer period while Held) is a
  break or a straight span that the pointer's reading says is one;
  step 12.9 settles which reads better.

**Lining runs up (D138)**

- **By step** (the default with more than one run): the run is cut
  into the part before the steps, each step, and the part after. Each
  part starts at the same X for every run, and is as wide as its
  longest among the runs drawn; a shorter one ends early and its line
  stops. Step *n* of one run is over step *n* of another, even when
  one took longer to settle or was retried.
- **By time:** seconds since each run started.
- Runs of different recipes, or with different numbers of steps, are
  lined up by step number.

**The tray**

- Every entry of the selected runs' columns, by name, grouped by
  device, each with a box. An entry that only some of the runs have
  says which.
- With several runs, the runs are listed above with their colours and
  a box each, so one can be hidden without unselecting it.
- The axis settings, the line-up switch, the colour switch, Export.
- What is shown and how the axes are set is kept while the application
  runs, and is not saved.

**Recipe values that differ (D140)**

With more than one run selected, a table under the chart lists each
run or step value that is not the same in all of them, by step and
parameter, a column per run; and says so when the runs' recipes are
the same throughout. It reads the headers only.

### The Behaviors tab

The properties of a behavior gain its log shape, under the recipe
shape: the sample period, the period while Held, and the list of
entries with add, remove, reorder, and a title. Add offers the
variables of the system. Saved with the behavior at Admin, and kept
through a save, as the recipe shape is.

### The demo tool

- `chamber.process`: the setpoint and flow of both MFCs; the throttle
  valve's setpoint, pressure, and position; the generator's setpoint,
  forward, and reflected power; the chamber gauge. 11 entries, 100 ms,
  and the default 1 s while Held.
- `chamber.pump_down`: the chamber gauge, 100 ms, as the example of a
  log without a recipe and of a logarithmic pane.
- The simulator needs nothing new.

### Files that change

Behavior files gain the optional `log` key; every file of 0.11 loads
unchanged. `.vcrun` and `index.jsonl` are new. The release is 0.12.0.

### Tests

- `vc-config`: `log` parsed and compiled, with and without each
  period; each refusal with the owner, the behavior, and the key;
  every shipped file still loads.
- `vc-system` and `vc-rt`: a row every period; a row at a step's edge,
  at Held, at a retry, and at the end; the sample period while
  `on_hold` runs and `held_period_ms` after it, longer and shorter
  than the sample period; NaN for a reading with no value; a full ring
  counted; `no_alloc`.
- `vc-gateway`: a run's file read back equal to its rows; a file cut
  at every byte of its last row and of its footer; an index written
  again from its folder; an unknown format refused by name; the
  filters; the CSV; a write that fails counted and reported, with the
  run going on.
- Lining up by step, as a function of rows with no screen: longer and
  shorter steps, a retry, different step counts.
- Screens with `egui_kittest`, by label: the filters, selecting and
  the limit of 12, the tray's boxes, the axis fields.

## Steps

- [x] **12.1 Decisions and this document.** D130 to D140; the roadmap
  (Goal 12 is process data; configuration, alarms, and the service
  split listed as future, unnumbered); forward references in
  AGENTS.md, `docs/architecture.md`, and `docs/target-setup.md`.
  *Check:* this document leaves nothing open.
  *Result (2026-12-13):* settled with the user in conversation: the
  storage options, seven questions, then the proposals in the table
  below. ROADMAP.md has the goal and lists the later ones without
  numbers; AGENTS.md's scope rule, `docs/architecture.md` (with a
  planned section "Process data"), `docs/target-setup.md`, Q4, and
  the Goal 11 document's note on alarm history follow. The goal
  documents of Goals 1 to 10 keep their numbers (D130). Six code
  comments that name Goals 12 and 13 were not changed; step 12.13
  does. `egui_plot` was not checked against the workspace's egui;
  step 12.8 does before anything is built on it.
- [x] **12.2 Behavior files:** `log`: parse, check, compile.
  *Check:* the behavior-file tests; every shipped file still loads.
  *Result (2026-12-13):* `LogDef` as written and `ResolvedLog` checked
  (`vc-config`): each entry a `(DeviceId, Reading)` with its name in
  the system (`mfc_ar.flow`, also when the file gives the full name),
  its title, and its unit; both periods in ms and whole cycles. The
  limits (`MAX_LOG_ENTRIES`, the default periods, 60 s) are in
  `vc_api::behavior` for step 12.3. Tests in
  `crates/vc-config/tests/logs.rs`; every shipped file loads. Turning
  `ResolvedLog` into the task's log spec is step 12.3's, with the type
  it makes.
- [x] **12.3 `vc-api`:** the log spec, the row, the row ring, lost
  rows in the snapshot.
  *Result (2026-12-13):* `vc_api::process_data`: `LogSpec` (fixed
  array of `LogEntry`, the two periods in cycles), `Row` (system,
  behavior, the run's number since startup, the fixed columns, 64
  `f32`, `NO_STEP`, `FLAG_ON_HOLD`), `RowStatus`, `ROW_CAPACITY` 1 024.
  `Behavior.log`; `Snapshot.rows_lost`; in `local.rs` the row ring,
  `RowSender` taken by the task (`CoreEnd::take_rows`), and
  `Feed::rows` and `Feed::rows_lost` for the ring drain. A row carries
  its behavior and run number so the recorder can match it to its
  `started` event. `vc-config` builds the `LogSpec` in the check
  (`ResolvedLog.spec`). Nothing pushes rows yet; the task does in
  12.4.
- [x] **12.4 The cyclic task:** rows when due, at edges, and at the
  hold's period while Held.
  *Check:* the system and task tests, `no_alloc` included; the ring's
  size against four systems at one row a cycle.
  *Result (2026-12-13):* `System::rows` (`vc-system/src/recording.rs`),
  called by the task once a cycle after the devices step, so a row
  holds that cycle's values; the task numbers runs from 1 over every
  system, pushes rows on the row ring (`CyclicTask::set_rows`, taken by
  the runner), and counts what does not fit in `rows_lost`. A row is
  written in the cycle the run starts, every `period_ms`, at any change
  of step, status, retries, or `on_hold` running (that last edge added
  to D134), every `held_period_ms` once `on_hold` has ended, and in the
  last cycle, with the fixed columns of the row before (a halt, All
  off, a lost bus). A halt and a new start in one cycle give the old
  run its last row first. The step column is the step only while the
  `steps` node runs; the `steps` node begins a step one tick after the
  last one's child ends, and the row follows it. Tests:
  `crates/vc-system/tests/rows.rs`; in `vc-rt/tests/systems.rs` rows
  with the devices' values, two systems, a full ring counted, no ring,
  a lost bus; `no_alloc` with 12 entries every cycle through two recipe
  runs and with rows Running, Held, and Aborting. The ring: four
  systems at a row a cycle on a 1 ms bus write 40 rows between drains,
  and 1 024 rows last 256 ms (2.5 s at 10 ms)
  (`vc-gateway/tests/ring_drain.rs`). Until 12.5 nothing empties the
  row ring in the applications: it fills and counts, and no shipped
  behavior has a log.
- [x] **12.5 The recorder:** the drain, the writer thread, the run
  file, the index, a cut-short run at startup, a write that fails,
  free space; `--runs-dir`; the run id in the start entry.
  *Check:* the recorder tests; a run on the simulator leaves a file
  that `head -2` shows the header of.
  *Result (2026-12-13):* `vc-gateway`: `run_file.rs` (the format:
  write and read, a file cut anywhere in its last row or footer, an
  unknown format refused by number, the steps from the rows);
  `recorder.rs` (`Recorder`, the writer thread: a file per run, the
  index, rows flushed and synced once a second, 64 MB held while it
  cannot write and the rest counted in `lost_rows`, rows before their
  start kept, the free-space warning, "cut short" at startup);
  `process.rs` (the ring drain's side, D135 as revised at this step).
  `Gateway::set_recorder`, `recorder_problem`, `runs_low_space`; the
  status bars of both applications. `vc-host`: `--runs-dir`,
  `/var/lib/vacuumcore/runs` on the target, `runs` in the data
  directory with the simulator; both applications record. The log's
  `started` entry has `run`. Each owner numbers its own runs, the
  `started` event has the number (step 12.4 counted over every
  system). A new dependency, `rustix` (`fs`, Unix only), already in
  the lock file, for the free space without `unsafe`. Tests:
  `crates/vc-gateway/tests/recorder.rs` on the demo with a log added
  in the test (a recipe run, the tool's run, an abort, a run with no
  recipe and one with no log, cut short, a read-only directory, no
  recorder), and unit tests of the format and the recorder. `head -2`
  of a run made by the test (`VC_KEEP_RUN=<file>`) shows `VCRUN 1`
  and the header. The free-space threshold is a `RecorderLimits`
  field, 5 GB; a key in the station's settings is left for step
  12.7.
- [x] **12.6 Reading runs:** `Gateway::runs`, `Gateway::run`, the
  filters, the index written again, `run_data.export`.
  *Check:* the gateway tests.
  *Result (2026-12-13):* `vc-api`: `RunSummary`, `RunFilter` (system,
  behavior, recipe, dates, how it ended, with retries, text),
  `RunEnd`; the registry id `run_data.export`, Operator, set in
  `[commands]`. `vc-gateway/src/runs.rs`: `Runs` (`list`, `read`,
  `path`), the index written again from the files when missing or
  broken (not while a run in it is being recorded), a run on a recipe
  changed since marked, an unreadable file listed by name; the CSV and
  JSON. `Gateway::runs`, `check_export`, `export_run` (recorded and
  logged with the folder). D137 and D140 have what this step settled.
  Tests: `crates/vc-gateway/tests/runs.rs` (14 runs over two months:
  each filter, a recipe changed, an index deleted and one with a line
  cut in half, an unknown format, cut short, read by id, the CSV), and
  in `tests/recorder.rs` an export at Operator refused at Viewer and
  logged, and a running behavior's run listed as running and read to
  its last flush.
- [x] **12.7 The subtab and the run list.** Also the station setting
  for the free-space warning (`RecorderLimits::min_free_bytes`).
  *Check:* the screen tests; the user looks at it.
  *Result (2026-12-13):* Datalog has two subtabs, Commands and Process
  data (`vc-operator/src/process_data.rs`). The run list is read through
  `Gateway::runs` on a worker thread for the dates (the last 30 days at
  first, typed as `YYYY-MM-DD`), again every 5 s while the subtab shows,
  when a run ends, and on Refresh; the other filters (system, behavior,
  recipe, how it ended, with retries, text) work on what was read, so
  their choices are those of the runs in range. A row: a box, start,
  behavior, recipe (marked "changed since"), duration, how it ended
  (the cause on hover), retries; an unreadable run cannot be selected
  and says why on hover. Up to 12 runs are selected, a thirteenth
  refused with the reason; a selected run stays selected when a filter
  hides it, and is listed beside the list, with how it ended, its time,
  retries, rows, lost rows, and who started it, until the chart of step
  12.8 takes that place. The free-space warning is
  `[process_data] warn_free_gb` in `access.toml` (5 by default, 0 for
  none), beside `[session] idle_logout_min`; D135 says why. Tests: in
  `app.rs`, the list and each filter, selecting and the limit of 12,
  clearing, and an application with no recorder; unit tests of the
  dates, the limit, an unreadable run, and a selected run read again;
  in `tests/access.rs`, the key and its refusals.
- [x] **12.8 The chart, one run:** `egui_plot` at the release for the
  workspace's egui, and that it keeps the theme rules; panes by unit,
  the axes, the tray, step edges, Held and retries, the reading under
  the pointer, drawing from the minimum and maximum; the theme tokens.
  *Check:* the screen tests; the user looks at a descum run.
  *Result (2026-12-13):* `egui_plot` 0.38, the release for egui 0.37
  (0.39 needs egui 0.38). It keeps the theme rules: it draws on egui's
  visuals, which the theme sets, and the chart sets its grid, cursor,
  series, edge, Held, and retry colours from tokens. Twelve new tokens,
  `chart.series_1` to `chart.series_12`, in both built-in themes, each
  at least 3:1 on `panel.sunken`, the plot's background (checked with
  the other contrasts; a line is a graphic, not text); `chart.held`,
the shading of the time Held; and sizes, `size.run_list_width`,
`chart_tray_width`, `chart_pane`, `chart_line`, `chart_axis` (the same
Y axis width in every pane, so their times line up), and `field` (a
short typed field, which the run list's dates take too). The first
  selected run is drawn; several are step 12.9. `chart.rs` turns a run
  file into lines with no screen: a line breaks where a value is not
  valid and where rows are missing (a row later than the period that
  applied, the held period after a Held row, plus a cycle), so a gap is
  a break for now, which 12.9 looks at again; the parts of the run by
  step; the spans Held; the retries; and `decimate`, the first, least,
  greatest, and last point of each pixel column. `chart_view.rs`: a
  pane per unit, stacked and linked on time, the time axis only under
  the last; drag to zoom, scroll to zoom time, double-click for the
  whole run; step edges, Held shaded, each retry a dashed line;
  setpoints dashed. The step names, "Held", and "Retry n" sit in a
  strip above the panes, a label that would overlap the one before it
  going to a row below. They are painted, not plot items: a plot item
  counts towards the automatic Y axis, and a name at the top of the
  view pushed the axis up frame after frame (found when the user
  looked). The run list and the tray scroll sideways and resize, and
  the tray's rows wrap. A pane in
  Torr, mTorr, mbar, or Pa starts logarithmic (`log10` of the value
  drawn, decades labelled). The tray: the selected runs; the time and
  each entry's value under the pointer; a box per entry under its
  device, with its colour; time and each pane automatic or typed, and
  each pane linear or logarithmic. The run is read on a worker thread,
  again on Refresh and when a running run ends. Tests: `chart.rs`
  (steps, Held, retries; breaks at a missing value and lost rows but
  not while Held; panes by unit; an hour at 10 ms cut to its columns
  with a spike kept); `chart_view.rs` (typed axes, the log axis, the
  read-out, the label rows); in `app.rs`, a descum run written with the format's own
  functions, drawn as three panes, entries hidden and shown, the value
  under the pointer, a typed time checked, the top pane's Y axis
  still after 30 frames; `vc-theme` the new tokens'
  contrast.
- [x] **12.9 Several runs:** selecting up to 12, lining up by step and
  by time, colour by run or by entry, the values that differ.
  *Check:* the line-up tests; the user looks at ten runs of one
  recipe.
  *Result (2026-12-13):* every selected run is read, each on a worker
  thread, and drawn. `chart.rs`: each part of a run has a key (before
  the steps, step *n*, after); `LineUp::by_step` gives each key a slot
  as wide as its longest part among the runs drawn; `lined_up` moves a
  run's lines onto it, breaking a line where its part ends; `x_of` places
  a time Held or a retry. By time, a run's own seconds. `differences`
  reads each run's recipe from its header, an asked value as the run
  used it, and lists by the recipe's name, the run values, and each step
  by number every value not the same in all; a whole number reads as
  the recipe has it, `300`. `chart_view.rs`: the entries are those of
  every run drawn, by name, made again only when the runs or the line-up
  change; a colour per run, with a switch to a colour per entry (with
  one run, per entry); the step edges and names of the line-up; the
  time Held and the retries with one run only; with several, each
  entry's value under the pointer for each run, with the run's colour,
  and the runs an entry is only in. The tray lists the selected runs
  with their colour and a box each, to hide one without unselecting it,
  and the line-up and colour switches. Under the chart, with several
  runs, the recipe values that differ, a column per run, or that they
  are the same throughout; the panes stay above it, and scroll by their
  bar when they need more room, so its edge can be dragged (found when
  the user looked); the names above them are painted outside that
  scroll area, which would clip them. A gap is a break, "no rows" under the
  pointer (D138). Tests: `chart.rs` (the line-up of two runs with
  different steps; the values that differ, asked values among them);
  `chart_view.rs` (the entries of several runs, a run hidden, made once);
  in `app.rs`, two descum runs drawn, the descum at the same X, what
  differs listed, the table's edge dragged, the names above the chart
  painted where they are seen, by time, a run hidden, a run cleared
  in the tray. Left open: a run with no steps lined up by step (Q8).
- [x] **12.10 Export** from the tray: where the files go follows what
  theme export does.
  *Check:* the CSV opens in a spreadsheet with its columns named.
  *Result (2026-12-13):* the tray ends with Export: "Export the run…"
  or "Export *n* runs…", for every selected run, disabled with the
  reason below the level of `run_data.export` (Operator by default).
  As theme export does, the application asks with the system's file
  dialog, on a worker thread: here for a folder, as a run is two files,
  opening on the folder last exported to. Each run is written through
  `Gateway::export_run`, so each is checked and logged; the tray and
  the notice say how many runs went where, or which were not and why.
  Tests: in `app.rs`, Export refused at Viewer with "Needs Operator";
  at Operator it asks for a folder; the CSV's first row names each
  column with its unit, it has as many rows as the footer counts, and
  the JSON is beside it.
- [x] **12.11 The Behaviors tab:** the log shape in a behavior's
  properties.
  *Check:* the screen tests; a shape added on screen is in the next
  run's file.
  *Result (2026-12-13):* a system behavior's properties end with "Log
  shape", under the recipe shape: "Add a log shape"; the sample period
  and the period while Held in ms, empty for the default, which the
  field shows; the readings, each with its title (empty for the made
  one, which the field shows), Up, Down, and Remove; "Reading to add",
  which offers each reading of the system's own devices not in the log
  yet; "Add the readings of the devices it commands", the helper of
  D133; and "Remove the log shape". A tool behavior has none. What is
  wrong (no reading, a period not a whole number of cycles) is the
  draft's problem, shown above and on Save, from the same check the
  file gets. Saved with the behavior at Admin; kept through a save, as
  the draft is the whole behavior. Found and fixed: a behavior saved
  after startup was recorded as `behavior 5`, as the recorder named
  behaviors from the description it started with; the gateway's
  shared book now has each behavior's name and title as saved, with the
  log shapes. Tests: in `app.rs`, a new behavior given a log shape on
  screen (two readings, one moved up and one given a title, a period
  typed), saved, run, and its run's file read: the readings in that
  order with their titles, the period, and the behavior's name; the
  helper adds the MFCs' readings `argon_oxygen` commands, and Remove
  and Undo.
- [x] **12.12 The demo tool,** and a measurement: a general compressor
  over a day of bench run files, written into "Delta compression"
  above.
  *Result (2026-12-14):* the demo tool's `process` logs its 11
  readings, each titled, and `pump_down` the chamber gauge, at 100 ms
  and 1 s while Held; the bench's `recipe` logs the MFC's setpoint and
  flow and the gauge. With 11 readings the log shape filled a
  behavior's properties and pushed the selected node's fields off
  screen, so it is now under a heading, closed at first, that counts
  its readings. The measurement is above, on an hour of bench runs
  rather than a day: the files are alike from one hour to the next,
  and the spread over five files is small. From those runs, the chart
  was fixed (D138): `egui_plot` drew a dense line as a band that
  overshot where a value stepped, showing spikes the data did not have;
  an edge was drawn at the row with no step a repeating behavior
  writes between rounds, a second mark 10 ms before each first step;
  lined up by step, the parts were sorted by step number, so one
  repeating run showed every Low first; and a run with no steps pushed
  the other runs' steps along (Q8, now closed). Added: a "Step marks"
  box in the tray, at most three rows of step names, and Ctrl-drag to
  move along time. Tests: the config test for the demo's log shapes;
  in `chart.rs`, a repeating run lined up in the order it ran and a
  run with no steps on its own time; in `chart_view.rs`, the edges.
- [x] **12.13 Documents:** architecture (the planned section becomes
  what was built), AGENTS.md (a section "Process data"), the
  add-device skill (a kind's readings can be logged),
  `docs/target-setup.md` (the runs directory, its size, copying it
  off the tool), and the code comments that name Goals 12 and 13
  (`vc-api` and `vc-gateway`'s `lib.rs`; `datalog.rs`, `alarms.rs`,
  and `app.rs` in `vc-operator`).
  *Result (2026-12-14):* the architecture's process data section says
  what was built, file by file, and its diagram's recorder takes log
  rows, not snapshots, with a note that the task's steps 1 and 9 are
  EtherCAT's process data. AGENTS.md has "Process data": a record only,
  the row's rules in the task, the log shape names variables, the
  format number, nothing deleted, export through the gateway, the
  chart draws what was recorded. The add-device skill asks which
  readings the demo should log and says a kind's readings are logged
  through `DeviceStatus::reading`, with no value rather than a made-up
  one. `docs/target-setup.md` has a section 8, the runs directory, its
  layout, its size per hour, and copying it off with `rsync`. The
  comments that named Goal 13 name the service split, a future goal
  (D130), and the Alarms tab's says its history is the Alarms goal, not
  Goal 12; `vc-gateway`'s `lib.rs` says it keeps the process data.
  `datalog.rs` was right as it was.
- [x] **12.14 On the target.** The version, 0.12.0.
  *Check:* the acceptance criteria below.
  *Result (2026-12-14):* the criteria not covered by tests passed at
  the screen on the demo (a descum and a pump-down recorded, a recipe
  changed between two runs, a run cut short by `kill -9`, and the 13
  sample runs of step 12.9 for the line-up and the thirteenth) and on
  the bench's real bus. A test was added for a run held and retried,
  and for `held_period_ms` 5000 (`crates/vc-gateway/tests/recorder.rs`).
  The pump-down's pressure was drawn from 700 Torr to 1e-4 Torr, where
  the demo's `pump_down` ends, rather than 5e-5. Two criteria could
  not be met as written. A log shape cannot name a reading twice and
  no tool has 64 readings, so the timing run logged the bench
  `recipe`'s 3 readings every cycle, and a 64-entry row was timed
  apart: 0.31 µs mean, 5.3 µs at most over 100 000 rows
  (`crates/vc-system/tests/rows.rs`, ignored, run by hand). Timing
  (D82): 150 µs without a log, 180 µs logging every cycle, 0 overruns
  in both; the second is worse by 30 µs, accepted by the user as the
  spread between runs (Goal 11's two runs differed by 27 µs), since a
  row costs 0.3 µs on the cyclic core and the file is written on
  another. The 36-minute run at 10 ms (216 954 rows, none lost) was
  drawn, zoomed, and panned; the cursor lagged by about half a second
  with the whole run in view, found to be 2 200 step edges and 6 500
  pieces of line, and fixed (D138). Closing, `kill -9`, and a cable
  pull left every output off. Details in `docs/target-setup.md`.

## Acceptance criteria

Recording:

- On the demo tool, a descum run leaves one `.vcrun` file under
  `chamber/<year>/<month>/` with 11 columns, a row every 100 ms, and
  a footer that says succeeded and gives each step's counted time
  equal to the recipe's.
- The command log's start entry has the same run id as the file.
- A run held 23 s into its step and retried has rows with status Held,
  a row every 100 ms while `on_hold` brought the flows to 0, one row a
  second while it waited, `retries` 1 afterward, and a footer with 1
  retry on that step.
- The same with `"held_period_ms": 5000` in the log shape has one row
  every 5 s while it waited, and the file's header says so.
- An aborted run has rows through `on_abort`, status Aborting, and a
  footer that says aborted and by whom.
- `chamber.pump_down`, which has no recipe, leaves a file with one
  column.
- A behavior with no `log` leaves no file.
- A run started by the tool has the tool's run in its header.
- `kill -9` during a run leaves a file that the list shows as cut
  short and the chart draws up to its last whole row.
- With the runs directory read-only, a run starts and ends as always,
  the status bar says process data is not writing, and the command log
  is complete.

The list:

- After ten descum and three oxide-etch runs, the recipe filter
  "Descum" lists ten; "ended: aborted" lists the aborted ones; "with
  retries" the retried ones.
- A run on a recipe edited since is marked.
- Deleting a month's `index.jsonl` and opening the tab lists the same
  runs.

The chart:

- One run: flows on an sccm pane, pressure on an mTorr pane, power on
  a W pane, one X axis; step edges named; dashed setpoints.
- Unticking an entry in the tray removes its line, and its pane when
  it was the last one there.
- Typing a Y range for one pane holds it while the others stay
  automatic; double-click returns it to automatic.
- The pump-down's pressure on a logarithmic Y axis is drawn from
  700 Torr to 5e-5 Torr.
- Ten descum runs selected with only `apc.pressure` ticked: ten lines
  in ten colours on one pane, step 2 starting at one X for all of
  them, although their settling times differ. By time, the same lines
  start step 2 at different X.
- A thirteenth run is refused with the reason.
- Two runs of one recipe, one with the O₂ flow changed before it ran:
  the table of differing values names the step, the parameter, and
  both values.
- An hour's run at a 10 ms period is drawn, zoomed, and panned without
  the screen stalling.

Export:

- Export of a run writes a CSV whose first row names each column with
  its unit, with as many data rows as the file's footer counts.

Files:

- A behavior file with a `log` in `tool.json`, an entry naming another
  system's device, an unknown variable, or a `period_ms` or
  `held_period_ms` of 15 on a 10 ms bus stops startup with the owner,
  the behavior, and the key.
- A `.vcrun` of an unknown format number is listed as unreadable, by
  name, and the rest of the list works.

Timing and faults:

- Two 30-minute runs on one day, as in D82: one with the Goal 11
  files, one with `chamber.process` logging 64 entries every cycle. 0
  overruns, no lost rows, and a maximum latency no worse with.
- Closing the application, `kill -9`, and a cable pull leave every
  output off, as in Goals 2 to 11.

## Settled in step 12.1

All with the user on 2026-12-13. "Chose" is the user's answer to a
question or the user's own idea; "accepted" is a proposal of this
document that the user agreed to.

| # | Question | Settled | How | Decision |
|---|---|---|---|---|
| 1 | The goal's number and the later goals | Process data is Goal 12. Configuration, alarms, and the service split are future goals with no number | Chose | D130 |
| 2 | How runs are stored | A file per run, own binary format, a folder per system, by year and month | Chose | D131 |
| 3 | Delta compression | Not now; `encoding` in the header leaves room; measured in 12.12 | Accepted | D132 |
| 4 | Where the log shape lives | On the behavior, beside `recipe`; not on the `steps` node. Recorded from the behavior's start to its end | Chose | D133 |
| 5 | What an entry is | A variable, `device.reading`; readings only, no device states; written by hand, with a helper from the recipe's bindings | Accepted | D133 |
| 6 | Sample period | 100 ms by default, `period_ms` per shape | Chose | D134 |
| 7 | Rows at edges | A row in any cycle where the step, the status, or the retry count changes | Accepted | D134 |
| 8 | The period while Held | `held_period_ms` in the log shape, 1 s by default | Chose, changing the proposal of a fixed 1 s | D134 |
| 9 | How rows leave the task | A ring of their own, drained by the ring drain, written by a recorder thread; a full disk never stops a run | Accepted | D135 |
| 10 | Deleting runs, retention | Not in this goal; a warning below 5 GB free | Accepted | D135 |
| 11 | The file's layout, the footer, cut-short runs | As above | Accepted | D136 |
| 12 | Finding runs | `index.jsonl` per month, written again from the files when missing; filters by system, behavior, recipe, date, ending, retries | Recipe filter: chose. The rest accepted | D137 |
| 13 | A running behavior's run | Listed and drawn to its last flushed row, with Refresh; not followed live | Accepted | D137 |
| 14 | Units on the chart | A pane per unit, one X axis. To try first; one pane with scaled lines if it does not read well | Chose | D138 |
| 15 | Lining runs up | By step, with a switch to time | Chose | D138 |
| 16 | How many runs at once | Several; 12 at most; a colour per run, with a switch to a colour per entry | Several: chose. The rest accepted | D138 |
| 17 | The chart's library | `egui_plot` | Accepted | D139 |
| 18 | CSV export | In this goal; `run_data.export` at Operator; a CSV and a JSON file of the header and footer | Export: chose. The rest accepted | D140 |
| 19 | The table of recipe values that differ | In this goal | Accepted | D140 |

## Risks

| Risk | Mitigation |
|---|---|
| The disk fills over years | The numbers above; a warning below 5 GB; `docs/target-setup.md` says how to copy runs off; compression has its place in the header |
| Recording costs cycle time | A row is a copy of at most 64 numbers on a wait-free ring; the timing run logs 64 entries every cycle |
| A stalled disk loses rows | A writer thread and bounded queues; lost rows counted, in the footer, and drawn as a gap; control never waits |
| Power is lost during a run | Rows are fixed width and flushed each second; the file is read up to its last whole row |
| A hold left over a weekend | `held_period_ms`, 1 s by default: about 30 MB for 30 entries over 60 hours. A shape that sets it to one cycle writes about 3 GB in the same time, which the Behaviors tab says beside the field |
| A log shape changes and old runs stop matching | Each file has its own columns; runs match by column name; the tray says which runs have an entry |
| Lining up by step misleads when settling differs inside a step | The switch to time; step edges drawn; lining up at the counted time is noted for later |
| Twelve lines in one pane cannot be told apart | A colour per run, the runs listed with boxes in the tray, the reading under the pointer; the palette is looked at by the user in 12.9 |
| Someone treats the log as proof of a process | It records what VacuumCore read from its devices, with gaps marked; it is not tamper-evident, as the command log is not |
| Our own format outlives its reader | The header is one line of JSON that `head -2` shows; the layout is in this document; CSV export |
| `egui_plot` does not fit the theme rules | Its colours and sizes are set from theme tokens; if it cannot be, step 12.8 says so before the chart is built on it |
