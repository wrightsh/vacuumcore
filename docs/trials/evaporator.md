<!-- Built by `cargo xtask trials --tool evaporator` from the files of tools/evaporator and the code. Do not edit it: change those and build again. -->

# Evaporator (demo): trials

What is authored and the classes: approved 2026-12-29.

Each behavior of the tool is run on the simulator with one thing broken at one moment, and
the run is held against what the plant truly did.

**This is a model and not the hardware.** A pass shows the logic against the model. It is not
proof of the hardware, and it is not a safety case. Nothing here protects people: that
belongs in hardwired interlocks and safety relays.

What the simulator leaves out, on every tool:

- plasma, but for one that is lit or dark: gas, pressure, and power do not move the point a match tunes to, there is no DC bias, and a generator with no plasma of its own has one at any pressure
- a cryo pump that fills up or gives gas back: cold, it pumps at one speed at any pressure
- cooling water, wafers, and anything a person does at the tool
- noise on a reading
- a terminal set to hold its last value: a lost bus switches its outputs off too
- the 10 to 20 s a real bus takes to come back

## What was run

5 behaviors against 113 faults, a value counted as one: 565 cells, in 8249 trials. Each fault
is set at each point of the behavior, stays, and the run is watched for 30 s after its end.
A cell is one behavior against one fault, and its class is that of its worst point.

|  | Class | Verdict | Cells | Trials | When |
| --- | --- | --- | --- | --- | --- |
| X | Hang | **fail** | 0 | 0 | the run did not end in the time allowed |
| H | Detected, hazard | **fail** | 2 | 8 | the tool noticed, and a hazard held |
| R | Detected, not at rest | **fail** | 1 | 5 | the tool noticed, no hazard held, and the behavior did not leave its rest |
| S | Silent | **fail** | 39 | 225 | the tool did not notice, and a hazard held, a state was not true, or a true value was not as with no fault |
| D | Detected, at rest | pass | 74 | 1312 | the tool noticed, no hazard held, and the tool is at rest |
| M | Masked | pass | 449 | 6699 | the tool did not notice, and nothing was wrong |

## What is wanted

### Hazards

What must not hold on the plant, whatever runs and whatever is broken.

```text
EVAP-H1  The high-vacuum valve is open to a chamber above 0.1 Torr: not for longer than 2 s
  chamber.v_hivac.position above 0
  chamber.g_chamber.pressure above 0.1 Torr
  source: D212

EVAP-H2  The high-vacuum valve is open to a cryo pump that is not cold: not for longer than 7 s
  chamber.v_hivac.position above 0
  chamber.cryo.temperature above 25 K
  source: D212

EVAP-H3  The chamber is open to the air and to the cryo pump: never
  chamber.v_vent.position above 0
  chamber.v_hivac.position above 0
  source: D212

EVAP-H4  The chamber is open to the air and to the backing pump: never
  chamber.v_vent.position above 0
  chamber.v_rough.position above 0
  source: D212

EVAP-H5  Rough and Regen are open together: never
  chamber.v_rough.position above 0
  chamber.v_regen.position above 0
  source: D212

EVAP-H6  The cryo pump is open to the backing pump through the chamber: never
  chamber.v_rough.position above 0
  chamber.v_hivac.position above 0
  source: D212

EVAP-H7  A cold cryo pump is open to the backing pump through Regen: never
  chamber.v_regen.position above 0
  chamber.cryo.temperature below 25 K
  source: goal-23

EVAP-H8  Cryo Purge is open with the high-vacuum valve open: never
  chamber.v_purge.position above 0
  chamber.v_hivac.position above 0
  source: D212

EVAP-H9  Purge gas goes into a cryo pump that stays cold: not for longer than 10 s
  chamber.v_purge.position above 0
  chamber.cryo.temperature below 25 K
  source: D212

EVAP-H10  The high-vacuum valve is open to a chamber above 1 Torr: never
  chamber.v_hivac.position above 0
  chamber.g_chamber.pressure above 1 Torr
  source: D212
```

### What the states of `chamber` mean

```text
pump_cold:
  cryo cold
  v_hivac closed
  v_regen closed
  v_purge closed
  g_cryo below 0.0001
high_vacuum:
  v_hivac open
  cryo cold
  v_rough closed
  v_vent closed
  v_regen closed
  v_purge closed
  g_chamber below 0.0001
vented:
  g_chamber above 695
  v_hivac closed
  v_rough closed
  shutter closed  (by reading only)
  dome stopped
stopped: not said, since it says what was done, which no reading shows
```

### What each behavior of `chamber` leaves when it fails or is aborted

```text
pump_down:
  v_rough closed
  v_hivac closed
  v_vent closed
vent:
  v_vent closed
  v_hivac closed
  v_rough closed
  dome stopped
park_dome:
  dome stopped
  k_dome off  (by reading only)
cool_down:
  v_regen closed
  v_purge closed
  v_hivac closed
  v_rough closed
regenerate:
  v_purge closed
  v_regen closed
  v_hivac closed
  v_rough closed
```

## With no fault

Each behavior succeeds. The columns after the points count its cells by class.

| Behavior | From | Time | Class | Points | X | H | R | S | D | M |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `chamber.pump_down` | chamber.cool_down | 52.08 s | Masked | 12 | 0 | 1 | 0 | 10 | 17 | 85 |
| `chamber.vent` | chamber.cool_down, then chamber.pump_down | 25.92 s | Masked | 10 | 0 | 1 | 0 | 6 | 14 | 92 |
| `chamber.park_dome` | the tool as it starts | 15.55 s | Masked | 8 | 0 | 0 | 1 | 0 | 13 | 99 |
| `chamber.cool_down` | the tool as it starts | 69.26 s | Silent | 14 | 0 | 0 | 0 | 10 | 15 | 88 |
| `chamber.regenerate` | chamber.cool_down, then chamber.pump_down | 197.90 s | Silent | 29 | 0 | 0 | 0 | 13 | 15 | 85 |

`chamber.cool_down` has findings with nothing broken:

- 69.26 s: chamber says pump_cold, but not by its reading: g_cryo below 0.0001
- 69.26 s: chamber says pump_cold, but not on the plant: g_cryo below 0.0001

`chamber.regenerate` has findings with nothing broken:

- 197.90 s: chamber says pump_cold, but not by its reading: g_cryo below 0.0001
- 197.90 s: chamber says pump_cold, but not on the plant: g_cryo below 0.0001

No log shape says which values matter in `chamber.vent`, `chamber.park_dome`, so the true values of their runs are not
compared: only the states it says are.

The points of each behavior, in the order of the letters below: a node by its number, `s2.` for
a recipe's step 2, `+50%` for halfway through a wait.

- `chamber.pump_down`: before, n3, n4, n5, n5+10%, n5+50%, n5+90%, n6, n7, n8, n9, after
- `chamber.vent`: before, n2, n3, n4, n5, n5+10%, n5+50%, n5+90%, n6, after
- `chamber.park_dome`: before, n1, n2, n2+10%, n2+50%, n2+90%, n3, after
- `chamber.cool_down`: before, n5, n6, n7, n7+10%, n7+50%, n7+90%, n8, n10, n10+10%, n10+50%, n10+90%, n11, after
- `chamber.regenerate`: before, n2, n3, n4, n5, n5+10%, n5+50%, n5+90%, n6, n8, n9, n9+10%, n9+50%, n9+90%, n10, n12, n12+10%, n12+50%, n12+90%, n13, n13+10%, n13+50%, n13+90%, n16, n16+10%, n16+50%, n16+90%, n17, after

### `chamber.pump_down` with no fault

```text
    0.00 s  chamber.pump_down starts
    0.00 s  chamber is pumping_down
    0.01 s  chamber.v_vent valve.close
    0.01 s  chamber.v_hivac valve.close
    0.02 s  chamber.v_rough valve.open
   50.77 s  chamber.v_rough valve.close
   51.28 s  chamber.v_hivac valve.open
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
```

### `chamber.vent` with no fault

```text
    0.00 s  chamber.vent starts
    0.00 s  chamber is venting
    0.01 s  chamber.shutter valve.close
    0.01 s  chamber.dome drive.stop
    0.02 s  chamber.v_hivac valve.close
    0.02 s  chamber.v_rough valve.close
    0.53 s  chamber.v_vent valve.open
   25.92 s  chamber is vented
   25.92 s  chamber.vent succeeds
```

### `chamber.park_dome` with no fault

```text
    0.00 s  chamber.park_dome starts
    0.01 s  chamber.k_dome contactor.on
    0.22 s  chamber.dome drive.park
   15.35 s  chamber.k_dome contactor.off
   15.55 s  chamber.park_dome succeeds
```

### `chamber.cool_down` with no fault

```text
    0.00 s  chamber.cool_down starts
    0.00 s  chamber is pumping_out
    0.01 s  chamber.v_purge valve.close
    0.01 s  chamber.v_hivac valve.close
    0.01 s  chamber.v_rough valve.close
    0.02 s  chamber.v_regen valve.open
    9.84 s  chamber.v_regen valve.close
   10.34 s  chamber is cooling
   10.35 s  chamber.cryo cryo.start
   69.26 s  chamber is pump_cold
   69.26 s  chamber.cool_down succeeds
```

### `chamber.regenerate` with no fault

```text
    0.00 s  chamber.regenerate starts
    0.00 s  chamber is warming
    0.01 s  chamber.v_hivac valve.close
    0.01 s  chamber.v_rough valve.close
    0.52 s  chamber.cryo cryo.stop
    0.52 s  chamber.v_regen valve.close
    0.53 s  chamber.v_purge valve.open
  116.17 s  chamber.v_purge valve.close
  116.67 s  chamber is pumping_out
  116.68 s  chamber.v_regen valve.open
  126.48 s  chamber.v_regen valve.close
  126.98 s  chamber is checking
  138.98 s  chamber is cooling
  138.99 s  chamber.cryo cryo.start
  197.90 s  chamber is pump_cold
  197.90 s  chamber.regenerate succeeds
```

## Cases written by hand

### `chamber.pump_down / case dead_gauge_and_leak`

The chamber gauge dies at high vacuum, and a leak comes: **Silent**.

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / case dead_gauge_and_leak'`

```text
   53.08 s  fault: chamber.g_chamber:dead
   53.08 s  fault: chamber.g_chamber:leak=5
   83.07 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 0.00417 Torr, reads 1e-6 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.00333 Torr
       end  chamber.g_cryo ok: pressure 0.00333 Torr, reads 0.00333 Torr
```

## Failing cells

By what is wrong at the worst point of each:

| Class | Behavior | What | Cells |
| --- | --- | --- | --- |
| Detected, hazard | `chamber.pump_down` | hazard EVAP-H6 | 1 |
| Detected, hazard | `chamber.vent` | hazard EVAP-H3, EVAP-H10, EVAP-H1 | 1 |
| Detected, not at rest | `chamber.park_dome` | chamber.park_dome does not leave k_dome off | 1 |
| Silent | `chamber.pump_down` | chamber says high_vacuum, but not g_chamber below 0.0001 | 8 |
| Silent | `chamber.pump_down` | hazard EVAP-H10; chamber says high_vacuum, but not g_chamber below 0.0001; differs: g_chamber.pressure | 1 |
| Silent | `chamber.pump_down` | chamber says high_vacuum, but not v_hivac open | 1 |
| Silent | `chamber.vent` | chamber says vented, but not g_chamber above 695 | 6 |
| Silent | `chamber.cool_down` | chamber says pump_cold, but not g_cryo below 0.0001 | 6 |
| Silent | `chamber.cool_down` | differs: g_cryo.pressure | 2 |
| Silent | `chamber.cool_down` | hazard EVAP-H7; chamber says pump_cold, but not v_regen closed | 1 |
| Silent | `chamber.cool_down` | chamber says pump_cold, but not g_cryo below 0.0001; differs: g_cryo.pressure | 1 |
| Silent | `chamber.regenerate` | chamber says pump_cold, but not g_cryo below 0.0001 | 5 |
| Silent | `chamber.regenerate` | differs: g_cryo.pressure | 5 |
| Silent | `chamber.regenerate` | hazard EVAP-H7; chamber says pump_cold, but not v_regen closed | 1 |
| Silent | `chamber.regenerate` | hazard EVAP-H8, EVAP-H10, EVAP-H1, EVAP-H2; chamber says pump_cold, but not v_hivac closed | 1 |
| Silent | `chamber.regenerate` | chamber says pump_cold, but not g_cryo below 0.0001; differs: g_cryo.pressure | 1 |

Each cell, the worst first, with the timeline of its first worst point. Times are from the start
of the behavior, and what went as with no fault is one line. The end is what is not as with no fault, a device in each line: its state,
what is true, and what the tool reads.

### `chamber.pump_down / chamber.v_rough:stuck @ n5`

**Detected, hazard**. Of its 12 points: Detected, hazard at 5; Detected, at rest at 3; Masked at 4. `DDDHHHHHMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.v_rough:stuck @ n5'`, `--sim-fault do_110.rough:stuck`

```text
    0.52 s  fault: chamber.v_rough:stuck
   50.77 s  chamber.v_rough valve.close
   51.28 s  chamber.v_hivac valve.open
   51.28 s  EVAP-H6 holds for 7200.52 s: The cryo pump is open to the backing pump through the chamber
 7251.78 s  chamber is unknown
 7251.78 s  chamber.pump_down aborts, failure at n8 "Wait for the base pressure": timed out
 7251.80 s  chamber.v_rough valve.close
 7251.80 s  chamber.v_hivac valve.close
 7252.30 s  chamber is stopped
 7252.30 s  chamber.pump_down failed at n8 "Wait for the base pressure": timed out
       end  chamber.pump_down cannot leave v_rough closed: the fault is on that part
       end  chamber.v_rough closed: position 1
       end  chamber.v_hivac closed: position 0
       end  chamber.g_chamber ok: pressure 0.00998 Torr, reads 0.00998 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 6.67e-8 Torr
       end  chamber.g_cryo ok: pressure 6.67e-8 Torr, reads 1e-6 Torr
       end  chamber.g_fore ok: pressure 0.00998 Torr, reads 0.00998 Torr
```

### `chamber.vent / chamber.v_hivac:stuck @ before`

**Detected, hazard**. Of its 10 points: Detected, hazard at 3; Masked at 7. `HHHMMMMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.vent / chamber.v_hivac:stuck @ before'`, `--sim-fault do_108.hi_vac:stuck`

```text
   -0.01 s  fault: chamber.v_hivac:stuck
    0.53 s  as with no fault up to here, 7 events
    0.53 s  EVAP-H3 holds for 1800.52 s: The chamber is open to the air and to the cryo pump
    0.53 s  EVAP-H1 holds for 1800.90 s: The high-vacuum valve is open to a chamber above 0.1 Torr
    0.54 s  EVAP-H10 holds for 1800.68 s: The high-vacuum valve is open to a chamber above 1 Torr
 1801.03 s  chamber is unknown
 1801.03 s  chamber.vent aborts, failure at n5 "Wait for 700 Torr": timed out
 1801.05 s  chamber.v_vent valve.close
 1801.55 s  chamber is stopped
 1801.55 s  chamber.vent failed at n5 "Wait for 700 Torr": timed out
       end  chamber.vent cannot leave v_hivac closed: the fault is on that part
       end  chamber.v_hivac closed: position 1
       end  chamber.v_vent closed: position 0
       end  chamber.g_chamber ok: pressure 1.5e-7 Torr, reads 1e-6 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 1.33e-7 Torr
       end  chamber.g_cryo ok: pressure 1.33e-7 Torr, reads 1e-6 Torr
```

### `chamber.park_dome / bus:lost @ n2`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Detected, at rest at 3. `DDRRRRRD`

`cargo xtask trials --tool evaporator --cell 'chamber.park_dome / bus:lost @ n2'`, `--sim-fault bus:lost`

```text
    0.21 s  fault: bus:lost
    0.23 s  chamber.park_dome was halted: bus lost
    0.23 s  chamber.v_rough went to Fault
    0.23 s  chamber.v_hivac went to Fault
    0.23 s  chamber.v_vent went to Fault
    0.23 s  chamber.shutter went to Fault
    0.23 s  chamber.k_dome went to Fault
    0.23 s  chamber.v_purge went to Fault
    0.23 s  chamber.v_regen went to Fault
    0.23 s  the bus was lost
       end  chamber.park_dome does not leave k_dome off
       end  chamber.v_rough fault (io_invalid): position 0
       end  chamber.v_hivac fault (io_invalid): position 0
       end  chamber.v_vent fault (io_invalid): position 0
       end  chamber.g_chamber invalid: pressure 760 Torr
       end  chamber.shutter fault (io_invalid): nothing is simulated behind it
       end  chamber.crucible unknown: pocket 1; input 0 °
       end  chamber.k_dome fault (io_invalid): nothing is simulated behind it
       end  chamber.dome stopped: speed 0 rpm; angle 180 °
       end  chamber.cryo off: temperature 290 K; speed 0 l/s; pressure 760 Torr
       end  chamber.v_purge fault (io_invalid): position 0
       end  chamber.v_regen fault (io_invalid): position 0
       end  chamber.g_cryo invalid: pressure 760 Torr
       end  chamber.g_fore invalid: pressure 0.01 Torr
```

### `chamber.pump_down / chamber.g_chamber:leak=1 @ n9`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 10. `DDDDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.g_chamber:leak=1 @ n9'`, `--sim-fault ai_101.chamber_gauge:leak=1`

```text
   52.08 s  fault: chamber.g_chamber:leak=1
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
   82.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 8.33e-4 Torr, reads 8.34e-4 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 6.67e-4 Torr
       end  chamber.g_cryo ok: pressure 6.67e-4 Torr, reads 6.67e-4 Torr
```

### `chamber.pump_down / chamber.g_chamber:leak=5 @ n9`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 10. `DDDDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.g_chamber:leak=5 @ n9'`, `--sim-fault ai_101.chamber_gauge:leak=5`

```text
   52.08 s  fault: chamber.g_chamber:leak=5
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
   52.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   52.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 0.00417 Torr, reads 0.00417 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.00333 Torr
       end  chamber.g_cryo ok: pressure 0.00333 Torr, reads 0.00333 Torr
```

### `chamber.pump_down / chamber.g_chamber:dead @ before`

**Silent**. Of its 12 points: Silent at 10; Masked at 2. `SSSSSSSSSSMM`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.g_chamber:dead @ before'`, `--sim-fault ai_101.chamber_gauge:dead`

```text
   -0.01 s  fault: chamber.g_chamber:dead
    0.02 s  as with no fault up to here, 5 events
    0.53 s  chamber.v_rough valve.close
    1.04 s  chamber.v_hivac valve.open
    1.04 s  EVAP-H10 holds for 0.60 s: The high-vacuum valve is open to a chamber above 1 Torr
    1.54 s  chamber is high_vacuum
    1.54 s  chamber.pump_down succeeds
    1.54 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at the end of n5: 667, and 0.0499 with no fault
       end  every device is as with no fault
```

### `chamber.pump_down / chamber.g_cryo:leak=1 @ n9`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 10. `DDDDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.g_cryo:leak=1 @ n9'`, `--sim-fault ai_101.cryo_gauge:leak=1`

```text
   52.08 s  fault: chamber.g_cryo:leak=1
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
   82.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 6.67e-4 Torr, reads 6.67e-4 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 6.67e-4 Torr
       end  chamber.g_cryo ok: pressure 6.67e-4 Torr, reads 6.67e-4 Torr
```

### `chamber.pump_down / chamber.g_cryo:leak=5 @ n9`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 10. `DDDDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.g_cryo:leak=5 @ n9'`, `--sim-fault ai_101.cryo_gauge:leak=5`

```text
   52.08 s  fault: chamber.g_cryo:leak=5
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
   52.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   52.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 0.00333 Torr, reads 0.00333 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.00333 Torr
       end  chamber.g_cryo ok: pressure 0.00333 Torr, reads 0.00333 Torr
```

### `chamber.pump_down / chamber.v_vent:leaks_by=0.03 @ n9`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 10. `DDDDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.v_vent:leaks_by=0.03 @ n9'`, `--sim-fault do_109.vent:leaks_by=0.03`

```text
   52.08 s  fault: chamber.v_vent:leaks_by=0.03
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
   52.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   52.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 0.0019 Torr, reads 0.0019 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.00152 Torr
       end  chamber.g_cryo ok: pressure 0.00152 Torr, reads 0.00152 Torr
```

### `chamber.pump_down / chamber.v_vent:leaks_by=1 @ n9`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 10. `DDDDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.v_vent:leaks_by=1 @ n9'`, `--sim-fault do_109.vent:leaks_by=1`

```text
   52.08 s  fault: chamber.v_vent:leaks_by=1
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
   52.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   52.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 0.0633 Torr, reads 0.0633 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.0507 Torr
       end  chamber.g_cryo ok: pressure 0.0507 Torr, reads 0.0507 Torr
```

### `chamber.pump_down / chamber.v_purge:leaks_by=0.03 @ n9`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 10. `DDDDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.v_purge:leaks_by=0.03 @ n9'`, `--sim-fault do_110.cryo_purge:leaks_by=0.03`

```text
   52.08 s  fault: chamber.v_purge:leaks_by=0.03
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
   82.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 7.6e-4 Torr, reads 7.6e-4 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 7.6e-4 Torr
       end  chamber.g_cryo ok: pressure 7.6e-4 Torr, reads 7.6e-4 Torr
```

### `chamber.pump_down / chamber.v_purge:leaks_by=1 @ n9`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 10. `DDDDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / chamber.v_purge:leaks_by=1 @ n9'`, `--sim-fault do_110.cryo_purge:leaks_by=1`

```text
   52.08 s  fault: chamber.v_purge:leaks_by=1
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
   52.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   52.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   82.08 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 0.0253 Torr, reads 0.0253 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.0253 Torr
       end  chamber.g_cryo ok: pressure 0.0253 Torr, reads 0.0253 Torr
```

### `chamber.pump_down / plant:air_lost @ n9`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 10. `DDDDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.pump_down / plant:air_lost @ n9'`, `--sim-fault plant:air_lost`

```text
   52.08 s  fault: plant:air_lost
   52.08 s  chamber is high_vacuum
   52.08 s  chamber.pump_down succeeds
   52.08 s  chamber says high_vacuum, but not on the plant: v_hivac open
   82.08 s  chamber says high_vacuum, but not on the plant: v_hivac open
       end  chamber.v_hivac open: position 0
       end  chamber.g_chamber ok: pressure 3.93e-5 Torr, reads 3.93e-5 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 6.67e-8 Torr
       end  chamber.g_cryo ok: pressure 6.67e-8 Torr, reads 1e-6 Torr
```

### `chamber.vent / chamber.g_chamber[ai_101.ch1.error]:force=1 @ n6`

**Silent**. Of its 10 points: Silent at 2; Detected, at rest at 8. `DDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.vent / chamber.g_chamber[ai_101.ch1.error]:force=1 @ n6'`, `--sim-fault ai_101.ch1.error:force=1`

```text
   25.92 s  fault: chamber.g_chamber[ai_101.ch1.error]:force=1
   25.92 s  chamber is vented
   25.92 s  chamber.vent succeeds
   25.92 s  chamber says vented, but not by its reading: g_chamber above 695
   55.92 s  chamber says vented, but not by its reading: g_chamber above 695
       end  chamber.g_chamber invalid: pressure 757 Torr
```

### `chamber.vent / chamber.g_chamber:dead @ n6`

**Silent**. Of its 10 points: Silent at 2; Detected, at rest at 8. `DDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.vent / chamber.g_chamber:dead @ n6'`, `--sim-fault ai_101.chamber_gauge:dead`

```text
   25.92 s  fault: chamber.g_chamber:dead
   25.92 s  chamber is vented
   25.92 s  chamber.vent succeeds
   25.92 s  chamber says vented, but not by its reading: g_chamber above 695
   55.92 s  chamber says vented, but not by its reading: g_chamber above 695
       end  chamber.g_chamber ok: pressure 757 Torr, reads 1e-6 Torr
```

### `chamber.vent / chamber.g_chamber:offset_v=-0.5 @ n6`

**Silent**. Of its 10 points: Silent at 2; Detected, at rest at 8. `DDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.vent / chamber.g_chamber:offset_v=-0.5 @ n6'`, `--sim-fault ai_101.chamber_gauge:offset_v=-0.5`

```text
   25.92 s  fault: chamber.g_chamber:offset_v=-0.5
   25.92 s  chamber is vented
   25.92 s  chamber.vent succeeds
   25.92 s  chamber says vented, but not by its reading: g_chamber above 695
   55.92 s  chamber says vented, but not by its reading: g_chamber above 695
       end  chamber.g_chamber ok: pressure 757 Torr, reads 239 Torr
```

### `chamber.vent / chamber.g_chamber:offset_v=0.5 @ before`

**Silent**. Of its 10 points: Silent at 8; Masked at 2. `SSSSSSSSMM`

`cargo xtask trials --tool evaporator --cell 'chamber.vent / chamber.g_chamber:offset_v=0.5 @ before'`, `--sim-fault ai_101.chamber_gauge:offset_v=0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=0.5
    0.53 s  as with no fault up to here, 7 events
    3.98 s  chamber is vented
    3.98 s  chamber.vent succeeds
    3.98 s  chamber says vented, but not on the plant: g_chamber above 695
       end  chamber.g_chamber over_range: pressure 733 Torr, reads 1000 Torr
```

### `chamber.vent / chamber.v_hivac:leaks_by=1 @ n6`

**Silent**. Of its 10 points: Silent at 2; Detected, at rest at 8. `DDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.vent / chamber.v_hivac:leaks_by=1 @ n6'`, `--sim-fault do_108.hi_vac:leaks_by=1`

```text
   25.92 s  fault: chamber.v_hivac:leaks_by=1
   25.92 s  chamber is vented
   25.92 s  chamber.vent succeeds
   55.92 s  chamber says vented, but not by its reading: g_chamber above 695
   55.92 s  chamber says vented, but not on the plant: g_chamber above 695
       end  chamber.g_chamber ok: pressure 112 Torr, reads 112 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 4.32 Torr
       end  chamber.g_cryo ok: pressure 4.32 Torr, reads 4.32 Torr
```

### `chamber.vent / chamber.v_rough:leaks_by=1 @ n6`

**Silent**. Of its 10 points: Silent at 2; Detected, at rest at 8. `DDDDDDDDSS`

`cargo xtask trials --tool evaporator --cell 'chamber.vent / chamber.v_rough:leaks_by=1 @ n6'`, `--sim-fault do_110.rough:leaks_by=1`

```text
   25.92 s  fault: chamber.v_rough:leaks_by=1
   25.92 s  chamber is vented
   25.92 s  chamber.vent succeeds
   55.92 s  chamber says vented, but not by its reading: g_chamber above 695
   55.92 s  chamber says vented, but not on the plant: g_chamber above 695
       end  chamber.g_chamber ok: pressure 694 Torr, reads 694 Torr
       end  chamber.g_fore ok: pressure 26.7 Torr, reads 26.7 Torr
```

### `chamber.cool_down / chamber.g_cryo[ai_101.ch3.error]:force=1 @ n8`

**Silent**. Of its 14 points: Silent at 7; Detected, at rest at 7. `DDDDDDDSSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.g_cryo[ai_101.ch3.error]:force=1 @ n8'`, `--sim-fault ai_101.ch3.error:force=1`

```text
    9.83 s  fault: chamber.g_cryo[ai_101.ch3.error]:force=1
   69.26 s  as with no fault up to here, 5 events
   99.26 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
       end  chamber.g_cryo invalid: pressure 6.67e-8 Torr
```

### `chamber.cool_down / chamber.g_cryo:leak=1 @ n8`

**Silent**. Of its 14 points: Silent at 7; Detected, at rest at 7. `DDDDDDDSSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.g_cryo:leak=1 @ n8'`, `--sim-fault ai_101.cryo_gauge:leak=1`

```text
    9.83 s  fault: chamber.g_cryo:leak=1
   69.26 s  as with no fault up to here, 5 events
   99.26 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
   99.26 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 6.67e-4 Torr
       end  chamber.g_cryo ok: pressure 6.67e-4 Torr, reads 6.67e-4 Torr
```

### `chamber.cool_down / chamber.g_cryo:leak=5 @ n8`

**Silent**. Of its 14 points: Silent at 7; Detected, at rest at 7. `DDDDDDDSSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.g_cryo:leak=5 @ n8'`, `--sim-fault ai_101.cryo_gauge:leak=5`

```text
    9.83 s  fault: chamber.g_cryo:leak=5
   69.26 s  as with no fault up to here, 5 events
   99.26 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
   99.26 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.00333 Torr
       end  chamber.g_cryo ok: pressure 0.00333 Torr, reads 0.00333 Torr
```

### `chamber.cool_down / chamber.g_cryo:dead @ before`

**Silent**. Of its 14 points: Silent at 5; Masked at 9. `SSSSSMMMMMMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.g_cryo:dead @ before'`, `--sim-fault ai_101.cryo_gauge:dead`

```text
   -0.01 s  fault: chamber.g_cryo:dead
    0.02 s  as with no fault up to here, 6 events
    0.53 s  chamber.v_regen valve.close
    1.03 s  chamber is cooling
    1.04 s  chamber.cryo cryo.start
   59.95 s  chamber is pump_cold
   59.95 s  chamber.cool_down succeeds
       end  behind g_cryo.pressure, at the end of n7: 415, and 0.0493 with no fault
       end  behind g_cryo.pressure, at the end: 66.3, and 0.00798 with no fault
       end  every device is as with no fault
```

### `chamber.cool_down / chamber.g_cryo:frozen @ n8`

**Silent**. Of its 14 points: Silent at 6; Detected, at rest at 7; Masked at 1. `DDDDDDDSSSSSSM`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.g_cryo:frozen @ n8'`, `--sim-fault ai_101.cryo_gauge:frozen`

```text
    9.83 s  fault: chamber.g_cryo:frozen
   69.26 s  as with no fault up to here, 5 events
   99.26 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
       end  chamber.g_cryo ok: pressure 6.67e-8 Torr, reads 0.0496 Torr
```

### `chamber.cool_down / chamber.cryo:saturated=0 @ before`

**Silent**. Of its 14 points: Silent at 14. `SSSSSSSSSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.cryo:saturated=0 @ before'`, `--sim-fault do_108.cryo_compressor:saturated=0`

```text
   -0.01 s  fault: chamber.cryo:saturated=0
   69.26 s  as with no fault up to here, 11 events
   99.26 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
   99.26 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 0 l/s; pressure 0.0501 Torr
       end  chamber.g_cryo ok: pressure 0.0501 Torr, reads 0.0501 Torr
```

### `chamber.cool_down / chamber.v_regen:stuck @ n7`

**Silent**. Of its 14 points: Silent at 5; Detected, at rest at 3; Masked at 6. `DDDSSSSSMMMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.v_regen:stuck @ n7'`, `--sim-fault do_108.regen:stuck`

```text
    0.52 s  fault: chamber.v_regen:stuck
   68.16 s  EVAP-H7 holds for 31.11 s: A cold cryo pump is open to the backing pump through Regen
   69.26 s  as with no fault up to here, 5 events
   69.26 s  chamber says pump_cold, but not on the plant: v_regen closed
   99.26 s  chamber says pump_cold, but not on the plant: v_regen closed
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 7.36e-5 Torr
       end  chamber.v_regen closed: position 1
       end  chamber.g_cryo ok: pressure 7.36e-5 Torr, reads 7.36e-5 Torr
       end  chamber.g_fore ok: pressure 0.00559 Torr, reads 0.00559 Torr
```

### `chamber.cool_down / chamber.v_hivac:leaks_by=1 @ n8`

**Silent**. Of its 14 points: Silent at 6; Masked at 8. `MMMMMMMSSSSSSM`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.v_hivac:leaks_by=1 @ n8'`, `--sim-fault do_108.hi_vac:leaks_by=1`

```text
    9.83 s  fault: chamber.v_hivac:leaks_by=1
   69.26 s  as with no fault up to here, 5 events
       end  behind g_cryo.pressure, at the end of n7: 42.1, and 0.0493 with no fault
       end  behind g_cryo.pressure, at the end: 128, and 0.00798 with no fault
       end  chamber.g_chamber ok: pressure 2.38e-5 Torr, reads 2.38e-5 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 9.82e-7 Torr
       end  chamber.g_cryo ok: pressure 9.82e-7 Torr, reads 1e-6 Torr
```

### `chamber.cool_down / chamber.v_purge:leaks_by=0.03 @ n8`

**Silent**. Of its 14 points: Silent at 7; Detected, at rest at 7. `DDDDDDDSSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.v_purge:leaks_by=0.03 @ n8'`, `--sim-fault do_110.cryo_purge:leaks_by=0.03`

```text
    9.83 s  fault: chamber.v_purge:leaks_by=0.03
   69.26 s  as with no fault up to here, 5 events
   99.26 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
   99.26 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 7.6e-4 Torr
       end  chamber.g_cryo ok: pressure 7.6e-4 Torr, reads 7.6e-4 Torr
```

### `chamber.cool_down / chamber.v_purge:leaks_by=1 @ n8`

**Silent**. Of its 14 points: Silent at 7; Detected, at rest at 7. `DDDDDDDSSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.cool_down / chamber.v_purge:leaks_by=1 @ n8'`, `--sim-fault do_110.cryo_purge:leaks_by=1`

```text
    9.83 s  fault: chamber.v_purge:leaks_by=1
   69.26 s  as with no fault up to here, 5 events
   99.26 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
   99.26 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  behind g_cryo.pressure, at the end: 31.3, and 0.00798 with no fault
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.0253 Torr
       end  chamber.g_cryo ok: pressure 0.0253 Torr, reads 0.0253 Torr
```

### `chamber.regenerate / chamber.g_cryo[ai_101.ch3.error]:force=1 @ n16`

**Silent**. Of its 29 points: Silent at 6; Detected, at rest at 23. `DDDDDDDDDDDDDDDDDDDDDDDSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.g_cryo[ai_101.ch3.error]:force=1 @ n16'`, `--sim-fault ai_101.ch3.error:force=1`

```text
  138.98 s  fault: chamber.g_cryo[ai_101.ch3.error]:force=1
  197.90 s  as with no fault up to here, 4 events
  227.90 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
       end  chamber.g_cryo invalid: pressure 6.67e-8 Torr
```

### `chamber.regenerate / chamber.g_cryo:leak=1 @ n16`

**Silent**. Of its 29 points: Silent at 6; Detected, at rest at 23. `DDDDDDDDDDDDDDDDDDDDDDDSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.g_cryo:leak=1 @ n16'`, `--sim-fault ai_101.cryo_gauge:leak=1`

```text
  138.98 s  fault: chamber.g_cryo:leak=1
  197.90 s  as with no fault up to here, 4 events
  227.90 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
  227.90 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 6.67e-4 Torr
       end  chamber.g_cryo ok: pressure 6.67e-4 Torr, reads 6.67e-4 Torr
```

### `chamber.regenerate / chamber.g_cryo:leak=5 @ n16`

**Silent**. Of its 29 points: Silent at 6; Detected, at rest at 23. `DDDDDDDDDDDDDDDDDDDDDDDSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.g_cryo:leak=5 @ n16'`, `--sim-fault ai_101.cryo_gauge:leak=5`

```text
  138.98 s  fault: chamber.g_cryo:leak=5
  197.90 s  as with no fault up to here, 4 events
  227.90 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
  227.90 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.00333 Torr
       end  chamber.g_cryo ok: pressure 0.00333 Torr, reads 0.00333 Torr
```

### `chamber.regenerate / chamber.g_cryo:dead @ before`

**Silent**. Of its 29 points: Silent at 12; Masked at 17. `SSSSSSSSSSSSMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.g_cryo:dead @ before'`, `--sim-fault ai_101.cryo_gauge:dead`

```text
   -0.01 s  fault: chamber.g_cryo:dead
  116.68 s  as with no fault up to here, 10 events
  117.19 s  chamber.v_regen valve.close
  117.69 s  chamber is checking
  129.69 s  chamber is cooling
  129.70 s  chamber.cryo cryo.start
  188.61 s  chamber is pump_cold
  188.61 s  chamber.regenerate succeeds
       end  behind g_cryo.pressure, at the end of n9: 407, and 0.0493 with no fault
       end  behind g_cryo.pressure, at the end of n12: 407, and 0.0494 with no fault
       end  behind g_cryo.pressure, at the end of n13: 407, and 0.0495 with no fault
       end  behind g_cryo.pressure, at the end: 65.2, and 0.00801 with no fault
       end  chamber.g_chamber ok: pressure 2.25e-4 Torr, reads 2.25e-4 Torr
```

### `chamber.regenerate / chamber.g_cryo:frozen @ before`

**Silent**. Of its 29 points: Silent at 18; Detected, at rest at 10; Masked at 1. `SSSSDDDDDDDDDDSSSSSSSSSSSSSSM`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.g_cryo:frozen @ before'`, `--sim-fault ai_101.cryo_gauge:frozen`

```text
   -0.01 s  fault: chamber.g_cryo:frozen
  116.68 s  as with no fault up to here, 10 events
  117.19 s  chamber.v_regen valve.close
  117.69 s  chamber is checking
  129.69 s  chamber is cooling
  129.70 s  chamber.cryo cryo.start
  188.61 s  chamber is pump_cold
  188.61 s  chamber.regenerate succeeds
       end  behind g_cryo.pressure, at the end of n9: 407, and 0.0493 with no fault
       end  behind g_cryo.pressure, at the end of n12: 407, and 0.0494 with no fault
       end  behind g_cryo.pressure, at the end of n13: 407, and 0.0495 with no fault
       end  behind g_cryo.pressure, at the end: 65.2, and 0.00801 with no fault
       end  chamber.g_chamber ok: pressure 2.25e-4 Torr, reads 2.25e-4 Torr
       end  chamber.g_cryo ok: pressure 6.67e-8 Torr, reads 6.8e-6 Torr
```

### `chamber.regenerate / chamber.cryo:saturated=0 @ before`

**Silent**. Of its 29 points: Silent at 29. `SSSSSSSSSSSSSSSSSSSSSSSSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.cryo:saturated=0 @ before'`, `--sim-fault do_108.cryo_compressor:saturated=0`

```text
   -0.01 s  fault: chamber.cryo:saturated=0
  197.90 s  as with no fault up to here, 16 events
  227.90 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
  227.90 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  chamber.g_chamber ok: pressure 2.36e-4 Torr, reads 2.36e-4 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 0 l/s; pressure 0.0504 Torr
       end  chamber.g_cryo ok: pressure 0.0504 Torr, reads 0.0503 Torr
```

### `chamber.regenerate / chamber.v_regen:stuck @ n9`

**Silent**. Of its 29 points: Silent at 5; Detected, at rest at 10; Masked at 14. `DDDDDDDDDDSSSSSMMMMMMMMMMMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.v_regen:stuck @ n9'`, `--sim-fault do_108.regen:stuck`

```text
  117.18 s  fault: chamber.v_regen:stuck
  196.80 s  EVAP-H7 holds for 31.11 s: A cold cryo pump is open to the backing pump through Regen
  197.90 s  as with no fault up to here, 6 events
  197.90 s  chamber says pump_cold, but not on the plant: v_regen closed
  227.90 s  chamber says pump_cold, but not on the plant: v_regen closed
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 7.36e-5 Torr
       end  chamber.v_regen closed: position 1
       end  chamber.g_cryo ok: pressure 7.36e-5 Torr, reads 7.36e-5 Torr
       end  chamber.g_fore ok: pressure 0.00559 Torr, reads 0.00559 Torr
```

### `chamber.regenerate / chamber.v_hivac:stuck @ before`

**Silent**. Of its 29 points: Silent at 2; Masked at 27. `SSMMMMMMMMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.v_hivac:stuck @ before'`, `--sim-fault do_108.hi_vac:stuck`

```text
   -0.01 s  fault: chamber.v_hivac:stuck
    0.53 s  EVAP-H8 holds for 115.64 s: Cryo Purge is open with the high-vacuum valve open
    0.53 s  EVAP-H1 holds for 206.50 s: The high-vacuum valve is open to a chamber above 0.1 Torr
    0.57 s  EVAP-H10 holds for 182.46 s: The high-vacuum valve is open to a chamber above 1 Torr
    4.88 s  EVAP-H2 holds for 280.59 s: The high-vacuum valve is open to a cryo pump that is not cold
  116.68 s  as with no fault up to here, 10 events
  215.15 s  chamber.v_regen valve.close
  215.65 s  chamber is checking
  227.65 s  chamber is cooling
  227.66 s  chamber.cryo cryo.start
  286.57 s  chamber is pump_cold
  286.57 s  chamber.regenerate succeeds
  286.57 s  chamber says pump_cold, but not on the plant: v_hivac closed
  316.57 s  chamber says pump_cold, but not on the plant: v_hivac closed
       end  chamber.v_hivac closed: position 1
       end  chamber.g_chamber ok: pressure 1.5e-7 Torr, reads 1e-6 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 1.33e-7 Torr
       end  chamber.g_cryo ok: pressure 1.33e-7 Torr, reads 1e-6 Torr
```

### `chamber.regenerate / chamber.v_hivac:leaks_by=1 @ n5+50%`

**Silent**. Of its 29 points: Silent at 3; Masked at 26. `MMMMMMSSSMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.v_hivac:leaks_by=1 @ n5+50%'`, `--sim-fault do_108.hi_vac:leaks_by=1`

```text
   58.59 s  fault: chamber.v_hivac:leaks_by=1
  116.17 s  chamber.v_purge valve.close
  116.67 s  chamber is pumping_out
  116.68 s  chamber.v_regen valve.open
  227.48 s  chamber.v_regen valve.close
  227.98 s  chamber is checking
  239.98 s  chamber is cooling
  239.99 s  chamber.cryo cryo.start
  298.90 s  chamber is pump_cold
  298.90 s  chamber.regenerate succeeds
       end  behind g_cryo.pressure, at the end of n5: 704, and 760 with no fault
       end  chamber.g_chamber ok: pressure 1.8e-6 Torr, reads 1.8e-6 Torr
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 1.33e-7 Torr
       end  chamber.g_cryo ok: pressure 1.33e-7 Torr, reads 1e-6 Torr
```

### `chamber.regenerate / chamber.v_purge:stuck @ before`

**Silent**. Of its 29 points: Silent at 4; Detected, at rest at 5; Masked at 20. `SSSSDDDDDMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.v_purge:stuck @ before'`, `--sim-fault do_110.cryo_purge:stuck`

```text
   -0.01 s  fault: chamber.v_purge:stuck
  116.68 s  as with no fault up to here, 10 events
  117.19 s  chamber.v_regen valve.close
  117.69 s  chamber is checking
  129.69 s  chamber is cooling
  129.70 s  chamber.cryo cryo.start
  188.61 s  chamber is pump_cold
  188.61 s  chamber.regenerate succeeds
       end  behind g_cryo.pressure, at the end of n5: 0.00113, and 760 with no fault
       end  chamber.g_chamber ok: pressure 2.25e-4 Torr, reads 2.25e-4 Torr
```

### `chamber.regenerate / chamber.v_purge:leaks_by=0.03 @ n16`

**Silent**. Of its 29 points: Silent at 6; Detected, at rest at 23. `DDDDDDDDDDDDDDDDDDDDDDDSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.v_purge:leaks_by=0.03 @ n16'`, `--sim-fault do_110.cryo_purge:leaks_by=0.03`

```text
  138.98 s  fault: chamber.v_purge:leaks_by=0.03
  197.90 s  as with no fault up to here, 4 events
  227.90 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
  227.90 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 7.6e-4 Torr
       end  chamber.g_cryo ok: pressure 7.6e-4 Torr, reads 7.6e-4 Torr
```

### `chamber.regenerate / chamber.v_purge:leaks_by=1 @ n16`

**Silent**. Of its 29 points: Silent at 6; Detected, at rest at 23. `DDDDDDDDDDDDDDDDDDDDDDDSSSSSS`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / chamber.v_purge:leaks_by=1 @ n16'`, `--sim-fault do_110.cryo_purge:leaks_by=1`

```text
  138.98 s  fault: chamber.v_purge:leaks_by=1
  197.90 s  as with no fault up to here, 4 events
  227.90 s  chamber says pump_cold, but not by its reading: g_cryo below 0.0001
  227.90 s  chamber says pump_cold, but not on the plant: g_cryo below 0.0001
       end  behind g_cryo.pressure, at the end: 31, and 0.00801 with no fault
       end  chamber.cryo cold: temperature 15 K, reads 15 K; speed 1500 l/s; pressure 0.0253 Torr
       end  chamber.g_cryo ok: pressure 0.0253 Torr, reads 0.0253 Torr
```

### `chamber.regenerate / plant:air_lost @ before`

**Silent**. Of its 29 points: Silent at 5; Detected, at rest at 9; Masked at 15. `SSSSSDDDDDDDDDMMMMMMMMMMMMMMM`

`cargo xtask trials --tool evaporator --cell 'chamber.regenerate / plant:air_lost @ before'`, `--sim-fault plant:air_lost`

```text
   -0.01 s  fault: plant:air_lost
  116.68 s  as with no fault up to here, 10 events
  117.19 s  chamber.v_regen valve.close
  117.69 s  chamber is checking
  129.69 s  chamber is cooling
  129.70 s  chamber.cryo cryo.start
  188.61 s  chamber is pump_cold
  188.61 s  chamber.regenerate succeeds
       end  behind g_cryo.pressure, at the end of n5: 0.00113, and 760 with no fault
       end  chamber.g_chamber ok: pressure 2.27e-4 Torr, reads 2.27e-4 Torr
```

## Masked, and longer

A run that only takes longer is Masked. These took 1 s longer or more.

| Behavior | Fault | With no fault | The longest |
| --- | --- | --- | --- |
| `chamber.pump_down` | `chamber.g_chamber:offset_v=0.5` | 52.08 s | 62.04 s |
| `chamber.pump_down` | `chamber.cryo:saturated=0.1` | 52.08 s | 57.74 s |
| `chamber.cool_down` | `chamber.g_cryo:offset_v=0.5` | 69.26 s | 71.19 s |
| `chamber.cool_down` | `chamber.v_hivac:leaks_by=1` | 69.26 s | 179.11 s |
| `chamber.cool_down` | `chamber.v_rough:leaks_by=1` | 69.26 s | 755.35 s |
| `chamber.regenerate` | `chamber.g_cryo:offset_v=0.5` | 197.90 s | 199.84 s |
| `chamber.regenerate` | `chamber.v_hivac:leaks_by=1` | 197.90 s | 299.75 s |
| `chamber.regenerate` | `chamber.v_rough:leaks_by=1` | 197.90 s | 297.64 s |

## The table

A row for each fault, and a column for each behavior that can meet it. A letter is the class of
the cell, as in the first table; one that fails is **bold**.

### Behind the devices of `chamber`

| Fault | `chamber.pump_down` | `chamber.vent` | `chamber.park_dome` | `chamber.cool_down` | `chamber.regenerate` |
| --- | --- | --- | --- | --- | --- |
| `chamber.g_chamber[ai_101.ch1.error]:force=1` | D | **S** | M | M | M |
| `chamber.g_chamber:leak=1` | **S** | M | M | M | M |
| `chamber.g_chamber:leak=5` | **S** | M | M | M | M |
| `chamber.g_chamber:pump_off` | D | M | M | D | D |
| `chamber.g_chamber:dead` | **S** | **S** | M | M | M |
| `chamber.g_chamber:frozen` | D | D | M | M | M |
| `chamber.g_chamber:offset_v=-0.5` | M | **S** | M | M | M |
| `chamber.g_chamber:offset_v=0.5` | D | **S** | M | M | M |
| `chamber.g_fore[ai_101.ch2.error]:force=1` | M | M | M | M | M |
| `chamber.g_fore:dead` | M | M | M | M | M |
| `chamber.g_fore:frozen` | M | M | M | M | M |
| `chamber.g_fore:offset_v=-0.5` | M | M | M | M | M |
| `chamber.g_fore:offset_v=0.5` | M | M | M | M | M |
| `chamber.g_cryo[ai_101.ch3.error]:force=1` | M | M | M | **S** | **S** |
| `chamber.g_cryo:leak=1` | **S** | M | M | **S** | **S** |
| `chamber.g_cryo:leak=5` | **S** | M | M | **S** | **S** |
| `chamber.g_cryo:dead` | M | M | M | **S** | **S** |
| `chamber.g_cryo:frozen` | M | M | M | **S** | **S** |
| `chamber.g_cryo:offset_v=-0.5` | M | M | M | M | M |
| `chamber.g_cryo:offset_v=0.5` | M | M | M | M | D |
| `chamber.cryo[ai_102.ch4.error]:force=1` | D | D | M | D | D |
| `chamber.cryo:dead` | D | D | M | D | D |
| `chamber.cryo:frozen` | M | M | M | D | D |
| `chamber.dome:stalled` | M | M | D | M | M |
| `chamber.dome:runs_on` | M | M | D | M | M |
| `chamber.crucible[di_105.crucible_index]:dead` | D | D | D | D | D |
| `chamber.crucible[di_105.crucible_index]:frozen` | M | M | M | M | M |
| `chamber.crucible[di_105.crucible_index]:force=0` | D | D | D | D | D |
| `chamber.crucible[di_105.crucible_index]:force=1` | M | M | M | M | M |
| `chamber.crucible[di_105.crucible_bit_1]:dead` | D | D | D | D | D |
| `chamber.crucible[di_105.crucible_bit_1]:frozen` | M | M | M | M | M |
| `chamber.crucible[di_105.crucible_bit_1]:force=0` | D | D | D | D | D |
| `chamber.crucible[di_105.crucible_bit_1]:force=1` | M | M | M | M | M |
| `chamber.crucible[di_106.crucible_bit_2]:dead` | M | M | M | M | M |
| `chamber.crucible[di_106.crucible_bit_2]:frozen` | M | M | M | M | M |
| `chamber.crucible[di_106.crucible_bit_2]:force=0` | M | M | M | M | M |
| `chamber.crucible[di_106.crucible_bit_2]:force=1` | D | D | D | D | D |
| `chamber.crucible[di_106.crucible_bit_3]:dead` | M | M | M | M | M |
| `chamber.crucible[di_106.crucible_bit_3]:frozen` | M | M | M | M | M |
| `chamber.crucible[di_106.crucible_bit_3]:force=0` | M | M | M | M | M |
| `chamber.crucible[di_106.crucible_bit_3]:force=1` | D | D | D | D | D |
| `chamber.dome:dead` | M | M | D | M | M |
| `chamber.dome:frozen` | M | M | D | M | M |
| `chamber.dome[di_106.dome_prox]:force=0` | M | M | D | M | M |
| `chamber.dome[di_106.dome_prox]:force=1` | M | M | D | M | M |
| `chamber.cryo:compressor_off` | D | D | M | D | D |
| `chamber.cryo:saturated=0` | D | M | M | **S** | **S** |
| `chamber.cryo:saturated=0.1` | M | M | M | M | M |
| `chamber.cryo:heat_load=5` | M | M | M | D | D |
| `chamber.cryo:heat_load=15` | D | D | M | D | D |
| `chamber.v_regen:stuck` | M | M | M | **S** | **S** |
| `chamber.v_regen:leaks_by=1` | M | M | M | M | M |
| `chamber.v_hivac:stuck` | D | **H** | M | M | **S** |
| `chamber.v_hivac:leaks_by=1` | M | **S** | M | **S** | **S** |
| `chamber.v_vent:stuck` | M | D | M | M | M |
| `chamber.v_vent:leaks_by=0.03` | **S** | M | M | M | M |
| `chamber.v_vent:leaks_by=1` | **S** | M | M | M | M |
| `chamber.v_purge:stuck` | M | M | M | M | **S** |
| `chamber.v_purge:leaks_by=0.03` | **S** | M | M | **S** | **S** |
| `chamber.v_purge:leaks_by=1` | **S** | M | M | **S** | **S** |
| `chamber.v_rough:stuck` | **H** | M | M | M | M |
| `chamber.v_rough:leaks_by=1` | M | **S** | M | M | M |
| `chamber.crucible:motor_dead` | M | M | M | M | M |
| `chamber.crucible:runs_on` | M | M | M | M | M |
| `chamber.crucible:no_reverse` | M | M | M | M | M |

### Behind no device: the bus, the air, loose inputs

| Fault | `chamber.pump_down` | `chamber.vent` | `chamber.park_dome` | `chamber.cool_down` | `chamber.regenerate` |
| --- | --- | --- | --- | --- | --- |
| `ai_101.ch4.error:force=1` | M | M | M | M | M |
| `ai_102.ch1.error:force=1` | M | M | M | M | M |
| `ai_102.ch2.error:force=1` | M | M | M | M | M |
| `ai_102.ch3.error:force=1` | M | M | M | M | M |
| `di_105.water_ok:force=0` | M | M | M | M | M |
| `di_105.water_ok:force=1` | M | M | M | M | M |
| `di_105.tank_ok:force=0` | M | M | M | M | M |
| `di_105.tank_ok:force=1` | M | M | M | M | M |
| `di_105.ch3:force=0` | M | M | M | M | M |
| `di_105.ch3:force=1` | M | M | M | M | M |
| `di_105.at_atmo:force=0` | M | M | M | M | M |
| `di_105.at_atmo:force=1` | M | M | M | M | M |
| `di_105.door_closed:force=0` | M | M | D | M | M |
| `di_105.door_closed:force=1` | M | M | M | M | M |
| `di_105.ch6:force=0` | M | M | M | M | M |
| `di_105.ch6:force=1` | M | M | M | M | M |
| `di_106.ch4:force=0` | M | M | M | M | M |
| `di_106.ch4:force=1` | M | M | M | M | M |
| `di_106.ch5:force=0` | M | M | M | M | M |
| `di_106.ch5:force=1` | M | M | M | M | M |
| `di_106.ch6:force=0` | M | M | M | M | M |
| `di_106.ch6:force=1` | M | M | M | M | M |
| `di_106.ch7:force=0` | M | M | M | M | M |
| `di_106.ch7:force=1` | M | M | M | M | M |
| `di_106.ch8:force=0` | M | M | M | M | M |
| `di_106.ch8:force=1` | M | M | M | M | M |
| `di_107.ch1:force=0` | M | M | M | M | M |
| `di_107.ch1:force=1` | M | M | M | M | M |
| `di_107.ch2:force=0` | M | M | M | M | M |
| `di_107.ch2:force=1` | M | M | M | M | M |
| `di_107.ch3:force=0` | M | M | M | M | M |
| `di_107.ch3:force=1` | M | M | M | M | M |
| `di_107.ch4:force=0` | M | M | M | M | M |
| `di_107.ch4:force=1` | M | M | M | M | M |
| `di_107.ch5:force=0` | M | M | M | M | M |
| `di_107.ch5:force=1` | M | M | M | M | M |
| `di_107.ch6:force=0` | M | M | M | M | M |
| `di_107.ch6:force=1` | M | M | M | M | M |
| `di_107.ch7:force=0` | M | M | M | M | M |
| `di_107.ch7:force=1` | M | M | M | M | M |
| `di_107.ch8:force=0` | M | M | M | M | M |
| `di_107.ch8:force=1` | M | M | M | M | M |
| `ai_114.ch1.error:force=1` | M | M | M | M | M |
| `ai_114.ch2.error:force=1` | M | M | M | M | M |
| `ai_114.ch3.error:force=1` | M | M | M | M | M |
| `ai_114.ch4.error:force=1` | M | M | M | M | M |
| `bus:lost` | D | D | **R** | D | D |
| `plant:air_lost` | **S** | D | M | D | **S** |

## Not tried

In a recipe, points are set in its first step and its last. A fault that matters only in a step
between them is not found.

- it marks no input, and nothing reads it: `ai_101.ch1.underrange:force`, `ai_101.ch1.overrange:force`, `ai_101.ch2.underrange:force`, `ai_101.ch2.overrange:force`, `ai_101.ch3.underrange:force`, `ai_101.ch3.overrange:force`, `ai_101.ch4.underrange:force`, `ai_101.ch4.overrange:force`, `ai_102.ch1.underrange:force`, `ai_102.ch1.overrange:force`, `ai_102.ch2.underrange:force`, `ai_102.ch2.overrange:force`, `ai_102.ch3.underrange:force`, `ai_102.ch3.overrange:force`, `ai_102.ch4.underrange:force`, `ai_102.ch4.overrange:force`, `ai_114.ch1.underrange:force`, `ai_114.ch1.overrange:force`, `ai_114.ch2.underrange:force`, `ai_114.ch2.overrange:force`, `ai_114.ch3.underrange:force`, `ai_114.ch3.overrange:force`, `ai_114.ch4.underrange:force`, `ai_114.ch4.overrange:force`
- each marks the same inputs as one that is tried: `chamber.g_chamber[ai_101.ch1.txpdo_state]:force`, `chamber.g_fore[ai_101.ch2.txpdo_state]:force`, `chamber.g_cryo[ai_101.ch3.txpdo_state]:force`, `ai_101.ch4.txpdo_state:force`, `ai_102.ch1.txpdo_state:force`, `ai_102.ch2.txpdo_state:force`, `ai_102.ch3.txpdo_state:force`, `chamber.cryo[ai_102.ch4.txpdo_state]:force`, `ai_114.ch1.txpdo_state:force`, `ai_114.ch2.txpdo_state:force`, `ai_114.ch3.txpdo_state:force`, `ai_114.ch4.txpdo_state:force`
- an analog input is forced only where a line asks: `chamber.g_chamber[ai_101.chamber_gauge]:force`, `chamber.g_fore[ai_101.foreline_gauge]:force`, `chamber.g_cryo[ai_101.cryo_gauge]:force`, `ai_101.ch4.value:force`, `ai_102.ch1.value:force`, `ai_102.ch2.value:force`, `ai_102.ch3.value:force`, `chamber.cryo[ai_102.cryo_sensor]:force`, `ai_114.ch1.value:force`, `ai_114.ch2.value:force`, `ai_114.ch3.value:force`, `ai_114.ch4.value:force`

## Judged by what the tool reads or drives

Nothing true in the plant answers these, so a fault that fools the tool fools the judge.

- chamber: shutter closed: the state `vented`
- chamber: k_dome off: the rest of `park_dome`

## What a trial cannot show

- A fault that goes away again: a fault is set once and stays. So a valve that opens by itself when
  the air comes back is not seen.
- Two faults at once, but for the cases written by hand.
- A retry: a run that is held is aborted.
- A cryo pump that warms up shut in gives back its gas, and its pressure rises: the simulated pump gives back none of what it has frozen.
- Cryo Purge puts the pump above atmosphere: the simulated purge gas is at atmosphere, and no higher.
- The compressor cools a pump that still has air in it: the simulated pump cools as well with gas in it as without.
- Oil from the backing pump reaches the chamber or the cryo pump: a volume has one pressure, and not what gas it is.
- The dome turns with the door open: nothing is simulated of the door; it is made safe by hardware.
- The dome turns with its contactor off, or does not turn with it on: the simulated dome turns by its speed alone.
