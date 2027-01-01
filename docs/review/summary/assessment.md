# Production assessment

**Hold production deployment of both tool configurations.** Continue restricted evaluation in isolated simulation with disposable data. The first release decision is whether each station can keep control of its outputs through an interruption, reject stale work and demonstrate its final physical state. The evidence at this revision does not establish those properties.

[Prioritised remediation](remediation-roadmap.md) · [Findings and evidence](../findings.md) · [Review scope](../plan.md) · [Coverage](../coverage.md#phase-f-checkpoint-2027-01-01)

Codex · 2027-01-01 UTC · `54914ed667a4065efd9dc37cbcbb5ab0e56aa2ac` · R01–R27. This assessment includes D227, after the 0.23.0 release. Phase G reconciles existing source, simulator and historical bench evidence. No new physical tests, installation approvals or risk acceptances. Roles below are proposed accountable owners.

## Decision by use

Assume one local controller and one physical tool per station, with independently versioned equipment, configuration and records. A and B are planning examples from the review, not identified installations. Replace these rows with actual site IDs and signed limits before commissioning. No fleet controller, remote operation, unattended operation, agent actuation or personnel protection claim is covered.

| Configuration and intended use | Decision | Decisive evidence and condition for reconsideration | Decision owner |
|---|---|---|---|
| RIE demo, offline development | **Restricted evaluation** | Fixed inputs, simulator only, separate data root. Reproduce and compare raw observations in [R20](../reviews/R20.md). A passing class alone cannot establish isolation. | RIE development lead |
| Evaporator demo, offline development | **Restricted evaluation** | Same isolation. Compare pressure, contactor indication, index sensors and simulated speed separately in [R21](../reviews/R21.md). No physical beam or standstill inference. | Evaporator development lead |
| A, proposed RIE production station | **Hold** | Shared controls below plus [RIE recovery](remediation-roadmap.md#rie-recovery). Resolve gate admission, failed isolation and backing loss. Demonstrate the response with this pump, plumbing, sensors and terminal settings. | Site commissioning authority with vacuum and controls leads |
| B, proposed evaporator production station | **Hold** | Shared controls plus [evaporator recovery](remediation-roadmap.md#evaporator-recovery). Resolve cold regeneration, pressure validity and false parking. Require independent motion and isolation observations. | Site commissioning authority with cryogenic and motion leads |
| B as a second copy of A, or replacement of either station | **Hold** | Repeat the applicable physical gate. Also show [station isolation and rollback](remediation-roadmap.md#before-wider-rollout) with divergent settings, retained device parameters and a restored history. Identical tool names do not establish interchangeability. | Site change authority and release owner |

No configuration is a candidate for site qualification today. A separately authorised, instrumented bench investigation under the site's procedures is a means of gathering missing evidence. It is outside the simulation recommendation. Independent personnel protection remains a site responsibility.

## Why the holds stand

| Evidence boundary | What failed or remains unknown | Required response |
|---|---|---|
| Output path, historical hardware | [F007](../findings.md#f007) records a relay pulse on reconnect. The controller can show off after a transient. [F009](../findings.md#f009) records an EL3314 dropout on a specific rail. Neither observation establishes incidence on a new station. | [Output recovery](remediation-roadmap.md#output-recovery) on the actual hardware combination. |
| Common controller, exercised in simulation | A new high or invalid pressure sample did not prevent gate opening in the RIE order ([F024](../findings.md#f024)). A queued start for observe executed argon_only after deletion in the two-system fixture ([F033](../findings.md#f033)). | [Current input decisions](remediation-roadmap.md#current-input-decisions) and [configuration identity](remediation-roadmap.md#configuration-identity). Reordering a particular file cannot close the shared issue. |
| Intervention and authority | Ordinary work can deny All off, and a logout can leave an override active. A replacement machine can start with different permissions. | [Intervention and sessions](remediation-roadmap.md#intervention-and-sessions). Define supervision loss and non-revocable work per operation. |
| RIE sequence and physical assumptions | Failed pump-down can leave a path open ([F046](../findings.md#f046)). Simulated backing loss exceeded the foreline limit for 32.35 s despite process abort ([F047](../findings.md#f047)). Exhaust behaviour is incomplete in the model. | [RIE recovery](remediation-roadmap.md#rie-recovery). Equipment owner must settle competing isolation and running-pump requirements. |
| Evaporator sequence and physical assumptions | Manual Regen opened at a simulated 15 K. A successful park and passing D verdict coexisted with about 7.5 rpm of simulated rotation ([F049](../findings.md#f049), [F050](../findings.md#f050)). The model does not couple speed to contactor power. | [Evaporator recovery](remediation-roadmap.md#evaporator-recovery). Establish actual warm permissives and verified standstill. No claim of physical motion after isolation. |
| Production records and policy | A rejected setting can appear in a run header. Two starts can share a logged identifier. Overflow can remove the first sample while reporting zero loss. Site tolerances for missing data and downtime are unknown. | [Evidence integrity](remediation-roadmap.md#evidence-integrity). Record the effective generation and distinguish incomplete evidence from a valid process result. |
| Model and release evidence | Switch inference, excused rest failures, reference timing and approval provenance limit what a green job supports. No matched installed performance envelope for this release. | [Verification and release](remediation-roadmap.md#verification-and-release) before relying on results for either tool. |

### What the positive evidence supports

The strongest case for proceeding is repeatability. The [Linux check](../reviews/phase-e-checks.md) matched the approved classes and documents. Six paired recipe paths matched across 129,333 simulated cycles between revisions. The [offline staging exercise](../reviews/R26.md#staging-and-reversal) changed one sheet row and restored A without changing B's copies. These results support continued regression work. The same comparison can preserve a known defect. The file exercise omitted live overrides, installed binaries and retained device settings.

| Tool | Point trials | Behaviour/fault cells | Detected hazard H | Detected away from rest R | Silent S | Total failing cells |
|---|---:|---:|---:|---:|---:|---:|
| RIE | 38,269 | 1,393 | 15 | 164 | 101 | 280 |
| Evaporator | 8,249 | 565 | 2 | 1 | 39 | 42 |
| Combined | 46,518 | 1,958 | 17 | 165 | 140 | 322 |

A cell takes the worst class across injection points. Both tools had zero X hangs. Two named Silent cases and four Silent no-fault references are separate. The [322-cell ledger](../reviews/phase-e-cells.csv) records inferred causes. These are neither independent incidents nor estimates of field probability. A D pass can still hide residual motion or an open valve. Phase G corrected the H column label in the Phase E summary against the [RIE](../../trials/rie.md#what-was-run) and [evaporator](../../trials/evaporator.md#what-was-run) reports. Counts and approvals are unchanged.

[R25](../reviews/R25.md) measured 7.75 to 11.97 µs median task time per simulated cycle when increasing from 19 to 83 devices at 422 signals. A separate 60 s ordinary Linux bench simulation had zero overruns but 73 wakes above 200 µs and an 8,132 µs maximum. Neither workload establishes a production deadline. At 30 columns and 100 Hz the result buffer lasts about 42 minutes. It does not cap file growth. No shift-length combined-load or installed recovery guarantee follows.

## Architecture and the six production tests

Keep one local cycle owner per tool. Preserve fixed-size cyclic data, typed device transitions, offline configuration resolution, independent simulator observations and nonblocking handoff. The [independent design](../reviews/R03.md#independent-design-proposal) requires explicit authority and revision at execution. Today the application hosts control, the gateway can be held by a frame, and request, state and durable record can disagree. [R27](../reviews/R27.md) compares three designs.

Start with the integrated process in development. Move deadlines, revocation and outcome ownership outside frame callbacks. The strongest objection is that GUI process death still ends control. If a tool requires continued control across that failure, reject the integrated production option and qualify a local service with exclusive ownership, client expiry, reconnect and deduplication tests. A separate job runner fits bounded offline checks but adds another recovery path for interactive use. Defer transport Q4 until continuity is decided. Revisit distributed clocks Q6 against terminal requirements.

| Walkthrough | Current conclusion | Evidence required to change it |
|---|---|---|
| Commission B using A's files | Parsing cannot establish wiring, scaling or ownership. | Reject mismatched identity before admission. Independently reconcile every channel on B. |
| UI stalls, session expires, recorder falls behind | D227 helps between frames. A held frame and saturated queues still matter. | Under combined load, show bounded intervention, timely revocation and explicit gaps through restart. |
| Feedback fails, bus drops, station restarts | A stopped tree and off command leave physical state uncertain. | Capture demand, terminal and independent load feedback through loss and reconnect. Require deliberate re-enable. |
| Roll out one change on A | File-level reversal succeeded. Live settings and queued work can diverge. | Show old-or-new activation under interruption, stale request refusal and unchanged B history. |
| Restore from backup at handover | Authority, records and hardware can each have different ages. | Restore a matched generation without reviving revoked access or overwriting newer evidence. Reconcile incomplete work. |
| Add an unfamiliar third tool | [R23](../reviews/R23.md) traces at least eight device decisions. Existing assumptions propagate across tools. | Demonstrate explicit units, failure semantics and independent measurements, then rerun both original tools unchanged. |

### Who supplies missing limits

Before a qualification candidate is nominated, the site owner must identify the station, installed versions, intended operations, independent protections and staffing. Equipment owners must specify valid sensor ranges, feedback age, transition deadlines, permissible residual states and restart conditions. Platform engineering must agree maximum load, wake and intervention budgets, required uptime and gain or loss of supervision. Quality and operations must define allowable data loss, retention, restore time, supported rollback versions and approval authority. Require a measured pass against each agreed limit or a documented exclusion that cannot be enabled. A blank limit keeps the corresponding operation on hold.

## Reconciliation and residual uncertainty

| Register | Reconciled disposition |
|---|---|
| [Files](../files.csv), 523 | 35 reviewed, 294 partial, 194 gaps. The gaps are 139 Rust and 55 data files. All 302 Rust paths were inventoried. A scan or passing test gives no full-file credit. |
| [Criteria](../criteria.csv), 343 | Current 22 supported, 141 partial, 8 contradicted, 172 unverified. Historical 34 met, 7 accepted exceptions, 11 open, 291 unknown. Historical exceptions do not transfer to production. |
| [Decisions](../decisions.csv), 227 | 180 retained, 38 challenged, 7 superseded, 2 unresolved. D58 concerns agents and D178 chiller behaviour. Both remain open. |
| [Reviews](../progress.md), 27 | All reviewed with gaps. No claim of exhaustive source review. |
| [Findings](../findings.md), 58 | All open. Six Critical, 31 High, 17 Medium, four Low. 57 confirmed in the cited evidence domain. F006 is unverified pending external merge-rule evidence. |

Eight contradictions remain linked to their original claims. G05-07 concerns session expiry, G06-03 pressure freshness, G06-07 and G08-07 override release, G12-02 run identity, G13-03 effective settings, G14-18 layout conversion and G19-04 reconnect. See the [acceptance matrix](../acceptance-matrix.md).

The roadmap assigns each finding once. F013 and F026 share an override consequence but require separate revocation and pending-history fixes. F024 concerns device ordering and F029 tool ordering. F043 concerns scoring while F046 and F050 concern behaviour. F036, F037 and F055 cover reading, persistence and acquisition respectively. These distinctions prevent a single green test from closing adjacent issues. No duplicate IDs or missing local evidence links were found in reconciliation. Direct evidence for every historical statement, external enforcement and current hardware remains incomplete.

**Change the hold only for a named, retested generation.** Resolve every applicable Critical issue. Require an explicit owner disposition and independent evidence for each High issue, remaining applicability gap and required limit. Preserve this baseline and publish a delta assessment with the [release gates](remediation-roadmap.md#qualification-decision). Site owners retain the deployment decision.
