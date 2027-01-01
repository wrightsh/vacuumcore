# Prioritised remediation roadmap

**First protect the ability to stop, observe and recover. Then simplify the RIE behaviours.** Keep the planned order of RIE cleanup before general state enforcement. Move the definition of valid inputs, success and failure ahead of both. A smaller behaviour catalogue is useful only if the surviving operations have defensible end states.

[Production assessment](assessment.md) · [Existing development roadmap](../../../ROADMAP.md#later-sketch-order-negotiable) · [Evidence register](../findings.md) · [Architecture comparison](../reviews/R27.md)

Proposed sequence at `54914ed`, 2027-01-01 UTC. This is advice for the next planning decision. It does not assign accepted goal numbers, change earlier decisions, authorise installations or close findings. Owners are roles. Each finding has one lead work item below. Dependencies can require evidence from several teams.

## Sequence and release gates

| Priority | Work that can begin | Exit condition |
|---|---|---|
| P0 · Contain now | Keep affected live deployments on hold. Preserve fixtures and identify the actual station equipment, software and authority boundaries. | Named owner and exposure for every load. Isolated development environment and frozen failing examples. No uncontrolled operational testing. |
| P1 · Before site qualification | Start output recovery, current-sample admission, stop and revocation, generation identity and independent trial checks in parallel. Add evidence integrity and tool-specific recovery as their prerequisites become testable. | A pinned candidate passes the shared gates and its applicable tool gates. Remaining gaps have explicit owner decisions. No automatic promotion to operation. |
| P2 · Before wider rollout | Rehearse support, replacement and reversal with two divergent copies and a dissimilar tool. Start preparations during P1. | An independently qualified second station can update and recover without changing the first. |
| P3 · Longer term | Reconsider process separation and new features against validated operating requirements. | Each extension has a defined failure policy, performance budget and regression set. |

**First three changes to commission in development.** In separate changesets, add a failing regression for each issue, then make the smallest correction that passes it.

1. Runtime owner reproduces an already unsafe pressure sample on the gate decision cycle with reversed device order. Require the same refusal in both orders.
2. Gateway owner replays a queued start across deletion and reordering. A stale request must end in a recorded refusal and never actuate its replacement.
3. Controls owner saturates ordinary work while issuing All off and revoking an override. Demonstrate bounded application and a visible outcome even when the GUI holds the gateway.

In parallel, the equipment owner prepares the isolated reconnect investigation. Do not wait for the application changes to scope hardware exposure. Freeze the [baseline probes](../reviews/phase-e-checks.md), [failed cells](../reviews/phase-e-cells.csv), historical target records and the other session fixtures before editing definitions.

## P1 shared work

### Output recovery

Applies to every real bus, with separate evidence for each device family. Requires a site-approved response for loss, uncertain state and re-enable. Prioritise reconnect over feature work.

| Findings | Smallest change and owner | Verification and stop condition |
|---|---|---|
| [F007](../findings.md#f007) [F019](../findings.md#f019) | Fieldbus lead separates stale-frame control from terminal parameter verification. Record effective power-up and loss settings per output. | Capture controller request, bus delivery, terminal and actual load independently across interruption and restart. Cover warm and cold starts and retained settings. Any unrequested pulse, retained demand outside policy or missing observation blocks that path. |
| [F018](../findings.md#f018) [F009](../findings.md#f009) | Backend lead propagates native exchange errors with the affected cycle. Investigate the EL3314 dropout separately on matching hardware. | Inject each native error using a fake backend, then compare target counters and independent traces. Distinguish loss from a valid zero. A clean simulator run cannot retire a rail-specific fault. |
| [F025](../findings.md#f025) [F031](../findings.md#f031) | Runtime lead distinguishes requested shutdown, completed cleanup, verified rest and unknown. Include faulted devices in the recovery decision. | Repeat abort with a held fault and unavailable feedback, then interrupt shutdown. A successful label with residual demand fails. Verify actual load state before resumption. |

The network reset in the [existing proposal](../../../ROADMAP.md#later-sketch-order-negotiable) is a hypothesis. A few favourable observations cannot cover all disconnect timings, terminal modes or controller crashes. If a mitigation fails, leave the affected path unavailable pending equipment-owner review. Reverting application code cannot undo a physical transient.

### Current input decisions

Requires a signal validity and time policy for every permissive. Preserve one cycle owner and fixed-size execution. Confirm both old tools after each change.

| Findings | Smallest change and owner | Verification and remaining limit |
|---|---|---|
| [F024](../findings.md#f024) [F029](../findings.md#f029) | Runtime owner separates input acquisition, derived-state evaluation and dependent actuation. Reject a stale prerequisite at the final decision. | Perturb device and system order, invalidate a gauge or device on the command cycle, and exercise manual, tree and tool routes. Compare actual output images and timestamps. Recheck worst cycle cost. |
| [F021](../findings.md#f021) [F020](../findings.md#f020) | Instrumentation owner represents out-of-range or untrusted readings explicitly. Verify E5CC scale independently of serial reply validity. | Compare calibrated physical points with raw and displayed values. Include disconnected input, zero, wrong scale and stale replies. Block a dependent operation when validity is unknown. |
| [F023](../findings.md#f023) [F022](../findings.md#f022) | Device owner withdraws position claims on contradictory evidence and distinguishes a repeated demand from a changed target. | Test opposite switches during motion and repeated identical requests through timeout. Require approved timing, independent travel observations and no postponed fault. |
| [F048](../findings.md#f048) | Sequencing owner defines sustained states separately from historical milestones. Validate assignment, use and subsequent drift. | Replay all four Silent no-fault references. Verify that transient state, expired evidence and loss during a dependent command lead to the agreed response. A grace time must never grant a stale permissive. |

Revert a failed stage only to a previously qualified generation under inhibition. If validity, timing or semantics cannot be demonstrated, keep consumers disabled. A change to the simulated plant cannot validate the detector that uses it.

### Intervention and sessions

Both applications and every station. Agree which work may continue after supervision loss and which queued operations must expire. Preserve intervention during storage failure.

| Findings | Smallest change and owner | Verification and fallback |
|---|---|---|
| [F014](../findings.md#f014) [F016](../findings.md#f016) | Runtime lead budgets ordinary work per cycle and reserves bounded stop and revocation handling independent of normal admission. | Refill queues continuously during a stalled frame. Measure request-to-application and independent output response against the site limit. Refuse new ordinary work on exhaustion. |
| [F013](../findings.md#f013) [F026](../findings.md#f026) | Gateway lead makes the cycle owner track outstanding overrides and revocation independently of recent display history. | Logout or lower privilege before acknowledgement, after history eviction and during lost communication. Confirm release or explicit unresolved state before any re-enable. |
| [F038](../findings.md#f038) [F040](../findings.md#f040) [F053](../findings.md#f053) | Access lead enforces expiry independently of rendering and invalidates affected sessions on account changes. | Test first input after timeout, idle bench, password reset, two clients and an unrelated role. Reject expired privileged work and require fresh login. |
| [F039](../findings.md#f039) [F028](../findings.md#f028) [F054](../findings.md#f054) | Station administrator binds edits and audit to accountable principals, isolates drafts on handover and requires the selected site policy. | Attempt cross-user save and restore with missing policy. Preserve legacy role attribution honestly. Migrate accounts separately from tool files. Refuse admission if required policy or identity is absent. |

A rolled-back credential store must not resurrect revoked rights. If legacy access must be used for evaluation, confine it to the isolated fixture.

### Configuration identity

Both tools and all editors. Establish stable station, release, configuration and object identities before removing or reordering behaviours. Keep compact indices internal to one generation.

| Findings | Smallest change and owner | Verification and fallback |
|---|---|---|
| [F033](../findings.md#f033) | Gateway and runtime owners bind queued requests to stable targets and an expected generation. | Delete, reorder or replace before dequeue. Verify refusal and matching request, outcome and audit identity. Disable live edits until proved. |
| [F032](../findings.md#f032) [F035](../findings.md#f035) | Configuration owner stages a complete validated revision. Publish effective settings only after task acknowledgement at a permitted boundary. | Interrupt each write, activation and acknowledgement. Race a start with save. Run header, active settings and recovered generation must agree. Preserve the prior complete generation on failure. |
| [F034](../findings.md#f034) [F005](../findings.md#f005) | Station owner separates writable roots by station identity and converts legacy layouts on copies with explicit device mapping. | Test equal tool names, divergent versions and reordered hardware. Compare notes, mappings and effective paths. Preserve originals, quarantine ambiguous conversions and refuse mixed generations. |

Version the manifest and migration tooling. Keep an old reader and an immutable original. Never convert the only copy. Reconcile legacy behaviour references in recipes, tool callers, layouts and saved edits before activation.

### Evidence integrity

Both tools. Define when evidence loss stops new work and how ongoing work reaches the site-approved end state. Recording must not block the cycle.

| Findings | Smallest change and owner | Verification and fallback |
|---|---|---|
| [F030](../findings.md#f030) [F041](../findings.md#f041) | Runtime and records owners assign restart-stable run IDs and correlate each applied command with an outcome or explicit loss marker. | Repeat same-second restart, skipped second tick and interrupted execution. Require unambiguous joins across command log, events, file and index. Mark ambiguous legacy joins unknown. |
| [F015](../findings.md#f015) [F027](../findings.md#f027) [F037](../findings.md#f037) | Storage owner exposes worker health, propagates failed syncs and tracks partial writes without replaying accepted bytes. | Inject worker creation failure, full storage, short write, failed sync and stalled close. Verify durable status from reopened files. Preserve last verified offset and original damaged evidence. |
| [F055](../findings.md#f055) [F036](../findings.md#f036) | Recorder owner counts loss before Open by run and validates decoded rows, footer and index against inventory. | Repeat the 16,384 / 16,385 boundary with interleaved runs. Remove a middle row and omit an index entry. Exclude uncertain records from accepted results, even if a footer says success. |

Use a versioned record change if old fields cannot express uncertainty. Keep prior readers available, rebuild indexes on copies and preserve new records during downgrade. Test the actual operator display and export as well as the parser.

### Verification and release

Begin the first row before relying on improved trial classes. The other rows establish that the tested build, workload and evidence are the ones proposed for release.

| Findings | Smallest change and owner | Verification and fallback |
|---|---|---|
| [F042](../findings.md#f042) [F043](../findings.md#f043) [F044](../findings.md#f044) [F045](../findings.md#f045) | Verification lead separates detection, actual rest, position and completion. Apply the selected dwell consistently and bound setup and reference runs. | Test between-pocket motion, stuck-open valve, continued rotation, 1 s versus 30 s dwell and unreachable preparation. Reject incomplete references as test failures. Run original and proposed scoring side by side before any baseline change. |
| [F001](../findings.md#f001) [F002](../findings.md#f002) [F003](../findings.md#f003) [F004](../findings.md#f004) | Build owner pins the tested toolchain and dependency inputs, checks locked builds including IgH and embeds revision and feature identity. | Rebuild from a clean checkout, reject a stale lockfile and distinguish the two 0.23.0 builds. Archive native ABI and executable identity. Withhold unidentified artifacts. |
| [F006](../findings.md#f006) [F051](../findings.md#f051) | Release owner obtains current required-check evidence and independent human approval tied to inputs, build and result delta. | Test missing, stale and mismatched attestations. Keep enforcement unknown until demonstrated externally. Preserve previous approvals separately. |
| [F008](../findings.md#f008) [F017](../findings.md#f017) [F056](../findings.md#f056) [F012](../findings.md#f012) | Performance owner rejects empty or stale measurements, reports histogram overflow honestly and measures the actual window and target. | Replay the zero-cycle control and tail overflow. Use matched D216 comparisons plus site workload, screen blank/wake, serial retries, logging and chart refresh. Stop on unmeasured tails or exceeded budgets. |
| [F010](../findings.md#f010) [F052](../findings.md#f052) [F058](../findings.md#f058) | Support lead investigates startup crashes, requires explicit restore results from diagnostics and stages the master replacement before retiring the prior installation. | Repeated launches on a controlled clone, failed restoration and unavailable build inputs must leave a diagnosable, recoverable station. Keep a tested old image and verify retained device settings independently. |

## P1 tool work

### RIE recovery

**Vacuum and process owners · [F046](../findings.md#f046) [F047](../findings.md#f047).** Require current-sample protection and an independently reviewed pressure, isolation, gas and pump operating envelope. Make pump-down failure recovery the first tool change. Then apply the same criteria to both flow checks. Treat foreline protection during process as a separate running requirement. A start permissive or unconditional valve closure cannot settle what a spinning turbo needs.

Reproduce the [three R20 paths](../reviews/R20.md#three-reproduced-paths), including the 49 A/B cells and their 16 Silent overlaps. Observe pressure, valve position, pump status and residual energy across refusal, hold, abort, loss and restart. Require verified isolation or explicit unresolved recovery. The equipment owner must validate the response against exhaust and arm constraints missing from the model. Stop on unverified isolation or exceeded pump limits. Revert the complete behaviour set offline and keep operation inhibited.

### Evaporator recovery

**Cryogenic and motion owners · [F049](../findings.md#f049) [F050](../findings.md#f050).** First require an approved warm permissive on manual and automatic regeneration routes. Separately distinguish stop requested, inferred position, actual standstill and contactor feedback. A parked label cannot release a dependent action without the required evidence.

Repeat cold, stale and contradictory temperature inputs, stuck routing, run-on, lost pulses, power loss and interruption during each transition. Check independent temperature, valve travel, index alignment and motion across the installed load range. Add crucible moves absent from the five matrix behaviours. Stop on unknown routing, residual rotation or unsupported feedback. Disable the affected operation pending a verified configuration. See [R21](../reviews/R21.md#station-evidence-still-owed).

## Qualification decision

Before either tool becomes a candidate, assemble a station-specific evidence packet. The release owner records the exact build, hardware, configuration, permitted use and applicable findings. The equipment owner signs off observations and limits. Quality independently checks the traces and exceptions. Site authority decides whether to start qualification.

- Resolve every applicable Critical issue on the candidate. For each High issue record verified correction, demonstrated non-applicability, or a named, bounded owner decision with compensating evidence, expiry and retest trigger. No exception substitutes for essential control evidence. Unresolved applicability, missing required measures or an unassessed reachable code path blocks the affected use.
- Rerun both tools, including unchanged callers and bench fixtures. Compare every point, named case and reference. Explain changes in X, H, R, S, D and M, missing points and altered denominators. Stop for a new unexplained hazard, unreported loss, false success, unintended output, stale command or regression on the unchanged tool. Keep independent measurements alongside computed classes.
- Publish the delta against the original revision, including site workload, observed maxima, limits, owner decisions, remaining uncertainty and rollback test. Record corrections as pending verification until independently checked. Preserve the original review and human approvals.

## Before wider rollout

**P2 · Release and site owners.** Repeat [R26](../reviews/R26.md#proposed-release-gates) on an isolated replacement host with A and B on different generations. Restore a backup at shift change. Interrupt a staged change, then reverse the executable and configuration together. Retain post-change records, verify revoked access stays revoked and compare B's manifest, settings, policy and history before and after. A rollback that needs a shared data reset fails. Repeat qualification per station and repeat timing after any hardware, workload or platform change.

**Documentation and capacity owners · [F011](../findings.md#f011) [F057](../findings.md#f057).** Replace conflicting status headings with a dated release index and explicit remaining exceptions. Make the trial cost estimate consume the real plan or label the historic sample. Compare both counts against CI before allocating machines. Until then use measured full checks, preserve raw release evidence and keep provisional numbers out of acceptance decisions.

## Recommended changes to the development roadmap

Treat this as a proposed replacement for the sequencing in [ROADMAP.md](../../../ROADMAP.md#later-sketch-order-negotiable). Preserve the dated decisions and historical goal outcomes. The next planning decision is whether to adopt the following order.

| Proposed order | Change to the existing plan | Deliverable before proceeding |
|---|---|---|
| 1. Shared control and recovery | Promote old EtherCAT frames, screen blanking, gauge validity, valve seating and air loss from unplaced topics. Reopen what Stop leaves running for held faults. Include the three initial regressions above. | A per-load failure table distinguishing requested output, retained energy, observed position and unknown state. Demonstrate current-sample decisions, bounded intervention, explicit restart and stable command identity. |
| 2. Trial validity and tool recovery | Correct the independent checks first. Split the planned demo cleanup into recovery fixes and later removal of redundant operations. Add evaporator work in parallel with RIE. | Publish old and new classifications on identical inputs. Resolve gate and roughing recovery, foreline protection, cold routing and standstill evidence. Use a targeted exhaust/backflow model if necessary for a decision. Defer the general gas network until its measurements and regression cases are defined. |
| 3. Simplify RIE, then enforce state definitions | Keep the user's proposed relative order. Decide what constitutes a valid end state now. Enable wider continuous checking after surviving behaviours have truthful completion criteria. | Account for all 280 failing RIE cells, including the 95 orchestration, 48 gas and 17 load-lock cells outside the 120 retained chamber cases. Verify the 42 evaporator failures independently. |
| 4. Station releases and records | Start identity, audit and data integrity work alongside step 1. Complete it before site qualification. Bring forward operational alarms and clear intervention status. | Restore an exact release, identify the effective inputs of a run, expose gaps at handover and enforce station-local authority. Qualify alarm acknowledgement separately from fault clearance. |
| 5. Second station and editors | Require two-station evidence before expanding whole-tool editing or continuous recording. | Editor stages an offline candidate with no live I/O. Validate references, conversion, interruption and reversal. Specify retention and resource budgets before adding trends, compression or deletion. |
| 6. Conditional extensions | Decide service continuity before selecting transport. Separate client work from CLI, remote access and agents. | Demonstrate a single output owner through lost and restarted clients. Resolve D58 independently before any agent action. Treat remote control and orchestration as separate reviews. |

### Decisions inside the planned RIE cleanup

- **Keep the load lock in scope.** Retain independent pump and vent tests while the equipment owner settles its operating sequence. Preserve run_recipe coverage. Retire prepare only after its callers and failure paths have replacements. Keep shut_down only with a defined, observed load-lock end condition.
- **Remove gas-only entry points last.** First demonstrate equivalent process cleanup on success, refusal, hold, abort and lost feedback. Inventory every reference to argon_oxygen and gas_off. Reject unmapped saved requests explicitly. Do not silently redirect an old request to a new behaviour.
- **Keep separate gas checks initially.** Merge them only if a typed recipe choice preserves instrument identity, units, limits, permissions and results for each gas. Decide purge, vent prerequisites, switch availability and air-return policy from the installed gas system. Never infer a missing switch from a preferred file shape.
- **Define state semantics before enforcement.** For each state specify whether it records a milestone or asserts a current condition, which readings justify it, when evidence expires, and what happens to dependent work. Compare in observation-only mode first. Investigate disagreements before allowing the definition to affect sequencing.

### Keep complete fault timing for release

Recounted from both approved point strings at the baseline. For each behaviour/fault pair, select the named points and count the cell once if any selected class fails. Count H separately. The first and last point names were checked as before and after. This is a subset comparison of the same outcomes, not a fresh simulation.

| Injection set | Point trials | Failing cells seen, RIE + evaporator | H cells seen | Known failing cells missed |
|---|---:|---:|---:|---:|
| Before only | 1,958 | 185 + 11 = 196 | 8 | 126 |
| Before and after | 3,916 | 205 + 35 = 240 | 9 | 82 |
| Every current point | 46,518 | 280 + 42 = 322 | 17 | 0 |

Use the short set for developer feedback only. The two-endpoint shortcut misses eight detected hazards. Preserve middle, late and post-completion injections, add recovery and compounded faults, and repeat the comparison after cleanup. A change from S to H improves detection while leaving a hazard. A change from R to D still requires independent rest evidence. Compare macOS and Linux classes and bytes separately before extending release authority beyond the verified platform.

## P3 conditional work

- **Service and client.** Run the [R27 comparison](../reviews/R27.md#cost-and-disproof) if UI loss must leave control operating. An integrated process remains the simpler development baseline. Defer new writers, pop-outs with independent authority and agent execution until reconnect, revocation, audit and supervised handover are demonstrated.
- **New equipment and simulated tools.** Treat a bias interlock as its own typed measurement with invalid-signal handling. Revisit Q6 for terminals requiring distributed clocks. Defer MFC purge, chiller, e-beam, deposition and additional process tools until each has reviewed failure, supervision and model assumptions. Resolve D178 before defining chiller stop behaviour.
- **Presentation.** Prioritise unambiguous Start, Abort, effective mode, stale data and unverified rest. Schedule Datalog alignment, decorative layout connections and visual refinements independently when they do not displace recovery work.

The first planning review should name owners for the six Critical findings, decide the required response to loss of supervision on each tool and approve the conditions for collecting physical evidence. Reassess on a new revision after those changes. This document records no acceptance of residual risk.
