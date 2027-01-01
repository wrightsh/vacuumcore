# Review progress

**Phase G complete for 54914ed.** [Production assessment](summary/assessment.md) · [Remediation roadmap](summary/remediation-roadmap.md) · [Development recommendations](summary/remediation-roadmap.md#recommended-changes-to-the-development-roadmap). Next decision for the site and engineering owners is to agree on supervision loss, name the Critical finding owners and set the evidence requirements for each station.

Use Pending, Active, Blocked, Reviewed or Reviewed with gaps. A blocked review needs a reason and a next action. Link evidence in the brief. A reviewed brief can still have open findings.

| Review | Phase | Subject | Status |
|---|---|---|---|
| [R01](reviews/R01.md) | A | Repository and builds | Reviewed with gaps |
| [R02](reviews/R02.md) | A | Requirements and exceptions | Reviewed with gaps |
| [R03](reviews/R03.md) | A | Architecture from first principles | Reviewed with gaps |
| [R04](reviews/R04.md) | B | Real-time execution | Reviewed with gaps |
| [R05](reviews/R05.md) | B | Physical and serial I/O | Reviewed with gaps |
| [R06](reviews/R06.md) | B | Device state machines | Reviewed with gaps |
| [R07](reviews/R07.md) | B | Interlocks and trips | Reviewed with gaps |
| [R08](reviews/R08.md) | B | Shutdown and recovery | Reviewed with gaps |
| [R09](reviews/R09.md) | C | Command authority and audit | Reviewed with gaps |
| [R10](reviews/R10.md) | C | Behaviour execution | Reviewed with gaps |
| [R11](reviews/R11.md) | C | Abort, hold and retry | Reviewed with gaps |
| [R12](reviews/R12.md) | C | Recipes and settings | Reviewed with gaps |
| [R13](reviews/R13.md) | D | Tool identity and persistence | Reviewed with gaps |
| [R14](reviews/R14.md) | D | Records and results | Reviewed with gaps |
| [R15](reviews/R15.md) | D | Operator interaction | Reviewed with gaps |
| [R16](reviews/R16.md) | D | Editors and themes | Reviewed with gaps |
| [R17](reviews/R17.md) | D | Bench and maintenance | Reviewed with gaps |
| [R18](reviews/R18.md) | E | Simulator fidelity | Reviewed with gaps |
| [R19](reviews/R19.md) | E | Trial validity | Reviewed with gaps |
| [R20](reviews/R20.md) | E | RIE assessment | Reviewed with gaps |
| [R21](reviews/R21.md) | E | Evaporator assessment | Reviewed with gaps |
| [R22](reviews/R22.md) | E | Verification strategy | Reviewed with gaps |
| [R23](reviews/R23.md) | F | Rust quality and simplicity | Reviewed with gaps |
| [R24](reviews/R24.md) | F | Defensive security | Reviewed with gaps |
| [R25](reviews/R25.md) | F | Capacity and endurance | Reviewed with gaps |
| [R26](reviews/R26.md) | F | Documentation and releases | Reviewed with gaps |
| [R27](reviews/R27.md) | F | Architecture and roadmap | Reviewed with gaps |

## Session log

| Date and reviewer | Review and scope completed | Evidence and findings | Next action or blocker |
|---|---|---|---|
| 2026-12-31 Codex | [R01](reviews/R01.md) Inventory, locked builds, CI and trials | F001–F006 | Obtain macOS and required-check evidence |
| 2026-12-31 Codex | [R02](reviews/R02.md) Goals, exceptions and deployment needs | F007–F012 | Reconcile individual unknowns and physical evidence |
| 2026-12-31 Codex | [R03](reviews/R03.md) Independent architecture, valve trace and simulation | F013–F015 | R09 and R27 authority and worker contracts |
| 2026-12-31 Codex | [R04](reviews/R04.md) Cycle and queue limits, deterministic probes | F016–F017 | R25 measure worst case and verify reporting |
| 2026-12-31 Codex | [R05](reviews/R05.md) Signal families, exchange and heater | F018–F020 | R17 and R22 installed measurements |
| 2026-12-31 Codex | [R06](reviews/R06.md) Thirteen device tables and four diagnostics | F021–F023 | R10 and R11 verify retry sources |
| 2026-12-31 Codex | [R07](reviews/R07.md) Precedence, override and gate ordering | F024, F013 | Hold affected deployments, recheck current-sample admission |
| 2026-12-31 Codex | [R08](reviews/R08.md) Shutdown and recovery matrix | F025, F007 | R09, R14 and R17 reconcile state and evidence |
| 2026-12-31 Codex | [R09](reviews/R09.md) Role matrix, logout, audit and D227 | F026–F028 | R14, R24 durability and attribution |
| 2026-12-31 Codex | [R10](reviews/R10.md) Tree scheduling, state freshness and event capture | F029–F030 | R14, R27 state and event ownership |
| 2026-12-31 Codex | [R11](reviews/R11.md) Abort precedence, retry limits and residual outputs | F031 | R15, R20–R21 operator recovery |
| 2026-12-31 Codex | [R12](reviews/R12.md) Recipe edit, activation and queued target changes | F032–F033 | R13, R14, R16 applied revision and live editing |
| 2026-12-31 Codex | [R13](reviews/R13.md) Station aliases and interrupted save | F034–F035 | Deployment owner to rehearse restore and downgrade |
| 2026-12-31 Codex | [R14](reviews/R14.md) History, sync and repeated clocks | F036–F037, F041 | Records owner to test disk faults and validate joins |
| 2026-12-31 Codex | [R15](reviews/R15.md) Shift handover and overdue input | F038 | HMI owner to verify suspend and operator reachability |
| 2026-12-31 Codex | [R16](reviews/R16.md) Editor sessions and themes | F039 | HMI owner to isolate drafts and check installed displays |
| 2026-12-31 Codex | [R17](reviews/R17.md) Maintenance authority and fixture checks | F040 | R18, R19 and R22 to separate simulation and physical evidence |
| 2026-12-31 Codex | [R18](reviews/R18.md) Model truth and index feedback | F042 | Verify motion and position independently |
| 2026-12-31 Codex | [R19](reviews/R19.md) Trial observation and stopping rules | F043–F045 | Require bounded runs and explicit residuals |
| 2026-12-31 Codex | [R20](reviews/R20.md) RIE isolation, backing and completion | F046–F048 | Resolve interlock and recovery requirements |
| 2027-01-01 Codex | [R21](reviews/R21.md) Evaporator state, Regen and parking | F048–F050 | Demonstrate warm permissives and standstill |
| 2027-01-01 Codex | [R22](reviews/R22.md) Regression evidence and verification priorities | F051 | R25–26 workload and release evidence |
| 2027-01-01 Codex | [R23](reviews/R23.md) Unsafe inventory and extension cost | F052 | Verify native assumptions and failed restoration |
| 2027-01-01 Codex | [R24](reviews/R24.md) Local authority and release controls | F053–054 | Prove revocation and effective policy on replacement |
| 2027-01-01 Codex | [R25](reviews/R25.md) Capacity, scheduling and loss probes | F055–057 | Repeat under the actual workload and bound loss |
| 2027-01-01 Codex | [R26](reviews/R26.md) Release documentation and offline reversal | F058 | Prove compatible target rollback before rollout |
| 2027-01-01 Codex | [R27](reviews/R27.md) Three designs across six scenarios | Existing findings | Phase G decisions by tool and use |
| 2027-01-01 Codex | [Phase G assessment](summary/assessment.md) and [priorities](summary/remediation-roadmap.md) | F001–F058 remain open | Reassess a pinned candidate against station-specific gates |

**Phase A checkpoint.** Baseline matched. The Linux jobs passed. macOS, remote enforcement and installation identity remain open. R02 reconciled the goal groups and indexed all decisions. Individual historical evidence is incomplete. R03 leaves the process split conditional on failure and authority requirements.

**Phase B checkpoint.** Control paths, budgets and device tables are linked in [coverage](coverage.md). Two critical findings remain open. The team needs measured deadlines, confirmed signal validity and a verified recovery sequence per station. Simulated results cannot close the physical gaps.

**Phase C checkpoint.** [Six-crate checks and 11 probes](reviews/phase-c-checks.md) complete. F033 adds a third critical issue. Hold affected deployments. Require the authorised target, active revision and recorded result to agree even across edits and interrupted runs. Open work includes operator presentation, storage failures, installed policies and physical recovery.

**Phase D checkpoint.** [900 baseline tests and seven probes](reviews/phase-d-checks.md). Eight new High findings. Hold affected deployments. Require station-bound configuration, recoverable records and session-bound editing. Hardware, visual acceptance and actual storage failure tests remain open. [Coverage](coverage.md#phase-d-checkpoint-2026-12-31).

**Phase E checkpoint.** [522 tests, six probes and 46,518 trial points](reviews/phase-e-checks.md). Three new Critical findings keep affected deployments on hold. All six paired recipe paths matched across revisions. Independent hardware observations, station-specific checks and review provenance remain open.

**Phase F checkpoint.** [Linux evidence and probes](reviews/phase-f-checks.md). Seven new findings bring the register to 58, including six Critical and 31 High across all phases. No new Critical finding. Hold affected deployments. Require verified authority, observation, recovery and evidence contracts before choosing a process boundary. The [file register](files.csv) distinguishes 35 reviewed, 294 partial and 194 gaps.

**Phase G checkpoint.** Both production configurations remain on hold. R01–R27 evidence and coverage limits are preserved. Recounted the injection subsets from both approved files. Corrected the H column heading in the Phase E review notes to detected hazard. No product files, approvals, historical decisions or finding dispositions changed. Record future fixes and verification in a revision-specific delta.
