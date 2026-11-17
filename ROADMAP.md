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
  Steps 2.2–2.4 merged; 2.5 (IgH backend from the catalogue) in review.
  Plan: [docs/goals/goal-02-analog-io-and-catalogue.md](docs/goals/goal-02-analog-io-and-catalogue.md)

## Next (sketch, order negotiable)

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
