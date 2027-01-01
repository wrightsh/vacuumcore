# VacuumCore production review

Can a team deploy, operate, maintain and recover several differently configured tools with this design? Which claims can we support today, on which systems, and what must change before deployment?

Start with the [production assessment](summary/assessment.md), [prioritised remediation roadmap](summary/remediation-roadmap.md) and [recommended development sequence](summary/remediation-roadmap.md#recommended-changes-to-the-development-roadmap). The review maps 58 open findings to proposed owners and verification gates. Restricted evaluation is limited to isolated simulation.

**R01–R27 reviewed with gaps. Hold affected deployments.** A [queued start executed a different behaviour after deletion](findings.md#f033) in simulation. The [recorded reconnect pulse](findings.md#f007) and [simulated gate opening on high or invalid pressure](findings.md#f024) are critical. [Logout can leave an override active](findings.md#f013). No tool has been qualified by this review.

Consult the [findings register](findings.md), [Linux build evidence](reviews/R01.md#build-checks-and-conclusion) and [session log](progress.md). See the [Phase C checks](reviews/phase-c-checks.md) and [settings race](reviews/R12.md#negative-cases-and-controls). Phase G is complete for this baseline.

**Phase F** added [seven findings](findings.md#r23-records), including [unreported row loss](findings.md#f055). See the [Linux checks](reviews/phase-f-checks.md), [release and recovery checklist](reviews/R26.md), [three architecture options](reviews/R27.md) and [coverage limits](coverage.md#phase-f-checkpoint-2027-01-01).

**Phase E** added [ten findings](findings.md#r18-records). Simulation showed [failed isolation](findings.md#f046), [high foreline pressure after abort](findings.md#f047) and [continued rotation after successful parking](findings.md#f050). The [Linux checks](reviews/phase-e-checks.md) reproduced the approved results, including [322 failing cells](reviews/phase-e-cells.csv). See the [verification priorities](reviews/R22.md#ranked-evidence-plan).

**Phase D** added [eight findings](findings.md#r13-records) and [seven reproducible checks](reviews/phase-d-checks.md). The [split save](reviews/R13.md#interrupted-update-and-rollback), [ambiguous run history](reviews/R14.md#restart-collision) and [inherited layout draft](reviews/R16.md) affect commissioning, records and shift handover. See the [bench matrix](reviews/R17.md#fixture-matrix) for limits by load.

The reference is [VacuumCore](../../README.md) at `54914ed667a4065efd9dc37cbcbb5ab0e56aa2ac` on main, two commits after v0.23.0. This includes D227 on command logging while the window is idle. The baseline covers tracked content at that commit. External station state, deployed binaries and hardware revisions need separate identification.

## How to use this directory

1. Read [the plan](plan.md), [method](methodology.md), [contributor rules](../../AGENTS.md) and [current roadmap](../../ROADMAP.md). Consult the applicable goal, [architecture](../architecture.md) and [decisions](../decisions.md) at the baseline.
2. Pick up the next review from [the session log](progress.md). Each brief has starting points, questions and an expected result. Append evidence using the [review template](templates/review.md).
3. Update [coverage](coverage.md), the [file inventory](files.csv), [acceptance matrix](acceptance-matrix.md) and [findings](findings.md) as work proceeds. Link evidence once and reference it elsewhere.
4. At each phase boundary, reconcile gaps. Finish with the [assessment](summary/assessment.md) and [remediation roadmap](summary/remediation-roadmap.md).

The review is read-only with respect to the product. Work in this directory. Keep diagnostic experiments separate and reproducible. Leave historical decisions, generated documents and approvals intact. Report urgent concerns immediately.
