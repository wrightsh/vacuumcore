# System availability, initialization and recovery

Status: draft, 2027-01-01, put off by D251 until there is a tool with more
than one chamber. It was written for the first plan of Goal 25, and what it
says of Enable Control, active trips, and D250 is put off with it. No number
until current (D130). Written
against `54914ed`, after Goal 23 and D227. The user chose the ownership
model and the direction for recovery (D232–D234). [Settled](#settled)
records those choices. [To settle](#to-settle) lists what still needs
an answer. No implementation or acceptance results yet.

## Where this stands (for whoever picks it up)

Read [Goal 25 — Cyclic control integrity](goal-25-cyclic-control-integrity.md), especially
the observation boundary and intervention rules, and [Goal 11](goal-11-abort-hold-retry.md)
on Hold, Retry and Abort. See also the [recovery traces](../review/reviews/R11.md)
and [production review](../review/summary/remediation-roadmap.md).

Proposed order: after the task can judge current observations and bind
a request to its intended target, before rewriting the RIE recovery
paths. Agree what counts as valid feedback for each operation first.
Do not close a hardware question by writing a behavior.

## Why

Chamber B of a cluster tool is due for a leak-up check. The operator
takes it Offline and runs the check. The tool can use chambers A and C
where their shared equipment permits. B can be at high vacuum and idle
both before and after the check. Neither fact gives B back to the tool.

On another shift a behavior aborts and leaves a device in Fault. Today
the operator may have to put the system in Manual just to reset that
device. If the run was Held, doing so would give up the very run the
operator wanted to retry.

After a restart the chamber may already be pumped down. The application
starting tells us nothing about whether the chamber needs pumping.

## Outcome

- A person chooses Manual to command devices, Offline to run system
  behaviors locally, or Online to let the tool start system behaviors.
  Even an idle Online system refuses a local start.
- The screen says who may start work, who owns the current run, what
  the system is doing, whether it is ready and what prevents the next
  operation. A maintenance exclusion remains visible between checks.
- A person can acknowledge an alarm without affecting equipment, reset
  an eligible fault on an idle system without taking Manual control,
  and answer a held run with Retry or Abort. Retry can include the
  necessary resets and checks in one operator action.
- A system can be ready from observation alone. Where initialization is
  needed, the operator sees why, what can be done and whether it worked.

## Not in this goal

- A cluster scheduler, wafer tracking, automatic rerouting or a general
  shared-resource allocator. Show the ownership boundary on a fixture.
  A tool with unresolved transfer commitments cannot use idleness as
  permission to withdraw a chamber.
- A common initialization sequence for unlike systems, automatic
  resumption of a recipe after restart, or a general Reset All.
- A general alarm historian, notification service, service/client
  split or complete implementation of Goal 23 state definitions.
- Physical isolation. Offline excludes tool use. A local behavior can
  still move equipment. Interlocks and independent site protections
  continue to apply in all modes.

## What is there today

| Source | Existing rule and consequence |
|---|---|
| D74–75, `crates/vc-system/src/lib.rs`, `System::begin` | Manual refuses system behaviors. Behavior admits a person or the tool when idle. `start_from_tool` already distinguishes the caller. Switching to Manual halts a run. |
| `crates/vc-system/src/tool.rs`, `holds` and `tick` | The tool reads declared system states and starts a child with a `run` node. A state such as high_vacuum contains no permission to use the chamber. |
| `crates/vc-rt/src/task.rs`, `device_command` | Direct device commands, including Reset, are refused in Behavior. An idle system can remain in Behavior after Abort (D120). |
| D118–119, `System::retry` | Retry asks every eligible faulted device in the system to reset, skips a tick and restarts the held child. A reset request can fail. A tick passing proves no recovery. A counting wait retains credit. |
| D121–123 and D128–129, `crates/vc-gateway/src/gateway.rs` | The saved Run screen and access policy govern requests. A tool button can answer a held child. Abort process and Abort run have different effects. |
| `apps/vc-operator/src/alarms.rs` | The Alarms tab shows current faults, invalid gauges and trips. It offers Reset for a latched fault. The time first seen belongs to the display. |

## Design for this goal

The rules in [Settled](#settled) are the starting point. Transition,
storage and presentation details below are proposals until answered.

### Who may start what

| Selected mode | Person commands devices | Person starts a system behavior | Tool starts a system behavior |
|---|---|---|---|
| Manual | Yes | No | No |
| Offline | No | Yes | No |
| Online | No | No | Yes |

Every Yes still needs the normal authority, prerequisites and
interlocks. A restricted system reset is a recovery request with
its own checks. It grants no general device control.

The owner of the target determines the route. A Run button for
`loadlock.pump_down` starts the system locally and requires Offline.
A button for `tool.run_recipe` starts the tool. Its `run` node may
start the chamber only Online. A recipe selection, delayed load or
shortcut must obey the same rule. A person cannot label a local start
as coming from the tool.

An authorized person may answer the existing held child Online through
the tool's controls (D128). Retry continues that child's run. It grants
no right to start a different behavior. Abort process leaves the
parent to handle the child result. Abort run acts on the parent and
its children. Keep Halt, Manual and All off distinct and available
under their intervention rules.

### Changing ownership

Proposed first version:

1. Start in Manual as today. Entering Offline or Online never commands
   a device. An override that is on stops a change of
   ownership, as it stops a switch to Behavior today (D252). Do not transfer ownership of an active, Held,
   aborting or recovering run.
2. Accept withdrawal only when the tool has released the system and
   there is no outstanding commitment. Otherwise refuse with the
   owner and reason. If commitments cannot be tracked, require the
   relevant tool work to be stopped and reconciled first. Preserve
   D75's deliberate Manual intervention separately.
3. Once Offline, refuse tool starts at the task even when a previously
   displayed snapshot said available. Keep the system's actual state
   readable. Let the tool ask about availability separately. A failed
   required `run` must report which system refused and why.
4. Leave the system Offline after a check, initialization, reset or
   abort in Offline. Require a separate authorized return Online.
   Reject old requests that cross a mode change, even if the mode has
   since changed back. Do not defer a refused start until Online.

Resolve competing withdrawal and start at one task boundary. There
must be one accepted owner and an observable result for both requests.
Do not grant local use while a transfer remains committed. Withdrawal
must not strand required cleanup in a parent's abort path.

### Readiness belongs to the system

A device reports facts such as a valve's travel, drive feedback or gauge
validity. The system interprets the combination for its intended use.
The tool decides where to send work. Keep these decisions distinct.

| System | What can be established by observation | What might need initialization or reconciliation |
|---|---|---|
| Process chamber | The observed vacuum configuration matches an allowed starting condition and the chamber's material status is accounted for. | A restart left an incomplete operation. Establish which starting condition applies before admitting a new process. |
| Load lock | Pressure regime, door and gate feedback agree with one allowed transfer state. | A transfer was interrupted. Reconcile occupancy and the transfer partner before offering a transition. |
| Transfer system | Position evidence and the material record agree about the last completed handoff. | The handoff result is unknown. Require independent confirmation before repeating a transfer or allowing a move. |

The latter examples describe future equipment. The demo tools do not
supply all that evidence. An absent observation must stay unknown.

Proposed display values are **Unknown**, **Needs initialization**,
**Ready** and **Recovery required**, each with a reason. Track mode,
active run and process state independently. A ready chamber can be
Offline. A held chamber can remain Online while unavailable for new
work. Being ready for pump-down does not imply readiness for processing.

Respect [active trip reconciliation](../decisions.md)
at startup and after interruptions. While a required active action
remains unresolved, keep the affected equipment out of ordinary use.
Enable Control alone does not establish readiness.

On startup, observe first. If an allowed starting condition is already
established, no initialize run is needed. Where a system needs action,
propose an optional, explicitly selected system behavior using the
ordinary engine, checks and permissions. Run it locally in Offline.
Re-evaluate the required evidence when it ends. Success alone cannot
declare readiness, release the system Online or resume earlier work.
If no available procedure can resolve the uncertainty, say so.

Consider a warm restart separately from a cold start. A cryo compressor
may still be running (D202). The system must account for retained
equipment state. Do not blindly replay a cold-start sequence.

### Alarm, fault and interrupted work

| Action | What the person asks for | What must stay separate |
|---|---|---|
| Acknowledge | Record that this occurrence was seen. | No device command, reset, retry, release, mode change or clearing of an active cause. |
| Reset | Ask the named device to clear a latched fault if allowed. | No restart of a behavior. Show refusal, persistent fault or observed clearance. Invalid feedback and lost trip conditions need their own remedies. |
| Retry | Recover the held operation and repeat the permitted part of it. | Keep the same run, owner and recipe. Explain what repeats and how much counted time remains. |
| Abort | Abandon the interrupted operation and run its defined handling. | Distinguish the child from the whole tool. Report unsuccessful cleanup and remaining demands. |

Proposed behavior by context:

| Context | Action offered |
|---|---|
| Manual | Direct Reset subject to the existing device rule and access level. |
| Offline and idle | Restricted Reset of a named device. Keep ownership, reject simultaneous start and verify the outcome. |
| Online and idle | No unrestricted device access. Decide whether a system recovery request needs withdrawal first. |
| Running or aborting | The active owner controls the equipment. No independent reset alongside its commands. |
| Held | Retry when permitted or Abort. Show why Retry is unavailable. Keep the parent informed. |
| Communication unavailable | Acknowledge remains independent. Do not issue a deferred reset or resume on reconnection. Keep intervention available. |

### A retry, cycle by cycle

1. Show the first failure, subsequent faults, what `on_hold` achieved,
   remaining demands, retry allowance and what will be repeated. A
   skipped faulted device can retain an output (F031).
2. Bind the request to the owner, run, hold occurrence and effective
   configuration. Recheck authority, completed hold handling, applicable
   trips, communication, retry limit and whether repetition is permitted.
   A refusal consumes no attempt.
3. Keep ownership while recovering. Request only the resets justified
   for this interruption. Report each refusal. Do not reset unrelated
   faults merely because they belong to the same system.
4. Wait for fresh confirmation of the required recovery conditions.
   Bound the wait. A persistent fault, timeout, new trip or lost
   observation prevents replay. Show the reason and remaining options.
   Abort and higher-priority intervention must still work.
5. Recheck conditions before restarting the held child. Preserve the
   existing retry budget per hold node over the whole run and D119
   counting waits. A plain wait restarts. Log the decision and outcome
   even when recovery fails before the first repeated command.

Example: the RIE process can repeat preparation inside its held child
while retaining time already counted. The screen should name that
preparation. If a transfer might already have happened, repeating it
can be wrong even with all faults cleared. Require reconciliation or
offer Abort only. A tool retry that would start a new child must pass
the child's admission checks again.

### Screens, files and compatibility

- Show the mode, owner, readiness and reason together on the system.
  In Alarms distinguish an active cause from acknowledgement and
  recovery. Give the operator the same refusal on Run and Behaviors.
  Never make a button silently change mode to get a start through.
- Keep the gateway's early check and the task's final decision aligned.
  Use the existing command registry and policy. Record who requested
  each change, station, system, run or alarm occurrence, old and new
  values, refusal and eventual outcome. Keep logging off the cyclic path.
- `tools/rie/run.json` mixes local and tool buttons. The evaporator
  has only `chamber.json` and all five run buttons target the chamber.
  Demonstrate standalone operation in Offline. Do not generate a
  dummy tool behavior just to call a system Online.
- Inventory `Mode::Behavior`, saved screens, access files, log readers,
  simulator fixtures, trials, recipe loading and older clients. An
  old Behavior request does not say who should own the system. Resolve
  compatibility before implementation. Never silently grant Online.
  Keep station maintenance records separate from portable tool files.

### Where things live

| Area | Responsibility |
|---|---|
| `vc-api`, `vc-config` | Mode, owner, readiness, reasons, commands, access vocabulary and validation of any authored rules. |
| `vc-system`, `vc-bt` | Exclusive admission, parent and child identity, held context, repeat boundary and retry accounting. Keep device kinds out of trees. |
| `vc-rt`, `vc-device` | Final cyclic checks, observed reset outcomes, bounded transitions, refusal and intervention priority. |
| `vc-gateway`, `vc-host` | Authority, station-local records, recovery after restart and correlation with run history. |
| Operator, bench and `vc-panel` | Shared presentation of control and refusal. No parallel admission rules in the UI. |
| `vc-sim`, `vc-trials` and tests | Reproducible interruption, fresh evidence, offline exclusion and unchanged-tool comparisons. |

## Steps

- [ ] **1. Decisions and this document.** Settle the rows below. Name
  revised decisions and update the scope rule when current.
  *Check:* walk a cluster chamber and a standalone chamber with the user.
- [ ] **2. Capture existing behavior.** Record D75, D118, D120 and
  D128 paths and classify existing callers as local or tool.
  *Check:* every Run button and test fixture has an intended owner.
- [ ] **3. Enforce ownership.** Implement the three choices and
  task-side admission, including a delayed recipe start.
  *Check:* exercise every row and column of the ownership table.
- [ ] **4. Withdraw and return.** Implement the selected commitment,
  restart and handover rules. *Check:* compete withdrawal with a
  child start, then run a local leak-up check alongside another chamber.
- [ ] **5. Establish readiness.** Add observation and reasons first.
  Add an initialization behavior only for a fixture that needs it.
  *Check:* cold, already ready, inconsistent and interrupted starts.
- [ ] **6. Acknowledge and reset.** Identify occurrences and implement
  restricted recovery. *Check:* acknowledge an active fault, reset
  while idle, and observe the same fault recur.
- [ ] **7. Retry and abort.** Preserve ownership and confirm recovery
  before repeating work. *Check:* exercise a failed reset, a new trip,
  exhausted retries, child abort and whole-run abort.
- [ ] **8. Applications and records.** Show action, reason, permissions
  and result at handover. *Check:* reconstruct a failed retry and an
  Offline interval from the record without relying on the UI clock.
- [ ] **9. Compare and close.** Run the suites and review results and
  remaining exceptions with the user. *Check:* account for each changed
  trace before any release or human approval.

## Acceptance criteria

Proposed. Complete the transition and timing expectations from the
answers below. Record requests, cycle decisions, physical observations
where available, device demands, events and operator-visible results.

- In a two-chamber fixture, B stays Offline before, during and after a
  local leak-up check. Its high-vacuum indication remains visible.
  Tool starts on B fail with a reason. Independent work on A continues.
  A shared-resource conflict prevents the incompatible operation.
- An idle Online system refuses every local start, including a Run
  button and a delayed recipe request. An idle Offline system refuses
  every tool start. Neither path silently changes mode. Switching away
  and back cannot revive a queued start.
- A competing withdrawal and transfer commitment cannot both succeed.
  A tool cannot mistake a later local run for completion of its child.
  A held child can still be answered under the existing authority rules.
- Observe a ready system without commanding initialization. Missing
  feedback shows a reason. Completing initialization with contradictory
  feedback does not enable production. Restart while already operating
  never replays the prior command or releases a maintenance exclusion.
- Acknowledging an active alarm changes no demand, latch, permission
  or retry count. A recurrence can be distinguished from the occurrence
  already acknowledged. A late response cannot clear the new one.
- Reset an eligible idle fault without Manual. Race Reset with Start.
  Confirm that the excluded operation cannot slip through. Refuse an
  unauthorized reset, show persistent faults and preserve unrelated
  faults. Include a compressor whose demand survives Reset.
- A failed recovery never resumes the held child. Retry with the cause
  corrected repeats only the agreed work. Test duplicate requests,
  exhausted limits and Abort during recovery. Retain counted time and
  the original run identity. A new run rejects an old Retry.
- Repeat communication loss, All off and Manual intervention at every
  recovery stage. Confirm the chosen mode, owner and explicit restart
  conditions. Do not infer physical rest from an end status.
- Run allocation and timing checks, `cargo xtask ci --no-trials`, the
  full Linux trials for both tools and the named cases. Compare direct
  system trials with tool-started cases. Explain mode, timing, class
  and coverage changes. Preserve existing approvals. Record untested
  hardware, shared resources and target timing explicitly.

## Settled

Agreed with the user on 2027-01-01 for this draft. Current code still
implements the earlier decisions.

| # | Choice | Decision |
|---|---|---|
| 1 | Manual gives a person device control. Offline gives a person local system behaviors. Online admits only tool-initiated system behaviors. | D232 |
| 2 | Acknowledge, Reset, Retry and Abort are distinct. Acknowledge alone never retries. Support restricted idle reset without a switch to Manual. | D233 |
| 3 | Retry can perform recovery and verify it before repeating permitted work. Preserve the operator's ability to abort. | D233 |
| 4 | Determine readiness for the system as a whole. A system may be ready without running an initialization behavior. | D234 |

## To settle

The proposals are starting points for discussion. Mark each answer
before changing control, including any explicit deferral and its limits.

| # | Question | Proposal | Answer |
|---|---|---|---|
| 1 | Three modes or two properties internally? | Expose three valid choices. Derive local or tool admission from one authoritative value. | Open |
| 2 | What happens to old Behavior commands and saved screens? | Explicit migration by caller. Reject ambiguous requests with an explanation. Keep standalone system buttons usable Offline. | Open |
| 3 | What is the initial mode after startup, All off and bus loss? | Retain Manual (D75) and never restore Online automatically. Preserve maintenance exclusion across restart and handover. | Open |
| 4 | Who may withdraw, reserve and return a system? | Separate access checks and log actor and reason. Require explicit return even after successful local checks. | Open |
| 5 | Can an active chamber drain before going Offline? | Refuse while committed for the first version. Define who releases a future transfer and what happens if the owner disappears. | Open |
| 6 | Which wins at the same boundary, a withdrawal or a new start? | Give withdrawal precedence over uncommitted work. Refuse withdrawal if already committed. Recheck at the task. | Open |
| 7 | What must the tool know about an Offline system? | Keep observed state readable. Add a separate availability query and distinguish unavailable from busy or unready. | Open |
| 8 | Which shared resources can a local check use? | Require explicit permission for shared facilities. Restrict the first fixture to independent resources except for a deliberately contested one. | Open |
| 9 | How is readiness authored and what expires it? | Define common reasons, system-specific evidence and operation-specific prerequisites. Decide how to reuse later state definitions without requiring completed initialization to prove itself. | Open |
| 10 | When may initialization run and who may start it? | Observe automatically. Offer an optional named behavior Offline on explicit request. Decide whether a tool may coordinate initialization of several systems. | Open |
| 11 | Can an idle Online system be reset? | Allow restricted Reset Offline. Require withdrawal first Online unless a separately authorized tool recovery route is defined. | Open |
| 12 | Who may Reset or Retry, and which devices are included? | Keep direct Reset privileges separate from Retry. Define the recoverable set for the held operation and the response to another blocking fault. | Open |
| 13 | What constitutes confirmed recovery? | Define evidence, timeout and refusal for each device kind. Ask for fresh confirmation even when Reset is accepted. | Open |
| 14 | What may repeat, and when is a retry spent? | Identify repeatable steps explicitly. Count an admitted attempt even if recovery fails. Keep the whole-run limit per hold node. No charge for a refusal. | Open |
| 15 | Where does a failed retry leave the run? | Remain Held with a reason if recovery can be attempted again. Otherwise offer Abort only. Define parent-visible status and Abort during recovery. | Open |
| 16 | What identifies an alarm occurrence across handover and restart? | Track onset, return to normal and acknowledgement separately. Decide persistence, permissions and which occurrences require acknowledgement. | Open |
| 17 | What file and API changes are needed? | Version changed meanings. Prove older readers fail clearly and rollback preserves ongoing exclusions, evidence and access decisions. | Open |
| 18 | What bounds apply to recovery and release? | Agree per-system timeouts, response budgets, required physical observations and authority to return to production before acceptance. | Open |

## Risks

- Offline between two local checks can look indistinguishable from
  ready for production if the display shows only the process state.
- A tool can commit a transfer while a local operator sees idle.
  Ownership must cover the commitment as well as the child run.
- A reset may leave a demand active. Automatic repetition can duplicate
  an irreversible action. Keep evidence and the repeat boundary explicit.
- Too broad a readiness requirement can prevent the very operation
  needed to recover. Define admission for recovery separately.
- Moving a previously direct Run button behind a tool wrapper can
  change access, cancellation and audit. Test the actual caller.
