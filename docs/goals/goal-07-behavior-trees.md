# Goal 7 — System and tool behavior trees

Status: current; steps 7.1 to 7.13 done, acceptance next. Written 2026-11-28 (D71, D72). The
design was gone through with the user the same day and is settled as D73
to D82; the table under "Settled in step 7.1" says which decision holds
each choice.

## Outcome

A system can run a sequence on its own devices, the tool can run sequences
across its systems, and both are drawn, edited, and watched on screen.

1. **Behaviors.** A behavior is a named behavior tree. Each system has its
   own list of behaviors, and the tool has one. A system's behaviors command
   that system's devices; the tool's behaviors run the systems' behaviors.
2. **Standard nodes.** Sequence, selector, parallel, repeat, invert,
   success, failure, wait, check, and wait until.
3. **The command node** (system trees). It sends one or more device
   commands and, for each, can wait for a state: set a flow on two MFCs
   and wait until both are controlling.
4. **System states.** Each system has a state of its own, from a list it
   declares (`vented`, `pumping_down`, `high_vacuum`), set by its
   behaviors, so the state says what the system is doing. The tool has one
   in the same way.
5. **Tool trees** run system behaviors with a **run** node and look at
   system states in their conditions. They never name a device.
6. **Manual or Behavior.** Each system has a mode. In Manual, people
   command its devices as today and it runs no behavior. In Behavior, it
   runs behaviors and refuses device commands from people. All off always
   works.
7. **Trees run in the cyclic task**, obey the real-time rules, and send
   their device commands through the Goal 6 interlocks like anyone else.
8. **A Behaviors tab**, next to Manual. Subtabs: Tool, then one per
   system. A panel on the right lists that owner's behaviors. A canvas
   draws the selected behavior as a tree, shows it running node by node,
   and is where it is edited.
9. Everything a behavior does is in the **command log**: its start and
   end, each device command it sent with the result, each state change.

## Not in this goal

Recipes and behavior parameters: every value in a tree is a constant here;
a flow or a time given by a recipe comes with the recipe editor (Goal 8).
The Run tab (Goal 9); behaviors are started from the Behaviors tab.
Reactive nodes: a condition watched while a later step runs. Retry and
timeout decorators (waiting leaves have their own timeout). Pause, resume,
and single-stepping. A behavior to run when another is stopped (D76). Sub-trees shared between behaviors. Starting a
behavior at startup or on a trigger. Interlock conditions on a system's
state, and interlock trips (`on_lost`, D65). Alarm history and
acknowledgement for a failed behavior (Goal 10); it is shown on the
Behaviors tab and logged. Version history of behavior files. Free placing
of nodes on the canvas.

A behavior is sequencing for equipment protection and process
correctness. It is not a safety function and is never documented as one
(AGENTS.md, safety rules).

## Bench hardware

No new terminals. The bench runs as the small tool of Goal 4 step 4.11
(`configs/bench-tool-devices.toml`: valve, gauge, MFC, turbo pump), given
one declared system, `bench`, and a behaviors directory
`configs/bench-behaviors/`. The other sides of the devices are played from
relays and loopbacks as in Goals 4 and 6. A second valve, `v2` on
`do.ch5`, has no switches and takes its travel time, so a behavior can
cycle it with nobody playing switches (D86).

## Design for this goal

### Where things live

```
crates/vc-bt            new: the engine. Node kinds, tick, halt, node status.
                        No I/O, no allocation after a tree is built
crates/vc-system        new: an owner (a system or the tool) at run time:
                        mode, state, its loaded behaviors, the running one,
                        the leaves' work against a `Devices` trait
crates/vc-api           + behavior: the compiled leaves and conditions (7.3);
                          Command::System and Command::Behavior, OwnerStatus
                          in the snapshot, BehaviorEvent, new RejectReasons,
                          registry ids, Target::System and Target::Behavior
crates/vc-config        + behavior files: parse, check, compile
crates/vc-rt            + owners in the task, ticked before the devices; the
                          load ring and the event ring
crates/vc-gateway       + the mode check, the behavior library (load, save,
                          hand to the task), events into the command log,
                          access.toml scopes
crates/vc-io            + the simulator's vessel model (a chamber with a
                          foreline from step 7.13)
crates/vc-panel         + a row per system: mode, state, behavior (vc-bench)
apps/vc-operator        + the Behaviors tab; the mode on the Manual tab
crates/vc-theme, themes + tokens for the tree canvas
configs/demo-tool       + behaviors/, chamber.v_vent, the vessel (7.13:
                          the chamber, v_fore, g_fore)
```

`vc-bt` depends only on `vc-device` (for bus time). It knows the
standard nodes; `command`, `run`, and `set_state` are leaves of the
caller's own type, and conditions are the caller's too, reached through
one trait (`Leaves`: `holds`, `tick`, `halt`). `vc-system` depends on
`vc-bt` and `vc-api`, and is tested with no bus, as `vc-device` is.

### Words

| Word | Meaning |
|---|---|
| Owner | The tool, or one declared system. Named `tool` or the system's name; a system can no longer be named `tool` |
| Behavior | A named tree belonging to one owner: `chamber.pump_down`, `tool.prepare` |
| Mode | Of a system: Manual or Behavior |
| State | Of an owner: one of its declared states, or `unknown` |
| Run status | Of an owner: idle, running a behavior, or how the last one ended (succeeded, failed, stopped) |

A system declared with `[[system]]` can have behaviors. The implicit group
of a device file with no systems (D38) cannot; it stays manual.

### Nodes

Every node returns Success, Failure, or Running on a tick.

| Kind | In | Children | Does |
|---|---|---|---|
| `sequence` | both | 1 or more | Runs its children in order. Fails at the first that fails; succeeds when the last succeeds |
| `selector` | both | 1 or more | Runs its children in order. Succeeds at the first that succeeds; fails when the last fails |
| `parallel` | both | 2 or more | Ticks every unfinished child each tick. Succeeds when all have succeeded; fails when one fails, and halts the rest |
| `repeat` | both | 1 | Runs its child `times` times, or without end with `forever`. Fails when the child fails |
| `invert` | both | 1 | Success becomes Failure and the reverse |
| `success`, `failure` | both | none | Returns that at once |
| `wait` | both | none | Running for `ms`, then Success |
| `check` | both | none | Success if every condition holds now, otherwise Failure |
| `wait_until` | both | none | Running until every condition holds, then Success. Failure after `timeout_ms`, if given |
| `set_state` | both | none | Sets the owner's state; Success |
| `command` | system | none | Sends device commands and can wait for their states (below) |
| `run` | tool | none | Runs one behavior of one system (below) |

- **Sequence and selector remember.** While a child is Running, the next
  tick goes straight back to it; children already finished are not run
  again. A condition is therefore checked when its node is reached, not
  watched afterwards.
- **Halt.** Stopping a behavior, or a parallel node failing, halts the
  nodes still running. A halted node sends nothing: a halted `command`
  node stops waiting and leaves its devices as they are; a halted `run`
  node stops the system behavior it started.
- **Time** is bus time (D29), so `wait` and timeouts have a resolution of
  one cycle.
- **One tick does bounded work.** Children that finish at once follow
  each other in the same tick, but a `repeat` starts at most one round
  per tick, so a `repeat` of something that finishes at once cannot spin
  inside a cycle.
- **On the canvas** a halted node goes back to idle; a finished node
  keeps success or failure. The engine remembers the node the last
  failure came from, which is where a failed behavior failed.
- Every node may carry a `title` for the canvas and the log.

Limits, checked when a file loads (fixed tables in the cyclic task): 128
nodes in a behavior, depth 16, 32 behaviors and 16 states per owner, 8
commands in a `command` node, 8 conditions in a `check` or `wait_until`.

### Conditions

A condition holds only when it is positively true, as in Goal 6 (D65).

| Form | In | Holds when |
|---|---|---|
| `{ "device": "<name>", "state": "<state>" }` | system | The device is in that settled state (the Goal 6 table, D66) |
| `{ "device": "<gauge>", "below": p }`, `"above"`, or both | system | The gauge has a valid reading on that side of `p` |
| `{ "device": "<temperature controller>", "temperature_below": t }`, `"temperature_above"`, or both (Goal 17) | system | The controller has a valid temperature on that side of `t` |
| `{ "signal": "<digital input>", "on": true }` | system | The input is valid and at that level |
| `{ "system": "<name>", "state": "<state>" }` | tool | The system is in that declared state. `unknown` cannot be named |

A system tree may read a device of another system by its full name, as an
interlock may. It commands only its own. The rules are the ones `vc-api`
already has (`ConditionState::holds`, `interlock::pressure_holds`).

### The command node

```json
{ "kind": "command", "title": "Set flows",
  "commands": [
    { "device": "mfc_ar", "command": "mfc.set_flow", "value": 100.0, "until": "controlling" },
    { "device": "mfc_o2", "command": "mfc.set_flow", "value": 20.0,  "until": "controlling" }
  ],
  "timeout_ms": 10000 }
```

- `command` is a registry id of the device's kind; `value` is in the
  device's unit, for a command that takes one. `until` is optional and
  names a settled state of that kind (`open`, `at_speed`, `controlling`).
- **First tick:** every command is handed to its device, as its pending
  command for this cycle. The device loop then checks the device's
  interlocks and the device's own state machine, exactly as for a command
  from a person.
- **Next tick:** if any command was refused, the node fails, with the
  device and the reason (`interlocked: H2 valve must be closed`,
  `refused by device`). The others have been taken and are not undone.
- **After that** the node is Running until every `until` holds, then
  Success. With no `until` at all it succeeds on this tick.
- It fails if one of its devices goes to Fault, or after `timeout_ms`. The
  timeout is optional: a valve or an MFC has timeouts of its own and
  faults when they pass.
- A node cannot name one device twice, since a device takes one command a
  cycle. Two parallel branches that command one device in the same cycle:
  the second fails with `already pending`.
- Every command of the system's own devices can be sent, Reset included.
  An interlock override cannot: it stays a person's decision.

### The run node and tool trees

```json
{ "kind": "run", "system": "chamber", "behavior": "pump_down" }
```

- Starts that behavior on that system and is Running while it runs. Its
  result is the behavior's result.
- Fails at once if the system is in Manual, or is running a behavior
  already.
- A person may stop a system behavior the tool started; the run node then
  fails. So does switching the system to Manual.
- The node follows only the behavior it started. If a person stops that
  one and starts another on the system, the node fails and the person's
  behavior is left alone.
- A halted run node (the tool's behavior was stopped, or a `parallel`
  node failed) stops the behavior it started, with the cause `parent`.
  The system stays in Behavior mode.
- Two run nodes cannot run one system at once: the second fails, as on
  any system that is already running a behavior.
- The tool is ticked before the systems. A behavior a run node starts has
  its first tick in the same cycle; the tool sees its result, and any
  state it set, on the tool's next tick.
- The tool has no mode. Starting a tool behavior is refused only while
  another runs; a run node on a system in Manual then fails.
- The failure names the system, not the cause: the system's own status
  says why its behavior failed or who stopped it.
- A tool tree has no `command` node and no device or signal conditions
  (D72). What the tool needs to know about a system, the system says
  through its state.

### States

- An owner declares its states by name in its behavior file. `unknown` is
  built in and is the state at startup. A file cannot name it, in a
  condition or in a `set_state` node.
- Only a `set_state` node sets a state. So a state is a claim made by a
  behavior that ran to that point: `pump_down` ends with
  `set_state high_vacuum`.
- The state goes back to `unknown` when the claim can no longer be
  trusted: the system is switched to Manual; its behavior fails or is
  stopped; one of its devices goes to Fault, whether a behavior is
  running or not; All off; a lost bus (D74).
- Starting a behavior does not change the state. So a behavior begins
  with a `set_state` to an in-between state of its own and ends with the
  state it reached: `pump_down` sets `pumping_down` first and
  `high_vacuum` last. The state then always says what the system is
  doing, and the tool never reads `high_vacuum` from a chamber that is
  venting. This is how behaviors are written, not something the program
  enforces; the demo tool's behaviors all do it.
- The tool's state goes to `unknown` when its behavior fails or is
  stopped, on All off, and on a lost bus.

### Manual and Behavior

| | Manual | Behavior |
|---|---|---|
| Device commands from people (tray, panel, Alarms Reset) | As today | Refused: "Chamber is in Behavior mode" |
| Interlock override and release | As today | Refused |
| Starting a behavior | Refused: "Chamber is in Manual" | Allowed, one at a time |
| All off | Always | Always |

- Every system starts in **Manual**. The mode is never saved.
- **To Behavior:** refused while one of the system's devices has an
  interlock override on ("release the override on gasbox.v_o2 first"), so
  a sequence never runs through a forgotten override.
- **To Manual:** always allowed. If a behavior is running, it is stopped
  first, and the log says the stop was caused by the switch.
- Switching moves no device. A device that is opening goes on opening.
- **All off** stops every behavior, puts every system in Manual, and sets
  every state to `unknown`, then does what it does today. A lost bus does
  the same. Nothing restarts when the bus returns.
- The cyclic task decides, as for interlocks: the gateway makes the same
  check first so the buttons can say why.

### Running, stopping, and failing

- An owner runs **one behavior at a time**. Start while one is running is
  refused (`busy`).
- **Stop** ends the behavior where it is. Devices stay as they are;
  nothing is switched off. All off is the button for that. A tree cannot
  catch a Stop as it can a failure, so stopping `argon_oxygen` halfway
  leaves gas flowing with the state `unknown`, and the person who stopped
  it decides what comes next (D76).
- A behavior **fails** when its root fails. Devices stay as they are. A
  tree that wants a recovery puts it in a selector: selector(pump down,
  vent).
- **A device fault fails the behavior.** While a system behavior runs, a
  device of that system that goes to Fault fails the behavior, whichever
  node is running. A behavior marked `"on_device_fault": "ignore"` is
  exempt (a recovery behavior that must run with a faulted pump); its
  `command` nodes still fail on a fault of their own devices. A device
  already in Fault when a behavior starts does not fail it. In every case
  a device going to Fault sets the system's state to `unknown`.
- **Clearing a fault in Behavior mode.** A person cannot Reset there. They
  switch to Manual and reset, or run a behavior that sends Reset.
- After a behavior ends, each node keeps its last status on the canvas
  until the owner's next start, so a failure can be read where it
  happened.

### Behavior files

One JSON file per owner, in a behaviors directory: `tool.json`,
`chamber.json`, `gasbox.json`.

```json
{
  "states": ["closed", "starting", "flowing", "stopping"],
  "behaviors": [
    {
      "name": "argon_oxygen",
      "title": "Argon and oxygen on",
      "root": {
        "kind": "sequence",
        "children": [
          { "kind": "set_state", "state": "starting" },
          { "kind": "command", "title": "Open gas valves",
            "commands": [
              { "device": "v_ar", "command": "valve.open", "until": "open" },
              { "device": "v_o2", "command": "valve.open", "until": "open" }
            ] },
          { "kind": "command", "title": "Set flows",
            "commands": [
              { "device": "mfc_ar", "command": "mfc.set_flow", "value": 100.0, "until": "controlling" },
              { "device": "mfc_o2", "command": "mfc.set_flow", "value": 20.0, "until": "controlling" }
            ],
            "timeout_ms": 10000 },
          { "kind": "set_state", "state": "flowing" }
        ]
      }
    }
  ]
}
```

- **One file per owner** holds that owner's states and all of its
  behaviors, so the two are always saved together; saving one behavior
  rewrites its owner's file and no other (D78).
- **JSON, not TOML**, because the editor writes these files and trees
  nest; the reasoning of D30. Unlike a theme, an unknown key is an error:
  a behavior affects control.
- **Where.** `--behaviors <dir>`; otherwise `/var/lib/vacuumcore/behaviors/`
  on the real bus, and `behaviors/` in the per-user configuration
  directory on the simulator. The directory is written by the station
  account, like the password file, with the same limit on what that
  protects (D60). The demo tool's files are compiled into the binary and
  used until a file for that owner exists in the directory.
- **A file for no owner.** In the directory, a `<name>.json` whose name
  is neither `tool` nor a declared system is left out with a note at
  startup, not refused: the per-user directory is shared by every tool
  run on the simulator.
- **Node keys.** Every node has `kind` and may have `title`. `sequence`,
  `selector`, `parallel`, `repeat`, and `invert` take `children` (exactly
  one for `repeat` and `invert`); `repeat` takes `times` or
  `"forever": true`; `wait` takes `ms`; `check` takes `conditions`;
  `wait_until` takes `conditions` and may take `timeout_ms`; `set_state`
  takes `state`; `command` takes `commands` and may take `timeout_ms`;
  `run` takes `system` and `behavior`. Times are whole milliseconds.
- **A file is written whole**, through a temporary file.
- **Names** (`name`, states) are lower-case letters, digits, and `_`, and
  unique within the owner. Titles are free text.
- **A file is refused**, with a message naming the owner, the behavior,
  the node by its path (`root.children[1]`), and the key, for: an unknown
  kind, key, device, signal, command, state, system, or behavior; a kind
  not allowed in that owner; `unknown` named as a state; a command or a state of another device kind;
  a device of another system in a `command` node; a device named twice in
  one node; a value on a command that takes none, a missing one, or one
  that is not a finite number; wrong child counts; `repeat` with neither
  or both of `times` and `forever`; a duration of zero or below one cycle;
  a limit above passed; a duplicate name; a tool `run` naming a behavior
  that does not exist.
- **At startup** a bad file stops startup, like the device file. **In the
  editor** the same checks run on the draft and the Save button stays
  disabled with the first message.
- Files are checked together: saving a system file is refused if it
  removes a behavior or a state a tool behavior names. The systems are
  checked before the tool, so a problem in a system's own file is
  reported first.

### In the cyclic task

Cycle order (D33, with two new steps):

```
receive · bus time · apply requests · read inputs
  · tick the tool's behavior · tick each system's behavior, in file order
  · step devices (interlock check, then the state machine) · write · send
  · fill the snapshot
```

- **Every running tree is ticked every cycle.** At most one per owner
  runs, a tick visits only the path to the running nodes, and the limits
  above bound it. The timing run checks the cost.
- A tree reads the device states left by the previous cycle's device
  step, and this cycle's inputs. A command it issues is taken by the
  device in the same cycle.
- A command from a tree is the device's pending command with its origin
  marked. The interlock check and the state machine treat it as any other.
  The device loop leaves the result where the `command` node reads it on
  its next tick.
- **A compiled tree** is a flat array of `Copy` nodes with child indices,
  built outside the real-time thread. The tick allocates nothing; the
  `no_alloc` test covers a tick of every node kind.
- **Loading a tree while the task runs.** A saved behavior reaches the
  task whole, as a boxed compiled tree on its own wait-free ring. The
  task swaps it into the behavior's slot only while that behavior is not
  running, and sends the old box back on a second ring to be freed
  outside the real-time thread. Nothing is allocated or freed in the
  cycle. A change to an owner's list of states needs the owner idle and
  sets its state to `unknown`.
  As built (step 7.6): each owner has 32 slots, and a behavior's slot is
  its place in its owner's file. One save is one load, which can change
  several slots: a delete moves the behaviors after it, and a change to a
  system's states or behaviors can change the tool's compiled trees. The
  task applies a load whole between two cycles, or refuses it whole if
  any slot it changes is running. The gateway checks the same against
  the snapshot first and refuses the save (`the behavior is running`);
  if a behavior starts in between, the task refuses the load and the
  gateway sends it again until it is taken, since the file is already
  written. Each load has a version; `OwnerStatus::version` is the one
  that filled the slot of the behavior last run, so a client can tell
  when the node statuses are of a tree it no longer draws
  (`Gateway::statuses_current`).
- **Events out.** A third ring carries `BehaviorEvent`s (`Copy`): started,
  succeeded, failed with the node and a reason, stopped with a cause, a
  device command sent by a node with its result, a state set, a mode
  changed. A command refused by an interlock carries the interlock's
  index on its device, so the log and the node can name it ("H2 valve
  must be closed"); the task today reports only `Interlocked`, and the
  text is found outside the cycle (D73). A full ring drops and counts (`Snapshot::events_lost`); the
  task never waits.
- **Snapshot.** One `OwnerStatus` per owner, the tool first: mode, state,
  run status with the behavior and its start in bus time, the version of
  the loaded tree, and one status per node of the behavior last run
  (idle, running, success, failure). Sized when the link is made. A
  stopped behavior carries its cause, and a failed one its node and
  reason: a node that returned Failure, a timeout, a command a device did
  not take (with the device, the reject reason, and the interlock's
  index), a device fault, a run node that could not start its behavior
  (with the system and the reject reason), or a run node whose behavior
  failed or was stopped (with the system). A fault that fails the whole behavior is
  recorded at the root.
- **Without process data** (a glitch shorter than a lost bus) trees are
  not ticked, as devices are not stepped. To Manual and Stop are still
  accepted; to Behavior and Start are refused.

### Commands, registry, and access

| Id | Target | Default level |
|---|---|---|
| `system.set_manual`, `system.set_behavior` | a system | Service |
| `behavior.start`, `behavior.stop` | a behavior; for stop, its owner | Service |
| `behavior.save`, `behavior.delete` | a behavior | Admin |

- `Command::System { system, mode }` and `Command::Behavior { owner,
  behavior, action }` go through the queue. Save and delete do not reach
  the queue as commands: the gateway checks the level, logs them, writes
  the file, and hands the tree to the task.
- New reject reasons: `SystemInBehavior` (a person's device command),
  `SystemInManual` (a start), `Busy`, `OverrideOn` (to Behavior with an
  override on), `BehaviorRunning` (a save or delete of the running one).
- **Gateway check order:** resolve, level, **mode**, state, interlock.
  `check` and `submit` still agree on every command.
- **Saving is Admin's**, because a behavior is part of the tool's
  definition (D77).
- **A tree's device commands are not checked against a level.** The
  person who started the behavior needed `behavior.start`; the sequence
  is the admin's who saved it. They are checked against interlocks and
  device states, in the cyclic task.
- **`access.toml`:** the new ids by exact id, `system.*`, `behavior.*`, in
  `[commands]`, in `[system.<name>]`, and in a new scope for one behavior,
  `[behavior."chamber.vent"]`, the most specific. So a site can let
  operators start one behavior with a `lower` reason. Operator's own
  defaults arrive with the Run tab (Goal 9).
- `behavior.stop` stops whatever its owner is running, so its level is
  the owner's: set it in `[system.<name>]` or `[commands]`. A behavior's
  own table takes start, save, and delete.
- A behavior made later, by a save, takes its owner's levels until the
  file names it. The file is checked at startup against the behaviors
  that exist then, so one that names a behavior since deleted stops
  startup, like any other unknown name.
- A verb key reaches the new ids too: `"*.start"` is `turbo.start` and
  `behavior.start`.
- When the station drops below the level that started a behavior, the
  behavior keeps running. A sequence half done is not better stopped
  because someone logged out; Stop and All off are there.

### Command log

```json
{"kind":"command","command":"system.set_behavior","target":"chamber","result":"applied","user":"service", …}
{"kind":"command","command":"behavior.start","target":"chamber.pump_down","result":"applied","user":"service", …}
{"kind":"behavior","event":"command","behavior":"chamber.pump_down","node":"Open roughing valve",
 "command":"valve.open","target":"chamber.v_rough","result":"applied","user":"service","cycle":184930}
{"kind":"behavior","event":"state","target":"chamber","detail":"high_vacuum", …}
{"kind":"behavior","event":"failed","behavior":"chamber.pump_down","node":"Wait for 0.1 Torr",
 "detail":"timed out: chamber.g_chamber below 0.1 Torr", …}
{"kind":"behavior","event":"stopped","behavior":"chamber.pump_down","cause":"manual", …}
{"kind":"command","command":"behavior.save","target":"gasbox.argon_oxygen","result":"applied","user":"admin", …}
```

- `user` on a behavior entry is the session that started it; for a
  behavior the tool started, the one that started the tool's.
- Stop causes: `stop`, `manual`, `all off`, `bus lost`, `parent` (the
  tool's behavior was stopped or its run node halted).
- The Datalog Commands subtab shows behavior entries with the rest, with
  `behavior` as their source. A filter on it is left for step 7.8, where
  it can be looked at on screen with the tab.
- As built (step 7.6): a `mode` entry is written whenever a system's mode
  changes, All off and a lost bus included; a `state` entry whenever a
  state changes, to `unknown` included. A failure's detail says what
  failed in words (`timed out`, the device and the interlock's reason, a
  device fault, the system a `run` node could not start); it does not
  repeat the conditions of a `wait_until`, which the node's title names.
  A save or a delete that is refused for a problem in the file is logged
  as `refused: the behavior has a problem`; the full message goes to the
  person saving.

### Screens

```
┌──────────────────────────────────────────────────────────────────────────┐
│ Run │ Manual │ Behaviors │ Recipe │ Alarms │ Datalog │ Maintenance   …    │
├──────────────────────────────────────────────────────┬───────────────────┤
│ Tool │ Chamber ▶ │ Gas box                            │ Chamber           │
│ pump_down · Running 12.4 s            [Stop] [Edit]   │ (Manual)(Behavior)│
│                                                       │ State: unknown    │
│                  ┌────────────┐                       │                   │
│                  │ Sequence ● │                       │ Behaviors         │
│                  └─────┬──────┘                       │ ▶ pump_down       │
│      ┌────────────┬────┴───────┬─────────────┐        │   vent            │
│ ┌────┴─────┐ ┌────┴─────┐ ┌────┴──────┐ ┌────┴─────┐  │ [New] [Duplicate] │
│ │ Close    │ │ Open     │ │ Wait for  │ │ Start    │  │ [Rename] [Delete] │
│ │ vent   ✓ │ │ rough  ✓ │ │ 0.1 Torr ●│ │ turbo    │  │                   │
│ └──────────┘ └──────────┘ └───────────┘ └──────────┘  │ Node              │
│                                                       │ Wait until        │
│                                                       │ g_chamber < 0.1   │
│                                                       │ 8.1 / 60.0 s      │
└──────────────────────────────────────────────────────┴───────────────────┘
```

**The tab** sits between Manual and Recipe. Like every tab it is open to
everyone (D61); its actions lock.

**Subtabs.** Tool, then one per declared system in the device file's
order. A subtab's label carries a mark while its owner runs a behavior
and another after one failed, by shape as well as colour.

**The right panel**, top to bottom:
- For a system: the Manual / Behavior switch, enabled by `gateway.check`
  with the reason on hover. The owner's state.
- The list of the owner's behaviors, each with its run status. Clicking
  one shows it on the canvas. New, Duplicate, Rename, and Delete below.
- The selected node: when viewing, what it is doing (elapsed against its
  timeout, each condition met or not met, each command and whether its
  device has reached its state, the reason it failed); when editing, its
  fields.

**The canvas.**
- The tree is laid out by the program, root at the top, children left to
  right in their order. Nothing about positions is saved. The canvas pans
  and zooms, and has "Fit".
- A node is a box with its kind's symbol, its title (or a made one:
  "Open v_rough"), and its status: idle, running, success, failure, each
  with its own mark and colour. A `command` node lists its commands; a
  `run` node names the system and behavior.
- Above it: the behavior's name, its run status and elapsed time, and
  **Start**, **Stop**, **Edit**. Start and Stop are enabled by
  `gateway.check`.
- Every node has an accessible label, `<title> <kind> <status>`, and every
  row of the list `<name> <run status>`, for the tests.

**Viewing a running behavior.** Statuses come from the snapshot each
frame. The canvas shows a behavior's statuses only when the snapshot's
tree version is the one drawn.

**Editing.**
- Edit, at the level of `behavior.save`, opens a draft of the behavior;
  the canvas shows the draft with no statuses. The behavior on the tool is
  unchanged until Save.
- Add a node from a palette of the kinds allowed for this owner, as a
  child of the selected node or around it (wrap in a sequence, a repeat).
  Delete a node with its children. Move a node among its siblings, or drag
  it onto another parent. Cut, copy, and paste a sub-tree within the
  owner.
- Fields are edited in the right panel. Devices, commands, states,
  systems, and behaviors are picked from lists of what exists, so most
  mistakes cannot be typed. `until` offers the settled states of the
  device's kind.
- A node with a problem is marked on the canvas with its message; Save is
  disabled while there is one.
- Undo and redo within the draft. Discard asks first if the draft changed.
- **Save** is refused while that behavior is running. It checks, writes
  the file, and hands the tree to the task; the canvas goes back to
  viewing.
- The owner's states are edited in the same panel: add, rename, delete;
  each refused while a behavior names the state.

**As built (step 7.8, D84).** The list's New, Duplicate, Rename, and
Delete, and the header's Edit, arrive with editing in step 7.9. Status
marks are drawn shapes. The canvas pans by dragging and zooms with the
pointer's zoom gesture (Ctrl and the wheel), and fits when a behavior is
first shown. The selected node's panel shows elapsed time against its
timeout, each condition met or not met, each command `reached`, `not
yet`, or `sent` (no `until`), a `run` node's system status, and why it
failed or was stopped. The Datalog tab's filters gain "Behaviors"; with a
system picked, its behavior rows are kept with its devices' rows.

**As built (step 7.9, D85).** Edit opens a draft; the header then has
Save, Discard, Undo, Redo, and Fit. The right panel has the owner's
states (pick one, then Add, Rename, or Delete with a name), the
behavior's name (before its first save), title, and for a system
"Run on through device faults", then the selected node's fields and the
palette: "Add <kind>" as its last child, "Wrap in <kind>", Move left and
right, Delete node, Cut, Copy, and Paste. A node is dragged onto another
to become its last child. New starts a sequence that succeeds; Duplicate
copies the selected behavior as `<name>_copy`; Rename and Delete ask
first. The gateway gains `Edit::Rename` and `Library::check`, and a
behavior file's problem now carries its owner and node for the editor.

**Manual tab.** Each system subtab shows the system's mode and the same
switch. In Behavior mode the tray's buttons are disabled with "Chamber is
in Behavior mode", and the canvas shows the devices moving as the behavior
runs them. The header's interlock indicator is unchanged.

**`vc-bench --devices`** gets a row per system: mode, state, the running
behavior, with the switch, a behavior picker, Start, and Stop. No canvas.

**Tokens**, by the AGENTS.md procedure, in one commit with both built-in
themes: `color.behavior.idle`, `.running`, `.succeeded`, `.failed` (each
checked for contrast on the panel colours), `color.behavior.link`,
`size.behavior_node` (a node's width), `size.behavior_gap`, and
`size.behavior_panel_width`.

### Simulator and the demo tool

- **`[[sim.vessel]]`** in the bus file: a pressure on a gauge's input that
  falls towards a base while a pump valve's output is on and rises towards
  atmosphere while a vent valve's output is on, at rates given in decades
  per second. Without it the demo gauge is a fixed value (D40) and a pump
  down cannot be shown. `--sim-force` still holds the input.
- The vessel is the simple model. Optional step 7.13 replaces it with a
  physical one (D80); as built there, `[[sim.chamber]]` (D89).
- As built (step 7.7): keys `gauge`, `pump`, `vent`, `volts_per_decade`,
  `offset_v` (the gauge's log output, as the device file reads it),
  `base`, `atmosphere`, `pump_decades_per_s`, `vent_decades_per_s`, and
  optionally `start`, which is atmosphere when left out. Venting wins
  over pumping, and with neither valve on the pressure holds. The demo
  chamber starts at atmosphere (D83), pumps a decade a second to 1 mTorr,
  and vents two decades a second.
- **`chamber.v_vent`**, a valve with travel times on a free output of the
  second EL2008, with a place in the layout.
- **Behaviors:**

| Owner | States | Behaviors |
|---|---|---|
| `chamber` | `vented`, `pumping_down`, `high_vacuum`, `venting` | `pump_down`: set `pumping_down`; close vent; open rough; wait until below 0.1 Torr (60 s); start the turbo until at speed; set `high_vacuum`. `vent`: set `venting`; RF off and stop the turbo until stopped; close rough; open vent; wait until above 700 Torr (120 s); set `vented` |
| `gasbox` | `closed`, `starting`, `flowing`, `stopping` | `argon_oxygen`: the file above. `gas_off`: set `stopping`; both flows to zero until idle; close the valves; set `closed` |
| `tool` | `idle`, `preparing`, `ready`, `shutting_down` | `prepare`: set `preparing`; run `chamber.pump_down`; run `gasbox.argon_oxygen`; set `ready`. `shut_down`: set `shutting_down`; run `gasbox.gas_off`; run `chamber.vent`; set `idle` |

  The O₂/H₂ interlock stays as it is, so opening `v_h2` by hand before
  `argon_oxygen` shows a behavior failing on an interlock.

### Tests

- Engine (`vc-bt`, no bus): each node kind's results; sequence and
  selector do not run a finished child again; parallel halts its other
  children; repeat counts; halt reaches every running node; the limits.
- Files: the demo tool's files load; one test per bad file in the list
  above, each naming the owner, behavior, node path, and key; unknown
  keys refused; the cross-file checks.
- Cyclic task: the `command` node's three phases; a refused command fails
  the node with its reason, an interlocked one included; the timeout; a
  device fault fails the behavior, and `ignore` does not; a device fault
  sets the state to `unknown` with a behavior running, with `ignore`, and
  with the system idle; each row of the
  Manual and Behavior table; to Behavior refused with an override on; to
  Manual stops the behavior; All off and a lost bus stop everything and
  nothing restarts; states set and returned to `unknown` in each case
  listed; the tool's run node in each case listed; one behavior at a time;
  a tree swapped while idle and refused while running; a full event ring
  is counted; `no_alloc` with every node kind running and a swap.
- Gateway: the mode denial with its text; `check` and `submit` agree;
  levels for the new ids and the `[behavior.…]` scope; save and delete
  with their checks; the log entries above.
- Application (`egui_kittest`, both themes): the tab and its subtabs; the
  list; the switch and what it disables on Manual; a behavior started and
  seen running node by node to success; a failure shown on its node with
  the reason; as Viewer everything is visible and every action says what
  it needs; an edit from New to Save that then runs; a draft with a
  problem cannot be saved; undo.

## Steps

- [x] **7.1 Decisions and this document.** Go through the design with the
  user and write D73 onward. Look at the existing behavior tree crates
  against the real-time rules before settling on our own engine (D79). Update the placeholder text of the Run and Recipe tabs and the
  goal numbers in code comments (D71).
  *Check:* this document leaves nothing open.
- [x] **7.2 The engine.** `vc-bt`: the standard nodes, tick, halt, node
  status, a leaf trait for `command`, `run`, conditions, and `set_state`.
  *Check:* the engine tests; a `no_alloc` tick.
- [x] **7.3 Behavior files.** Parse, check, and compile in `vc-config`;
  the demo tool's three files, and `chamber.v_vent` with them, since
  `pump_down` and `vent` name it; `--behaviors`.
  *Check:* the file tests.
- [x] **7.4 Systems in the cyclic task.** `vc-system`; mode, state, and
  one running behavior per system; the `command` node through the device
  loop; the device-fault rule; All off and a lost bus; `OwnerStatus` in
  the snapshot; `Command::System` and `Command::Behavior`.
  *Check:* the cyclic-task tests for systems, `no_alloc` included.
  Left for step 7.6, where the gateway reads them: the event ring, the
  load ring with the tree's version in `OwnerStatus`, and the registry
  ids of the two commands (until then the gateway denies them as
  unknown; the tests send them to the task directly).
- [x] **7.5 The tool's trees.** The tool as an owner; the run node;
  conditions on system states; the tool's state.
  *Check:* the cyclic-task tests for the tool.
- [x] **7.6 Gateway, access, and log.** Registry ids, the mode check,
  `access.toml`, the event ring into the command log, the behavior
  library with save, delete, and the load ring.
  *Check:* the gateway and log tests.
- [x] **7.7 Simulator and demo tool.** `[[sim.vessel]]`, and the demo
  behaviors running end to end on the simulator. The vent valve's place
  on the chamber canvas (added in 7.3) is checked on screen here.
  *Check:* a test runs `tool.prepare` and `tool.shut_down` to their states.
- [x] **7.8 Behaviors tab: viewing.** The tab, subtabs, the right panel,
  the computed layout, live statuses, Start and Stop, the mode switch
  here and on Manual, the tokens.
  *Check:* the application tests for viewing; checked on screen.
- [x] **7.9 Behaviors tab: editing.** Drafts, the palette, the fields,
  problems on nodes, undo, Save, New, Duplicate, Rename, Delete, states.
  *Check:* the application tests for editing; checked on screen.
- [x] **7.10 `vc-bench` and the bench files.** The system rows in the
  panel; `configs/bench-behaviors/`; a bench test that runs a behavior on
  the real bus.
  *Check:* the panel test; the bench test compiles and passes on the
  simulator.
- [x] **7.11 Documents and the add-device skill.** `docs/architecture.md`
  and AGENTS.md as built. The add-device skill: a new kind's commands and
  settled states reach the `command` node from the tables it already
  fills, so the section says how to check that and adds the kind to a
  bench behavior.
  *Check:* walking the skill against one existing kind.
- [x] **7.12 On the target.** The acceptance criteria; timing. Results
  into `docs/target-setup.md`.
  *Check:* the acceptance criteria below. All passed but timing, where
  the run with a behavior was 11 µs over the run without, 152 against
  141 µs with 0 overruns, accepted by the user (D88).
- [x] **7.13 (optional) A physical chamber in the simulator.** In place
  of the vessel's fixed rates: a chamber volume, a backing pump and a
  turbo pump each with a pumping speed and a base pressure, a vent line,
  and one MFC, so a simulated pump down and a gas flow behave like the
  real thing (D80). The details are settled with the user when this step
  is reached. The goal can be accepted without it.
  Settled with the user on 2026-11-29 (D89):
  - **`[[sim.chamber]]` replaces `[[sim.vessel]]`.** Two volumes, the
    chamber and its foreline, each with a log gauge. The roughing pump
    (always running in the simulator) pumps the foreline; `v_rough`
    joins the foreline to the chamber; the turbo pumps from the chamber
    into the foreline while the gate and the foreline valve are open, by
    how far it has spun up, at most 2 Torr·l/s, and not at all with the
    foreline at 1 Torr or more. The vent, a leak, and each gas line (an MFC's readback, while
    its gas valve's output is on; every MFC listed) come into the
    chamber. Each cycle is one implicit step of the two pressures:
    bounded work, no allocation. A valve is known by its output, as
    before.
  - **Demo-fast numbers:** a 20 l chamber, a 2 l foreline, roughing
    8 l/s to 0.02 Torr, the turbo 250 l/s; about 30 s to 0.1 Torr, a base
    near 1e-5 Torr, 50 sccm of argon at a few mTorr, about 13 s to vent.
    As built: 29.5 s to 0.1 Torr, a base of 1.0e-5 Torr, 50 sccm of
    argon at 2.5 mTorr, 12.7 s to 700 Torr.
  - **The demo tool** gains `v_fore` (the foreline valve, between the
    turbo and the roughing pump, with travel times) and `g_fore` (the
    foreline gauge). Interlocks: the turbo starts only with the foreline
    below 1 Torr; `v_rough` opens only with `v_fore` closed, and `v_fore`
    only with `v_rough` closed.
  - **Behaviors:** `pump_down` closes the vent, the gate, and `v_fore`;
    opens `v_rough` and waits for 0.05 Torr; closes `v_rough`, opens
    `v_fore`, starts the turbo until at speed, and opens the gate.
    `vent` turns RF off, closes the gate, stops the turbo, closes
    `v_rough` and `v_fore`, and opens the vent. The wait is 0.05 Torr,
    not 0.1: the leak and the valves' travel take the chamber a little
    up while the turbo spins up behind the shut gate, and the gate opens
    only below 0.1 Torr.
  - **The Manual tab's chamber** is redrawn: the turbo below the
    chamber through the gate, `v_fore` below the turbo, the foreline and
    its gauge below that, and the roughing pump, a labelled shape, at the
    bottom; `v_rough` on a line from the foreline up to the chamber.
  *Check:* simulator tests of the model (roughing, the turbo, the
  foreline limit, gas, venting, a forced gauge); the demo tool's
  `tool.prepare` end to end on it; the Manual tab looked at by the user.
  Done 2026-11-29, looked at by the user, with a setting to hide device
  names on the canvas added at the user's request (D90).

## Acceptance criteria

Behaviors:

- On the demo tool, with both systems in Behavior, `tool.prepare` pumps
  the chamber down, turns the gases on, and ends with the tool `ready`,
  the chamber `high_vacuum`, and the gas box `flowing`. On the way the
  chamber reads `pumping_down` and the gas box `starting`. The canvas
  shows each node run in turn, on the Tool subtab and on each system's.
- `gasbox.argon_oxygen` sets both flows in one cycle and succeeds only
  when both MFCs are controlling. With one readback held away from its
  setpoint, the node fails and names that MFC.
- With `v_h2` opened by hand first, `argon_oxygen` fails at "Open gas
  valves" with "interlocked: H2 valve must be closed", on the node and in
  the log.
- With the gauge held above 0.1 Torr, `pump_down` fails at its wait after
  60 s, the chamber's state is `unknown`, and `tool.prepare` fails with it.
- A device forced into Fault while its system's behavior runs fails the
  behavior. With the chamber idle in Behavior mode at `high_vacuum`, a
  fault on the turbo sets the chamber's state to `unknown`.
- Stop leaves every device as it was. All off stops every behavior, turns
  every output off, and leaves every system in Manual.

Modes:

- In Behavior, Open in the tray is disabled with "Chamber is in Behavior
  mode", and a request sent anyway is `rejected` in the log. In Manual,
  Start is disabled with "Chamber is in Manual".
- With an override on `gasbox.v_o2`, the gas box cannot be switched to
  Behavior. Switching the chamber to Manual during `pump_down` stops it,
  and the log gives the cause.
- As Viewer and Operator, the switch, Start, and Stop say "Needs Service"
  and Edit says "Needs Admin". An `access.toml` entry under
  `[behavior."chamber.vent"]` with a `lower` reason lets Operator start
  that one behavior only.

Editing:

- As Admin, a new behavior built on the canvas from the palette (a
  sequence of a `command` node and a `wait`) saves, appears in the list
  and in its file, and runs.
- A draft with a `command` node that names no device cannot be saved, and
  the node shows why.
- Save is refused while that behavior is running. After a restart the
  saved behavior is still there.
- A behaviors file with an unknown key, or a `command` node in
  `tool.json`, stops startup with a message naming the owner, the
  behavior, the node, and the key.

Timing and faults:

- Two 30-minute timing runs on the same day, set up as Goal 6's (blanking
  off, `stress-ng` beside it): one with no behavior, and one with a
  behavior repeating on the bench (a valve cycling and an MFC stepping,
  forever) and the Behaviors tab visible. The run with the behavior has 0
  overruns and a maximum latency no worse than the run without (D82). The
  200 µs figure, not met in Goals 4 and 6 (D50, D69), is not this goal's
  to fix.
- Closing the application, `kill -9`, and a cable pull during a running
  behavior leave every output off. After the cable is back, no behavior
  is running and every system is in Manual.

## Settled in step 7.1

Gone through with the user on 2026-11-28. D71 and D72 are what the user
gave first; the rest was this document's proposal, accepted as written
except where marked in bold.

| # | Question | Settled | Decision |
|---|---|---|---|
| 1 | Nodes beyond sequence, selector, repeat, success, failure | Parallel, invert, wait, check, wait until, set state. No reactive nodes, retry, or timeout decorator | D73 |
| 2 | Do sequence and selector re-check earlier children each tick? | No; they go back to the running child | D73 |
| 3 | What a `command` node does about commands already taken when one is refused | Nothing; it fails and the tree decides | D73 |
| 4 | Can a tree send Reset? An interlock override? | Reset yes; override no | D73 |
| 5 | May a tool tree read devices? | No; system states only | D74 |
| 6 | Where states come from | Declared per owner, set only by `set_state`. Back to `unknown` on Manual, stop, failure, All off, lost bus, **and a device fault at any time**. **Behaviors begin with an in-between state** | D74 |
| 7 | Mode names and the start-up mode | Manual and Behavior; Manual at startup; never saved | D75 |
| 8 | Reset and override by a person in Behavior mode | Refused; switch to Manual first | D75 |
| 9 | To Behavior with an interlock override on | Refused | D75 |
| 10 | To Manual while a behavior runs | Allowed; it stops the behavior | D75 |
| 11 | What Stop and a failure do to devices | Nothing; All off is separate. **That a Stop cannot be caught is accepted and written down** | D76 |
| 12 | A device fault during a behavior | Fails the system's behavior, unless the behavior is marked `ignore` | D76 |
| 13 | Behaviors at once | One per system and one for the tool; parallel work inside one tree | D76 |
| 14 | Logout while a behavior runs | It keeps running | D77 |
| 15 | Default levels | Mode, start, stop at Service; save and delete at **Admin** (proposed: Engineer) | D77 |
| 16 | File format and place | JSON, one file per owner, in a directory the station account writes | D78 |
| 17 | Node positions on the canvas | Computed, not saved | D78 |
| 18 | Engine | Our own `vc-bt`; `bonsai-bt` and `behaviortree` looked at | D79 |
| 19 | Tick rate | Every running tree every cycle | D79 |
| 20 | Loading an edited tree into the running task | A boxed tree over a wait-free ring, swapped while idle | D79 |
| 21 | The simulator's vessel and `chamber.v_vent` | Added as described. **A physical chamber model is optional step 7.13** | D80 |
| 22 | The old Goals 8 and 9 | Goal 10 (configuration, alarms, process data) and Goal 11 (service split, agents) | D81 |
| 23 | The timing criterion | **Two runs on one day, with and without a behavior; no worse with** (proposed: no worse than Goal 5's 181 µs) | D82 |

## Risks

| Risk | Mitigation |
|---|---|
| Someone treats a behavior as a safety function | AGENTS.md rule; this document says so; interlocks and hardware stay underneath every tree command |
| A tree runs away (a `repeat` with `forever`) | Stop, switching to Manual, and All off always work; one behavior per owner; All off needs no login |
| An edited tree does something its author did not mean | Save needs Admin and is logged; the same checks as at startup; a save never changes a running behavior; the canvas shows it run |
| The behaviors directory is written by the station account | Accepted as for the password file (D60); the command log records every save made through the application |
| Ticking trees costs cycle time | Flat arrays, fixed limits, only the running path is visited; the timing run checks it |
| Freeing or allocating a tree in the real-time thread | Trees arrive boxed and leave boxed over rings; `no_alloc` covers a swap |
| A stale system state lets the tool go on | States return to `unknown` on every loss of control listed above, a device fault included; behaviors set an in-between state first; conditions hold only when positively true |
| Stop leaves a system half way (gas flowing) | Written here and in the Stop button's hover text; All off is always there; a behavior to run on Stop can come with the Run tab |
| The gateway and the task disagree on the mode for a cycle | The task decides; the log records both |
| The editor grows without end | Structure editing only in this goal: no free placing, no sub-trees, no parameters |
