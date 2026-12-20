# Goal 15 — Tool folders and files

Status: done (2026-12-20, version 0.15.0), with the recipe folder's
move to the station file (D164, 2026-12-19) and the timing criterion
of D165. Written 2026-12-16 (D157 to D159)
from the user's description and one round of
options in conversation the same day, as part of what was then one
goal; split from Goal 14 on the user's suggestion. The table under
"Settled so far" says which choices are the user's and which are
proposals of this document. The user accepted the proposals as written
on 2026-12-16. Step 15.1 stays open until AGENTS.md's "Layout"
section follows; this document, the decisions, the roadmap, and
AGENTS.md's scope rule (2026-12-17) are in the repository.

Written against the repository at 0.13.0, with Goal 14 (editors,
[goal-14-editors.md](goal-14-editors.md)) proposed. The two goals
touch in one place, the layout file, and either can be done first: "If
Goal 14 is not done" below says what changes.

## Outcome

A tool is one folder, so several simulated tools can sit side by side,
and a person can see where every file is.

1. **A tool is a folder.** `tools/<name>/` holds a tool's bus file,
   device file, layout, behaviors, recipes, and run screen.
2. **`--tool <name or folder>`** starts it, in place of up to ten
   flags. Every flag of 0.13 still works.
3. **Station data per tool.** What a station writes (saved behaviors,
   recipes, the run screen, the layout, settings, runs, the command
   log) is kept per tool on the simulator, so two simulated tools no
   longer share one directory.
4. **Files, on the Settings tab.** A table of every file and folder
   the application reads or writes: where it is, why it is there (a
   flag, the tool folder, a setting, the default), and whether it
   exists and can be written.

## Not in this goal

The simulated tools themselves. This goal makes the place for an
evaporator, a PECVD tool, an RIE beyond the demo, and a track coater;
each needs device kinds and a simulator model of its own, and is a
goal or a step of one. The demo tool, the bench, and
`test-two-systems` are the folders of this goal.

Editing devices, signals, interlocks, or the bus on screen: the goal
after this one, which a tool folder gives one place to write to.

Changing tools while the application runs: a tool is chosen at start.
Choosing a tool from a list on screen. Installing or packaging tool
folders. Changing a location from the Files table, but for the recipe
folder (D164). Moving anything on the target. Retention
and deleting files. The service split.

Nothing in this goal adds to the cyclic task or changes what a file
holds; it changes where files are looked for.

## What is there today

- **Starting a tool** takes up to ten flags: `--config`, `--devices`,
  `--layout`, `--behaviors`, `--recipes`, `--run-screen`, `--access`,
  `--users`, `--log-dir`, `--runs-dir`.
- **The demo tool** is compiled in (`include_str!` in `vc-config`) and
  is used on the simulator when neither `--config` nor `--devices` is
  given.
- **On the simulator every tool shares** one `behaviors/`, `recipes/`,
  `run.json`, and `settings.json` in the per-user directory.
  `load_behaviors_from` already leaves out files whose owner this tool
  does not have, with a note. Two tools that both have a `chamber`
  would load each other's `chamber.json`, and one of them would stop
  at startup.
- **`configs/`** holds the demo tool as a folder, `test-two-systems`
  as a folder, and 17 loose bench files. About 30 of its paths are
  named in code and tests.
- **Each location is worked out where it is used**, from the
  arguments: `behaviors_dir`, `recipes_dir`, `run_screen_path`,
  `settings_path`, `log_dir`, `runs_dir`, `users`.
- **The Settings tab** shows the recipe folder and no other location.

## Design for this goal

### Where things live

```
tools/                    new: a folder per tool (replaces configs/)
docs/examples/            the access example
crates/vc-config          + tool.rs: tool.toml; the list of built-in
                            tools
crates/vc-host            + tool.rs: finding a tool by name or folder;
                            locations.rs: every location, resolved once
apps/vc-operator          + files.rs: the Files section; --where
apps/vc-bench             + --tool, --where
```

No new dependency.

### Words

| Word | Meaning |
|---|---|
| Tool folder | A folder that defines one tool: what ships |
| Built-in tool | A tool folder compiled into the applications, for the simulator |
| Station data | What a station writes for a tool: saved behaviors, recipes, run screen, layout, settings, runs, logs |
| Location | One file or folder the application reads or writes, with why it is where it is |

### The tool folder (D157)

```
tools/
  rie/                      the demo tool
    tool.toml
    bus.toml                with its [sim] section
    devices.toml
    layout.json
    run.json
    behaviors/  tool.json  chamber.json  loadlock.json
    recipes/    descum.json  oxide_etch.json  ar_points.json  …
  bench/                    the bench and its set-ups
  test-two-systems/
  evaporator/  pecvd/  track-coater/      later goals
catalog/                    terminal files, shared by every tool
themes/                     shared
```

**`tool.toml`:**

```toml
format = 1
name = "rie"            # also the name of its station data
title = "RIE (demo)"
# Optional; these are the defaults.
bus = "bus.toml"
devices = "devices.toml"
catalog = []            # extra catalogue folders, beside the shared one
```

- An unknown key is an error, naming the file and the key. A `name`
  is lower case letters, digits, `-`, and `_`, since it names a
  folder.
- The other files are found by their names in the folder and may be
  missing: no layout is a plain grid, no behaviors is a tool with
  none, no run screen is an empty Run tab, as today.
- The simulator's model stays in the bus file's `[sim]` section, so a
  simulated tool is whole in its folder.
- `tool.toml` is the folder's; `behaviors/tool.json` is the behaviors
  of the tool as an owner. They are different things with one word,
  and the Files table names each.

**Starting a tool.**

- `--tool <name>` is a built-in tool; `--tool <folder>` is one on
  disk. A name is looked for among the built-in tools first; what is
  not one is taken as a folder, and a folder with no `tool.toml` is
  refused by name.
- With no `--tool`: on the simulator, `rie`; on the real bus,
  `/etc/vacuumcore/tool` if it exists, and otherwise what 0.13 does.
- Every flag of 0.13 still works and comes first, file by file. A
  station started with its 0.13 command line starts the same.
- **Built-in tools** are compiled in, as the demo is today, from a
  list in `vc-config` with one entry per folder. A test fails when a
  file under `tools/<name>/` is not in the list. Built-in tools run on
  the simulator; on the real bus a tool is a folder on disk or flags.
- The window's title and the header name the tool by its title.

**`configs/` goes away.**

- `configs/demo-tool` becomes `tools/rie`. The documents go on
  calling it the demo tool.
- The bench files become `tools/bench`, with a folder for each bench
  set-up that has its own bus or device file.
- `configs/test-two-systems` moves as it is.
- The access example moves to `docs/examples/`.
- Step 15.2 lists each file's new place before anything moves.

### Station data (D158)

**What ships and what a station writes.** The rules of today, with
"built in" read as "the tool folder's":

| File | Rule |
|---|---|
| Bus, devices | Read from the tool folder. Never written |
| Behaviors, by owner | The station's file for an owner is used in place of the tool folder's (as now) |
| Run screen, layout | The tool folder's until one is saved; then the station's |
| Settings values | The station's; the declarations' defaults otherwise |
| Recipes | The tool folder's are copied into an empty recipe folder at the first start (as now) |
| Station file | The station's: the recipe folder it chose (D164) |
| Runs, command log | The station's |
| Users, access | The station's, for every tool it runs |

**Where station data is.**

| | Simulator | Real bus |
|---|---|---|
| Saved files | `<config dir>/tools/<name>/` | `/var/lib/vacuumcore/`, as 0.13 |
| Runs | `<data dir>/tools/<name>/runs/` | `/var/lib/vacuumcore/runs/`, as 0.13 |
| Command log | `<data dir>/tools/<name>/log/` | `/var/log/vacuumcore/`, as 0.13 |
| Users | `<config dir>/users.toml`, as 0.13 | `/var/lib/vacuumcore/users.toml`, as 0.13 |
| Access | built-in levels, or `--access` | `/etc/vacuumcore/access.toml`, as 0.13 |

- A station on the real bus is one tool, so nothing moves on the
  target. On the simulator each tool has its own folders, which is
  what keeps an evaporator's `chamber.json` from the RIE's.
- A tool started from flags alone, with no name, keeps its station
  data where 0.13 has it.
- **Files left from 0.13 on the simulator** (`behaviors/`, `recipes/`,
  `run.json`, `settings.json`, and `runs/` and `log/` directly in the
  per-user directories) are not moved and not read. When they exist
  and the tool's own folders do not, the terminal says where they are
  and where they would go. The Files section names them for as long
  as they exist, and whether the tool has its own (added 2026-12-19).
  Nothing is copied silently.
- The recipe folder a station chooses is in its station file,
  `station.json`, beside the behaviors directory, and so per tool on
  the simulator (D164, 2026-12-19; until then it was kept per tool in
  `operator.json`). Every application that runs the tool reads it.
  One an earlier version kept in `operator.json` is named on the
  terminal while the station has no station file, and never used.

**`station.json`:**

```json
{ "format": 1, "recipes_dir": "/srv/recipes" }
```

An unknown key or another format stops startup, naming the file.
Without `recipes_dir`, or with no file, the folder is the default.

### Locations and the Files section (D159)

```
┌ Settings ─ Files ────────────────────────────────────────────────────────┐
│ Tool   RIE (demo)   rie   built in        Version 0.15.0   Simulator     │
│                                                                          │
│ What           Where                              From         State     │
│ Bus file       tools/rie/bus.toml                 built in     read      │
│ Device file    tools/rie/devices.toml             built in     read      │
│ Layout         ~/.config/vacuumcore/tools/rie/    station      saved     │
│                  layout.json                                   12-16     │
│ Behaviors      ~/.config/vacuumcore/tools/rie/    station      2 of 3    │
│                  behaviors/                                    owners    │
│ Recipes        /srv/recipes                       setting      14 files  │
│ Run screen     tools/rie/run.json                 built in     not saved │
│ Settings       ~/.config/…/rie/settings.json      station      missing   │
│ Process data   ~/.local/share/…/rie/runs/         default      212 GB    │
│ Command log    ~/.local/share/…/rie/log/          default      writable  │
│ Users          ~/.config/vacuumcore/users.toml    default      writable  │
│ Access         built-in levels                    default                │
│ Catalogue      catalog/ (built in)                default      9 files   │
│ Themes         ~/.config/vacuumcore/themes/       default      2 files   │
│ This screen's  ~/.config/vacuumcore/operator.json default      writable  │
│   own settings                                                [Copy]     │
└──────────────────────────────────────────────────────────────────────────┘
```

(The sketch shortens two paths with "…" to fit this page; the screen
never does.)

- **`Locations` in `vc-host`**: every location resolved once, at
  startup, from the arguments, the tool folder, and the saved
  settings. Startup and the screen read the same value, and the
  functions that each work a path out today take it from there. A
  location cannot be shown from one place and used from another.
- **From** is one of: a flag (named), the tool folder, built in, the
  station, a setting, the default.
- **State** says what is true now: missing, read, the number of files,
  writable or not, the free space for the runs directory (with the
  warning the status bar already gives below its limit). It is read
  when the section is opened and on Refresh, off the UI thread.
- For behaviors it says how many owners the station has a file for. A
  station file that differs from the tool folder's is marked, so a
  tool folder that was updated under a saved file is seen.
- Open to everyone to read (D61). Each row has Copy, which puts the
  whole path on the clipboard. Paths are shown whole, wrapped.
- The recipe folder is changed from its row (D164): Change… at
  Admin opens its controls under the header, greyed with why below
  Admin and when `--recipes` names the folder. The Recipes category of
  Settings is gone. No other location is changed from the screen.
- **`--where`**, in both applications, prints the same table and
  exits, for a target with no screen to hand. It opens no bus and
  starts no cyclic task.

### If Goal 14 is not done

The layout is then still `layout.toml`, read at startup and never
saved: the tool folder holds `layout.toml`, the Layout row's From is
the tool folder or `--layout`, and there is no station copy. With
Goal 14 done first, its layout file moves from beside the behaviors
directory into the rule above, as `run.json` does.

### Files that change

- **`tool.toml`** is new.
- No other file's contents change.
- **Where files are** changes on the simulator only, as above.
- **`station.json`** is new: the recipe folder a station chose.
- **`operator.json`:** no longer holds the recipe folder (D164).
- **In the repository:** `configs/` becomes `tools/`.
- The release is 0.15.0.

### Tests

- `vc-config`: `tool.toml` and each refusal; every tool folder in the
  repository loads; the list of built-in tools has every file under
  `tools/`.
- `vc-host`: `Locations` for the simulator, the real bus, `--tool` by
  name and by folder, and each flag over it; the 0.13 command lines of
  `docs/target-setup.md` give the paths they gave; two tools with a
  system of one name keep separate files; files left from 0.13 named
  and not read.
- `vc-gateway`: a save of a behavior, a recipe, the run screen, and
  settings each lands in the tool's own folder.
- Screens with `egui_kittest`, by label: the Files table, a row from a
  flag, a read-only folder, Copy.

## Steps

- [x] **15.1 Decisions and this document.** D157 to D159; the
  roadmap; AGENTS.md's scope rule and its "Layout" section.
  *Check:* the user has accepted or changed each proposal below, and
  this document leaves nothing open.
  *So far (2026-12-16):* the proposals accepted as written; this
  document, D157 to D159, and the roadmap are in the repository;
  AGENTS.md's scope rule since 2026-12-17, with Goal 14's. Its
  "Layout" section followed the move (15.4), 2026-12-18.
- [x] **15.2 The list:** every file under `configs/` with its new
  place, and every place in code, tests, and documents that names
  one.
  *Check:* the user reads the list before anything moves.
  *Done (2026-12-18):* the list is under "The list (step 15.2)"
  below, with the user's answers on the bench of the same day (D157);
  the user read it and accepted it ("Looks right").
  Goal 14 was done first, so "If Goal 14 is not done" no longer
  applies: the layout is `layout.json` and moves as `run.json` does.
- [x] **15.3 `tool.toml`:** parse and check; the built-in list.
  *Done (2026-12-18, PR #123):* `vc-config/src/tool.rs`: `parse_tool`
  (format 1; an unknown or missing key, another format, a name that
  cannot name a folder, an empty title, or an absolute path refused
  with the file), `BUILT_IN_TOOLS` and `BUILT_IN_FILES`, and
  `built_in_tool` by the name in its `tool.toml`. `catalog` lists
  folders, read as `--catalog` folders are. The two `tool.toml` files
  sit in `configs/` until the move, `test-two-systems`'s with
  `bus = "../demo-tool/bus.toml"`; the tests read `configs/` until
  then. Tests: every tool folder loads; the built-in list is the files
  of the built-in folders, text for text; each built-in tool resolves
  whole; the bench is not built in.
- [x] **15.4 The move:** `tools/`, the three folders, the bench
  set-ups.
  *Check:* `cargo xtask ci`; nothing names `configs/`.
  *Done (2026-12-18):* every file moved as the list says; eight
  `tool.toml` files for the bench (`bench` and its seven set-ups) and
  `test-two-systems` on `../rie/bus.toml`. `BUILT_IN_FILES` under
  `rie/`. The tests read `tools/`: every bus file under it resolves,
  and every one of the ten tool folders loads. AGENTS.md "Layout",
  the architecture, the README, the add-device skill, and the command
  blocks of `docs/target-setup.md` name the new places, with a note
  where the records keep the old ones. `cargo xtask ci` passes; what
  still names `configs/` is the records and Goal 15's own text. The
  window still calls the demo `demo-tool` until 15.6.
- [x] **15.5 `Locations`:** resolved once; the path functions read
  it. No location changes yet.
  *Check:* the `vc-host` tests; the 0.13 command lines give the paths
  they gave.
  *Done (2026-12-19):* `vc-host/src/locations.rs`: `Locations::resolve`
  from the arguments, a `Start` (the built-in tool, the default device
  file, `--layout`, the recipe folder saved in Settings), and `Homes`
  (the per-user folders and whether the target's access file exists).
  Each `Location` is a `Place` (a path, a built-in text, or nothing)
  and a `Source` (a flag by name, built in, a setting, the default); a
  file beside a folder given by a flag names that flag. `load_tool`,
  the behaviors, settings, layout, run screen, recipes, recorder,
  command log, users, and access all read it, and the functions that
  worked a path out from the arguments are gone. Both applications
  resolve it once, before `--set-password`. Tests: the simulator and
  the real bus with no flags, the bench's target command line of
  0.13, each flag named, the recipe folder's order, and no home
  folder. Started on the simulator, the operator names the paths of
  0.13. The source "the tool folder" and "the station" come with
  15.6 and 15.7.
- [x] **15.6 `--tool`:** by name and by folder, in both applications;
  the default on each backend.
  *Done (2026-12-19):* `vc-host/src/tool.rs`: `ToolFolder::find`
  (a built-in name first, refused on the real bus; then a folder,
  refused by name without `tool.toml`), `choose_tool`, and the tool
  folder's files read alike from the built-in list or disk.
  `Locations` gains the tool and the source "the tool folder"; each
  flag comes first, file by file. The tool folder's behaviors (per
  owner), layout, run screen, and recipes (copied into an empty
  recipe folder) are used as the demo's were; the demo's special case
  in `vc-operator` is gone. The window's title and the status bar
  name the tool by its title. Choices of this step: the default tool
  is used only when none of `--tool`, `--config`, and `--devices` is
  given, so a 0.13 command line starts as it did; `vc-bench` has no
  default tool on the simulator (its 0.13 bench panel stays), and on
  the real bus takes `/etc/vacuumcore/tool` like the operator; a bus
  or device file the tool folder names and cannot be read stops
  startup naming `tool.toml` and the key. Tried on the simulator:
  no flags, `--tool test-two-systems`, a copied folder,
  `--tool rie --recipes <dir>`, and each refusal. The user saw the
  window title and status bar name the demo by its title ("Yes, title
  is right"). `--tool test-two-systems` on the user's station stopped
  on the demo's saved `chamber.json`: the shared folder 15.7 ends.
- [x] **15.7 Station data per tool** on the simulator; the note for
  files left from 0.13; the recipe folder per tool.
  *Check:* the demo tool and `test-two-systems` run one after the
  other on the simulator and each keeps its own saved behaviors.
  *Done (2026-12-19):* on the simulator a tool's behaviors,
  recipes, run screen, layout, and settings are under
  `<config dir>/tools/<name>/`, its runs and command log under
  `<data dir>/tools/<name>/` (the source "the station"); a flag still
  comes first, a tool from flags alone and the real bus keep the 0.13
  places, and users stay one file for the station. `Locations` names
  each 0.13 file or folder whose place for this tool is still empty
  (`left_from_0_13`), and both applications print it at startup;
  nothing is moved or read. `operator.json` keeps a recipe folder per
  tool under `tools.<name>.recipes_dir`; its 0.13 `recipes_dir` is for
  a start with no tool and is named on the terminal when a tool has
  none of its own; a save keeps the other tools' entries. Tests: the
  places per tool, two tools with a `chamber` apart, a tool from flags
  alone as in 0.13, files left from 0.13 named and not read, the
  recipe folder per tool, and a gateway test in
  `vc-host/tests/station.rs` (a behavior, a recipe, the run screen,
  and settings saved for `rie` land in its folder, and
  `test-two-systems` then reads none of it). Run on the simulator one
  after the other with a 0.13 `behaviors/`, `runs/`, and recipe
  setting: each named, nothing copied, each tool writing its own
  folders. The user ran the demo and then `--tool test-two-systems` on
  their own station: each started on its own folders with the 0.13
  files named, where before this step `test-two-systems` stopped on
  the demo's saved `chamber.json`. In the demo the user duplicated a
  tool behavior (`run_recipe_copy`); it was saved in
  `tools/rie/behaviors/tool.json` and there at the next start, and
  `test-two-systems`, run after it, has no station folder at all.
- [x] **15.8 The Files section** and `--where`.
  *Check:* the screen tests; the user looks at it.
  *Done (2026-12-19):* `vc-host/src/files.rs`: `Locations::rows`
  (with an application's own rows), `Locations::header`, `state` read
  from disk, and `table` for `--where`. A row: what, where (a path made
  whole, or a built-in name), from (a flag by name, `tool folder`,
  `built in`, `station`, `setting`, `default`, `0.13`), and state
  (missing, read, saved, the number of files, writable or read-only,
  the runs folder's free space with the warning below its limit; for
  behaviors how many of the tool's owners the station has a file for,
  and which differ from the tool folder's; for a layout or run screen
  not yet saved, the tool folder's file and where a save goes). A row
  for the tool file and one for the tool folder's behaviors keep
  `tool.toml` and `behaviors/tool.json` apart. Files left from 0.13
  are rows of their own for as long as they exist, "not read; this
  tool's is …" or "not read; this tool has its own, …"; the startup
  notes name only those the tool has no own copy of
  (`Locations::notes_from_0_13`, the user's choice, added to D158). `apps/vc-operator/src/files.rs`: the section, a
  category of Settings open to everyone, its state read off the UI
  thread when opened and on Refresh, a Copy per path; the operator's
  themes and `operator.json` are its own rows; a recipe folder chosen
  in Settings changes its row. `--where` in both applications prints
  the table and exits before the bus is opened; the startup notes
  come after it. Tests: the rows and states in `vc-host`, and by label
  the table, a row from a flag, a read-only runs folder, and Copy (the
  clipboard command). The user looked at the section and at `--where`
  on their own station: the behaviors row named the three files that
  differ from the tool folder's, and a start named the 0.13 runs
  folder, as the tool has no runs folder of its own until a run is
  recorded.
- [x] **15.8a The recipe folder on its Files row** (D164, added
  2026-12-19 at the user's request after reviewing 15.8).
  *Done (2026-12-19):* `vc-host/src/station_file.rs` (`StationFile`,
  `station.json`); `Locations` reads it in place of `Start`'s saved
  folder, has a `station_file` location, and `choose_recipes` writes
  it and moves the location; a Station file row in the table. In the
  operator the Recipes category is gone, and Change… on the Recipes
  row opens the folder's controls; `operator.json` keeps what an
  earlier version wrote there, named at startup and not used. Tests:
  the station file and each refusal; the folder's order (flag, station
  file, default) and its being read at the next start; a bad station
  file stopping startup; by label, an admin changing the folder on its
  row with the Recipe tab following, the button greyed for a viewer
  and under `--recipes`.
- [x] **15.9 Documents:** architecture; AGENTS.md (a section "Tool
  folders", and the tree under "Layout"); the README's first run;
  `docs/target-setup.md` (the tool folder, `--where`, what did not
  move).
  *Done (2026-12-20):* `docs/architecture.md`, a section "Tool
  folders and locations (Goal 15)" and `vc-host`'s line in the
  workspace tree. `AGENTS.md`, a section "Tool folders" (a new tool or
  set-up is a folder; a file in a built-in tool goes in
  `BUILT_IN_FILES`; every path from `Locations`; the tool folder never
  written; 0.13 flags first) and the tree under "Layout" with each
  folder of `tools/`. The README's first run, a step 5: the operator
  on the demo, `--tool` by name and by folder, where a tool's saved
  files go, and `--where`. `docs/target-setup.md`: a section 11, "Tool
  folders" (`--tool` on the target, `/etc/vacuumcore/tool`, `--where`,
  what did not move, `station.json`, the files of earlier versions on
  a development machine); the simulator's places in sections 8 to 10
  per tool; the `--tool` form beside the two bench command blocks.
  Found while writing section 11, and fixed in this step: a tool folder
  named by a symbolic link (`/etc/vacuumcore/tool` pointing at a
  set-up) is followed when opened (`ToolFolder::open`, its `link`
  kept), so `bus = "../mfc/bus.toml"` is found beside the set-up and
  not under `/etc/vacuumcore/`; the header of the Files table and
  `--where` name the folder and the link. Test: a link to
  `tools/bench/small-tool` finds `tools/bench/mfc/bus.toml`. The user
  read the architecture's section and target-setup's section 11.
- [x] **15.10 On the target.** The version, 0.15.0.
  *Check:* the acceptance criteria below.
  *Result (2026-12-20):* version 0.15.0. On the real bus, two 30-minute
  runs under `stress-ng`: 153 µs on 0.14 with its flags and 159 µs on
  0.15 with `--tool tools/bench/small-tool`, 0 overruns in both. That
  meets D165, written the same day from the earlier runs' spread (each
  under 200 µs, B no more than 35 µs above A). Every location as in
  0.14 on the target; the tool's recipes copied once into an empty
  station folder, with a note. The acceptance criteria checked with
  `--where` and starts on the target (built in, by folder, a copied
  folder, `--recipes`, an unknown key, a missing bus file, a folder
  without `tool.toml`, the files of 0.13, a read-only runs folder);
  `--where` with `--features igh` left the master idle and the slaves
  in PREOP. Found and fixed: the Files table counted the runs folder's
  files and not its runs (now "338 runs"), and said "1 owners".
  Closing, `kill -9`, and a cable pull left every output off. The
  `strace` check was not made.

## The list (step 15.2)

Written 2026-12-18 at 0.14.0, with the user's three answers of that
day added to D157: a set-up names a shared bus file in its
`tool.toml`; the bench is not built in; the three bus files without a
device file are plain files.

### Every file under `configs/` and its new place

| Now | Then |
|---|---|
| `configs/demo-tool/bus.toml` | `tools/rie/bus.toml` |
| `configs/demo-tool/devices.toml` | `tools/rie/devices.toml` |
| `configs/demo-tool/layout.json` | `tools/rie/layout.json` |
| `configs/demo-tool/run.json` | `tools/rie/run.json` |
| `configs/demo-tool/behaviors/{tool,chamber,loadlock}.json` | `tools/rie/behaviors/` |
| `configs/demo-tool/recipes/{ar_points,descum,o2_points,oxide_etch}.json` | `tools/rie/recipes/` |
| — | `tools/rie/tool.toml` (new: `name = "rie"`, `title = "RIE (demo)"`) |
| `configs/test-two-systems/devices.toml` | `tools/test-two-systems/devices.toml` |
| `configs/test-two-systems/layout.json` | `tools/test-two-systems/layout.json` |
| `configs/test-two-systems/behaviors/{tool,chamber,gasbox}.json` | `tools/test-two-systems/behaviors/` |
| — | `tools/test-two-systems/tool.toml` (new; `bus = "../rie/bus.toml"`, the bus it is tested on today, the demo's) |
| `configs/bench.toml` | `tools/bench/bus.toml` |
| `configs/bench-devices.toml` | `tools/bench/devices.toml` (the Goal 3 valve) |
| — | `tools/bench/tool.toml` (new; `name = "bench"`) |
| `configs/bench-sccm.toml` | `tools/bench/bus-sccm.toml` (plain file) |
| `configs/bench-tc-j.toml` | `tools/bench/bus-tc-j.toml` (plain file) |
| `configs/bench-ao-hold.toml` | `tools/bench/bus-ao-hold.toml` (plain file) |
| `configs/bench-gauge-devices.toml` | `tools/bench/gauge/devices.toml`, `tool.toml` with `bus = "../bus.toml"` |
| `configs/bench-turbo-devices.toml` | `tools/bench/turbo/devices.toml`, `bus = "../bus.toml"` |
| `configs/bench-interlock-devices.toml` | `tools/bench/interlocks/devices.toml`, `bus = "../bus.toml"` |
| `configs/bench-mfc.toml`, `bench-mfc-devices.toml` | `tools/bench/mfc/bus.toml`, `devices.toml` |
| `configs/bench-rf.toml`, `bench-rf-devices.toml` | `tools/bench/rf/bus.toml`, `devices.toml` |
| `configs/bench-apc.toml`, `bench-apc-devices.toml` | `tools/bench/apc/bus.toml`, `devices.toml` |
| `configs/bench-tool-devices.toml` | `tools/bench/small-tool/devices.toml`, `bus = "../mfc/bus.toml"` |
| `configs/bench-behaviors/bench.json` | `tools/bench/small-tool/behaviors/bench.json` |
| `configs/bench-recipes/flow_steps.json` | `tools/bench/small-tool/recipes/flow_steps.json` |
| `configs/bench-run.json` | `tools/bench/small-tool/run.json` |
| `configs/access/access.example.toml` | `docs/examples/access.example.toml` |

The bench's set-up names, each also its `tool.toml` `name`: `bench`,
`bench-gauge`, `bench-turbo`, `bench-interlocks`, `bench-mfc`,
`bench-rf`, `bench-apc`, `bench-small-tool`. A folder's `tool.toml`
is written in step 15.3, when the format exists; the move of 15.4
puts them in place. The comments at the top of each moved file that
name another file are changed to the new names.

### Every place in code and tests that names one

| Place | What it names | Change |
|---|---|---|
| `crates/vc-config/src/lib.rs` | 31 `include_str!` paths (`BENCH_*`, `DEMO_*`, `TWO_SYSTEM_*`) | New paths; constant names kept. The demo and test-two-systems go into the built-in list (15.3) |
| `crates/vc-config/tests/configs.rs` | `../../configs`, every bus file in it; `configs/demo-tool`; `configs/bench-devices.toml` | Every tool folder under `tools/` loads, and the three plain bus files resolve |
| `crates/vc-config/src/bus.rs:1128` | the name `configs/bench.toml` in a test | `tools/bench/bus.toml` |
| `crates/vc-host/src/load.rs:70` | `configs/bench.toml (built in)` | `tools/bench/bus.toml (built in)` |
| `apps/vc-operator/src/main.rs:86` | `configs/bench-devices.toml (built in)`; the demo's name `demo-tool` | New path; the name becomes `rie` in 15.6 |
| `crates/vc-gateway/tests/access.rs:357` | the access example | `docs/examples/` |
| `xtask/src/layout.rs:185,189` | the two layout files | New paths |
| `docs/target-setup.sh:165` | installs the access example | `docs/examples/` |
| `apps/vc-bench/tests/bench_{behavior,interlocks,trips,throttle_valve}.rs`, `crates/vc-ethercat/tests/bench.rs` | doc comments naming bench files | New paths |

### Every place in the documents

These are changed in step 15.4, with the move:

- `AGENTS.md`, "Layout": `configs/` becomes `tools/` (closes 15.1).
- `README.md` (two), `docs/architecture.md` (two),
  `.claude/skills/add-device/SKILL.md` (ten: a new bench set-up is a
  folder under `tools/bench/`, the demo tool is `tools/rie/`),
  `ROADMAP.md` (one, in Goal 15's own entry).
- `docs/target-setup.md`: the command blocks a person copies take the
  new paths, and a note at the top says where the old names are
  listed. Step 15.9 adds the `--tool` forms beside them.

These keep the names they were written with, as a record of what was
run or decided then: the closed goal documents (Goals 2 to 14),
`docs/decisions.md` up to D156, and the dated results in
`docs/target-setup.md` (a heading's "Bus file `configs/…`" on a date
before 0.15). `docs/architecture.md` gains one line: `configs/` became
`tools/` in 0.15.0 (D157), and older documents name the old places.
The check of 15.4, "nothing names `configs/`", is then: nothing in
code, tests, tool folders, or a document's current instructions.

## Acceptance criteria

Starting:

- `vc-operator` with no flags on the simulator runs the demo tool, as
  in 0.13.
- `vc-operator --tool test-two-systems` runs that tool.
- `vc-operator --tool <a folder copied from tools/rie>` runs it from
  disk, and a change to its `devices.toml` is there at the next start.
- `--tool rie --recipes /tmp/r` reads recipes from `/tmp/r` and
  everything else as `--tool rie` does.
- A `tool.toml` with an unknown key, or naming a bus file that is not
  there, stops startup with the file and the key. A folder with no
  `tool.toml` is refused by name.

Station data:

- With `--tool test-two-systems`, a behavior of its `chamber` saved;
  then `vc-operator`: the demo tool's `chamber` behaviors are the
  demo's, and the other tool's saved file is still in its own folder.
- A recipe saved, a run recorded, and a settings value saved for one
  tool are not listed for the other.
- With `behaviors/` left from 0.13 in the per-user directory and no
  folder for the tool, the terminal and the Files section name both
  places, and nothing has been copied.
- On the target, the command line of `docs/target-setup.md` as it was
  for 0.13 starts the tool with the same behaviors, recipes, run
  screen, settings, runs, and log, and no file has moved.

Files:

- The Files section lists each location in the table above with where
  it came from. Started with `--recipes /tmp/r`, the Recipes row says
  `--recipes`.
- With the runs directory read-only, its row says so.
- A station `chamber.json` that differs from the tool folder's is
  marked.
- Copy puts the whole path on the clipboard.
- `--where` prints the same rows and exits without opening a bus.
- Every path the application opens during a start and a descum run is
  in the table.

Timing and faults:

- Two 30-minute runs on one day, as in D165: one on the release
  before, one on 0.15. 0 overruns, each maximum under 200 µs, and
  0.15's no more than 35 µs above the release before.
- Closing the application, `kill -9`, and a cable pull leave every
  output off, as in Goals 2 to 14.

## Settled so far

"Chose" is the user's answer, 2026-12-16. "Proposed" is this
document's, accepted by the user the same day without change.

| # | Question | Settled | How | Decision |
|---|---|---|---|---|
| 1 | How tools are organized | A folder per tool, what ships apart from what a station writes | Chose | D157 |
| 2 | A goal of its own | Yes, split from Goal 14 | Chose | D157 |
| 3 | A real system shows where its files are | A Files section on the Settings tab | Chose | D159 |
| 4 | `tool.toml` | Name, title, and optional file names | Proposed | D157 |
| 5 | Starting a tool | `--tool <name or folder>`; the 0.13 flags still work and come first | Proposed | D157 |
| 6 | Built-in tools | Compiled in from a list; simulator only | Proposed | D157 |
| 7 | The demo tool's folder | `tools/rie`; `configs/` goes away | Proposed | D157 |
| 8 | The simulated tools themselves | Later goals | Proposed | D157 |
| 9 | The tool folder's files against the station's | Today's rules: the station's file wins per owner; recipes copied once | Proposed | D158 |
| 10 | Station data on the simulator | Per tool, under `tools/<name>/` in the per-user directories | Proposed | D158 |
| 11 | The target's paths | Unchanged; `/etc/vacuumcore/tool` if it exists | Proposed | D158 |
| 12 | Files left from 0.13 on the simulator | Named, not moved, not read | Proposed | D158 |
| 13 | One source for every location | `Locations` in `vc-host`, read by startup and the screen | Proposed | D159 |
| 14 | The Files section | A table open to everyone, with From, State, and Copy; `--where` | Proposed | D159 |
| 15 | The recipe folder | In the station file, changed on its Files row; no Recipes category (2026-12-19) | Chose | D164 |
| 16 | The timing criterion | 0 overruns, each run under 200 µs, B no more than 35 µs above A (2026-12-20) | Proposed | D165 |

## Risks

| Risk | Mitigation |
|---|---|
| The move breaks tests and documents that name `configs/` | Step 15.2 lists every file and every mention first; `cargo xtask ci` after the move |
| A station's start changes | The 0.13 flags come first; a test holds the 0.13 command lines to the paths they gave; nothing moves on the target |
| Files from 0.13 on the simulator seem lost | Named on the terminal and in Files with both places; never moved or deleted |
| A tool folder is updated and a station's saved file hides the change | The Files section marks a station file that differs from the tool folder's |
| A path shown differs from the path used | One `Locations` value for both; the acceptance check that every path opened is in the table |
| `tool.toml` and `behaviors/tool.json` are taken for each other | The Files table names each; this document says which is which |
| Built-in tools make the binary grow with every tool | Text files of a few tens of KB each; a tool on disk needs none of it |
| Two tools are given one name | A built-in name is looked for first and a folder's name is its `tool.toml`'s; the Files header shows the name and where the tool came from |
| Someone runs a simulated tool's folder on the real bus | A built-in tool is refused on the real bus; a folder on disk is a person's choice, checked against the bus as found, as today |
