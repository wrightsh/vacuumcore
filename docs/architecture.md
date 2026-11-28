# Architecture

This describes where VacuumCore is heading and the structural rules that hold
from Goal 1 onward. Only the parts marked **(Goal 1)** exist in the first goal.

## Two programs

```
┌────────────────────────┐        API         ┌──────────────────────────────┐
│ Operator application   │ <────────────────> │ VacuumCore                   │
│ (apps/vc-operator)     │                    │ background service           │
└────────────────────────┘                    └──────────────┬───────────────┘
                                                             │ EtherCAT
                                                     Beckhoff terminals
```

VacuumCore must keep the tool in a defined state whether or not any client is
connected. A client crash never affects control.

Both programs are in this repository and both are Rust; the operator
application uses egui (D28). Until the service split (Goal 11) the operator
application hosts the cyclic task in its own process, as `vc-bench` does,
and uses only the `vc-api` types to reach it, so the split moves that
boundary onto a socket without changing either side.

## Inside VacuumCore

```
            non-real-time                     │        real-time
                                              │
  API server ── gateway ── command queue ────>│  cyclic task (fixed period)
                    ^ <──── outcomes ─────────│
  config loader     └─> command log           │   1. receive process data
  logging / data recorder <── snapshots ──────│   2. read inputs into image
                                              │   3. tick tool and system trees
                                              │   4. step device state machines
                                              │   5. write outputs to image
                                              │   6. send process data
```

- **Cyclic task (Goal 1).** One thread, `SCHED_FIFO`, fixed period on
  `CLOCK_MONOTONIC` with absolute sleeps. Owns the EtherCAT domain.
- **Process image (Goal 1).** A typed view of all inputs and outputs for one
  cycle. Devices and the UI see the image, never the bus.
- **Command queue / snapshot (Goal 1).** The only crossing between the two
  sides. Commands are small `Copy` values, each numbered as a `Request`, in
  a bounded SPSC queue; a second SPSC ring returns one `Outcome` per
  request (Goal 5). Snapshots are the latest image plus cycle statistics,
  published wait-free.
- **Command gateway (Goal 5).** Every client reaches the command queue
  through it. It knows who is asking and at what level, checks the
  command against the access policy and the device's state, logs it, and
  only then queues it. The cyclic task sends back one outcome per command.
  Users, levels, and command names never cross into the real-time side.
  All off is never refused. Access levels are an operational control, not
  a safety function.
- **I/O backend (Goal 1).** A trait with two implementations: `igh` (real
  bus) and `sim` (in-memory, optional output-to-input loopback). The rest of
  the program does not know which is in use.

## The tool tree

| Level | Owns | Runs | First appears |
|---|---|---|---|
| I/O point | one process-image signal, scaling, units | nothing | Goal 1 (digital), Goal 2 (analog) |
| Device | a set of I/O points | a state machine over its I/O | Goal 3 |
| System | a set of devices, a state, a mode (Manual or Behavior) | behavior trees over its devices | Goal 4 (grouping), Goal 7 (trees) |
| Tool | a set of systems, a state, global config | behavior trees over its systems | Goal 7 (trees), Goal 10 (config) |

Rules that keep the tree honest:

- A node only commands its direct children. A system never writes I/O; it
  asks a device.
- A node reports state and faults upward. Parents decide what a child fault
  means.
- Every I/O point has exactly one owner. Ownership is checked when the
  configuration loads.

## Device state machines

A device is a state machine: a fixed set of states, the commands it
accepts, and the faults it can raise (D27). A valve is Open, Closed,
Opening, Closing, or Fault, and accepts Open, Close, and Reset.

- A state machine is plain data and one `step` function. It is given the
  time, its input values, and at most one command; it returns its output
  values and its status. It never touches the bus, a clock, or the process
  image, so it is tested on its own.
- The cyclic task connects it to I/O: the device file names the bus
  signals, and each cycle the task copies those inputs in and the outputs
  back.
- Time is EtherCAT bus time, supplied by the I/O backend once per cycle
  (D29). Any state with a timeout reports how long the transition took.
- State machines are stepped from the cyclic task and obey the real-time
  rules.

## Software interlocks

An interlock lets a device refuse a command while conditions on other
devices, gauges, or digital inputs do not hold (Goal 6, D65 to D68). It is
written under the device in the device file, and decided by the cyclic
task just before the device takes the command; the gateway checks it first
so the screens can show why. An override is a latch in the cyclic task,
shown on screen and cleared at logout. All off and fault reactions are
never interlocked. Interlocks are equipment protection, not a safety
function.

## Behavior trees

Systems and the tool run behavior trees (Goal 7, D72). A behavior is a
named tree that belongs to one system or to the tool.

- A system's tree sequences that system's devices by sending them
  commands and reading their states; it never writes I/O. Its commands go
  through the software interlocks like a person's.
- The tool's tree runs system behaviors and reads system states. It never
  names a device.
- A system has a state of its own, set by its behaviors, and a mode:
  Manual, where people command its devices, or Behavior, where it runs
  behaviors and refuses device commands from people. All off always works
  and stops every behavior.

Trees are ticked from the cyclic task, so tree nodes obey the real-time rules:
no allocation, no blocking, bounded work per tick. Long actions (waiting for a
pressure, a pump-down) are `Running` across ticks and measure time in bus
time, like devices.

Every running tree is ticked every cycle by our own engine, `vc-bt`. An
edited tree is compiled outside the real-time thread and handed to the
task whole over a wait-free ring, to be swapped in while that behavior is
not running (D79).

## Planned workspace

```
apps/
  vc-bench/        egui bench and diagnostic panel            (Goal 1)
  vc-operator/     the operator application, egui             (Goal 4)
  vacuumcored/     the headless service                       (Goal 11)
crates/
  vc-igh-sys/      raw FFI to libethercat (ecrt.h)            (Goal 1)
  vc-ethercat/     safe wrapper, terminal definitions, domain (Goal 1)
  vc-host/         startup shared by the applications         (Goal 4)
  vc-panel/        the raw I/O and device panel               (Goal 4)
  vc-config/       terminal catalogue, bus file, resolved bus (Goal 2)
  vc-io/           process image, I/O backend trait, sim      (Goal 1)
  vc-rt/           cyclic task, RT thread setup, statistics  (Goal 1)
  vc-api/          command and snapshot types shared with UIs (Goal 1, grows each goal)
                   + the command registry                     (Goal 5)
  vc-gateway/      sessions, access levels, command log       (Goal 5)
  vc-device/       device state machines, no I/O              (Goal 3)
  vc-theme/        design tokens, theme files, egui styling   (Goal 4)
  vc-bt/           behavior tree engine                       (Goal 7)
  vc-system/       systems and the tool at run time           (Goal 7)
xtask/             cargo xtask ci
```

## Two GUIs

`vc-bench` is a bench and diagnostic tool: it shows raw I/O and, from Goal
3, a plain list of devices. `vc-operator` (Goal 4) is the operator
application: Run, Manual, Behaviors (Goal 7), Recipe, Alarms, Datalog, and
Maintenance tabs, with the Manual tab a graphic of the tool and the
Behaviors tab a graphic of each behavior tree. Recipe is filled by Goal 8
and Run by Goal 9 (D71). It is drawn entirely from a theme (D30): code names
semantic tokens, and a JSON theme says what each token is. Both host the cyclic task in-process until Goal 11 and
both use only the command queue and snapshot types from `vc-api`. In Goal 11
that boundary moves onto a socket, the cyclic task moves into
`vacuumcored`, and both become clients with no change to their panels.
