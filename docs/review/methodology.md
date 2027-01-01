# Conducting a review

## Establish the evidence boundary

Record reviewer, date, baseline, actual revision, local differences, platform, toolchain, features, tool folder, data fixtures and commands. Run from the repository root. Begin with these read-only checks.

```sh
base=54914ed667a4065efd9dc37cbcbb5ab0e56aa2ac
git rev-parse HEAD
git status --short
git diff --name-status "$base" -- . ':(exclude)docs/review/**'
git ls-tree -r --name-only "$base"
```

Check untracked product inputs as well. If the product differs, use `git show "$base:path"` for reading or a clean, isolated copy of the baseline for tests. Never reset a working checkout. Keep later changes in a separate delta record with affected review IDs and rerun requirements. Pin evidence to paths, symbols and baseline lines. Relative links follow the checkout.

In an isolated development environment with disposable station data and no connection to a live bus, mirror [CI](../../.github/workflows/ci.yml). Record prerequisites, elapsed time, failures, skips and any changes left by checks. Reuse a matching record across reviews. Run the first check on Linux and macOS when available. The remaining commands are the Linux release trials, with a 15-minute CI limit per tool after build.

```sh
cargo xtask ci --no-trials
cargo build --release --locked -p xtask
cargo run --quiet --release --locked -p xtask -- trials --check --tool rie
cargo run --quiet --release --locked -p xtask -- trials --check --tool evaporator
```

Separate unavailable environments from failed checks. Non-IgH CI leaves hardware paths open. Consult [target records](../target-setup.md) for historical measurements. Plan required bench observations separately with a qualified owner, exact configuration, controlled loads, measurement method and stop conditions. This review does not authorise physical commands, destructive tests, installations or changes to deployed stations.

## Work from claims to evidence

1. State one falsifiable claim at a time. Cite its source, scope, exceptions and any superseding decision. Label new production expectations as proposals.
2. Map producers and consumers, thread or process, ownership transfer, scheduling, units and time base. Identify the last point where an operation can be refused.
3. Trace one normal case through the real call sites. Trace a refusal and an interrupted case. Vary order at cycle boundaries and include a saturated queue or stale observation where relevant.
4. Compare the requested, authorised, enqueued, applied, observed, displayed and recorded states. Record which may legitimately differ and for how long. Include a counterexample to the preferred explanation.
5. Inspect tests for the exact claim, assertions, fixtures and independence. Distinguish reading a test from running it. Capture expected and observed results, including negative results. For temporary probes retain the recipe or patch and inputs with the review, never in product sources.
6. Classify evidence as source inspection, executed test, simulation, historical bench record, current bench measurement or inference. A model cannot establish physical performance. A repeated measurement needs comparable hardware, load, duration and version.
7. Record findings, strengths to preserve, competing explanations, uncovered paths and next verification. Update trackers and leave a specific restart point.

### Example investigation for R09

Can a command accepted just before the window stops drawing be reconstructed after shutdown? Follow D114 and D227 through `vc-gateway/src/{gateway,ring_drain,seat,log}.rs` under `crates/` and the host signal path. Compare an idle window with a frame stalled while holding the gateway. Identify when cycle time is captured, when the outcome becomes durable and what evidence of loss survives. Check the documented shutdown bounds against the implementation and tests. This is a question, not a finding.

## Preserve independence

Read the no-fault reference before interpreting fault cells. Record excluded observations, model blind spots, changed classifications in either direction and whether the expected result shares code with the implementation. Approved classes include known failures. Never run approval modes, write approval records, weaken expectations or edit generated device, tool or trial documents. Link existing issues before assigning new IDs.

Keep proposed fixes out of the baseline. Escalate a credible critical consequence promptly with evidence and uncertainty. Stop any experiment that could affect real equipment or user data. Keep logs free of passwords, secrets and identifying station data. Record any later fix, regression check and remaining risk against a separate revision.
