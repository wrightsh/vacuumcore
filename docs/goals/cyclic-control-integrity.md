# Cyclic control integrity

Status: design decisions settled, 2027-01-01. First production-hardening
goal, still a draft until selected and numbered (D130). Baseline
`54914ed`, after Goal 23. No implementation or acceptance results yet.

The controller evaluates one observation per cycle, resolves conflicts
before writing outputs and keeps interventions available under load.
An active trip responds automatically to a new loss during established
operation. An outstanding action discovered on recovery requires
deliberate reconciliation. See [decisions](#settled), [implementation
steps](#steps) and [acceptance criteria](#acceptance-criteria).

## Where this stands (for whoever picks it up)

Read [Goal 7](goal-07-behavior-trees.md), [Goal 8](goal-08-interlock-trips.md)
(D92 to D95), [Goal 11](goal-11-abort-hold-retry.md) and
[Goal 23](goal-23-trials.md). The production review gives the
[gate trace](../review/reviews/R07.md#diagnostic-results),
[tool check](../review/reviews/R10.md), [queue limits](../review/reviews/R04.md)
and [logout cases](../review/reviews/R09.md).

This goal changes control. Keep the RIE files as they are while measuring
it. Then the same failing trials can tell us which problems remain with
the tool and which went away with the controller change.

## Why

The gate is before the chamber gauge in the demo tool. A new reading has
come in above the gate's limit. In the same cycle a person asks to open
the gate. The gate sees the last reading, opens, and a cycle later the
arm can keep it from closing. Put the gauge first and the opening is
refused. Both results were seen on the simulator (F024).

A second example needs no valve movement. The device is already in
Fault. The tool checks that the chamber is at high vacuum and succeeds.
The system then takes the state away in the very same cycle (F029).

A third concerns intervention. Filling the 64 request slots can leave
no place for All off. A failed release on logout can leave a bypass
active. A successful release can initiate movement. While the task
takes requests, the sender can keep adding more. A fixed ring bounds
storage. We need a bound on work too.

## Outcome

- A person rearranging devices in a file cannot thereby change the
  readings an interlock sees. The same rule holds for a device added
  later. A command from a tree gets the same final check as one from a
  person.
- A tool cannot rely on a system state already invalidated by the
  observations available at the decision. An action's result is never
  used as evidence that it was permissible to take that action.
- The task does a bounded amount of ordinary work between exchanges.
  All five reserved interventions can reach a decision even when
  ordinary traffic fills the queue.
- A person can tell whether an intervention was requested, whether the
  controller acted, and what is still unknown about the equipment.
- A person can distinguish a blocked automatic trip from an existing
  condition requiring recovery. Neither can be mistaken for confirmed
  equipment response.

## Not in this goal

- RIE cleanup, new device kinds, a new bus driver, the service split,
  or the full continuous evaluation of Goal 23 state definitions.
- Editing and installing a configuration as one revision, including
  stable targets for queued starts (F033). Track that separately before
  deleting or reordering behaviors. A limit on loads does not fix it.
- A new meaning for Reset, Retry, Abort, Halt or Manual, a new alarm
  workflow, or automatic startup of a system. See [Recovery](#recovery).
- A guarantee of physical isolation. The reconnect pulse (F007),
  terminal settings, sensor plausibility and actual stopping times
  need separate work. A current sample can still be wrong. All off is
  a software command. Independent personnel protection stays outside it.

## What is there today

Paths below are under `crates/` unless shown otherwise.

| Where | What matters here |
|---|---|
| `vc-rt/src/runner.rs`, `vc-api/src/local.rs` | Loads are taken before requests. Both consumers can see work added while they drain. The reply path for replaced boxes keeps freeing out of the task. |
| `vc-rt/src/task.rs`, `CyclicTask::step` | Receives, applies requests, reads the image and ports, ticks tool then systems, then checks trips and commands as it steps each device. Raw inputs can be newer than a machine's status. |
| `vc-system/src/lib.rs` and `tool.rs` | A parent can start a child that ticks in this cycle. A child result reaches the parent later. A system invalidates its state in its own tick. |
| `vc-gateway/src/gateway.rs`, `session_changed` | A snapshot and recent requests help decide what to release. The history can lose an outstanding request. Release can fail at admission or on a bad exchange (F013, F026). |
| `vc-rt/src/task.rs`, `apply` and `commands_apply_in_order_within_a_cycle` | All off runs in ordinary request order. A later request in that batch can still take effect. D238 replaces that ordering. Update the test during implementation. |

## Design for this goal

### One observation of the cycle

For cycle N keep apart what was last commanded, what the inputs now
show, what is asked for, and what the task finally commands. A valve
can have a close demand, an open switch and a pending trip at once.
None of the three tells us the other two.

| Phase | Work | Boundary |
|---|---|---|
| Receive | Take the exchange result, input image and completed serial replies. Sample interventions independently of ordinary work. | Mark missing or old evidence. A serial value need not have been sampled in N. |
| Observe | Interpret feedback, filters, measured conditions and observable faults once per device. | Finish all observations before dependent decisions. No output writes or command consumption. |
| Intervene | Apply All off, retire revoked authority and determine whether control has been interrupted. Resolve targeted interventions under D237. | Inhibition takes precedence over active motion. Accepting Abort does not run its tree here. |
| Evaluate protection | Determine loss, delay, newly due trips and recovery requirements from the fixed observation. Invalidate affected system claims before the parent reads them. | Advance trip timers once. A blocked due trip still invalidates the claim. Carry the result forward to final arbitration. |
| Decide | Take bounded ordinary work. Tick the tool then eligible systems. Resolve protective actions, other interlocks and competing commands together. | An ordinary request cannot outrank protection. Neither a proposal nor an accepted demand establishes completion. |
| Act | Commit the selected action per device and construct the output image. | Advance each command transition once. No later device reads an earlier device's newly commanded state as feedback. |
| Publish | Exchange outputs and publish observation, command disposition, state and any uncertainty. | Preserve the distinction between output requested, exchange successful and physical confirmation. |

This is a logical partition. It need not copy a whole snapshot per
phase. Resolve indices and allocate storage outside the loop. Keep the
device's conversion, filter, timer and fault logic in one place. Do not
run the existing step twice. Do not sort devices into a preferred order
or iterate until they agree.

### What can be known before a command

Write a table for each device kind before converting it. Give each
field a source, the last instant it can change in this cycle, and what
a missing observation means. Start with three contrasting cases.

- **Gauge.** Conversion and validity come from this image. Use the
  identical observation for the tree, trip, command and explanation.
- **Valve.** Filter the switches once. Evaluate elapsed travel against
  the previous demand. A new command can start a timer in N. It cannot
  manufacture a switch transition in N.
- **Serial temperature controller.** Keep the last response and its age.
  A good bus exchange alone does not refresh the instrument. Check a
  missing response and a response on the timeout boundary.

For every other kind account for retained outputs, internal timers,
resets and command-dependent states. Preserve intentional filtering,
delays and counting waits. Apply the precedence below and make the timing of
each trip explicit. If determining a result requires the action itself, publish
the result afterward. Do not tick the parent twice to see it.

### Events on the same cycle (D233)

Judge the operation already in force using the observation for N.

1. Check communication and input validity.
2. Evaluate confirmed faults and contradictory feedback. Respect the
   device's filter. An unresolved contradiction cannot prove arrival.
3. Check valid completion, including on the exact deadline.
4. If still incomplete, evaluate the timeout. Preserve an earlier or
   higher-priority fault as the initiating cause.
5. Evaluate Reset for a fault already latched before N. A new fault
   cannot be cleared in N. Require subsequent evidence of recovery.
6. Evaluate new ordinary commands against the resulting condition.

A reversal may supersede a movement before its deadline. It cannot
erase a timeout due now. This is an order for judging device state.
All off and permitted protective actions retain their own priority.

### Commands on dependent devices (D234)

Before committing outputs, check otherwise admissible proposals for
conflicts. A proposed change can withdraw the basis for another action.
It cannot provide positive feedback. Keep observations fixed. Use
bounded checks independent of device and request order.

- If both closed valves require the other closed to open, simultaneous
  Opens conflict both ways. Refuse both and identify the conflict to
  each requester. D65 currently lets the first device stepped win.
- If opening a valve requires a pump at speed and an eligible Stop
  withdraws that prerequisite, refuse Open alone. Stop still has to
  pass its own checks.
- If one valve is open, a Close request does not establish closure
  for the other valve's Open. Wait for the required confirmation.

Do not replay refused work or cancel unrelated commands merely because
they share a batch. Keep protective intervention separate from ordinary
arbitration. Document and test the bounded treatment of longer chains
before implementation.

### What the parent may rely on (D235)

Before the tool ticks, evaluate system-wide invalidation separately
from running the system's tree. Clear the previous claim to `unknown`
on a new device fault or a newly due trip, including a trip held by
another interlock. Respect the configured trip delay. An idle system
and a behavior that ignores device faults both lose the old claim.

Use the same event for subsequent handling without consuming it twice
or losing it before the system ticks. Keep a blocked trip visible and
retry it under the trip rules while control remains established.
An interruption under D247 ends automatic retry of an active action.
Do not repeatedly erase a later state declared by a recovery handler
for the same latched event.
New declarations and child results reach the parent on its next tick,
subject to fresh invalidation. Selective invalidation by declared
state dependencies belongs to the later state definitions goal.

### Validity and freshness (D236)

An observation must be valid and fresh to establish a prerequisite,
confirm completion or earn process time that requires that condition.
Missing, invalid or stale evidence cannot do any of these. Keep elapsed
equipment deadlines running (D233). Apply existing device fault and
interlock trip policies when evidence is lost.

On the first incomplete EtherCAT exchange, treat affected process data
as unavailable. Preserve short-loss handling and the existing bus-loss
threshold of three consecutive misses after communication starts.
On recovery, observe current inputs and re-evaluate faults, trips and
state validity before normal execution. Never restart a lost run
automatically.

Between polls, measure serial age in bus time since the last good
reply, including time spent missing exchanges. A new good reply with
the same value refreshes it. Reading cached data or completing an
EtherCAT exchange alone does not. Until the first good reply there
is no usable sample. Keep the serial default of the greater of the
instrument stale interval (1000 ms if omitted) and three read periods.

Allow an optional stricter maximum age on a signal or instrument read.
Use the smallest applicable limit, including the source default.
Age equal to the limit passes the age check. A cap cannot make invalid
data usable or extend the source lifetime. Keep the limit with the
source so every consumer of that observation agrees.

### Reserved admission (D237)

Ordinary traffic cannot fill the space or consume the work needed
to decide these actions. D245 removes the separate release command.
Keep authority invalidation independent of ordinary requests. Preserve
authorization and target checks.

| Action | Execution rule |
|---|---|
| All off | Highest priority. Apply locally even without an exchange. Keep physical confirmation separate. |
| Mandatory authority revocation | Highest priority. Invalidate pending requests relying on lost authority even without an exchange (D239, D245). |
| Halt | Halt the targeted active behavior even without an exchange. Skip cleanup. |
| Switch to Manual | Halt the system's execution and switch ownership even without an exchange. |
| Abort | Check the targeted run, communication and interruptibility. Start normal abort handling if eligible. Otherwise report the refusal immediately. |

Halt and Manual retain D122. Neither promises to remove output demand.
Never defer a refused Abort for automatic execution or substitute Halt.
Start, Retry, Reset and individual device commands (including one-time
exceptions) retain ordinary admission.

### All off and Enable Control (D238)

When the cyclic task observes All off, latch a tool-wide inhibit.
Halt all behaviors without cleanup, put all systems in Manual,
invalidate their state claims, cancel pending exceptions and request
configured rest outputs. Retain passive protection and inhibit active
trips. Show **Control Inhibited — All Off** independently of system
availability and physical feedback.

All off wins the entire cycle, including over Enable Control. Reject
conflicting requests in either submission order. Invalidate older work
that could restore demand, including requests still in transit. Reject
such commands while inhibited. Never save them for later execution.
One bounded implementation could stamp requests at submission with a
generation that changes on All off and again on successful enable.

Only a fresh, authorized **Enable Control** for the current inhibit
can clear it, in a later cycle with healthy communication and current
observations. This is an ordinary command. Reconnection, login,
acknowledgement and Reset cannot clear the latch. Startup still enters
Manual. Apply D247 when establishing control. Enable Control itself
issues no equipment commands, clears no faults and restores no modes,
exceptions, demands or runs. Require fresh commands after enabling,
subject to all normal checks.

### Alternative interlock conditions (D244)

Keep `require` as one group whose conditions must all hold. Allow
`require_any` instead, with OR between groups and AND within a group.
The following illustrative condition means A OR (B AND C).

```toml
require_any = [
    [{ signal = "di.a", on = true }],
    [{ signal = "di.b", on = true }, { signal = "di.c", on = true }],
]
```

Require exactly one form. Reject empty lists and empty groups. Bound
the total condition count at load time. No arbitrary nesting or NOT.
A group passes only with valid, fresh evidence for every member (D236).
A failed group does not invalidate a separate passing group. Each
applicable interlock still has to pass independently.

Use the same grouped result for command permission and existing
`on_lost` evaluation. The loss delay belongs to the whole interlock.
Switching between passing groups does not start a trip. Under D234
a proposal can withdraw support for a group but cannot establish a
new one. Grouping changes neither the device's supported trip actions
(see D246) nor the available threshold comparisons.

### Session changes and command authority (D239)

Login, logout (including automatic logout) and privilege changes
affect command authority only. Invalidate pending exceptions from a
session that has ended even if the next login has the same privileges.
Losing authority cannot change existing demand or start a trip delay.
Independent trips, faults, All off and bus loss follow their own rules.

### One-time manual overrides (D245)

Interlocks default to `override = false`. Only an explicitly allowed
command permissive can be bypassed. Reject `override = true` alongside
`on_lost`, including delayed trips. Keep grouped alternatives (D244)
for known operating conditions. Review existing configurations for
implicit permissions. Never automatically add opt-ins during migration.

In Manual, show the command, value and unmet interlocks. An authorized
person can confirm an exception for the exact command and named
eligible interlocks. Submit one ordinary request. At execution recheck
session authority, target, command, value, ownership, device faults,
All off and all other applicable checks. Refuse a newly blocking
interlock outside the confirmation. Never transfer the exception to
a different interlock after a configuration change.

Consume the exception on the attempt, including refusal or cancellation.
No latch, separate release, replay or automatic retry. The resulting
equipment demand can persist. Record who confirmed, their authority,
target, command, value, exceptions actually used, cycle and result.
Behaviors and automatic trip actions never use an exception. No
exception suspends a trip or resets its timer. A trip blocked by
another interlock remains visible and follows D93.

### Active protective trip commands (D246)

An active trip needs to energize an output to perform a protective
action. Amend D95 only for an action explicitly supported as a trip
by the device implementation. Reject unsupported `on_lost` actions at
configuration load. Support for a manual command alone is insufficient.
Keep existing passive trips and the outputs-off requirements for All
off, bus loss and shutdown. Enable Control alone cannot initiate motion
(D238).

Apply all other interlocks and D245. Report a blocked action and the
reason. Distinguish a trip becoming due, issuing its command and
confirming completion from current feedback where available. In
particular, clearing a faulted device's outputs cannot be counted as
executing an active trip. For a combined control and isolation valve,
minimum throttle position alone cannot establish isolation.

No particular valve or output is approved by this decision. Adding
a VAT driver or changing the RIE device file remains outside this
goal.

### When active protection takes effect (D247)

Evaluate the condition whenever evidence permits. Determine automatic
action separately for each active trip. The controller need not have
issued the command that put the equipment in its observed state.

| Situation | Required behavior |
|---|---|
| Startup or recovery with insufficient evidence | Show what is unknown. Do not establish permission or initiate an active movement from missing evidence. |
| Valid permissible condition with control available | Establish protection automatically, even for equipment already operating. No operator arming step or first device command is required. |
| Subsequent loss during established operation | Apply the configured delay, D235 invalidation and normal automatic trip rules in Manual or Behavior. Continue enforcing other interlocks. |
| All off inhibited | Keep evaluating and displaying conditions. No active trip output. Discard pending active actions, including delayed and blocked ones. |
| Action already required when control is established or restored | Show **Recovery required** with the affected equipment, reason and outstanding action. Block ordinary use of that equipment. Require deliberate reconciliation. |

Reconcile on startup, after declared bus loss, after a device fault
interrupts its control and after All off. One or two missed exchanges
retain the established context under D236. Do not turn an interruption
into a new falling edge by starting a timer on the first good sample.

Enable Control can clear the tool-wide inhibit while affected equipment
still requires recovery. Neither Enable Control, Reset, elapsed time nor
a blocking interlock clearing authorizes an action carried over from
before the interruption. Keep independent protection in force. Allow
a fresh, explicit recovery action subject to normal authorization,
interlocks and current evidence. Recheck the equipment after recovery.
A new automatic response requires an established permissible condition
and a subsequent loss. Passive trips keep their existing rules.

### Intervention and work limits

Proposed: use fixed storage outside the ordinary ring for All off,
authority invalidation and targeted interventions. Enforce revocation
without reading display history or waiting for a log writer.

Sample interventions in Receive. Process every intervention published
by that cutoff in the same cycle. Process one published just after it
by the next cutoff. That bound starts at publication to the
task. Measure separately the time from user action to publication, the
time to an output exchange, and the equipment response. A stalled UI
may never send a request.

### Ordinary work per cycle (D241)

Use separate internal per-cycle limits for ordinary commands and
configuration loads. For each queue, take the lesser of its limit
and the number waiting at its cutoff. Process that many at most,
oldest first within each queue. Leave later arrivals and excess work
for subsequent cycles. A rejection counts. Recheck eligibility at
execution. Neither queue can consume the other's allowance or the
reserved capacity for D237 interventions.

Bound the work within one load as well as the number of loads. Check
return capacity before taking a load. If full, defer the load and
continue control. Include validation, refusals and response handling
in target measurements under simultaneous worst-case supported loads.
Choose the numerical limits from those tests with timing margin.
No counts have been approved.

### Reporting results (D242)

Before admitting an ordinary command, reserve capacity for its result
through gateway collection. If either request or result space is
unavailable, refuse admission with the reason. Return the reservation
if enqueue fails. A full return path must never make the cyclic task
wait, free storage or retry indefinitely. Continue accepted work and
running behaviors. Resume ordinary admission as capacity returns.

Correlate each admitted command with its applied, rejected or
superseded result, including cancellation by All off. Keep outstanding
results independent of display history and disk logging. If a restart
or loss of communication leaves an outcome unknown, show uncertainty
and reconcile against controller state. Never resend on that basis.

All remaining D237 interventions retain independent admission and status.
Publish the latest effective state, request identity, decision cycle
and any refusal independently of ordinary result capacity. Make gaps
in intervention history visible. Distinguish the controller decision
from observed physical completion.

### Recovery

Preserve the current distinction between a fault, an interlock trip
and a held run. In particular, observe a fault before evaluating a
Retry. Accepting a Reset request is no proof that the fault is gone.

D75 starts a system in Manual. D118 already lets a held behavior ask
for resets through Retry. D120 leaves the system in Behavior after
an abort. A user with an idle faulted system in Behavior therefore has
a different problem from one with a held child. Changing to Manual
during a run halts it. That loses the retry context.

The [system availability draft](system-availability-initialization-and-recovery.md)
records the chosen direction for ownership, restricted idle Reset,
confirmed Retry and system readiness (D229–231). This goal owns the
D247 block on ordinary use and its visible reason.
System readiness, recovery behaviors and retry workflows belong to the
follow-up. No implicit reset, retry or recovery movement here.

### Tests

Use these fixtures to reproduce the old behavior before revising
expectations. Preserve baseline traces for comparison.

| Existing test or fixture | Add beside it |
|---|---|
| `vc-rt/src/task.rs`, `commands_apply_in_order_within_a_cycle` | A prior request, All off and a later conflicting request. Replace the later-write-wins expectation. Test both sides of the cutoff through inhibit and re-enable. |
| `vc-rt/tests/systems.rs`, rough valve fault under a hold | Restore the switch just before, at and after Retry. Trace the Reset, first observed recovery and first repeated command separately. |
| `vc-gateway/tests/demo_abort.rs`, pressure and power deviations | Verify the repeated preparation, retained counted time, exhausted retries and Abort outcome. No extra step credit on the transition tick. |
| `vc-device/src/cryo.rs`, `reset_leaves_a_running_compressor_running` | Observe compressor demand as well as fault state before and after Reset. A cleared fault does not imply an off output. |
| [R09](../review/reviews/R09.md) override eviction and [R04](../review/reviews/R04.md) ring refill | Stop draining outcomes, keep producing work and invalidate authority for a queued exception. Check effective state in the task independently of the display. |

### Files that change

- `vc-device` owns observation and actuation. `vc-rt` owns phase order,
  time, intervention and final admission. `vc-system` owns state
  invalidation before tool decisions. Keep device kinds out of trees.
- `vc-api` and its local link carry the bounded requests, overrides,
  refusals and status. `vc-gateway` checks policy and records outcomes.
  The operator and bench applications show the same reasons.
- `vc-config` validates grouped interlocks and optional age limits.
  Carry age limits through `vc-io` and `vc-serial` into the shared
  observation.
- Check `vc-sim`, `vc-trials`, device scenarios and both tools for
  changed timelines. Review changed override defaults under D245. Do not edit
  generated documents or change approvals to make a check pass.

## Steps

### 1. Capture the baseline and establish the cycle boundary

- [ ] When selected, assign a goal number and update the scope rule.
  Preserve the original tool files, trial results and R07, R10, R03,
  R04 and R09 reproductions. Record the existing D95 failure cases.
- [ ] Write per-kind observation tables. Separate observation from
  actuation for gauge, valve and serial temperature first, then the
  remaining kinds. Check one good cycle, missed feedback, simultaneous
  timeout and Reset, and allocation behavior.

### 2. Resolve interlocks and system decisions

- [ ] Implement grouped conditions and age limits. Keep one observation
  for every consumer. Verify all alternatives and boundary cases.
- [ ] Invalidate before the parent ticks. Resolve cross-device conflicts
  before actuation. Specify the bounded treatment of longer dependency
  chains and compare traces under reordered devices and requests.

### 3. Bound requests and preserve intervention authority

- [ ] Implement FIFO budgets, result reservations and independent
  intervention admission and reporting. Test full queues, simultaneous
  refill and both sides of the intervention cutoff.
- [ ] Implement All off, cancellation and Enable Control. Replace
  persistent overrides with one-time exceptions across the task,
  gateway and both applications. Test session changes, stale requests
  and history eviction. Review omitted override settings on both tools.

### 4. Exercise active protection and recovery

- [ ] Use an explicitly supported simulated action to verify D246–247
  against the completed inhibit and authority paths. Exercise cold and
  warm startup, an interruption during a pending trip, and deliberate
  recovery. Compare what both applications show with the controller
  decision, output trace and observed result. No new production driver.

### 5. Qualify the integrated controller

- [ ] Rerun both complete trial sets. Explain changed observations even
  when the verdict stays the same. Preserve approval records.
- [ ] Select D241 limits from target measurements of the complete
  path, including saturated requests and worst supported loads. Record
  counts, margin, D216 comparisons and D243 maxima. Repeat after tuning.
- [ ] Record unresolved hardware questions and review the acceptance
  evidence with the user before changing the version or closing the goal.

## Acceptance criteria

Record the cycle, input quality, decision, output and
disposition in the tests. Compare by name when file order changes.

### Observation and arbitration

- On the RIE simulator queue Open as chamber pressure crosses the
  configured gate threshold, then repeat with an invalid reading. In
  both device orders, from a person and a tree, no opening demand
  appears. A valid low reading with the other conditions met still
  permits opening. Repeat with an already open gate and a blocked
  closing trip. The report tells these two cases apart.
- In one tick let a sequence pass two satisfied checks and request
  a device action. Trace a tool starting that child in N. Neither
  tree ticks twice. Check that the child cannot use its pending
  action as confirmation and the parent cannot consume a completion
  produced later in N until a subsequent tick.
- Repeat the two-system `check_vacuum` case at the fault boundary and
  one cycle later. Neither succeeds on the invalidated claim. A
  healthy control still succeeds. Reorder independent systems too.
- Repeat with a due gate-closing trip blocked by the arm. Confirm
  the parent sees `unknown` on the due cycle, the trip is shown as
  held, and no closure is claimed. Compare with an unblocked trip.
  Exercise an idle system and an ignoring behavior. Verify a recovery
  state declared later survives the same latch, but a new fault
  invalidates it before the parent can rely on it.
- Each device observes once and commits at most once per cycle.
  Compare filter, timeout, trip delay, counted wait and retry boundaries
  at N−1, N and N+1. No double event, lost elapsed time or second tick.
- On a simulated switch-equipped valve with a 2,000 ms travel timeout
  and a 10 ms cycle, compare permitted reversal at 1,990 ms with
  reversal at 2,000 ms without arrival. Only the latter must latch the
  original timeout. Valid arrival at 2,000 ms wins over timeout. Arrival
  at 2,010 ms cannot clear a latched timeout. Repeat with contradictory
  feedback, a confirmed fault and a Reset on the fault cycle. Check the
  initiating cause, command disposition and demand separately.
- Revise `two_opens_in_one_cycle_cannot_both_pass` in
  `crates/vc-rt/tests/interlocks.rs`. Both gas valve Opens must be
  refused and both demands remain off. Reverse request and device
  order independently. Verify either Open alone still passes when
  permitted. Test a one-way dependency with a permitted Stop, a
  Close awaiting confirmation, and an unrelated eligible command.
  Compare manual and tree outcomes and verify no delayed replay.
- Exercise all eight combinations of A OR (B AND C) for permission
  and a supported trip. Test stale and missing evidence, a change
  between passing groups, loss of all groups through the trip delay
  and a simultaneous command withdrawing the only passing group.
  Check that one group matches legacy `require`. Reject mixed forms,
  empty groups and excessive condition counts.
- Miss one, two and three consecutive exchanges after startup. Check
  immediate loss of affected evidence, unchanged short-loss handling,
  bus loss on the third miss and revalidation before the first resumed
  tick. A lost run stays stopped.
- With a 100 ms read period and the default 1000 ms stale interval,
  cap one signal at 300 ms. Check age 300 and 310 ms, an uncapped
  sibling, a read-level cap and both caps together. Repeat across
  missed exchanges and successful exchanges without a reply. Test
  missing, invalid and unchanged new replies. Verify permission,
  completion, credited process time and elapsed timeout separately.
### Capacity, intervention and authority

- Refill both queues during processing. Verify FIFO within each queue,
  cutoffs even for initially short batches, rejection accounting and
  progress for both queues under sustained load when returns can drain.
  Fill the load return queue and verify commands and control continue.
- Stop collecting ordinary results while continuing to submit work.
  When reservations run out, refuse new ordinary commands before
  execution. Resume collection and verify one result per admitted
  command, including refusals and supersessions. Check for leaked
  reservations on enqueue failure and no replay after an unknown result.
- Saturate the 64-slot request ring and ordinary result capacity,
  separately and together. Each D237 action meets its decision cutoff
  and remains observable. Force an intervention history gap and verify
  it is reported alongside the latest state. Test valid and stale
  targets, access checks and missed exchanges. Check revocation without an operator request.
  Verify Abort runs eligible cleanup and refuses a running
  non-interruptible transfer without a delayed abort or a Halt.
- An earlier Start, Retry, raw write or queued exception cannot restore
  demand after All off. Repeat with a later write in the same batch,
  a delayed request arriving after enable and a second All off racing
  a stale Enable Control. Both applications show the inhibit.
- Reject Enable Control on missing communication or stale observations.
  Reconnect, login, acknowledgement and Reset leave the inhibit set.
  A fresh authorized enable clears only the inhibit. Verify Manual,
  stopped runs, retained faults, no reusable exceptions and no restored
  demand. Check active recovery separately under D247.
- Verify omitted and false override settings deny exceptions. Reject
  explicit opt-in with any `on_lost`. Exercise a permitted manual
  exception, a changed value, another blocking condition, refusal,
  cancellation and a second attempt without confirmation. Verify audit
  records and that no exception reaches a behavior or trip action.
- Compare identical traces with and without login, logout, idle logout
  and privilege changes. Check unchanged existing demands and trip
  timing. Reject stale exceptions even after an equal-level login,
  history eviction or a missed exchange. Check All off and bus loss
  independently. Nothing restarts on reconnect.

### Protection and recovery

- With a simulated device that explicitly supports an active trip,
  reject unsupported trip commands and exercise a permitted action,
  a blocking interlock, a device fault and missing confirmation.
  Verify that an output request alone never proves completion.
  Repeat the D95 regressions with the condition still lost across
  All off, Enable Control, bus loss, Reset and shutdown. Check the
  output trace for unintended re-energization.
- Compare two traces ending in the same violation. In the first,
  inherit operating equipment with a valid permissive and then lose
  it, without any prior VacuumCore command. Expect the automatic trip
  after its delay. In the second, discover the violation at startup.
  Expect Recovery required, blocked ordinary use and no active output.
- Repeat the second case after All off and Enable Control, declared
  bus loss and device control interrupted by a fault. Start with a
  delay in progress or a blocked trip. Clear the blocker and wait
  past the delay. Verify no movement on the next or later cycles.
  Exercise missing initial evidence, explicit recovery and a later
  fresh loss. Compare a brief exchange gap that retains context.
  Verify passive trips remain effective. Check that a newly due trip
  invalidates the parent-visible claim even while its action is blocked.
  Verify that ordinary manual and tree commands cannot bypass recovery
  and that an unrelated device can still operate when permitted.
- Preserve Manual and Behavior ownership, non-interruptible behavior
  rules, hold cleanup and the retry limit. A reset and an adverse
  observation together cannot count as fresh evidence of recovery.

### Integrated qualification

- No allocation, deallocation, blocking or unbounded drain in the
  cyclic path. Run the existing allocation tests and
  `cargo xtask ci --no-trials`. Exercise both applications on the simulator. Compare
  `sim_cost` on both tools and record matched target timing under D216
  with screen blank/wake, queue saturation and representative serial
  load. Report missing target evidence separately.
- In each target run, maximum measured work from wake-up through
  cycle completion, including bus exchange, must be at most 50% of
  the configured period (5 ms at 10 ms). D216 remains unchanged.
- Compare the complete Linux trial sets against the frozen baseline
  (38,269 RIE and 8,249 evaporator points), named cases and no-fault
  references. Record changed points, disappearances and exceptions.
  Preserve original approvals. Approval belongs to the user.

## Settled

All eleven cyclic control decisions are settled. The implementation
steps cover the remaining engineering work. Questions 12 and 13 on
reset authority and local operation belong to the [system availability
draft](system-availability-initialization-and-recovery.md#to-settle).

- **D228.** Separate observation from actuation for every device kind.
  A special rule to run gauges first would leave the same problem for
  the next kind.
- **D232, row 1 (2027-01-01).** Trees, interlocks and trips use the
  same fixed observations in N, within their existing scope. Device
  order cannot change what they see. A tree can advance through
  several satisfied nodes in one tick. A tool can start a child that
  ticks in N. Each tree ticks at most once in N. A pending command
  cannot establish success. The requester sees its result on a later
  tick, and the parent sees child completion on a later parent tick.
- **D233, row 2 (2027-01-01).** Apply the [same-cycle precedence](#events-on-the-same-cycle-d233).
  A confirmed fault wins over completion. Latch a timeout even on a
  simultaneous reversal if completion is missing and no higher-priority
  fault applies. Reset cannot clear a new fault in its first cycle.
- **D234, row 3 (2027-01-01).** [Conflicting ordinary commands](#commands-on-dependent-devices-d234)
  are resolved before actuation. Mutual conflicts refuse both requests.
  One-way conflicts refuse only the dependent request.
- **D235, row 4 (2027-01-01).** [System-wide invalidation](#what-the-parent-may-rely-on-d235)
  precedes the parent tick. A blocked trip also invalidates the state.
- **D236, row 5 (2027-01-01).** [Validity and freshness](#validity-and-freshness-d236)
  retain source defaults and allow stricter signal or instrument-read limits.
- **D237, row 6 (2027-01-01).** [Reserved admission](#reserved-admission-d237)
  protects interventions from ordinary congestion, as amended by D245.
- **D238, row 7 (2027-01-01).** [All off and Enable Control](#all-off-and-enable-control-d238)
  separate lifting the tool-wide inhibit from commanding equipment.
- **D239, part of row 8 (2027-01-01).** [Session changes](#session-changes-and-command-authority-d239)
  affect authority only. D245 supersedes D240 on suppression release.
- **D241, row 9 (2027-01-01).** [Ordinary work per cycle](#ordinary-work-per-cycle-d241)
  has separate FIFO limits selected by performance testing.
- **D242, row 10 (2027-01-01).** [Reporting results](#reporting-results-d242)
  reserves ordinary acknowledgement capacity through gateway collection.
- **D243, row 11 (2027-01-01).** Maximum measured cyclic work is
  limited to half the configured period.
- **D244, part of row 8 (2027-01-01).** [Alternative conditions](#alternative-interlock-conditions-d244)
  use `require_any` for OR across groups of AND conditions.
- **D245, part of row 8 (2027-01-01).** [One-time manual overrides](#one-time-manual-overrides-d245)
  require explicit eligibility and never apply to trip interlocks.
- **D246, part of row 8 (2027-01-01).** [Active protective trips](#active-protective-trip-commands-d246)
  require explicit device support. This narrows D95.
- **D247, row 8 (2027-01-01).** [Active trip timing](#when-active-protection-takes-effect-d247)
  distinguishes loss during operation from a condition found on recovery.

## Risks

- A new observation can move a trip one cycle earlier. A new conflict
  rule can change a sequence even with no fault. Compare actual output
  images at the boundaries and preserve the old trace.
- Splitting a machine can double its timers or hide a fault during a
  reset. Keep a single owner for each update and test each transition.
- A work limit can move a command into a later run or generation.
  Refuse stale work where necessary. Do not mistake this goal for the
  complete identity change.
- A controller can request an action that the physical equipment
  cannot perform. Keep the deployment holds in the
  [production assessment](../review/summary/assessment.md) in force.
