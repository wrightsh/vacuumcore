# Roadmap

Work is organised as numbered goals. Each goal is a small, runnable thing with
written acceptance criteria in `docs/goals/`. Goals are not tied to dates.
Later goals are sketches and will be rewritten when they become current.

## Works today

Nothing yet.

## In progress

- **Goal 1 — Digital I/O bench panel.** 1.3–1.5 merged; 1.1 (target bring-up)
  and 1.2 (FFI spike on the bench) in review; 1.6 (IgH backend) in review.
  A Rust application that drives one EL2008 and reads one EL1008 through the
  IgH master, with an egui panel: on/off per output, live input display, and
  per-output toggling at a set frequency.
  Plan: [docs/goals/goal-01-digital-io.md](docs/goals/goal-01-digital-io.md)

## Next (sketch, order negotiable)

- **Goal 2 — Analog I/O and a terminal catalogue.** Add analog in/out
  terminals (e.g. EL3xxx / EL4xxx), scaling to engineering units, and a
  data-driven description of terminals so new slices do not need new code.
  The bus layout comes from a config file instead of being built in.
  Draft plan: [docs/goals/goal-02-analog-io-and-catalogue.md](docs/goals/goal-02-analog-io-and-catalogue.md)
- **Goal 3 — Split into service and client.** VacuumCore becomes a headless
  daemon under systemd. The bench panel becomes a client over the same API
  the future operator application will use.
- **Goal 4 — Devices and device behavior trees.** Valve, MFC, gauge, and pump
  device types that own their I/O and run a behavior tree each. Faults and
  device state are visible over the API.
  Note from the Goal 2 plan: I/O scaling is linear only; non-linear
  conversions (log-scale gauges, MFC curves) belong to the device.
- **Goal 5 — Systems and system behavior trees.** Chamber and loadlock
  systems that sequence devices (pump down, vent, transfer), plus software
  interlocks between devices.
- **Goal 6 — Whole-tool configuration.** A tool defined entirely in config:
  systems, devices, I/O mapping, trees. Data logging, alarms, and recipes
  start here.

## How to follow along

Each goal document has a step checklist. A step is done when its code is
merged and its check passes on the bench hardware.
