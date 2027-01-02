# Goal 25 — Cyclic control integrity

Status: done; steps 25.1 to 25.7, version 0.25.0 (2027-01-02). Planned 2027-01-01 and
cut down the same day (D251). The cycle has its new order, All off has its own place, a
start names its version, and a logout releases no override (D252). The user has approved
the trial documents of both tools, and the checks on the target are met.

Six small changes to how the cyclic task decides, each for a finding of the
[production review](../review/README.md). No device kind, no mode, no file
format, and no screen is added.

The first plan was some 750 lines and covered more. What it had beyond this
is listed under [Left out](#left-out); its text is in git at `bf9e483`.

## Why

- **The order of the device file decides what an interlock sees (F024).**
  The demo's gate comes before the chamber gauge. When the pressure rises in
  the same cycle as an Open, the gate asks the gauge's last reading and
  opens. With the gauge first in the file, it is refused.
- **The tool can read a state that is no longer true (F029).** The tool ticks
  before the systems, and a system withdraws its state in its own tick. So the
  tool can pass a check on a chamber whose valve is already in Fault.
- **All off can be refused, and undone (F014).** It waits in the same queue as
  every other command, so a full queue refuses it, and a command after it in
  the same cycle can still take effect: a bare output, an override, or a start.
  One to a device is refused already.
- **The work of a cycle has no fixed end (F016).** The task takes commands
  until the queue is empty, also those that arrive while it does.
- **A start can run another behavior than it names (F033).** It names a slot.
  A delete that gets to the task first moves another behavior into it.
- **A logout can move the tool, or fail to (D67, F013, F026).** It releases
  every override, and a trip that was held off then acts: an automatic logout
  can close a valve on someone's work. The release is also sent only once, and
  is lost if an exchange is missed or the queue is full.

How much each matters: all but the last need two things within about one
cycle, 10 ms. The review calls F024 and F033 critical. Tried on the simulator,
F024's end state is the same when the pressure rises one or five cycles after
the Open: with the arm away the gate stays open, its close held. So this goal
makes the decision right; it does not take that hazard away. They are fixed
because each is cheap and the task should not depend on luck.

## What it does

### 1. Every device reads its inputs before anything is decided (D231, D235)

Today a device reads its inputs and takes its command in one step, one device
after the other. In its place, in each cycle:

1. take the exchange, All off, and the waiting commands;
2. read the inputs, and step **every** device once with no command;
3. withdraw the state of a system with a new fault or trip;
4. tick the tool, then the systems;
5. for each device in turn: its trips, its interlocks, and, only if it has a
   command, its command;
6. write the outputs and publish.

- Step 5 stays in turn. Of two commands that exclude each other, the first in
  the file passes and the second sees it is no longer so, as now (D65).
- All off is taken in step 2, not in step 5. Otherwise a fault in that cycle with
  `on_fault = "hold"` would keep an output on that All off had switched off.
- A device with a command is stepped twice at the same bus time, first without
  it. No time passes between the two, so no filter or timer runs twice. Each
  kind is checked for it: 25.2.
- What a device was doing is then judged before its new command (D236): a
  valve whose travel time runs out in this cycle faults, and a Close in the same
  cycle does not hide it. A Reset in the cycle a fault appears is refused, as
  now: it was not sent for that fault. The task has to check that, since the
  device is in Fault by the time it takes the command.
- Trees see the devices one cycle sooner than today.

### 2. A system's state is withdrawn before the tool reads it (D238)

On a new device fault or trip, as D74 and D94 have it. The system's own tick
still sees the same event and fails its behavior.

A trip is found in step 5, so the tool sees its effect one cycle later. That
is accepted: a tool commands no device, and what it starts is checked by the
interlocks. A trip that is held changes nothing, as now (D93).

### 3. All off has a place of its own (D240, D241)

- A flag beside the queue, not an entry in it. It cannot be full.
- The task looks at the flag first and then counts the waiting commands. With
  the flag set, All off goes first and every counted command is refused with
  `OverriddenByAllOff`. In that order no command sent before All off can take
  effect after it.
- A recipe's start that waits for its table in the gateway is dropped as well.
- It is logged with its outcome, as every command. What it does is unchanged
  (D75): a later command, sent by a person who sees the tool is off, works.

### 4. A cycle takes only what was waiting when it began (D244)

The number of commands and of loads is counted once, and the rest wait for
the next cycle. The rings' sizes, 64 and 8, are then the bound.

### 5. A start names the version it was checked against (F033)

The gateway knows the load that put each behavior in its slot, and the task
reports it. The start carries that number, and the task refuses it when the
slot holds another, with a reason of its own: "the behavior has been changed".
Recipes have this already (D99). Saving any behavior of the file between the
two refuses nothing but a slot that changed.

### 6. An override stays until someone releases it (D252)

Maintenance has to be able to hold off a trip, or people will jumper wires, which
nothing shows and nothing logs. So the override stays a latch on the device that
holds off its interlocks and their trips (D67, D93). What changes is its end.

- **No change of login touches it:** not a logout, an automatic logout, or a
  login at another level. The gateway's release at a logout goes.
- It ends by **Release**, **All off**, a lost bus, or the end of the program.
  The last three switch the outputs off anyway.
- **Release asks first** and says what it does: for each trip whose conditions
  are lost now, "the gate valve will close now", or what holds it, or its
  delay. With none, it says that nothing moves.
- **The line beside All off,** on every tab and with nobody logged in, also says
  who set it and since when. The gateway keeps that; the task does not need it.
- **Logging out by hand** with an override on lists them: **Release** each, with the
  question above, or **Leave on and log out**. An automatic logout asks
  nothing and leaves them on.
- The log's `logout` and `auto-logout` entries name the overrides left on.

As today: it is set at Service and for Manual only, with its second click;
Release is at Service too, and All off is open to everyone; a system with an
override on cannot be switched to Behavior; `override = false` is never
overridden; and left out, it is `true`. No file changes.

It is known that an override can stay on for days if nobody releases it. It is
shown all that time. It does not end by itself: that could move a device with
nobody there. An override is for the equipment's protection only, and is no lockout for
someone who works on the tool.

## Left out

Each was in the first plan. They are not refused for good: they wait until a
tool needs them.

| Left out | Why |
|---|---|
| Refusing both of two commands that exclude each other (D237) | One of the two is safe, and which one is written in the file. Not worth a solver in the cycle |
| Age limits per signal (D239) | No tool asks for one. Serial values have theirs (D185, D229), and a missed exchange already refuses commands and fails conditions |
| Reserved places for Halt, Manual, and Abort (D240) | The queue is emptied every cycle. It is full only when 64 commands come in one, or when the task has stopped, and then a place does not help |
| Enable Control after All off (D241) | All off already puts every system in Manual and stops every behavior. One more mode to show, test, and explain |
| Reserved results for each command (D245) | The outcome ring holds four times the command ring and is emptied every 10 ms. A lost one is counted |
| `require_any` in an interlock (D247) | No tool has such an interlock |
| Trips that switch an output on, and recovery after them (D249, D250) | No such hardware. D95 stands: a trip never switches an output on |
| Withdrawing a command already sent when its person logs out (D242) | It is in the queue for one cycle |

Also not in this goal: the relay that pulses when the cable is put back (F007),
the clean-up of the demo's behaviors, and the other findings. They are in
[ROADMAP.md](../../ROADMAP.md).

## Files that change

| Where | What |
|---|---|
| `vc-rt/src/task.rs` | The order of the cycle, All off first |
| `vc-system/src/lib.rs` | Withdrawing the state; the version of a start |
| `vc-api` | The flag and the count in `local.rs`; the version in the start |
| `vc-gateway` | Sends the version; `session_changed` and its releases go; who set an override and when; the log's entries |
| `vc-panel`, `apps/vc-operator` | Release's question, the question at logout, who and since when |
| Documents | `architecture.md`, the add-device skill, both tools' trial documents |

`tools/rie` and `tools/evaporator` are not changed in this goal, so that the trials before
and after compare the code alone.

## Steps

- [x] **25.1 Before.** Tests that show what each finding does today: F024 in
  both file orders, the timeout against a Close and against a Reset, F029, a command after All off
  in one cycle, a queue refilled while it is read, and F033. *Check:* each shows
  the finding. Done, see [below](#what-the-tests-of-251-show).
- [x] **25.2 The cycle's order.** Parts 1 and 2. For every kind, a test that a
  step without a command and then one with it, at one time, does what one step
  did, but for the timeout above. *Check:* 25.1's tests for F024, the timeout,
  and F029 turn; two opens in one cycle still cannot both pass; nothing allocates.
  Done, see [below](#what-252-found).
- [x] **25.3 The trials.** Both tools, all of them, before anything else is
  built on it. *Check:* every cell whose class moved is named with its cause.
  One that got worse is settled with the user before 25.4. The two
  causes known from the sketch (below) were fixed in the demo's behaviors first.
  Done, see [below](#what-the-trials-of-253-show).
- [x] **25.4 All off and the count.** Parts 3 and 4. *Check:* All off with the
  queue full; a command on either side of it in one cycle; a start that waits
  for its table. Done, see [below](#what-254-settled).
- [x] **25.5 The start's version.** Part 5. *Check:* delete, and save again,
  between a start and its cycle: refused, and the log says why. A start after
  an edit of another behavior works. Done, see [below](#what-255-settled).
- [x] **25.6 The override.** Part 6. *Check:* with a trip held off, a logout, an
  automatic logout, and a login at another level send no command and move
  nothing; Release says what will move and that is what moves; All off and a
  lost bus clear it; the log names what was left on; the user looks at both
  applications.
- [x] **25.7 Documents, target, and close.** The trials again; the user reads
  the changed trial documents and approves them. Timing on the target. Version
  0.25.0, and its notes say that a logout no longer releases an override. Done
  2027-01-02; the runs are in [target-setup.md](../target-setup.md).

## What the tests of 25.1 show

"Today" is the code before 25.2. A test that a step has turned has a new name that
says what happens now; one that still shows its finding names the step to come.

| Finding | Test | Today | Changed in |
|---|---|---|---|
| F024 | `vc-rt/tests/interlocks.rs`, `an_open_in_the_cycle_its_pressure_is_lost_depends_on_the_files_order` | The gate opens with the gauge after it in the file, and is refused with the gauge before it. The same for a pressure too high and a gauge invalid | 25.2 |
| F024, from a tree | `systems.rs`, `a_trees_open_in_the_cycle_the_pressure_rises_passes` | The gate opens | 25.2 |
| Timeout and Close | `interlocks.rs`, `a_close_in_the_cycle_of_the_timeout_hides_it` | The gate closes, with no fault | 25.2 |
| Timeout and Reset | `interlocks.rs`, `a_reset_in_the_cycle_of_the_timeout_is_refused` | Refused, and the fault stands | Stays |
| F029 | `systems.rs`, `a_tools_check_passes_on_the_state_of_a_system_with_a_new_fault` | The check passes in the cycle of the fault and in the next | 25.2 |
| F014, in one cycle | `interlocks.rs`, `an_override_behind_all_off_in_one_cycle_is_set`; `systems.rs`, `a_start_behind_all_off_in_one_cycle_runs`; `task.rs`, `commands_apply_in_order_within_a_cycle` (from Goal 1) | A bare output, an override, and a start get past All off. An Open of a device does not | 25.4 |
| F014, full queue | `vc-api/src/local.rs`, `commands_are_bounded_and_ordered` (from before) | All off is refused | 25.4 |
| F016 | `local.rs`, `a_queue_refilled_while_it_is_read_is_read_on` and `loads_sent_while_they_are_taken_are_taken_too` | One cycle takes 20 commands through a queue of 2, and 20 loads through a ring of 8 | 25.4 |
| F033 | `vc-gateway/tests/behaviors.rs`, `a_start_runs_the_behavior_that_a_delete_moved_into_its_slot` and `a_start_runs_what_was_saved_over_its_behavior` | The other behavior runs and opens the argon valve. The log has the start of the one asked for as applied | 25.5 |

## What 25.2 found

- The tests for F024, the timeout, and F029 turned. Two others counted on the
  cycle that is gone and were changed, the two the sketch had named.
- **Found while building it:** All off, or a trip, in the cycle of a fault that holds
  its output. Both leave it off, with a test
  (`all_off_or_a_trip_in_the_cycle_of_a_fault_that_holds_leaves_the_output_off`).
- The bench's `byhand.flow` gets to its fourth node two cycles sooner, since trees see
  the devices a cycle sooner. The three cells compared with the real bus in step
  23.10 keep their class and the time from fault to detection; the times in their
  test in `xtask` moved by 20 ms. The bench was not run again.
- **Every kind** (`vc-device/tests/two_steps.rs`): 40,000 cycles of inputs and
  commands drawn at random, per kind and setting. Stepped twice or once, a device
  shows the same in that cycle and in the second after it. What differs, besides
  what ended in that cycle, is two things, and both are harmless:
  - Rotation drive: a pulse in the cycle of a command counts for the speed before the
    command, not for the new one.
  - Geneva indexer: a Stop in the cycle the motor or the direction relay was due.
    The output is never written on. The wait for the relay starts again.
- **A finding, not fixed here:** the Geneva indexer's filter for "the index is off"
  is not cleared when an index is counted. See [ROADMAP.md](../../ROADMAP.md).

## What the trials of 25.3 show

All 8,249 trials of the evaporator and all 38,269 of the RIE, 2027-01-01, against
what the user approved. **No cell got worse.** Five changed class:

| Cell | Was | Is | Cause |
|---|---|---|---|
| RIE `chamber.pump_down` / `tmp:stalled`, `tmp[di.ch7]:force=0`, `tmp[di.ch8]:force=1` | Detected, not at rest | Detected, at rest | 1 |
| RIE `loadlock.pump_down` / `g_lock:offset_v=0.5` | Silent | Masked | 1 |
| Evaporator `chamber.regenerate` / `g_chamber[ai_101.ch1.error]:force=1` | Masked | Detected, at rest | 2 |

Inside the cells 149 points of a run have another class, 37 and 112. There are two causes:

1. **A node no longer ends on the last cycle's reading** (141 points). A fault set in
   the cycle a wait or a command would end used to come too late for it: the tree
   read the devices as the last cycle had left them. Now that node sees the fault.
   Checked on the code of before, with the fault set one cycle sooner: all 141 then
   have today's class. 130 have the same events as well. In the other 11 the end is
   the same: the reason given is the device's fault and not the timeout of the same
   cycle (4), RF is switched off by the behavior and not by its trip (6), and one
   line on a reading is not there (1). RF still goes off in the cycle of the fault:
   `rf_goes_off_in_the_cycle_the_turbo_faults` in `vc-gateway/tests/demo_abort.rs`.
2. **A fault or a trip is seen in the cycle a behavior starts** (8 points, all at
   `before` or the first node), and not in the cycle after. The behavior then fails
   before its first command and not after it.

65 points got worse, from a pass to a fail or from Silent to not at rest, each in a
cell that had failed already. **Each of them now has the class that the point before
it had in the approved document.** So no failure is new; its window is one cycle
longer at that end:

| Behavior, at | Points | What is left |
|---|---|---|
| `chamber.pump_down` n5, both flow checks s1.n20 and s4.n20 | 35 | The wait for the crossover pressure fails and the roughing valve stays open |
| `loadlock.pump_down` n5, `loadlock.vent` n5 | 10 | The load lock's own valve stays open |
| `chamber.argon_oxygen` n4 | 7 | The gas valves stay open |
| `chamber.gas_off` n2, `tool.shut_down` n2 | 6 | It fails on the fault before it has shut the gas valves |
| `chamber.pump_down` n9, both flow checks s4.n23 | 4 | `high_vacuum` is said on a pressure that is not |
| `chamber.process[descum]` n3 | 2 | An MFC that passes gas when shut |
| `tool.prepare` n3+10% | 1 | The argon valve is stuck, and the oxygen valve stays open |

These are the demo's known gaps: a behavior that fails and has nothing to put its
valves back. The clean-up of its behaviors in [ROADMAP.md](../../ROADMAP.md) has
them, and `argon_oxygen` and `gas_off` go there.

The user accepted the 65 points as they are, 2027-01-01. The approval of the documents
is still 25.7's.

## What 25.4 settled

- The place is one number beside the ring in `vc-api/src/local.rs`. The task looks at
  it when it asks for the cycle's first command, then counts what waits. A test with
  two threads sends 200,000 requests, every seventh an All off: no command sent before
  one comes in a later cycle than it.
- **Two All offs before the task looks** share the place, and the task answers the
  later. The gateway writes the same outcome for the earlier, so each has its entry in
  the log.
- The rule that refuses what is taken with All off is in the task, so it holds for
  the simulator's own commands too. The test of Goal 1 that had a bare output act
  behind All off in one cycle is turned.
- A start dropped while it waits for its table is refused at once, and its table is
  loaded all the same.

## What 25.5 settled

- The version is in the `Request`, not in the command. The gateway sets it on every
  start, at the moment it checks it, also on one that then waits for its recipe's
  table. A screen cannot leave it out or name another.
- A deleted behavior's start is refused with the same reason, also when its slot is
  left empty.
- It is the version of the behavior that was started. A tool's start does not name the
  versions of the system behaviors its `run` nodes start: one of them saved again
  before its node runs is run as saved, as before.
- Two behaviors of one file with the very same tree are one to the task. If the first is
  deleted while its start waits, the second runs: the same commands, under the other
  name in the log.

## What 25.6 settled

- The release of overrides at a login or a logout is gone from the gateway, and with
  it the only command the gateway ever sent by itself. A command's log entry has no
  `cause` any more; older entries keep theirs.
- **Who and since when** is kept by the gateway from the outcome of the Override. One
  set again while it is on stays the first one's. For several the line says how many
  and the oldest one's; each is listed on hover. Where the window is narrow the line is
  shortened, and whole on hover.
- **Release's question** says "Release will send Close at once", or after its delay, or
  what it will wait for, with what is not met as a list under it, and otherwise
  "Nothing will move." It follows the tool while it is open and
  goes when the override ends another way. It is the same in both applications and on
  the Maintenance tab.
- **At a logout by hand** each override is listed with who set it and what its release
  will do, and has its own Release there, which asks no second time. The list
  scrolls, and the two answers stay on the screen.
- An automatic logout closes any question that is open. `vc-bench` has no automatic
  logout, as before; it has the line, the question, and the list.

## Notes for 0.25.0

What someone who ran 0.24 should know. No device, behavior, recipe, or access file
changes its format.

- **A logout no longer releases an override.** It stays on until Release, All off, a lost
  bus, or the end of the program, and is shown on every tab. Release asks first.
- **A command in the cycle a device faults** is refused, where it could hide the fault.
  Send it again after the Reset.
- **Behaviors run a cycle sooner at each node** that waits for a device, as the trees see
  the devices of the same cycle.
- **All off is never refused,** and what is sent with it in one cycle is.
- **A start can be refused with "the behavior has been changed"**, when it was saved
  again or deleted in between. Start it again.
- **The command log:** a command has no `cause` key any more, which only the release at a
  logout had. `logout` and `auto-logout` have a `detail` when overrides were left on.
- **Themes** have a new size, `dialog_width`. A theme of one's own takes it from its base.

## Acceptance criteria

- **G25-01** The gate's Open in the cycle the pressure passes 0.1 Torr, or the
  gauge goes invalid, is refused in every order of the device file, from a
  person and from a tree.
- **G25-02** Of two commands that exclude each other in one cycle, exactly one
  passes.
- **G25-03** A tool's check does not pass on a state whose system has a device
  that went to Fault by that cycle's inputs.
- **G25-04** All off is accepted with the queue full, and no command sent before
  it or taken with it drives an output afterwards.
- **G25-05** A cycle takes no more commands and loads than were waiting when it
  began.
- **G25-06** A start never runs another behavior, or another version, than the
  one the gateway checked.
- **G25-07** No change of login, by hand or automatic, sends a command, releases an
  override, or moves a device, unless the person chooses Release there. An override that is on is shown on every tab to
  everyone, with who set it and since when.
- **G25-08** Nothing in the cycle allocates. On the target D216 is met, and the
  longest work of a cycle is at most half the period, 5 ms at 10 ms (D246).
- **G25-09** Every trial cell whose class moved is explained, and the user has
  approved both tools' documents.

Where each is met:

| | Met by |
|---|---|
| G25-01 | `interlocks.rs`, `an_open_in_the_cycle_its_pressure_is_lost_is_refused_in_every_order`; `systems.rs`, `a_trees_open_in_the_cycle_the_pressure_rises_is_refused` |
| G25-02 | `interlocks.rs`, `two_opens_in_one_cycle_cannot_both_pass` |
| G25-03 | `systems.rs`, `a_tools_check_fails_on_the_state_of_a_system_with_a_new_fault` |
| G25-04 | `local.rs`, `no_command_sent_before_an_all_off_comes_after_it`; `gateway.rs`, `all_off_is_accepted_with_the_queue_full`; `recipes.rs`, `all_off_drops_a_start_that_waits_for_its_table` |
| G25-05 | `local.rs`, the two tests of a ring refilled while it is read |
| G25-06 | `behaviors.rs`, the `a_start_…` tests; `systems.rs`, `a_start_runs_only_the_version_it_names`. For two behaviors with the very same tree, and for what a tool's `run` nodes start, see 25.5 |
| G25-07 | `vc-gateway/tests/interlocks.rs`, the two `a_logout_…` tests; the operator application's tests |
| G25-08 | `no_alloc.rs`; on the target the timing pair, 0.22 ms the longest work of a cycle |
| G25-09 | 25.3 above, and the user's approval of both tools, 2027-01-02 |

## Risks

| Risk | Mitigation |
|---|---|
| A kind does something twice when it is stepped twice in a cycle | 25.2's test for each kind. Tried in a sketch: see below |
| Timelines move by a cycle, and the built documents with them | 25.3 comes early and alone, so that what moved has one cause |
| An override is forgotten | It is shown on every tab, asked about at a logout, and logged; the system cannot run a behavior until it is released |

## What was tried

A sketch of parts 1 and 2, and of the count of commands in part 4, some 40
lines, on a throwaway copy, 2027-01-01. It is not in the repository.

- The gate's Open in the cycle the pressure rises is refused, with the gauge
  after the gate in the file. A Close in the cycle the travel time runs out no
  longer hides the timeout. The code for F029 and F016 has no test yet.
- The tests of `vc-rt` and `vc-gateway` pass but for two in `vc-rt/tests/systems.rs`,
  `a_device_fault_in_a_system_fails_the_tools_behavior` and
  `a_trees_command_displaced_by_a_trip`. Both count on the cycle that is gone.
- The evaporator's trials, all 8,249: no cell went from passing to failing or
  back. 35 cells have points of another class and one cell went from Masked to
  Detected, which both pass. Most went from Silent or Masked to Detected, at
  the start of one node each; why is for 25.3 to name. The approval no longer
  matches, so the user approves both tools again in 25.7.
- The demo tool's trials, all 38,269: 12 cells have another class, and so has
  `chamber.vent` with no fault. Points moved in 86 more.
  - Seven cells went from failing to passing: three of `chamber.pump_down`, two
    of `chamber.vent`, one each of `tool.shut_down` and `loadlock.pump_down`.
  - Five went from passing to failing: three of `loadlock.vent`,
    `tool.shut_down` with the air lost, and one that hangs, below.
  - **Vent, a cycle too early.** In the two that were read, and by its look in
    `chamber.vent` with no fault, the tree waits for 700 Torr and the
    definition of `vented` asks the plant for more than 700. The cycle that is
    gone was the margin between them.
  - **An abort that never ends:** `chamber.leak_check / chamber.v_vent:leaks_by=1
    @ n8`. `on_abort` opens the gate and waits for `open`, with no time limit.
    The pressure trips the gate shut before it is open, and the abort waits
    until someone halts it. It happens on today's code too.
  - Both were then fixed, before this goal: `vent` waits for 705 Torr, in both
    systems, and that `on_abort` has a limit of 5 s. With that the sketch has
    none of the five.
- Not tried: the Reset in the cycle of a fault, and the timing on the target.
