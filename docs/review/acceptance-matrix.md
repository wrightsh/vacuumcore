# Acceptance matrix

[Criteria register](criteria.csv) · [Decision register](decisions.csv) · [Review list](progress.md)

R02 owns reconciliation. Each row below links to the original acceptance section. The first review listed leads the technical follow-up. Use additional reviews for cross-cutting claims such as timing (R04 and R25), shutdown (R08) and hardware observations (R22).

| Goal | Acceptance section | Items | Reviews |
|---|---|---:|---|
| 1 | [digital io](../../docs/goals/goal-01-digital-io.md#acceptance-criteria) | 9 | R05, R17 |
| 2 | [analog io and catalogue](../../docs/goals/goal-02-analog-io-and-catalogue.md#acceptance-criteria) | 13 | R05, R13 |
| 3 | [device state machines](../../docs/goals/goal-03-device-state-machines.md#acceptance-criteria) | 12 | R06 |
| 4 | [operator application](../../docs/goals/goal-04-operator-application.md#acceptance-criteria) | 14 | R15, R16 |
| 5 | [access levels and command log](../../docs/goals/goal-05-access-levels-and-command-log.md#acceptance-criteria) | 13 | R09, R24 |
| 6 | [software interlocks](../../docs/goals/goal-06-software-interlocks.md#acceptance-criteria) | 10 | R07 |
| 7 | [behavior trees](../../docs/goals/goal-07-behavior-trees.md#acceptance-criteria) | 15 | R10 |
| 8 | [interlock trips](../../docs/goals/goal-08-interlock-trips.md#acceptance-criteria) | 12 | R07, R11 |
| 9 | [recipe editor](../../docs/goals/goal-09-recipe-editor.md#acceptance-criteria) | 13 | R12, R16 |
| 10 | [run screen](../../docs/goals/goal-10-run-screen.md#acceptance-criteria) | 14 | R15, R09 |
| 11 | [abort hold retry](../../docs/goals/goal-11-abort-hold-retry.md#acceptance-criteria) | 20 | R11 |
| 12 | [process data](../../docs/goals/goal-12-process-data.md#acceptance-criteria) | 26 | R14 |
| 13 | [system settings and check results](../../docs/goals/goal-13-system-settings-and-check-results.md#acceptance-criteria) | 21 | R12, R14 |
| 14 | [editors](../../docs/goals/goal-14-editors.md#acceptance-criteria) | 23 | R16 |
| 15 | [tool folders and files](../../docs/goals/goal-15-tool-folders-and-files.md#acceptance-criteria) | 17 | R13 |
| 16 | [device documents](../../docs/goals/goal-16-device-documents.md#acceptance-criteria) | 18 | R26, R06 |
| 17 | [serial instruments](../../docs/goals/goal-17-serial-instruments.md#acceptance-criteria) | 18 | R05, R06 |
| 18 | [simulated plant and faults](../../docs/goals/goal-18-simulated-plant-and-faults.md#acceptance-criteria) | 13 | R18 |
| 19 | [rf auto match](../../docs/goals/goal-19-rf-auto-match.md#acceptance-criteria) | 10 | R06, R18 |
| 20 | [simulated plasma](../../docs/goals/goal-20-simulated-plasma.md#acceptance-criteria) | 6 | R18, R20 |
| 21 | [evaporator devices](../../docs/goals/goal-21-evaporator-devices.md#acceptance-criteria) | 11 | R21, R06 |
| 22 | [simulator window](../../docs/goals/goal-22-simulator-window.md#acceptance-criteria) | 16 | R18, R15 |
| 23 | [trials](../../docs/goals/goal-23-trials.md#acceptance-criteria) | 19 | R19, R20, R21 |

## How to assess the 343 items

Each ID identifies one top-level bullet or one Goal 21 table row at the baseline. Read the surrounding headings, qualifications, step results and risks. Split compound requirements into suffixed IDs in the evidence record and use the least supported outcome for the parent. Preserve the original rows and reference line numbers.

- Historical disposition — Met, Accepted exception, Open, Superseded or Unknown. Cite the original evidence and later decision. A completion label alone is insufficient.
- Current assessment — Supported, Partial, Contradicted, Unverified or Out of scope with reason. Cite implementation, checks, tool and environment. Distinguish evidence for this revision from production applicability.
- Decisions — reconcile D1–D227 as Retained, Superseded, Challenged or Unresolved. Link the successor when known, the responsible review and rationale. Keep Q4 and Q6 visible in R27 and R05 respectively. A review proposal does not change the decision log.

Start with the timing exceptions in D50 and D88, the evolution of timing comparisons in D165 and D216, the two accepted CI exceptions in Goal 23 step 23.12 and the change in D227 after release. Reconcile old configuration paths against Goal 15. Track new production needs separately in R02 so historical feature commitments retain their original meaning.

## Phase F evidence boundary

[R24](reviews/R24.md) addresses Goal 5 session and policy limits. [R25](reviews/R25.md) covers the Goal 12 recorder and timing evidence across goals. [R26](reviews/R26.md) checks Goal 16 output and rollback. [R27](reviews/R27.md) proposes sequencing changes. Historical dispositions stand. See the [coverage checkpoint](coverage.md#phase-f-checkpoint-2027-01-01) for current evidence and unresolved items.
