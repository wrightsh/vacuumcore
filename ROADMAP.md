# Roadmap

Work is organised as numbered goals. Each goal is a small, runnable thing with
written acceptance criteria in `docs/goals/`. Goals are not tied to dates.
Later goals are sketches and will be rewritten when they become current.

## Works today

- **Goal 1 — Digital I/O bench panel.** Done 2026-11-17.
  A Rust application that drives one EL2008 and reads one EL1008 through the
  IgH master, with an egui panel: on/off per output, live input display, and
  per-output toggling at a set frequency.
  Plan: [docs/goals/goal-01-digital-io.md](docs/goals/goal-01-digital-io.md)

- **Goal 3 — Device state machines.** Done 2026-11-23.
  Devices are state machines in `vc-device`, tested with no bus: a generic
  two-position device and a valve (Open, Closed, Opening, Closing, Fault;
  commands Open, Close, Reset). A device file names each device, its system,
  timeouts, fault behaviour, and bus signals. The cyclic task steps them
  every cycle, each timed transition reports its time in bus time, and
  `vc-bench --devices` shows and commands them.
  Plan: [docs/goals/goal-03-device-state-machines.md](docs/goals/goal-03-device-state-machines.md)

## In progress

- **Goal 2 — Analog I/O and a terminal catalogue.** Add analog in/out
  terminals (e.g. EL3xxx / EL4xxx), scaling to engineering units, and a
  data-driven description of terminals so new slices do not need new code.
  The bus layout comes from a config file instead of being built in.
  Steps 2.2–2.6 merged; 2.7 (faults with the new outputs) in review.
  Plan: [docs/goals/goal-02-analog-io-and-catalogue.md](docs/goals/goal-02-analog-io-and-catalogue.md)

## Next

The tool is a tree, Tool → System → Device. Systems run behavior trees;
devices run state machines.

- **Goal 4 — Operator application.** The main GUI, in this repository, in
  Rust and egui like the bench panel.
  - Tabs: **Run**, **Manual**, **Recipe**, **Alarms**, **Maintenance** (the
    raw I/O panel). Manual is built out
    in this goal and Alarms lists current device faults; Run and Recipe
    are placeholders until the goals that fill them.
  - **Manual** is a graphic of the tool. Each system has its own subtab or
    window (pop-out windows were dropped in 4.11; see Goal 8). Each device
    is one clickable icon that changes with its state.
    Clicking it opens a tray on the right with the device's commands, its
    state, and its timing.
  - **Themes.** The application is drawn from semantic design tokens:
    built-in light and dark themes, named user themes in JSON that
    override part of a base theme, accent colour ramps, spacing, radius,
    and size tokens, switching at runtime, import and export.
  - Device types, each a state machine with its own tests, then an icon
    and a tray: valve with open and closed inputs, valve with no inputs,
    pressure gauge, MFC, turbo pump, RF generator (Advanced Energy
    RFG 1250 as the first example).
  - A system is a named group of devices with a drawing. It gets
    behaviour in Goal 6.
  Plan: [docs/goals/goal-04-operator-application.md](docs/goals/goal-04-operator-application.md)

- **Goal 5 — Command registry, access levels, and command log.**
  - Every command gets a stable id, a label, and a default access level,
    in one registry in `vc-api`.
  - A command gateway is the only way a client reaches the cyclic task: it
    checks the user's level and the device's state, logs the request, and
    only then queues the command. The cyclic task reports what happened to
    each one.
  - People log in with a name and a password, one account per level
    (Operator, Process, Service, Engineer, Admin), kept in VacuumCore's
    own password file (D60). Every tab is open to everyone; each command
    needs a minimum level (D61). `access.toml` can raise a level, and
    lower one only with a written reason. All off works at every level.
  - Every command is logged, and a new **Datalog** tab shows them under a
    **Commands** subtab.
  Plan: [docs/goals/goal-05-access-levels-and-command-log.md](docs/goals/goal-05-access-levels-and-command-log.md)

## Later (sketch, order negotiable)

- **Goal 6 — Systems and behavior trees.** Chamber and loadlock systems
  that sequence their devices (pump down, vent, transfer) with a behavior
  tree each, plus software interlocks between devices. Fills the Run tab.
  Tool-level commands for the Run tab join the Goal 5 registry with their
  own levels.
- **Goal 7 — Whole-tool configuration, alarms, recipes.** A tool defined
  entirely in config: systems, devices, I/O mapping, trees. Alarm handling
  and history fill the Alarms tab; recipes fill the Recipe tab. Data
  logging starts here, as more subtabs of Datalog (process data, trends),
  with retention for the command log.
- **Goal 8 — Split into service and client, and agents.** VacuumCore
  becomes a headless daemon under systemd. The operator application and
  the bench panel become clients over the API they already use in-process,
  each with its own session through the Goal 5 gateway.
  Pop-out system windows, dropped from Goal 4 step 4.11 because the target
  has one screen, can come back here if a multi-screen tool needs them:
  with separate clients, a second window can simply be a second client.
  - `vc-cli`: list the command registry, and run JSON scripts of commands
    on the simulator or the bus.
  - An MCP server (`vc-cli mcp`) that exposes the registry to AI agents:
    list and describe commands, read the tool's state, execute commands.
    Headless on the simulator, or connected to the running service, which
    accepts agents only when a station setting allows it, and only on this
    machine.
  - Agents are their own kind of user with their own token, never a person's
    login. They are read-only, unless a person at the station confirms
    each command (D58). Every agent command is logged like any other.

## How to follow along

Each goal document has a step checklist. A step is done when its code is
merged and its check passes on the bench hardware.
