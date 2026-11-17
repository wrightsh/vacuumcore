# VacuumCore

Open-source control core for vacuum process equipment common to the
semiconductor industry: RIE, PECVD, sputter, and similar tools.

VacuumCore is the **background service**. It owns the fieldbus, runs the
real-time control loop, and executes the behavior trees that drive the tool.
The operator-facing application is a separate project that talks to VacuumCore
over an API.

> Status: planning. Nothing here runs yet. See [ROADMAP.md](ROADMAP.md).

## The model

A tool is a tree:

```
Tool                      e.g. an RIE
└── System                e.g. process chamber, loadlock
    └── Device            e.g. valve, MFC, pump, gauge
        └── I/O           digital / analog inputs and outputs
```

- **I/O** is Beckhoff EtherCAT terminals, reached through the
  [IgH EtherCAT Master](https://gitlab.com/etherlab.org/ethercat).
- **Devices** run behavior trees that control their I/O.
- **Systems** run behavior trees that control their devices.

## Platform

- Debian with a PREEMPT_RT kernel (target)
- Rust, Cargo workspace
- IgH EtherCAT Master 1.6
- `egui` for any UI that ships from this repository (bench and diagnostic panels)

Development on macOS or non-RT Linux is supported through a simulated I/O
backend; only the IgH backend needs the target platform.

## Documents

| File | What it covers |
|---|---|
| [ROADMAP.md](ROADMAP.md) | What works, what is in progress, what is next |
| [docs/architecture.md](docs/architecture.md) | Long-term structure and the rules that hold across goals |
| [docs/goals/goal-01-digital-io.md](docs/goals/goal-01-digital-io.md) | Goal 1: EL1008 / EL2008 bench panel |
| [docs/goals/goal-02-analog-io-and-catalogue.md](docs/goals/goal-02-analog-io-and-catalogue.md) | Goal 2 (draft): analog I/O and the terminal catalogue |
| [docs/target-setup.md](docs/target-setup.md) | Debian, PREEMPT_RT, and IgH master setup |
| [docs/decisions.md](docs/decisions.md) | Decisions made so far and questions still open |
| [AGENTS.md](AGENTS.md) | Rules for contributors and coding agents |

## Licence

MIT. See [LICENSE](LICENSE).
