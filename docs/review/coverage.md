# Coverage and reconciliation

[Files](files.csv) covers all 523 tracked paths at the baseline, including 302 Rust files. [Acceptance](acceptance-matrix.md) covers the other two registers. These are frozen inventories. Keep new revisions in a separate delta list in the relevant review.

## File review

Filter by lead review. The lead is a starting assignment, and can be reassigned with a note. It owns the whole file, including inline tests, examples, conditional compilation and error paths. Other reviews should append evidence for the paths they cross. R23 reconciles all Rust files even where another review led. Use repository-relative paths and stable finding IDs.

- **Pending** — untouched.
- **Partial** — identify reviewed sections and remaining symbols or features.
- **Reviewed** — all hand-written content examined. Cite a brief and evidence section, including test limitations. A build alone cannot close a file.
- **Verified artifact** — for generated outputs and approvals, trace inputs, generator, authenticity of the recorded baseline and check result. Preserve approvals.
- **Gap** — record reason, impact, owner and next action. Report gaps separately from completed coverage.

For comparable files, a single evidence section may enumerate all paths and distinctions. At each phase boundary count statuses by kind, check for duplicate or missing paths and chase evidence references. Keep unexamined hand-written content visible in the final assessment.

## Cross-cutting checks

Each lead should replace Pending with links to dated evidence. A file disposition alone cannot close these traces.

| Lead | Trace or population | Evidence |
|---|---|---|
| R03 | Manual valve request through application, gateway, cycle, I/O, feedback, display and outcome | [Valve trace and simulator controls](reviews/R03.md) |
| R04 | Commands, snapshots, tree load and return, outcomes, events and recording under saturation | [Critical path and congestion](reviews/R04.md) |
| R05 | Every catalogue entry through binding and conversion, including serial and curve data | [Catalogue and binding](reviews/R05.md) |
| R06 | Each kind below through construction, state, command, output, feedback, fault, recovery and tests | [Kind tables and diagnostics](reviews/R06.md) |
| R07 | Manual, behaviour and maintenance paths through refusal, trip and override | [Precedence and gate ordering](reviews/R07.md) |
| R08 | Normal shutdown, panic, signal, stalled UI, bus loss, restart and retained registers | [Failure matrix](reviews/R08.md) |
| R09 | All registry actions, levels, overrides, audit and D227 gateway handoff | [Matrix and timeline](reviews/R09.md), [eviction and handoff](reviews/phase-c-checks.md) |
| R11 | Recipe start through sequencing, hold, retry, abort, Halt and All off | [Start and edits](reviews/R12.md), [scheduling](reviews/R10.md), [interruption and cleanup](reviews/R11.md) |
| R13 | Two station identities through configuration, updates, downgrade and recovery | [Ownership and rollback](reviews/R13.md) |
| R14 | Acquisition through run file, interrupted run, calculated result and display | [Loss and recovery](reviews/R14.md) |
| R17 | All bench variants and shared bus files, plus test-two-systems in R13 | [Fixture matrix](reviews/R17.md) |
| R19 | Both tools from no-fault reference through injection, judgement, replay and known failures | [Partial](reviews/R19.md) |
| R22 | Historical versus current evidence for macOS, Linux, IgH target and physical observations | [Partial](reviews/R22.md) |
| R27 | All six production walkthroughs in the plan and disposition of each architectural alternative | [R27 comparison](reviews/R27.md#same-scenarios-for-three-candidates) |

## Device checklist for R06

Use the [device index](../devices/README.md) and authored assumptions. Link each row to an individual assessment. Mark absent model or physical evidence explicitly.

| Kind | Evidence | Remaining uncertainty |
|---|---|---|
| [contactor](../devices/contactor.md) | [R06](reviews/R06.md#contactor) | Auxiliary feedback |
| [cryo_pump](../devices/cryo_pump.md) | [R06](reviews/R06.md#cryo-pump) | Curve selection |
| [gauge](../devices/gauge.md) | [R06](reviews/R06.md#gauge) | Electrical zero |
| [geneva_indexer](../devices/geneva_indexer.md) | [R06](reviews/R06.md#geneva-indexer) | Index and coast |
| [mfc](../devices/mfc.md) | [R06](reviews/R06.md#mfc) | Retry deadline |
| [rf_generator](../devices/rf_generator.md) | [R06](reviews/R06.md#rf-generator) | Independent inhibit |
| [rf_match](../devices/rf_match.md) | [R06](reviews/R06.md#rf-match) | Unmeasured hold |
| [rotation_drive](../devices/rotation_drive.md) | [R06](reviews/R06.md#rotation-drive) | Pulse loss |
| [temperature_controller](../devices/temperature_controller.md) | [R06](reviews/R06.md#temperature-controller) | Scale and retention |
| [throttle_valve](../devices/throttle_valve.md) | [R06](reviews/R06.md#throttle-valve) | Opposite limit |
| [turbo_pump](../devices/turbo_pump.md) | [R06](reviews/R06.md#turbo-pump) | Residual rotation |
| [two_position](../devices/two_position.md) | [R06](reviews/R06.md#two-position) | Travel inference |
| [valve](../devices/valve.md) | [R06](reviews/R06.md#valve) | Rest polarity |

## Phase A and B checkpoint, 2026-12-31

Cumulative at `54914ed`. No inventory delta. All R01 lead files examined. Partial entries cover the named sections in R02–R08 only. Remaining functions, inline tests, alternate features and uncited document sections stay open with the file lead. Trial comparison alone leaves approval provenance and model validity open.

| Kind | Reviewed | Partial | Pending |
|---|---:|---:|---:|
| Rust | 4 | 56 | 242 |
| approval | 0 | 2 | 0 |
| data | 0 | 21 | 98 |
| document | 0 | 28 | 6 |
| generated | 0 | 6 | 28 |
| support | 31 | 0 | 1 |
| Total | 35 | 113 | 375 |

Historical criteria at handoff include 291 Unknown, 34 Met, 11 Open, 7 Accepted exception.

Current criteria at handoff include 322 Unverified, 13 Partial, 3 Supported, 5 Contradicted.

Decision dispositions at handoff include 195 Retained, 23 Challenged, 7 Superseded, 2 Unresolved.

These are evidence counts. Retained decisions remain working assumptions. R02 and the technical leads owe individual confirmation where evidence is incomplete. R23 should reconcile remaining Rust sections. R22 and R26 own platform and artifact gaps.

## Phase C checkpoint, 2026-12-31

Cumulative at `54914ed`. All 523 paths reconciled. Phase C touched 49 inventory paths. Partial means the named evidence covers only the traced sections. Remaining symbols, tests, conditional features and interfaces stay with the file lead. In particular R09 still owes exhaustive UI and administration coverage, R10–R11 every authored branch, and R12 persistence and recovery across revisions.

| Kind | Reviewed | Partial | Pending |
|---|---:|---:|---:|
| Rust | 4 | 87 | 211 |
| approval | 0 | 2 | 0 |
| data | 0 | 24 | 95 |
| document | 0 | 28 | 6 |
| generated | 0 | 6 | 28 |
| support | 31 | 0 | 1 |
| Total | 35 | 147 | 341 |

Current criteria at handoff include 264 Unverified, 60 Partial, 13 Supported, 6 Contradicted.

Decision dispositions at handoff include 191 Retained, 27 Challenged, 7 Superseded, 2 Unresolved.

Historical dispositions unchanged. See [Phase C evidence](reviews/phase-c-checks.md). R13 should begin by comparing the intended station manifest with executed and recorded revisions.

## Phase D checkpoint, 2026-12-31

Cumulative at `54914ed`. Reconciled 523 tracked paths. Added evidence on 81 paths. Partial covers only the sections or fixture properties named in R13–R17. Inline tests, conditional paths and unexamined symbols remain open for R23. Executing a fixture alone does not close its source coverage.

| Kind | Reviewed | Partial | Pending |
|---|---:|---:|---:|
| Rust | 4 | 119 | 179 |
| approval | 0 | 2 | 0 |
| data | 0 | 57 | 62 |
| document | 0 | 28 | 6 |
| generated | 0 | 6 | 28 |
| support | 31 | 0 | 1 |
| Total | 35 | 212 | 276 |

Current criteria include 217 Unverified, 100 Partial, 18 Supported, 8 Contradicted.

Decisions include 184 Retained, 34 Challenged, 7 Superseded, 2 Unresolved.

Historical criteria unchanged. [Checks and probes](reviews/phase-d-checks.md). R18 should challenge the simulated feedback used to support the fixture matrix. R22 still owes physical comparison.
## Phase E checkpoint, 2027-01-01

| Kind | Reviewed | Partial | Pending |
|---|---:|---:|---:|
| Rust | 4 | 149 | 149 |
| approval | 0 | 2 | 0 |
| data | 0 | 64 | 55 |
| document | 0 | 28 | 6 |
| generated | 0 | 6 | 28 |
| support | 31 | 0 | 1 |
| Total | 35 | 249 | 239 |

Current criteria include 180 Unverified, 133 Partial, 22 Supported, 8 Contradicted.

Decisions include 180 Retained, 38 Challenged, 7 Superseded, 2 Unresolved.

Historical criteria unchanged. [Reproduction notes](reviews/phase-e-checks.md) and [test inventory](reviews/phase-e-tests.csv). Scanning or running tests alone earns no file review credit. Physical confirmation, deployment identity and external enforcement remain open. R23 should reconcile outstanding Rust paths.
## Phase F checkpoint, 2027-01-01

Cumulative at 54914ed. [Rust inventory](reviews/phase-f-scan.csv) covers 302 paths. Counting source patterns and running tests alone earns no review credit. R26 artifact credit covers the input-to-output check only. The following gaps replace Pending where no substantive examination was recorded.

| Kind | Reviewed | Partial | Gap |
|---|---:|---:|---:|
| Rust | 4 | 159 | 139 |
| approval | 0 | 2 | 0 |
| data | 0 | 64 | 55 |
| document | 0 | 34 | 0 |
| generated | 0 | 34 | 0 |
| support | 31 | 1 | 0 |
| Total | 35 | 294 | 194 |

Current criteria include 172 Unverified, 141 Partial, 22 Supported, 8 Contradicted.

Decisions include 180 Retained, 38 Challenged, 7 Superseded, 2 Unresolved.

Historical criteria unchanged. [Checks](reviews/phase-f-checks.md) and [decision proposal](reviews/R27.md). Each Gap retains the original lead in files.csv. For Rust, the lead and crate owner must inspect unexamined functions, feature branches and assertions against the brief. For data, the tool owner must compare authored values and scenarios with intended behaviour and installed configuration. Unexamined paths can hide untested failure modes. Partial rows cover only named evidence, with remaining content subject to the same follow-up. Reopen on a pinned revision before claiming exhaustive review. Phase G should carry these limitations into the assessment.
