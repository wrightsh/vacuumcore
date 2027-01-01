# Plan for the production review

## Operating assumptions to test

Start with several installations of a common release, one controller per tool, with different equipment, station data and authorised users. Include two nominally identical stations that have drifted apart. Determine which parts can be shared and which must stay local. Central orchestration, remote control and simultaneous control of several buses by one process are separate design choices. Record an alternative topology if deployment requires it.

At R02 obtain or mark unknown the actual tool mix, process limits, duty cycle, timing budget, acceptable downtime and loss of records, staffing, change authority, supported versions and applicable site requirements. Record who can decide each unknown. Continue independent work. Never invent a production threshold from a demo setting.

## Three questions for each review

1. **Implementation.** What did the goal promise, what changed later, and what does the code do under ordinary and exceptional conditions?
2. **Engineering.** Where should the responsibility live? Which assumptions survive a crash, a missed deadline, a different device or a change in ownership? How would we know if they stopped holding?
3. **Production.** How does a second team install, identify, operate, diagnose, upgrade and restore this specific tool? What prevents a local mistake propagating across installations?

## Order of work

Use the [review list](progress.md) in order. Split a large review into logged sessions. Follow an urgent dependency early and link back to the original review. Finish each phase with the indicated evidence.

| Phase | Reviews | Deliverable |
|---|---|---|
| A. Baseline | R01–03 | Reproducible build record, reconciled requirements, deployment assumptions and an independent design proposal |
| B. Control | R04–08 | Cycle and queue budgets, device and output matrices, fault and recovery traces |
| C. Authority | R09–12 | Command and ownership rules, sequencing timelines and configuration consistency evidence |
| D. Station | R13–17 | Installation and recovery walkthroughs, data guarantees and operator scenarios |
| E. Verification | R18–22 | Model limitations, trial interpretation, separate tool assessments and bench evidence gaps |
| F. Engineering | R23–27 | Maintainability, defensive controls, capacity, release process and architecture comparison |
| G. Synthesis | After R27 | Reconciled coverage, deployment decisions by tool, prioritised changes and verification plan |

## Challenge the architecture twice

In R03 first draw a design from the required physical outcomes and failure constraints. Identify what must happen every cycle, the authority for each state and which operations can wait. Write down the simplest design that could meet those needs before mapping existing crates. Then trace the current design, including process boundaries, clocks, mutable state, queue ownership and data lifetime. Check the difference between the future service in the architecture diagram and the present applications hosting control.

In R27 revisit both drawings using the evidence. Compare retaining today's process with narrower interfaces, separating a local controller from its clients, and any simpler alternative identified in R03. Test the argument for each option against the same scenarios. For each, describe timing cost, failure containment, operator recovery, command arbitration, configuration compatibility, observability, test burden and migration risk. Include the strongest argument against the preferred design and the measurement that could change the conclusion. Treat a service split as a hypothesis. Preserve proven properties and explicitly identify code that could disappear.

## Production walkthroughs

Use station A and B with separate identities and data. Use the RIE and evaporator for dissimilar configurations and copies of one tool for revision drift. Start on paper, then use isolated simulator fixtures where meaningful.

| Scenario | What to demonstrate | Lead reviews |
|---|---|---|
| Commission B with A's files or a different terminal order | Where identity, wiring, scaling and compatibility are checked before enabling commands. Which errors need independent commissioning? | R05, R13, R17 |
| Run while the GUI stops drawing, a session expires and the recorder falls behind | Who owns the run, which actions remain available and how an operator reconstructs outcomes | R04, R09, R14, R15 |
| Lose feedback mid-transition, then lose communication and restart | Distinguish last command, observation, retained instrument state and physical state. Identify deliberate steps to resume | R06–08, R11 |
| Roll out one changed recipe, setting or binary to A only | Bind run to effective versions, detect drift on B, restore A without mixing histories or applying an incompatible format | R12–14, R26 |
| Replace a failed station from backup during a shift change | Identify authoritative files, secrets handling, incomplete runs, reconciliation of hardware and evidence required for return to service | R08, R13, R24, R26 |
| Add a third tool with an unfamiliar device and no demo conventions | Count code changes, assumptions and independent checks. Identify shared regressions requiring both existing tools to be retested | R06, R18, R23, R27 |

## Completion and deployment

Complete the investigation when every brief has a conclusion or explicit evidence gap, every baseline file has a disposition, each acceptance item and decision has been reconciled or assigned an open question, and all coverage and finding IDs resolve. Record dissent and remaining uncertainty. A missing physical test may leave a deployment decision open after the code investigation closes.

For each tool and intended use, recommend **hold** for credible unresolved critical consequences or missing evidence essential to control, **restricted evaluation** for a named bounded environment with explicit limits, or **candidate for site qualification** with evidence and remaining site checks identified. Require an explicit disposition for each high finding before recommending qualification. These are review recommendations. Site owners decide commissioning and operation. Software interlocks address equipment and process behaviour. Personnel protection depends on independent hardwired provisions outside this code review.
