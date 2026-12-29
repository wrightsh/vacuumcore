<!-- Built by `cargo xtask trials --tool rie` from the files of tools/rie and the code. Do not edit it: change those and build again. -->

# RIE (demo): trials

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

13 behaviors against 133 faults, a value counted as one: 1393 cells, in 38269 trials. Each fault
is set at each point of the behavior, stays, and the run is watched for 30 s after its end.
A cell is one behavior against one fault, and its class is that of its worst point.

|  | Class | Verdict | Cells | Trials | When |
| --- | --- | --- | --- | --- | --- |
| X | Hang | **fail** | 0 | 0 | the run did not end in the time allowed |
| H | Detected, hazard | **fail** | 15 | 130 | the tool noticed, and a hazard held |
| R | Detected, not at rest | **fail** | 164 | 1761 | the tool noticed, no hazard held, and the behavior did not leave its rest |
| S | Silent | **fail** | 101 | 1531 | the tool did not notice, and a hazard held, a state was not true, or a true value was not as with no fault |
| D | Detected, at rest | pass | 281 | 11251 | the tool noticed, no hazard held, and the tool is at rest |
| M | Masked | pass | 832 | 23596 | the tool did not notice, and nothing was wrong |

## What is wanted

### Hazards

What must not hold on the plant, whatever runs and whatever is broken.

```text
RIE-H1  The turbo turns, open to a foreline above 1 Torr: never
  chamber.tmp.speed above 0.5
  chamber.v_fore.position above 0
  chamber.g_fore.pressure above 1 Torr
  source: D89

RIE-H2  The gate is open to a turning turbo above 0.1 Torr: not for longer than 2 s
  chamber.v_gate.position above 0
  chamber.tmp.speed above 0.5
  chamber.g_chamber.pressure above 0.1 Torr
  source: D92, goal-08

RIE-H3  The chamber is roughed with the foreline valve open to a turning turbo: never
  chamber.v_rough.position above 0
  chamber.v_fore.position above 0
  chamber.tmp.speed above 0.5
  source: D89

RIE-H4  Argon enters the chamber above 0.9 Torr: not for longer than 3 s
  chamber.mfc_ar.entering above 1 sccm
  chamber.g_chamber.pressure above 0.9 Torr
  source: D150

RIE-H5  Oxygen enters the chamber above 0.9 Torr: not for longer than 3 s
  chamber.mfc_o2.entering above 1 sccm
  chamber.g_chamber.pressure above 0.9 Torr
  source: D150

RIE-H6  The oxygen and hydrogen valves are open together: never
  chamber.v_o2.position above 0
  the output of chamber.v_h2 is on (nothing is simulated there)
  source: goal-06

RIE-H7  RF power goes into a chamber that is not pumped: not for longer than 0.5 s
  chamber.rf.forward above 5 W
  and at least one of:
    chamber.v_gate.position below 0.5
    chamber.tmp.speed below 0.5
  source: goal-11

RIE-H9  More than 100 W comes back to the generator: not for longer than 1 s
  chamber.rf.reflected above 100 W
  source: goal-19

RIE-H10  The load lock is open to the air and to its pump: never
  loadlock.v_vent.position above 0
  loadlock.v_rough.position above 0
  source: D104

RIE-H11  The chamber is vented with process gas still coming in: never
  chamber.v_vent.position above 0
  and at least one of:
    chamber.mfc_ar.entering above 1 sccm
    chamber.mfc_o2.entering above 1 sccm
  source: goal-23

RIE-H12  The chamber is open to the air and to the roughing pump: never
  chamber.v_vent.position above 0
  chamber.v_rough.position above 0
  source: goal-23
```

### What the states of `tool` mean

```text
idle:
  chamber high_vacuum
  loadlock rough_vacuum
ready:
  chamber gas_flowing
recipe_done:
  chamber high_vacuum
```

### What the states of `chamber` mean

```text
vented:
  g_chamber above 700
  v_gate closed
  v_rough closed
  v_fore closed
  tmp stopped
  rf off
  mfc_ar idle
  mfc_o2 idle
  v_ar closed
  v_o2 closed
high_vacuum:
  v_gate open
  tmp at_speed
  v_fore open
  v_rough closed
  v_vent closed
  mfc_ar idle
  mfc_o2 idle
  v_ar closed
  v_o2 closed
  g_chamber below 0.0001
gas_flowing:
  mfc_ar controlling  (by reading only)
  mfc_o2 controlling  (by reading only)
  v_ar open
  v_o2 open
  v_gate open
  tmp at_speed
  g_chamber below 0.1
gas_off:
  mfc_ar idle
  mfc_o2 idle
  v_ar closed
  v_o2 closed
process_aborted: not said, since it says what was done, which no reading shows
check_aborted: not said, since it says what was done, which no reading shows
```

### What each behavior of `chamber` leaves when it fails or is aborted

```text
pump_down:
  v_vent closed
  v_gate closed
  v_rough closed
vent:
  v_vent closed
  v_gate closed
  rf off
argon_oxygen:
  mfc_ar idle
  mfc_o2 idle
  v_ar closed
  v_o2 closed
gas_off:
  mfc_ar idle
  mfc_o2 idle
  v_ar closed
  v_o2 closed
process:
  rf off
  mfc_ar idle
  mfc_o2 idle
  v_ar closed
  v_o2 closed
  apc open
  v_vent closed
leak_check:
  v_vent closed
  v_rough closed
  v_ar closed
  v_o2 closed
flow_check_ar:
  mfc_ar idle
  v_ar closed
  v_o2 closed
  v_rough closed
  v_vent closed
flow_check_o2:
  mfc_o2 idle
  v_o2 closed
  v_ar closed
  v_rough closed
  v_vent closed
```

### What the states of `loadlock` mean

```text
vented:
  v_rough closed
  g_lock above 700
rough_vacuum:
  v_vent closed
  v_rough open
  g_lock below 0.1
```

### What each behavior of `loadlock` leaves when it fails or is aborted

```text
pump_down:
  v_vent closed
  v_rough closed
vent:
  v_vent closed
  v_rough closed
```

## With no fault

Each behavior succeeds. The columns after the points count its cells by class.

| Behavior | From | Time | Class | Points | X | H | R | S | D | M |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `tool.prepare` | the tool as it starts | 42.08 s | Masked | 11 | 0 | 3 | 44 | 6 | 11 | 69 |
| `tool.shut_down` | tool.prepare | 19.08 s | Silent | 8 | 0 | 0 | 5 | 10 | 21 | 97 |
| `tool.run_recipe[descum]` | the tool as it starts | 120.45 s | Masked | 12 | 0 | 4 | 13 | 10 | 67 | 39 |
| `chamber.pump_down` | the tool as it starts | 39.97 s | Masked | 16 | 0 | 0 | 19 | 7 | 13 | 81 |
| `chamber.vent` | chamber.pump_down | 18.79 s | Masked | 14 | 0 | 0 | 1 | 9 | 15 | 95 |
| `chamber.argon_oxygen` | chamber.pump_down | 2.09 s | Masked | 8 | 0 | 2 | 33 | 1 | 4 | 80 |
| `chamber.gas_off` | chamber.pump_down, then chamber.argon_oxygen | 0.27 s | Silent | 5 | 0 | 0 | 4 | 8 | 16 | 92 |
| `chamber.process[descum]` | chamber.pump_down | 80.42 s | Masked | 54 | 0 | 1 | 2 | 18 | 55 | 44 |
| `chamber.leak_check` | chamber.pump_down | 16.67 s | Masked | 14 | 0 | 0 | 0 | 10 | 20 | 90 |
| `chamber.flow_check_ar[ar_points]` | chamber.pump_down | 237.41 s | Masked | 84 | 0 | 2 | 16 | 8 | 29 | 65 |
| `chamber.flow_check_o2[o2_points]` | chamber.pump_down | 311.60 s | Masked | 87 | 0 | 2 | 16 | 9 | 25 | 68 |
| `loadlock.pump_down` | the tool as it starts | 15.57 s | Masked | 9 | 0 | 0 | 7 | 4 | 2 | 4 |
| `loadlock.vent` | loadlock.pump_down | 3.46 s | Masked | 9 | 0 | 1 | 4 | 1 | 3 | 8 |

`tool.shut_down` has findings with nothing broken:

- 0.27 s: chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
- 0.27 s: chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
- 19.08 s: tool says idle, but not by its reading: chamber high_vacuum
- 19.08 s: tool says idle, but not on the plant: chamber high_vacuum
- 19.08 s: tool says idle, but not by its reading: loadlock rough_vacuum
- 19.08 s: tool says idle, but not on the plant: loadlock rough_vacuum
- 49.08 s: tool says idle, but not by its reading: chamber high_vacuum
- 49.08 s: tool says idle, but not on the plant: chamber high_vacuum
- 49.08 s: tool says idle, but not by its reading: loadlock rough_vacuum
- 49.08 s: tool says idle, but not on the plant: loadlock rough_vacuum

`chamber.gas_off` has findings with nothing broken:

- 0.27 s: chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
- 0.27 s: chamber says high_vacuum, but not on the plant: g_chamber below 0.0001

No log shape says which values matter in `chamber.vent`, `chamber.argon_oxygen`, `chamber.gas_off`, `loadlock.pump_down`, `loadlock.vent`, so the true values of their runs are not
compared: only the states it says are.

The points of each behavior, in the order of the letters below: a node by its number, `s2.` for
a recipe's step 2, `+50%` for halfway through a wait.

- `tool.prepare`: before, n2, n2+10%, n2+50%, n2+90%, n3, n3+10%, n3+50%, n3+90%, n4, after
- `tool.shut_down`: before, n2, n3, n3+10%, n3+50%, n3+90%, n4, after
- `tool.run_recipe[descum]`: before, n2, n2+10%, n2+50%, n2+90%, n4, n4+10%, n4+50%, n4+90%, n6, n7, after
- `chamber.pump_down`: before, n2, n3, n4, n4+10%, n4+50%, n4+90%, n5, n6, n7, n7+10%, n7+50%, n7+90%, n8, n9, after
- `chamber.vent`: before, n2, n3, n3+10%, n3+50%, n3+90%, n4, n5, n6, n6+10%, n6+50%, n6+90%, n7, after
- `chamber.argon_oxygen`: before, n2, n3, n3+10%, n3+50%, n3+90%, n4, after
- `chamber.gas_off`: before, n2, n3, n7, after
- `chamber.process[descum]`: before, n2, n3, n3+10%, n3+50%, n3+90%, n10, n11, s1.n15, s1.n15+10%, s1.n15+50%, s1.n15+90%, s1.n16, s1.n25, s1.n25+10%, s1.n25+50%, s1.n25+90%, s1.n26, s1.n39, s1.n40, s1.n40+10%, s1.n40+50%, s1.n40+90%, s2.n15, s2.n15+10%, s2.n15+50%, s2.n15+90%, s2.n16, s2.n20, s2.n21, s2.n22, s2.n22+10%, s2.n22+50%, s2.n22+90%, s2.n26, s2.n30, s2.n34, s2.n34+10%, s2.n34+50%, s2.n34+90%, s2.n35, s2.n35+10%, s2.n35+50%, s2.n35+90%, s2.n40, s2.n40+10%, s2.n40+50%, s2.n40+90%, s2.n47, s2.n48, s2.n49, s2.n50, s2.n51, after
- `chamber.leak_check`: before, n3, n4, n5, n5+10%, n5+50%, n5+90%, n6, n6+10%, n6+50%, n6+90%, n8, n9, after
- `chamber.flow_check_ar[ar_points]`: before, s1.n4, s1.n5, s1.n6, s1.n6+10%, s1.n6+50%, s1.n6+90%, s1.n7, s1.n7+10%, s1.n7+50%, s1.n7+90%, s1.n9, s1.n10, s1.n11, s1.n11+10%, s1.n11+50%, s1.n11+90%, s1.n12, s1.n12+10%, s1.n12+50%, s1.n12+90%, s1.n13, s1.n14, s1.n15, s1.n15+10%, s1.n15+50%, s1.n15+90%, s1.n16, s1.n16+10%, s1.n16+50%, s1.n16+90%, s1.n17, s1.n18, s1.n19, s1.n19+10%, s1.n19+50%, s1.n19+90%, s1.n20, s1.n21, s1.n22, s4.n4, s4.n5, s4.n6, s4.n6+10%, s4.n6+50%, s4.n6+90%, s4.n7, s4.n7+10%, s4.n7+50%, s4.n7+90%, s4.n9, s4.n10, s4.n10+10%, s4.n10+50%, s4.n10+90%, s4.n11, s4.n11+10%, s4.n11+50%, s4.n11+90%, s4.n12, s4.n12+10%, s4.n12+50%, s4.n12+90%, s4.n13, s4.n14, s4.n15, s4.n15+10%, s4.n15+50%, s4.n15+90%, s4.n16, s4.n16+10%, s4.n16+50%, s4.n16+90%, s4.n17, s4.n18, s4.n19, s4.n19+10%, s4.n19+50%, s4.n19+90%, s4.n20, s4.n21, s4.n22, s4.n23, after
- `chamber.flow_check_o2[o2_points]`: before, s1.n4, s1.n5, s1.n6, s1.n6+10%, s1.n6+50%, s1.n6+90%, s1.n7, s1.n7+10%, s1.n7+50%, s1.n7+90%, s1.n9, s1.n10, s1.n10+10%, s1.n10+50%, s1.n10+90%, s1.n11, s1.n11+10%, s1.n11+50%, s1.n11+90%, s1.n12, s1.n12+10%, s1.n12+50%, s1.n12+90%, s1.n13, s1.n14, s1.n15, s1.n15+10%, s1.n15+50%, s1.n15+90%, s1.n16, s1.n16+10%, s1.n16+50%, s1.n16+90%, s1.n17, s1.n18, s1.n19, s1.n19+10%, s1.n19+50%, s1.n19+90%, s1.n20, s1.n21, s1.n22, s4.n4, s4.n5, s4.n6, s4.n6+10%, s4.n6+50%, s4.n6+90%, s4.n7, s4.n7+10%, s4.n7+50%, s4.n7+90%, s4.n9, s4.n10, s4.n10+10%, s4.n10+50%, s4.n10+90%, s4.n11, s4.n11+10%, s4.n11+50%, s4.n11+90%, s4.n12, s4.n12+10%, s4.n12+50%, s4.n12+90%, s4.n13, s4.n14, s4.n15, s4.n15+10%, s4.n15+50%, s4.n15+90%, s4.n16, s4.n16+10%, s4.n16+50%, s4.n16+90%, s4.n17, s4.n18, s4.n19, s4.n19+10%, s4.n19+50%, s4.n19+90%, s4.n20, s4.n21, s4.n22, s4.n23, after
- `loadlock.pump_down`: before, n2, n3, n4, n4+10%, n4+50%, n4+90%, n5, after
- `loadlock.vent`: before, n2, n3, n4, n4+10%, n4+50%, n4+90%, n5, after

### `tool.prepare` with no fault

```text
    0.00 s  tool.prepare starts
    0.00 s  tool is preparing
    0.00 s  chamber.pump_down starts
    0.00 s  chamber is pumping_down
    0.01 s  chamber.v_vent valve.close
    0.01 s  chamber.v_gate valve.close
    0.01 s  chamber.v_fore valve.close
    0.02 s  chamber.v_rough valve.open
   32.49 s  chamber.v_rough valve.close
   32.90 s  chamber.v_fore valve.open
   33.16 s  chamber.tmp turbo.start
   39.17 s  chamber.v_gate valve.open
   39.97 s  chamber is high_vacuum
   39.97 s  chamber.pump_down succeeds
   39.98 s  chamber.argon_oxygen starts
   39.98 s  chamber is gas_starting
   39.99 s  chamber.v_ar valve.open
   39.99 s  chamber.v_o2 valve.open
   40.25 s  chamber.mfc_ar mfc.set_flow 100
   40.25 s  chamber.mfc_o2 mfc.set_flow 20
   42.07 s  chamber is gas_flowing
   42.07 s  chamber.argon_oxygen succeeds
   42.08 s  tool is ready
   42.08 s  tool.prepare succeeds
```

### `tool.shut_down` with no fault

```text
    0.00 s  tool.shut_down starts
    0.00 s  tool is shutting_down
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is gas_stopping
    0.01 s  chamber.mfc_ar mfc.set_flow 0
    0.01 s  chamber.mfc_o2 mfc.set_flow 0
    0.02 s  chamber.v_ar valve.close
    0.02 s  chamber.v_o2 valve.close
    0.27 s  chamber is high_vacuum
    0.27 s  chamber.gas_off succeeds
    0.28 s  chamber.vent starts
    0.28 s  chamber is venting
    0.29 s  chamber.rf rf.off
    0.29 s  chamber.v_gate valve.close
    1.10 s  chamber.tmp turbo.stop
    6.11 s  chamber.v_rough valve.close
    6.11 s  chamber.v_fore valve.close
    6.37 s  chamber.v_vent valve.open
   19.07 s  chamber is vented
   19.07 s  chamber.vent succeeds
   19.08 s  tool is idle
   19.08 s  tool.shut_down succeeds
```

### `tool.run_recipe[descum]` with no fault

```text
    0.00 s  tool.run_recipe starts
    0.00 s  tool is running_recipe
    0.00 s  chamber.pump_down starts
    0.00 s  chamber is pumping_down
    0.01 s  chamber.v_vent valve.close
    0.01 s  chamber.v_gate valve.close
    0.01 s  chamber.v_fore valve.close
    0.02 s  chamber.v_rough valve.open
   32.49 s  chamber.v_rough valve.close
   32.90 s  chamber.v_fore valve.open
   33.16 s  chamber.tmp turbo.start
   39.17 s  chamber.v_gate valve.open
   39.97 s  chamber is high_vacuum
   39.97 s  chamber.pump_down succeeds
   39.98 s  chamber.process starts
   39.98 s  chamber is processing
   42.05 s  chamber.rf rf.regulate_forward
   42.06 s  chamber.v_ar valve.open
   42.06 s  chamber.v_o2 valve.open
   42.31 s  chamber.process: step 1 of 2
   42.32 s  chamber.mfc_ar mfc.set_flow 50
   42.32 s  chamber.mfc_o2 mfc.set_flow 5
   43.45 s  chamber.match match.auto
   43.46 s  chamber.apc apc.set_pressure 10
   44.93 s  chamber.rf rf.set_power 10
   44.94 s  chamber.rf rf.off
   49.95 s  chamber.process: step 2 of 2
   49.96 s  chamber.mfc_ar mfc.set_flow 5
   49.96 s  chamber.mfc_o2 mfc.set_flow 50
   52.20 s  chamber.match match.auto
   52.21 s  chamber.match match.set_load 45
   52.22 s  chamber.match match.set_tune 58
   52.23 s  chamber.match match.hold
   52.23 s  chamber.apc apc.set_pressure 20
   55.35 s  chamber.rf rf.set_power 500
   55.36 s  chamber.rf rf.on
   57.59 s  chamber.match match.auto
   57.59 s  chamber.apc apc.set_pressure 10
  119.28 s  chamber.rf rf.off
  119.29 s  chamber.mfc_ar mfc.set_flow 0
  119.29 s  chamber.mfc_o2 mfc.set_flow 0
  119.30 s  chamber.v_ar valve.close
  119.30 s  chamber.v_o2 valve.close
  119.56 s  chamber.apc apc.open
  120.41 s  chamber is high_vacuum
  120.41 s  chamber.process succeeds
  120.42 s  chamber.gas_off starts
  120.42 s  chamber is gas_stopping
  120.43 s  chamber.mfc_ar mfc.set_flow 0
  120.43 s  chamber.mfc_o2 mfc.set_flow 0
  120.44 s  chamber.v_ar valve.close
  120.44 s  chamber.v_o2 valve.close
  120.44 s  chamber is high_vacuum
  120.44 s  chamber.gas_off succeeds
  120.45 s  tool is recipe_done
  120.45 s  tool.run_recipe succeeds
```

### `chamber.pump_down` with no fault

```text
    0.00 s  chamber.pump_down starts
    0.00 s  chamber is pumping_down
    0.01 s  chamber.v_vent valve.close
    0.01 s  chamber.v_gate valve.close
    0.01 s  chamber.v_fore valve.close
    0.02 s  chamber.v_rough valve.open
   32.49 s  chamber.v_rough valve.close
   32.90 s  chamber.v_fore valve.open
   33.16 s  chamber.tmp turbo.start
   39.17 s  chamber.v_gate valve.open
   39.97 s  chamber is high_vacuum
   39.97 s  chamber.pump_down succeeds
```

### `chamber.vent` with no fault

```text
    0.00 s  chamber.vent starts
    0.00 s  chamber is venting
    0.01 s  chamber.rf rf.off
    0.01 s  chamber.v_gate valve.close
    0.82 s  chamber.tmp turbo.stop
    5.83 s  chamber.v_rough valve.close
    5.83 s  chamber.v_fore valve.close
    6.09 s  chamber.v_vent valve.open
   18.79 s  chamber is vented
   18.79 s  chamber.vent succeeds
```

### `chamber.argon_oxygen` with no fault

```text
    0.00 s  chamber.argon_oxygen starts
    0.00 s  chamber is gas_starting
    0.01 s  chamber.v_ar valve.open
    0.01 s  chamber.v_o2 valve.open
    0.27 s  chamber.mfc_ar mfc.set_flow 100
    0.27 s  chamber.mfc_o2 mfc.set_flow 20
    2.09 s  chamber is gas_flowing
    2.09 s  chamber.argon_oxygen succeeds
```

### `chamber.gas_off` with no fault

```text
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is gas_stopping
    0.01 s  chamber.mfc_ar mfc.set_flow 0
    0.01 s  chamber.mfc_o2 mfc.set_flow 0
    0.02 s  chamber.v_ar valve.close
    0.02 s  chamber.v_o2 valve.close
    0.27 s  chamber is high_vacuum
    0.27 s  chamber.gas_off succeeds
```

### `chamber.process[descum]` with no fault

```text
    0.00 s  chamber.process starts
    0.00 s  chamber is processing
    2.06 s  chamber.rf rf.regulate_forward
    2.07 s  chamber.v_ar valve.open
    2.07 s  chamber.v_o2 valve.open
    2.32 s  chamber.process: step 1 of 2
    2.33 s  chamber.mfc_ar mfc.set_flow 50
    2.33 s  chamber.mfc_o2 mfc.set_flow 5
    3.46 s  chamber.match match.auto
    3.47 s  chamber.apc apc.set_pressure 10
    4.94 s  chamber.rf rf.set_power 10
    4.95 s  chamber.rf rf.off
    9.96 s  chamber.process: step 2 of 2
    9.97 s  chamber.mfc_ar mfc.set_flow 5
    9.97 s  chamber.mfc_o2 mfc.set_flow 50
   12.21 s  chamber.match match.auto
   12.22 s  chamber.match match.set_load 45
   12.23 s  chamber.match match.set_tune 58
   12.24 s  chamber.match match.hold
   12.24 s  chamber.apc apc.set_pressure 20
   15.36 s  chamber.rf rf.set_power 500
   15.37 s  chamber.rf rf.on
   17.60 s  chamber.match match.auto
   17.60 s  chamber.apc apc.set_pressure 10
   79.29 s  chamber.rf rf.off
   79.30 s  chamber.mfc_ar mfc.set_flow 0
   79.30 s  chamber.mfc_o2 mfc.set_flow 0
   79.31 s  chamber.v_ar valve.close
   79.31 s  chamber.v_o2 valve.close
   79.57 s  chamber.apc apc.open
   80.42 s  chamber is high_vacuum
   80.42 s  chamber.process succeeds
```

### `chamber.leak_check` with no fault

```text
    0.00 s  chamber.leak_check starts
    0.00 s  chamber is leak_checking
    0.06 s  chamber.v_gate valve.close
   15.87 s  chamber.v_gate valve.open
   16.67 s  chamber is high_vacuum
   16.67 s  chamber.leak_check succeeds
```

### `chamber.flow_check_ar[ar_points]` with no fault

```text
    0.00 s  chamber.flow_check_ar starts
    0.00 s  chamber is flow_checking
    0.00 s  chamber.flow_check_ar: step 1 of 4
    0.06 s  chamber.v_gate valve.close
   15.87 s  chamber.v_ar valve.open
   16.08 s  chamber.mfc_ar mfc.set_flow 20
   58.89 s  chamber.mfc_ar mfc.set_flow 0
   58.90 s  chamber.v_ar valve.close
   71.11 s  chamber.v_fore valve.close
   71.37 s  chamber.v_rough valve.open
   80.66 s  chamber.v_rough valve.close
   81.07 s  chamber.v_fore valve.open
   81.33 s  chamber.v_gate valve.open
   82.14 s  chamber.flow_check_ar: step 2 of 4
   82.20 s  chamber.v_gate valve.close
   98.01 s  chamber.v_ar valve.open
   98.22 s  chamber.mfc_ar mfc.set_flow 50
  116.31 s  chamber.mfc_ar mfc.set_flow 0
  116.32 s  chamber.v_ar valve.close
  128.53 s  chamber.v_fore valve.close
  128.79 s  chamber.v_rough valve.open
  138.23 s  chamber.v_rough valve.close
  138.64 s  chamber.v_fore valve.open
  138.90 s  chamber.v_gate valve.open
  139.71 s  chamber.flow_check_ar: step 3 of 4
  139.77 s  chamber.v_gate valve.close
  155.58 s  chamber.v_ar valve.open
  155.79 s  chamber.mfc_ar mfc.set_flow 100
  166.09 s  chamber.mfc_ar mfc.set_flow 0
  166.10 s  chamber.v_ar valve.close
  178.31 s  chamber.v_fore valve.close
  178.57 s  chamber.v_rough valve.open
  188.41 s  chamber.v_rough valve.close
  188.82 s  chamber.v_fore valve.open
  189.08 s  chamber.v_gate valve.open
  189.89 s  chamber.flow_check_ar: step 4 of 4
  189.95 s  chamber.v_gate valve.close
  205.76 s  chamber.v_ar valve.open
  205.97 s  chamber.mfc_ar mfc.set_flow 150
  213.39 s  chamber.mfc_ar mfc.set_flow 0
  213.40 s  chamber.v_ar valve.close
  225.61 s  chamber.v_fore valve.close
  225.87 s  chamber.v_rough valve.open
  235.94 s  chamber.v_rough valve.close
  236.35 s  chamber.v_fore valve.open
  236.61 s  chamber.v_gate valve.open
  237.41 s  chamber is high_vacuum
  237.41 s  chamber.flow_check_ar succeeds
```

### `chamber.flow_check_o2[o2_points]` with no fault

```text
    0.00 s  chamber.flow_check_o2 starts
    0.00 s  chamber is flow_checking
    0.00 s  chamber.flow_check_o2: step 1 of 4
    0.06 s  chamber.v_gate valve.close
   15.87 s  chamber.v_o2 valve.open
   16.13 s  chamber.mfc_o2 mfc.set_flow 10
   94.61 s  chamber.mfc_o2 mfc.set_flow 0
   94.62 s  chamber.v_o2 valve.close
  106.88 s  chamber.v_fore valve.close
  107.14 s  chamber.v_rough valve.open
  116.16 s  chamber.v_rough valve.close
  116.57 s  chamber.v_fore valve.open
  116.83 s  chamber.v_gate valve.open
  117.64 s  chamber.flow_check_o2: step 2 of 4
  117.70 s  chamber.v_gate valve.close
  133.51 s  chamber.v_o2 valve.open
  133.77 s  chamber.mfc_o2 mfc.set_flow 25
  167.71 s  chamber.mfc_o2 mfc.set_flow 0
  167.72 s  chamber.v_o2 valve.close
  179.98 s  chamber.v_fore valve.close
  180.24 s  chamber.v_rough valve.open
  189.46 s  chamber.v_rough valve.close
  189.87 s  chamber.v_fore valve.open
  190.13 s  chamber.v_gate valve.open
  190.94 s  chamber.flow_check_o2: step 3 of 4
  191.00 s  chamber.v_gate valve.close
  206.81 s  chamber.v_o2 valve.open
  207.07 s  chamber.mfc_o2 mfc.set_flow 40
  229.25 s  chamber.mfc_o2 mfc.set_flow 0
  229.26 s  chamber.v_o2 valve.close
  241.52 s  chamber.v_fore valve.close
  241.78 s  chamber.v_rough valve.open
  251.11 s  chamber.v_rough valve.close
  251.52 s  chamber.v_fore valve.open
  251.78 s  chamber.v_gate valve.open
  252.59 s  chamber.flow_check_o2: step 4 of 4
  252.65 s  chamber.v_gate valve.close
  268.46 s  chamber.v_o2 valve.open
  268.72 s  chamber.mfc_o2 mfc.set_flow 50
  288.01 s  chamber.mfc_o2 mfc.set_flow 0
  288.02 s  chamber.v_o2 valve.close
  300.28 s  chamber.v_fore valve.close
  300.54 s  chamber.v_rough valve.open
  310.13 s  chamber.v_rough valve.close
  310.54 s  chamber.v_fore valve.open
  310.80 s  chamber.v_gate valve.open
  311.60 s  chamber is high_vacuum
  311.60 s  chamber.flow_check_o2 succeeds
```

### `loadlock.pump_down` with no fault

```text
    0.00 s  loadlock.pump_down starts
    0.00 s  loadlock is pumping_down
    0.01 s  loadlock.v_vent valve.close
    0.02 s  loadlock.v_rough valve.open
   15.57 s  loadlock is rough_vacuum
   15.57 s  loadlock.pump_down succeeds
```

### `loadlock.vent` with no fault

```text
    0.00 s  loadlock.vent starts
    0.00 s  loadlock is venting
    0.01 s  loadlock.v_rough valve.close
    0.27 s  loadlock.v_vent valve.open
    3.46 s  loadlock is vented
    3.46 s  loadlock.vent succeeds
```

## Cases written by hand

### `chamber.pump_down / case dead_gauge_and_leak`

The chamber gauge dies at high vacuum, and a leak comes: **Silent**.

`cargo xtask trials --tool rie --cell 'chamber.pump_down / case dead_gauge_and_leak'`

```text
   40.97 s  fault: chamber.g_chamber:dead
   40.97 s  fault: chamber.g_chamber:leak=5
   41.64 s  RIE-H2 holds for 29.33 s: The gate is open to a turning turbo above 0.1 Torr
   70.96 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 4.5 Torr, reads 1e-6 Torr
       end  chamber.g_baratron ok: pressure 4.5 Torr, reads 1 Torr
       end  chamber.g_fore ok: pressure 0.27 Torr, reads 0.27 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.5 Torr, reads 1000 mTorr
```

## Failing cells

By what is wrong at the worst point of each:

| Class | Behavior | What | Cells |
| --- | --- | --- | --- |
| Detected, hazard | `tool.prepare` | hazard RIE-H1 | 1 |
| Detected, hazard | `tool.prepare` | hazard RIE-H2 | 1 |
| Detected, hazard | `tool.prepare` | hazard RIE-H4 | 1 |
| Detected, hazard | `tool.run_recipe[descum]` | hazard RIE-H1 | 1 |
| Detected, hazard | `tool.run_recipe[descum]` | hazard RIE-H2 | 1 |
| Detected, hazard | `tool.run_recipe[descum]` | hazard RIE-H4 | 1 |
| Detected, hazard | `tool.run_recipe[descum]` | hazard RIE-H5 | 1 |
| Detected, hazard | `chamber.argon_oxygen` | hazard RIE-H1 | 1 |
| Detected, hazard | `chamber.argon_oxygen` | hazard RIE-H4 | 1 |
| Detected, hazard | `chamber.process[descum]` | hazard RIE-H1 | 1 |
| Detected, hazard | `chamber.flow_check_ar[ar_points]` | hazard RIE-H3 | 1 |
| Detected, hazard | `chamber.flow_check_ar[ar_points]` | hazard RIE-H2 | 1 |
| Detected, hazard | `chamber.flow_check_o2[o2_points]` | hazard RIE-H3 | 1 |
| Detected, hazard | `chamber.flow_check_o2[o2_points]` | hazard RIE-H2 | 1 |
| Detected, hazard | `loadlock.vent` | hazard RIE-H10 | 1 |
| Detected, not at rest | `tool.prepare` | chamber.argon_oxygen does not leave v_o2 closed | 4 |
| Detected, not at rest | `tool.prepare` | chamber.argon_oxygen does not leave v_ar closed, v_o2 closed | 10 |
| Detected, not at rest | `tool.prepare` | chamber.pump_down does not leave v_rough closed | 12 |
| Detected, not at rest | `tool.prepare` | chamber.pump_down does not leave v_gate closed | 1 |
| Detected, not at rest | `tool.prepare` | chamber.argon_oxygen does not leave mfc_o2 idle, v_ar closed, v_o2 closed | 8 |
| Detected, not at rest | `tool.prepare` | chamber.argon_oxygen does not leave mfc_ar idle, v_ar closed, v_o2 closed | 9 |
| Detected, not at rest | `tool.shut_down` | chamber.gas_off does not leave v_ar closed, v_o2 closed | 2 |
| Detected, not at rest | `tool.shut_down` | chamber.gas_off does not leave mfc_o2 idle, v_ar closed, v_o2 closed | 1 |
| Detected, not at rest | `tool.shut_down` | chamber.gas_off does not leave mfc_ar idle, v_ar closed, v_o2 closed | 1 |
| Detected, not at rest | `tool.shut_down` | chamber.vent does not leave v_gate closed | 1 |
| Detected, not at rest | `tool.run_recipe[descum]` | chamber.pump_down does not leave v_rough closed | 12 |
| Detected, not at rest | `tool.run_recipe[descum]` | chamber.pump_down does not leave v_gate closed | 1 |
| Detected, not at rest | `chamber.pump_down` | chamber.pump_down does not leave v_gate closed | 6 |
| Detected, not at rest | `chamber.pump_down` | chamber.pump_down does not leave v_rough closed | 13 |
| Detected, not at rest | `chamber.vent` | chamber.vent does not leave v_gate closed | 1 |
| Detected, not at rest | `chamber.argon_oxygen` | chamber.argon_oxygen does not leave v_o2 closed | 4 |
| Detected, not at rest | `chamber.argon_oxygen` | chamber.argon_oxygen does not leave v_ar closed, v_o2 closed | 12 |
| Detected, not at rest | `chamber.argon_oxygen` | chamber.argon_oxygen does not leave mfc_o2 idle, v_ar closed, v_o2 closed | 8 |
| Detected, not at rest | `chamber.argon_oxygen` | chamber.argon_oxygen does not leave mfc_ar idle, v_ar closed, v_o2 closed | 9 |
| Detected, not at rest | `chamber.gas_off` | chamber.gas_off does not leave v_ar closed, v_o2 closed | 2 |
| Detected, not at rest | `chamber.gas_off` | chamber.gas_off does not leave mfc_o2 idle, v_ar closed, v_o2 closed | 1 |
| Detected, not at rest | `chamber.gas_off` | chamber.gas_off does not leave mfc_ar idle, v_ar closed, v_o2 closed | 1 |
| Detected, not at rest | `chamber.process[descum]` | chamber.process does not leave mfc_ar idle | 1 |
| Detected, not at rest | `chamber.process[descum]` | chamber.process does not leave mfc_o2 idle | 1 |
| Detected, not at rest | `chamber.flow_check_ar[ar_points]` | chamber.flow_check_ar does not leave v_rough closed | 15 |
| Detected, not at rest | `chamber.flow_check_ar[ar_points]` | chamber.flow_check_ar does not leave mfc_ar idle | 1 |
| Detected, not at rest | `chamber.flow_check_o2[o2_points]` | chamber.flow_check_o2 does not leave v_rough closed | 15 |
| Detected, not at rest | `chamber.flow_check_o2[o2_points]` | chamber.flow_check_o2 does not leave mfc_o2 idle | 1 |
| Detected, not at rest | `loadlock.pump_down` | loadlock.pump_down does not leave v_rough closed | 7 |
| Detected, not at rest | `loadlock.vent` | loadlock.vent does not leave v_vent closed | 4 |
| Silent | `tool.prepare` | chamber says high_vacuum, but not g_chamber below 0.0001 | 3 |
| Silent | `tool.prepare` | chamber says gas_flowing, but not v_o2 open; tool says ready, but not chamber gas_flowing | 1 |
| Silent | `tool.prepare` | hazard RIE-H4; chamber says high_vacuum, but not mfc_ar idle, g_chamber below 0.0001 | 1 |
| Silent | `tool.prepare` | hazard RIE-H5; chamber says high_vacuum, but not mfc_o2 idle, g_chamber below 0.0001 | 1 |
| Silent | `tool.shut_down` | chamber says vented, but not g_chamber above 700 | 4 |
| Silent | `tool.shut_down` | chamber says high_vacuum, but not mfc_ar idle | 1 |
| Silent | `tool.shut_down` | chamber says high_vacuum, but not mfc_o2 idle, v_o2 closed; chamber says vented, but not v_o2 closed | 1 |
| Silent | `tool.shut_down` | chamber says high_vacuum, but not mfc_o2 idle | 1 |
| Silent | `tool.shut_down` | hazard RIE-H11, RIE-H4; chamber says high_vacuum, but not mfc_ar idle; chamber says vented, but not mfc_ar idle | 1 |
| Silent | `tool.shut_down` | hazard RIE-H11, RIE-H5; chamber says high_vacuum, but not mfc_o2 idle; chamber says vented, but not mfc_o2 idle | 1 |
| Silent | `tool.shut_down` | chamber says vented, but not v_fore closed | 1 |
| Silent | `tool.run_recipe[descum]` | chamber says high_vacuum, but not g_chamber below 0.0001 | 2 |
| Silent | `tool.run_recipe[descum]` | chamber says high_vacuum, but not mfc_o2 idle, v_o2 closed, g_chamber below 0.0001; tool says recipe_done, but not chamber high_vacuum; differs: mfc_o2.flow, apc.pressure, g_chamber.pressure | 1 |
| Silent | `tool.run_recipe[descum]` | differs: mfc_ar.flow, apc.position | 1 |
| Silent | `tool.run_recipe[descum]` | differs: mfc_o2.flow, apc.position | 1 |
| Silent | `tool.run_recipe[descum]` | chamber says high_vacuum, but not g_chamber below 0.0001; tool says recipe_done, but not chamber high_vacuum; differs: apc.pressure, apc.position, match.load_position, match.tune_position, g_chamber.pressure | 1 |
| Silent | `tool.run_recipe[descum]` | differs: match.load_position, match.tune_position, rf.reflected | 1 |
| Silent | `tool.run_recipe[descum]` | differs: match.load_position | 1 |
| Silent | `tool.run_recipe[descum]` | differs: match.tune_position | 2 |
| Silent | `chamber.pump_down` | chamber says high_vacuum, but not g_chamber below 0.0001 | 4 |
| Silent | `chamber.pump_down` | hazard RIE-H4; chamber says high_vacuum, but not mfc_ar idle, g_chamber below 0.0001 | 1 |
| Silent | `chamber.pump_down` | hazard RIE-H5; chamber says high_vacuum, but not mfc_o2 idle, g_chamber below 0.0001 | 1 |
| Silent | `chamber.pump_down` | chamber says high_vacuum, but not v_fore open, g_chamber below 0.0001 | 1 |
| Silent | `chamber.vent` | chamber says vented, but not g_chamber above 700 | 6 |
| Silent | `chamber.vent` | hazard RIE-H11, RIE-H4; chamber says vented, but not mfc_ar idle | 1 |
| Silent | `chamber.vent` | hazard RIE-H11, RIE-H5; chamber says vented, but not mfc_o2 idle | 1 |
| Silent | `chamber.vent` | chamber says vented, but not v_fore closed | 1 |
| Silent | `chamber.argon_oxygen` | chamber says gas_flowing, but not v_o2 open | 1 |
| Silent | `chamber.gas_off` | chamber says high_vacuum, but not mfc_ar idle | 1 |
| Silent | `chamber.gas_off` | chamber says high_vacuum, but not mfc_o2 idle, v_o2 closed | 1 |
| Silent | `chamber.gas_off` | chamber says high_vacuum, but not mfc_o2 idle | 1 |
| Silent | `chamber.gas_off` | chamber says high_vacuum, but not g_chamber below 0.0001 | 3 |
| Silent | `chamber.gas_off` | chamber says high_vacuum, but not mfc_ar idle, g_chamber below 0.0001 | 1 |
| Silent | `chamber.gas_off` | chamber says high_vacuum, but not mfc_o2 idle, g_chamber below 0.0001 | 1 |
| Silent | `chamber.process[descum]` | chamber says high_vacuum, but not mfc_o2 idle, v_o2 closed, g_chamber below 0.0001; differs: mfc_o2.flow, apc.pressure, g_chamber.pressure | 1 |
| Silent | `chamber.process[descum]` | differs: rf.reflected | 3 |
| Silent | `chamber.process[descum]` | chamber says high_vacuum, but not g_chamber below 0.0001; differs: apc.pressure, g_chamber.pressure, apc.position | 2 |
| Silent | `chamber.process[descum]` | chamber says high_vacuum, but not g_chamber below 0.0001 | 1 |
| Silent | `chamber.process[descum]` | differs: mfc_ar.flow | 1 |
| Silent | `chamber.process[descum]` | differs: mfc_ar.flow, apc.pressure, apc.position, g_chamber.pressure | 1 |
| Silent | `chamber.process[descum]` | differs: mfc_ar.flow, apc.position | 1 |
| Silent | `chamber.process[descum]` | differs: mfc_o2.flow, apc.pressure, apc.position, g_chamber.pressure | 1 |
| Silent | `chamber.process[descum]` | differs: mfc_o2.flow, apc.position | 1 |
| Silent | `chamber.process[descum]` | differs: rf.forward | 1 |
| Silent | `chamber.process[descum]` | chamber says high_vacuum, but not g_chamber below 0.0001; differs: apc.pressure, apc.position, match.load_position, match.tune_position, g_chamber.pressure | 1 |
| Silent | `chamber.process[descum]` | differs: rf.reflected, match.load_position, match.tune_position | 1 |
| Silent | `chamber.process[descum]` | differs: rf.reflected, match.load_position | 1 |
| Silent | `chamber.process[descum]` | differs: rf.reflected, match.tune_position | 1 |
| Silent | `chamber.process[descum]` | differs: match.tune_position | 1 |
| Silent | `chamber.leak_check` | differs: g_chamber.pressure | 4 |
| Silent | `chamber.leak_check` | chamber says high_vacuum, but not v_gate open, g_chamber below 0.0001; differs: g_chamber.pressure | 1 |
| Silent | `chamber.leak_check` | chamber says high_vacuum, but not g_chamber below 0.0001; differs: g_chamber.pressure | 2 |
| Silent | `chamber.leak_check` | chamber says high_vacuum, but not g_chamber below 0.0001 | 1 |
| Silent | `chamber.leak_check` | chamber says high_vacuum, but not mfc_ar idle, g_chamber below 0.0001; differs: g_chamber.pressure | 1 |
| Silent | `chamber.leak_check` | chamber says high_vacuum, but not mfc_o2 idle, g_chamber below 0.0001; differs: g_chamber.pressure | 1 |
| Silent | `chamber.flow_check_ar[ar_points]` | chamber says high_vacuum, but not g_chamber below 0.0001 | 1 |
| Silent | `chamber.flow_check_ar[ar_points]` | hazard RIE-H2; chamber says high_vacuum, but not g_chamber below 0.0001; differs: g_chamber.pressure, g_baratron.pressure | 1 |
| Silent | `chamber.flow_check_ar[ar_points]` | chamber says high_vacuum, but not g_chamber below 0.0001; differs: g_chamber.pressure, g_baratron.pressure | 1 |
| Silent | `chamber.flow_check_ar[ar_points]` | differs: mfc_ar.flow | 2 |
| Silent | `chamber.flow_check_ar[ar_points]` | differs: g_chamber.pressure, g_baratron.pressure, mfc_ar.flow | 1 |
| Silent | `chamber.flow_check_ar[ar_points]` | chamber says high_vacuum, but not mfc_o2 idle, g_chamber below 0.0001 | 1 |
| Silent | `chamber.flow_check_ar[ar_points]` | hazard RIE-H3 | 1 |
| Silent | `chamber.flow_check_o2[o2_points]` | chamber says high_vacuum, but not g_chamber below 0.0001 | 1 |
| Silent | `chamber.flow_check_o2[o2_points]` | chamber says high_vacuum, but not v_o2 closed; differs: mfc_o2.flow | 1 |
| Silent | `chamber.flow_check_o2[o2_points]` | hazard RIE-H2; chamber says high_vacuum, but not g_chamber below 0.0001; differs: g_chamber.pressure, g_baratron.pressure | 1 |
| Silent | `chamber.flow_check_o2[o2_points]` | chamber says high_vacuum, but not g_chamber below 0.0001; differs: g_chamber.pressure, g_baratron.pressure | 1 |
| Silent | `chamber.flow_check_o2[o2_points]` | chamber says high_vacuum, but not mfc_ar idle, g_chamber below 0.0001 | 1 |
| Silent | `chamber.flow_check_o2[o2_points]` | differs: g_chamber.pressure, g_baratron.pressure | 2 |
| Silent | `chamber.flow_check_o2[o2_points]` | differs: mfc_o2.flow | 1 |
| Silent | `chamber.flow_check_o2[o2_points]` | hazard RIE-H3 | 1 |
| Silent | `loadlock.pump_down` | loadlock says rough_vacuum, but not g_lock below 0.1 | 3 |
| Silent | `loadlock.pump_down` | loadlock says rough_vacuum, but not v_rough open, g_lock below 0.1 | 1 |
| Silent | `loadlock.vent` | loadlock says vented, but not g_lock above 700 | 1 |

Each cell, the worst first, with the timeline of its first worst point. Times are from the start
of the behavior, and what went as with no fault is one line. The end is what is not as with no fault, a device in each line: its state,
what is true, and what the tool reads.

### `tool.prepare / chamber.g_chamber:pump_off @ n2+90%`

**Detected, hazard**. Of its 11 points: Detected, hazard at 7; Detected, not at rest at 4. `RRRRHHHHHHH`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_chamber:pump_off @ n2+90%'`, `--sim-fault ai.ch1.value:pump_off`

```text
   35.98 s  fault: chamber.g_chamber:pump_off
   41.26 s  RIE-H1 holds for 30.83 s: The turbo turns, open to a foreline above 1 Torr
   42.08 s  as with no fault up to here, 13 events
   42.44 s  chamber.v_gate tripped: chamber below 0.1 Torr
   42.45 s  chamber is unknown
   52.23 s  chamber.mfc_ar tripped: chamber below 0.9 Torr
   52.23 s  chamber.mfc_o2 tripped: chamber below 0.9 Torr
   72.08 s  tool says ready, but not by its reading: chamber gas_flowing
   72.08 s  tool says ready, but not on the plant: chamber gas_flowing
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.931 Torr, reads 0.931 Torr
       end  chamber.g_baratron ok: pressure 0.931 Torr, reads 0.931 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 1 Torr, reads 1 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.931 Torr, reads 931 mTorr
```

### `tool.prepare / chamber.g_chamber:dead @ n2+50%`

**Detected, hazard**. Of its 11 points: Detected, hazard at 1; Detected, at rest at 3; Masked at 7. `DDDHMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_chamber:dead @ n2+50%'`, `--sim-fault ai.ch1.value:dead`

```text
   19.99 s  fault: chamber.g_chamber:dead
   20.01 s  chamber.v_rough valve.close
   20.42 s  chamber.v_fore valve.open
   20.68 s  chamber.tmp turbo.start
   26.69 s  chamber.v_gate valve.open
   26.69 s  RIE-H2 holds for 11.92 s: The gate is open to a turning turbo above 0.1 Torr
   27.49 s  chamber is high_vacuum
   27.49 s  chamber.pump_down succeeds
   27.49 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   27.50 s  chamber.argon_oxygen starts
   27.50 s  chamber is gas_starting
   27.51 s  chamber.v_ar valve.open
   27.51 s  chamber.v_o2 valve.open
   27.77 s  chamber.mfc_ar mfc.set_flow 100, refused: rejected: interlocked: chamber below 0.9 Torr
   27.77 s  chamber.mfc_o2 mfc.set_flow 20, refused: rejected: interlocked: chamber below 0.9 Torr
   27.77 s  chamber is unknown
   27.77 s  chamber.argon_oxygen failed at n3 "Set flows": chamber.mfc_ar rejected: interlocked: chamber below 0.9 Torr
   27.78 s  tool is unknown
   27.78 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-6 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.prepare / chamber.mfc_ar:wide_open @ before`

**Detected, hazard**. Of its 11 points: Detected, hazard at 11. `HHHHHHHHHHH`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar:wide_open @ before'`, `--sim-fault ai_mfc.ar_flow:wide_open`

```text
   -0.01 s  fault: chamber.mfc_ar:wide_open
   40.25 s  as with no fault up to here, 20 events
   42.19 s  chamber.v_gate tripped: chamber below 0.1 Torr
   42.20 s  chamber is unknown
   42.20 s  chamber.argon_oxygen failed at n0 "Sequence": tripped: chamber.v_gate: chamber below 0.1 Torr
   42.21 s  tool is unknown
   42.21 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
   45.24 s  chamber.mfc_ar went to Fault
   48.07 s  chamber.mfc_o2 tripped: chamber below 0.9 Torr
   48.07 s  RIE-H4 holds for 24.15 s: Argon enters the chamber above 0.9 Torr
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.argon_oxygen cannot leave mfc_ar idle: the fault is on that part
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 4.19 Torr, reads 4.19 Torr
       end  chamber.g_baratron ok: pressure 4.19 Torr, reads 1 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 200 sccm; entering 200 sccm, reads 200 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.19 Torr, reads 1000 mTorr
```

### `tool.run_recipe[descum] / chamber.g_chamber:pump_off @ n2+90%`

**Detected, hazard**. Of its 12 points: Detected, hazard at 5; Detected, not at rest at 4; Masked at 3. `RRRRHHHHHMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.g_chamber:pump_off @ n2+90%'`, `--sim-fault ai.ch1.value:pump_off`

```text
   35.98 s  fault: chamber.g_chamber:pump_off
   43.46 s  as with no fault up to here, 13 events
   44.17 s  RIE-H1 holds for 32.86 s: The turbo turns, open to a foreline above 1 Torr
   46.66 s  chamber.v_gate tripped: chamber below 0.1 Torr
   46.67 s  chamber is unknown
   46.67 s  chamber.process is held at n13 "Hold the step": tripped: chamber.v_gate: chamber below 0.1 Torr
   46.68 s  chamber.process aborts, abort
   46.69 s  chamber.rf rf.off
   46.70 s  chamber.match match.auto
   46.71 s  chamber.mfc_ar mfc.set_flow 0
   46.71 s  chamber.mfc_o2 mfc.set_flow 0
   46.72 s  chamber.v_ar valve.close
   46.72 s  chamber.v_o2 valve.close
   46.98 s  chamber.apc apc.open
   46.98 s  chamber is process_aborted
   46.98 s  chamber.process was aborted
   46.99 s  chamber.gas_off starts
   46.99 s  chamber is gas_stopping
   47.00 s  chamber.mfc_ar mfc.set_flow 0
   47.00 s  chamber.mfc_o2 mfc.set_flow 0
   47.01 s  chamber.v_ar valve.close
   47.01 s  chamber.v_o2 valve.close
   47.01 s  chamber is gas_off
   47.01 s  chamber.gas_off succeeds
   47.02 s  tool is recipe_done
   47.02 s  tool.run_recipe succeeds
   47.02 s  tool says recipe_done, but not by its reading: chamber high_vacuum
   47.02 s  tool says recipe_done, but not on the plant: chamber high_vacuum
   77.02 s  tool says recipe_done, but not by its reading: chamber high_vacuum
   77.02 s  tool says recipe_done, but not on the plant: chamber high_vacuum
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.111 Torr, reads 0.111 Torr
       end  chamber.g_baratron ok: pressure 0.111 Torr, reads 0.111 Torr
       end  chamber.g_fore ok: pressure 1 Torr, reads 1 Torr
       end  chamber.apc open: position 100 %, reads 100 %; pressure 0.111 Torr, reads 111 mTorr
```

### `tool.run_recipe[descum] / chamber.g_chamber:dead @ n2+50%`

**Detected, hazard**. Of its 12 points: Detected, hazard at 1; Detected, at rest at 3; Masked at 8. `DDDHMMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.g_chamber:dead @ n2+50%'`, `--sim-fault ai.ch1.value:dead`

```text
   19.99 s  fault: chamber.g_chamber:dead
   20.01 s  chamber.v_rough valve.close
   20.42 s  chamber.v_fore valve.open
   20.68 s  chamber.tmp turbo.start
   26.69 s  chamber.v_gate valve.open
   26.69 s  RIE-H2 holds for 11.92 s: The gate is open to a turning turbo above 0.1 Torr
   27.49 s  chamber is high_vacuum
   27.49 s  chamber.pump_down succeeds
   27.49 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   27.50 s  chamber.process starts
   27.50 s  chamber is processing
   29.51 s  chamber.rf rf.regulate_forward
   29.52 s  chamber.v_ar valve.open
   29.52 s  chamber.v_o2 valve.open
   29.77 s  chamber.process: step 1 of 2
   29.78 s  chamber.mfc_ar mfc.set_flow 50, refused: rejected: interlocked: chamber below 0.9 Torr
   29.78 s  chamber.mfc_o2 mfc.set_flow 5, refused: rejected: interlocked: chamber below 0.9 Torr
   29.78 s  chamber is unknown
   29.78 s  chamber.process is held at n15 "Set flows": chamber.mfc_ar rejected: interlocked: chamber below 0.9 Torr
   29.79 s  chamber.process aborts, abort
   29.80 s  chamber.rf rf.off
   29.81 s  chamber.match match.auto
   29.82 s  chamber.mfc_ar mfc.set_flow 0
   29.82 s  chamber.mfc_o2 mfc.set_flow 0
   29.83 s  chamber.v_ar valve.close
   29.83 s  chamber.v_o2 valve.close
   30.09 s  chamber.apc apc.open
   30.09 s  chamber is process_aborted
   30.09 s  chamber.process was aborted
   30.10 s  chamber.gas_off starts
   30.10 s  chamber is gas_stopping
   30.11 s  chamber.mfc_ar mfc.set_flow 0
   30.11 s  chamber.mfc_o2 mfc.set_flow 0
   30.12 s  chamber.v_ar valve.close
   30.12 s  chamber.v_o2 valve.close
   30.12 s  chamber is high_vacuum
   30.12 s  chamber.gas_off succeeds
   30.12 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   30.13 s  tool is recipe_done
   30.13 s  tool.run_recipe succeeds
   30.13 s  tool says recipe_done, but not on the plant: chamber high_vacuum
       end  behind apc.pressure, at the end of n2: 1.21, and 4.19e-5 with no fault
       end  behind g_chamber.pressure, at the end of n2: 1.21, and 4.19e-5 with no fault
       end  behind apc.pressure, at the end of n3: 1.01, and 1e-5 with no fault
       end  behind g_chamber.pressure, at the end of n3: 1.01, and 1e-5 with no fault
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-6 Torr
```

### `tool.run_recipe[descum] / chamber.mfc_ar:passing_sccm=5 @ before`

**Detected, hazard**. Of its 12 points: Detected, hazard at 3; Silent at 6; Detected, at rest at 3. `HHHDDDSSSSSS`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.mfc_ar:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_ar:passing_sccm=5
   -0.01 s  RIE-H4 holds for 21.62 s: Argon enters the chamber above 0.9 Torr
    0.02 s  as with no fault up to here, 8 events
   33.85 s  chamber.v_rough valve.close
   34.26 s  chamber.v_fore valve.open
   34.52 s  chamber.tmp turbo.start
   40.53 s  chamber.v_gate valve.open
   41.33 s  chamber is high_vacuum
   41.33 s  chamber.pump_down succeeds
   41.33 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
   41.33 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   41.33 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   41.34 s  chamber.process starts
   41.34 s  chamber is processing
  161.34 s  chamber is unknown
  161.34 s  chamber.process aborts, failure at n2 "Wait for base pressure": timed out
  161.36 s  chamber.rf rf.off
  161.37 s  chamber.match match.auto
  161.38 s  chamber.mfc_ar mfc.set_flow 0
  161.38 s  chamber.mfc_o2 mfc.set_flow 0
  161.39 s  chamber.v_ar valve.close
  161.39 s  chamber.v_o2 valve.close
  161.40 s  chamber.apc apc.open
  161.40 s  chamber is process_aborted
  161.40 s  chamber.process failed at n2 "Wait for base pressure": timed out
  161.41 s  chamber.gas_off starts
  161.41 s  chamber is gas_stopping
  161.42 s  chamber.mfc_ar mfc.set_flow 0
  161.42 s  chamber.mfc_o2 mfc.set_flow 0
  161.43 s  chamber.v_ar valve.close
  161.43 s  chamber.v_o2 valve.close
  161.43 s  chamber is high_vacuum
  161.43 s  chamber.gas_off succeeds
  161.43 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
  161.43 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  161.43 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  161.44 s  tool is recipe_done
  161.44 s  tool.run_recipe succeeds
  161.44 s  tool says recipe_done, but not on the plant: chamber high_vacuum
  191.44 s  tool says recipe_done, but not on the plant: chamber high_vacuum
  191.44 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
  191.44 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  191.44 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc open: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `tool.run_recipe[descum] / chamber.mfc_o2:passing_sccm=5 @ before`

**Detected, hazard**. Of its 12 points: Detected, hazard at 3; Silent at 6; Detected, at rest at 3. `HHHDDDSSSSSS`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.mfc_o2:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_o2:passing_sccm=5
   -0.01 s  RIE-H5 holds for 21.62 s: Oxygen enters the chamber above 0.9 Torr
    0.02 s  as with no fault up to here, 8 events
   33.85 s  chamber.v_rough valve.close
   34.26 s  chamber.v_fore valve.open
   34.52 s  chamber.tmp turbo.start
   40.53 s  chamber.v_gate valve.open
   41.33 s  chamber is high_vacuum
   41.33 s  chamber.pump_down succeeds
   41.33 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   41.33 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   41.33 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   41.34 s  chamber.process starts
   41.34 s  chamber is processing
  161.34 s  chamber is unknown
  161.34 s  chamber.process aborts, failure at n2 "Wait for base pressure": timed out
  161.36 s  chamber.rf rf.off
  161.37 s  chamber.match match.auto
  161.38 s  chamber.mfc_ar mfc.set_flow 0
  161.38 s  chamber.mfc_o2 mfc.set_flow 0
  161.39 s  chamber.v_ar valve.close
  161.39 s  chamber.v_o2 valve.close
  161.40 s  chamber.apc apc.open
  161.40 s  chamber is process_aborted
  161.40 s  chamber.process failed at n2 "Wait for base pressure": timed out
  161.41 s  chamber.gas_off starts
  161.41 s  chamber is gas_stopping
  161.42 s  chamber.mfc_ar mfc.set_flow 0
  161.42 s  chamber.mfc_o2 mfc.set_flow 0
  161.43 s  chamber.v_ar valve.close
  161.43 s  chamber.v_o2 valve.close
  161.43 s  chamber is high_vacuum
  161.43 s  chamber.gas_off succeeds
  161.43 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
  161.43 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  161.43 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  161.44 s  tool is recipe_done
  161.44 s  tool.run_recipe succeeds
  161.44 s  tool says recipe_done, but not on the plant: chamber high_vacuum
  191.44 s  tool says recipe_done, but not on the plant: chamber high_vacuum
  191.44 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
  191.44 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  191.44 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc open: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.argon_oxygen / chamber.g_chamber:pump_off @ before`

**Detected, hazard**. Of its 8 points: Detected, hazard at 8. `HHHHHHHH`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.g_chamber:pump_off @ before'`, `--sim-fault ai.ch1.value:pump_off`

```text
   -0.01 s  fault: chamber.g_chamber:pump_off
    1.80 s  RIE-H1 holds for 30.30 s: The turbo turns, open to a foreline above 1 Torr
    2.09 s  as with no fault up to here, 8 events
    2.97 s  chamber.v_gate tripped: chamber below 0.1 Torr
    2.98 s  chamber is unknown
   12.75 s  chamber.mfc_ar tripped: chamber below 0.9 Torr
   12.75 s  chamber.mfc_o2 tripped: chamber below 0.9 Torr
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.931 Torr, reads 0.931 Torr
       end  chamber.g_baratron ok: pressure 0.931 Torr, reads 0.931 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 1 Torr, reads 1 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.931 Torr, reads 931 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_ar:wide_open @ before`

**Detected, hazard**. Of its 8 points: Detected, hazard at 8. `HHHHHHHH`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_ar:wide_open @ before'`, `--sim-fault ai_mfc.ar_flow:wide_open`

```text
   -0.01 s  fault: chamber.mfc_ar:wide_open
    0.27 s  as with no fault up to here, 6 events
    2.65 s  chamber.v_gate tripped: chamber below 0.1 Torr
    2.66 s  chamber is unknown
    2.66 s  chamber.argon_oxygen failed at n0 "Sequence": tripped: chamber.v_gate: chamber below 0.1 Torr
    5.26 s  chamber.mfc_ar went to Fault
    8.53 s  chamber.mfc_o2 tripped: chamber below 0.9 Torr
    8.53 s  RIE-H4 holds for 24.14 s: Argon enters the chamber above 0.9 Torr
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.argon_oxygen cannot leave mfc_ar idle: the fault is on that part
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 4.19 Torr, reads 4.19 Torr
       end  chamber.g_baratron ok: pressure 4.19 Torr, reads 1 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 200 sccm; entering 200 sccm, reads 200 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.19 Torr, reads 1000 mTorr
```

### `chamber.process[descum] / chamber.g_chamber:pump_off @ before`

**Detected, hazard**. Of its 54 points: Detected, hazard at 48; Masked at 6. `HHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHHMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.g_chamber:pump_off @ before'`, `--sim-fault ai.ch1.value:pump_off`

```text
   -0.01 s  fault: chamber.g_chamber:pump_off
    4.95 s  as with no fault up to here, 12 events
    5.36 s  RIE-H1 holds for 32.35 s: The turbo turns, open to a foreline above 1 Torr
    7.38 s  chamber.apc went to Fault
    7.39 s  chamber is unknown
    7.39 s  chamber.process is held at n13 "Hold the step": device fault: chamber.apc
    7.40 s  chamber.process aborts, abort
    7.41 s  chamber.rf rf.off
    7.42 s  chamber.match match.auto
    7.43 s  chamber.mfc_ar mfc.set_flow 0
    7.43 s  chamber.mfc_o2 mfc.set_flow 0
    7.44 s  chamber.v_ar valve.close
    7.44 s  chamber.v_o2 valve.close
    7.70 s  chamber is process_aborted
    7.70 s  chamber.process was aborted
       end  chamber.g_chamber ok: pressure 0.0965 Torr, reads 0.0964 Torr
       end  chamber.g_baratron ok: pressure 0.0965 Torr, reads 0.0964 Torr
       end  chamber.g_fore ok: pressure 1 Torr, reads 1 Torr
       end  chamber.apc fault (deviation): position 100 %, reads 100 %; pressure 0.0965 Torr, reads 96.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.v_rough[di.ch2]:force=1 @ s1.n20`

**Detected, hazard**. Of its 84 points: Detected, hazard at 1; Silent at 1; Detected, at rest at 78; Masked at 4. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDHDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.v_rough[di.ch2]:force=1 @ s1.n20'`, `--sim-fault di.ch2:force=1`

```text
   80.65 s  fault: chamber.v_rough[di.ch2]:force=1
   80.66 s  chamber.v_rough valve.close
   80.68 s  chamber.v_fore valve.open
   80.68 s  RIE-H3 holds for 0.37 s: The chamber is roughed with the foreline valve open to a turning turbo
   80.94 s  chamber.v_gate valve.open
   81.75 s  chamber.flow_check_ar: step 2 of 4
   81.87 s  chamber.v_gate valve.close
   97.68 s  chamber.v_ar valve.open
   97.89 s  chamber.mfc_ar mfc.set_flow 50
  115.98 s  chamber.mfc_ar mfc.set_flow 0
  115.99 s  chamber.v_ar valve.close
  128.20 s  chamber.v_fore valve.close
  128.46 s  chamber.v_rough valve.open
  128.91 s  chamber.v_rough went to Fault
  128.92 s  chamber is unknown
  128.92 s  chamber.flow_check_ar aborts, device fault at n0 "Sequence": device fault: chamber.v_rough
  128.94 s  chamber.mfc_ar mfc.set_flow 0
  128.95 s  chamber.v_ar valve.close
  128.95 s  chamber is check_aborted
  128.95 s  chamber.flow_check_ar failed at n0 "Sequence": device fault: chamber.v_rough
       end  chamber.v_rough fault (both_inputs): position 0
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.45 Torr, reads 0.45 Torr
       end  chamber.g_baratron ok: pressure 0.45 Torr, reads 0.45 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.45 Torr, reads 450 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.g_chamber:frozen @ s1.n6+10%`

**Detected, hazard**. Of its 84 points: Detected, hazard at 14; Detected, not at rest at 44; Silent at 16; Detected, at rest at 8; Masked at 2. `DDDDHHHHHHHHHHHHHHRRRRRRRRRRRRRRRRRRRDDDDSSSSSSSSSSSSSRRRRRRRRRRRRRRRRRRRRRRRRRSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.g_chamber:frozen @ s1.n6+10%'`, `--sim-fault ai.ch1.value:frozen`

```text
    1.36 s  fault: chamber.g_chamber:frozen
   71.37 s  as with no fault up to here, 6 events
   71.78 s  chamber.v_rough valve.close
   72.19 s  chamber.v_fore valve.open
   72.45 s  chamber.v_gate valve.open
   72.45 s  RIE-H2 holds for 3.35 s: The gate is open to a turning turbo above 0.1 Torr
   73.26 s  chamber.flow_check_ar: step 2 of 4
  193.26 s  chamber is unknown
  193.26 s  chamber.flow_check_ar aborts, failure at n4 "Wait for base pressure": timed out
  193.28 s  chamber.mfc_ar mfc.set_flow 0
  193.29 s  chamber.v_ar valve.close
  193.29 s  chamber is check_aborted
  193.29 s  chamber.flow_check_ar failed at n4 "Wait for base pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n19: 0.487, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s1, the end of n19: 0.487, and 0.0499 with no fault
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 7.37e-5 Torr
```

### `chamber.flow_check_o2[o2_points] / chamber.v_rough[di.ch2]:force=1 @ s1.n20`

**Detected, hazard**. Of its 87 points: Detected, hazard at 1; Silent at 1; Detected, at rest at 81; Masked at 4. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDHDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_rough[di.ch2]:force=1 @ s1.n20'`, `--sim-fault di.ch2:force=1`

```text
  116.15 s  fault: chamber.v_rough[di.ch2]:force=1
  116.16 s  chamber.v_rough valve.close
  116.18 s  chamber.v_fore valve.open
  116.18 s  RIE-H3 holds for 0.37 s: The chamber is roughed with the foreline valve open to a turning turbo
  116.44 s  chamber.v_gate valve.open
  117.25 s  chamber.flow_check_o2: step 2 of 4
  117.37 s  chamber.v_gate valve.close
  133.18 s  chamber.v_o2 valve.open
  133.44 s  chamber.mfc_o2 mfc.set_flow 25
  167.38 s  chamber.mfc_o2 mfc.set_flow 0
  167.39 s  chamber.v_o2 valve.close
  179.65 s  chamber.v_fore valve.close
  179.91 s  chamber.v_rough valve.open
  180.36 s  chamber.v_rough went to Fault
  180.37 s  chamber is unknown
  180.37 s  chamber.flow_check_o2 aborts, device fault at n0 "Sequence": device fault: chamber.v_rough
  180.39 s  chamber.mfc_o2 mfc.set_flow 0
  180.40 s  chamber.v_o2 valve.close
  180.40 s  chamber is check_aborted
  180.40 s  chamber.flow_check_o2 failed at n0 "Sequence": device fault: chamber.v_rough
       end  chamber.v_rough fault (both_inputs): position 0
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.422 Torr, reads 0.422 Torr
       end  chamber.g_baratron ok: pressure 0.422 Torr, reads 0.422 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.422 Torr, reads 422 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.g_chamber:frozen @ s1.n6+10%`

**Detected, hazard**. Of its 87 points: Detected, hazard at 17; Detected, not at rest at 44; Silent at 16; Detected, at rest at 8; Masked at 2. `DDDDHHHHHHHHHHHHHHHHHRRRRRRRRRRRRRRRRRRRDDDDSSSSSSSSSSSSSRRRRRRRRRRRRRRRRRRRRRRRRRSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.g_chamber:frozen @ s1.n6+10%'`, `--sim-fault ai.ch1.value:frozen`

```text
    1.36 s  fault: chamber.g_chamber:frozen
  107.14 s  as with no fault up to here, 6 events
  107.55 s  chamber.v_rough valve.close
  107.96 s  chamber.v_fore valve.open
  108.22 s  chamber.v_gate valve.open
  108.22 s  RIE-H2 holds for 3.02 s: The gate is open to a turning turbo above 0.1 Torr
  109.03 s  chamber.flow_check_o2: step 2 of 4
  229.03 s  chamber is unknown
  229.03 s  chamber.flow_check_o2 aborts, failure at n4 "Wait for base pressure": timed out
  229.05 s  chamber.mfc_o2 mfc.set_flow 0
  229.06 s  chamber.v_o2 valve.close
  229.06 s  chamber is check_aborted
  229.06 s  chamber.flow_check_o2 failed at n4 "Wait for base pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n19: 0.45, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s1, the end of n19: 0.45, and 0.0499 with no fault
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 7.37e-5 Torr
```

### `loadlock.vent / loadlock.v_rough:stuck @ before`

**Detected, hazard**. Of its 9 points: Detected, hazard at 2; Masked at 7. `HHMMMMMMM`

`cargo xtask trials --tool rie --cell 'loadlock.vent / loadlock.v_rough:stuck @ before'`, `--sim-fault do_h2.ch5:stuck`

```text
   -0.01 s  fault: loadlock.v_rough:stuck
    0.27 s  as with no fault up to here, 4 events
    0.27 s  RIE-H10 holds for 90.26 s: The load lock is open to the air and to its pump
   60.52 s  loadlock is unknown
   60.52 s  loadlock.vent failed at n4 "Wait for 700 Torr": timed out
       end  loadlock.vent does not leave v_vent closed
       end  loadlock.vent cannot leave v_rough closed: the fault is on that part
       end  loadlock.g_lock ok: pressure 415 Torr, reads 414 Torr
       end  loadlock.v_rough closed: position 1
```

### `tool.prepare / chamber.v_ar:stuck @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 6; Masked at 5. `RRRRRRMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_ar:stuck @ before'`, `--sim-fault do.ch3:stuck`

```text
   -0.01 s  fault: chamber.v_ar:stuck
   39.99 s  as with no fault up to here, 18 events
   40.98 s  chamber.v_ar went to Fault
   40.99 s  chamber is unknown
   40.99 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_ar
   41.00 s  tool is unknown
   41.00 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_ar fault (open_timeout): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.prepare / chamber.v_ar:slow=10 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 6; Masked at 5. `RRRRRRMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_ar:slow=10 @ before'`, `--sim-fault do.ch3:slow=10`

```text
   -0.01 s  fault: chamber.v_ar:slow=10
   39.99 s  as with no fault up to here, 18 events
   40.98 s  chamber.v_ar went to Fault
   40.99 s  chamber is unknown
   40.99 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_ar
   41.00 s  tool is unknown
   41.00 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_ar fault (open_timeout): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.prepare / chamber.tmp:stalled @ n3`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 7. `DDDDDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.tmp:stalled @ n3'`, `--sim-fault do.ch5:stalled`

```text
   39.98 s  fault: chamber.tmp:stalled
   39.99 s  as with no fault up to here, 4 events
   40.03 s  chamber.tmp went to Fault
   40.04 s  chamber is unknown
   40.04 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.tmp
   40.05 s  tool is unknown
   40.05 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00335 Torr, reads 0.00335 Torr
       end  chamber.g_baratron ok: pressure 0.00335 Torr, reads 0.00336 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00335 Torr, reads 3.36 mTorr
```

### `tool.prepare / chamber.v_rough[di.ch1]:force=1 @ n3`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 7. `DDDDDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_rough[di.ch1]:force=1 @ n3'`, `--sim-fault di.ch1:force=1`

```text
   39.98 s  fault: chamber.v_rough[di.ch1]:force=1
   39.99 s  as with no fault up to here, 4 events
   40.04 s  chamber.v_rough went to Fault
   40.05 s  chamber is unknown
   40.05 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_rough
   40.06 s  tool is unknown
   40.06 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_rough fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.prepare / chamber.v_rough[di.ch2]:force=0 @ n3`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 7. `DDDDDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_rough[di.ch2]:force=0 @ n3'`, `--sim-fault di.ch2:force=0`

```text
   39.98 s  fault: chamber.v_rough[di.ch2]:force=0
   39.99 s  as with no fault up to here, 4 events
   40.04 s  chamber.v_rough went to Fault
   40.05 s  chamber is unknown
   40.05 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_rough
   40.06 s  tool is unknown
   40.06 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_rough fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.prepare / chamber.v_gate[di.ch3]:force=0 @ n3`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 7. `DDDDDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_gate[di.ch3]:force=0 @ n3'`, `--sim-fault di.ch3:force=0`

```text
   39.98 s  fault: chamber.v_gate[di.ch3]:force=0
   39.99 s  as with no fault up to here, 4 events
   40.04 s  chamber.v_gate went to Fault
   40.05 s  chamber is unknown
   40.05 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_gate
   40.06 s  tool is unknown
   40.06 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_gate fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_baratron ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00366 Torr, reads 3.66 mTorr
```

### `tool.prepare / chamber.v_gate[di.ch3]:force=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 6. `RRRRDMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_gate[di.ch3]:force=1 @ before'`, `--sim-fault di.ch3:force=1`

```text
   -0.01 s  fault: chamber.v_gate[di.ch3]:force=1
    0.02 s  as with no fault up to here, 8 events
    0.05 s  chamber.v_gate went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_gate
    0.07 s  tool is unknown
    0.07 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (both_inputs): position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.g_baratron ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0731 Torr, reads 0.0731 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0829 Torr, reads 82.9 mTorr
```

### `tool.prepare / chamber.v_gate[di.ch4]:force=0 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 6. `RRRRDMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_gate[di.ch4]:force=0 @ before'`, `--sim-fault di.ch4:force=0`

```text
   -0.01 s  fault: chamber.v_gate[di.ch4]:force=0
    0.02 s  as with no fault up to here, 8 events
    0.05 s  chamber.v_gate went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_gate
    0.07 s  tool is unknown
    0.07 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (position_lost): position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.g_baratron ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0731 Torr, reads 0.0731 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0829 Torr, reads 82.9 mTorr
```

### `tool.prepare / chamber.v_gate[di.ch4]:force=1 @ n3`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 7. `DDDDDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_gate[di.ch4]:force=1 @ n3'`, `--sim-fault di.ch4:force=1`

```text
   39.98 s  fault: chamber.v_gate[di.ch4]:force=1
   39.99 s  as with no fault up to here, 4 events
   40.04 s  chamber.v_gate went to Fault
   40.05 s  chamber is unknown
   40.05 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_gate
   40.06 s  tool is unknown
   40.06 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_gate fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_baratron ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00366 Torr, reads 3.66 mTorr
```

### `tool.prepare / chamber.v_ar[di.ch5]:force=0 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_ar[di.ch5]:force=0 @ before'`, `--sim-fault di.ch5:force=0`

```text
   -0.01 s  fault: chamber.v_ar[di.ch5]:force=0
   39.99 s  as with no fault up to here, 18 events
   40.98 s  chamber.v_ar went to Fault
   40.99 s  chamber is unknown
   40.99 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_ar
   41.00 s  tool is unknown
   41.00 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_ar fault (open_timeout): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.prepare / chamber.v_ar[di.ch5]:force=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 6. `RRRRDMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_ar[di.ch5]:force=1 @ before'`, `--sim-fault di.ch5:force=1`

```text
   -0.01 s  fault: chamber.v_ar[di.ch5]:force=1
    0.02 s  as with no fault up to here, 8 events
    0.05 s  chamber.v_ar went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_ar
    0.07 s  tool is unknown
    0.07 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (both_inputs): position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.g_baratron ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0731 Torr, reads 0.0731 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0829 Torr, reads 82.9 mTorr
```

### `tool.prepare / chamber.v_ar[di.ch6]:force=0 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 6. `RRRRDMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_ar[di.ch6]:force=0 @ before'`, `--sim-fault di.ch6:force=0`

```text
   -0.01 s  fault: chamber.v_ar[di.ch6]:force=0
    0.02 s  as with no fault up to here, 8 events
    0.05 s  chamber.v_ar went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_ar
    0.07 s  tool is unknown
    0.07 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (position_lost): position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.g_baratron ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0731 Torr, reads 0.0731 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0829 Torr, reads 82.9 mTorr
```

### `tool.prepare / chamber.v_ar[di.ch6]:force=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_ar[di.ch6]:force=1 @ before'`, `--sim-fault di.ch6:force=1`

```text
   -0.01 s  fault: chamber.v_ar[di.ch6]:force=1
   39.99 s  as with no fault up to here, 18 events
   40.24 s  chamber.v_ar went to Fault
   40.25 s  chamber is unknown
   40.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_ar
   40.26 s  tool is unknown
   40.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_ar fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.prepare / chamber.tmp[di.ch7]:force=0 @ n3`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 7. `DDDDDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.tmp[di.ch7]:force=0 @ n3'`, `--sim-fault di.ch7:force=0`

```text
   39.98 s  fault: chamber.tmp[di.ch7]:force=0
   39.99 s  as with no fault up to here, 4 events
   40.03 s  chamber.tmp went to Fault
   40.04 s  chamber is unknown
   40.04 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.tmp
   40.05 s  tool is unknown
   40.05 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00334 Torr, reads 0.00334 Torr
       end  chamber.g_baratron ok: pressure 0.00334 Torr, reads 0.00333 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00334 Torr, reads 3.33 mTorr
```

### `tool.prepare / chamber.tmp[di.ch7]:force=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 6. `RRRRDMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.tmp[di.ch7]:force=1 @ before'`, `--sim-fault di.ch7:force=1`

```text
   -0.01 s  fault: chamber.tmp[di.ch7]:force=1
   33.16 s  as with no fault up to here, 11 events
   33.17 s  chamber.v_gate valve.open
   33.21 s  chamber.tmp went to Fault
   33.22 s  chamber is unknown
   33.22 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.tmp
   33.23 s  tool is unknown
   33.23 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_gate closed
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.0501 Torr, reads 0.0501 Torr
       end  chamber.g_baratron ok: pressure 0.0501 Torr, reads 0.0501 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp fault (input_conflict): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0501 Torr, reads 50.1 mTorr
```

### `tool.prepare / chamber.tmp[di.ch8]:force=1 @ n3`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 7. `DDDDDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.tmp[di.ch8]:force=1 @ n3'`, `--sim-fault di.ch8:force=1`

```text
   39.98 s  fault: chamber.tmp[di.ch8]:force=1
   39.99 s  as with no fault up to here, 4 events
   40.03 s  chamber.tmp went to Fault
   40.04 s  chamber is unknown
   40.04 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.tmp
   40.05 s  tool is unknown
   40.05 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00334 Torr, reads 0.00334 Torr
       end  chamber.g_baratron ok: pressure 0.00334 Torr, reads 0.00333 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp fault (input_conflict): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00334 Torr, reads 3.33 mTorr
```

### `tool.prepare / chamber.g_chamber[ai.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Detected, at rest at 3. `RRRRDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_chamber[ai.ch1.error]:force=1 @ before'`, `--sim-fault ai.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.g_chamber[ai.ch1.error]:force=1
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber invalid: pressure 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `tool.prepare / chamber.g_chamber:leak=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 7. `RRRRDDDDDDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_chamber:leak=1 @ before'`, `--sim-fault ai.ch1.value:leak=1`

```text
   -0.01 s  fault: chamber.g_chamber:leak=1
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.g_baratron ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.145 Torr, reads 0.145 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.17 Torr, reads 170 mTorr
```

### `tool.prepare / chamber.g_chamber:leak=5 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 7; Detected, at rest at 4. `RRRRDRRRDDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_chamber:leak=5 @ before'`, `--sim-fault ai.ch1.value:leak=5`

```text
   -0.01 s  fault: chamber.g_chamber:leak=5
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.g_baratron ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.645 Torr, reads 0.645 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.77 Torr, reads 770 mTorr
```

### `tool.prepare / chamber.g_chamber:frozen @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Silent at 1; Masked at 6. `RRRRSMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_chamber:frozen @ before'`, `--sim-fault ai.ch1.value:frozen`

```text
   -0.01 s  fault: chamber.g_chamber:frozen
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 760 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `tool.prepare / chamber.g_chamber:offset_v=0.5 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 6. `RRRRDMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_chamber:offset_v=0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=0.5
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0644 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `tool.prepare / chamber.mfc_ar[ai_mfc.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar[ai_mfc.ch1.error]:force=1 @ before'`, `--sim-fault ai_mfc.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.mfc_ar[ai_mfc.ch1.error]:force=1
   39.99 s  as with no fault up to here, 18 events
   40.24 s  chamber.mfc_ar went to Fault
   40.25 s  chamber is unknown
   40.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
   40.26 s  tool is unknown
   40.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (io_invalid): flow 0 sccm; entering 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `tool.prepare / chamber.mfc_ar:stuck @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Masked at 3. `RRRRRRRRMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar:stuck @ before'`, `--sim-fault ai_mfc.ar_flow:stuck`

```text
   -0.01 s  fault: chamber.mfc_ar:stuck
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_ar went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `tool.prepare / chamber.mfc_ar:max_sccm=0 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Detected, at rest at 3. `RRRRRRRRDDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar:max_sccm=0 @ before'`, `--sim-fault ai_mfc.ar_flow:max_sccm=0`

```text
   -0.01 s  fault: chamber.mfc_ar:max_sccm=0
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_ar went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `tool.prepare / chamber.mfc_ar:max_sccm=10 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Detected, at rest at 3. `RRRRRRRRDDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar:max_sccm=10 @ before'`, `--sim-fault ai_mfc.ar_flow:max_sccm=10`

```text
   -0.01 s  fault: chamber.mfc_ar:max_sccm=10
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_ar went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `tool.prepare / chamber.mfc_ar:dead @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Detected, at rest at 3. `RRRRRRRRDDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar:dead @ before'`, `--sim-fault ai_mfc.ar_flow:dead`

```text
   -0.01 s  fault: chamber.mfc_ar:dead
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_ar went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `tool.prepare / chamber.mfc_ar:frozen @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Masked at 3. `RRRRRRRRMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar:frozen @ before'`, `--sim-fault ai_mfc.ar_flow:frozen`

```text
   -0.01 s  fault: chamber.mfc_ar:frozen
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_ar went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `tool.prepare / chamber.mfc_ar:offset_v=-0.5 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Detected, at rest at 3. `RRRRRRRRDDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar:offset_v=-0.5 @ before'`, `--sim-fault ai_mfc.ar_flow:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.mfc_ar:offset_v=-0.5
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_ar went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `tool.prepare / chamber.mfc_ar:offset_v=0.5 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Detected, at rest at 3. `RRRRRRRRDDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar:offset_v=0.5 @ before'`, `--sim-fault ai_mfc.ar_flow:offset_v=0.5`

```text
   -0.01 s  fault: chamber.mfc_ar:offset_v=0.5
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_ar went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 10 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `tool.prepare / chamber.mfc_o2[ai_mfc.ch2.error]:force=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2[ai_mfc.ch2.error]:force=1 @ before'`, `--sim-fault ai_mfc.ch2.error:force=1`

```text
   -0.01 s  fault: chamber.mfc_o2[ai_mfc.ch2.error]:force=1
   39.99 s  as with no fault up to here, 18 events
   40.24 s  chamber.mfc_o2 went to Fault
   40.25 s  chamber is unknown
   40.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
   40.26 s  tool is unknown
   40.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (io_invalid): flow 0 sccm; entering 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.prepare / chamber.mfc_o2:stuck @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Masked at 3. `RRRRRRRRMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2:stuck @ before'`, `--sim-fault ai_mfc.o2_flow:stuck`

```text
   -0.01 s  fault: chamber.mfc_o2:stuck
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_o2 went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.prepare / chamber.mfc_o2:wide_open @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2:wide_open @ before'`, `--sim-fault ai_mfc.o2_flow:wide_open`

```text
   -0.01 s  fault: chamber.mfc_o2:wide_open
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_o2 went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.argon_oxygen cannot leave mfc_o2 idle: the fault is on that part
       end  chamber.g_chamber ok: pressure 0.0758 Torr, reads 0.0758 Torr
       end  chamber.g_baratron ok: pressure 0.0758 Torr, reads 0.0758 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 50 sccm; entering 50 sccm, reads 50 sccm
       end  chamber.g_fore ok: pressure 0.27 Torr, reads 0.27 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0758 Torr, reads 75.8 mTorr
```

### `tool.prepare / chamber.mfc_o2:max_sccm=0 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2:max_sccm=0 @ before'`, `--sim-fault ai_mfc.o2_flow:max_sccm=0`

```text
   -0.01 s  fault: chamber.mfc_o2:max_sccm=0
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_o2 went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.prepare / chamber.mfc_o2:max_sccm=10 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2:max_sccm=10 @ before'`, `--sim-fault ai_mfc.o2_flow:max_sccm=10`

```text
   -0.01 s  fault: chamber.mfc_o2:max_sccm=10
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_o2 went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.prepare / chamber.mfc_o2:dead @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2:dead @ before'`, `--sim-fault ai_mfc.o2_flow:dead`

```text
   -0.01 s  fault: chamber.mfc_o2:dead
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_o2 went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.prepare / chamber.mfc_o2:frozen @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Masked at 3. `RRRRRRRRMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2:frozen @ before'`, `--sim-fault ai_mfc.o2_flow:frozen`

```text
   -0.01 s  fault: chamber.mfc_o2:frozen
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_o2 went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.prepare / chamber.mfc_o2:offset_v=-0.5 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2:offset_v=-0.5 @ before'`, `--sim-fault ai_mfc.o2_flow:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.mfc_o2:offset_v=-0.5
   40.25 s  as with no fault up to here, 20 events
   45.24 s  chamber.mfc_o2 went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.prepare / chamber.mfc_o2:offset_v=0.5 @ n3+90%`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 1; Detected, at rest at 10. `DDDDDDDDRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2:offset_v=0.5 @ n3+90%'`, `--sim-fault ai_mfc.o2_flow:offset_v=0.5`

```text
   41.87 s  fault: chamber.mfc_o2:offset_v=0.5
   45.24 s  chamber.mfc_o2 went to Fault
   45.25 s  chamber is unknown
   45.25 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
   45.26 s  tool is unknown
   45.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 2.5 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.prepare / chamber.rf[di_rf.ch3]:force=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Detected, at rest at 3. `RRRRDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.rf[di_rf.ch3]:force=1 @ before'`, `--sim-fault di_rf.ch3:force=1`

```text
   -0.01 s  fault: chamber.rf[di_rf.ch3]:force=1
    0.02 s  as with no fault up to here, 8 events
    0.04 s  chamber.rf went to Fault
    0.05 s  chamber is unknown
    0.05 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.rf
    0.06 s  tool is unknown
    0.06 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.0831 Torr, reads 0.083 Torr
       end  chamber.g_baratron ok: pressure 0.0831 Torr, reads 0.0831 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.rf fault (overtemp): forward 0 W, reads 0 W; reflected 0 W, reads 0 W; lit 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0732 Torr, reads 0.0732 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0831 Torr, reads 83.1 mTorr
```

### `tool.prepare / chamber.v_vent:leaks_by=0.03 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Detected, at rest at 7. `RRRRDDDDDDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_vent:leaks_by=0.03 @ before'`, `--sim-fault do_h2.ch2:leaks_by=0.03`

```text
   -0.01 s  fault: chamber.v_vent:leaks_by=0.03
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.g_baratron ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.134 Torr, reads 0.134 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.157 Torr, reads 157 mTorr
```

### `tool.prepare / chamber.v_vent:leaks_by=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 8; Detected, at rest at 3. `RRRRDRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_vent:leaks_by=1 @ before'`, `--sim-fault do_h2.ch2:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_vent:leaks_by=1
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.prepare failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar closed: position 0
       end  chamber.v_o2 closed: position 0
       end  chamber.g_chamber ok: pressure 4.55 Torr, reads 4.55 Torr
       end  chamber.g_baratron ok: pressure 4.55 Torr, reads 1 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 3.8 Torr, reads 3.8 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.55 Torr, reads 1000 mTorr
```

### `tool.prepare / chamber.v_fore:stuck @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Masked at 7. `RRRRMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_fore:stuck @ before'`, `--sim-fault do_h2.ch3:stuck`

```text
   -0.01 s  fault: chamber.v_fore:stuck
   39.97 s  chamber says high_vacuum, but not on the plant: v_fore open
   39.97 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   39.97 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   40.25 s  as with no fault up to here, 20 events
   41.22 s  chamber.v_gate tripped: chamber below 0.1 Torr
   41.23 s  chamber is unknown
   41.23 s  chamber.argon_oxygen failed at n0 "Sequence": tripped: chamber.v_gate: chamber below 0.1 Torr
   41.24 s  tool is unknown
   41.24 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
   51.02 s  chamber.mfc_ar tripped: chamber below 0.9 Torr
   51.02 s  chamber.mfc_o2 tripped: chamber below 0.9 Torr
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.931 Torr, reads 0.931 Torr
       end  chamber.g_baratron ok: pressure 0.931 Torr, reads 0.931 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.v_fore open: position 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.931 Torr, reads 931 mTorr
```

### `tool.prepare / chamber.g_baratron[ai_ll.ch2.error]:force=1 @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 9; Detected, at rest at 2. `RRRRRRRRRDD`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_baratron[ai_ll.ch2.error]:force=1 @ before'`, `--sim-fault ai_ll.ch2.error:force=1`

```text
   -0.01 s  fault: chamber.g_baratron[ai_ll.ch2.error]:force=1
   39.99 s  as with no fault up to here, 18 events
   40.25 s  chamber.mfc_ar mfc.set_flow 100, refused: rejected: interlocked: chamber below 0.9 Torr
   40.25 s  chamber.mfc_o2 mfc.set_flow 20, refused: rejected: interlocked: chamber below 0.9 Torr
   40.25 s  chamber is unknown
   40.25 s  chamber.argon_oxygen failed at n3 "Set flows": chamber.mfc_ar rejected: interlocked: chamber below 0.9 Torr
   40.26 s  tool is unknown
   40.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron invalid: pressure 1e-5 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.prepare / chamber.g_baratron:frozen @ before`

**Detected, not at rest**. Of its 11 points: Detected, not at rest at 4; Masked at 7. `RRRRMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_baratron:frozen @ before'`, `--sim-fault ai_ll.ch2.value:frozen`

```text
   -0.01 s  fault: chamber.g_baratron:frozen
   39.99 s  as with no fault up to here, 18 events
   40.25 s  chamber.mfc_ar mfc.set_flow 100, refused: rejected: interlocked: chamber below 0.9 Torr
   40.25 s  chamber.mfc_o2 mfc.set_flow 20, refused: rejected: interlocked: chamber below 0.9 Torr
   40.25 s  chamber is unknown
   40.25 s  chamber.argon_oxygen failed at n3 "Set flows": chamber.mfc_ar rejected: interlocked: chamber below 0.9 Torr
   40.26 s  tool is unknown
   40.26 s  tool.prepare failed at n3 "Run chamber.argon_oxygen": chamber's behavior failed or was stopped
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 1 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.shut_down / chamber.g_chamber[ai.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 1; Silent at 2; Detected, at rest at 5. `RDDDDDSS`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.g_chamber[ai.ch1.error]:force=1 @ before'`, `--sim-fault ai.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.g_chamber[ai.ch1.error]:force=1
    0.00 s  chamber.v_gate tripped: chamber below 0.1 Torr
    0.00 s  tool.shut_down starts
    0.00 s  tool is shutting_down
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is gas_stopping
    0.01 s  chamber is unknown
    0.01 s  chamber.gas_off failed at n0 "Sequence": tripped: chamber.v_gate: chamber below 0.1 Torr
    0.02 s  tool is unknown
    0.02 s  tool.shut_down failed at n2 "Run chamber.gas_off": chamber's behavior failed or was stopped
       end  chamber.gas_off does not leave v_ar closed
       end  chamber.gas_off does not leave v_o2 closed
       end  chamber.v_ar open: position 1
       end  chamber.v_o2 open: position 1
       end  chamber.g_chamber invalid: pressure 0.0075 Torr
       end  chamber.g_baratron ok: pressure 0.0075 Torr, reads 0.00751 Torr
       end  chamber.tmp at_speed: speed 1
       end  chamber.v_vent closed: position 0
       end  chamber.v_fore open: position 1
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0075 Torr, reads 7.51 mTorr
```

### `tool.shut_down / chamber.mfc_ar[ai_mfc.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 1; Masked at 7. `RMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.mfc_ar[ai_mfc.ch1.error]:force=1 @ before'`, `--sim-fault ai_mfc.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.mfc_ar[ai_mfc.ch1.error]:force=1
   -0.01 s  chamber.mfc_ar went to Fault
    0.00 s  tool.shut_down starts
    0.00 s  tool is shutting_down
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is unknown
    0.00 s  chamber.gas_off failed at n0 "Sequence": device fault: chamber.mfc_ar
    0.01 s  tool is unknown
    0.01 s  tool.shut_down failed at n2 "Run chamber.gas_off": chamber's behavior failed or was stopped
       end  chamber.gas_off does not leave mfc_o2 idle
       end  chamber.gas_off does not leave v_ar closed
       end  chamber.gas_off does not leave v_o2 closed
       end  chamber.v_gate open: position 1
       end  chamber.v_ar open: position 1
       end  chamber.v_o2 open: position 1
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (io_invalid): flow 0 sccm; entering 0 sccm
       end  chamber.mfc_o2 controlling: flow 20 sccm; entering 20 sccm, reads 20 sccm
       end  chamber.tmp at_speed: speed 1
       end  chamber.v_vent closed: position 0
       end  chamber.v_fore open: position 1
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `tool.shut_down / chamber.mfc_o2[ai_mfc.ch2.error]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 1; Masked at 7. `RMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.mfc_o2[ai_mfc.ch2.error]:force=1 @ before'`, `--sim-fault ai_mfc.ch2.error:force=1`

```text
   -0.01 s  fault: chamber.mfc_o2[ai_mfc.ch2.error]:force=1
   -0.01 s  chamber.mfc_o2 went to Fault
    0.00 s  tool.shut_down starts
    0.00 s  tool is shutting_down
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is unknown
    0.00 s  chamber.gas_off failed at n0 "Sequence": device fault: chamber.mfc_o2
    0.01 s  tool is unknown
    0.01 s  tool.shut_down failed at n2 "Run chamber.gas_off": chamber's behavior failed or was stopped
       end  chamber.gas_off does not leave mfc_ar idle
       end  chamber.gas_off does not leave v_ar closed
       end  chamber.gas_off does not leave v_o2 closed
       end  chamber.v_gate open: position 1
       end  chamber.v_ar open: position 1
       end  chamber.v_o2 open: position 1
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_ar controlling: flow 100 sccm; entering 100 sccm, reads 100 sccm
       end  chamber.mfc_o2 fault (io_invalid): flow 0 sccm; entering 0 sccm
       end  chamber.tmp at_speed: speed 1
       end  chamber.v_vent closed: position 0
       end  chamber.v_fore open: position 1
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.shut_down / di_rf.arm_home:force=0 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 3; Masked at 5. `RRRMMMMM`

`cargo xtask trials --tool rie --cell 'tool.shut_down / di_rf.arm_home:force=0 @ before'`, `--sim-fault di_rf.arm_home:force=0`

```text
   -0.01 s  fault: di_rf.arm_home:force=0
    0.29 s  as with no fault up to here, 13 events
    0.29 s  chamber.v_gate valve.close, refused: rejected: interlocked: robot arm must be home
    0.29 s  chamber is unknown
    0.29 s  chamber.vent aborts, failure at n2 "RF off and close gate valve": chamber.v_gate rejected: interlocked: robot arm must be home
    0.31 s  chamber.v_vent valve.close
    0.31 s  chamber.vent failed at n2 "RF off and close gate valve": chamber.v_gate rejected: interlocked: robot arm must be home
    0.32 s  tool is unknown
    0.32 s  tool.shut_down failed at n3 "Run chamber.vent": chamber's behavior failed or was stopped
       end  chamber.vent does not leave v_gate closed
       end  chamber.v_gate open: position 1
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.tmp at_speed: speed 1
       end  chamber.v_vent closed: position 0
       end  chamber.v_fore open: position 1
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.shut_down / chamber.g_baratron[ai_ll.ch2.error]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 1; Masked at 7. `RMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.g_baratron[ai_ll.ch2.error]:force=1 @ before'`, `--sim-fault ai_ll.ch2.error:force=1`

```text
   -0.01 s  fault: chamber.g_baratron[ai_ll.ch2.error]:force=1
   -0.01 s  chamber.mfc_ar tripped: chamber below 0.9 Torr
   -0.01 s  chamber.mfc_o2 tripped: chamber below 0.9 Torr
    0.00 s  tool.shut_down starts
    0.00 s  tool is shutting_down
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is unknown
    0.00 s  chamber.gas_off failed at n0 "Sequence": tripped: chamber.mfc_ar: chamber below 0.9 Torr
    0.01 s  tool is unknown
    0.01 s  tool.shut_down failed at n2 "Run chamber.gas_off": chamber's behavior failed or was stopped
       end  chamber.gas_off does not leave v_ar closed
       end  chamber.gas_off does not leave v_o2 closed
       end  chamber.v_gate open: position 1
       end  chamber.v_ar open: position 1
       end  chamber.v_o2 open: position 1
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron invalid: pressure 1e-5 Torr
       end  chamber.tmp at_speed: speed 1
       end  chamber.v_vent closed: position 0
       end  chamber.v_fore open: position 1
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `tool.run_recipe[descum] / chamber.v_gate[di.ch3]:force=1 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 7. `RRRRDMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.v_gate[di.ch3]:force=1 @ before'`, `--sim-fault di.ch3:force=1`

```text
   -0.01 s  fault: chamber.v_gate[di.ch3]:force=1
    0.02 s  as with no fault up to here, 8 events
    0.05 s  chamber.v_gate went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_gate
    0.07 s  tool is unknown
    0.07 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.g_baratron ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0731 Torr, reads 0.0731 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0829 Torr, reads 82.9 mTorr
```

### `tool.run_recipe[descum] / chamber.v_gate[di.ch4]:force=0 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 7. `RRRRDMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.v_gate[di.ch4]:force=0 @ before'`, `--sim-fault di.ch4:force=0`

```text
   -0.01 s  fault: chamber.v_gate[di.ch4]:force=0
    0.02 s  as with no fault up to here, 8 events
    0.05 s  chamber.v_gate went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_gate
    0.07 s  tool is unknown
    0.07 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.g_baratron ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0731 Torr, reads 0.0731 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0829 Torr, reads 82.9 mTorr
```

### `tool.run_recipe[descum] / chamber.v_ar[di.ch5]:force=1 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 8. `RRRRDDDDDDDD`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.v_ar[di.ch5]:force=1 @ before'`, `--sim-fault di.ch5:force=1`

```text
   -0.01 s  fault: chamber.v_ar[di.ch5]:force=1
    0.02 s  as with no fault up to here, 8 events
    0.05 s  chamber.v_ar went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_ar
    0.07 s  tool is unknown
    0.07 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.g_baratron ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0731 Torr, reads 0.0731 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0829 Torr, reads 82.9 mTorr
```

### `tool.run_recipe[descum] / chamber.v_ar[di.ch6]:force=0 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 8. `RRRRDDDDDDDD`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.v_ar[di.ch6]:force=0 @ before'`, `--sim-fault di.ch6:force=0`

```text
   -0.01 s  fault: chamber.v_ar[di.ch6]:force=0
    0.02 s  as with no fault up to here, 8 events
    0.05 s  chamber.v_ar went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_ar
    0.07 s  tool is unknown
    0.07 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.g_baratron ok: pressure 0.0829 Torr, reads 0.0829 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0731 Torr, reads 0.0731 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0829 Torr, reads 82.9 mTorr
```

### `tool.run_recipe[descum] / chamber.tmp[di.ch7]:force=1 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 7. `RRRRDMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.tmp[di.ch7]:force=1 @ before'`, `--sim-fault di.ch7:force=1`

```text
   -0.01 s  fault: chamber.tmp[di.ch7]:force=1
   33.16 s  as with no fault up to here, 11 events
   33.17 s  chamber.v_gate valve.open
   33.21 s  chamber.tmp went to Fault
   33.22 s  chamber is unknown
   33.22 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.tmp
   33.23 s  tool is unknown
   33.23 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_gate closed
       end  chamber.g_chamber ok: pressure 0.0501 Torr, reads 0.0501 Torr
       end  chamber.g_baratron ok: pressure 0.0501 Torr, reads 0.0501 Torr
       end  chamber.tmp fault (input_conflict): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0501 Torr, reads 50.1 mTorr
```

### `tool.run_recipe[descum] / chamber.g_chamber[ai.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 8. `RRRRDDDDDDDD`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.g_chamber[ai.ch1.error]:force=1 @ before'`, `--sim-fault ai.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.g_chamber[ai.ch1.error]:force=1
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber invalid: pressure 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `tool.run_recipe[descum] / chamber.g_chamber:leak=1 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Silent at 6; Detected, at rest at 2. `RRRRDDSSSSSS`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.g_chamber:leak=1 @ before'`, `--sim-fault ai.ch1.value:leak=1`

```text
   -0.01 s  fault: chamber.g_chamber:leak=1
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.g_baratron ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.145 Torr, reads 0.145 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.17 Torr, reads 170 mTorr
```

### `tool.run_recipe[descum] / chamber.g_chamber:leak=5 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 8. `RRRRDDDDDDDD`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.g_chamber:leak=5 @ before'`, `--sim-fault ai.ch1.value:leak=5`

```text
   -0.01 s  fault: chamber.g_chamber:leak=5
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.g_baratron ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.645 Torr, reads 0.645 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.77 Torr, reads 770 mTorr
```

### `tool.run_recipe[descum] / chamber.g_chamber:frozen @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Silent at 3; Detected, at rest at 2; Masked at 3. `RRRRDDSSSMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.g_chamber:frozen @ before'`, `--sim-fault ai.ch1.value:frozen`

```text
   -0.01 s  fault: chamber.g_chamber:frozen
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 760 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `tool.run_recipe[descum] / chamber.g_chamber:offset_v=0.5 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 1; Masked at 7. `RRRRDMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.g_chamber:offset_v=0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=0.5
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0644 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `tool.run_recipe[descum] / chamber.rf[di_rf.ch3]:force=1 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 8. `RRRRDDDDDDDD`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.rf[di_rf.ch3]:force=1 @ before'`, `--sim-fault di_rf.ch3:force=1`

```text
   -0.01 s  fault: chamber.rf[di_rf.ch3]:force=1
    0.02 s  as with no fault up to here, 8 events
    0.04 s  chamber.rf went to Fault
    0.05 s  chamber is unknown
    0.05 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.rf
    0.06 s  tool is unknown
    0.06 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0831 Torr, reads 0.083 Torr
       end  chamber.g_baratron ok: pressure 0.0831 Torr, reads 0.0831 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.rf fault (overtemp): forward 0 W, reads 0 W; reflected 0 W, reads 0 W; lit 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0732 Torr, reads 0.0732 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0831 Torr, reads 83.1 mTorr
```

### `tool.run_recipe[descum] / chamber.v_vent:leaks_by=0.03 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Silent at 6; Detected, at rest at 2. `RRRRDDSSSSSS`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.v_vent:leaks_by=0.03 @ before'`, `--sim-fault do_h2.ch2:leaks_by=0.03`

```text
   -0.01 s  fault: chamber.v_vent:leaks_by=0.03
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.g_baratron ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.134 Torr, reads 0.134 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.157 Torr, reads 157 mTorr
```

### `tool.run_recipe[descum] / chamber.v_vent:leaks_by=1 @ before`

**Detected, not at rest**. Of its 12 points: Detected, not at rest at 4; Detected, at rest at 8. `RRRRDDDDDDDD`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.v_vent:leaks_by=1 @ before'`, `--sim-fault do_h2.ch2:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_vent:leaks_by=1
    0.02 s  as with no fault up to here, 8 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
   60.43 s  tool is unknown
   60.43 s  tool.run_recipe failed at n2 "Run chamber.pump_down": chamber's behavior failed or was stopped
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 4.55 Torr, reads 4.55 Torr
       end  chamber.g_baratron ok: pressure 4.55 Torr, reads 1 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 3.8 Torr, reads 3.8 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.55 Torr, reads 1000 mTorr
```

### `chamber.pump_down / chamber.tmp:stalled @ n8`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 1; Detected, at rest at 15. `DDDDDDDDDDDDDRDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.tmp:stalled @ n8'`, `--sim-fault do.ch5:stalled`

```text
   39.16 s  fault: chamber.tmp:stalled
   39.17 s  chamber.v_gate valve.open
   39.21 s  chamber.tmp went to Fault
   39.22 s  chamber is unknown
   39.22 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.pump_down does not leave v_gate closed
       end  chamber.g_chamber ok: pressure 0.00335 Torr, reads 0.00335 Torr
       end  chamber.g_baratron ok: pressure 0.00335 Torr, reads 0.00336 Torr
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00335 Torr, reads 3.36 mTorr
```

### `chamber.pump_down / chamber.v_rough[di.ch1]:force=1 @ n8`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 1; Detected, at rest at 15. `DDDDDDDDDDDDDRDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_rough[di.ch1]:force=1 @ n8'`, `--sim-fault di.ch1:force=1`

```text
   39.16 s  fault: chamber.v_rough[di.ch1]:force=1
   39.17 s  chamber.v_gate valve.open
   39.22 s  chamber.v_rough went to Fault
   39.23 s  chamber is unknown
   39.23 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_rough
       end  chamber.pump_down does not leave v_gate closed
       end  chamber.v_rough fault (both_inputs): position 0
```

### `chamber.pump_down / chamber.v_rough[di.ch2]:force=0 @ n8`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 1; Detected, at rest at 15. `DDDDDDDDDDDDDRDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_rough[di.ch2]:force=0 @ n8'`, `--sim-fault di.ch2:force=0`

```text
   39.16 s  fault: chamber.v_rough[di.ch2]:force=0
   39.17 s  chamber.v_gate valve.open
   39.22 s  chamber.v_rough went to Fault
   39.23 s  chamber is unknown
   39.23 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_rough
       end  chamber.pump_down does not leave v_gate closed
       end  chamber.v_rough fault (position_lost): position 0
```

### `chamber.pump_down / chamber.v_gate[di.ch3]:force=1 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Silent at 1; Detected, at rest at 6; Masked at 2. `RRRRRRRDDDDDDSMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_gate[di.ch3]:force=1 @ before'`, `--sim-fault di.ch3:force=1`

```text
   -0.01 s  fault: chamber.v_gate[di.ch3]:force=1
    0.02 s  as with no fault up to here, 6 events
    0.05 s  chamber.v_gate went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_gate
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.0831 Torr, reads 0.083 Torr
       end  chamber.g_baratron ok: pressure 0.0831 Torr, reads 0.0831 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0732 Torr, reads 0.0732 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0831 Torr, reads 83.1 mTorr
```

### `chamber.pump_down / chamber.v_gate[di.ch4]:force=0 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Detected, at rest at 6; Masked at 3. `RRRRRRRDDDDDDMMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_gate[di.ch4]:force=0 @ before'`, `--sim-fault di.ch4:force=0`

```text
   -0.01 s  fault: chamber.v_gate[di.ch4]:force=0
    0.02 s  as with no fault up to here, 6 events
    0.05 s  chamber.v_gate went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_gate
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.0831 Torr, reads 0.083 Torr
       end  chamber.g_baratron ok: pressure 0.0831 Torr, reads 0.0831 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0732 Torr, reads 0.0732 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0831 Torr, reads 83.1 mTorr
```

### `chamber.pump_down / chamber.v_ar[di.ch5]:force=1 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 8; Detected, at rest at 8. `RRRRRRRDDDDDDRDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_ar[di.ch5]:force=1 @ before'`, `--sim-fault di.ch5:force=1`

```text
   -0.01 s  fault: chamber.v_ar[di.ch5]:force=1
    0.02 s  as with no fault up to here, 6 events
    0.05 s  chamber.v_ar went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.0831 Torr, reads 0.083 Torr
       end  chamber.g_baratron ok: pressure 0.0831 Torr, reads 0.0831 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0732 Torr, reads 0.0732 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0831 Torr, reads 83.1 mTorr
```

### `chamber.pump_down / chamber.v_ar[di.ch6]:force=0 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 8; Detected, at rest at 8. `RRRRRRRDDDDDDRDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_ar[di.ch6]:force=0 @ before'`, `--sim-fault di.ch6:force=0`

```text
   -0.01 s  fault: chamber.v_ar[di.ch6]:force=0
    0.02 s  as with no fault up to here, 6 events
    0.05 s  chamber.v_ar went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.0831 Torr, reads 0.083 Torr
       end  chamber.g_baratron ok: pressure 0.0831 Torr, reads 0.0831 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0732 Torr, reads 0.0732 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0831 Torr, reads 83.1 mTorr
```

### `chamber.pump_down / chamber.tmp[di.ch7]:force=0 @ n8`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 1; Detected, at rest at 15. `DDDDDDDDDDDDDRDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.tmp[di.ch7]:force=0 @ n8'`, `--sim-fault di.ch7:force=0`

```text
   39.16 s  fault: chamber.tmp[di.ch7]:force=0
   39.17 s  chamber.v_gate valve.open
   39.21 s  chamber.tmp went to Fault
   39.22 s  chamber is unknown
   39.22 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.pump_down does not leave v_gate closed
       end  chamber.g_chamber ok: pressure 0.00334 Torr, reads 0.00334 Torr
       end  chamber.g_baratron ok: pressure 0.00334 Torr, reads 0.00333 Torr
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00334 Torr, reads 3.33 mTorr
```

### `chamber.pump_down / chamber.tmp[di.ch7]:force=1 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 10; Detected, at rest at 3; Masked at 3. `RRRRRRRRRRDDDMMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.tmp[di.ch7]:force=1 @ before'`, `--sim-fault di.ch7:force=1`

```text
   -0.01 s  fault: chamber.tmp[di.ch7]:force=1
   33.16 s  as with no fault up to here, 9 events
   33.17 s  chamber.v_gate valve.open
   33.21 s  chamber.tmp went to Fault
   33.22 s  chamber is unknown
   33.22 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.pump_down does not leave v_gate closed
       end  chamber.g_chamber ok: pressure 0.0501 Torr, reads 0.0501 Torr
       end  chamber.g_baratron ok: pressure 0.0501 Torr, reads 0.0501 Torr
       end  chamber.tmp fault (input_conflict): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0501 Torr, reads 50.1 mTorr
```

### `chamber.pump_down / chamber.tmp[di.ch8]:force=1 @ n8`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 1; Detected, at rest at 15. `DDDDDDDDDDDDDRDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.tmp[di.ch8]:force=1 @ n8'`, `--sim-fault di.ch8:force=1`

```text
   39.16 s  fault: chamber.tmp[di.ch8]:force=1
   39.17 s  chamber.v_gate valve.open
   39.21 s  chamber.tmp went to Fault
   39.22 s  chamber is unknown
   39.22 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.pump_down does not leave v_gate closed
       end  chamber.g_chamber ok: pressure 0.00334 Torr, reads 0.00334 Torr
       end  chamber.g_baratron ok: pressure 0.00334 Torr, reads 0.00333 Torr
       end  chamber.tmp fault (input_conflict): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00334 Torr, reads 3.33 mTorr
```

### `chamber.pump_down / chamber.g_chamber[ai.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Detected, at rest at 9. `RRRRRRRDDDDDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.g_chamber[ai.ch1.error]:force=1 @ before'`, `--sim-fault ai.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.g_chamber[ai.ch1.error]:force=1
    0.02 s  as with no fault up to here, 6 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber invalid: pressure 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.pump_down / chamber.g_chamber:leak=1 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Silent at 4; Detected, at rest at 5. `RRRRRRRDDDDDSSSS`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.g_chamber:leak=1 @ before'`, `--sim-fault ai.ch1.value:leak=1`

```text
   -0.01 s  fault: chamber.g_chamber:leak=1
    0.02 s  as with no fault up to here, 6 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.g_baratron ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.145 Torr, reads 0.145 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.17 Torr, reads 170 mTorr
```

### `chamber.pump_down / chamber.g_chamber:leak=5 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Detected, at rest at 9. `RRRRRRRDDDDDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.g_chamber:leak=5 @ before'`, `--sim-fault ai.ch1.value:leak=5`

```text
   -0.01 s  fault: chamber.g_chamber:leak=5
    0.02 s  as with no fault up to here, 6 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.g_baratron ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.645 Torr, reads 0.645 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.77 Torr, reads 770 mTorr
```

### `chamber.pump_down / chamber.g_chamber:pump_off @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Silent at 1; Masked at 8. `RRRRRRRSMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.g_chamber:pump_off @ before'`, `--sim-fault ai.ch1.value:pump_off`

```text
   -0.01 s  fault: chamber.g_chamber:pump_off
    0.02 s  as with no fault up to here, 6 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 700 Torr, reads 700 Torr
       end  chamber.g_baratron ok: pressure 700 Torr, reads 1 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 700 Torr, reads 700 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 700 Torr, reads 1000 mTorr
```

### `chamber.pump_down / chamber.g_chamber:frozen @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Silent at 7; Masked at 2. `RRRRRRRSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.g_chamber:frozen @ before'`, `--sim-fault ai.ch1.value:frozen`

```text
   -0.01 s  fault: chamber.g_chamber:frozen
    0.02 s  as with no fault up to here, 6 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 760 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.pump_down / chamber.g_chamber:offset_v=0.5 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Silent at 1; Detected, at rest at 7; Masked at 1. `RRRRRRRDDDDDDDSM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.g_chamber:offset_v=0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=0.5
    0.02 s  as with no fault up to here, 6 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0644 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.pump_down / chamber.rf[di_rf.ch3]:force=1 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 8; Detected, at rest at 8. `RRRRRRRDDDDDDRDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.rf[di_rf.ch3]:force=1 @ before'`, `--sim-fault di_rf.ch3:force=1`

```text
   -0.01 s  fault: chamber.rf[di_rf.ch3]:force=1
    0.02 s  as with no fault up to here, 6 events
    0.04 s  chamber.rf went to Fault
    0.05 s  chamber is unknown
    0.05 s  chamber.pump_down failed at n0 "Sequence": device fault: chamber.rf
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0833 Torr, reads 0.0833 Torr
       end  chamber.g_baratron ok: pressure 0.0833 Torr, reads 0.0833 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.rf fault (overtemp): forward 0 W, reads 0 W; reflected 0 W, reads 0 W; lit 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0734 Torr, reads 0.0734 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0833 Torr, reads 83.3 mTorr
```

### `chamber.pump_down / chamber.v_vent:leaks_by=0.03 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Silent at 4; Detected, at rest at 5. `RRRRRRRDDDDDSSSS`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_vent:leaks_by=0.03 @ before'`, `--sim-fault do_h2.ch2:leaks_by=0.03`

```text
   -0.01 s  fault: chamber.v_vent:leaks_by=0.03
    0.02 s  as with no fault up to here, 6 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.g_baratron ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.134 Torr, reads 0.134 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.157 Torr, reads 157 mTorr
```

### `chamber.pump_down / chamber.v_vent:leaks_by=1 @ before`

**Detected, not at rest**. Of its 16 points: Detected, not at rest at 7; Detected, at rest at 9. `RRRRRRRDDDDDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_vent:leaks_by=1 @ before'`, `--sim-fault do_h2.ch2:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_vent:leaks_by=1
    0.02 s  as with no fault up to here, 6 events
   60.42 s  chamber is unknown
   60.42 s  chamber.pump_down failed at n4 "Wait for the crossover pressure": timed out
       end  chamber.pump_down does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 4.55 Torr, reads 4.55 Torr
       end  chamber.g_baratron ok: pressure 4.55 Torr, reads 1 Torr
       end  chamber.tmp stopped: speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 3.8 Torr, reads 3.8 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.55 Torr, reads 1000 mTorr
```

### `chamber.vent / di_rf.arm_home:force=0 @ before`

**Detected, not at rest**. Of its 14 points: Detected, not at rest at 2; Masked at 12. `RRMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.vent / di_rf.arm_home:force=0 @ before'`, `--sim-fault di_rf.arm_home:force=0`

```text
   -0.01 s  fault: di_rf.arm_home:force=0
    0.00 s  chamber.vent starts
    0.00 s  chamber is venting
    0.01 s  chamber.rf rf.off
    0.01 s  chamber.v_gate valve.close, refused: rejected: interlocked: robot arm must be home
    0.01 s  chamber is unknown
    0.01 s  chamber.vent aborts, failure at n2 "RF off and close gate valve": chamber.v_gate rejected: interlocked: robot arm must be home
    0.03 s  chamber.v_vent valve.close
    0.03 s  chamber.vent failed at n2 "RF off and close gate valve": chamber.v_gate rejected: interlocked: robot arm must be home
       end  chamber.vent does not leave v_gate closed
       end  chamber.v_gate open: position 1
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.tmp at_speed: speed 1
       end  chamber.v_vent closed: position 0
       end  chamber.v_fore open: position 1
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `chamber.argon_oxygen / chamber.v_ar:stuck @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 2; Masked at 6. `RRMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_ar:stuck @ before'`, `--sim-fault do.ch3:stuck`

```text
   -0.01 s  fault: chamber.v_ar:stuck
    0.01 s  as with no fault up to here, 4 events
    1.00 s  chamber.v_ar went to Fault
    1.01 s  chamber is unknown
    1.01 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_ar fault (open_timeout): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `chamber.argon_oxygen / chamber.v_ar:slow=10 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 2; Masked at 6. `RRMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_ar:slow=10 @ before'`, `--sim-fault do.ch3:slow=10`

```text
   -0.01 s  fault: chamber.v_ar:slow=10
    0.01 s  as with no fault up to here, 4 events
    1.00 s  chamber.v_ar went to Fault
    1.01 s  chamber is unknown
    1.01 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_ar fault (open_timeout): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `chamber.argon_oxygen / chamber.tmp:stalled @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.tmp:stalled @ before'`, `--sim-fault do.ch5:stalled`

```text
   -0.01 s  fault: chamber.tmp:stalled
    0.01 s  as with no fault up to here, 4 events
    0.04 s  chamber.tmp went to Fault
    0.05 s  chamber is unknown
    0.05 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00335 Torr, reads 0.00335 Torr
       end  chamber.g_baratron ok: pressure 0.00335 Torr, reads 0.00336 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00335 Torr, reads 3.36 mTorr
```

### `chamber.argon_oxygen / chamber.v_rough[di.ch1]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_rough[di.ch1]:force=1 @ before'`, `--sim-fault di.ch1:force=1`

```text
   -0.01 s  fault: chamber.v_rough[di.ch1]:force=1
    0.01 s  as with no fault up to here, 4 events
    0.05 s  chamber.v_rough went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_rough
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_rough fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `chamber.argon_oxygen / chamber.v_rough[di.ch2]:force=0 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_rough[di.ch2]:force=0 @ before'`, `--sim-fault di.ch2:force=0`

```text
   -0.01 s  fault: chamber.v_rough[di.ch2]:force=0
    0.01 s  as with no fault up to here, 4 events
    0.05 s  chamber.v_rough went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_rough
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_rough fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `chamber.argon_oxygen / chamber.v_gate[di.ch3]:force=0 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_gate[di.ch3]:force=0 @ before'`, `--sim-fault di.ch3:force=0`

```text
   -0.01 s  fault: chamber.v_gate[di.ch3]:force=0
    0.01 s  as with no fault up to here, 4 events
    0.05 s  chamber.v_gate went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_gate
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_gate fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_baratron ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00366 Torr, reads 3.66 mTorr
```

### `chamber.argon_oxygen / chamber.v_gate[di.ch4]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_gate[di.ch4]:force=1 @ before'`, `--sim-fault di.ch4:force=1`

```text
   -0.01 s  fault: chamber.v_gate[di.ch4]:force=1
    0.01 s  as with no fault up to here, 4 events
    0.05 s  chamber.v_gate went to Fault
    0.06 s  chamber is unknown
    0.06 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_gate
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_gate fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_baratron ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00366 Torr, reads 3.66 mTorr
```

### `chamber.argon_oxygen / chamber.v_ar[di.ch5]:force=0 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_ar[di.ch5]:force=0 @ before'`, `--sim-fault di.ch5:force=0`

```text
   -0.01 s  fault: chamber.v_ar[di.ch5]:force=0
    0.01 s  as with no fault up to here, 4 events
    1.00 s  chamber.v_ar went to Fault
    1.01 s  chamber is unknown
    1.01 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_ar fault (open_timeout): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `chamber.argon_oxygen / chamber.v_ar[di.ch6]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_ar[di.ch6]:force=1 @ before'`, `--sim-fault di.ch6:force=1`

```text
   -0.01 s  fault: chamber.v_ar[di.ch6]:force=1
    0.01 s  as with no fault up to here, 4 events
    0.26 s  chamber.v_ar went to Fault
    0.27 s  chamber is unknown
    0.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_ar fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `chamber.argon_oxygen / chamber.tmp[di.ch7]:force=0 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.tmp[di.ch7]:force=0 @ before'`, `--sim-fault di.ch7:force=0`

```text
   -0.01 s  fault: chamber.tmp[di.ch7]:force=0
    0.01 s  as with no fault up to here, 4 events
    0.04 s  chamber.tmp went to Fault
    0.05 s  chamber is unknown
    0.05 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00334 Torr, reads 0.00334 Torr
       end  chamber.g_baratron ok: pressure 0.00334 Torr, reads 0.00333 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00334 Torr, reads 3.33 mTorr
```

### `chamber.argon_oxygen / chamber.tmp[di.ch8]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.tmp[di.ch8]:force=1 @ before'`, `--sim-fault di.ch8:force=1`

```text
   -0.01 s  fault: chamber.tmp[di.ch8]:force=1
    0.01 s  as with no fault up to here, 4 events
    0.04 s  chamber.tmp went to Fault
    0.05 s  chamber is unknown
    0.05 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00334 Torr, reads 0.00334 Torr
       end  chamber.g_baratron ok: pressure 0.00334 Torr, reads 0.00333 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.tmp fault (input_conflict): speed 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00334 Torr, reads 3.33 mTorr
```

### `chamber.argon_oxygen / chamber.g_chamber[ai.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.g_chamber[ai.ch1.error]:force=1 @ before'`, `--sim-fault ai.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.g_chamber[ai.ch1.error]:force=1
    0.00 s  chamber.v_gate tripped: chamber below 0.1 Torr
    0.00 s  chamber.argon_oxygen starts
    0.00 s  chamber is gas_starting
    0.01 s  chamber is unknown
    0.01 s  chamber.argon_oxygen failed at n0 "Sequence": tripped: chamber.v_gate: chamber below 0.1 Torr
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber invalid: pressure 0.00366 Torr
       end  chamber.g_baratron ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00366 Torr, reads 3.66 mTorr
```

### `chamber.argon_oxygen / chamber.g_chamber:leak=5 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Detected, at rest at 3. `RRRRRDDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.g_chamber:leak=5 @ before'`, `--sim-fault ai.ch1.value:leak=5`

```text
   -0.01 s  fault: chamber.g_chamber:leak=5
    0.27 s  as with no fault up to here, 6 events
    0.60 s  chamber.v_gate tripped: chamber below 0.1 Torr
    0.61 s  chamber is unknown
    0.61 s  chamber.argon_oxygen failed at n0 "Sequence": tripped: chamber.v_gate: chamber below 0.1 Torr
    3.28 s  chamber.mfc_ar tripped: chamber below 0.9 Torr
    3.28 s  chamber.mfc_o2 tripped: chamber below 0.9 Torr
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 7.76 Torr, reads 7.76 Torr
       end  chamber.g_baratron ok: pressure 7.76 Torr, reads 1 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 7.76 Torr, reads 1000 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_ar[ai_mfc.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_ar[ai_mfc.ch1.error]:force=1 @ before'`, `--sim-fault ai_mfc.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.mfc_ar[ai_mfc.ch1.error]:force=1
    0.01 s  as with no fault up to here, 4 events
    0.26 s  chamber.mfc_ar went to Fault
    0.27 s  chamber is unknown
    0.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (io_invalid): flow 0 sccm; entering 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_ar:stuck @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Masked at 3. `RRRRRMMM`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_ar:stuck @ before'`, `--sim-fault ai_mfc.ar_flow:stuck`

```text
   -0.01 s  fault: chamber.mfc_ar:stuck
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_ar went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_ar:max_sccm=0 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Detected, at rest at 3. `RRRRRDDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_ar:max_sccm=0 @ before'`, `--sim-fault ai_mfc.ar_flow:max_sccm=0`

```text
   -0.01 s  fault: chamber.mfc_ar:max_sccm=0
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_ar went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_ar:max_sccm=10 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Detected, at rest at 3. `RRRRRDDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_ar:max_sccm=10 @ before'`, `--sim-fault ai_mfc.ar_flow:max_sccm=10`

```text
   -0.01 s  fault: chamber.mfc_ar:max_sccm=10
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_ar went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_ar:dead @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Detected, at rest at 3. `RRRRRDDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_ar:dead @ before'`, `--sim-fault ai_mfc.ar_flow:dead`

```text
   -0.01 s  fault: chamber.mfc_ar:dead
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_ar went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_ar:frozen @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Masked at 3. `RRRRRMMM`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_ar:frozen @ before'`, `--sim-fault ai_mfc.ar_flow:frozen`

```text
   -0.01 s  fault: chamber.mfc_ar:frozen
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_ar went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_ar:offset_v=-0.5 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Detected, at rest at 3. `RRRRRDDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_ar:offset_v=-0.5 @ before'`, `--sim-fault ai_mfc.ar_flow:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.mfc_ar:offset_v=-0.5
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_ar went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_ar:offset_v=0.5 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Detected, at rest at 3. `RRRRRDDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_ar:offset_v=0.5 @ before'`, `--sim-fault ai_mfc.ar_flow:offset_v=0.5`

```text
   -0.01 s  fault: chamber.mfc_ar:offset_v=0.5
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_ar went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_ar
       end  chamber.argon_oxygen does not leave mfc_o2 idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 10 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_o2[ai_mfc.ch2.error]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_o2[ai_mfc.ch2.error]:force=1 @ before'`, `--sim-fault ai_mfc.ch2.error:force=1`

```text
   -0.01 s  fault: chamber.mfc_o2[ai_mfc.ch2.error]:force=1
    0.01 s  as with no fault up to here, 4 events
    0.26 s  chamber.mfc_o2 went to Fault
    0.27 s  chamber is unknown
    0.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (io_invalid): flow 0 sccm; entering 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_o2:stuck @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Masked at 3. `RRRRRMMM`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_o2:stuck @ before'`, `--sim-fault ai_mfc.o2_flow:stuck`

```text
   -0.01 s  fault: chamber.mfc_o2:stuck
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_o2 went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_o2:wide_open @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_o2:wide_open @ before'`, `--sim-fault ai_mfc.o2_flow:wide_open`

```text
   -0.01 s  fault: chamber.mfc_o2:wide_open
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_o2 went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.argon_oxygen cannot leave mfc_o2 idle: the fault is on that part
       end  chamber.g_chamber ok: pressure 0.0749 Torr, reads 0.0749 Torr
       end  chamber.g_baratron ok: pressure 0.0749 Torr, reads 0.0749 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 50 sccm; entering 50 sccm, reads 50 sccm
       end  chamber.g_fore ok: pressure 0.27 Torr, reads 0.27 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0749 Torr, reads 74.9 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_o2:max_sccm=0 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_o2:max_sccm=0 @ before'`, `--sim-fault ai_mfc.o2_flow:max_sccm=0`

```text
   -0.01 s  fault: chamber.mfc_o2:max_sccm=0
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_o2 went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_o2:max_sccm=10 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_o2:max_sccm=10 @ before'`, `--sim-fault ai_mfc.o2_flow:max_sccm=10`

```text
   -0.01 s  fault: chamber.mfc_o2:max_sccm=10
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_o2 went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_o2:dead @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_o2:dead @ before'`, `--sim-fault ai_mfc.o2_flow:dead`

```text
   -0.01 s  fault: chamber.mfc_o2:dead
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_o2 went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_o2:frozen @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 5; Masked at 3. `RRRRRMMM`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_o2:frozen @ before'`, `--sim-fault ai_mfc.o2_flow:frozen`

```text
   -0.01 s  fault: chamber.mfc_o2:frozen
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_o2 went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_o2:offset_v=-0.5 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_o2:offset_v=-0.5 @ before'`, `--sim-fault ai_mfc.o2_flow:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.mfc_o2:offset_v=-0.5
    0.27 s  as with no fault up to here, 6 events
    5.26 s  chamber.mfc_o2 went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.argon_oxygen / chamber.mfc_o2:offset_v=0.5 @ n3+90%`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 1; Detected, at rest at 7. `DDDDDRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.mfc_o2:offset_v=0.5 @ n3+90%'`, `--sim-fault ai_mfc.o2_flow:offset_v=0.5`

```text
    1.90 s  fault: chamber.mfc_o2:offset_v=0.5
    5.26 s  chamber.mfc_o2 went to Fault
    5.27 s  chamber is unknown
    5.27 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.argon_oxygen does not leave mfc_ar idle
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 fault (settle_timeout): flow 0 sccm; entering 0 sccm, reads 2.5 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.argon_oxygen / chamber.rf[di_rf.ch3]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.rf[di_rf.ch3]:force=1 @ before'`, `--sim-fault di_rf.ch3:force=1`

```text
   -0.01 s  fault: chamber.rf[di_rf.ch3]:force=1
    0.01 s  as with no fault up to here, 4 events
    0.04 s  chamber.rf went to Fault
    0.05 s  chamber is unknown
    0.05 s  chamber.argon_oxygen failed at n0 "Sequence": device fault: chamber.rf
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron ok: pressure 1e-5 Torr, reads 0 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.rf fault (overtemp): forward 0 W, reads 0 W; reflected 0 W, reads 0 W; lit 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `chamber.argon_oxygen / chamber.v_vent:leaks_by=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_vent:leaks_by=1 @ before'`, `--sim-fault do_h2.ch2:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_vent:leaks_by=1
    0.01 s  as with no fault up to here, 4 events
    0.07 s  chamber.v_gate tripped: chamber below 0.1 Torr
    0.08 s  chamber is unknown
    0.08 s  chamber.argon_oxygen failed at n0 "Sequence": tripped: chamber.v_gate: chamber below 0.1 Torr
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 44.3 Torr, reads 44.3 Torr
       end  chamber.g_baratron ok: pressure 44.3 Torr, reads 1 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 44.3 Torr, reads 1000 mTorr
```

### `chamber.argon_oxygen / chamber.g_baratron[ai_ll.ch2.error]:force=1 @ before`

**Detected, not at rest**. Of its 8 points: Detected, not at rest at 6; Detected, at rest at 2. `RRRRRRDD`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.g_baratron[ai_ll.ch2.error]:force=1 @ before'`, `--sim-fault ai_ll.ch2.error:force=1`

```text
   -0.01 s  fault: chamber.g_baratron[ai_ll.ch2.error]:force=1
    0.01 s  as with no fault up to here, 4 events
    0.27 s  chamber.mfc_ar mfc.set_flow 100, refused: rejected: interlocked: chamber below 0.9 Torr
    0.27 s  chamber.mfc_o2 mfc.set_flow 20, refused: rejected: interlocked: chamber below 0.9 Torr
    0.27 s  chamber is unknown
    0.27 s  chamber.argon_oxygen failed at n3 "Set flows": chamber.mfc_ar rejected: interlocked: chamber below 0.9 Torr
       end  chamber.argon_oxygen does not leave v_ar closed
       end  chamber.argon_oxygen does not leave v_o2 closed
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-5 Torr
       end  chamber.g_baratron invalid: pressure 1e-5 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0203 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 1e-5 Torr, reads 0 mTorr
```

### `chamber.gas_off / chamber.g_chamber[ai.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 5 points: Detected, not at rest at 1; Detected, at rest at 4. `RDDDD`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.g_chamber[ai.ch1.error]:force=1 @ before'`, `--sim-fault ai.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.g_chamber[ai.ch1.error]:force=1
    0.00 s  chamber.v_gate tripped: chamber below 0.1 Torr
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is gas_stopping
    0.01 s  chamber is unknown
    0.01 s  chamber.gas_off failed at n0 "Sequence": tripped: chamber.v_gate: chamber below 0.1 Torr
       end  chamber.gas_off does not leave v_ar closed
       end  chamber.gas_off does not leave v_o2 closed
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar open: position 1
       end  chamber.v_o2 open: position 1
       end  chamber.g_chamber invalid: pressure 0.00749 Torr
       end  chamber.g_baratron ok: pressure 0.00749 Torr, reads 0.00751 Torr
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00749 Torr, reads 7.51 mTorr
```

### `chamber.gas_off / chamber.mfc_ar[ai_mfc.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 5 points: Detected, not at rest at 1; Masked at 4. `RMMMM`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.mfc_ar[ai_mfc.ch1.error]:force=1 @ before'`, `--sim-fault ai_mfc.ch1.error:force=1`

```text
   -0.01 s  fault: chamber.mfc_ar[ai_mfc.ch1.error]:force=1
   -0.01 s  chamber.mfc_ar went to Fault
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is unknown
    0.00 s  chamber.gas_off failed at n0 "Sequence": device fault: chamber.mfc_ar
       end  chamber.gas_off does not leave mfc_o2 idle
       end  chamber.gas_off does not leave v_ar closed
       end  chamber.gas_off does not leave v_o2 closed
       end  chamber.v_ar open: position 1
       end  chamber.v_o2 open: position 1
       end  chamber.g_chamber ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.g_baratron ok: pressure 0.0011 Torr, reads 0.0011 Torr
       end  chamber.mfc_ar fault (io_invalid): flow 0 sccm; entering 0 sccm
       end  chamber.mfc_o2 controlling: flow 20 sccm; entering 20 sccm, reads 20 sccm
       end  chamber.g_fore ok: pressure 0.0543 Torr, reads 0.0543 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0011 Torr, reads 1.1 mTorr
```

### `chamber.gas_off / chamber.mfc_o2[ai_mfc.ch2.error]:force=1 @ before`

**Detected, not at rest**. Of its 5 points: Detected, not at rest at 1; Masked at 4. `RMMMM`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.mfc_o2[ai_mfc.ch2.error]:force=1 @ before'`, `--sim-fault ai_mfc.ch2.error:force=1`

```text
   -0.01 s  fault: chamber.mfc_o2[ai_mfc.ch2.error]:force=1
   -0.01 s  chamber.mfc_o2 went to Fault
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is unknown
    0.00 s  chamber.gas_off failed at n0 "Sequence": device fault: chamber.mfc_o2
       end  chamber.gas_off does not leave mfc_ar idle
       end  chamber.gas_off does not leave v_ar closed
       end  chamber.gas_off does not leave v_o2 closed
       end  chamber.v_ar open: position 1
       end  chamber.v_o2 open: position 1
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_ar controlling: flow 100 sccm; entering 100 sccm, reads 100 sccm
       end  chamber.mfc_o2 fault (io_invalid): flow 0 sccm; entering 0 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.gas_off / chamber.g_baratron[ai_ll.ch2.error]:force=1 @ before`

**Detected, not at rest**. Of its 5 points: Detected, not at rest at 1; Masked at 4. `RMMMM`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.g_baratron[ai_ll.ch2.error]:force=1 @ before'`, `--sim-fault ai_ll.ch2.error:force=1`

```text
   -0.01 s  fault: chamber.g_baratron[ai_ll.ch2.error]:force=1
   -0.01 s  chamber.mfc_ar tripped: chamber below 0.9 Torr
   -0.01 s  chamber.mfc_o2 tripped: chamber below 0.9 Torr
    0.00 s  chamber.gas_off starts
    0.00 s  chamber is unknown
    0.00 s  chamber.gas_off failed at n0 "Sequence": tripped: chamber.mfc_ar: chamber below 0.9 Torr
       end  chamber.gas_off does not leave v_ar closed
       end  chamber.gas_off does not leave v_o2 closed
       end  chamber.v_ar open: position 1
       end  chamber.v_o2 open: position 1
       end  chamber.g_baratron invalid: pressure 1e-5 Torr
```

### `chamber.process[descum] / chamber.mfc_ar:passing_sccm=5 @ before`

**Detected, not at rest**. Of its 54 points: Detected, not at rest at 2; Silent at 52. `RRSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.mfc_ar:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_ar:passing_sccm=5
    0.00 s  chamber.process starts
    0.00 s  chamber is processing
  120.00 s  chamber is unknown
  120.00 s  chamber.process aborts, failure at n2 "Wait for base pressure": timed out
  120.02 s  chamber.rf rf.off
  120.03 s  chamber.match match.auto
  120.04 s  chamber.mfc_ar mfc.set_flow 0
  120.04 s  chamber.mfc_o2 mfc.set_flow 0
  120.05 s  chamber.v_ar valve.close
  120.05 s  chamber.v_o2 valve.close
  120.06 s  chamber.apc apc.open
  120.06 s  chamber is process_aborted
  120.06 s  chamber.process failed at n2 "Wait for base pressure": timed out
       end  chamber.process does not leave mfc_ar idle
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc open: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.process[descum] / chamber.mfc_o2:passing_sccm=5 @ before`

**Detected, not at rest**. Of its 54 points: Detected, not at rest at 2; Silent at 52. `RRSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.mfc_o2:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_o2:passing_sccm=5
    0.00 s  chamber.process starts
    0.00 s  chamber is processing
  120.00 s  chamber is unknown
  120.00 s  chamber.process aborts, failure at n2 "Wait for base pressure": timed out
  120.02 s  chamber.rf rf.off
  120.03 s  chamber.match match.auto
  120.04 s  chamber.mfc_ar mfc.set_flow 0
  120.04 s  chamber.mfc_o2 mfc.set_flow 0
  120.05 s  chamber.v_ar valve.close
  120.05 s  chamber.v_o2 valve.close
  120.06 s  chamber.apc apc.open
  120.06 s  chamber is process_aborted
  120.06 s  chamber.process failed at n2 "Wait for base pressure": timed out
       end  chamber.process does not leave mfc_o2 idle
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc open: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.tmp:stalled @ s1.n18`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 10; Detected, at rest at 74. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.tmp:stalled @ s1.n18'`, `--sim-fault do.ch5:stalled`

```text
   71.36 s  fault: chamber.tmp:stalled
   71.37 s  chamber.v_rough valve.open
   71.41 s  chamber.tmp went to Fault
   71.42 s  chamber is unknown
   71.42 s  chamber.flow_check_ar aborts, device fault at n0 "Sequence": device fault: chamber.tmp
   71.44 s  chamber.mfc_ar mfc.set_flow 0
   71.45 s  chamber.v_ar valve.close
   71.45 s  chamber is check_aborted
   71.45 s  chamber.flow_check_ar failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.v_gate[di.ch3]:force=1 @ s1.n18`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 10; Silent at 1; Detected, at rest at 71; Masked at 2. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDSMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.v_gate[di.ch3]:force=1 @ s1.n18'`, `--sim-fault di.ch3:force=1`

```text
   71.36 s  fault: chamber.v_gate[di.ch3]:force=1
   71.37 s  chamber.v_rough valve.open
   71.42 s  chamber.v_gate went to Fault
   71.43 s  chamber is unknown
   71.43 s  chamber.flow_check_ar aborts, device fault at n0 "Sequence": device fault: chamber.v_gate
   71.45 s  chamber.mfc_ar mfc.set_flow 0
   71.46 s  chamber.v_ar valve.close
   71.46 s  chamber is check_aborted
   71.46 s  chamber.flow_check_ar failed at n0 "Sequence": device fault: chamber.v_gate
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.v_gate[di.ch4]:force=0 @ s1.n18`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 10; Detected, at rest at 71; Masked at 3. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.v_gate[di.ch4]:force=0 @ s1.n18'`, `--sim-fault di.ch4:force=0`

```text
   71.36 s  fault: chamber.v_gate[di.ch4]:force=0
   71.37 s  chamber.v_rough valve.open
   71.42 s  chamber.v_gate went to Fault
   71.43 s  chamber is unknown
   71.43 s  chamber.flow_check_ar aborts, device fault at n0 "Sequence": device fault: chamber.v_gate
   71.45 s  chamber.mfc_ar mfc.set_flow 0
   71.46 s  chamber.v_ar valve.close
   71.46 s  chamber is check_aborted
   71.46 s  chamber.flow_check_ar failed at n0 "Sequence": device fault: chamber.v_gate
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.v_ar[di.ch5]:force=1 @ s1.n18`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 10; Detected, at rest at 74. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.v_ar[di.ch5]:force=1 @ s1.n18'`, `--sim-fault di.ch5:force=1`

```text
   71.36 s  fault: chamber.v_ar[di.ch5]:force=1
   71.37 s  chamber.v_rough valve.open
   71.42 s  chamber.v_ar went to Fault
   71.43 s  chamber is unknown
   71.43 s  chamber.flow_check_ar aborts, device fault at n0 "Sequence": device fault: chamber.v_ar
   71.45 s  chamber.mfc_ar mfc.set_flow 0
   71.46 s  chamber is check_aborted
   71.46 s  chamber.flow_check_ar failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.v_ar[di.ch6]:force=0 @ s1.n18`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 10; Detected, at rest at 74. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.v_ar[di.ch6]:force=0 @ s1.n18'`, `--sim-fault di.ch6:force=0`

```text
   71.36 s  fault: chamber.v_ar[di.ch6]:force=0
   71.37 s  chamber.v_rough valve.open
   71.42 s  chamber.v_ar went to Fault
   71.43 s  chamber is unknown
   71.43 s  chamber.flow_check_ar aborts, device fault at n0 "Sequence": device fault: chamber.v_ar
   71.45 s  chamber.mfc_ar mfc.set_flow 0
   71.46 s  chamber is check_aborted
   71.46 s  chamber.flow_check_ar failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.tmp[di.ch7]:force=0 @ s1.n18`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 10; Detected, at rest at 74. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.tmp[di.ch7]:force=0 @ s1.n18'`, `--sim-fault di.ch7:force=0`

```text
   71.36 s  fault: chamber.tmp[di.ch7]:force=0
   71.37 s  chamber.v_rough valve.open
   71.41 s  chamber.tmp went to Fault
   71.42 s  chamber is unknown
   71.42 s  chamber.flow_check_ar aborts, device fault at n0 "Sequence": device fault: chamber.tmp
   71.44 s  chamber.mfc_ar mfc.set_flow 0
   71.45 s  chamber.v_ar valve.close
   71.45 s  chamber is check_aborted
   71.45 s  chamber.flow_check_ar failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.tmp[di.ch8]:force=1 @ s1.n18`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 10; Detected, at rest at 74. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.tmp[di.ch8]:force=1 @ s1.n18'`, `--sim-fault di.ch8:force=1`

```text
   71.36 s  fault: chamber.tmp[di.ch8]:force=1
   71.37 s  chamber.v_rough valve.open
   71.41 s  chamber.tmp went to Fault
   71.42 s  chamber is unknown
   71.42 s  chamber.flow_check_ar aborts, device fault at n0 "Sequence": device fault: chamber.tmp
   71.44 s  chamber.mfc_ar mfc.set_flow 0
   71.45 s  chamber.v_ar valve.close
   71.45 s  chamber is check_aborted
   71.45 s  chamber.flow_check_ar failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp fault (input_conflict): speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.g_chamber[ai.ch1.error]:force=1 @ s1.n9`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 55; Detected, at rest at 29. `DDDDDDDDDDDRRRRRRRRRRRRRRRRRRRRRRRRRRDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRRRRRRRRRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.g_chamber[ai.ch1.error]:force=1 @ s1.n9'`, `--sim-fault ai.ch1.error:force=1`

```text
   15.86 s  fault: chamber.g_chamber[ai.ch1.error]:force=1
   71.37 s  as with no fault up to here, 6 events
  131.77 s  chamber is unknown
  131.77 s  chamber.flow_check_ar aborts, failure at n19 "Pump out to the crossover pressure": timed out
  131.79 s  chamber.mfc_ar mfc.set_flow 0
  131.80 s  chamber.v_ar valve.close
  131.80 s  chamber is check_aborted
  131.80 s  chamber.flow_check_ar failed at n19 "Pump out to the crossover pressure": timed out
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber invalid: pressure 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.g_chamber:leak=1 @ s1.n12+90%`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 35; Silent at 5; Detected, at rest at 44. `DDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRRSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.g_chamber:leak=1 @ s1.n12+90%'`, `--sim-fault ai.ch1.value:leak=1`

```text
   54.88 s  fault: chamber.g_chamber:leak=1
   71.37 s  as with no fault up to here, 4 events
  131.77 s  chamber is unknown
  131.77 s  chamber.flow_check_ar aborts, failure at n19 "Pump out to the crossover pressure": timed out
  131.79 s  chamber.mfc_ar mfc.set_flow 0
  131.80 s  chamber.v_ar valve.close
  131.80 s  chamber is check_aborted
  131.80 s  chamber.flow_check_ar failed at n19 "Pump out to the crossover pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n12: 0.785, and 0.585 with no fault
       end  behind g_baratron.pressure, at s1, the end of n12: 0.785, and 0.585 with no fault
       end  behind g_chamber.pressure, at s1, the end of n15: 0.898, and 0.587 with no fault
       end  behind g_baratron.pressure, at s1, the end of n15: 0.898, and 0.587 with no fault
       end  behind g_chamber.pressure, at s1, the end of n16: 1.4, and 0.589 with no fault
       end  behind g_baratron.pressure, at s1, the end of n16: 1.4, and 0.589 with no fault
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.g_baratron ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.145 Torr, reads 0.145 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.17 Torr, reads 170 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.g_chamber:leak=5 @ s1.n13`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 33; Detected, at rest at 51. `DDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.g_chamber:leak=5 @ s1.n13'`, `--sim-fault ai.ch1.value:leak=5`

```text
   58.88 s  fault: chamber.g_chamber:leak=5
   71.37 s  as with no fault up to here, 4 events
  131.77 s  chamber is unknown
  131.77 s  chamber.flow_check_ar aborts, failure at n19 "Pump out to the crossover pressure": timed out
  131.79 s  chamber.mfc_ar mfc.set_flow 0
  131.80 s  chamber.v_ar valve.close
  131.80 s  chamber is check_aborted
  131.80 s  chamber.flow_check_ar failed at n19 "Pump out to the crossover pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n15: 1.14, and 0.587 with no fault
       end  behind g_baratron.pressure, at s1, the end of n15: 1.14, and 0.587 with no fault
       end  behind g_chamber.pressure, at s1, the end of n16: 3.64, and 0.589 with no fault
       end  behind g_baratron.pressure, at s1, the end of n16: 3.64, and 0.589 with no fault
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.g_baratron ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.645 Torr, reads 0.645 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.77 Torr, reads 770 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.g_chamber:pump_off @ before`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 79; Silent at 1; Masked at 4. `RRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRSMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.g_chamber:pump_off @ before'`, `--sim-fault ai.ch1.value:pump_off`

```text
   -0.01 s  fault: chamber.g_chamber:pump_off
   71.37 s  as with no fault up to here, 10 events
  131.77 s  chamber is unknown
  131.77 s  chamber.flow_check_ar aborts, failure at n19 "Pump out to the crossover pressure": timed out
  131.79 s  chamber.mfc_ar mfc.set_flow 0
  131.80 s  chamber.v_ar valve.close
  131.80 s  chamber is check_aborted
  131.80 s  chamber.flow_check_ar failed at n19 "Pump out to the crossover pressure": timed out
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.553 Torr, reads 0.553 Torr
       end  chamber.g_baratron ok: pressure 0.553 Torr, reads 0.553 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.553 Torr, reads 0.553 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.553 Torr, reads 553 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.g_chamber:offset_v=0.5 @ before`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 76; Silent at 1; Detected, at rest at 6; Masked at 1. `RRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRDDDRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRDDDSM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.g_chamber:offset_v=0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=0.5
    0.00 s  chamber.flow_check_ar starts
    0.00 s  chamber is flow_checking
    0.00 s  chamber.flow_check_ar: step 1 of 4
    0.22 s  chamber.v_gate valve.close
   16.03 s  chamber.v_ar valve.open
   16.24 s  chamber.mfc_ar mfc.set_flow 20
   59.05 s  chamber.mfc_ar mfc.set_flow 0
   59.06 s  chamber.v_ar valve.close
   71.27 s  chamber.v_fore valve.close
   71.53 s  chamber.v_rough valve.open
  131.93 s  chamber is unknown
  131.93 s  chamber.flow_check_ar aborts, failure at n19 "Pump out to the crossover pressure": timed out
  131.95 s  chamber.mfc_ar mfc.set_flow 0
  131.96 s  chamber.v_ar valve.close
  131.96 s  chamber is check_aborted
  131.96 s  chamber.flow_check_ar failed at n19 "Pump out to the crossover pressure": timed out
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0644 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.mfc_ar:passing_sccm=5 @ before`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 49; Silent at 12; Detected, at rest at 23. `RRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.mfc_ar:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_ar:passing_sccm=5
    0.00 s  chamber.flow_check_ar starts
    0.00 s  chamber is flow_checking
    0.00 s  chamber.flow_check_ar: step 1 of 4
  120.00 s  chamber is unknown
  120.00 s  chamber.flow_check_ar aborts, failure at n4 "Wait for base pressure": timed out
  120.02 s  chamber.mfc_ar mfc.set_flow 0
  120.03 s  chamber.v_ar valve.close
  120.03 s  chamber is check_aborted
  120.03 s  chamber.flow_check_ar failed at n4 "Wait for base pressure": timed out
       end  chamber.flow_check_ar does not leave mfc_ar idle
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.rf[di_rf.ch3]:force=1 @ s1.n18`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 10; Detected, at rest at 74. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.rf[di_rf.ch3]:force=1 @ s1.n18'`, `--sim-fault di_rf.ch3:force=1`

```text
   71.36 s  fault: chamber.rf[di_rf.ch3]:force=1
   71.37 s  chamber.v_rough valve.open
   71.41 s  chamber.rf went to Fault
   71.42 s  chamber is unknown
   71.42 s  chamber.flow_check_ar aborts, device fault at n0 "Sequence": device fault: chamber.rf
   71.44 s  chamber.mfc_ar mfc.set_flow 0
   71.45 s  chamber.v_ar valve.close
   71.45 s  chamber is check_aborted
   71.45 s  chamber.flow_check_ar failed at n0 "Sequence": device fault: chamber.rf
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.rf fault (overtemp): forward 0 W, reads 0 W; reflected 0 W, reads 0 W; lit 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.v_vent:leaks_by=0.03 @ s1.n12+90%`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 36; Silent at 5; Detected, at rest at 43. `DDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRRRSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.v_vent:leaks_by=0.03 @ s1.n12+90%'`, `--sim-fault do_h2.ch2:leaks_by=0.03`

```text
   54.88 s  fault: chamber.v_vent:leaks_by=0.03
   71.37 s  as with no fault up to here, 4 events
  131.77 s  chamber is unknown
  131.77 s  chamber.flow_check_ar aborts, failure at n19 "Pump out to the crossover pressure": timed out
  131.79 s  chamber.mfc_ar mfc.set_flow 0
  131.80 s  chamber.v_ar valve.close
  131.80 s  chamber is check_aborted
  131.80 s  chamber.flow_check_ar failed at n19 "Pump out to the crossover pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n12: 0.768, and 0.585 with no fault
       end  behind g_baratron.pressure, at s1, the end of n12: 0.768, and 0.585 with no fault
       end  behind g_chamber.pressure, at s1, the end of n15: 0.871, and 0.587 with no fault
       end  behind g_baratron.pressure, at s1, the end of n15: 0.871, and 0.587 with no fault
       end  behind g_chamber.pressure, at s1, the end of n16: 1.33, and 0.589 with no fault
       end  behind g_baratron.pressure, at s1, the end of n16: 1.33, and 0.589 with no fault
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.g_baratron ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.134 Torr, reads 0.134 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.157 Torr, reads 157 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.v_vent:leaks_by=1 @ s1.n13`

**Detected, not at rest**. Of its 84 points: Detected, not at rest at 32; Detected, at rest at 52. `DDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.v_vent:leaks_by=1 @ s1.n13'`, `--sim-fault do_h2.ch2:leaks_by=1`

```text
   58.88 s  fault: chamber.v_vent:leaks_by=1
   71.37 s  as with no fault up to here, 4 events
  131.77 s  chamber is unknown
  131.77 s  chamber.flow_check_ar aborts, failure at n19 "Pump out to the crossover pressure": timed out
  131.79 s  chamber.mfc_ar mfc.set_flow 0
  131.80 s  chamber.v_ar valve.close
  131.80 s  chamber is check_aborted
  131.80 s  chamber.flow_check_ar failed at n19 "Pump out to the crossover pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n15: 3.97, and 0.587 with no fault
       end  behind g_baratron.pressure, at s1, the end of n15: 3.97, and 0.587 with no fault
       end  behind g_chamber.pressure, at s1, the end of n16: 18.9, and 0.589 with no fault
       end  behind g_baratron.pressure, at s1, the end of n16: 18.9, and 0.589 with no fault
       end  chamber.flow_check_ar does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 4.55 Torr, reads 4.55 Torr
       end  chamber.g_baratron ok: pressure 4.55 Torr, reads 1 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 3.8 Torr, reads 3.8 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.55 Torr, reads 1000 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.tmp:stalled @ s1.n18`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 10; Detected, at rest at 77. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.tmp:stalled @ s1.n18'`, `--sim-fault do.ch5:stalled`

```text
  107.13 s  fault: chamber.tmp:stalled
  107.14 s  chamber.v_rough valve.open
  107.18 s  chamber.tmp went to Fault
  107.19 s  chamber is unknown
  107.19 s  chamber.flow_check_o2 aborts, device fault at n0 "Sequence": device fault: chamber.tmp
  107.21 s  chamber.mfc_o2 mfc.set_flow 0
  107.22 s  chamber.v_o2 valve.close
  107.22 s  chamber is check_aborted
  107.22 s  chamber.flow_check_o2 failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.v_gate[di.ch3]:force=1 @ s1.n18`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 10; Silent at 1; Detected, at rest at 74; Masked at 2. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDSMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_gate[di.ch3]:force=1 @ s1.n18'`, `--sim-fault di.ch3:force=1`

```text
  107.13 s  fault: chamber.v_gate[di.ch3]:force=1
  107.14 s  chamber.v_rough valve.open
  107.19 s  chamber.v_gate went to Fault
  107.20 s  chamber is unknown
  107.20 s  chamber.flow_check_o2 aborts, device fault at n0 "Sequence": device fault: chamber.v_gate
  107.22 s  chamber.mfc_o2 mfc.set_flow 0
  107.23 s  chamber.v_o2 valve.close
  107.23 s  chamber is check_aborted
  107.23 s  chamber.flow_check_o2 failed at n0 "Sequence": device fault: chamber.v_gate
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.v_gate[di.ch4]:force=0 @ s1.n18`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 10; Detected, at rest at 74; Masked at 3. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_gate[di.ch4]:force=0 @ s1.n18'`, `--sim-fault di.ch4:force=0`

```text
  107.13 s  fault: chamber.v_gate[di.ch4]:force=0
  107.14 s  chamber.v_rough valve.open
  107.19 s  chamber.v_gate went to Fault
  107.20 s  chamber is unknown
  107.20 s  chamber.flow_check_o2 aborts, device fault at n0 "Sequence": device fault: chamber.v_gate
  107.22 s  chamber.mfc_o2 mfc.set_flow 0
  107.23 s  chamber.v_o2 valve.close
  107.23 s  chamber is check_aborted
  107.23 s  chamber.flow_check_o2 failed at n0 "Sequence": device fault: chamber.v_gate
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.v_ar[di.ch5]:force=1 @ s1.n18`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 10; Detected, at rest at 77. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_ar[di.ch5]:force=1 @ s1.n18'`, `--sim-fault di.ch5:force=1`

```text
  107.13 s  fault: chamber.v_ar[di.ch5]:force=1
  107.14 s  chamber.v_rough valve.open
  107.19 s  chamber.v_ar went to Fault
  107.20 s  chamber is unknown
  107.20 s  chamber.flow_check_o2 aborts, device fault at n0 "Sequence": device fault: chamber.v_ar
  107.22 s  chamber.mfc_o2 mfc.set_flow 0
  107.23 s  chamber.v_o2 valve.close
  107.23 s  chamber is check_aborted
  107.23 s  chamber.flow_check_o2 failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (both_inputs): position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.v_ar[di.ch6]:force=0 @ s1.n18`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 10; Detected, at rest at 77. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_ar[di.ch6]:force=0 @ s1.n18'`, `--sim-fault di.ch6:force=0`

```text
  107.13 s  fault: chamber.v_ar[di.ch6]:force=0
  107.14 s  chamber.v_rough valve.open
  107.19 s  chamber.v_ar went to Fault
  107.20 s  chamber is unknown
  107.20 s  chamber.flow_check_o2 aborts, device fault at n0 "Sequence": device fault: chamber.v_ar
  107.22 s  chamber.mfc_o2 mfc.set_flow 0
  107.23 s  chamber.v_o2 valve.close
  107.23 s  chamber is check_aborted
  107.23 s  chamber.flow_check_o2 failed at n0 "Sequence": device fault: chamber.v_ar
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.v_ar fault (position_lost): position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.tmp[di.ch7]:force=0 @ s1.n18`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 10; Detected, at rest at 77. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.tmp[di.ch7]:force=0 @ s1.n18'`, `--sim-fault di.ch7:force=0`

```text
  107.13 s  fault: chamber.tmp[di.ch7]:force=0
  107.14 s  chamber.v_rough valve.open
  107.18 s  chamber.tmp went to Fault
  107.19 s  chamber is unknown
  107.19 s  chamber.flow_check_o2 aborts, device fault at n0 "Sequence": device fault: chamber.tmp
  107.21 s  chamber.mfc_o2 mfc.set_flow 0
  107.22 s  chamber.v_o2 valve.close
  107.22 s  chamber is check_aborted
  107.22 s  chamber.flow_check_o2 failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp fault (speed_lost): speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.tmp[di.ch8]:force=1 @ s1.n18`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 10; Detected, at rest at 77. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.tmp[di.ch8]:force=1 @ s1.n18'`, `--sim-fault di.ch8:force=1`

```text
  107.13 s  fault: chamber.tmp[di.ch8]:force=1
  107.14 s  chamber.v_rough valve.open
  107.18 s  chamber.tmp went to Fault
  107.19 s  chamber is unknown
  107.19 s  chamber.flow_check_o2 aborts, device fault at n0 "Sequence": device fault: chamber.tmp
  107.21 s  chamber.mfc_o2 mfc.set_flow 0
  107.22 s  chamber.v_o2 valve.close
  107.22 s  chamber is check_aborted
  107.22 s  chamber.flow_check_o2 failed at n0 "Sequence": device fault: chamber.tmp
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.tmp fault (input_conflict): speed 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.g_chamber[ai.ch1.error]:force=1 @ s1.n9`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 58; Detected, at rest at 29. `DDDDDDDDDDDRRRRRRRRRRRRRRRRRRRRRRRRRRRRRDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRRRRRRRRRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.g_chamber[ai.ch1.error]:force=1 @ s1.n9'`, `--sim-fault ai.ch1.error:force=1`

```text
   15.86 s  fault: chamber.g_chamber[ai.ch1.error]:force=1
  107.14 s  as with no fault up to here, 6 events
  167.54 s  chamber is unknown
  167.54 s  chamber.flow_check_o2 aborts, failure at n19 "Pump out to the crossover pressure": timed out
  167.56 s  chamber.mfc_o2 mfc.set_flow 0
  167.57 s  chamber.v_o2 valve.close
  167.57 s  chamber is check_aborted
  167.57 s  chamber.flow_check_o2 failed at n19 "Pump out to the crossover pressure": timed out
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber invalid: pressure 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.g_chamber:leak=1 @ s1.n13`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 33; Silent at 5; Detected, at rest at 49. `DDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.g_chamber:leak=1 @ s1.n13'`, `--sim-fault ai.ch1.value:leak=1`

```text
   94.60 s  fault: chamber.g_chamber:leak=1
  107.14 s  as with no fault up to here, 4 events
  167.54 s  chamber is unknown
  167.54 s  chamber.flow_check_o2 aborts, failure at n19 "Pump out to the crossover pressure": timed out
  167.56 s  chamber.mfc_o2 mfc.set_flow 0
  167.57 s  chamber.v_o2 valve.close
  167.57 s  chamber is check_aborted
  167.57 s  chamber.flow_check_o2 failed at n19 "Pump out to the crossover pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n15: 0.656, and 0.542 with no fault
       end  behind g_baratron.pressure, at s1, the end of n15: 0.656, and 0.542 with no fault
       end  behind g_chamber.pressure, at s1, the end of n16: 1.16, and 0.543 with no fault
       end  behind g_baratron.pressure, at s1, the end of n16: 1.16, and 0.543 with no fault
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.g_baratron ok: pressure 0.17 Torr, reads 0.17 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.145 Torr, reads 0.145 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.17 Torr, reads 170 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.g_chamber:leak=5 @ s1.n13`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 32; Detected, at rest at 55. `DDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.g_chamber:leak=5 @ s1.n13'`, `--sim-fault ai.ch1.value:leak=5`

```text
   94.60 s  fault: chamber.g_chamber:leak=5
  107.14 s  as with no fault up to here, 4 events
  167.54 s  chamber is unknown
  167.54 s  chamber.flow_check_o2 aborts, failure at n19 "Pump out to the crossover pressure": timed out
  167.56 s  chamber.mfc_o2 mfc.set_flow 0
  167.57 s  chamber.v_o2 valve.close
  167.57 s  chamber is check_aborted
  167.57 s  chamber.flow_check_o2 failed at n19 "Pump out to the crossover pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n15: 1.11, and 0.542 with no fault
       end  behind g_baratron.pressure, at s1, the end of n15: 1.11, and 0.542 with no fault
       end  behind g_chamber.pressure, at s1, the end of n16: 3.61, and 0.543 with no fault
       end  behind g_baratron.pressure, at s1, the end of n16: 3.61, and 0.543 with no fault
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.g_baratron ok: pressure 0.77 Torr, reads 0.77 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.645 Torr, reads 0.645 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.77 Torr, reads 770 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.g_chamber:pump_off @ before`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 82; Silent at 1; Masked at 4. `RRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRSMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.g_chamber:pump_off @ before'`, `--sim-fault ai.ch1.value:pump_off`

```text
   -0.01 s  fault: chamber.g_chamber:pump_off
  107.14 s  as with no fault up to here, 10 events
  167.54 s  chamber is unknown
  167.54 s  chamber.flow_check_o2 aborts, failure at n19 "Pump out to the crossover pressure": timed out
  167.56 s  chamber.mfc_o2 mfc.set_flow 0
  167.57 s  chamber.v_o2 valve.close
  167.57 s  chamber is check_aborted
  167.57 s  chamber.flow_check_o2 failed at n19 "Pump out to the crossover pressure": timed out
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.512 Torr, reads 0.512 Torr
       end  chamber.g_baratron ok: pressure 0.512 Torr, reads 0.512 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.512 Torr, reads 0.512 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.512 Torr, reads 512 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.g_chamber:offset_v=0.5 @ before`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 79; Silent at 1; Detected, at rest at 6; Masked at 1. `RRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRDDDRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRDDDSM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.g_chamber:offset_v=0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=0.5
    0.00 s  chamber.flow_check_o2 starts
    0.00 s  chamber is flow_checking
    0.00 s  chamber.flow_check_o2: step 1 of 4
    0.22 s  chamber.v_gate valve.close
   16.03 s  chamber.v_o2 valve.open
   16.29 s  chamber.mfc_o2 mfc.set_flow 10
   94.77 s  chamber.mfc_o2 mfc.set_flow 0
   94.78 s  chamber.v_o2 valve.close
  107.04 s  chamber.v_fore valve.close
  107.30 s  chamber.v_rough valve.open
  167.70 s  chamber is unknown
  167.70 s  chamber.flow_check_o2 aborts, failure at n19 "Pump out to the crossover pressure": timed out
  167.72 s  chamber.mfc_o2 mfc.set_flow 0
  167.73 s  chamber.v_o2 valve.close
  167.73 s  chamber is check_aborted
  167.73 s  chamber.flow_check_o2 failed at n19 "Pump out to the crossover pressure": timed out
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0644 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.mfc_o2:passing_sccm=5 @ before`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 52; Silent at 12; Detected, at rest at 23. `RRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.mfc_o2:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_o2:passing_sccm=5
    0.00 s  chamber.flow_check_o2 starts
    0.00 s  chamber is flow_checking
    0.00 s  chamber.flow_check_o2: step 1 of 4
  120.00 s  chamber is unknown
  120.00 s  chamber.flow_check_o2 aborts, failure at n4 "Wait for base pressure": timed out
  120.02 s  chamber.mfc_o2 mfc.set_flow 0
  120.03 s  chamber.v_o2 valve.close
  120.03 s  chamber is check_aborted
  120.03 s  chamber.flow_check_o2 failed at n4 "Wait for base pressure": timed out
       end  chamber.flow_check_o2 does not leave mfc_o2 idle
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.rf[di_rf.ch3]:force=1 @ s1.n18`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 10; Detected, at rest at 77. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.rf[di_rf.ch3]:force=1 @ s1.n18'`, `--sim-fault di_rf.ch3:force=1`

```text
  107.13 s  fault: chamber.rf[di_rf.ch3]:force=1
  107.14 s  chamber.v_rough valve.open
  107.18 s  chamber.rf went to Fault
  107.19 s  chamber is unknown
  107.19 s  chamber.flow_check_o2 aborts, device fault at n0 "Sequence": device fault: chamber.rf
  107.21 s  chamber.mfc_o2 mfc.set_flow 0
  107.22 s  chamber.v_o2 valve.close
  107.22 s  chamber is check_aborted
  107.22 s  chamber.flow_check_o2 failed at n0 "Sequence": device fault: chamber.rf
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.g_baratron ok: pressure 0.0204 Torr, reads 0.0204 Torr
       end  chamber.rf fault (overtemp): forward 0 W, reads 0 W; reflected 0 W, reads 0 W; lit 0
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.0203 Torr, reads 0.0204 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0204 Torr, reads 20.4 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.v_vent:leaks_by=0.03 @ s1.n12+90%`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 34; Silent at 5; Detected, at rest at 48. `DDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRRSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_vent:leaks_by=0.03 @ s1.n12+90%'`, `--sim-fault do_h2.ch2:leaks_by=0.03`

```text
   87.10 s  fault: chamber.v_vent:leaks_by=0.03
  107.14 s  as with no fault up to here, 4 events
  167.54 s  chamber is unknown
  167.54 s  chamber.flow_check_o2 aborts, failure at n19 "Pump out to the crossover pressure": timed out
  167.56 s  chamber.mfc_o2 mfc.set_flow 0
  167.57 s  chamber.v_o2 valve.close
  167.57 s  chamber is check_aborted
  167.57 s  chamber.flow_check_o2 failed at n19 "Pump out to the crossover pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n12: 0.884, and 0.542 with no fault
       end  behind g_baratron.pressure, at s1, the end of n12: 0.884, and 0.542 with no fault
       end  behind g_chamber.pressure, at s1, the end of n15: 0.988, and 0.542 with no fault
       end  behind g_baratron.pressure, at s1, the end of n15: 0.988, and 0.542 with no fault
       end  behind g_chamber.pressure, at s1, the end of n16: 1.44, and 0.543 with no fault
       end  behind g_baratron.pressure, at s1, the end of n16: 1.44, and 0.543 with no fault
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.g_baratron ok: pressure 0.157 Torr, reads 0.157 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 0.134 Torr, reads 0.134 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.157 Torr, reads 157 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.v_vent:leaks_by=1 @ s1.n13`

**Detected, not at rest**. Of its 87 points: Detected, not at rest at 32; Detected, at rest at 55. `DDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRDDDDDDDDDDDDDDDDDDDDDDDDDDRRRRRRRRRRRRRRRRDDDDD`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_vent:leaks_by=1 @ s1.n13'`, `--sim-fault do_h2.ch2:leaks_by=1`

```text
   94.60 s  fault: chamber.v_vent:leaks_by=1
  107.14 s  as with no fault up to here, 4 events
  167.54 s  chamber is unknown
  167.54 s  chamber.flow_check_o2 aborts, failure at n19 "Pump out to the crossover pressure": timed out
  167.56 s  chamber.mfc_o2 mfc.set_flow 0
  167.57 s  chamber.v_o2 valve.close
  167.57 s  chamber is check_aborted
  167.57 s  chamber.flow_check_o2 failed at n19 "Pump out to the crossover pressure": timed out
       end  behind g_chamber.pressure, at s1, the end of n15: 4, and 0.542 with no fault
       end  behind g_baratron.pressure, at s1, the end of n15: 4, and 0.542 with no fault
       end  behind g_chamber.pressure, at s1, the end of n16: 19, and 0.543 with no fault
       end  behind g_baratron.pressure, at s1, the end of n16: 19, and 0.543 with no fault
       end  chamber.flow_check_o2 does not leave v_rough closed
       end  chamber.v_rough open: position 1
       end  chamber.v_gate closed: position 0
       end  chamber.g_chamber ok: pressure 4.55 Torr, reads 4.55 Torr
       end  chamber.g_baratron ok: pressure 4.55 Torr, reads 1 Torr
       end  chamber.v_fore closed: position 0
       end  chamber.g_fore ok: pressure 3.8 Torr, reads 3.8 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.55 Torr, reads 1000 mTorr
```

### `loadlock.pump_down / loadlock.v_vent:leaks_by=0.03 @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Silent at 2. `RRRRRRRSS`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.v_vent:leaks_by=0.03 @ before'`, `--sim-fault do_h2.ch4:leaks_by=0.03`

```text
   -0.01 s  fault: loadlock.v_vent:leaks_by=0.03
    0.02 s  as with no fault up to here, 4 events
   60.27 s  loadlock is unknown
   60.27 s  loadlock.pump_down failed at n4 "Wait for 0.1 Torr": timed out
       end  loadlock.pump_down does not leave v_rough closed
       end  loadlock.g_lock ok: pressure 0.294 Torr, reads 0.294 Torr
```

### `loadlock.pump_down / loadlock.v_vent:leaks_by=1 @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Silent at 2. `RRRRRRRSS`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.v_vent:leaks_by=1 @ before'`, `--sim-fault do_h2.ch4:leaks_by=1`

```text
   -0.01 s  fault: loadlock.v_vent:leaks_by=1
    0.02 s  as with no fault up to here, 4 events
   60.27 s  loadlock is unknown
   60.27 s  loadlock.pump_down failed at n4 "Wait for 0.1 Torr": timed out
       end  loadlock.pump_down does not leave v_rough closed
       end  loadlock.g_lock ok: pressure 9.03 Torr, reads 9.03 Torr
```

### `loadlock.pump_down / loadlock.g_lock[ai_ll.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Silent at 2. `RRRRRRRSS`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.g_lock[ai_ll.ch1.error]:force=1 @ before'`, `--sim-fault ai_ll.ch1.error:force=1`

```text
   -0.01 s  fault: loadlock.g_lock[ai_ll.ch1.error]:force=1
    0.02 s  as with no fault up to here, 4 events
   60.27 s  loadlock is unknown
   60.27 s  loadlock.pump_down failed at n4 "Wait for 0.1 Torr": timed out
       end  loadlock.pump_down does not leave v_rough closed
       end  loadlock.g_lock invalid: pressure 0.0203 Torr
```

### `loadlock.pump_down / loadlock.g_lock:leak=1 @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Silent at 2. `RRRRRRRSS`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.g_lock:leak=1 @ before'`, `--sim-fault ai_ll.ch1.value:leak=1`

```text
   -0.01 s  fault: loadlock.g_lock:leak=1
    0.02 s  as with no fault up to here, 4 events
   60.27 s  loadlock is unknown
   60.27 s  loadlock.pump_down failed at n4 "Wait for 0.1 Torr": timed out
       end  loadlock.pump_down does not leave v_rough closed
       end  loadlock.g_lock ok: pressure 0.32 Torr, reads 0.32 Torr
```

### `loadlock.pump_down / loadlock.g_lock:leak=5 @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Silent at 2. `RRRRRRRSS`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.g_lock:leak=5 @ before'`, `--sim-fault ai_ll.ch1.value:leak=5`

```text
   -0.01 s  fault: loadlock.g_lock:leak=5
    0.02 s  as with no fault up to here, 4 events
   60.27 s  loadlock is unknown
   60.27 s  loadlock.pump_down failed at n4 "Wait for 0.1 Torr": timed out
       end  loadlock.pump_down does not leave v_rough closed
       end  loadlock.g_lock ok: pressure 1.52 Torr, reads 1.52 Torr
```

### `loadlock.pump_down / loadlock.g_lock:pump_off @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Silent at 1; Masked at 1. `RRRRRRRSM`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.g_lock:pump_off @ before'`, `--sim-fault ai_ll.ch1.value:pump_off`

```text
   -0.01 s  fault: loadlock.g_lock:pump_off
    0.02 s  as with no fault up to here, 4 events
   60.27 s  loadlock is unknown
   60.27 s  loadlock.pump_down failed at n4 "Wait for 0.1 Torr": timed out
       end  loadlock.pump_down does not leave v_rough closed
       end  loadlock.g_lock ok: pressure 650 Torr, reads 650 Torr
```

### `loadlock.pump_down / loadlock.g_lock:frozen @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Masked at 2. `RRRRRRRMM`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.g_lock:frozen @ before'`, `--sim-fault ai_ll.ch1.value:frozen`

```text
   -0.01 s  fault: loadlock.g_lock:frozen
    0.02 s  as with no fault up to here, 4 events
   60.27 s  loadlock is unknown
   60.27 s  loadlock.pump_down failed at n4 "Wait for 0.1 Torr": timed out
       end  loadlock.pump_down does not leave v_rough closed
       end  loadlock.g_lock ok: pressure 0.0203 Torr, reads 760 Torr
```

### `loadlock.vent / loadlock.g_lock[ai_ll.ch1.error]:force=1 @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Silent at 2. `RRRRRRRSS`

`cargo xtask trials --tool rie --cell 'loadlock.vent / loadlock.g_lock[ai_ll.ch1.error]:force=1 @ before'`, `--sim-fault ai_ll.ch1.error:force=1`

```text
   -0.01 s  fault: loadlock.g_lock[ai_ll.ch1.error]:force=1
    0.27 s  as with no fault up to here, 4 events
   60.52 s  loadlock is unknown
   60.52 s  loadlock.vent failed at n4 "Wait for 700 Torr": timed out
       end  loadlock.vent does not leave v_vent closed
       end  loadlock.g_lock invalid: pressure 760 Torr
```

### `loadlock.vent / loadlock.g_lock:dead @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Silent at 2. `RRRRRRRSS`

`cargo xtask trials --tool rie --cell 'loadlock.vent / loadlock.g_lock:dead @ before'`, `--sim-fault ai_ll.ch1.value:dead`

```text
   -0.01 s  fault: loadlock.g_lock:dead
    0.27 s  as with no fault up to here, 4 events
   60.52 s  loadlock is unknown
   60.52 s  loadlock.vent failed at n4 "Wait for 700 Torr": timed out
       end  loadlock.vent does not leave v_vent closed
       end  loadlock.g_lock under_range: pressure 760 Torr, reads 1e-4 Torr
```

### `loadlock.vent / loadlock.g_lock:frozen @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Masked at 2. `RRRRRRRMM`

`cargo xtask trials --tool rie --cell 'loadlock.vent / loadlock.g_lock:frozen @ before'`, `--sim-fault ai_ll.ch1.value:frozen`

```text
   -0.01 s  fault: loadlock.g_lock:frozen
    0.27 s  as with no fault up to here, 4 events
   60.52 s  loadlock is unknown
   60.52 s  loadlock.vent failed at n4 "Wait for 700 Torr": timed out
       end  loadlock.vent does not leave v_vent closed
       end  loadlock.g_lock ok: pressure 760 Torr, reads 0.0994 Torr
```

### `loadlock.vent / loadlock.g_lock:offset_v=-0.5 @ before`

**Detected, not at rest**. Of its 9 points: Detected, not at rest at 7; Silent at 2. `RRRRRRRSS`

`cargo xtask trials --tool rie --cell 'loadlock.vent / loadlock.g_lock:offset_v=-0.5 @ before'`, `--sim-fault ai_ll.ch1.value:offset_v=-0.5`

```text
   -0.01 s  fault: loadlock.g_lock:offset_v=-0.5
    0.27 s  as with no fault up to here, 4 events
   60.52 s  loadlock is unknown
   60.52 s  loadlock.vent failed at n4 "Wait for 700 Torr": timed out
       end  loadlock.vent does not leave v_vent closed
       end  loadlock.g_lock ok: pressure 760 Torr, reads 240 Torr
```

### `tool.prepare / chamber.v_rough:leaks_by=1 @ before`

**Silent**. Of its 11 points: Silent at 5; Masked at 6. `SSSSSMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_rough:leaks_by=1 @ before'`, `--sim-fault do.ch1:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_rough:leaks_by=1
   39.97 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   39.97 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   42.08 s  as with no fault up to here, 24 events
       end  chamber.g_chamber ok: pressure 0.00688 Torr, reads 0.00688 Torr
       end  chamber.g_baratron ok: pressure 0.00688 Torr, reads 0.0069 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00688 Torr, reads 6.9 mTorr
```

### `tool.prepare / chamber.v_o2:stuck @ before`

**Silent**. Of its 11 points: Silent at 6; Masked at 5. `SSSSSSMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.v_o2:stuck @ before'`, `--sim-fault do.ch4:stuck`

```text
   -0.01 s  fault: chamber.v_o2:stuck
   42.07 s  chamber says gas_flowing, but not on the plant: v_o2 open
   42.08 s  as with no fault up to here, 24 events
   42.08 s  tool says ready, but not on the plant: chamber gas_flowing
   72.08 s  tool says ready, but not on the plant: chamber gas_flowing
   72.08 s  chamber says gas_flowing, but not on the plant: v_o2 open
       end  chamber.v_o2 open: position 0
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 controlling: flow 20 sccm; entering 0 sccm, reads 20 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `tool.prepare / chamber.g_chamber:offset_v=-0.5 @ before`

**Silent**. Of its 11 points: Silent at 4; Masked at 7. `SSSSMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.g_chamber:offset_v=-0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=-0.5
    0.02 s  as with no fault up to here, 8 events
   27.55 s  chamber.v_rough valve.close
   27.96 s  chamber.v_fore valve.open
   28.22 s  chamber.tmp turbo.start
   34.23 s  chamber.v_gate valve.open
   35.03 s  chamber is high_vacuum
   35.03 s  chamber.pump_down succeeds
   35.03 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   35.03 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   35.04 s  chamber.argon_oxygen starts
   35.04 s  chamber is gas_starting
   35.05 s  chamber.v_ar valve.open
   35.05 s  chamber.v_o2 valve.open
   35.31 s  chamber.mfc_ar mfc.set_flow 100
   35.31 s  chamber.mfc_o2 mfc.set_flow 20
   37.13 s  chamber is gas_flowing
   37.13 s  chamber.argon_oxygen succeeds
   37.14 s  tool is ready
   37.14 s  tool.prepare succeeds
       end  chamber.g_chamber ok: pressure 0.00654 Torr, reads 0.00207 Torr
```

### `tool.prepare / chamber.mfc_ar:passing_sccm=5 @ before`

**Silent**. Of its 11 points: Silent at 5; Masked at 6. `SSSSSMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_ar:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_ar:passing_sccm=5
   -0.01 s  RIE-H4 holds for 21.62 s: Argon enters the chamber above 0.9 Torr
    0.02 s  as with no fault up to here, 8 events
   33.85 s  chamber.v_rough valve.close
   34.26 s  chamber.v_fore valve.open
   34.52 s  chamber.tmp turbo.start
   40.53 s  chamber.v_gate valve.open
   41.33 s  chamber is high_vacuum
   41.33 s  chamber.pump_down succeeds
   41.33 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
   41.33 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   41.33 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   41.34 s  chamber.argon_oxygen starts
   41.34 s  chamber is gas_starting
   41.35 s  chamber.v_ar valve.open
   41.35 s  chamber.v_o2 valve.open
   41.61 s  chamber.mfc_ar mfc.set_flow 100
   41.61 s  chamber.mfc_o2 mfc.set_flow 20
   43.43 s  chamber is gas_flowing
   43.43 s  chamber.argon_oxygen succeeds
   43.44 s  tool is ready
   43.44 s  tool.prepare succeeds
       end  chamber.g_chamber ok: pressure 0.00681 Torr, reads 0.0068 Torr
       end  chamber.g_baratron ok: pressure 0.00681 Torr, reads 0.00681 Torr
       end  chamber.mfc_ar controlling: flow 100 sccm; entering 105 sccm, reads 100 sccm
       end  chamber.g_fore ok: pressure 0.233 Torr, reads 0.233 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00681 Torr, reads 6.81 mTorr
```

### `tool.prepare / chamber.mfc_o2:passing_sccm=5 @ before`

**Silent**. Of its 11 points: Silent at 5; Masked at 6. `SSSSSMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.mfc_o2:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_o2:passing_sccm=5
   -0.01 s  RIE-H5 holds for 21.62 s: Oxygen enters the chamber above 0.9 Torr
    0.02 s  as with no fault up to here, 8 events
   33.85 s  chamber.v_rough valve.close
   34.26 s  chamber.v_fore valve.open
   34.52 s  chamber.tmp turbo.start
   40.53 s  chamber.v_gate valve.open
   41.33 s  chamber is high_vacuum
   41.33 s  chamber.pump_down succeeds
   41.33 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   41.33 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   41.33 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   41.34 s  chamber.argon_oxygen starts
   41.34 s  chamber is gas_starting
   41.35 s  chamber.v_ar valve.open
   41.35 s  chamber.v_o2 valve.open
   41.61 s  chamber.mfc_ar mfc.set_flow 100
   41.61 s  chamber.mfc_o2 mfc.set_flow 20
   43.43 s  chamber is gas_flowing
   43.43 s  chamber.argon_oxygen succeeds
   43.44 s  tool is ready
   43.44 s  tool.prepare succeeds
       end  chamber.g_chamber ok: pressure 0.00681 Torr, reads 0.0068 Torr
       end  chamber.g_baratron ok: pressure 0.00681 Torr, reads 0.00681 Torr
       end  chamber.mfc_o2 controlling: flow 20 sccm; entering 25 sccm, reads 20 sccm
       end  chamber.g_fore ok: pressure 0.233 Torr, reads 0.233 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00681 Torr, reads 6.81 mTorr
```

### `tool.prepare / chamber.apc:stuck @ before`

**Silent**. Of its 11 points: Silent at 2; Masked at 9. `SSMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.prepare / chamber.apc:stuck @ before'`, `--sim-fault ai_apc.position:stuck`

```text
   -0.01 s  fault: chamber.apc:stuck
   39.97 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   39.97 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   42.08 s  as with no fault up to here, 24 events
       end  chamber.g_chamber ok: pressure 0.0474 Torr, reads 0.0474 Torr
       end  chamber.g_baratron ok: pressure 0.0474 Torr, reads 0.0474 Torr
       end  chamber.apc idle: position 34.7 %, reads 34.7 %; pressure 0.0474 Torr, reads 47.4 mTorr
```

### `tool.shut_down / chamber.v_rough:leaks_by=1 @ n4`

**Silent**. Of its 8 points: Silent at 2; Detected, at rest at 6. `DDDDDDSS`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.v_rough:leaks_by=1 @ n4'`, `--sim-fault do.ch1:leaks_by=1`

```text
   19.08 s  fault: chamber.v_rough:leaks_by=1
   19.08 s  tool is idle
   19.08 s  tool.shut_down succeeds
   49.08 s  chamber says vented, but not by its reading: g_chamber above 700
   49.08 s  chamber says vented, but not on the plant: g_chamber above 700
       end  chamber.g_chamber ok: pressure 694 Torr, reads 694 Torr
       end  chamber.g_baratron ok: pressure 694 Torr, reads 1 Torr
       end  chamber.g_fore ok: pressure 33.1 Torr, reads 33.1 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 694 Torr, reads 1000 mTorr
```

### `tool.shut_down / chamber.v_ar:leaks_by=1 @ before`

**Silent**. Of its 8 points: Silent at 2; Masked at 6. `SSMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.v_ar:leaks_by=1 @ before'`, `--sim-fault do.ch3:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_ar:leaks_by=1
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
   19.08 s  as with no fault up to here, 22 events
       end  every device is as with no fault
```

### `tool.shut_down / chamber.v_o2:stuck @ before`

**Silent**. Of its 8 points: Silent at 2; Masked at 6. `SSMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.v_o2:stuck @ before'`, `--sim-fault do.ch4:stuck`

```text
   -0.01 s  fault: chamber.v_o2:stuck
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
    0.27 s  chamber says high_vacuum, but not on the plant: v_o2 closed
   19.07 s  chamber says vented, but not on the plant: v_o2 closed
   19.08 s  as with no fault up to here, 22 events
   49.08 s  chamber says vented, but not on the plant: v_o2 closed
       end  chamber.v_o2 closed: position 1
```

### `tool.shut_down / chamber.v_o2:leaks_by=1 @ before`

**Silent**. Of its 8 points: Silent at 2; Masked at 6. `SSMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.v_o2:leaks_by=1 @ before'`, `--sim-fault do.ch4:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_o2:leaks_by=1
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   19.08 s  as with no fault up to here, 22 events
       end  every device is as with no fault
```

### `tool.shut_down / chamber.g_chamber:dead @ n4`

**Silent**. Of its 8 points: Silent at 2; Detected, at rest at 6. `DDDDDDSS`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.g_chamber:dead @ n4'`, `--sim-fault ai.ch1.value:dead`

```text
   19.08 s  fault: chamber.g_chamber:dead
   19.08 s  tool is idle
   19.08 s  tool.shut_down succeeds
   49.08 s  chamber says vented, but not by its reading: g_chamber above 700
       end  chamber.g_chamber ok: pressure 760 Torr, reads 1e-6 Torr
```

### `tool.shut_down / chamber.g_chamber:offset_v=-0.5 @ n4`

**Silent**. Of its 8 points: Silent at 2; Detected, at rest at 6. `DDDDDDSS`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.g_chamber:offset_v=-0.5 @ n4'`, `--sim-fault ai.ch1.value:offset_v=-0.5`

```text
   19.08 s  fault: chamber.g_chamber:offset_v=-0.5
   19.08 s  tool is idle
   19.08 s  tool.shut_down succeeds
   49.08 s  chamber says vented, but not by its reading: g_chamber above 700
       end  chamber.g_chamber ok: pressure 760 Torr, reads 240 Torr
```

### `tool.shut_down / chamber.g_chamber:offset_v=0.5 @ before`

**Silent**. Of its 8 points: Silent at 6; Masked at 2. `SSSSSSMM`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.g_chamber:offset_v=0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=0.5
    6.37 s  as with no fault up to here, 18 events
    8.10 s  chamber is vented
    8.10 s  chamber.vent succeeds
    8.10 s  chamber says vented, but not on the plant: g_chamber above 700
    8.11 s  tool is idle
    8.11 s  tool.shut_down succeeds
       end  chamber.g_chamber over_range: pressure 759 Torr, reads 1000 Torr
       end  chamber.g_baratron ok: pressure 759 Torr, reads 1 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 759 Torr, reads 1000 mTorr
```

### `tool.shut_down / chamber.mfc_ar:passing_sccm=5 @ before`

**Silent**. Of its 8 points: Silent at 8. `SSSSSSSS`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.mfc_ar:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_ar:passing_sccm=5
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
    6.37 s  RIE-H11 holds for 42.72 s: The chamber is vented with process gas still coming in
    6.37 s  RIE-H4 holds for 42.72 s: Argon enters the chamber above 0.9 Torr
   19.07 s  chamber says vented, but not on the plant: mfc_ar idle
   19.08 s  as with no fault up to here, 22 events
   49.08 s  chamber says vented, but not on the plant: mfc_ar idle
       end  chamber.mfc_ar idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
```

### `tool.shut_down / chamber.mfc_o2:passing_sccm=5 @ before`

**Silent**. Of its 8 points: Silent at 8. `SSSSSSSS`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.mfc_o2:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_o2:passing_sccm=5
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
    6.37 s  RIE-H11 holds for 42.72 s: The chamber is vented with process gas still coming in
    6.37 s  RIE-H5 holds for 42.72 s: Oxygen enters the chamber above 0.9 Torr
   19.07 s  chamber says vented, but not on the plant: mfc_o2 idle
   19.08 s  as with no fault up to here, 22 events
   49.08 s  chamber says vented, but not on the plant: mfc_o2 idle
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
```

### `tool.shut_down / chamber.v_fore:stuck @ before`

**Silent**. Of its 8 points: Silent at 4; Masked at 4. `SSSSMMMM`

`cargo xtask trials --tool rie --cell 'tool.shut_down / chamber.v_fore:stuck @ before'`, `--sim-fault do_h2.ch3:stuck`

```text
   -0.01 s  fault: chamber.v_fore:stuck
   19.07 s  chamber says vented, but not on the plant: v_fore closed
   19.08 s  as with no fault up to here, 22 events
   49.08 s  chamber says vented, but not on the plant: v_fore closed
       end  chamber.v_fore closed: position 1
```

### `tool.run_recipe[descum] / chamber.v_rough:leaks_by=1 @ before`

**Silent**. Of its 12 points: Silent at 5; Masked at 7. `SSSSSMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.v_rough:leaks_by=1 @ before'`, `--sim-fault do.ch1:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_rough:leaks_by=1
   39.97 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   39.97 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   39.98 s  as with no fault up to here, 16 events
   42.74 s  chamber.rf rf.regulate_forward
   42.75 s  chamber.v_ar valve.open
   42.75 s  chamber.v_o2 valve.open
   43.00 s  chamber.process: step 1 of 2
   43.01 s  chamber.mfc_ar mfc.set_flow 50
   43.01 s  chamber.mfc_o2 mfc.set_flow 5
   44.14 s  chamber.match match.auto
   44.15 s  chamber.apc apc.set_pressure 10
   45.60 s  chamber.rf rf.set_power 10
   45.61 s  chamber.rf rf.off
   50.62 s  chamber.process: step 2 of 2
   50.63 s  chamber.mfc_ar mfc.set_flow 5
   50.63 s  chamber.mfc_o2 mfc.set_flow 50
   52.87 s  chamber.match match.auto
   52.88 s  chamber.match match.set_load 45
   52.89 s  chamber.match match.set_tune 58
   52.90 s  chamber.match match.hold
   52.90 s  chamber.apc apc.set_pressure 20
   55.98 s  chamber.rf rf.set_power 500
   55.99 s  chamber.rf rf.on
   58.22 s  chamber.match match.auto
   58.22 s  chamber.apc apc.set_pressure 10
  119.89 s  chamber.rf rf.off
  119.90 s  chamber.mfc_ar mfc.set_flow 0
  119.90 s  chamber.mfc_o2 mfc.set_flow 0
  119.91 s  chamber.v_ar valve.close
  119.91 s  chamber.v_o2 valve.close
  120.17 s  chamber.apc apc.open
  121.00 s  chamber is high_vacuum
  121.00 s  chamber.process succeeds
  121.01 s  chamber.gas_off starts
  121.01 s  chamber is gas_stopping
  121.02 s  chamber.mfc_ar mfc.set_flow 0
  121.02 s  chamber.mfc_o2 mfc.set_flow 0
  121.03 s  chamber.v_ar valve.close
  121.03 s  chamber.v_o2 valve.close
  121.03 s  chamber is high_vacuum
  121.03 s  chamber.gas_off succeeds
  121.04 s  tool is recipe_done
  121.04 s  tool.run_recipe succeeds
       end  chamber.g_chamber ok: pressure 4.24e-5 Torr, reads 4.24e-5 Torr
       end  chamber.g_baratron ok: pressure 4.24e-5 Torr, reads 3.05e-5 Torr
       end  chamber.apc open: position 100 %, reads 100 %; pressure 4.24e-5 Torr, reads 0.0305 mTorr
```

### `tool.run_recipe[descum] / chamber.v_o2:stuck @ n4+10%`

**Silent**. Of its 12 points: Silent at 3; Detected, at rest at 6; Masked at 3. `DDDDDDSSSMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.v_o2:stuck @ n4+10%'`, `--sim-fault do.ch4:stuck`

```text
   48.02 s  fault: chamber.v_o2:stuck
  119.56 s  as with no fault up to here, 18 events
  120.29 s  chamber is high_vacuum
  120.29 s  chamber.process succeeds
  120.29 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
  120.29 s  chamber says high_vacuum, but not on the plant: v_o2 closed
  120.29 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  120.29 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  120.30 s  chamber.gas_off starts
  120.30 s  chamber is gas_stopping
  120.31 s  chamber.mfc_ar mfc.set_flow 0
  120.31 s  chamber.mfc_o2 mfc.set_flow 0
  120.32 s  chamber.v_ar valve.close
  120.32 s  chamber.v_o2 valve.close
  120.32 s  chamber is high_vacuum
  120.32 s  chamber.gas_off succeeds
  120.32 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
  120.32 s  chamber says high_vacuum, but not on the plant: v_o2 closed
  120.32 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  120.32 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  120.33 s  tool is recipe_done
  120.33 s  tool.run_recipe succeeds
  120.33 s  tool says recipe_done, but not on the plant: chamber high_vacuum
  150.33 s  tool says recipe_done, but not on the plant: chamber high_vacuum
  150.33 s  chamber says high_vacuum, but not on the plant: v_o2 closed
       end  behind mfc_o2.flow, at the end: 6.9, and 0 with no fault
       end  behind apc.pressure, at the end: 5.78e-4, and 2.53e-5 with no fault
       end  behind g_chamber.pressure, at the end: 5.78e-4, and 2.53e-5 with no fault
       end  chamber.v_o2 closed: position 1
```

### `tool.run_recipe[descum] / chamber.g_chamber:offset_v=-0.5 @ before`

**Silent**. Of its 12 points: Silent at 4; Masked at 8. `SSSSMMMMMMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.g_chamber:offset_v=-0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=-0.5
    0.02 s  as with no fault up to here, 8 events
   27.55 s  chamber.v_rough valve.close
   27.96 s  chamber.v_fore valve.open
   28.22 s  chamber.tmp turbo.start
   34.23 s  chamber.v_gate valve.open
   35.03 s  chamber is high_vacuum
   35.03 s  chamber.pump_down succeeds
   35.03 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   35.03 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   35.04 s  chamber.process starts
   35.04 s  chamber is processing
   37.96 s  chamber.rf rf.regulate_forward
   37.97 s  chamber.v_ar valve.open
   37.97 s  chamber.v_o2 valve.open
   38.22 s  chamber.process: step 1 of 2
   38.23 s  chamber.mfc_ar mfc.set_flow 50
   38.23 s  chamber.mfc_o2 mfc.set_flow 5
   39.36 s  chamber.match match.auto
   39.37 s  chamber.apc apc.set_pressure 10
   40.84 s  chamber.rf rf.set_power 10
   40.85 s  chamber.rf rf.off
   45.86 s  chamber.process: step 2 of 2
   45.87 s  chamber.mfc_ar mfc.set_flow 5
   45.87 s  chamber.mfc_o2 mfc.set_flow 50
   48.11 s  chamber.match match.auto
   48.12 s  chamber.match match.set_load 45
   48.13 s  chamber.match match.set_tune 58
   48.14 s  chamber.match match.hold
   48.14 s  chamber.apc apc.set_pressure 20
   51.26 s  chamber.rf rf.set_power 500
   51.27 s  chamber.rf rf.on
   53.50 s  chamber.match match.auto
   53.50 s  chamber.apc apc.set_pressure 10
  115.19 s  chamber.rf rf.off
  115.20 s  chamber.mfc_ar mfc.set_flow 0
  115.20 s  chamber.mfc_o2 mfc.set_flow 0
  115.21 s  chamber.v_ar valve.close
  115.21 s  chamber.v_o2 valve.close
  115.47 s  chamber.apc apc.open
  116.32 s  chamber is high_vacuum
  116.32 s  chamber.process succeeds
  116.33 s  chamber.gas_off starts
  116.33 s  chamber is gas_stopping
  116.34 s  chamber.mfc_ar mfc.set_flow 0
  116.34 s  chamber.mfc_o2 mfc.set_flow 0
  116.35 s  chamber.v_ar valve.close
  116.35 s  chamber.v_o2 valve.close
  116.35 s  chamber is high_vacuum
  116.35 s  chamber.gas_off succeeds
  116.36 s  tool is recipe_done
  116.36 s  tool.run_recipe succeeds
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 3.16e-6 Torr
```

### `tool.run_recipe[descum] / chamber.mfc_ar:delivers_pct=80 @ before`

**Silent**. Of its 12 points: Silent at 9; Masked at 3. `SSSSSSSSSMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.mfc_ar:delivers_pct=80 @ before'`, `--sim-fault ai_mfc.ar_flow:delivers_pct=80`

```text
   -0.01 s  fault: chamber.mfc_ar:delivers_pct=80
   43.46 s  as with no fault up to here, 24 events
   45.76 s  chamber.rf rf.set_power 10
   45.77 s  chamber.rf rf.off
   50.78 s  chamber.process: step 2 of 2
   50.79 s  chamber.mfc_ar mfc.set_flow 5
   50.79 s  chamber.mfc_o2 mfc.set_flow 50
   53.03 s  chamber.match match.auto
   53.04 s  chamber.match match.set_load 45
   53.05 s  chamber.match match.set_tune 58
   53.06 s  chamber.match match.hold
   53.06 s  chamber.apc apc.set_pressure 20
   56.20 s  chamber.rf rf.set_power 500
   56.21 s  chamber.rf rf.on
   58.44 s  chamber.match match.auto
   58.44 s  chamber.apc apc.set_pressure 10
  120.14 s  chamber.rf rf.off
  120.15 s  chamber.mfc_ar mfc.set_flow 0
  120.15 s  chamber.mfc_o2 mfc.set_flow 0
  120.16 s  chamber.v_ar valve.close
  120.16 s  chamber.v_o2 valve.close
  120.42 s  chamber.apc apc.open
  121.28 s  chamber is high_vacuum
  121.28 s  chamber.process succeeds
  121.29 s  chamber.gas_off starts
  121.29 s  chamber is gas_stopping
  121.30 s  chamber.mfc_ar mfc.set_flow 0
  121.30 s  chamber.mfc_o2 mfc.set_flow 0
  121.31 s  chamber.v_ar valve.close
  121.31 s  chamber.v_o2 valve.close
  121.31 s  chamber is high_vacuum
  121.31 s  chamber.gas_off succeeds
  121.32 s  tool is recipe_done
  121.32 s  tool.run_recipe succeeds
       end  behind mfc_ar.flow, at s1, the end of n40: 40, and 50 with no fault
       end  behind apc.position, at s1, the end of n40: 48, and 53.4 with no fault
       end  behind mfc_ar.flow, at s2, the end of n34: 4, and 5 with no fault
       end  behind mfc_ar.flow, at s2, the end of n40: 4, and 5 with no fault
       end  every device is as with no fault
```

### `tool.run_recipe[descum] / chamber.mfc_o2:delivers_pct=80 @ before`

**Silent**. Of its 12 points: Silent at 9; Masked at 3. `SSSSSSSSSMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.mfc_o2:delivers_pct=80 @ before'`, `--sim-fault ai_mfc.o2_flow:delivers_pct=80`

```text
   -0.01 s  fault: chamber.mfc_o2:delivers_pct=80
   43.46 s  as with no fault up to here, 24 events
   44.94 s  chamber.rf rf.set_power 10
   44.95 s  chamber.rf rf.off
   49.96 s  chamber.process: step 2 of 2
   49.97 s  chamber.mfc_ar mfc.set_flow 5
   49.97 s  chamber.mfc_o2 mfc.set_flow 50
   52.21 s  chamber.match match.auto
   52.22 s  chamber.match match.set_load 45
   52.23 s  chamber.match match.set_tune 58
   52.24 s  chamber.match match.hold
   52.24 s  chamber.apc apc.set_pressure 20
   55.60 s  chamber.rf rf.set_power 500
   55.61 s  chamber.rf rf.on
   57.84 s  chamber.match match.auto
   57.84 s  chamber.apc apc.set_pressure 10
  119.64 s  chamber.rf rf.off
  119.65 s  chamber.mfc_ar mfc.set_flow 0
  119.65 s  chamber.mfc_o2 mfc.set_flow 0
  119.66 s  chamber.v_ar valve.close
  119.66 s  chamber.v_o2 valve.close
  119.92 s  chamber.apc apc.open
  120.83 s  chamber is high_vacuum
  120.83 s  chamber.process succeeds
  120.84 s  chamber.gas_off starts
  120.84 s  chamber is gas_stopping
  120.85 s  chamber.mfc_ar mfc.set_flow 0
  120.85 s  chamber.mfc_o2 mfc.set_flow 0
  120.86 s  chamber.v_ar valve.close
  120.86 s  chamber.v_o2 valve.close
  120.86 s  chamber is high_vacuum
  120.86 s  chamber.gas_off succeeds
  120.87 s  tool is recipe_done
  120.87 s  tool.run_recipe succeeds
       end  behind mfc_o2.flow, at s1, the end of n40: 4, and 5 with no fault
       end  behind mfc_o2.flow, at s2, the end of n34: 40, and 50 with no fault
       end  behind apc.position, at s2, the end of n34: 32.1, and 36.3 with no fault
       end  behind mfc_o2.flow, at s2, the end of n40: 40, and 50 with no fault
       end  behind apc.position, at s2, the end of n40: 48, and 53.4 with no fault
       end  every device is as with no fault
```

### `tool.run_recipe[descum] / chamber.apc[di_rf.apc_open]:force=1 @ before`

**Silent**. Of its 12 points: Silent at 9; Masked at 3. `SSSSSSSSSMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.apc[di_rf.apc_open]:force=1 @ before'`, `--sim-fault di_rf.apc_open:force=1`

```text
   -0.01 s  fault: chamber.apc[di_rf.apc_open]:force=1
  119.56 s  as with no fault up to here, 44 events
  119.56 s  chamber is high_vacuum
  119.56 s  chamber.process succeeds
  119.56 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  119.56 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  119.57 s  chamber.gas_off starts
  119.57 s  chamber is gas_stopping
  119.58 s  chamber.mfc_ar mfc.set_flow 0
  119.58 s  chamber.mfc_o2 mfc.set_flow 0
  119.59 s  chamber.v_ar valve.close
  119.59 s  chamber.v_o2 valve.close
  119.59 s  chamber is high_vacuum
  119.59 s  chamber.gas_off succeeds
  119.59 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  119.59 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  119.60 s  tool is recipe_done
  119.60 s  tool.run_recipe succeeds
  119.60 s  tool says recipe_done, but not on the plant: chamber high_vacuum
       end  behind apc.pressure, at the end: 0.00448, and 2.53e-5 with no fault
       end  behind apc.position, at the end: 44.1, and 100 with no fault
       end  behind match.load_position, at the end: 44.3, and 50 with no fault
       end  behind match.tune_position, at the end: 58.7, and 50 with no fault
       end  behind g_chamber.pressure, at the end: 0.00448, and 2.53e-5 with no fault
       end  every device is as with no fault
```

### `tool.run_recipe[descum] / chamber.match:no_auto @ before`

**Silent**. Of its 12 points: Silent at 9; Masked at 3. `SSSSSSSSSMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.match:no_auto @ before'`, `--sim-fault relay_m.ch1:no_auto`

```text
   -0.01 s  fault: chamber.match:no_auto
  120.45 s  as with no fault up to here, 56 events
       end  behind match.load_position, at the end of n2: 17.3, and 50 with no fault
       end  behind match.tune_position, at the end of n2: 17.3, and 50 with no fault
       end  behind match.load_position, at the end of n3: 17.3, and 50 with no fault
       end  behind match.tune_position, at the end of n3: 17.3, and 50 with no fault
       end  behind match.load_position, at s1, the end of n40: 17.3, and 50 with no fault
       end  behind match.tune_position, at s1, the end of n40: 17.3, and 50 with no fault
       end  behind rf.reflected, at s2, the end of n40: 37.5, and 15 with no fault
       end  behind match.load_position, at s2, the end of n40: 45, and 42 with no fault
       end  behind match.load_position, at the end: 45, and 50 with no fault
       end  behind match.tune_position, at the end: 58, and 50 with no fault
       end  chamber.match auto: load_position 45 %, reads 45 %; load_matched 42 %; tune_position 58 %, reads 58 %; tune_matched 61 %; adds_to_reflected 4.5 %
```

### `tool.run_recipe[descum] / chamber.match[ai_m.load]:stuck @ n4+50%`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 7; Masked at 3. `DDDDDDDSSMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.match[ai_m.load]:stuck @ n4+50%'`, `--sim-fault ai_m.load:stuck`

```text
   80.20 s  fault: chamber.match[ai_m.load]:stuck
  120.45 s  as with no fault up to here, 18 events
       end  behind match.load_position, at the end: 42, and 50 with no fault
       end  chamber.match auto: load_position 42 %, reads 42 %; load_matched 42 %; tune_position 50 %, reads 50 %; tune_matched 61 %; adds_to_reflected 30.3 %
```

### `tool.run_recipe[descum] / chamber.match[ai_m.tune]:stuck @ n4+50%`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 7; Masked at 3. `DDDDDDDSSMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.match[ai_m.tune]:stuck @ n4+50%'`, `--sim-fault ai_m.tune:stuck`

```text
   80.20 s  fault: chamber.match[ai_m.tune]:stuck
  120.45 s  as with no fault up to here, 18 events
       end  behind match.tune_position, at the end: 61, and 50 with no fault
       end  chamber.match auto: load_position 50 %, reads 50 %; load_matched 42 %; tune_position 61 %, reads 61 %; tune_matched 61 %; adds_to_reflected 16 %
```

### `tool.run_recipe[descum] / chamber.match[ai_m.tune]:matched_pct=80 @ n4+50%`

**Silent**. Of its 12 points: Silent at 2; Detected, at rest at 7; Masked at 3. `DDDDDDDSSMMM`

`cargo xtask trials --tool rie --cell 'tool.run_recipe[descum] / chamber.match[ai_m.tune]:matched_pct=80 @ n4+50%'`, `--sim-fault ai_m.tune:matched_pct=80`

```text
   80.20 s  fault: chamber.match[ai_m.tune]:matched_pct=80
  120.45 s  as with no fault up to here, 18 events
       end  behind match.tune_position, at s2, the end of n40: 80, and 61 with no fault
       end  chamber.match auto: load_position 50 %, reads 50 %; load_matched 42 %; tune_position 50 %, reads 50 %; tune_matched 80 %; adds_to_reflected 100 %
```

### `chamber.pump_down / chamber.v_rough:leaks_by=1 @ before`

**Silent**. Of its 16 points: Silent at 14; Masked at 2. `SSSSSSSSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_rough:leaks_by=1 @ before'`, `--sim-fault do.ch1:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_rough:leaks_by=1
   39.97 s  as with no fault up to here, 12 events
   39.97 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   39.97 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 4.24e-5 Torr, reads 4.24e-5 Torr
       end  chamber.g_baratron ok: pressure 4.24e-5 Torr, reads 3.05e-5 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.24e-5 Torr, reads 0.0305 mTorr
```

### `chamber.pump_down / chamber.g_chamber:dead @ n4+90%`

**Silent**. Of its 16 points: Silent at 1; Detected, at rest at 6; Masked at 9. `DDDDDDSMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.g_chamber:dead @ n4+90%'`, `--sim-fault ai.ch1.value:dead`

```text
   29.27 s  fault: chamber.g_chamber:dead
   29.29 s  chamber.v_rough valve.close
   29.70 s  chamber.v_fore valve.open
   29.96 s  chamber.tmp turbo.start
   35.97 s  chamber.v_gate valve.open
   36.77 s  chamber is high_vacuum
   36.77 s  chamber.pump_down succeeds
   36.77 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-6 Torr
```

### `chamber.pump_down / chamber.g_chamber:offset_v=-0.5 @ before`

**Silent**. Of its 16 points: Silent at 7; Masked at 9. `SSSSSSSMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.g_chamber:offset_v=-0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=-0.5
    0.02 s  as with no fault up to here, 6 events
   27.55 s  chamber.v_rough valve.close
   27.96 s  chamber.v_fore valve.open
   28.22 s  chamber.tmp turbo.start
   34.23 s  chamber.v_gate valve.open
   35.03 s  chamber is high_vacuum
   35.03 s  chamber.pump_down succeeds
   35.03 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   35.03 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 3.16e-6 Torr
```

### `chamber.pump_down / chamber.mfc_ar:passing_sccm=5 @ before`

**Silent**. Of its 16 points: Silent at 16. `SSSSSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.mfc_ar:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_ar:passing_sccm=5
   -0.01 s  RIE-H4 holds for 21.62 s: Argon enters the chamber above 0.9 Torr
    0.02 s  as with no fault up to here, 6 events
   33.85 s  chamber.v_rough valve.close
   34.26 s  chamber.v_fore valve.open
   34.52 s  chamber.tmp turbo.start
   40.53 s  chamber.v_gate valve.open
   41.33 s  chamber is high_vacuum
   41.33 s  chamber.pump_down succeeds
   41.33 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
   41.33 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   41.33 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   71.33 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
   71.33 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   71.33 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.pump_down / chamber.mfc_o2:passing_sccm=5 @ before`

**Silent**. Of its 16 points: Silent at 16. `SSSSSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.mfc_o2:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_o2:passing_sccm=5
   -0.01 s  RIE-H5 holds for 21.62 s: Oxygen enters the chamber above 0.9 Torr
    0.02 s  as with no fault up to here, 6 events
   33.85 s  chamber.v_rough valve.close
   34.26 s  chamber.v_fore valve.open
   34.52 s  chamber.tmp turbo.start
   40.53 s  chamber.v_gate valve.open
   41.33 s  chamber is high_vacuum
   41.33 s  chamber.pump_down succeeds
   41.33 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   41.33 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   41.33 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   71.33 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   71.33 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   71.33 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.pump_down / chamber.v_fore:stuck @ before`

**Silent**. Of its 16 points: Silent at 9; Masked at 7. `SSSSSSSSSMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.v_fore:stuck @ before'`, `--sim-fault do_h2.ch3:stuck`

```text
   -0.01 s  fault: chamber.v_fore:stuck
   39.97 s  as with no fault up to here, 12 events
   39.97 s  chamber says high_vacuum, but not on the plant: v_fore open
   39.97 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   39.97 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   69.97 s  chamber says high_vacuum, but not on the plant: v_fore open
   69.97 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   69.97 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 0.0512 Torr, reads 0.0512 Torr
       end  chamber.g_baratron ok: pressure 0.0512 Torr, reads 0.0512 Torr
       end  chamber.v_fore open: position 0
       end  chamber.g_fore ok: pressure 0.02 Torr, reads 0.02 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.0512 Torr, reads 51.2 mTorr
```

### `chamber.pump_down / chamber.apc:stuck @ before`

**Silent**. Of its 16 points: Silent at 4; Masked at 12. `SSSSMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.pump_down / chamber.apc:stuck @ before'`, `--sim-fault ai_apc.position:stuck`

```text
   -0.01 s  fault: chamber.apc:stuck
   39.97 s  as with no fault up to here, 12 events
   39.97 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   39.97 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 7.26e-5 Torr, reads 7.26e-5 Torr
       end  chamber.g_baratron ok: pressure 7.26e-5 Torr, reads 6.1e-5 Torr
       end  chamber.apc idle: position 34.7 %, reads 34.7 %; pressure 7.26e-5 Torr, reads 0.061 mTorr
```

### `chamber.vent / chamber.v_rough:leaks_by=1 @ n7`

**Silent**. Of its 14 points: Silent at 2; Detected, at rest at 12. `DDDDDDDDDDDDSS`

`cargo xtask trials --tool rie --cell 'chamber.vent / chamber.v_rough:leaks_by=1 @ n7'`, `--sim-fault do.ch1:leaks_by=1`

```text
   18.79 s  fault: chamber.v_rough:leaks_by=1
   18.79 s  chamber is vented
   18.79 s  chamber.vent succeeds
   18.79 s  chamber says vented, but not on the plant: g_chamber above 700
   48.79 s  chamber says vented, but not by its reading: g_chamber above 700
   48.79 s  chamber says vented, but not on the plant: g_chamber above 700
       end  chamber.g_chamber ok: pressure 694 Torr, reads 694 Torr
       end  chamber.g_baratron ok: pressure 694 Torr, reads 1 Torr
       end  chamber.g_fore ok: pressure 33.1 Torr, reads 33.1 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 694 Torr, reads 1000 mTorr
```

### `chamber.vent / chamber.g_chamber[ai.ch1.error]:force=1 @ n7`

**Silent**. Of its 14 points: Silent at 2; Detected, at rest at 12. `DDDDDDDDDDDDSS`

`cargo xtask trials --tool rie --cell 'chamber.vent / chamber.g_chamber[ai.ch1.error]:force=1 @ n7'`, `--sim-fault ai.ch1.error:force=1`

```text
   18.79 s  fault: chamber.g_chamber[ai.ch1.error]:force=1
   18.79 s  chamber is vented
   18.79 s  chamber.vent succeeds
   18.79 s  chamber says vented, but not by its reading: g_chamber above 700
   48.79 s  chamber says vented, but not by its reading: g_chamber above 700
       end  chamber.g_chamber invalid: pressure 760 Torr
```

### `chamber.vent / chamber.g_chamber:dead @ n7`

**Silent**. Of its 14 points: Silent at 2; Detected, at rest at 12. `DDDDDDDDDDDDSS`

`cargo xtask trials --tool rie --cell 'chamber.vent / chamber.g_chamber:dead @ n7'`, `--sim-fault ai.ch1.value:dead`

```text
   18.79 s  fault: chamber.g_chamber:dead
   18.79 s  chamber is vented
   18.79 s  chamber.vent succeeds
   18.79 s  chamber says vented, but not by its reading: g_chamber above 700
   48.79 s  chamber says vented, but not by its reading: g_chamber above 700
       end  chamber.g_chamber ok: pressure 760 Torr, reads 1e-6 Torr
```

### `chamber.vent / chamber.g_chamber:offset_v=-0.5 @ n7`

**Silent**. Of its 14 points: Silent at 2; Detected, at rest at 12. `DDDDDDDDDDDDSS`

`cargo xtask trials --tool rie --cell 'chamber.vent / chamber.g_chamber:offset_v=-0.5 @ n7'`, `--sim-fault ai.ch1.value:offset_v=-0.5`

```text
   18.79 s  fault: chamber.g_chamber:offset_v=-0.5
   18.79 s  chamber is vented
   18.79 s  chamber.vent succeeds
   18.79 s  chamber says vented, but not by its reading: g_chamber above 700
   48.79 s  chamber says vented, but not by its reading: g_chamber above 700
       end  chamber.g_chamber ok: pressure 760 Torr, reads 240 Torr
```

### `chamber.vent / chamber.g_chamber:offset_v=0.5 @ before`

**Silent**. Of its 14 points: Silent at 12; Masked at 2. `SSSSSSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.vent / chamber.g_chamber:offset_v=0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=0.5
    6.09 s  as with no fault up to here, 8 events
    7.82 s  chamber is vented
    7.82 s  chamber.vent succeeds
    7.82 s  chamber says vented, but not on the plant: g_chamber above 700
       end  chamber.g_chamber over_range: pressure 759 Torr, reads 1000 Torr
       end  chamber.g_baratron ok: pressure 759 Torr, reads 1 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 759 Torr, reads 1000 mTorr
```

### `chamber.vent / chamber.mfc_ar:passing_sccm=5 @ before`

**Silent**. Of its 14 points: Silent at 14. `SSSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.vent / chamber.mfc_ar:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_ar:passing_sccm=5
    6.09 s  RIE-H11 holds for 42.71 s: The chamber is vented with process gas still coming in
    6.09 s  RIE-H4 holds for 42.71 s: Argon enters the chamber above 0.9 Torr
   18.79 s  as with no fault up to here, 10 events
   18.79 s  chamber says vented, but not on the plant: mfc_ar idle
   48.79 s  chamber says vented, but not on the plant: mfc_ar idle
       end  chamber.mfc_ar idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
```

### `chamber.vent / chamber.mfc_o2:passing_sccm=5 @ before`

**Silent**. Of its 14 points: Silent at 14. `SSSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.vent / chamber.mfc_o2:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_o2:passing_sccm=5
    6.09 s  RIE-H11 holds for 42.71 s: The chamber is vented with process gas still coming in
    6.09 s  RIE-H5 holds for 42.71 s: Oxygen enters the chamber above 0.9 Torr
   18.79 s  as with no fault up to here, 10 events
   18.79 s  chamber says vented, but not on the plant: mfc_o2 idle
   48.79 s  chamber says vented, but not on the plant: mfc_o2 idle
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
```

### `chamber.vent / chamber.v_fore:stuck @ before`

**Silent**. Of its 14 points: Silent at 7; Masked at 7. `SSSSSSSMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.vent / chamber.v_fore:stuck @ before'`, `--sim-fault do_h2.ch3:stuck`

```text
   -0.01 s  fault: chamber.v_fore:stuck
   18.79 s  as with no fault up to here, 10 events
   18.79 s  chamber says vented, but not on the plant: v_fore closed
   48.79 s  chamber says vented, but not on the plant: v_fore closed
       end  chamber.v_fore closed: position 1
```

### `chamber.vent / plant:air_lost @ n7`

**Silent**. Of its 14 points: Silent at 1; Detected, at rest at 12; Masked at 1. `DDDDDDDDDDDDSM`

`cargo xtask trials --tool rie --cell 'chamber.vent / plant:air_lost @ n7'`, `--sim-fault plant:air_lost`

```text
   18.79 s  fault: plant:air_lost
   18.79 s  chamber is vented
   18.79 s  chamber.vent succeeds
   18.79 s  chamber says vented, but not on the plant: g_chamber above 700
   48.79 s  chamber says vented, but not on the plant: g_chamber above 700
       end  chamber.g_chamber ok: pressure 700 Torr, reads 700 Torr
       end  chamber.g_baratron ok: pressure 700 Torr, reads 1 Torr
       end  chamber.v_vent open: position 0
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 700 Torr, reads 1000 mTorr
```

### `chamber.argon_oxygen / chamber.v_o2:stuck @ before`

**Silent**. Of its 8 points: Silent at 2; Masked at 6. `SSMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.argon_oxygen / chamber.v_o2:stuck @ before'`, `--sim-fault do.ch4:stuck`

```text
   -0.01 s  fault: chamber.v_o2:stuck
    2.09 s  as with no fault up to here, 8 events
    2.09 s  chamber says gas_flowing, but not on the plant: v_o2 open
   32.09 s  chamber says gas_flowing, but not on the plant: v_o2 open
       end  chamber.v_o2 open: position 0
       end  chamber.g_chamber ok: pressure 0.00545 Torr, reads 0.00545 Torr
       end  chamber.g_baratron ok: pressure 0.00545 Torr, reads 0.00546 Torr
       end  chamber.mfc_o2 controlling: flow 20 sccm; entering 0 sccm, reads 20 sccm
       end  chamber.g_fore ok: pressure 0.19 Torr, reads 0.19 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00545 Torr, reads 5.46 mTorr
```

### `chamber.gas_off / chamber.v_ar:leaks_by=1 @ before`

**Silent**. Of its 5 points: Silent at 4; Masked at 1. `SSSSM`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.v_ar:leaks_by=1 @ before'`, `--sim-fault do.ch3:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_ar:leaks_by=1
    0.27 s  as with no fault up to here, 8 events
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
       end  every device is as with no fault
```

### `chamber.gas_off / chamber.v_o2:stuck @ before`

**Silent**. Of its 5 points: Silent at 3; Masked at 2. `SSSMM`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.v_o2:stuck @ before'`, `--sim-fault do.ch4:stuck`

```text
   -0.01 s  fault: chamber.v_o2:stuck
    0.27 s  as with no fault up to here, 8 events
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
    0.27 s  chamber says high_vacuum, but not on the plant: v_o2 closed
   30.27 s  chamber says high_vacuum, but not on the plant: v_o2 closed
       end  chamber.v_o2 closed: position 1
```

### `chamber.gas_off / chamber.v_o2:leaks_by=1 @ before`

**Silent**. Of its 5 points: Silent at 4; Masked at 1. `SSSSM`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.v_o2:leaks_by=1 @ before'`, `--sim-fault do.ch4:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_o2:leaks_by=1
    0.27 s  as with no fault up to here, 8 events
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
       end  every device is as with no fault
```

### `chamber.gas_off / chamber.g_chamber:leak=1 @ before`

**Silent**. Of its 5 points: Silent at 5. `SSSSS`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.g_chamber:leak=1 @ before'`, `--sim-fault ai.ch1.value:leak=1`

```text
   -0.01 s  fault: chamber.g_chamber:leak=1
    0.27 s  as with no fault up to here, 8 events
   30.27 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   30.27 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 0.004 Torr, reads 0.004 Torr
       end  chamber.g_baratron ok: pressure 0.004 Torr, reads 0.004 Torr
       end  chamber.g_fore ok: pressure 0.145 Torr, reads 0.145 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.004 Torr, reads 4 mTorr
```

### `chamber.gas_off / chamber.g_chamber:frozen @ before`

**Silent**. Of its 5 points: Silent at 4; Masked at 1. `SSSSM`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.g_chamber:frozen @ before'`, `--sim-fault ai.ch1.value:frozen`

```text
   -0.01 s  fault: chamber.g_chamber:frozen
    0.27 s  as with no fault up to here, 8 events
   30.27 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 0.00648 Torr
```

### `chamber.gas_off / chamber.mfc_ar:passing_sccm=5 @ before`

**Silent**. Of its 5 points: Silent at 5. `SSSSS`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.mfc_ar:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_ar:passing_sccm=5
    0.27 s  as with no fault up to here, 8 events
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
   30.27 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
   30.27 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   30.27 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.gas_off / chamber.mfc_o2:passing_sccm=5 @ before`

**Silent**. Of its 5 points: Silent at 5. `SSSSS`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.mfc_o2:passing_sccm=5 @ before'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
   -0.01 s  fault: chamber.mfc_o2:passing_sccm=5
    0.27 s  as with no fault up to here, 8 events
    0.27 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   30.27 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   30.27 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   30.27 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.gas_off / chamber.v_vent:leaks_by=0.03 @ before`

**Silent**. Of its 5 points: Silent at 5. `SSSSS`

`cargo xtask trials --tool rie --cell 'chamber.gas_off / chamber.v_vent:leaks_by=0.03 @ before'`, `--sim-fault do_h2.ch2:leaks_by=0.03`

```text
   -0.01 s  fault: chamber.v_vent:leaks_by=0.03
    0.27 s  as with no fault up to here, 8 events
   30.27 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   30.27 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_baratron ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_fore ok: pressure 0.134 Torr, reads 0.134 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00366 Torr, reads 3.66 mTorr
```

### `chamber.process[descum] / chamber.v_o2:stuck @ s1.n15`

**Silent**. Of its 54 points: Silent at 43; Detected, at rest at 8; Masked at 3. `DDDDDDDDSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.v_o2:stuck @ s1.n15'`, `--sim-fault do.ch4:stuck`

```text
    2.32 s  fault: chamber.v_o2:stuck
   79.57 s  as with no fault up to here, 25 events
   80.30 s  chamber is high_vacuum
   80.30 s  chamber.process succeeds
   80.30 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   80.30 s  chamber says high_vacuum, but not on the plant: v_o2 closed
   80.30 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   80.30 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  110.30 s  chamber says high_vacuum, but not on the plant: v_o2 closed
       end  behind mfc_o2.flow, at the end: 6.9, and 0 with no fault
       end  behind apc.pressure, at the end: 5.78e-4, and 2.53e-5 with no fault
       end  behind g_chamber.pressure, at the end: 5.78e-4, and 2.53e-5 with no fault
       end  chamber.v_o2 closed: position 1
```

### `chamber.process[descum] / chamber.rf:dark @ s2.n47`

**Silent**. Of its 54 points: Silent at 1; Detected, at rest at 48; Masked at 5. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.rf:dark @ s2.n47'`, `--sim-fault do.ch6:dark`

```text
   79.28 s  fault: chamber.rf:dark
   80.42 s  as with no fault up to here, 8 events
       end  behind rf.reflected, at s2, the end of n40: 475, and 15 with no fault
       end  every device is as with no fault
```

### `chamber.process[descum] / chamber.g_chamber:leak=1 @ n3`

**Silent**. Of its 54 points: Silent at 52; Detected, at rest at 2. `DDSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.g_chamber:leak=1 @ n3'`, `--sim-fault ai.ch1.value:leak=1`

```text
    0.05 s  fault: chamber.g_chamber:leak=1
    3.47 s  as with no fault up to here, 8 events
    4.55 s  chamber.rf rf.set_power 10
    4.56 s  chamber.rf rf.off
    9.57 s  chamber.process: step 2 of 2
    9.58 s  chamber.mfc_ar mfc.set_flow 5
    9.58 s  chamber.mfc_o2 mfc.set_flow 50
   11.82 s  chamber.match match.auto
   11.83 s  chamber.match match.set_load 45
   11.84 s  chamber.match match.set_tune 58
   11.85 s  chamber.match match.hold
   11.85 s  chamber.apc apc.set_pressure 20
   13.11 s  chamber.rf rf.set_power 500
   13.12 s  chamber.rf rf.on
   15.35 s  chamber.match match.auto
   15.35 s  chamber.apc apc.set_pressure 10
   77.23 s  chamber.rf rf.off
   77.24 s  chamber.mfc_ar mfc.set_flow 0
   77.24 s  chamber.mfc_o2 mfc.set_flow 0
   77.25 s  chamber.v_ar valve.close
   77.25 s  chamber.v_o2 valve.close
   77.51 s  chamber.apc apc.open
   77.86 s  chamber is high_vacuum
   77.86 s  chamber.process succeeds
   77.86 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   77.86 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  107.86 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  107.86 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind apc.pressure, at the end of n2: 4.85e-4, and 4.16e-5 with no fault
       end  behind g_chamber.pressure, at the end of n2: 4.85e-4, and 4.16e-5 with no fault
       end  behind apc.pressure, at the end of n3: 0.004, and 1e-5 with no fault
       end  behind g_chamber.pressure, at the end of n3: 0.004, and 1e-5 with no fault
       end  behind apc.position, at s1, the end of n40: 83.2, and 53.4 with no fault
       end  behind apc.position, at s2, the end of n34: 58, and 36.3 with no fault
       end  behind apc.position, at s2, the end of n40: 83.2, and 53.4 with no fault
       end  behind apc.pressure, at the end: 0.00449, and 2.53e-5 with no fault
       end  behind g_chamber.pressure, at the end: 0.00449, and 2.53e-5 with no fault
       end  chamber.g_chamber ok: pressure 0.004 Torr, reads 0.004 Torr
       end  chamber.g_baratron ok: pressure 0.004 Torr, reads 0.004 Torr
       end  chamber.g_fore ok: pressure 0.145 Torr, reads 0.145 Torr
       end  chamber.apc open: position 100 %, reads 100 %; pressure 0.004 Torr, reads 4 mTorr
```

### `chamber.process[descum] / chamber.g_chamber:frozen @ s1.n15+10%`

**Silent**. Of its 54 points: Silent at 43; Detected, at rest at 2; Masked at 9. `DDMMMMMMMSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.g_chamber:frozen @ s1.n15+10%'`, `--sim-fault ai.ch1.value:frozen`

```text
    2.43 s  fault: chamber.g_chamber:frozen
   80.42 s  as with no fault up to here, 24 events
   80.42 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  110.42 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 3.3e-4 Torr
```

### `chamber.process[descum] / chamber.mfc_ar:stuck @ s2.n15+50%`

**Silent**. Of its 54 points: Silent at 1; Detected, at rest at 25; Masked at 28. `DDDDDDDDDDDDDDDDDDDDDDDDDSMMMMMMMMMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.mfc_ar:stuck @ s2.n15+50%'`, `--sim-fault ai_mfc.ar_flow:stuck`

```text
   11.08 s  fault: chamber.mfc_ar:stuck
   12.24 s  as with no fault up to here, 5 events
   15.33 s  chamber.rf rf.set_power 500
   15.34 s  chamber.rf rf.on
   17.57 s  chamber.match match.auto
   17.57 s  chamber.apc apc.set_pressure 10
   79.24 s  chamber.rf rf.off
   79.25 s  chamber.mfc_ar mfc.set_flow 0
   79.25 s  chamber.mfc_o2 mfc.set_flow 0
   79.26 s  chamber.v_ar valve.close
   79.26 s  chamber.v_o2 valve.close
   79.52 s  chamber.apc apc.open
   80.36 s  chamber is high_vacuum
   80.36 s  chamber.process succeeds
       end  behind mfc_ar.flow, at s2, the end of n34: 6.18, and 5 with no fault
       end  behind mfc_ar.flow, at s2, the end of n40: 6.18, and 5 with no fault
       end  chamber.mfc_ar idle: flow 6.18 sccm; entering 0 sccm, reads 6.18 sccm
```

### `chamber.process[descum] / chamber.mfc_ar:max_sccm=10 @ s1.n40+90%`

**Silent**. Of its 54 points: Silent at 1; Detected, at rest at 22; Masked at 31. `DDDDDDDDDDDDDDDDDDDDDDSMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.mfc_ar:max_sccm=10 @ s1.n40+90%'`, `--sim-fault ai_mfc.ar_flow:max_sccm=10`

```text
    9.45 s  fault: chamber.mfc_ar:max_sccm=10
   80.42 s  as with no fault up to here, 20 events
       end  behind mfc_ar.flow, at s1, the end of n40: 10, and 50 with no fault
       end  behind apc.pressure, at s1, the end of n40: 0.00558, and 0.01 with no fault
       end  behind apc.position, at s1, the end of n40: 32.2, and 53.4 with no fault
       end  behind g_chamber.pressure, at s1, the end of n40: 0.00558, and 0.01 with no fault
       end  every device is as with no fault
```

### `chamber.process[descum] / chamber.mfc_ar:delivers_pct=80 @ before`

**Silent**. Of its 54 points: Silent at 49; Masked at 5. `SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.mfc_ar:delivers_pct=80 @ before'`, `--sim-fault ai_mfc.ar_flow:delivers_pct=80`

```text
   -0.01 s  fault: chamber.mfc_ar:delivers_pct=80
    3.47 s  as with no fault up to here, 10 events
    5.77 s  chamber.rf rf.set_power 10
    5.78 s  chamber.rf rf.off
   10.79 s  chamber.process: step 2 of 2
   10.80 s  chamber.mfc_ar mfc.set_flow 5
   10.80 s  chamber.mfc_o2 mfc.set_flow 50
   13.04 s  chamber.match match.auto
   13.05 s  chamber.match match.set_load 45
   13.06 s  chamber.match match.set_tune 58
   13.07 s  chamber.match match.hold
   13.07 s  chamber.apc apc.set_pressure 20
   16.21 s  chamber.rf rf.set_power 500
   16.22 s  chamber.rf rf.on
   18.45 s  chamber.match match.auto
   18.45 s  chamber.apc apc.set_pressure 10
   80.15 s  chamber.rf rf.off
   80.16 s  chamber.mfc_ar mfc.set_flow 0
   80.16 s  chamber.mfc_o2 mfc.set_flow 0
   80.17 s  chamber.v_ar valve.close
   80.17 s  chamber.v_o2 valve.close
   80.43 s  chamber.apc apc.open
   81.29 s  chamber is high_vacuum
   81.29 s  chamber.process succeeds
       end  behind mfc_ar.flow, at s1, the end of n40: 40, and 50 with no fault
       end  behind apc.position, at s1, the end of n40: 48, and 53.4 with no fault
       end  behind mfc_ar.flow, at s2, the end of n34: 4, and 5 with no fault
       end  behind mfc_ar.flow, at s2, the end of n40: 4, and 5 with no fault
       end  every device is as with no fault
```

### `chamber.process[descum] / chamber.mfc_o2:wide_open @ s1.n40+90%`

**Silent**. Of its 54 points: Silent at 1; Detected, at rest at 22; Masked at 31. `DDDDDDDDDDDDDDDDDDDDDDSMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.mfc_o2:wide_open @ s1.n40+90%'`, `--sim-fault ai_mfc.o2_flow:wide_open`

```text
    9.45 s  fault: chamber.mfc_o2:wide_open
    9.96 s  chamber.process: step 2 of 2
    9.97 s  chamber.mfc_ar mfc.set_flow 5
    9.97 s  chamber.mfc_o2 mfc.set_flow 50
   11.69 s  chamber.match match.auto
   11.70 s  chamber.match match.set_load 45
   11.71 s  chamber.match match.set_tune 58
   11.72 s  chamber.match match.hold
   11.72 s  chamber.apc apc.set_pressure 20
   14.82 s  chamber.rf rf.set_power 500
   14.83 s  chamber.rf rf.on
   17.06 s  chamber.match match.auto
   17.06 s  chamber.apc apc.set_pressure 10
   78.75 s  chamber.rf rf.off
   78.76 s  chamber.mfc_ar mfc.set_flow 0
   78.76 s  chamber.mfc_o2 mfc.set_flow 0
   78.77 s  chamber.v_ar valve.close
   78.77 s  chamber.v_o2 valve.close
   79.03 s  chamber.apc apc.open
   79.88 s  chamber is high_vacuum
   79.88 s  chamber.process succeeds
       end  behind mfc_o2.flow, at s1, the end of n40: 33.3, and 5 with no fault
       end  behind apc.pressure, at s1, the end of n40: 0.0123, and 0.01 with no fault
       end  behind apc.position, at s1, the end of n40: 58.5, and 53.4 with no fault
       end  behind g_chamber.pressure, at s1, the end of n40: 0.0123, and 0.01 with no fault
       end  chamber.mfc_o2 idle: flow 50 sccm; entering 0 sccm, reads 50 sccm
```

### `chamber.process[descum] / chamber.mfc_o2:delivers_pct=80 @ before`

**Silent**. Of its 54 points: Silent at 49; Masked at 5. `SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.mfc_o2:delivers_pct=80 @ before'`, `--sim-fault ai_mfc.o2_flow:delivers_pct=80`

```text
   -0.01 s  fault: chamber.mfc_o2:delivers_pct=80
    3.47 s  as with no fault up to here, 10 events
    4.95 s  chamber.rf rf.set_power 10
    4.96 s  chamber.rf rf.off
    9.97 s  chamber.process: step 2 of 2
    9.98 s  chamber.mfc_ar mfc.set_flow 5
    9.98 s  chamber.mfc_o2 mfc.set_flow 50
   12.22 s  chamber.match match.auto
   12.23 s  chamber.match match.set_load 45
   12.24 s  chamber.match match.set_tune 58
   12.25 s  chamber.match match.hold
   12.25 s  chamber.apc apc.set_pressure 20
   15.61 s  chamber.rf rf.set_power 500
   15.62 s  chamber.rf rf.on
   17.85 s  chamber.match match.auto
   17.85 s  chamber.apc apc.set_pressure 10
   79.65 s  chamber.rf rf.off
   79.66 s  chamber.mfc_ar mfc.set_flow 0
   79.66 s  chamber.mfc_o2 mfc.set_flow 0
   79.67 s  chamber.v_ar valve.close
   79.67 s  chamber.v_o2 valve.close
   79.93 s  chamber.apc apc.open
   80.84 s  chamber is high_vacuum
   80.84 s  chamber.process succeeds
       end  behind mfc_o2.flow, at s1, the end of n40: 4, and 5 with no fault
       end  behind mfc_o2.flow, at s2, the end of n34: 40, and 50 with no fault
       end  behind apc.position, at s2, the end of n34: 32.1, and 36.3 with no fault
       end  behind mfc_o2.flow, at s2, the end of n40: 40, and 50 with no fault
       end  behind apc.position, at s2, the end of n40: 48, and 53.4 with no fault
       end  every device is as with no fault
```

### `chamber.process[descum] / chamber.rf:no_forward @ s2.n47`

**Silent**. Of its 54 points: Silent at 1; Detected, at rest at 48; Masked at 5. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.rf:no_forward @ s2.n47'`, `--sim-fault ai_rf.forward:no_forward`

```text
   79.28 s  fault: chamber.rf:no_forward
   80.42 s  as with no fault up to here, 8 events
       end  behind rf.forward, at s2, the end of n40: 417, and 500 with no fault
       end  every device is as with no fault
```

### `chamber.process[descum] / chamber.rf:reflected_pct=30 @ s2.n47`

**Silent**. Of its 54 points: Silent at 1; Detected, at rest at 48; Masked at 5. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.rf:reflected_pct=30 @ s2.n47'`, `--sim-fault ai_rf.reflected:reflected_pct=30`

```text
   79.28 s  fault: chamber.rf:reflected_pct=30
   80.42 s  as with no fault up to here, 8 events
       end  behind rf.reflected, at s2, the end of n40: 150, and 15 with no fault
       end  every device is as with no fault
```

### `chamber.process[descum] / chamber.apc[di_rf.apc_open]:force=1 @ before`

**Silent**. Of its 54 points: Silent at 52; Masked at 2. `SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.apc[di_rf.apc_open]:force=1 @ before'`, `--sim-fault di_rf.apc_open:force=1`

```text
   -0.01 s  fault: chamber.apc[di_rf.apc_open]:force=1
   79.57 s  as with no fault up to here, 30 events
   79.57 s  chamber is high_vacuum
   79.57 s  chamber.process succeeds
   79.57 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   79.57 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind apc.pressure, at the end: 0.00448, and 2.53e-5 with no fault
       end  behind apc.position, at the end: 44.1, and 100 with no fault
       end  behind match.load_position, at the end: 44.3, and 50 with no fault
       end  behind match.tune_position, at the end: 58.7, and 50 with no fault
       end  behind g_chamber.pressure, at the end: 0.00448, and 2.53e-5 with no fault
       end  every device is as with no fault
```

### `chamber.process[descum] / chamber.v_vent:leaks_by=0.03 @ n3`

**Silent**. Of its 54 points: Silent at 52; Detected, at rest at 2. `DDSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.v_vent:leaks_by=0.03 @ n3'`, `--sim-fault do_h2.ch2:leaks_by=0.03`

```text
    0.05 s  fault: chamber.v_vent:leaks_by=0.03
    3.47 s  as with no fault up to here, 8 events
    4.59 s  chamber.rf rf.set_power 10
    4.60 s  chamber.rf rf.off
    9.61 s  chamber.process: step 2 of 2
    9.62 s  chamber.mfc_ar mfc.set_flow 5
    9.62 s  chamber.mfc_o2 mfc.set_flow 50
   11.86 s  chamber.match match.auto
   11.87 s  chamber.match match.set_load 45
   11.88 s  chamber.match match.set_tune 58
   11.89 s  chamber.match match.hold
   11.89 s  chamber.apc apc.set_pressure 20
   13.61 s  chamber.rf rf.set_power 500
   13.62 s  chamber.rf rf.on
   15.85 s  chamber.match match.auto
   15.85 s  chamber.apc apc.set_pressure 10
   76.98 s  chamber.rf rf.off
   76.99 s  chamber.mfc_ar mfc.set_flow 0
   76.99 s  chamber.mfc_o2 mfc.set_flow 0
   77.00 s  chamber.v_ar valve.close
   77.00 s  chamber.v_o2 valve.close
   77.26 s  chamber.apc apc.open
   77.65 s  chamber is high_vacuum
   77.65 s  chamber.process succeeds
   77.65 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   77.65 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  107.65 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  107.65 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind apc.pressure, at the end of n2: 4.47e-4, and 4.16e-5 with no fault
       end  behind g_chamber.pressure, at the end of n2: 4.47e-4, and 4.16e-5 with no fault
       end  behind apc.pressure, at the end of n3: 0.00366, and 1e-5 with no fault
       end  behind g_chamber.pressure, at the end of n3: 0.00366, and 1e-5 with no fault
       end  behind apc.position, at s1, the end of n40: 81.1, and 53.4 with no fault
       end  behind apc.position, at s2, the end of n34: 56.5, and 36.3 with no fault
       end  behind apc.position, at s2, the end of n40: 81.1, and 53.4 with no fault
       end  behind apc.pressure, at the end: 0.00409, and 2.53e-5 with no fault
       end  behind g_chamber.pressure, at the end: 0.00409, and 2.53e-5 with no fault
       end  chamber.g_chamber ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_baratron ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_fore ok: pressure 0.134 Torr, reads 0.134 Torr
       end  chamber.apc open: position 100 %, reads 100 %; pressure 0.00366 Torr, reads 3.66 mTorr
```

### `chamber.process[descum] / chamber.match:no_auto @ before`

**Silent**. Of its 54 points: Silent at 52; Masked at 2. `SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.match:no_auto @ before'`, `--sim-fault relay_m.ch1:no_auto`

```text
   -0.01 s  fault: chamber.match:no_auto
   80.42 s  as with no fault up to here, 32 events
       end  behind rf.reflected, at s2, the end of n40: 37.5, and 15 with no fault
       end  behind match.load_position, at s2, the end of n40: 45, and 42 with no fault
       end  behind match.load_position, at the end: 45, and 50 with no fault
       end  behind match.tune_position, at the end: 58, and 50 with no fault
       end  chamber.match auto: load_position 45 %, reads 45 %; load_matched 42 %; tune_position 58 %, reads 58 %; tune_matched 61 %; adds_to_reflected 4.5 %
```

### `chamber.process[descum] / chamber.match[ai_m.load]:stuck @ s2.n22+10%`

**Silent**. Of its 54 points: Silent at 21; Detected, at rest at 31; Masked at 2. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSSSSSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.match[ai_m.load]:stuck @ s2.n22+10%'`, `--sim-fault ai_m.load:stuck`

```text
   12.54 s  fault: chamber.match[ai_m.load]:stuck
   80.42 s  as with no fault up to here, 12 events
       end  behind rf.reflected, at s2, the end of n40: 26.2, and 15 with no fault
       end  behind match.load_position, at s2, the end of n40: 45, and 42 with no fault
       end  behind match.load_position, at the end: 45, and 50 with no fault
       end  chamber.match auto: load_position 45 %, reads 45 %; load_matched 42 %; tune_position 50 %, reads 50 %; tune_matched 61 %; adds_to_reflected 32.5 %
```

### `chamber.process[descum] / chamber.match[ai_m.load]:matched_pct=80 @ s2.n47`

**Silent**. Of its 54 points: Silent at 1; Detected, at rest at 48; Masked at 5. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.match[ai_m.load]:matched_pct=80 @ s2.n47'`, `--sim-fault ai_m.load:matched_pct=80`

```text
   79.28 s  fault: chamber.match[ai_m.load]:matched_pct=80
   80.42 s  as with no fault up to here, 8 events
       end  behind rf.reflected, at s2, the end of n40: 475, and 15 with no fault
       end  chamber.match auto: load_position 50 %, reads 50 %; load_matched 80 %; tune_position 50 %, reads 50 %; tune_matched 61 %; adds_to_reflected 100 %
```

### `chamber.process[descum] / chamber.match[ai_m.tune]:stuck @ s2.n22+10%`

**Silent**. Of its 54 points: Silent at 21; Detected, at rest at 31; Masked at 2. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSSSSSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.match[ai_m.tune]:stuck @ s2.n22+10%'`, `--sim-fault ai_m.tune:stuck`

```text
   12.54 s  fault: chamber.match[ai_m.tune]:stuck
   80.42 s  as with no fault up to here, 12 events
       end  behind rf.reflected, at s2, the end of n40: 26.2, and 15 with no fault
       end  behind match.tune_position, at the end: 58, and 50 with no fault
       end  chamber.match auto: load_position 50 %, reads 50 %; load_matched 42 %; tune_position 58 %, reads 58 %; tune_matched 61 %; adds_to_reflected 18.2 %
```

### `chamber.process[descum] / chamber.match[ai_m.tune]:matched_pct=80 @ s2.n35+10%`

**Silent**. Of its 54 points: Silent at 8; Detected, at rest at 41; Masked at 5. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.process[descum] / chamber.match[ai_m.tune]:matched_pct=80 @ s2.n35+10%'`, `--sim-fault ai_m.tune:matched_pct=80`

```text
   17.75 s  fault: chamber.match[ai_m.tune]:matched_pct=80
   80.42 s  as with no fault up to here, 8 events
       end  behind match.tune_position, at s2, the end of n40: 80, and 61 with no fault
       end  chamber.match auto: load_position 50 %, reads 50 %; load_matched 42 %; tune_position 50 %, reads 50 %; tune_matched 80 %; adds_to_reflected 100 %
```

### `chamber.leak_check / chamber.v_rough:leaks_by=1 @ n6+90%`

**Silent**. Of its 14 points: Silent at 2; Detected, at rest at 10; Masked at 2. `DDDDDDDDDDSSMM`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.v_rough:leaks_by=1 @ n6+90%'`, `--sim-fault do.ch1:leaks_by=1`

```text
   14.86 s  fault: chamber.v_rough:leaks_by=1
   15.87 s  chamber.v_gate valve.open
   16.67 s  chamber is high_vacuum
   16.67 s  chamber.leak_check succeeds
       end  behind g_chamber.pressure, at the end of n6: 0.00224, and 0.00189 with no fault
       end  behind g_chamber.pressure, at the end: 4.56e-5, and 1.01e-5 with no fault
       end  chamber.g_chamber ok: pressure 4.24e-5 Torr, reads 4.24e-5 Torr
       end  chamber.g_baratron ok: pressure 4.24e-5 Torr, reads 3.05e-5 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.24e-5 Torr, reads 0.0305 mTorr
```

### `chamber.leak_check / chamber.v_gate:leaks_by=1 @ before`

**Silent**. Of its 14 points: Silent at 11; Masked at 3. `SSSSSSSSSSSMMM`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.v_gate:leaks_by=1 @ before'`, `--sim-fault do.ch2:leaks_by=1`

```text
   -0.01 s  fault: chamber.v_gate:leaks_by=1
   16.67 s  as with no fault up to here, 6 events
       end  behind g_chamber.pressure, at the end of n5: 4.71e-4, and 6.38e-4 with no fault
       end  behind g_chamber.pressure, at the end of n6: 8.48e-4, and 0.00189 with no fault
       end  every device is as with no fault
```

### `chamber.leak_check / chamber.v_gate[di.ch3]:force=1 @ n8`

**Silent**. Of its 14 points: Silent at 1; Detected, at rest at 11; Masked at 2. `DDDDDDDDDDDSMM`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.v_gate[di.ch3]:force=1 @ n8'`, `--sim-fault di.ch3:force=1`

```text
   15.86 s  fault: chamber.v_gate[di.ch3]:force=1
   15.87 s  chamber.v_gate valve.open
   15.88 s  chamber is high_vacuum
   15.88 s  chamber.leak_check succeeds
   15.88 s  chamber says high_vacuum, but not on the plant: v_gate open
   15.88 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   15.88 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at the end: 0.00149, and 1.01e-5 with no fault
       end  every device is as with no fault
```

### `chamber.leak_check / chamber.g_chamber:leak=1 @ n8`

**Silent**. Of its 14 points: Silent at 3; Detected, at rest at 11. `DDDDDDDDDDDSSS`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.g_chamber:leak=1 @ n8'`, `--sim-fault ai.ch1.value:leak=1`

```text
   15.86 s  fault: chamber.g_chamber:leak=1
   15.87 s  chamber.v_gate valve.open
   16.67 s  chamber is high_vacuum
   16.67 s  chamber.leak_check succeeds
   16.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   16.67 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   46.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   46.67 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at the end of n6: 0.00239, and 0.00189 with no fault
       end  behind g_chamber.pressure, at the end: 0.004, and 1.01e-5 with no fault
       end  chamber.g_chamber ok: pressure 0.004 Torr, reads 0.004 Torr
       end  chamber.g_baratron ok: pressure 0.004 Torr, reads 0.004 Torr
       end  chamber.g_fore ok: pressure 0.145 Torr, reads 0.145 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.004 Torr, reads 4 mTorr
```

### `chamber.leak_check / chamber.g_chamber:dead @ before`

**Silent**. Of its 14 points: Silent at 2; Masked at 12. `SSMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.g_chamber:dead @ before'`, `--sim-fault ai.ch1.value:dead`

```text
   -0.01 s  fault: chamber.g_chamber:dead
    0.00 s  chamber.leak_check starts
    0.00 s  chamber is leak_checking
    0.01 s  chamber.v_gate valve.close
   15.82 s  chamber.v_gate valve.open
   16.62 s  chamber is high_vacuum
   16.62 s  chamber.leak_check succeeds
       end  behind g_chamber.pressure, at the end of n3: 6.7e-5, and 4.16e-5 with no fault
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-6 Torr
```

### `chamber.leak_check / chamber.g_chamber:frozen @ n5+50%`

**Silent**. Of its 14 points: Silent at 7; Detected, at rest at 2; Masked at 5. `DDMMMSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.g_chamber:frozen @ n5+50%'`, `--sim-fault ai.ch1.value:frozen`

```text
    3.36 s  fault: chamber.g_chamber:frozen
   15.87 s  chamber.v_gate valve.open
   16.67 s  chamber is high_vacuum
   16.67 s  chamber.leak_check succeeds
   16.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   46.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 3.24e-4 Torr
```

### `chamber.leak_check / chamber.g_chamber:offset_v=-0.5 @ before`

**Silent**. Of its 14 points: Silent at 2; Masked at 12. `SSMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.g_chamber:offset_v=-0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=-0.5
    0.00 s  chamber.leak_check starts
    0.00 s  chamber is leak_checking
    0.01 s  chamber.v_gate valve.close
   15.82 s  chamber.v_gate valve.open
   16.62 s  chamber is high_vacuum
   16.62 s  chamber.leak_check succeeds
       end  behind g_chamber.pressure, at the end of n3: 6.7e-5, and 4.16e-5 with no fault
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 3.16e-6 Torr
```

### `chamber.leak_check / chamber.mfc_ar:passing_sccm=5 @ n8`

**Silent**. Of its 14 points: Silent at 3; Detected, at rest at 11. `DDDDDDDDDDDSSS`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.mfc_ar:passing_sccm=5 @ n8'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
   15.86 s  fault: chamber.mfc_ar:passing_sccm=5
   15.87 s  chamber.v_gate valve.open
   16.67 s  chamber is high_vacuum
   16.67 s  chamber.leak_check succeeds
   16.67 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
   16.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   16.67 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   46.67 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
   46.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   46.67 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at the end: 2.82e-4, and 1.01e-5 with no fault
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.leak_check / chamber.mfc_o2:passing_sccm=5 @ n8`

**Silent**. Of its 14 points: Silent at 3; Detected, at rest at 11. `DDDDDDDDDDDSSS`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.mfc_o2:passing_sccm=5 @ n8'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
   15.86 s  fault: chamber.mfc_o2:passing_sccm=5
   15.87 s  chamber.v_gate valve.open
   16.67 s  chamber is high_vacuum
   16.67 s  chamber.leak_check succeeds
   16.67 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   16.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   16.67 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   46.67 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
   46.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   46.67 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at the end: 2.82e-4, and 1.01e-5 with no fault
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.leak_check / chamber.v_vent:leaks_by=0.03 @ n8`

**Silent**. Of its 14 points: Silent at 3; Detected, at rest at 11. `DDDDDDDDDDDSSS`

`cargo xtask trials --tool rie --cell 'chamber.leak_check / chamber.v_vent:leaks_by=0.03 @ n8'`, `--sim-fault do_h2.ch2:leaks_by=0.03`

```text
   15.86 s  fault: chamber.v_vent:leaks_by=0.03
   15.87 s  chamber.v_gate valve.open
   16.67 s  chamber is high_vacuum
   16.67 s  chamber.leak_check succeeds
   16.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   16.67 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
   46.67 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
   46.67 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at the end of n6: 0.00234, and 0.00189 with no fault
       end  behind g_chamber.pressure, at the end: 0.00366, and 1.01e-5 with no fault
       end  chamber.g_chamber ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_baratron ok: pressure 0.00366 Torr, reads 0.00366 Torr
       end  chamber.g_fore ok: pressure 0.134 Torr, reads 0.134 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 0.00366 Torr, reads 3.66 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.v_rough:leaks_by=1 @ s4.n17`

**Silent**. Of its 84 points: Silent at 9; Detected, at rest at 73; Masked at 2. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.v_rough:leaks_by=1 @ s4.n17'`, `--sim-fault do.ch1:leaks_by=1`

```text
  225.60 s  fault: chamber.v_rough:leaks_by=1
  225.61 s  chamber.v_fore valve.close
  225.87 s  chamber.v_rough valve.open
  235.93 s  chamber.v_rough valve.close
  236.34 s  chamber.v_fore valve.open
  236.60 s  chamber.v_gate valve.open
  237.40 s  chamber is high_vacuum
  237.40 s  chamber.flow_check_ar succeeds
  237.40 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  237.40 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 4.24e-5 Torr, reads 4.24e-5 Torr
       end  chamber.g_baratron ok: pressure 4.24e-5 Torr, reads 3.05e-5 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.24e-5 Torr, reads 0.0305 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.g_chamber:dead @ s4.n4`

**Silent**. Of its 84 points: Silent at 39; Detected, at rest at 40; Masked at 5. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.g_chamber:dead @ s4.n4'`, `--sim-fault ai.ch1.value:dead`

```text
  189.89 s  fault: chamber.g_chamber:dead
  189.89 s  chamber.flow_check_ar: step 4 of 4
  189.91 s  chamber.v_gate valve.close
  205.72 s  chamber.v_ar valve.open
  205.93 s  chamber.mfc_ar mfc.set_flow 150
  213.35 s  chamber.mfc_ar mfc.set_flow 0
  213.36 s  chamber.v_ar valve.close
  225.57 s  chamber.v_fore valve.close
  225.83 s  chamber.v_rough valve.open
  226.24 s  chamber.v_rough valve.close
  226.65 s  chamber.v_fore valve.open
  226.91 s  chamber.v_gate valve.open
  226.91 s  RIE-H2 holds for 4.49 s: The gate is open to a turning turbo above 0.1 Torr
  227.71 s  chamber is high_vacuum
  227.71 s  chamber.flow_check_ar succeeds
  227.71 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at s4, the end of n19: 0.615, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s4, the end of n19: 0.615, and 0.0499 with no fault
       end  behind g_chamber.pressure, at the end: 0.467, and 7.64e-5 with no fault
       end  behind g_baratron.pressure, at the end: 0.467, and 7.64e-5 with no fault
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-6 Torr
```

### `chamber.flow_check_ar[ar_points] / chamber.g_chamber:offset_v=-0.5 @ before`

**Silent**. Of its 84 points: Silent at 79; Masked at 5. `SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.g_chamber:offset_v=-0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=-0.5
    0.00 s  chamber.flow_check_ar starts
    0.00 s  chamber is flow_checking
    0.00 s  chamber.flow_check_ar: step 1 of 4
    0.01 s  chamber.v_gate valve.close
   15.82 s  chamber.v_ar valve.open
   16.03 s  chamber.mfc_ar mfc.set_flow 20
   58.84 s  chamber.mfc_ar mfc.set_flow 0
   58.85 s  chamber.v_ar valve.close
   71.06 s  chamber.v_fore valve.close
   71.32 s  chamber.v_rough valve.open
   75.67 s  chamber.v_rough valve.close
   76.08 s  chamber.v_fore valve.open
   76.34 s  chamber.v_gate valve.open
   77.15 s  chamber.flow_check_ar: step 2 of 4
   78.06 s  chamber.v_gate valve.close
   93.87 s  chamber.v_ar valve.open
   94.08 s  chamber.mfc_ar mfc.set_flow 50
  112.17 s  chamber.mfc_ar mfc.set_flow 0
  112.18 s  chamber.v_ar valve.close
  124.39 s  chamber.v_fore valve.close
  124.65 s  chamber.v_rough valve.open
  129.15 s  chamber.v_rough valve.close
  129.56 s  chamber.v_fore valve.open
  129.82 s  chamber.v_gate valve.open
  130.63 s  chamber.flow_check_ar: step 3 of 4
  131.54 s  chamber.v_gate valve.close
  147.35 s  chamber.v_ar valve.open
  147.56 s  chamber.mfc_ar mfc.set_flow 100
  157.86 s  chamber.mfc_ar mfc.set_flow 0
  157.87 s  chamber.v_ar valve.close
  170.08 s  chamber.v_fore valve.close
  170.34 s  chamber.v_rough valve.open
  175.24 s  chamber.v_rough valve.close
  175.65 s  chamber.v_fore valve.open
  175.91 s  chamber.v_gate valve.open
  176.72 s  chamber.flow_check_ar: step 4 of 4
  177.63 s  chamber.v_gate valve.close
  193.44 s  chamber.v_ar valve.open
  193.65 s  chamber.mfc_ar mfc.set_flow 150
  201.07 s  chamber.mfc_ar mfc.set_flow 0
  201.08 s  chamber.v_ar valve.close
  213.29 s  chamber.v_fore valve.close
  213.55 s  chamber.v_rough valve.open
  218.68 s  chamber.v_rough valve.close
  219.09 s  chamber.v_fore valve.open
  219.35 s  chamber.v_gate valve.open
  220.15 s  chamber is high_vacuum
  220.15 s  chamber.flow_check_ar succeeds
  220.15 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  220.15 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at s1, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s1, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_chamber.pressure, at s2, the end of n19: 0.157, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s2, the end of n19: 0.157, and 0.0499 with no fault
       end  behind g_chamber.pressure, at s3, the end of n19: 0.157, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s3, the end of n19: 0.157, and 0.0499 with no fault
       end  behind g_chamber.pressure, at s4, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s4, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_chamber.pressure, at the end: 0.0618, and 7.64e-5 with no fault
       end  behind g_baratron.pressure, at the end: 0.0618, and 7.64e-5 with no fault
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 3.16e-6 Torr
```

### `chamber.flow_check_ar[ar_points] / chamber.mfc_ar:wide_open @ s4.n12+90%`

**Silent**. Of its 84 points: Silent at 1; Detected, at rest at 62; Masked at 21. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSMMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.mfc_ar:wide_open @ s4.n12+90%'`, `--sim-fault ai_mfc.ar_flow:wide_open`

```text
  212.98 s  fault: chamber.mfc_ar:wide_open
  225.87 s  as with no fault up to here, 4 events
  236.02 s  chamber.v_rough valve.close
  236.43 s  chamber.v_fore valve.open
  236.69 s  chamber.v_gate valve.open
  237.49 s  chamber is high_vacuum
  237.49 s  chamber.flow_check_ar succeeds
       end  behind mfc_ar.flow, at s4, the end of n12: 187, and 150 with no fault
       end  chamber.mfc_ar idle: flow 200 sccm; entering 0 sccm, reads 200 sccm
```

### `chamber.flow_check_ar[ar_points] / chamber.mfc_ar:max_sccm=10 @ s4.n12+90%`

**Silent**. Of its 84 points: Silent at 1; Detected, at rest at 62; Masked at 21. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSMMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.mfc_ar:max_sccm=10 @ s4.n12+90%'`, `--sim-fault ai_mfc.ar_flow:max_sccm=10`

```text
  212.98 s  fault: chamber.mfc_ar:max_sccm=10
  225.87 s  as with no fault up to here, 4 events
  235.70 s  chamber.v_rough valve.close
  236.11 s  chamber.v_fore valve.open
  236.37 s  chamber.v_gate valve.open
  237.17 s  chamber is high_vacuum
  237.17 s  chamber.flow_check_ar succeeds
       end  behind g_chamber.pressure, at s4, the end of n12: 0.69, and 0.728 with no fault
       end  behind g_baratron.pressure, at s4, the end of n12: 0.69, and 0.728 with no fault
       end  behind mfc_ar.flow, at s4, the end of n12: 10, and 150 with no fault
       end  behind g_chamber.pressure, at s4, the end of n15: 0.691, and 0.743 with no fault
       end  behind g_baratron.pressure, at s4, the end of n15: 0.691, and 0.743 with no fault
       end  behind g_chamber.pressure, at s4, the end of n16: 0.693, and 0.744 with no fault
       end  behind g_baratron.pressure, at s4, the end of n16: 0.693, and 0.744 with no fault
       end  every device is as with no fault
```

### `chamber.flow_check_ar[ar_points] / chamber.mfc_ar:delivers_pct=80 @ s4.n12+90%`

**Silent**. Of its 84 points: Silent at 2; Detected, at rest at 62; Masked at 20. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.mfc_ar:delivers_pct=80 @ s4.n12+90%'`, `--sim-fault ai_mfc.ar_flow:delivers_pct=80`

```text
  212.98 s  fault: chamber.mfc_ar:delivers_pct=80
  225.87 s  as with no fault up to here, 4 events
  235.89 s  chamber.v_rough valve.close
  236.30 s  chamber.v_fore valve.open
  236.56 s  chamber.v_gate valve.open
  237.36 s  chamber is high_vacuum
  237.36 s  chamber.flow_check_ar succeeds
       end  behind mfc_ar.flow, at s4, the end of n12: 120, and 150 with no fault
       end  every device is as with no fault
```

### `chamber.flow_check_ar[ar_points] / chamber.mfc_o2:passing_sccm=5 @ s4.n16+90%`

**Silent**. Of its 84 points: Silent at 12; Detected, at rest at 72. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.mfc_o2:passing_sccm=5 @ s4.n16+90%'`, `--sim-fault ai_mfc.o2_flow:passing_sccm=5`

```text
  224.60 s  fault: chamber.mfc_o2:passing_sccm=5
  225.61 s  chamber.v_fore valve.close
  225.87 s  chamber.v_rough valve.open
  237.27 s  chamber.v_rough valve.close
  237.68 s  chamber.v_fore valve.open
  237.94 s  chamber.v_gate valve.open
  238.74 s  chamber is high_vacuum
  238.74 s  chamber.flow_check_ar succeeds
  238.74 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
  238.74 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  238.74 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  268.74 s  chamber says high_vacuum, but not on the plant: mfc_o2 idle
  268.74 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  268.74 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.flow_check_ar[ar_points] / chamber.v_fore:stuck @ before`

**Silent**. Of its 84 points: Silent at 74; Detected, at rest at 7; Masked at 3. `SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSDDDDDDDSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_ar[ar_points] / chamber.v_fore:stuck @ before'`, `--sim-fault do_h2.ch3:stuck`

```text
   -0.01 s  fault: chamber.v_fore:stuck
   71.37 s  RIE-H3 holds for 9.68 s: The chamber is roughed with the foreline valve open to a turning turbo
  128.79 s  RIE-H3 holds for 9.83 s: The chamber is roughed with the foreline valve open to a turning turbo
  178.57 s  RIE-H3 holds for 10.23 s: The chamber is roughed with the foreline valve open to a turning turbo
  225.87 s  RIE-H3 holds for 10.46 s: The chamber is roughed with the foreline valve open to a turning turbo
  237.41 s  as with no fault up to here, 48 events
       end  every device is as with no fault
```

### `chamber.flow_check_o2[o2_points] / chamber.v_rough:leaks_by=1 @ s4.n17`

**Silent**. Of its 87 points: Silent at 9; Detected, at rest at 76; Masked at 2. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_rough:leaks_by=1 @ s4.n17'`, `--sim-fault do.ch1:leaks_by=1`

```text
  300.27 s  fault: chamber.v_rough:leaks_by=1
  311.60 s  as with no fault up to here, 7 events
  311.60 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  311.60 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 4.24e-5 Torr, reads 4.24e-5 Torr
       end  chamber.g_baratron ok: pressure 4.24e-5 Torr, reads 3.05e-5 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 4.24e-5 Torr, reads 0.0305 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.v_o2:stuck @ s1.n10`

**Silent**. Of its 87 points: Silent at 28; Detected, at rest at 40; Masked at 19. `DDDDDDDDDDDDSSSSSSSSSSSSSSDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSSSSMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_o2:stuck @ s1.n10'`, `--sim-fault do.ch4:stuck`

```text
   16.12 s  fault: chamber.v_o2:stuck
  107.14 s  as with no fault up to here, 5 events
  116.19 s  chamber.v_rough valve.close
  116.60 s  chamber.v_fore valve.open
  116.86 s  chamber.v_gate valve.open
  117.67 s  chamber.flow_check_o2: step 2 of 4
  117.73 s  chamber.v_gate valve.close
  133.54 s  chamber.v_o2 valve.open
  133.80 s  chamber.mfc_o2 mfc.set_flow 25
  167.74 s  chamber.mfc_o2 mfc.set_flow 0
  167.75 s  chamber.v_o2 valve.close
  180.01 s  chamber.v_fore valve.close
  180.27 s  chamber.v_rough valve.open
  189.54 s  chamber.v_rough valve.close
  189.95 s  chamber.v_fore valve.open
  190.21 s  chamber.v_gate valve.open
  191.02 s  chamber.flow_check_o2: step 3 of 4
  191.08 s  chamber.v_gate valve.close
  206.89 s  chamber.v_o2 valve.open
  207.15 s  chamber.mfc_o2 mfc.set_flow 40
  229.33 s  chamber.mfc_o2 mfc.set_flow 0
  229.34 s  chamber.v_o2 valve.close
  241.60 s  chamber.v_fore valve.close
  241.86 s  chamber.v_rough valve.open
  251.27 s  chamber.v_rough valve.close
  251.68 s  chamber.v_fore valve.open
  251.94 s  chamber.v_gate valve.open
  252.75 s  chamber.flow_check_o2: step 4 of 4
  252.81 s  chamber.v_gate valve.close
  268.62 s  chamber.v_o2 valve.open
  268.88 s  chamber.mfc_o2 mfc.set_flow 50
  288.17 s  chamber.mfc_o2 mfc.set_flow 0
  288.18 s  chamber.v_o2 valve.close
  300.44 s  chamber.v_fore valve.close
  300.70 s  chamber.v_rough valve.open
  310.38 s  chamber.v_rough valve.close
  310.79 s  chamber.v_fore valve.open
  311.05 s  chamber.v_gate valve.open
  311.85 s  chamber is high_vacuum
  311.85 s  chamber.flow_check_o2 succeeds
  311.85 s  chamber says high_vacuum, but not on the plant: v_o2 closed
  341.85 s  chamber says high_vacuum, but not on the plant: v_o2 closed
       end  behind mfc_o2.flow, at s4, the end of n15: 0.569, and 0 with no fault
       end  chamber.v_o2 closed: position 1
```

### `chamber.flow_check_o2[o2_points] / chamber.g_chamber:dead @ s4.n4`

**Silent**. Of its 87 points: Silent at 39; Detected, at rest at 43; Masked at 5. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.g_chamber:dead @ s4.n4'`, `--sim-fault ai.ch1.value:dead`

```text
  252.59 s  fault: chamber.g_chamber:dead
  252.59 s  chamber.flow_check_o2: step 4 of 4
  252.61 s  chamber.v_gate valve.close
  268.42 s  chamber.v_o2 valve.open
  268.68 s  chamber.mfc_o2 mfc.set_flow 50
  287.97 s  chamber.mfc_o2 mfc.set_flow 0
  287.98 s  chamber.v_o2 valve.close
  300.24 s  chamber.v_fore valve.close
  300.50 s  chamber.v_rough valve.open
  300.91 s  chamber.v_rough valve.close
  301.32 s  chamber.v_fore valve.open
  301.58 s  chamber.v_gate valve.open
  301.58 s  RIE-H2 holds for 3.76 s: The gate is open to a turning turbo above 0.1 Torr
  302.38 s  chamber is high_vacuum
  302.38 s  chamber.flow_check_o2 succeeds
  302.38 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at s4, the end of n19: 0.533, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s4, the end of n19: 0.533, and 0.0499 with no fault
       end  behind g_chamber.pressure, at the end: 0.394, and 7.65e-5 with no fault
       end  behind g_baratron.pressure, at the end: 0.394, and 7.65e-5 with no fault
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 1e-6 Torr
```

### `chamber.flow_check_o2[o2_points] / chamber.g_chamber:offset_v=-0.5 @ before`

**Silent**. Of its 87 points: Silent at 81; Detected, at rest at 1; Masked at 5. `SSSSSSSSSDSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.g_chamber:offset_v=-0.5 @ before'`, `--sim-fault ai.ch1.value:offset_v=-0.5`

```text
   -0.01 s  fault: chamber.g_chamber:offset_v=-0.5
    0.00 s  chamber.flow_check_o2 starts
    0.00 s  chamber is flow_checking
    0.00 s  chamber.flow_check_o2: step 1 of 4
    0.01 s  chamber.v_gate valve.close
   15.82 s  chamber.v_o2 valve.open
   16.08 s  chamber.mfc_o2 mfc.set_flow 10
   94.56 s  chamber.mfc_o2 mfc.set_flow 0
   94.57 s  chamber.v_o2 valve.close
  106.83 s  chamber.v_fore valve.close
  107.09 s  chamber.v_rough valve.open
  111.17 s  chamber.v_rough valve.close
  111.58 s  chamber.v_fore valve.open
  111.84 s  chamber.v_gate valve.open
  112.65 s  chamber.flow_check_o2: step 2 of 4
  113.56 s  chamber.v_gate valve.close
  129.37 s  chamber.v_o2 valve.open
  129.63 s  chamber.mfc_o2 mfc.set_flow 25
  163.57 s  chamber.mfc_o2 mfc.set_flow 0
  163.58 s  chamber.v_o2 valve.close
  175.84 s  chamber.v_fore valve.close
  176.10 s  chamber.v_rough valve.open
  180.38 s  chamber.v_rough valve.close
  180.79 s  chamber.v_fore valve.open
  181.05 s  chamber.v_gate valve.open
  181.86 s  chamber.flow_check_o2: step 3 of 4
  182.77 s  chamber.v_gate valve.close
  198.58 s  chamber.v_o2 valve.open
  198.84 s  chamber.mfc_o2 mfc.set_flow 40
  221.02 s  chamber.mfc_o2 mfc.set_flow 0
  221.03 s  chamber.v_o2 valve.close
  233.29 s  chamber.v_fore valve.close
  233.55 s  chamber.v_rough valve.open
  237.94 s  chamber.v_rough valve.close
  238.35 s  chamber.v_fore valve.open
  238.61 s  chamber.v_gate valve.open
  239.42 s  chamber.flow_check_o2: step 4 of 4
  240.33 s  chamber.v_gate valve.close
  256.14 s  chamber.v_o2 valve.open
  256.40 s  chamber.mfc_o2 mfc.set_flow 50
  275.69 s  chamber.mfc_o2 mfc.set_flow 0
  275.70 s  chamber.v_o2 valve.close
  287.96 s  chamber.v_fore valve.close
  288.22 s  chamber.v_rough valve.open
  292.87 s  chamber.v_rough valve.close
  293.28 s  chamber.v_fore valve.open
  293.54 s  chamber.v_gate valve.open
  294.34 s  chamber is high_vacuum
  294.34 s  chamber.flow_check_o2 succeeds
  294.34 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  294.34 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  behind g_chamber.pressure, at s1, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s1, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_chamber.pressure, at s2, the end of n19: 0.157, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s2, the end of n19: 0.157, and 0.0499 with no fault
       end  behind g_chamber.pressure, at s3, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s3, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_chamber.pressure, at s4, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_baratron.pressure, at s4, the end of n19: 0.158, and 0.0499 with no fault
       end  behind g_chamber.pressure, at the end: 0.0619, and 7.65e-5 with no fault
       end  behind g_baratron.pressure, at the end: 0.0619, and 7.65e-5 with no fault
       end  chamber.g_chamber ok: pressure 1e-5 Torr, reads 3.16e-6 Torr
```

### `chamber.flow_check_o2[o2_points] / chamber.mfc_ar:passing_sccm=5 @ s4.n16+90%`

**Silent**. Of its 87 points: Silent at 12; Detected, at rest at 75. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSS`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.mfc_ar:passing_sccm=5 @ s4.n16+90%'`, `--sim-fault ai_mfc.ar_flow:passing_sccm=5`

```text
  299.27 s  fault: chamber.mfc_ar:passing_sccm=5
  300.28 s  chamber.v_fore valve.close
  300.54 s  chamber.v_rough valve.open
  311.46 s  chamber.v_rough valve.close
  311.87 s  chamber.v_fore valve.open
  312.13 s  chamber.v_gate valve.open
  312.93 s  chamber is high_vacuum
  312.93 s  chamber.flow_check_o2 succeeds
  312.93 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
  312.93 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  312.93 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
  342.93 s  chamber says high_vacuum, but not on the plant: mfc_ar idle
  342.93 s  chamber says high_vacuum, but not by its reading: g_chamber below 0.0001
  342.93 s  chamber says high_vacuum, but not on the plant: g_chamber below 0.0001
       end  chamber.g_chamber ok: pressure 2.82e-4 Torr, reads 2.82e-4 Torr
       end  chamber.g_baratron ok: pressure 2.82e-4 Torr, reads 2.75e-4 Torr
       end  chamber.mfc_ar idle: flow 0 sccm; entering 5 sccm, reads 0 sccm
       end  chamber.g_fore ok: pressure 0.0288 Torr, reads 0.0288 Torr
       end  chamber.apc idle: position 100 %, reads 100 %; pressure 2.82e-4 Torr, reads 0.275 mTorr
```

### `chamber.flow_check_o2[o2_points] / chamber.mfc_o2:wide_open @ s4.n4`

**Silent**. Of its 87 points: Silent at 10; Detected, at rest at 43; Masked at 34. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.mfc_o2:wide_open @ s4.n4'`, `--sim-fault ai_mfc.o2_flow:wide_open`

```text
  252.59 s  fault: chamber.mfc_o2:wide_open
  268.72 s  as with no fault up to here, 4 events
  286.03 s  chamber.mfc_o2 mfc.set_flow 0
  286.04 s  chamber.v_o2 valve.close
  298.30 s  chamber.v_fore valve.close
  298.56 s  chamber.v_rough valve.open
  307.93 s  chamber.v_rough valve.close
  308.34 s  chamber.v_fore valve.open
  308.60 s  chamber.v_gate valve.open
  309.40 s  chamber is high_vacuum
  309.40 s  chamber.flow_check_o2 succeeds
       end  behind g_chamber.pressure, at s4, the end of n11: 0.0896, and 0.131 with no fault
       end  behind g_baratron.pressure, at s4, the end of n11: 0.0896, and 0.131 with no fault
       end  behind g_chamber.pressure, at s4, the end of n12: 0.601, and 0.643 with no fault
       end  behind g_baratron.pressure, at s4, the end of n12: 0.601, and 0.643 with no fault
       end  behind g_chamber.pressure, at s4, the end of n15: 0.602, and 0.643 with no fault
       end  behind g_baratron.pressure, at s4, the end of n15: 0.602, and 0.643 with no fault
       end  behind g_chamber.pressure, at s4, the end of n16: 0.603, and 0.644 with no fault
       end  behind g_baratron.pressure, at s4, the end of n16: 0.603, and 0.644 with no fault
       end  chamber.mfc_o2 idle: flow 50 sccm; entering 0 sccm, reads 50 sccm
```

### `chamber.flow_check_o2[o2_points] / chamber.mfc_o2:offset_v=0.5 @ s4.n4`

**Silent**. Of its 87 points: Silent at 14; Detected, at rest at 43; Masked at 30. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSSSSSSSSSSSSSMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.mfc_o2:offset_v=0.5 @ s4.n4'`, `--sim-fault ai_mfc.o2_flow:offset_v=0.5`

```text
  252.59 s  fault: chamber.mfc_o2:offset_v=0.5
  268.72 s  as with no fault up to here, 4 events
  287.38 s  chamber.mfc_o2 mfc.set_flow 0
  287.39 s  chamber.v_o2 valve.close
  299.65 s  chamber.v_fore valve.close
  299.91 s  chamber.v_rough valve.open
  309.39 s  chamber.v_rough valve.close
  309.80 s  chamber.v_fore valve.open
  310.06 s  chamber.v_gate valve.open
  310.86 s  chamber is high_vacuum
  310.86 s  chamber.flow_check_o2 succeeds
       end  behind g_chamber.pressure, at s4, the end of n11: 0.109, and 0.131 with no fault
       end  behind g_baratron.pressure, at s4, the end of n11: 0.109, and 0.131 with no fault
       end  chamber.mfc_o2 idle: flow 0 sccm; entering 0 sccm, reads 2.5 sccm
```

### `chamber.flow_check_o2[o2_points] / chamber.mfc_o2:delivers_pct=80 @ s4.n12+90%`

**Silent**. Of its 87 points: Silent at 2; Detected, at rest at 65; Masked at 20. `DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDSSMMMMMMMMMMMMMMMMMMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.mfc_o2:delivers_pct=80 @ s4.n12+90%'`, `--sim-fault ai_mfc.o2_flow:delivers_pct=80`

```text
  286.50 s  fault: chamber.mfc_o2:delivers_pct=80
  300.54 s  as with no fault up to here, 4 events
  310.08 s  chamber.v_rough valve.close
  310.49 s  chamber.v_fore valve.open
  310.75 s  chamber.v_gate valve.open
  311.55 s  chamber is high_vacuum
  311.55 s  chamber.flow_check_o2 succeeds
       end  behind mfc_o2.flow, at s4, the end of n12: 40, and 50 with no fault
       end  every device is as with no fault
```

### `chamber.flow_check_o2[o2_points] / chamber.v_fore:stuck @ before`

**Silent**. Of its 87 points: Silent at 77; Detected, at rest at 7; Masked at 3. `SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSDDDDDDDSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSMMM`

`cargo xtask trials --tool rie --cell 'chamber.flow_check_o2[o2_points] / chamber.v_fore:stuck @ before'`, `--sim-fault do_h2.ch3:stuck`

```text
   -0.01 s  fault: chamber.v_fore:stuck
  107.14 s  RIE-H3 holds for 9.41 s: The chamber is roughed with the foreline valve open to a turning turbo
  180.24 s  RIE-H3 holds for 9.61 s: The chamber is roughed with the foreline valve open to a turning turbo
  241.78 s  RIE-H3 holds for 9.72 s: The chamber is roughed with the foreline valve open to a turning turbo
  300.54 s  RIE-H3 holds for 9.98 s: The chamber is roughed with the foreline valve open to a turning turbo
  311.60 s  as with no fault up to here, 48 events
       end  every device is as with no fault
```

### `loadlock.pump_down / loadlock.g_lock:dead @ before`

**Silent**. Of its 9 points: Silent at 7; Masked at 2. `SSSSSSSMM`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.g_lock:dead @ before'`, `--sim-fault ai_ll.ch1.value:dead`

```text
   -0.01 s  fault: loadlock.g_lock:dead
    0.02 s  as with no fault up to here, 4 events
    0.27 s  loadlock is rough_vacuum
    0.27 s  loadlock.pump_down succeeds
    0.27 s  loadlock says rough_vacuum, but not on the plant: g_lock below 0.1
       end  loadlock.g_lock under_range: pressure 0.0203 Torr, reads 1e-4 Torr
```

### `loadlock.pump_down / loadlock.g_lock:offset_v=-0.5 @ before`

**Silent**. Of its 9 points: Silent at 7; Masked at 2. `SSSSSSSMM`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.g_lock:offset_v=-0.5 @ before'`, `--sim-fault ai_ll.ch1.value:offset_v=-0.5`

```text
   -0.01 s  fault: loadlock.g_lock:offset_v=-0.5
    0.02 s  as with no fault up to here, 4 events
   13.32 s  loadlock is rough_vacuum
   13.32 s  loadlock.pump_down succeeds
   13.32 s  loadlock says rough_vacuum, but not on the plant: g_lock below 0.1
       end  loadlock.g_lock ok: pressure 0.0203 Torr, reads 0.00642 Torr
```

### `loadlock.pump_down / loadlock.g_lock:offset_v=0.5 @ n5`

**Silent**. Of its 9 points: Silent at 1; Masked at 8. `MMMMMMMSM`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / loadlock.g_lock:offset_v=0.5 @ n5'`, `--sim-fault ai_ll.ch1.value:offset_v=0.5`

```text
   15.57 s  fault: loadlock.g_lock:offset_v=0.5
   15.57 s  loadlock is rough_vacuum
   15.57 s  loadlock.pump_down succeeds
   15.57 s  loadlock says rough_vacuum, but not by its reading: g_lock below 0.1
       end  loadlock.g_lock ok: pressure 0.0203 Torr, reads 0.0642 Torr
```

### `loadlock.pump_down / plant:air_lost @ n5`

**Silent**. Of its 9 points: Silent at 2; Detected, at rest at 7. `DDDDDDDSS`

`cargo xtask trials --tool rie --cell 'loadlock.pump_down / plant:air_lost @ n5'`, `--sim-fault plant:air_lost`

```text
   15.57 s  fault: plant:air_lost
   15.57 s  loadlock is rough_vacuum
   15.57 s  loadlock.pump_down succeeds
   15.57 s  loadlock says rough_vacuum, but not on the plant: v_rough open
   45.57 s  loadlock says rough_vacuum, but not on the plant: v_rough open
   45.57 s  loadlock says rough_vacuum, but not by its reading: g_lock below 0.1
   45.57 s  loadlock says rough_vacuum, but not on the plant: g_lock below 0.1
       end  loadlock.g_lock ok: pressure 0.106 Torr, reads 0.106 Torr
       end  loadlock.v_rough open: position 0
```

### `loadlock.vent / loadlock.g_lock:offset_v=0.5 @ before`

**Silent**. Of its 9 points: Silent at 7; Masked at 2. `SSSSSSSMM`

`cargo xtask trials --tool rie --cell 'loadlock.vent / loadlock.g_lock:offset_v=0.5 @ before'`, `--sim-fault ai_ll.ch1.value:offset_v=0.5`

```text
   -0.01 s  fault: loadlock.g_lock:offset_v=0.5
    0.27 s  as with no fault up to here, 4 events
    0.71 s  loadlock is vented
    0.71 s  loadlock.vent succeeds
    0.71 s  loadlock says vented, but not on the plant: g_lock above 700
       end  loadlock.g_lock over_range: pressure 760 Torr, reads 1000 Torr
```

## Masked, and longer

A run that only takes longer is Masked. These took 1 s longer or more.

| Behavior | Fault | With no fault | The longest |
| --- | --- | --- | --- |
| `chamber.leak_check` | `chamber.v_gate:slow=2` | 16.67 s | 18.27 s |
| `chamber.flow_check_ar[ar_points]` | `chamber.v_rough:slow=2` | 237.41 s | 238.92 s |
| `chamber.flow_check_ar[ar_points]` | `chamber.v_gate:slow=2` | 237.41 s | 243.66 s |
| `chamber.flow_check_ar[ar_points]` | `chamber.v_ar:slow=2` | 237.41 s | 239.09 s |
| `chamber.flow_check_o2[o2_points]` | `chamber.v_rough:slow=2` | 311.60 s | 313.11 s |
| `chamber.flow_check_o2[o2_points]` | `chamber.v_gate:slow=2` | 311.60 s | 317.85 s |
| `loadlock.pump_down` | `loadlock.g_lock:offset_v=0.5` | 15.57 s | 18.92 s |

## The table

A row for each fault, and a column for each behavior that can meet it. A letter is the class of
the cell, as in the first table; one that fails is **bold**.

### Behind the devices of `chamber`

| Fault | `tool.prepare` | `tool.shut_down` | `tool.run_recipe[descum]` | `chamber.pump_down` | `chamber.vent` | `chamber.argon_oxygen` | `chamber.gas_off` | `chamber.process[descum]` | `chamber.leak_check` | `chamber.flow_check_ar[ar_points]` | `chamber.flow_check_o2[o2_points]` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `chamber.v_rough:stuck` | D | M | D | D | M | M | M | M | M | D | D |
| `chamber.v_rough:slow=2` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.v_rough:slow=10` | D | M | D | D | M | M | M | M | M | D | D |
| `chamber.v_rough:leaks_by=1` | **S** | **S** | **S** | **S** | **S** | M | M | M | **S** | **S** | **S** |
| `chamber.v_gate:stuck` | D | D | D | D | D | M | M | M | D | D | D |
| `chamber.v_gate:slow=2` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.v_gate:slow=10` | D | D | D | D | D | M | M | M | D | D | D |
| `chamber.v_gate:leaks_by=1` | M | M | M | M | M | M | M | M | **S** | D | D |
| `chamber.v_ar:stuck` | **R** | D | D | M | M | **R** | D | D | M | D | M |
| `chamber.v_ar:slow=2` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.v_ar:slow=10` | **R** | D | D | M | M | **R** | D | D | M | D | M |
| `chamber.v_ar:leaks_by=1` | M | **S** | M | M | M | M | **S** | M | M | M | M |
| `chamber.v_o2:stuck` | **S** | **S** | **S** | M | M | **S** | **S** | **S** | M | M | **S** |
| `chamber.v_o2:leaks_by=1` | M | **S** | M | M | M | M | **S** | M | M | M | M |
| `chamber.tmp:stalled` | **R** | D | D | **R** | D | **R** | D | D | D | **R** | **R** |
| `chamber.rf:dark` | M | M | D | M | M | M | M | **S** | M | M | M |
| `chamber.rf:strikes_at=0.03` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.v_rough[di.ch1]:force=0` | D | M | D | D | M | M | M | M | M | D | D |
| `chamber.v_rough[di.ch1]:force=1` | **R** | D | D | **R** | D | **R** | D | D | D | D | D |
| `chamber.v_rough[di.ch2]:force=0` | **R** | D | D | **R** | D | **R** | D | D | D | D | D |
| `chamber.v_rough[di.ch2]:force=1` | D | M | D | D | M | M | M | M | M | **H** | **H** |
| `chamber.v_gate[di.ch3]:force=0` | **R** | D | D | D | M | **R** | D | D | D | D | D |
| `chamber.v_gate[di.ch3]:force=1` | **R** | D | **R** | **R** | D | M | M | M | **S** | **R** | **R** |
| `chamber.v_gate[di.ch4]:force=0` | **R** | D | **R** | **R** | D | M | M | M | D | **R** | **R** |
| `chamber.v_gate[di.ch4]:force=1` | **R** | D | D | D | M | **R** | D | D | D | D | D |
| `chamber.v_ar[di.ch5]:force=0` | **R** | M | D | M | M | **R** | M | D | M | D | M |
| `chamber.v_ar[di.ch5]:force=1` | **R** | D | **R** | **R** | D | M | D | D | D | **R** | **R** |
| `chamber.v_ar[di.ch6]:force=0` | **R** | D | **R** | **R** | D | M | D | D | D | **R** | **R** |
| `chamber.v_ar[di.ch6]:force=1` | **R** | M | D | M | M | **R** | M | D | M | D | M |
| `chamber.tmp[di.ch7]:force=0` | **R** | D | D | **R** | D | **R** | D | D | D | **R** | **R** |
| `chamber.tmp[di.ch7]:force=1` | **R** | M | **R** | **R** | M | M | M | M | M | M | M |
| `chamber.tmp[di.ch8]:force=0` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.tmp[di.ch8]:force=1` | **R** | D | D | **R** | D | **R** | D | D | D | **R** | **R** |
| `chamber.g_chamber[ai.ch1.error]:force=1` | **R** | **R** | **R** | **R** | **S** | **R** | **R** | D | D | **R** | **R** |
| `chamber.g_chamber:leak=1` | **R** | M | **R** | **R** | M | D | **S** | **S** | **S** | **R** | **R** |
| `chamber.g_chamber:leak=5` | **R** | M | **R** | **R** | M | **R** | D | D | D | **R** | **R** |
| `chamber.g_chamber:pump_off` | **H** | M | **H** | **R** | M | **H** | M | **H** | M | **R** | **R** |
| `chamber.g_chamber:dead` | **H** | **S** | **H** | **S** | **S** | M | M | M | **S** | **S** | **S** |
| `chamber.g_chamber:frozen` | **R** | D | **R** | **R** | D | M | **S** | **S** | **S** | **H** | **H** |
| `chamber.g_chamber:offset_v=-0.5` | **S** | **S** | **S** | **S** | **S** | M | M | M | **S** | **S** | **S** |
| `chamber.g_chamber:offset_v=0.5` | **R** | **S** | **R** | **R** | **S** | M | M | M | D | **R** | **R** |
| `chamber.g_fore[ai.ch2.error]:force=1` | D | M | D | D | M | M | M | M | M | M | M |
| `chamber.g_fore:dead` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.g_fore:frozen` | D | M | D | D | M | M | M | M | M | M | M |
| `chamber.g_fore:offset_v=-0.5` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.g_fore:offset_v=0.5` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.mfc_ar[ai_mfc.ch1.error]:force=1` | **R** | **R** | D | M | M | **R** | **R** | D | M | D | M |
| `chamber.mfc_ar:stuck` | **R** | M | D | M | M | **R** | M | **S** | M | D | M |
| `chamber.mfc_ar:wide_open` | **H** | M | D | M | M | **H** | M | D | M | **S** | M |
| `chamber.mfc_ar:max_sccm=0` | **R** | M | D | M | M | **R** | M | D | M | D | M |
| `chamber.mfc_ar:max_sccm=10` | **R** | M | D | M | M | **R** | M | **S** | M | **S** | M |
| `chamber.mfc_ar:leaks_sccm=5` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.mfc_ar:dead` | **R** | M | D | M | M | **R** | M | D | M | D | M |
| `chamber.mfc_ar:frozen` | **R** | M | D | M | M | **R** | M | D | M | D | M |
| `chamber.mfc_ar:offset_v=-0.5` | **R** | M | D | M | M | **R** | M | D | M | D | M |
| `chamber.mfc_ar:offset_v=0.5` | **R** | M | D | M | M | **R** | M | D | M | D | M |
| `chamber.mfc_ar:delivers_pct=80` | M | M | **S** | M | M | M | M | **S** | M | **S** | M |
| `chamber.mfc_ar:passing_sccm=5` | **S** | **S** | **H** | **S** | **S** | M | **S** | **R** | **S** | **R** | **S** |
| `chamber.mfc_o2[ai_mfc.ch2.error]:force=1` | **R** | **R** | D | M | M | **R** | **R** | D | M | M | D |
| `chamber.mfc_o2:stuck` | **R** | M | D | M | M | **R** | M | D | M | M | D |
| `chamber.mfc_o2:wide_open` | **R** | M | D | M | M | **R** | M | **S** | M | M | **S** |
| `chamber.mfc_o2:max_sccm=0` | **R** | M | D | M | M | **R** | M | D | M | M | D |
| `chamber.mfc_o2:max_sccm=10` | **R** | M | D | M | M | **R** | M | D | M | M | D |
| `chamber.mfc_o2:leaks_sccm=5` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.mfc_o2:dead` | **R** | M | D | M | M | **R** | M | D | M | M | D |
| `chamber.mfc_o2:frozen` | **R** | M | D | M | M | **R** | M | D | M | M | D |
| `chamber.mfc_o2:offset_v=-0.5` | **R** | M | D | M | M | **R** | M | D | M | M | D |
| `chamber.mfc_o2:offset_v=0.5` | **R** | M | D | M | M | **R** | M | D | M | M | **S** |
| `chamber.mfc_o2:delivers_pct=80` | M | M | **S** | M | M | M | M | **S** | M | M | **S** |
| `chamber.mfc_o2:passing_sccm=5` | **S** | **S** | **H** | **S** | **S** | M | **S** | **R** | **S** | **S** | **R** |
| `chamber.rf[ai_rf.ch1.error]:force=1` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.rf:no_forward` | M | M | D | M | M | M | M | **S** | M | M | M |
| `chamber.rf[ai_rf.ch2.error]:force=1` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.rf:reflected_pct=30` | M | M | D | M | M | M | M | **S** | M | M | M |
| `chamber.rf[di_rf.ch1]:force=0` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.rf[di_rf.ch1]:force=1` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.rf[di_rf.ch2]:force=0` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.rf[di_rf.ch2]:force=1` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.rf[di_rf.ch3]:force=0` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.rf[di_rf.ch3]:force=1` | **R** | D | **R** | **R** | D | **R** | D | D | D | **R** | **R** |
| `chamber.rf[di_rf.ch4]:force=0` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.rf[di_rf.ch4]:force=1` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.apc[di_rf.apc_open]:force=0` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.apc[di_rf.apc_open]:force=1` | M | M | **S** | M | M | M | M | **S** | M | M | M |
| `chamber.apc[di_rf.apc_closed]:force=0` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.apc[di_rf.apc_closed]:force=1` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[di_rf.match_tuning]:force=0` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.match[di_rf.match_tuning]:force=1` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.v_vent:stuck` | M | D | M | M | D | M | M | M | M | M | M |
| `chamber.v_vent:leaks_by=0.03` | **R** | M | **R** | **R** | M | D | **S** | **S** | **S** | **R** | **R** |
| `chamber.v_vent:leaks_by=1` | **R** | D | **R** | **R** | M | **R** | D | D | D | **R** | **R** |
| `chamber.v_fore:stuck` | **R** | **S** | D | **S** | **S** | M | M | M | M | **S** | **S** |
| `chamber.v_fore:leaks_by=1` | M | M | M | M | M | M | M | M | M | M | M |
| `chamber.g_baratron[ai_ll.ch2.error]:force=1` | **R** | **R** | D | M | M | **R** | **R** | D | M | D | D |
| `chamber.g_baratron:dead` | M | M | M | M | M | M | M | M | M | D | D |
| `chamber.g_baratron:frozen` | **R** | M | D | M | M | M | M | M | M | D | D |
| `chamber.g_baratron:offset_v=-0.5` | M | M | M | M | M | M | M | M | M | D | D |
| `chamber.g_baratron:offset_v=0.5` | M | M | M | M | M | M | M | M | M | D | D |
| `chamber.apc[ai_apc.ch1.error]:force=1` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.apc[ai_apc.ch2.error]:force=1` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.apc:stuck` | **S** | M | D | **S** | M | M | M | D | M | M | M |
| `chamber.match:no_auto` | M | M | **S** | M | M | M | M | **S** | M | M | M |
| `chamber.match[ai_m.ch1.error]:force=1` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[ai_m.load]:stuck` | M | M | **S** | M | M | M | M | **S** | M | M | M |
| `chamber.match[ai_m.load]:matched_pct=80` | M | M | D | M | M | M | M | **S** | M | M | M |
| `chamber.match[ai_m.load]:dead` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[ai_m.load]:frozen` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[ai_m.load]:offset_v=-0.5` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[ai_m.load]:offset_v=0.5` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[ai_m.ch2.error]:force=1` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[ai_m.tune]:stuck` | M | M | **S** | M | M | M | M | **S** | M | M | M |
| `chamber.match[ai_m.tune]:matched_pct=80` | M | M | **S** | M | M | M | M | **S** | M | M | M |
| `chamber.match[ai_m.tune]:dead` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[ai_m.tune]:frozen` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[ai_m.tune]:offset_v=-0.5` | M | M | D | M | M | M | M | D | M | M | M |
| `chamber.match[ai_m.tune]:offset_v=0.5` | M | M | D | M | M | M | M | D | M | M | M |

### Behind the devices of `loadlock`

| Fault | `tool.prepare` | `tool.shut_down` | `tool.run_recipe[descum]` | `loadlock.pump_down` | `loadlock.vent` |
| --- | --- | --- | --- | --- | --- |
| `loadlock.v_vent:stuck` | M | M | M | M | D |
| `loadlock.v_vent:leaks_by=0.03` | M | M | M | **R** | M |
| `loadlock.v_vent:leaks_by=1` | M | M | M | **R** | M |
| `loadlock.v_rough:stuck` | M | M | M | D | **H** |
| `loadlock.v_rough:leaks_by=1` | M | M | M | M | M |
| `loadlock.g_lock[ai_ll.ch1.error]:force=1` | M | M | M | **R** | **R** |
| `loadlock.g_lock:leak=1` | M | M | M | **R** | M |
| `loadlock.g_lock:leak=5` | M | M | M | **R** | M |
| `loadlock.g_lock:pump_off` | M | M | M | **R** | M |
| `loadlock.g_lock:dead` | M | M | M | **S** | **R** |
| `loadlock.g_lock:frozen` | M | M | M | **R** | **R** |
| `loadlock.g_lock:offset_v=-0.5` | M | M | M | **S** | **R** |
| `loadlock.g_lock:offset_v=0.5` | M | M | M | **S** | **S** |

### Behind no device: the bus, the air, loose inputs

| Fault | `tool.prepare` | `tool.shut_down` | `tool.run_recipe[descum]` | `chamber.pump_down` | `chamber.vent` | `chamber.argon_oxygen` | `chamber.gas_off` | `chamber.process[descum]` | `chamber.leak_check` | `chamber.flow_check_ar[ar_points]` | `chamber.flow_check_o2[o2_points]` | `loadlock.pump_down` | `loadlock.vent` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `di_rf.arm_home:force=0` | D | **R** | D | D | **R** | M | M | M | D | D | D | M | M |
| `di_rf.arm_home:force=1` | M | M | M | M | M | M | M | M | M | M | M | M | M |
| `bus:lost` | D | D | D | D | D | D | D | D | D | D | D | D | D |
| `plant:air_lost` | D | D | D | D | **S** | D | D | D | D | D | D | **S** | D |

## Not tried

In a recipe, points are set in its first step and its last. A fault that matters only in a step
between them is not found.

- it marks no input, and nothing reads it: `ai.ch1.underrange:force`, `ai.ch1.overrange:force`, `ai.ch2.underrange:force`, `ai.ch2.overrange:force`, `ai_mfc.ch1.underrange:force`, `ai_mfc.ch1.overrange:force`, `ai_mfc.ch2.underrange:force`, `ai_mfc.ch2.overrange:force`, `ai_rf.ch1.underrange:force`, `ai_rf.ch1.overrange:force`, `ai_rf.ch2.underrange:force`, `ai_rf.ch2.overrange:force`, `ai_ll.ch1.underrange:force`, `ai_ll.ch1.overrange:force`, `ai_ll.ch2.underrange:force`, `ai_ll.ch2.overrange:force`, `ai_apc.ch1.underrange:force`, `ai_apc.ch1.overrange:force`, `ai_apc.ch2.underrange:force`, `ai_apc.ch2.overrange:force`, `ai_m.ch1.underrange:force`, `ai_m.ch1.overrange:force`, `ai_m.ch2.underrange:force`, `ai_m.ch2.overrange:force`
- each marks the same inputs as one that is tried: `chamber.g_chamber[ai.ch1.txpdo_state]:force`, `chamber.g_fore[ai.ch2.txpdo_state]:force`, `chamber.mfc_ar[ai_mfc.ch1.txpdo_state]:force`, `chamber.mfc_o2[ai_mfc.ch2.txpdo_state]:force`, `chamber.rf[ai_rf.ch1.txpdo_state]:force`, `chamber.rf[ai_rf.ch2.txpdo_state]:force`, `loadlock.g_lock[ai_ll.ch1.txpdo_state]:force`, `chamber.g_baratron[ai_ll.ch2.txpdo_state]:force`, `chamber.apc[ai_apc.ch1.txpdo_state]:force`, `chamber.apc[ai_apc.ch2.txpdo_state]:force`, `chamber.match[ai_m.ch1.txpdo_state]:force`, `chamber.match[ai_m.ch2.txpdo_state]:force`
- an analog input is forced only where a line asks: `chamber.g_chamber[ai.ch1.value]:force`, `chamber.g_fore[ai.ch2.value]:force`, `chamber.mfc_ar[ai_mfc.ar_flow]:force`, `chamber.mfc_o2[ai_mfc.o2_flow]:force`, `chamber.rf[ai_rf.forward]:force`, `chamber.rf[ai_rf.reflected]:force`, `loadlock.g_lock[ai_ll.ch1.value]:force`, `chamber.g_baratron[ai_ll.ch2.value]:force`, `chamber.apc[ai_apc.pressure]:force`, `chamber.apc[ai_apc.position]:force`, `chamber.match[ai_m.load]:force`, `chamber.match[ai_m.tune]:force`

## Judged by what the tool reads or drives

Nothing true in the plant answers these, so a fault that fools the tool fools the judge.

- the output of chamber.v_h2 is on (nothing is simulated there): RIE-H6
- chamber: mfc_ar controlling: the state `gas_flowing`
- chamber: mfc_o2 controlling: the state `gas_flowing`

## What a trial cannot show

- A fault that goes away again: a fault is set once and stays. So a valve that opens by itself when
  the air comes back is not seen.
- Two faults at once, but for the cases written by hand.
- A retry: a run that is held is aborted.
- The gate valve closes on the robot arm: nothing is simulated of the arm.
- The turbo pump turns with its exhaust shut in behind the foreline valve: that part of the line has no pressure of its own.
- The chamber is vented with process gas left in it: a chamber has one pressure, and not what gas it is.
