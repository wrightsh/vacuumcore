# Goal 20 — A simulated plasma that has to be struck

Status: done, steps 20.1 to 20.5; version 0.20.0 (2026-12-30). Written
2026-12-25; the user accepted the scope and every row of "Settled" the same
day (D197 to D200).

Written against the repository at 0.16.0 with Goal 19 done to step 19.9
(PR #170).

## Where this stands (for whoever picks it up)

- The section is `SimPlasma` in `crates/vc-config/src/bus.rs`, the model
  `Plasma` in `crates/vc-sim/src/sim.rs`, and what the demo does with it is
  in `crates/vc-gateway/tests/demo_faults.rs`.
- Tests that hold the chamber's readings by force use
  `vc_config::demo_bus_without_plasma()`: a forced reading does not change
  the pressure the plasma is in.
- A step strikes at a pressure of its own and then goes to the step's
  (D200), so that Retry strikes again ("Found").

## Why

In the simulator RF is a plasma. The match of Goal 19 tunes whenever there
is forward power, at any pressure, so a strike preset makes no difference
and a strike cannot fail but by a fault. On a tool those are what goes wrong
first. This goal gives the simulator a plasma that is lit or is not.

Only the simulator and the demo tool change. No device, behavior node, or
interlock does, and nothing is added to the cyclic task. It is no plasma
model: it gives a recipe the right reasons to fail, not the right numbers.

## What it does

The plasma is **lit** or **dark**, and starts dark.

1. **Pressure.** It lights at or above `strike_pressure`, and goes out below
   `sustain_pressure`. In between it stays as it is.
2. **Power.** It lights at or above `strike_power_pct` of forward power, and
   goes out when less than `sustain_power_pct` is delivered, which is forward
   less reflected. RF off puts it out by this rule, and so does a match that
   is far enough from its point.
3. **Dark, nearly all is reflected:** `dark_reflected_pct`, wherever the
   match is. Lit, it is what it is today: the generator's share plus the
   match's distance from its matched point.
4. **The match has to be near the strike position.** It lights only with both
   capacitors within `within` of `strike`. Dark, a match in auto does not find
   its matched point: it goes to `dark`, or stays where it is if that is left
   out.
5. **A delay.** All of the above must hold for `strike_delay_ms` without a
   break before it lights. The time is fixed, so that a run is the same every
   time.

### In the bus file

```toml
[[sim.plasma]]
generator = "do.ch6"          # the [[sim.rf]] that feeds it, by its rf_on
chamber = "ai.ch1.value"      # the [[sim.chamber]] it is in, by its gauge
strike_pressure = 0.015       # Torr, the chamber's true pressure
sustain_pressure = 0.005
highest_pressure = 10.0       # above it, it neither lights nor stays lit
strike_power_pct = 2.4        # % of the generator's full power: 30 W here
sustain_power_pct = 0.8       # 10 W here
strike_delay_ms = 200
dark_reflected_pct = 95.0

[sim.plasma.match]            # only with a [[sim.match]] on the generator
strike = { load = 45.0, tune = 58.0 }
within = 5.0                  # % of travel, for each capacitor
dark = { load = 50.0, tune = 50.0 }   # left out: it stays where it is
```

- Power is in % because the simulator's generator knows volts, not watts, as
  the least power a match tunes at is today.
- Refused by name: an unknown generator or chamber; a second plasma on
  either; a sustain value above its strike value; `highest_pressure` not
  above `strike_pressure`; a percentage outside 0 to 100; and
  `[sim.plasma.match]` with no match on the generator. A match with a plasma
  and no such section lights at any position.
- **With no `[[sim.plasma]]` nothing changes,** to the last bit of an input.

### In the cycle

The three layers of D187 stay:

- **Actuation:** the match tunes while the plasma was lit at the end of the
  last cycle; dark, with RF on, it goes to `dark`; with RF off to `rf_off`,
  as today.
- **Physics:** after the chambers' pressures, one step of the plasma: one
  state and one counter, some comparisons, no allocation. Then the
  generator's reflected share is set from it.
- **Sensing:** nothing new. Reflected power is the only input that shows it.

The plant gains a part, the plasma, with true values `lit` (0 or 1) and
`striking` (ms towards the delay), so that a test, and later the simulator
window and the trials, can read what the tool cannot. `NOT_MODELLED` changes
its line on plasma.

### Faults

| Fault | On | Layer | Value | What it does |
|---|---|---|---|---|
| `dark` | the generator's RF output | physics | | the plasma goes out, and does not light |
| `strikes_at` | the same | physics | 0 to 10 Torr | takes the place of `strike_pressure`, as in a chamber that has got harder to strike |

The generator's `reflected_pct` still sets the whole share, over all of this.
It changes what is reflected, and so can put the plasma out.

## In the demo tool

Strike at 15 mTorr and sustain to 5 mTorr, as the user accepted. Then, as first designed; D200 has since taken the place of the
strike step in `descum`:

| Recipe | Today | With the plasma | Proposed |
|---|---|---|---|
| `descum` | auto, 10 mTorr, 500 W | does not light: 10 mTorr is too low, and the match waits at 50 / 50, too far from the strike position. The generator faults on reflected power | a new step before it: strike at 20 mTorr and 150 W for 3 s, held at 45 / 58, then 10 mTorr |
| `oxide_etch` | strikes at 20 mTorr and 50 W | lights. If it did not, 47 W would be reflected and the generator allows 100 W, so its step would run to its end dark | strike at 150 W, so that a failed one is held in the step it fails in |

Measured on the simulator, 2026-12-25, with such a strike step before the
descum:

- RF comes on at 20.7 mTorr. Going from 20 to 10 mTorr with RF on, the
  chamber dips to 8.6 mTorr, so 5 mTorr leaves room.
- `oxide_etch` stays between 19.7 and 20.9 mTorr with RF on.

A good strike at 150 W reflects more than 100 W for about 0.15 s by
calculation, and `reflected_ms` is 500, so it is no fault.

Several tests count the steps of `descum`, and change with it. A station's
saved recipes stay as they are, and a saved `descum` then does not light.

## What a person can try with it

- A strike at process pressure: refused by the plasma, not by a rule.
- A process pressure too low, or a pressure that dips: the plasma goes out in
  the step, and the generator holds it.
- `do.ch6:dark@60`: the plasma goes out 60 s after the start.

## An ICP

The same rules with other numbers serve a coil with no bias: a strike
pressure of about 10 mTorr by the user's experience, a lower sustain
pressure, and more power. What is left out is its second mode. It lights
dimly, coupled by the coil's voltage, and jumps to a dense plasma above some
power, with another matched point, and back at a lower one. So the state is
written as an enum, not a flag, and a third state with a matched point of its
own can be added without changing the bus files of today.

## Not in this goal

- The matched point moving with pressure or power, and DC bias (rules 6 and
  7 of the discussion). Their numbers would be guesses until there is a match
  to compare with.
- A breakdown curve, gap, gas, chemistry, sheaths, or impedances. More power
  does not strike at a lower pressure here.
- Chance: every strike with the same inputs is the same.
- Anything in VacuumCore that says "lit". No input tells it (MATCH-A10).
- A limit on DC bias. See "DC bias" in `ROADMAP.md`.

## Files that change

`crates/vc-config/src/bus.rs` (the section), `crates/vc-sim/src/sim.rs`,
`sim/plant.rs`, and `fault.rs` (the model, its part, its faults),
`crates/vc-host/src/sim_list.rs`, `tools/rie/bus.toml`, the two recipes, and
their tests. The bus file gains a section; no file changes its meaning.

## Steps

- [x] **20.1 This document, the decisions, the roadmap.**
  *Check:* the user has accepted or changed each row of what was "To settle" (rows 3 to 11 of
  "Settled", 2026-12-25).
- [x] **20.2 The bus file:** the section and what it refuses.
- [x] **20.3 The model and its faults,** in `vc-sim`.
  *Check:* each rule has a test that fails without it; a bus file with no
  plasma gives the same inputs as before; `--sim-list` shows it; `sim_cost`.
- [x] **20.4 The demo tool:** the section and the two recipes.
  *Check:* through the whole task: both recipes light and succeed; each
  fails when struck too low or with `dark`, and is held in the strike step. The user runs both on screen.
  *Result (2026-12-26):* the user ran `descum` on screen with the oxygen
  lost at 240 s and back at 270 s (two timed `max_sccm` faults). It struck
  at 20 mTorr and went down to 10; the plasma went out and the step was
  held on the generator's fault. A Retry with the oxygen still off was held
  again, on the MFC's fault. The next one struck at 20 mTorr, went back to
  10, and the recipe succeeded. `oxide_etch` was run on screen only before
  the strike pressure was added, with `dark`, and was held in its strike
  step; that it lights and succeeds is from the tests.
- [x] **20.5 Documents:** the match's document where it speaks of the
  simulator, the tool sheet, and what was found.

## Found

The first was changed, as the user chose; nothing was for the others.

1. **Retry after the strike found no plasma.** A step held for any reason has
   its RF switched off, and the plasma goes out. Retry ran that step again in
   auto, at its own pressure, and nothing lit it. The user chose a strike
   pressure for each step (D200): a step that strikes and finds RF off goes
   to it, strikes, and then goes to its own. Retry works in both recipes
   (`retry_strikes_again_before_the_steps_own_pressure`).
2. **`strike_time` cannot be too short here.** The match stays near enough
   for about 0.15 s after it is let go, and the time counts from RF `on`,
   after the ramp. The draft said that a short one would fail. A longer
   delay would show it, but a good strike then reflects for longer than the
   generator's `reflected_ms`.
3. **With `no_auto`, `descum` succeeds,** where it was held before this goal:
   it is struck at 45 / 58 %, near enough to the matched point, as finding 2
   of step 19.9 says of `oxide_etch`.

## Acceptance criteria

- With no `[[sim.plasma]]` every existing simulator test passes unchanged.
- Between the two pressures a lit plasma stays lit and a dark one dark.
- `descum` and `oxide_etch` as shipped succeed; `descum` as it is today is
  held on `reflected_high`.
- A strike that fails in either recipe is held in the step it strikes in.
- A step held after its strike runs to its end on Retry.
- The simulator stays under 10 µs a cycle on the demo tool, and the task with
  it above 1,000 times real time.

## Settled

Accepted by the user on 2026-12-25.

| # | Question | Answer |
|---|---|---|
| 1 | How much to model | Lit or dark, by rules 1 to 5 (the user, 2026-12-25) |
| 2 | The two pressures | 15 mTorr to strike, 5 mTorr to sustain (the same) |
| 3 | What keeps it lit | Delivered power, not forward, so that a match far off its point loses the plasma. Forward alone would keep it lit with everything reflected |
| 4 | A highest pressure | One number, 10 Torr. Without it the plasma lights at atmosphere |
| 5 | Powers, delay, dark reflection | 30 W, 10 W, 200 ms, 95 % |
| 6 | Where it strikes | 45 / 58 %, where `oxide_etch` holds today, within 5 % each |
| 7 | Where a match in auto goes in the dark | 50 / 50 %, where it waits with RF off. A real one may run to an end stop |
| 8 | `descum` | A strike step of 3 s before it, at 20 mTorr and 150 W. Changed the same day: a strike pressure in each step, and no strike step (D200) |
| 9 | `oxide_etch` | Strike at 150 W, not 50 W, above the generator's 100 W limit |
| 10 | The faults | `dark` and `strikes_at` |
| 11 | When | After PR #170, before the evaporator devices |

## Risks

| Risk | Mitigation |
|---|---|
| Its numbers are taken for a tool's | `--sim-list`, the bus file's comment, and this document say they are chosen |
| A recipe tuned on it strikes on it only | The match's document already says to take no strike position or time from the simulator |
| `descum` changes for everyone who learnt it | It is a demo recipe, and a tool that strikes at process pressure is the exception |
