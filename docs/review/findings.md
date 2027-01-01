# Findings register

The register includes historical issues and new review findings. See the records below for reproduction, limits and proposed checks. Existing roadmap items, earlier exceptions and approved trial failures are inputs. Link them to the original record and identify any changed consequence or newly observed behaviour.

Allocate the next unused F-number. Keep one entry per underlying problem and link all affected reviews and tools. Separate causes with distinct remedies. Copy the [finding template](templates/finding.md) below the register or link to its completed record. Never recycle IDs.

| ID | Title | Severity | Confidence | Type | Scope | Status | Evidence |
|---|---|---|---|---|---|---|---|
| F001 | Declared Rust minimum cannot build the locked applications | Medium | Confirmed | Requirements discrepancy | Both applications | Open | [Rust](#f001) |
| F002 | CI launcher can update a stale lockfile | Medium | Confirmed | Defect | Developer and code CI jobs | Open | [Lockfile](#f002) |
| F003 | Different builds share a recorded version | Medium | Confirmed | Design weakness | Station and run history | Open | [Identity](#f003) |
| F004 | Hosted jobs omit the real backend | Medium | Confirmed | Missing test | Linux deployment | Open | [IgH](#f004) |
| F005 | Migration can attach notes to the wrong device | Low | Confirmed | Defect | 0.13 layout migration | Open | [Converter](#f005) |
| F006 | Required trial checks have no current enforcement evidence | Medium | Unverified | Accepted limitation | Merge and release | Open | [Merge controls](#f006) |
| F007 | Reconnection can re-energise a relay | Critical | Confirmed | Defect | Affected output paths | Open | [Pulse](#f007) |
| F008 | Timing results lack a production envelope | Medium | Confirmed | Missing test | Target installations | Open | [Timing](#f008) |
| F009 | EL3314 dropout interrupts bus exchange | High | Confirmed | Defect | Affected rail | Open | [Dropout](#f009) |
| F010 | Startup crashes remain unexplained | Medium | Confirmed | Defect | Bench and operator reports | Open | [Startup](#f010) |
| F011 | Status summaries disagree with dated results | Low | Confirmed | Documentation discrepancy | Goals and roadmap | Open | [Status](#f011) |
| F012 | Window throughput check omits the window | Low | Confirmed | Missing test | Both simulators | Open | [Window](#f012) |
| F013 | Logout can leave an interlock override active | High | Confirmed | Defect | Both applications | Open | [Revocation](#f013) |
| F014 | All off can be denied by a full queue | High | Confirmed | Design weakness | Both applications | Open | [Admission](#f014) |
| F015 | Background logging worker failure is silent | Medium | Confirmed | Defect | Station recording | Open | [Workers](#f015) |
| F016 | Ring capacity does not cap work per cycle | High | Confirmed | Design weakness | Cyclic scheduling | Open | [Cycle budget](#f016) |
| F017 | Percentile overflow prints a false upper bound | Medium | Confirmed | Defect | Timing reports | Open | [Histogram](#f017) |
| F018 | Native cyclic errors are discarded | High | Confirmed | Defect | IgH stations | Open | [Exchange](#f018) |
| F019 | Loss behaviour can depend on earlier terminal settings | High | Confirmed | Design weakness | Analog outputs | Open | [Watchdog](#f019) |
| F020 | Instrument scaling relies on manual agreement | High | Confirmed | Design weakness | E5CC heater | Open | [Temperature](#f020) |
| F021 | Zero volts can satisfy low-pressure permissions | High | Confirmed | Design weakness | RIE gauge bindings | Open | [Pressure](#f021) |
| F022 | Duplicate demand can postpone a settling fault | Medium | Confirmed | Design weakness | Flow and temperature | Open | [Retries](#f022) |
| F023 | Throttle permission can outlive opposite feedback | High | Confirmed | Design weakness | Tools using throttle state | Open | [Limit](#f023) |
| F024 | A gate can open on a new high or invalid pressure sample | Critical | Confirmed | Defect | RIE and similar orderings | Open | [Ordering](#f024) |
| F025 | Shutdown messages claim unconfirmed output state | High | Confirmed | Defect | Both applications and signals | Open | [Stop evidence](#f025) |
| F026 | History eviction loses pending audit and override release | High | Confirmed | Defect | Both gateways | Open | [Eviction](#f026) |
| F027 | Command log ignores failed durability requests | High | Confirmed | Defect | All stations | Open | [Sync](#f027) |
| F028 | Shared level accounts cannot identify an individual | Medium | Confirmed | Accepted limitation | Multi-operator stations | Open | [Identity](#f028) |
| F029 | Tool can act on a state invalidated in the same cycle | High | Confirmed | Design weakness | Tool-level checks | Open | [State](#f029) |
| F030 | Applied tree commands can vanish from the event stream | High | Confirmed | Defect | System behaviours | Open | [Events](#f030) |
| F031 | Successful abort can skip an energised faulted device | High | Confirmed | Design weakness | Hold-on-fault configurations | Open | [Cleanup](#f031) |
| F032 | Run header can report settings the task rejected | High | Confirmed | Defect | Settings and result provenance | Open | [Settings](#f032) |
| F033 | A queued start can run a different behaviour after deletion | Critical | Confirmed | Defect | Live behaviour editing | Open | [Wrong target](#f033) |
| F034 | Different tool selections can inherit the same station state | High | Confirmed | Design weakness | Shared or repurposed stations | Open | [R13](#f034) |
| F035 | A failed declaration edit can leave a partially installed configuration | High | Confirmed | Defect | Persistent behaviour edits | Open | [R13](#f035) |
| F036 | Incomplete run evidence can appear successful or disappear from history | High | Confirmed | Defect | Run review and export | Open | [R14](#f036) |
| F037 | Run flush can report completion despite failed sync or replay a partial write | High | Confirmed | Defect | Process recorder | Open | [R14](#f037) |
| F038 | Fresh input can revive an expired operator session | High | Confirmed | Defect | Operator handover | Open | [R15](#f038) |
| F039 | A signed-out user can change a draft later saved by Admin | High | Confirmed | Design weakness | Manual layout editing | Open | [R16](#f039) |
| F040 | Bench sessions retain privileges indefinitely while idle | High | Confirmed | Design weakness | Stations with bench access | Open | [R17](#f040) |
| F041 | Two logged starts can point to the first run after restart | High | Confirmed | Defect | Audit and process history | Open | [R14](#f041) |
| F042 | The trial judge accepts a pocket while the indexer is between pockets | High | Confirmed | Defect | Geneva position claims | Open | [R18](#f042) |
| F043 | A detected-at-rest pass can include a fully open roughing valve | High | Confirmed | Design weakness | Trial verdicts | Open | [R19](#f043) |
| F044 | A custom observation period does not apply to its own reference | Medium | Confirmed | Defect | Nondefault trial plans | Open | [R19](#f044) |
| F045 | An incomplete reference can stall the entire trial check | Medium | Confirmed | Defect | New tool and changed behaviour qualification | Open | [R19](#f045) |
| F046 | A failed RIE sequence can leave a vacuum path open | Critical | Confirmed | Design weakness | RIE pump-down and flow checks | Open | [R20](#f046) |
| F047 | RIE can continue with a spinning turbo above the foreline limit | Critical | Confirmed | Design weakness | RIE backing loss | Open | [R20](#f047) |
| F048 | Successful sequences can declare a plant state that is already false | High | Confirmed | Design weakness | RIE and evaporator state consumers | Open | [R20](#f048) |
| F049 | Manual Regen can connect a cold cryo pump to the backing line | High | Confirmed | Design weakness | Evaporator vacuum routing | Open | [R21](#f049) |
| F050 | A successful park and passing trial can coexist with continuing modeled rotation | Critical | Confirmed | Design weakness | Dome positioning and dependent actions | Open | [R21](#f050) |
| F051 | Matching trial files do not establish who approved the baseline | Medium | Confirmed | Design weakness | Production evidence provenance | Open | [R22](#f051) |
| F052 | Serial loopback can return success after failing to restore settings | Medium | Confirmed | Defect | EL6021 bench utility | Open | [R23](#f052) |
| F053 | Changing a role password leaves an existing session authorised | High | Confirmed | Design weakness | Station access revocation | Open | [R24](#f053) |
| F054 | An absent target access policy selects built-in permissions | High | Confirmed | Design weakness | Stations requiring site policy | Open | [R24](#f054) |
| F055 | Rows evicted before run opening leave a zero loss count | High | Confirmed | Defect | Process history and result quality | Open | [R25](#f055) |
| F056 | The soak utility can pass without measuring a cycle | Medium | Confirmed | Defect | Timing acceptance automation | Open | [R25](#f056) |
| F057 | Trial cost example undercounts the current suite | Low | Confirmed | Requirements discrepancy | Capacity planning | Open | [R25](#f057) |
| F058 | Bench installer can remove the working master before its replacement builds | Medium | Confirmed | Design weakness | Target provisioning and recovery | Open | [R26](#f058) |

## Triage

| Severity | Consequence if the condition occurs |
|---|---|
| Critical | Credible severe equipment consequences or loss of essential control. Notify the owner immediately and record the affected scope. |
| High | Significant incorrect control, failed equipment protection, unauthorised action or material record loss |
| Medium | Recoverable functional failure, reliability weakness or substantial maintenance burden |
| Low | Localised defect or documentation, usability or maintenance issue with limited impact |
| Advisory | Improvement opportunity without an established defect |

Confidence is independent of severity. **Confirmed** needs direct evidence, **Probable** needs a traced path with explicit assumptions, and **Unverified** needs a concrete check. Record observed frequency or exposure separately. Prioritise widespread shared causes and hard-to-detect consequences. A critical hypothesis needs urgent verification even with low confidence.

Choose a primary type from defect, design weakness, requirements discrepancy, missing test, documentation discrepancy, technical debt, accepted limitation or improvement opportunity.

Start Open. Record investigation, owner decision and rationale when moving to Planned, Deferred, Accepted or Disproved. Acceptance names the decision maker, tool, limits and revisit trigger. A previous demo acceptance does not apply automatically to production. Use Fixed pending verification for an implemented change and Verified only with a separate revision, regression evidence and review of residual risk.

## R01 records

Reviewed by Codex on 2026-12-31 against `54914ed`. All paths below are repository-relative. See [R01](reviews/R01.md) for the environment, checks and open evidence requests. Owners below are proposed roles. No fix or risk acceptance has been made in this review.

### F001

**The advertised compiler is too old for both applications.** `Cargo.toml:30` and `README.md:70–71` specify Rust 1.86. All 21 packages inherit it. Run `cargo metadata --format-version 1 --locked --all-features --filter-platform x86_64-unknown-linux-gnu` and compare package rust_version values. Both applications directly require eframe 0.37.0, declaring 1.95. The operator also requires egui_plot 0.38.0 at 1.95 and rfd 0.18.0 at 1.92. Confirm the direct edges with `cargo tree --locked -p vc-operator --depth 1` and the equivalent for vc-bench.

A station provisioned to the published minimum cannot rebuild these dependencies normally. The stable CI job exercises a moving compiler. Metadata establishes a lower bound, not the earliest working compiler. The build maintainer should select a supported toolchain, align manifests and setup instructions and build both applications and xtask at that minimum on clean hosts. Keep a current-stable job to detect drift.

### F002

**The first Cargo invocation can change what the code job tests.** The alias in `.cargo/config.toml:2` runs xtask without `--locked`. The workflow uses it at `.github/workflows/ci.yml:23`. The locked Clippy and test calls in `xtask/src/main.rs:95–116` start after Cargo resolves the launcher.

In a disposable copy with the cached registry and offline mode, change only the xtask package's Cargo.lock version from 0.23.0 to 0.22.0. `cargo tree --locked --offline -p xtask` refused the mismatch. `cargo xtask --help` restored the lockfile byte-for-byte to the baseline. This exercises the same launcher without changing a dependency or running a trial. The unchanged baseline did not need repair. The Linux trial jobs independently start with a locked build and can catch this mismatch.

A developer or code job can report success for a different lockfile from the submitted one. The build maintainer should lock the outer invocation or preflight it before any resolution. Require the stale fixture to fail without modifying bytes, and the clean checkout to pass.

### F003

**The version field cannot distinguish the release from a later change to command logging.** Compare `git diff --stat v0.23.0 54914ed` and the same diff restricted to Cargo.toml and Cargo.lock. Fourteen paths changed, including gateway ownership and signal handling under D227. Both revisions report 0.23.0. The station header in `crates/vc-host/src/files.rs:136` and run header in `crates/vc-gateway/src/process.rs:416` use CARGO_PKG_VERSION. The inspected workflow has no release artifact manifest linking these versions to exact binaries.

If A runs the tag and B runs this checkout, the displayed version alone cannot determine which logging guarantees apply during an incident. No evidence suggests these revisions have actually been deployed together. A strict tagged-only process with an external station inventory could mitigate this. R14 and R26 should verify it. The release owner should demonstrate recovery of the exact binary, features, toolchain, native library and effective tool revision for a run from each station. Prefer recording an immutable build identifier and retaining a matching release manifest.

### F004

**A green hosted workflow leaves the hardware path uncompiled.** The only tracked workflow explicitly omits IgH in the code jobs and builds xtask for trials. `xtask/src/main.rs:82–153` adds a full backend matrix only with `--igh`. The automatic check on a host with ecrt.h compiles bench tests only. That protects some shared code but misses operator-specific feature paths. No hardware regression was demonstrated by this observation.

A new release can reach commissioning before a type, binding or link failure is detected. The release owner should require a clean Linux build against the supported IgH headers and library, both release applications, feature-enabled lint and non-hardware tests. Preserve ignored physical tests for controlled commissioning. An independently enforced job outside this checkout could satisfy the requirement. R26 should request its evidence.

### F005

**A valid TOML header comment silently shifts a note.** D155 and G14-18 expect notes to follow the corresponding layout entries. Save this as a disposable input and run `cargo xtask layout-json input.toml output.json` with a new output path.

```toml
[system.a]
grid = [9,9]
# Pump
[[system.a.device]] # first
name = "pump"
at = [1,1]
# Valve
[[system.a.device]]
name = "valve"
at = [2,2]
```

The conversion succeeds with one note, “Pump Valve” on pump and none on valve. Removing only the trailing `# first` gives two correct notes. In `xtask/src/layout.rs:61–104` the separate line scanner requires the heading to end in `]]`, so it misses an entry the TOML parser accepts. The JSON round trip at lines 159–166 compares against the already misassigned notes. Both shipped fixtures pass. The defect affects maintenance annotations. No device binding or output changed in the probe.

The editor maintainer should align comment handling with parsed table boundaries, or reject ambiguous cases before writing. Test adjacent device and shape entries, trailing comments and both shipped fixtures. R16 should check the remainder of G14-18.

### F006

**The previous exception to mandatory trial checks needs a production decision.** Goal 23 step 23.12 records acceptance of longer code CI and no required trial jobs for merge. G23-11 originally asked for both jobs to gate merging. The workflow triggers runs on pull requests and pushes to main. Triggering jobs does not establish branch or release policy. Current repository settings and any external release controls were unavailable. No bypass or failed deployment is asserted.

A shared change could reach more than one installation without completed trial evidence if there is no independent release gate. R26 should obtain a dated ruleset or equivalent controlled promotion record from the repository owner, including the effective treatment of missing, timed-out and failed checks. Verify on existing records that both Linux tool jobs and the expected code jobs succeeded on the promoted revision. Reassess the historical exception separately from local runtime measurements.

## R02 records

Codex, 2026-12-31, `54914ed`. These records cross-reference historical observations and qualification gaps. None of the physical events was reproduced in this review. See [requirements and exceptions](reviews/R02.md) for the original scope and subsequent decisions.

### F007

**A relay briefly re-energised on EtherCAT reconnection. Critical for equipment that cannot tolerate an unintended pulse.** [Target record](../target-setup.md#open-issue-an-output-pulses-on-when-the-cable-is-put-back), lines 2916–2966, Goal 19 steps 19.10–11 and [roadmap](../../ROADMAP.md) lines 436–447. On 2026-12-30, after relay 1 had gone off on link loss, both relay and wired input indicators flashed before normal operation resumed. The estimate of 30 ms comes from phone video with about one frame of resolution. It was intermittent at the 10 ms cycle. This conflicts with the continuous off-until-commanded requirement. It does not show that every output pulses, or that OP was reached with an output on.

The record attributes the pulse to queued network frames on the I210 with the generic driver. Frame counts were collected separately at 1 ms. The pulse and a retained frame were not captured together. Confidence is confirmed for the historical observation and probable for the mechanism. D172 addresses software-held values. A port reset proposal explicitly leaves short interruptions uncovered. Neither closes the physical question.

**Disposition proposed to the equipment owner** — hold affected deployments. R05, R08 and R22 should require a qualified commissioning record on controlled loads for the installed hardware and driver, covering brief and prolonged loss, the full interval through recovery and consent to resume. Correlate independent output measurements with command, frame and terminal state at sufficient resolution for the equipment's response. Require evidence against unintended activation before crediting a mitigation. A final snapshot or a simulator pass cannot close this finding.

### F008

**The timing record does not define a transferable production load envelope.** See the R02 timing table, D50, D69 revised, D88, D165 and D216. Several acceptance decisions used changed comparisons, shorter observations or shared binaries. Goal 10's plus 3 µs and Goal 14's plus 17 µs conflict with a literal no-increase criterion. The later percentile test preserves an absolute cap but does not establish sustained performance under a different bus population, display workload or station configuration. No current deadline miss is inferred.

Controls owner, R04 and R25. Define supported workloads and bounds per installation. Require paired measurements of wake-up, completion, overruns, incomplete exchanges and dropped records on the promoted revision including display changes. Retain failed attempts and differences in instrumentation. Reassess after a hardware, configuration or scheduling change.

### F009

**Intermittent EL3314 dropout remains unresolved.** Goal 8 step 8.8 and [target evidence](../target-setup.md#open-issue-the-el3314-drops-out-alone) lines 2822–2914 document isolated SAFEOP transitions and loss of the complete working counter even with the cyclic thread on time. Later tests passed or used a rail without the terminal. The 140.2-minute clean run without it was inconclusive by the record's own analysis. A terminal defect, wiring problem or broader cause is unproven.

High impact where a shared bus loss interrupts an active process. R05, R07 and R22 should require the equipment owner to reconcile the exact rail, error counters, supply and wiring evidence, qualified observation duration and response of every affected device. Qualify configurations independently. Keep step 8.8 open until both the comparator and the dropout are resolved or explicitly dispositioned.

### F010

**Historical startup crashes lack a demonstrated resolution.** [Target record](../target-setup.md#open-issue-rare-segfault-at-panel-startup), lines 2979–3030. Two failures among about 180 real-bus panel starts in November. A December operator simulator replay also crashed before display, with the cyclic thread already running. Repeated simulator loops were clean. The reports lack a common diagnosis, and the separately fixed SIGTERM exit issue does not explain them. Current incidence is unknown. No unintended output was established.

R03, R08 and R22 should require the application owner to separate process, backend, display, startup phase and revision in diagnostic evidence. Establish whether control can be active before operator readiness and what happens after failure. Close each incident with a cause and regression evidence or a bounded, documented residual risk.

### F011
 task instead ran the behaviour tha
**Headline status and underlying acceptance records disagree.** The roadmap calls Goal 7 current, Goal 8 remains open, Goal 10's log issue has a later D227 fix and the Goal 12 header predates its final results. Dated results are more specific than the headings. A second maintainer could either repeat closed work or overlook a remaining exception.

R26 and project owner. Publish a current index that links goal completion, deviations, follow-up owners and superseding decisions without rewriting dated history. Verify that the D227 limitations and 8.8 obligations are discoverable from the index.

### F012

**An open-window throughput criterion was measured headlessly.** G22-13 requires the simulator window open. Step 22.9 explicitly states that sim_cost opens no window. The reported medians describe the headless workload. They cannot establish the cost of concurrent snapshot consumption and rendering. No actual performance regression has been demonstrated.

R18 and R25, simulator maintainer. Compare identical unpaced workloads for both tools with the window active and absent. Record rendering progress, simulator and task cost, load and feature set. Alternatively seek an explicit change in the scope of the criterion.

## R03 records

Codex, 2026-12-31, `54914ed`. The [command trace](reviews/R03.md) and [simulator probes](reviews/R03-probes.md) distinguish a failed handoff from a rejected command and a lost bus. No hardware was connected to the experiments.

### F013

**Logout can leave an override suppressing an active trip.** G06-07, G08-07, D67 and D93 require removal when the station drops below the required level. `crates/vc-gateway/src/gateway.rs:2681–2709` attempts release once, ignoring the send result. A full queue denies admission. Even if admitted, `crates/vc-rt/src/task.rs:1415–1457` rejects the release on an incomplete exchange. Only the separate third consecutive bad cycle clears the latch at lines 1126–1138. The latch has no session lifetime of its own.

The normal simulated gate closed following logout. With one or two missing exchanges at release, the gate stayed Open with pressure above the trip threshold and no trip event after 200 restored cycles. With three it entered Fault and the override cleared. The independent admission test left the override active after the queue drained. These outcomes establish the software defect. Physical consequences depend on the tool.

**High priority before use of overrides.** Controls and gateway owners should make revocation reliable through congestion and exchange loss. Record the pending revocation and its confirmation. Prevent stale override requests from reasserting authority. Require deterministic regressions across logout, automatic logout, role downgrade, an in-flight override, multiple devices, one to three invalid exchanges and a saturated queue. Check the independent arm interlock and the audit sequence. R07–R09 own verification.

### F014

**All off can fail admission under pressure.** D122 describes an intervention available even for non-interruptible behaviour. Goal 5 lines 90–99 separate permission from queue capacity. The [admission probe](reviews/R03-probes.md) filled the same 64-slot link as the applications. All off returned QueueFull. `apps/vc-operator/src/app.rs:370–376` displays the refusal. No action was admitted. A delivered All off has a separate successful path at `task.rs:1397–1414`. Later work in that cycle can still take effect, as the existing test at task.rs:2709 documents.

This is a delivery limitation under a constructed backlog. The frequency under ordinary UI traffic is unknown. High impact where equipment recovery relies on prompt intervention. Controls owner and operations should define a bounded delivery and acknowledgement contract, including precedence over already pending and later requests. R04, R08 and R11 should verify saturation, recovery and explicit output re-enablement. Keep independent physical protection separate.

### F015

**Background logging can silently lose its independent worker.** `crates/vc-gateway/src/seat.rs:91–105` discards the result of starting the D227 polling thread. `ring_drain.rs:208–222` returns None on spawn failure and `gateway.rs:365` retains an optional handle. Normal frame polling can hide degraded operation. If the seat thread fails and frames stop, the periodic poll that commits records can cease. If the drain thread fails, polling still drains, with different backlog behaviour. These cases are distinct from the acknowledged stalled-frame exception in D227.

Confirmed by code inspection. No operating-system failure or record loss was induced. R09 and R14 should have the gateway owner make worker health visible and define whether startup may continue. Simulate each unavailable worker independently with a controlled test double. Verify loss reporting, operator notice and durable history with the window idle.

## R04 records

Codex, 2026-12-31, `54914ed`. Reproduction code and measured output are in [R04](reviews/R04.md#diagnostic-reproductions).

### F016

**The work admitted to a cycle is not bounded by ring size.** vc-api/src/local.rs:213–220 pops from a live consumer. vc-rt/src/task.rs:1141–1144 processes it until empty before input processing and output publication. With an initial 64 items and controlled producer refills, one exchange accepted 256. The probe exercised the iterator. It did not perform 256 physical operations or demonstrate a deadline miss. A related gap exists for loads while the client drains returns and refills (local.rs:273–284). Fixed storage and nonblocking operations do not provide a scheduling limit.

High potential consequence if concurrent demand delays the next output exchange. Current producer rates may constrain exposure, but no enforceable per-cycle limit was identified. R04, R08 and R25 should have the controls owner bound or snapshot admitted work per cycle and test maximum cost, command ages and overflow. Preserve the required intervention path and verify F013–F014 under sustained traffic. A simple cap alone could delay urgent actions behind older requests.

### F017

**The printed percentile can claim a bound the observations violate.** vc-rt/src/stats.rs:82–94 and 132–135 cap the histogram at the 999 µs bucket. vc-api/src/lib.rs:141–151 reports its upper edge as a finite bound. Two 2.5 ms delays among 1,000 synthetic wakes produced “99.9 % within 1000 µs” even though only 998 met it. The existing test at stats.rs:197 clips the reference value too.

Medium impact for diagnosing severely degraded runs. D216 still rejects such a run on the separately correct maximum. R25 should have the timing maintainer report an overflow category explicitly or extend the range. Test the 999 µs boundary, exactly 1 ms and multiple larger delays against an independently sorted sample. Preserve bounded memory and measure overhead.

## R05 records

Codex, 2026-12-31, `54914ed`. [Signal paths, limits and hardware gaps](reviews/R05.md). Confidence applies to the code or configuration behaviour. No physical incident is inferred from these three findings.

### F018

**Receive, process, queue and send failures have no direct path to the cycle.** The installed IgH 1.6.13 ecrt.h:1113,1131,2289,2302 specifies integer success or failure. crates/vc-ethercat/src/master.rs:399–424 discards all four results. backend.rs:139–195 continues the exchange using separately observed states. A later incomplete working counter could reveal trouble. Whether an old complete state can survive a specific failure remains unverified. There is no demonstrated connection to F007.

The backend owner should propagate bounded per-stage results, distinguish untrusted input from uncertain output delivery and define the loss policy with R08. Inject each failure with previously complete status and unchanged inputs. Assert command admission, event visibility, recovery and absence of false delivery claims, including repeated failures without cycle allocations.

### F019

**A configured watchdog need not remove analog demand.** catalog/beckhoff/el4002.toml:30–54 and el4104.toml:46–91 allow hold, ramp and default values. crates/vc-config/src/bus.rs:1066–1099 generates writes for supplied parameters only. The sync watchdog and channel action are separate. docs/target-setup.md:940–954 records hold through cable loss and process death and a subsequent explicit reset. tools/bench/bus-ao-hold.toml intentionally exercises this. RIE's simulator EL4002 entries omit the action. The evaporator explicitly sets it for the EL4002. No production use of either fixture is assumed.

For any output where retention matters, the station owner should define the required physical loss state, make omitted parameters explicit and verify applied settings before enabling. R13 and R17 should compare fresh and reused terminals on an isolated fixture with independent output measurements. Include loss during startup, process death, replug and reassignment to another station. Prior persistence across power removal is unverified.

### F020

**A valid serial reply can represent the wrong temperature.** tools/bench/heater/bus.toml:8–10,68 selects one decimal. catalog/omron/e5cc.toml:33–50,62–65,106 exposes actual decimal position separately. crates/vc-config/src/instruments.rs:746–817 derives the scale from configuration. No automatic comparison was found on the heater permissive path. Goal 17:1300 recognises the risk and target-setup.md:581–592 calls for manual agreement. A raw 100 at zero decimals means 100 °C but at one decimal reads as 10 °C, below the 70 °C permissive. Other controller protections or limits may intervene. No such heating event was observed.

R05 and R17 should have the instrument owner bind scale agreement to readiness and invalidate it on replacement or loss. Test mismatched, missing, stale and changing readback with simulated replies, including restart with old demand. Verify inhibition and explicit recovery before physical qualification. Keep independent over-temperature protection.

## R06 records

Codex, 2026-12-31, `54914ed`. [Reproduction code and controls](reviews/R06-probes.md). All three behaviours are consistent with existing documentation. The change in consequence comes from reusing the contracts on different equipment.

### F021

**Zero volts from a channel marked valid permits low-pressure operation.** Goal 16:525–541 flagged this. tools/rie/devices.toml:54,111–121,195,287–297 sets chamber and foreline limits. crates/vc-device/src/gauge.rs:25–105 and vc-api/src/interlock.rs:265–274 return true below 0.1 Torr for the chamber and below 1 Torr for the foreline, even though one result is UnderRange. Both fail with invalid quality. A gauge or cable fault giving a valid electrical zero could thus satisfy the gate or turbo condition. The probe does not prove such a failure on an installed transmitter, nor that other conditions permit operation.

R07, R14 and R20 should have the controls owner establish valid voltage and failure bands with the actual sensing chain, carry distinct quality into predicates and records and check open circuit, loss of gauge power, clipping, real low pressure and recovery. Simply excluding UnderRange would miss the chamber case.

### F022

**A repeated setpoint can extend demand beyond the configured settling timeout.** crates/vc-device/src/mfc.rs:187–233 and temperature.rs:225–290 restart timing on every set. This matches docs/devices/temperature_controller.md:49–51 and the MFC sheet's last-setpoint rule. At 12 seconds of unchanging out-of-band feedback the control runs faulted at 2 and 5 seconds respectively. Repeating every second kept the flow output at 100 and RUN asserted. The test demonstrates machine behaviour, without establishing an existing retrying producer or bypass of other faults.

R10 and R11 should have the behaviour owner distinguish a retry from a new physical demand. Bound overall time in unsuccessful control where required. Test duplicate, changed and resumed requests just before and on expiry while preserving deliberate recipe changes and the independent alarm path.

### F023

**The throttle Open predicate can stay true with only the closed switch asserted.** crates/vc-device/src/throttle_valve.rs:324–400 and docs/devices/throttle_valve.md:88 treat Open as an arrival history. The test held opposite feedback for 4.59 seconds, longer than the three-second travel timeout. Position read 0%, yet the state was Open without a fault. vc-api/src/interlock.rs:207 tests the state directly. No installed interlock relying on this predicate has been demonstrated.

R07 and the device owner should distinguish reached from still confirmed, or restrict the condition where position must remain proved. Test each limit dropping, the opposite limit alone, both together, disagreement with position and zero-demand control through recovery. Verify inhibition and trip behaviour at the first affected downstream action.

## R07 record

### F024

**An actuator can use the previous cycle's pressure even after a new sample arrives.** On `54914ed`, tools/rie/devices.toml:37–65 puts the gate before its gauge at 111–121. In crates/vc-rt/src/task.rs:1144–1231,1917–1935 the input image has arrived but the gauge has yet to step. With Open already queued as pressure rises above 0.1 Torr or becomes invalid, the old low pressure passes. With the arm away, the next trip cannot close. [R07](reviews/R07.md#diagnostic-results) records a sustained simulated Open after 200 cycles, two different adverse inputs, a delayed-request control and an order reversal. This contradicts G06-03 and extends the known one-cycle lag for closing an already open valve. No override or actual hardware was involved.

Codex, 2026-12-31. Critical because an equipment protection condition can fail on admission and a second legitimate protection then prevents reversal. Owner notified in chat. Hold deployments relying on this path. The controls owner should form a consistent view of current measurements and validity before deciding permissions, while reserving conflicting actuator intents deterministically. Test every dependency order, stale and invalid readings, manual and tree requests, simultaneous opposing requests and the arm constraint. Assert no opening output on the adverse sample. Prove the cycle budget again in R04 and R25. Do not remove the arm protection to make recovery easier.

## R08 record

### F025

**Thread completion is reported as physical output shutdown.** Codex, 2026-12-31, `54914ed`. apps/vc-operator/src/app.rs:678–679 and crates/vc-panel/src/panel.rs:318 say outputs are off when the runner has finished. crates/vc-rt/src/runner.rs:58–81,114–117 includes panic in that observation. vc-host/src/signals.rs:115–124 makes the same success claim and assumes the watchdog switches outputs off on timeout. Both on_exit handlers discard the join result. A final write is attempted, but neither these paths nor the message checks independent feedback. F018, F019 and adopted serial outputs give concrete limits. No actual failed stop was induced.

The application owner should report the observed stage and unknown physical state separately. Retain join, native error and timeout details for operator reconciliation. With simulated missing feedback, failed send, panic, timeout and retained serial demand, require no unconditional off indication. Verify the confirmed path using independent feedback. See the [failure matrix](reviews/R08.md#failure-matrix).

## R09 records

Codex, 2026-12-31, `54914ed`. [Audit trace](reviews/R09.md) and [diagnostic fixtures](reviews/phase-c-checks.md). No target or user account was used.

### F026

**Eviction of an unresolved command can erase both the outcome and logout release.** crates/vc-gateway/src/gateway.rs:2679–2708 consults the snapshot and recent Sent records. At 10,000 entries, push at 2782–2791 can remove a pending record without writing it. Poll at 2214–2231 ignores its subsequent outcome. In the R09 simulation even 9,999 denials let the release itself evict the override. At 10,000 denials the override remained active after logout. This is a stress boundary, with no evidence of normal GUI frequency. It is independent of F013 and contradicts the general ability to reconstruct every command.

Gateway owner, before adding clients. Track unresolved requests and revocation independently of bounded UI history. Bound outstanding work explicitly. Compare the three counts in R09, including durable attribution and an explicit loss record if completion is unknowable. Repeat with stalled polling and role changes.

### F027

**A failed sync can pass without a log problem.** crates/vc-gateway/src/log.rs:871–902 flushes then discards sync_data's result and clears unsynced. A reported flush error does enter retry handling, but no subsequent write is required on close. This conflicts with D227's durability expectation. Confirmed by inspection, with no observed data loss or physical disk failure. File visibility in R09 cannot prove sync success.

Recorder owner and R14 should propagate failure through close and health reporting, track the last confirmed durable record and test isolated sync-only failures including the final shutdown. Separately verify trailing queue losses and partial writes before relying on an audit completeness claim.

### F028

**Two people using the same role have the same recorded identity.** D60 and crates/vc-gateway/src/session.rs:3–39 intentionally use one account per level. log.rs:360–421 records user, level, source and sequence, without an independent human identity. The R09 command contained service in both fields. This is a production traceability gap when individual attribution is required. F003 separately concerns build identity.

Station and access owners should decide required attribution before deployment. R13 and R24 should test two users of the same level across stations and restarts, including session boundaries, local administration and unattended actions. Preserve the effective role separately from actor and station identity.

## R10 records

Codex, 2026-12-31, `54914ed`, two-system simulation at 100 Hz. [Scheduling](reviews/R10.md) and [reproduction](reviews/phase-c-checks.md). No actual vacuum or downstream hardware effect inferred.

### F029

**A tool check can succeed after a device fault has already been observed.** vc-rt/src/task.rs:1146–1165 ticks the tool before the systems. vc-system/src/tool.rs:548–564 reads the declared state before vc-system/src/lib.rs:724–790 clears it. With the roughing valve already in Fault and the chamber still declaring high_vacuum, starting check_vacuum immediately succeeded. The same final snapshot had an unknown chamber state. Waiting one tick before start failed the check. This extends F024 to tool decisions, with a separate state owner and remedy.

Controls owner, before using tool state as permission for another system. Invalidate dependent states before evaluating consumers or require evidence of matching freshness. Preserve start arbitration. Exercise fault, trip and manual invalidation on each side of a child launch, asserting the downstream command and its actual interlocks. A successful check alone does not prove a protected downstream command would pass.

### F030

**A skipped second tick leaves no event for an applied command.** Goal 7 lines 37–38 expects each command and result. vc-system/src/lib.rs:1255–1335 reports many commands when the leaf revisits its result. In the normal open_rough case the event arrived at cycle 29 after the cycle 28 start. In twice, only the refused Close and failure followed the start. With Halt on the acknowledgement tick, only Halt followed. In both cases the valve reached Open and events_lost stayed zero. D73 permits partial execution. It does not preserve an independent action record.

Controls and audit owners should report disposition at the final device decision, tagged by run, node and actual cycle, independent of leaf lifetime. Check normal, sibling failure, Halt, displaced commands, Abort and ring saturation for exactly one result or explicit loss. R14 should reconcile these events with durable logs. Polling faster cannot recover an event that never existed.

## R11 record

### F031

**Aborted can coexist with a faulted valve still driven open.** Codex, 2026-12-31, `54914ed`. In the two-system fixture the review changed only the rough valve's fault policy from off to hold, opened it and removed its open indication. An Abort as soon as the fault was visible returned Applied. After 100 ticks, status was Aborted, state aborted, abort_failure absent and do.ch1 still 1. All off then cleared it. Automatic fault handling instead ended Failed with the same declared state and no cleanup failure. The off-policy control gave raw 0. [R11](reviews/R11.md) and [probe code](reviews/phase-c-checks.md) describe the exact conditions.

Goal 11:142–149 and D118 explicitly skip a faulted device and its completion check. vc-system/src/lib.rs:1255–1335 therefore permits a later state assignment without executing the requested close. This establishes remaining demand, not physical position. A blanket forced switch-off could also be wrong for equipment that needs hold.

Equipment and controls owners should specify postconditions per device, report skipped and still-driven equipment and inhibit dependent restart when required evidence is missing. Test both policies, explicit and automatic cleanup, a fault during cleanup and a separate interruption path. Verify feedback and retained energy independently before clearing the finding.

## R12 records

Codex, 2026-12-31, `54914ed`. [Lineage and results](reviews/R12.md) and [reproduction code](reviews/phase-c-checks.md). Both schedules ran against the public gateway and ordinary cyclic task in disposable simulator fixtures. They do not estimate how often a GUI user can reach these schedules.

### F032

**A saved setting can be reported as applied before the task accepts it.** crates/vc-gateway/src/gateway.rs:946–1100 checks a snapshot, writes the file, queues a load and shares the new settings immediately. exchange_loads at 1963–2017 retains a refused non-recipe change for retry. process.rs:354–407 selects the shared settings when processing the start. The task correctly protects an active run (vc-system/src/lib.rs:401–409). A stale idle snapshot let the save succeed despite BehaviorRunning from the task. Two different executions had identical threshold headers. With two quick saves, a new run also succeeded against the earlier threshold while disk and run header held the later one. This undermines D142's visible activation contract and retrospective process verification. Impact on a particular result calculation remains unmeasured.

Gateway and recorder owners should distinguish persisted, pending, rejected and active revisions. Associate the run and result specifications with an immutable settings revision confirmed by the cycle. Block or explicitly resolve starts while required changes are pending. Verify both R12 orderings, defaults, retry, restart and multiple independent systems. Require recorded values to match the exact table used and expose failed activation.

### F033

**A start can execute a different operation than the one approved and logged.** In the two-system simulation, an Admin requested gasbox.observe, a no-op, then deleted that behaviour before the queued command was consumed. Slot compaction moved gasbox.argon_only into its place. The simulated valve opened. One intervening cycle kept it closed. The logged target and the started event disagreed in the same cycle. No evidence of actual gas delivery, a deployed occurrence or an unprivileged edit.

crates/vc-api/src/behavior.rs:47 represents a behaviour by slot. vc-gateway/src/gateway.rs:1910–1957,2725–2779 checks against the snapshot and queues updates and commands separately. vc-rt/src/runner.rs:261–275 takes loads first. task.rs:1722–1737 dispatches by owner and slot. vc-system/src/lib.rs:480–541 records the version found at execution, without comparing an expected revision for an ordinary start. D99's recipe check does not protect this case.

Critical because the resulting device action was never requested under that behaviour name. Owner notified in chat. Hold affected deployments. Controls and gateway owners should bind each authorisation to stable target identity and expected executable revision and reject stale intent at the cycle boundary. Preserve fixed-size requests. Check deletions, reorder, same-name replacement, renames and intervention against subsequent runs in both orders, including per-behaviour permissions. Require no unrelated device command and matching request, event and run identities. A UI-only delay does not establish this invariant.

## R13 records

Codex, 2026-12-31, `54914ed`. [Trace, controls and limits](reviews/R13.md) · [Reproduction](reviews/phase-d-checks.md).

### F034

**Different tool selections can inherit the same station state.** R13's path probe confirms the alias. A new station can display a new title while resolving old controls or process records. Shared paths alone do not establish execution. D157–159 preserve legacy paths. Deployment owner should bind each writable root to a station ID and compatible release manifest before use. Test clones, link swaps, flags and intentional migration. Require an explicit adoption record or refusal on mismatch.

### F035

**A failed declaration edit can leave a partially installed configuration.** R13 traces a saved declaration removal through two independent writes. Failure of the second leaves the first installed despite refusal. Restart can encounter incompatible settings or a change the operator thought failed. Single-file renames help with torn files. review_split reproduced this with a blocked temporary file, without crashing the process. Gateway owner should stage and validate a generation, publish one durable pointer and report activation separately. Inject failure at each write, rename and restart and require one complete accepted generation or explicit recovery mode.

## R14 records

Codex, 2026-12-31, `54914ed`. [Trace, controls and limits](reviews/R14.md) · [Reproduction](reviews/phase-d-checks.md).

### F036

**Incomplete run evidence can appear successful or disappear from history.** R14 reproduces two independent consistency failures in the read path. A retained footer can contradict row count and a syntactically valid index can omit complete files. Missing or malformed index rebuild and tail salvage cover narrower cases. Records owner should reconcile file inventory, index and decoded counts, surface uncertain outcomes and exclude unverified results from accepted trends. Test both probes, middle-row damage, missing files and restarts during append on each station.

### F037

**Run flush can report completion despite failed sync or replay a partial write.** vc-gateway/src/recorder.rs:323–355,538–565 clears unsynced after ignoring sync_data. A write_all error after a prefix leaves the whole batch pending on an advanced file cursor. Retrying can duplicate bytes. Index appends also lack a durable commit boundary. Ordinary write errors surface, but a later flush can clear the warning and retire the run. Source trace only. Unlike F027 this affects raw samples and verdict evidence. Recorder owner should retain acknowledged offsets, check sync, recover index from verified files and latch uncertainty. Inject short write then error, sync-only error and restart across each boundary. Require exact rows once or visible incomplete status.

## R15 records

Codex, 2026-12-31, `54914ed`. [Trace, controls and limits](reviews/R15.md) · [Reproduction](reviews/phase-d-checks.md).

### F038

**Fresh input can revive an expired operator session.** app.rs:643–657 refreshes last_input before checking the deadline. In review_idle a Service login with a past deadline survived pointer movement. The same forced expiry without input logged out. The harness models a gap in rendering, without measuring OS suspend or a real unattended interval. A returning user could act at the previous level. HMI owner should check expiry before accepting new input and invalidate pending privileged gestures. Exercise suspend, delayed frames, timeout-boundary clicks, held buttons and disabled timeouts. Verify logout and override outcomes independently.

## R16 records

Codex, 2026-12-31, `54914ed`. [Trace, controls and limits](reviews/R16.md) · [Reproduction](reviews/phase-d-checks.md).

### F039

**A signed-out user can change a draft later saved by Admin.** R16 reproduces a Viewer moving a valve in an inherited edit session. The gateway still requires approval to save. The subsequent Admin inherits unlabelled changes and may publish a misleading control location. No changed hardware binding observed. UI owner should freeze or segregate drafts by session, invalidate confirmations on handover and require review of attributed differences before adoption. Repeat across timeout, logout, lower login and each editor. Verify the original approved layout survives a refused save and restart.

## R17 records

Codex, 2026-12-31, `54914ed`. [Trace, controls and limits](reviews/R17.md) · [Reproduction](reviews/phase-d-checks.md).

### F040

**Bench sessions retain privileges indefinitely while idle.** apps/vc-bench/src/app.rs:117–127 explicitly omits idle logout. R17 traces a shared login with raw controls and real backend support. On an unattended console a later user can inherit the active role even with an operator timeout configured. Explicit logout and station-level access restrictions limit exposure. No installed bench access assumed. Deployment and HMI owners should exclude the bench binary from production or enforce shared session expiry and a time-limited maintenance grant. Test both apps with a finite timeout, active toggle and override. Require expired authority to reject new writes and outstanding state to be reported through handback.

## R14 follow-up

### F041

**Two logged starts can point to the first run after restart.** Codex, 2026-12-31, 54914ed. [R14](reviews/R14.md) and [fixed-time replay](reviews/phase-d-checks.md). Two clean simulator sessions in one data root with equal run timestamps wrote separate pump-down files but both start records named the original. This could associate the wrong run evidence after a clock repeat or restore. No frequency estimate.

The in-process counter handles repeated IDs within one session. The recorder's independent suffix protects existing files across sessions. Neither corrects the ID already returned to the log. Records and audit owners should allocate one immutable station-scoped run key before publication, separate from the display filename. Test repeated local time across restart, clock rollback, merged archives and concurrent stations. Require one-to-one joins from each start to the matching header and index, or an explicit missing-record indication.

## R18 records

Codex, 2026-12-31, `54914ed`. [Trace, controls and limits](reviews/R18.md) · [Reproduction](reviews/phase-e-checks.md).

### F042

**The trial judge accepts a pocket while the indexer is between pockets.** review_mid_move on the evaporator changed the unforced index and three position inputs from [1,1,0,0] to [0,0,0,0] after two simulated seconds of a five-second turn followed by a stop. The pocket-1 test remained true. vc-sim/src/sim.rs:967–990 computes distance but sim/plant.rs:356–363 publishes nearest pocket even outside the coded region. vc-trials/src/on_plant.rs:247–257 tests that integer. A trial can credit alignment during interrupted motion. This concerns the trial oracle. No controller miscommand or current approved cell change demonstrated. Simulator and trial owners should expose physical alignment separately from nearest position and test both directions, wrap, stopping mid-turn and failed sensors against independent position measurements.

## R19 records

Codex, 2026-12-31, `54914ed`. [Trace, controls and limits](reviews/R19.md) · [Reproduction](reviews/phase-e-checks.md).

### F043

**A detected-at-rest pass can include a fully open roughing valve.** The R19 RIE cell ends with v_rough at position 1 and an excused closure requirement. judge.rs:263–310 exempts the affected actuator and class.rs:223–238 accepts no counted unmet rest. Existing tests/judge.rs:195–229 also confirms this pass without any rest check for success and refused starts. The timeline explains the exemption. The summary in document.rs:72–86 can still imply physical rest. Preserve diagnostic credit but separately report verified, unmet, excused and unassessed conditions. Trial owner should bar a readiness pass on absent evidence and test these three cases and simultaneous system failures.

### F044

**A custom observation period does not apply to its own reference.** review_short_dwell set one second on tool.shut_down. The returned dwell changed but the baseline still contained denials 30 seconds after termination. run.rs:107–119 finishes the default observation before judge.rs:169–188 sets the override. Matching denials can then be excluded across unequal windows. document.rs:88–104 reports only the first duration. Neither built-in currently sets this override. Trial owner should resolve timing before both traversals and print each effective window. Require equal end cycles and aligned exclusions for 1, 30 and 90 s with an inert fault.

### F045

**An incomplete reference can stall the entire trial check.** bench.rs:169–184 and run.rs:82–115 wait while active with no cycle budget. The faulted trial has a limit. review_bound used an unreachable pressure wait without a timeout in a disposable simulator fixture. It remained active at the 20,000-cycle observer cutoff. This was a bounded test, not a claim of a measured infinite run. A held or blocked prerequisite can prevent all subsequent results. Runner owner should bound preparation and reference separately, name the owner and waiting node, emit an incomplete assessment and test both paths without relying on CI timeout.

## R20 records

Codex, 2026-12-31, `54914ed`. [Trace, controls and limits](reviews/R20.md) · [Reproduction](reviews/phase-e-checks.md).

### F046

**A failed RIE sequence can leave a vacuum path open.** R20 reproduces the turbo stall and unfulfilled gate closure. 49 cells have gate or roughing rest failures. A rest declaration is a check, not executable cleanup. This can expose a stopped turbo or couple paths unexpectedly. No physical result claimed. Owner notified in chat. Hold deployment. Tool and controls owners should define failure transitions for each stage including conflicting arm and valve constraints. Verify actual isolation, explicit inability to isolate and all 16 overlapping Silent cells before release.

### F047

**RIE can continue with a spinning turbo above the foreline limit.** R20 reproduces RIE-H1 for 32.35 s despite detection and process abort. Startup permissive and downstream APC fault do not enforce continuing backing pressure. The model cannot evaluate isolated exhaust. Owner notified of deployment hold. Require pump-specific engineering review and independent running protection. Test pressure rise, sensor disagreement, isolation and restart under the approved equipment envelope. Do not infer a suitable valve action from the historical simulated threshold experiment.

### F048

**Successful sequences can declare a plant state that is already false.** R19's four no-fault examples and R20 cause C show disagreement even without F029's same-cycle transition. tools/rie/behaviors/tool.json:5–10,27–35 names idle after shutdown with incompatible vacuum claims. chamber.json:194–225 tests gate and speed before reporting high vacuum. Evaporator reports pump_cold before its gauge qualifies (R21). Definitions are assessed offline. Controls owner should separate operation milestones from measured conditions, check predicates at assignment and on use, and define stale and transient behaviour. Verify all four references and pressure drift without a device fault including downstream consumers.

## R21 records

Codex, 2027-01-01, `54914ed`. [Trace, controls and limits](reviews/R21.md) · [Reproduction](reviews/phase-e-checks.md).

### F049

**Manual Regen can connect a cold cryo pump to the backing line.** review_cold_regen on the simulated task confirmed the high-vacuum valve initially blocks Regen. After that valve closed, the request succeeded with modeled temperature 15 K and Regen position 1. tools/evaporator/trials.toml:77–87 forbids this combination below 25 K immediately. devices.toml:216–231 checks only two valves. crates/vc-rt/tests/evaporator.rs:295–306 expects this command to work. This is separate from a stuck actuator and was acknowledged in Goal 23. No gateway privilege or equipment damage inferred. Equipment and controls owners must reconcile the hazard and command policy, verify transition and continuous conditions including invalid temperature, and test manual and behaviour paths with independent position observations.

### F050

**A successful park and passing trial can coexist with continuing modeled rotation.** In review_parking the evaporator task reported Succeeded, Parked and contactor Off while the model still turned at 7.5 rpm. The exact approved runs_on point before park_dome also passes D, reporting a fault at 28.33 s after nominal completion at 15.55 s and 7.5 rpm at dwell end. vc-device/src/drive.rs:308–330 declares rest by timer, clears pulse history and waits for two subsequent pulses to fault. The manual stop probe sampled Stopped four times during continued 30 rpm rotation. F043 explains the passing verdict. The model omits contactor power effects. This establishes a false completion path under continued motion, without proving movement after real isolation. Owner notified in chat. Hold applications relying on this indication. Motion owner should separate stop requested, position estimated and verified standstill. Test coast, ongoing pulses, sensor loss and welded contact feedback at minimum and maximum load. Require independent physical evidence before dependent actions.

## R22 records

Codex, 2027-01-01, `54914ed`. [Trace, controls and limits](reviews/R22.md) · [Reproduction](reviews/phase-e-checks.md).

### F051

**Matching trial files do not establish who approved the baseline.** G23-10 and D225 reserve approval to a human. xtask/src/trials.rs:150–165,604–637 requires Linux and an up-to-date report, then records the date, authored digest and classes. vc-trials/src/approval.rs:33–54,139–168 stores no approver identity or release binding. This checks content consistency. Repository instructions govern agents. No unauthorised approval observed or attempted and external review controls are unknown. Release owner should require independent identified review tied to the immutable build, station inputs and result delta. Test rejection of unattested changes and stale attestations independently of merge-job status (F006).

## R23 records

### F052

**Serial loopback can return success after failing to restore settings.** vc-igh-sys/examples/serial_loopback.rs:169–207,420–447 and final Ok. The guard retries and checks the two changed settings, then only prints a failure in Drop. A successful exchange followed by unsuccessful restoration still returns success. Source inspection only. Bench owner should propagate explicit restore and readback failure, retain unwind fallback and test both writes independently with a fake master. Keep a station out of service until its settings are reconciled.

## R24 records

### F053

**Changing a role password leaves an existing session authorised.** vc-gateway/src/session.rs:5–35 stores name and level alone. Operator app.rs:1364–1383 saves and logs a password change without invalidating a matching session. gateway.rs:2824–2858 consumes the supplied level. New logins reread users.toml. Existing sessions have no credential generation to compare, even with idle expiry disabled. This is a production revocation gap distinct from F038. Access owner should define reset and disable semantics, invalidate affected sessions at admission, reconcile queued actions and confirm release of overrides. Test role changes with two synthetic clients and one unrelated role.

### F054

**An absent target access policy selects built-in permissions.** vc-host/src/locations.rs:104–113,329 onward selects the default target file by existence. access.rs:21–38 warns and returns defaults when no policy is selected. An invalid selected file instead stops startup. A replacement station missing a stricter site policy can therefore start with different permissions. This is intentional fallback, with no evidence of an actual site incident. Installation owner should bind an explicit policy choice and revision to each release. Test missing, unreadable, different and explicitly approved default policies before enabling commands.

## R25 records

### F055

**Rows evicted before run opening leave a zero loss count.** vc-gateway/src/recorder.rs:429–475 evicts the oldest early row without carrying a loss marker to Open. R25 submitted 16,385 rows before Open. The file started at 100 ms with 16,384 rows and lost_rows zero. The 16,384-row control started at zero. results.rs:375 checks loss near the window only when loss was counted. A wrong result was not demonstrated. Data owner should retain loss by system and run or mark completeness unknown. Test interleaved starts, delayed Open, overflow and result exclusion.

### F056

**The soak utility can pass without measuring a cycle.** vc-rt/examples/soak.rs:25–47,65–88 accepts zero duration and checks only overruns and optional latency. Release soak --seconds 0 printed cycle 0 and returned success locally. The threshold also truncates nanoseconds before comparison. Platform owner should require sufficient elapsed time and fresh samples, compare at full resolution and test empty, stale, at-limit and one-nanosecond-over inputs. Historical long runs are not invalidated by this control.

### F057

**Trial cost example undercounts the current suite.** vc-trials/examples/trials_cost.rs:1–11,29–83,95–144 uses fixed lists for the earlier step 23.3 experiment while describing the count as exact. It reports 41,332 trials, 5,186 fewer than the Linux check at the same revision. This does not reduce the coverage of the real check. Verification owner should derive counts from the actual planner or label the historical workload explicitly. Compare counts after adding a case to one fixture before using projections to size CI.

## R26 records

### F058

**Bench installer can remove the working master before its replacement builds.** docs/target-setup.sh:43–100 checks prerequisites then stops the service and can purge earlier packages before fetching, building or installing the candidate. A later build failure has no automatic restoration step. README.md:229–239 describes removal. This is a documented bench setup path and unsuitable for in-place production upgrades. No installer executed. Release engineer should stage a verified compatible replacement and retain a tested rollback image before taking down a station. Demonstrate recovery from offline dependency and kernel build failure on a disposable target clone.
