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

- **Goal 3 — Device state machines.** Devices as state machines that are
  tested on their own, with no bus, and then connected to named I/O signals
  through a device file. The first is a generic two-position device (one
  digital output, two digital inputs, a timeout each way, a fault state);
  a valve (Open, Closed, Opening, Closing, Fault; commands Open, Close,
  Reset) is built on it. Every timed transition reports how long it took,
  in EtherCAT bus time. The bench panel shows and commands the devices.
  Plan: [docs/goals/goal-03-device-state-machines.md](docs/goals/goal-03-device-state-machines.md)

## Later (sketch, order negotiable)

- **Goal 4 — Operator application.** The main GUI, in this repository, in
  Rust and egui like the bench panel.
  - Tabs: **Run**, **Manual**, **Recipe**, **Alarms**. Manual is the one
    built out in this goal; the other three are placeholders until the
    goals that fill them.
  - **Manual** is a graphic of the tool. Each system has its own subtab or
    window. Each device in a system is one clickable icon, and the icon
    changes with the device's state.
  - Clicking a device opens a tray on the right with the commands that
    device accepts, its current state, and its timing. A valve shows Open
    and Close, and Reset when it is faulted, with the elapsed time and
    timeout while moving and the last open and close times.
  - A system exists here only as a named group of devices with a drawing.
    It gets behaviour in Goal 5.
  - Device types, each added as a state machine with its own tests (the
    Goal 3 pattern), then an icon and a tray:
    - valve with open and closed inputs (from Goal 3)
    - valve with no digital inputs (from Goal 3)
    - MFC: analog setpoint out, analog readback in
    - pressure gauge: one analog input
    - turbo pump: start/stop digital output, digital inputs for At Speed
      and Accelerating
    - RF generator: the Advanced Energy RFG 1250 as the first example,
      with its signal list taken from the public user manual
  - Note from the Goal 2 plan: I/O scaling is linear only; non-linear
    conversions (log-scale gauges, MFC curves) belong to the device.
  - The application hosts the cyclic task in-process, as `vc-bench` does,
    and talks to it only through `vc-api`.
- **Goal 5 — Systems and behavior trees.** Chamber and loadlock systems
  that sequence their devices (pump down, vent, transfer) with a behavior
  tree each, plus software interlocks between devices. Fills the Run tab.
- **Goal 6 — Whole-tool configuration, alarms, recipes.** A tool defined
  entirely in config: systems, devices, I/O mapping, trees. Alarm handling
  and history fill the Alarms tab; recipes fill the Recipe tab. Data
  logging starts here.
- **Goal 7 — Split into service and client.** VacuumCore becomes a
  headless daemon under systemd. The operator application and the bench
  panel become clients over the API they already use in-process.

## How to follow along

Each goal document has a step checklist. A step is done when its code is
merged and its check passes on the bench hardware.
