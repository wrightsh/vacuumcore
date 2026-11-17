# Architecture

This describes where VacuumCore is heading and the structural rules that hold
from Goal 1 onward. Only the parts marked **(Goal 1)** exist in the first goal.

## Two programs

```
┌────────────────────────┐        API         ┌──────────────────────────────┐
│ Operator application   │ <────────────────> │ VacuumCore (this repository) │
│ (separate project)     │                    │ background service           │
└────────────────────────┘                    └──────────────┬───────────────┘
                                                             │ EtherCAT
                                                     Beckhoff terminals
```

VacuumCore must keep the tool in a defined state whether or not any client is
connected. A client crash never affects control.

## Inside VacuumCore

```
            non-real-time                     │        real-time
                                              │
  API server ── command queue ───────────────>│  cyclic task (fixed period)
  config loader                               │   1. receive process data
  logging / data recorder <── snapshots ──────│   2. read inputs into image
                                              │   3. tick system trees
                                              │   4. tick device trees
                                              │   5. write outputs to image
                                              │   6. send process data
```

- **Cyclic task (Goal 1).** One thread, `SCHED_FIFO`, fixed period on
  `CLOCK_MONOTONIC` with absolute sleeps. Owns the EtherCAT domain.
- **Process image (Goal 1).** A typed view of all inputs and outputs for one
  cycle. Behavior trees and the UI see the image, never the bus.
- **Command queue / snapshot (Goal 1).** The only crossing between the two
  sides. Commands are small `Copy` values in a bounded SPSC queue. Snapshots
  are the latest image plus cycle statistics, published wait-free.
- **I/O backend (Goal 1).** A trait with two implementations: `igh` (real
  bus) and `sim` (in-memory, optional output-to-input loopback). The rest of
  the program does not know which is in use.

## The tool tree

| Level | Owns | Runs | First appears |
|---|---|---|---|
| I/O point | one process-image signal, scaling, units | nothing | Goal 1 (digital), Goal 2 (analog) |
| Device | a set of I/O points | a behavior tree over its I/O | Goal 4 |
| System | a set of devices | a behavior tree over its devices | Goal 5 |
| Tool | a set of systems, global config | top-level modes | Goal 6 |

Rules that keep the tree honest:

- A node only commands its direct children. A system never writes I/O; it
  asks a device.
- A node reports state and faults upward. Parents decide what a child fault
  means.
- Every I/O point has exactly one owner. Ownership is checked when the
  configuration loads.

## Behavior trees

Trees are ticked from the cyclic task, so tree nodes obey the real-time rules:
no allocation, no blocking, bounded work per tick. Long actions (waiting for a
pressure, a valve travel time) are `Running` across ticks and measure time
from the cycle counter.

Whether every tree ticks every cycle or slower trees tick at a divided rate
is decided in Goal 4. Whether to use an existing crate or write a small
purpose-built engine is also decided there, against the real-time rules.

## Planned workspace

```
apps/
  vc-bench/        egui bench and diagnostic panel            (Goal 1)
  vacuumcored/     the headless service                       (Goal 3)
crates/
  vc-igh-sys/      raw FFI to libethercat (ecrt.h)            (Goal 1)
  vc-ethercat/     safe wrapper, terminal definitions, domain (Goal 1)
  vc-config/       terminal catalogue, bus file, resolved bus (Goal 2)
  vc-io/           process image, I/O backend trait, sim      (Goal 1)
  vc-rt/           cyclic task, RT thread setup, statistics  (Goal 1)
  vc-api/          command and snapshot types shared with UIs (Goal 1, grows in Goal 3)
  vc-bt/           behavior tree engine                       (Goal 4)
  vc-model/        device, system, tool                       (Goal 4+)
xtask/             cargo xtask ci
```

## Why a GUI exists in a background-service project

Goal 1 needs something to click. `vc-bench` is a bench and diagnostic tool,
not the operator application. In Goal 1 it hosts the cyclic task in-process
for simplicity, but it only uses the command queue and snapshot types from
`vc-api`. In Goal 3 that same boundary moves onto a socket, the cyclic task
moves into `vacuumcored`, and `vc-bench` becomes a client with no change to
its panels.
