# Goal 24 — An Omega CN16DPT on the serial line

Status: done; steps 24.1 to 24.10, version 0.24.0 (2027-01-01, D228 to D230), with one
criterion not met as written and accepted so by the user. The borrowed
controller has its own settings back (24.10). Written 2026-12-31 from the user's
description: add an Omega CN16DPT-305-C24 temperature controller, as the
Omron E5CC was added in Goal 17. One is on the bench, on the RS-485 port, with
the same heater and relay as the E5CC had. The user accepted every row of
"Settled" the same day.

Written against the repository at 0.23.0 (`main` at PR #188), and from public
documents only (the clean-room rule): Omega's user's guide M5451, Modbus guide
M5458, and the CNPT data sheet. "Sources" lists them. It was
written before the real controller had been tried; what it showed is under the steps and
"To find out on the bench".

## Where this stands (for whoever picks it up)

- **The device kind is there.** `temperature_controller` (D180, D181) and the
  `contactor` (D182) are used as they are.
- **The port reads and writes its values** since step 24.3: 32-bit floating point
  numbers over two registers, and a number that stands for a state.
- **The instrument file, the simulated controller, and the bench set-up are there**
  (24.4, 24.5). The file's reads were tried on the real one, with its outputs cut
  out: 20 s, 9 requests a second, no error.
- **It has been told set points, run, and stop** (24.6), with no heat. Its set point
  is written to `0x0224`, not to `0x0220` as the draft had it.
- **Its configuration is on a USB stick** (the user, 2026-12-31).
- **Its relay switches the SSR:** 24 V goes through pins 5 and 6, common and
  normally open, to the SSR's input (the user, 2026-12-31). The relay on `do.ch6`
  and a switch for a person are both in series with the SSR's power side.
- **The controller is borrowed** (the user, 2026-12-31), from an evaporator that is
  being rebuilt, and goes back to it under VacuumCore. Its heater, output, and PID
  settings are recorded before any is changed, and put back before it returns.
  Its serial settings may stay as this goal sets them (the user).
- **It answers** (2026-12-31), at 9 600 baud, 8E1, address 1, once the user had set
  its serial menu and swapped its two data wires. All its settings are in
  [goal-24-settings-as-found.txt](goal-24-settings-as-found.txt), read with
  `bench_cnpt.rs`, which writes nothing. "As found" below has what matters.
- **Before the heater has power,** two things: which of the controller's
  outputs drives the SSR ("The outputs"), and its output limit, which is at
  100 % as shipped. The 5 % that the bench heater needs was set in the E5CC
  and did not come along.

## Outcome

1. **An instrument file,** `catalog/omega/cnpt.toml`, for the Omega Platinum
   controllers, with the CN16DPT-305-C24 as the one it is tried on.
2. **The port reads and writes 32-bit floating point registers,** and an
   instrument file can make a one-bit signal out of a register that holds a
   number for a state. Both are for any instrument, not for this one.
3. **The temperature controller kind runs on it unchanged:** set point,
   temperature, run and stop, alarm, power; and with it interlocks, behaviors,
   recipes, the run screen, and logs.
4. **On the simulator,** the same registers in front of the same heater model.
5. **A bench set-up,** `tools/bench/heater-omega`, and the bench checks of
   step 17.8 again, on this controller.
6. **How to set one up:** wiring and front panel, in `docs/target-setup.md`.

## Not in this goal

- A new device kind, or a change to what `temperature_controller` does. What
  the bench shows that it should do differently is a finding.
- The controller's Ethernet and USB, Omega's own ASCII protocol, Modbus ASCII.
- Setting it up from VacuumCore: PID values, limits, alarms, input type, and
  serial settings are set on its front panel, as the E5CC's are. They are in
  its non-volatile memory, which VacuumCore does not write.
- Ramp and soak programs, set point 2, remote set point, heating and cooling,
  autotune started from VacuumCore.
- 32-bit whole numbers over two registers. The controller has some, and none
  is needed.
- Both controllers on one line at the same time.

Nothing here is a safety function. What must be off is switched by the
contactor (D177), and over-temperature protection is a thermal cut-out in
hardware. The bench has none, by the user's decision of 2026-12-30.

## The hardware, from its public documents

### What the model number says

| Part | Meaning |
|---|---|
| CN16D | 1/16 DIN, two displays: temperature and set point |
| PT | Platinum series |
| 3 | Output 1: a mechanical relay with a changeover contact (SPDT), 3 A |
| 0 | No output in the second place |
| 5 | The second output: analog, 0 to 10 V or 0 to 20 mA, not isolated |
| C24 | Isolated RS-232/RS-485 |
| no `-DC` | Supply 90 to 240 VAC |

(M5451 tables 3 and 4; data sheet, "To Order".)

### The outputs

**This model has no output made for an SSR.** That would be a DC pulse output,
code 4, which the E5CC's voltage output is the like of. What is left:

| Way | For | Against |
|---|---|---|
| **A: the relay switches a 24 V supply to the SSR's input** | On and off in proportion, as an SSR wants. The current is small | A mechanical relay wears. Its cycle is 1 s at the least, 5 s as shipped (M5451 7.4.2). At 5 % of 5 s it would close for 0.25 s |
| B: the analog output on the SSR's input | No wear | Wrong for an SSR that is only on or off: it switches fully on above some voltage and never below it. At a limit of 5 % the output is 0.5 V, and it would not heat at all |
| C: the relay switches the heater itself | No SSR | The heater's current through a relay that cycles all day; the SSR is there already |

Chosen: A. A -304, with a DC pulse output in place of the analog one, would suit
an SSR better and needs no other code. The user stays with the -305 for now
(2026-12-31). The bench is wired so.
Whichever it is, the relay on `do.ch6` stays in series with the SSR: it is
the contactor.

### The serial line

- **As shipped it does not speak to VacuumCore:** Omega's protocol, RS-232,
  19 200 baud, 8 data bits, odd parity, 1 stop bit (M5451 6.6). To set:
  Modbus, RTU, RS-485, and the line's baud rate and parity.
- The EL6021 is stored at 9 600 baud, 8E1, which the controller offers.
- **Terminals** (M5451 table 1), on the 10-pin input connector: 9 is `RX/A`,
  10 is `TX/B`, 8 is the isolated ground. The manual does not say which of A
  and B is +, and names no termination.
- **Functions** (M5458 2.1): `0x03` read holding registers, `0x06` write one,
  `0x10` write several, and three for diagnosis.
- **At most 64 bytes a message,** and 23 registers in one read (2.2).
  VacuumCore's own limit is 29, so the file must stay under the smaller one.
- **At most 10 requests a second,** and 500 ms of quiet after a write to
  non-volatile memory (3.1).
- A floating point value is IEEE, 32 bits, over two registers, the upper half
  first (2.2). **Half a value is never taken:** a write of the first register
  alone is only kept, and the second completes it. A read or write of the
  second alone is refused.

### The registers that matter

From M5458 section 3. "Volatile" is what the manual's NV column says.

| Address | Holds | Type | Access |
|---|---|---|---|
| `0x0210` | Temperature | float | read |
| `0x0220` | Set point 1, the present value. **Its PID does not follow it** (24.6) | float | read and write, volatile |
| `0x0224` | Set point that the PID uses | float | read and write, volatile |
| `0x022a` | PID output, 0 to 100 % | float | read |
| `0x022c` | Temperature is valid | 0 or not 0 | read |
| `0x022d` | Alarm state | its bits are not described | read |
| `0x0230`, `0x0232` | The relay and the analog output, on or off; not read | 0 or 1 | read |
| `0x0240` | Run mode | a number, below | read and write, volatile |
| `0x02ac` | Highest PID output, % | float | non-volatile |
| `0x02c0` | Start by itself at power-up | number | non-volatile |
| `0x02c4` | Highest set point | float | non-volatile |
| `0x02e2` | Set point 1, the stored value | float | non-volatile: **not to be written** |

Run mode: 0 load, 1 idle, 2 and 3 adjusting by hand, 4 modify, 5 wait, 6 run,
7 standby, 8 stop, 9 pause, 10 fault, 11 shutdown, 12 autotune.

### As found

Read on 2026-12-31, stopped (run mode 1, idle), at 24.3 °C with a valid input.

| | Found | For the bench heater |
|---|---|---|
| Output 1 | The relay, PID, 5 s cycle: time-proportional | Kept, with a longer cycle to choose |
| Analog output | Off. **Its registers are those of output 3** (`0x0440`), not 2 | Kept off |
| P, I, D | 397.5292, 99.3823, 397.5292 | Must be changed: a quarter of a degree below the set point is already full output |
| Output limits | 0 and **100 %** | 5 % |
| Highest rate of the output | 9.055939 | To look at |
| Adaptive tuning | **On** | Off, and before it runs at all: running with it on changes the P, I, and D that are to be kept |
| Set point | 45.0 °C, stored | |
| Set point limits | -1000 and 2000 | 60 at the most |
| At power-up (`0x02c0`) | 0, which by M5458 means that it runs again. It was idle after a restart | `wAIt` |
| Leaving stop on the panel | Asks for a second ENTER | Kept |
| Input | K, °C, open circuit detection on, filter 8 | Kept |
| Alarms 1 and 2 | Off | Alarm 1 at 80 °C |

P, I, and D stand in a fixed ratio with more digits than a person would enter, so
the controller probably worked them out itself.

### What it does by itself

| | The Omega | The E5CC on the bench |
|---|---|---|
| Power comes back | **Runs again, as shipped,** unless it was in fault (6.7.1). It can be set to wait for a person | Came back stopped |
| Told to stop | `stop` turns the control outputs off and keeps the alarms. `standby` turns off both (8.6, 8.10) | Alarms are kept |
| Open thermocouple | Stops and shows `oPEN` (6.7.5). With its error latch off it **starts again by itself** when the sensor is back (6.7.6) | Read high, through alarm 2 |
| Hears nothing on the line | The manuals name no timeout: it goes on at its last set point | The same |
| Tuning | **Adaptive tuning is on as shipped,** and changes the PID values as it runs (7.5.10) | Self-tuning was on, and was turned off |
| Output limit | 100 % as shipped (7.5.9) | 5 % |

A controller that starts by itself, after a power cut or when its thermocouple
is back, is covered by what is there: once the device has faulted the contactor
is open, so the heater has no power, and VacuumCore tells the controller to stop
when it answers.

## What was there before this goal, and what was missing

| Needed | Today |
|---|---|
| Read a floating point value | Registers are `i16` or `u16`, or a bit |
| Write one, both halves together | One request, `0x06`, of one register. Every request is 8 bytes |
| "Valid" is 1 when it is good | A `fault` signal is a bit that is on when it is bad |
| Run mode is a number | A one-bit input is one bit of a register |
| The temperature and "valid" are too far apart for one read | A `fault` signal counts only while it is on. If its own read is stale, its last value stands |
| The simulator plays it | `SIM_CONTROLLER` is the E5CC, with its registers in the heater's model |

Nothing is missing in `vc-device`, the interlocks, the behaviors, or the
screens.

## Design for this goal

### Where things live

```
catalog/omega           new: cnpt.toml
crates/vc-serial        + function 0x10 for two registers
crates/vc-config        + `f32` and `equals` in an instrument file; the new
                          catalogue file; the simulator's second controller
crates/vc-io            + a value over two registers, in and out
crates/vc-sim           + the Omega's registers on the controller's model
crates/vc-devdoc        + the two new forms on a tool's sheet
apps/vc-bench/tests     + bench_cnpt.rs; bench_heater.rs for both set-ups
tools/bench             + heater-omega
docs                    + target-setup section 14; this document
```

### A floating point register

```toml
[signal.pv]
register = 0x0210
type = "f32"
scale = { step = 0.01, unit = "°C" }
fault = ["status.input_invalid"]
```

- `f32` takes `register` and the one after it, upper half first. A read has to
  cover both.
- **The image keeps its whole numbers.** A slot is an `i32` and stays one: it
  holds the value in steps of `step`, rounded, and the signal's scale follows
  from that. An output reaches 1,000,000 steps either side of 0, which is
  ±10,000 °C at 0.01: past that a scale, which counts in 32-bit floats, could
  miss a step. No decimal places are given in the bus file.
- **A value that is no number, or is out of the slot's range, is not taken.**
  The answer that has it counts as malformed, so the read goes stale and its
  inputs are not valid. It is never turned into 0. The instrument still counts
  as answering, and its other reads go on.
- An output is written with one request, `0x10` for both registers, 13 bytes,
  which leaves the terminal in one piece. Its answer is 8 bytes and is checked
  against the address and the count.
- Not chosen: two `0x06` writes, which the controller allows. The second can be
  lost, or another request can come between them.

### A number that means a state

```toml
[signal."status.input_invalid"]
register = 0x022c
equals = 0

[signal."status.stopped"]
register = 0x0240
equals = 8
```

`equals` makes a one-bit input that is on while the whole register is that
number. It is given in place of `bit` and `type`.

### A fault bit from another read

An input whose `fault` signal is in another read is not valid while that read
is stale either. Otherwise a temperature would go on being believed after the
answer that says whether it is good has stopped coming. The E5CC has both in
one read, so nothing changes for it.

### The instrument file

`catalog/omega/cnpt.toml`, name `CNPT`. No `[[setup]]`: nothing has to be
switched on first, and nothing non-volatile is written.

| Read | Registers | Every |
|---|---|---|
| 1, the one that matters (D185) | `0x0210`, 2: the temperature | 250 ms |
| 2 | `0x0224`, 10: set point, power, valid, alarms | 500 ms |
| 3 | `0x0240`, 1: run mode | 500 ms |
| 4 | `0x0500`, 1: alarm 1 | 1 000 ms |

That is 9 requests a second, under the limit of 10 with the refreshes. The draft
had one read of 23 registers from `0x022a` to `0x0240`; the controller refused it
(exception 2, address), since it has addresses in it that the manual does not list.

**It is slower than the E5CC,** which is read every 100 ms: the contactor opens up to
a quarter of a second after a limit is passed, and not a tenth. An alarm is seen
within a second.

| Signal | From |
|---|---|
| `pv` | `0x0210`; faults: `status.input_invalid`, `status.fault` |
| `internal_sp` | `0x0224`, the set point its PID uses |
| `mv` | `0x022a`, % |
| `status.input_invalid` | `0x022c` is 0 |
| `status.alarm_1` | `0x0500`, bit 0 |
| `alarm_state`, `run_mode` | `0x022d` and `0x0240`, as numbers, to look at |
| `status.running`, `.stopped`, `.fault`, `.autotune` | `0x0240` is 6, 8, 10, 12 |
| `sp`, output | `0x0224`, refreshed every 5 s |
| `run`, output | `0x0240`: 6 for on, 8 for off, refreshed every 5 s |

- **Stop is `stop`, not `standby`,** which would turn its alarms off too.
- **`status.fault` makes the temperature not valid,** since a controller in its
  own fault mode is not controlling, whatever it reads. The device then faults
  at once and the contactor opens.

### The simulator

The heater's model stays one. What the E5CC's registers are today becomes one
of two faces on it, and the Omega's is the other: its floats, its run mode,
its limit of 23 registers, half a value refused. Losing power leaves it
stopped, as it is to be set up. `input_error` sets "valid" to 0 and the run
mode to fault. No fault is added, and no number of the E5CC's changes.

### On the bench

`tools/bench/heater-omega` has a bus file and a device file of its own, since
another instrument is on the line, and the behavior of `tools/bench/heater`.
The instrument is named `cnpt`. Limits are those of the E5CC's set-up: set
point 20 to 60 °C, contactor open at 70 °C, the controller's own alarm at 80 °C.

What a person sets on the front panel, before the heater has power:

| Setting | Menu | As shipped | Set to |
|---|---|---|---|
| Protocol | `CoMM` `SER` `PRot` | Omega | Modbus, RTU |
| Bus format | `C.PAR` `bUS.F` | RS-232 | 485 |
| Baud, parity, data, stop | `C.PAR` | 19.2, odd, 8, 1 | 9600, even, 8, 1 |
| Address | `AddR` | not stated | 1 |
| Input | `INPt` `t.C.` | not stated | K |
| Units | `RdG` `°F°C` | °C | °C |
| **Highest output** | `PId` `%HI` | **100 %** | **5 %** |
| Lowest output | `PId` `%Lo` | -100 % | 0 % |
| **Adaptive tuning** | `PId` `AdPt` | **on** | **off** |
| Power-up | `SFty` `PwoN` | runs again | **`ENbL`** on the bench's, whose menu has only `dSbL` and `ENbL` (confirm). A newer one has `wAIt` |
| Highest set point | `SFty` `SP.LM` `SP.HI` | not stated | 60.0 |
| Open thermocouple | `SEN.M` `o.CRk` | on | on |
| Sensor error latch | `SEN.M` `E.LAt` | not stated | off |
| Alarm 1 | `ALM.1` | off | above 80 °C, absolute, not latched |
| The output that drives the SSR | `oUt` `ModE` | PID | PID, with a cycle of 10 s to begin with: 0.5 s at 5 %. The relay's menu is `dtR1` |
| The other output | `oUt` `ModE` | PID | off |

- **Both outputs follow the PID as shipped,** so the one that is not used is
  turned off.
- **PID values to start from,** worked out from the E5CC's (50 °C, 80 s, 12 s)
  and Omega's formula (M5451 7.5.4), and not tried: P 2.0, I 0.025, d 24. The
  panel takes one decimal, so I is 0.1, four times that; if it overshoots, 0. A
  relay with a cycle of some seconds may want slower ones.
- **No autotune.** As with the E5CC, the manual does not say that the output
  limit holds during one.

### To find out on the bench

Without heat first. Each is written into this document and the instrument
file as it is found.

1. Which of `RX/A` and `TX/B` is +. **`RX/A`, pin 9, is +:** it goes to
   terminals 1 and 2 of the EL6021, and the other way round it did not answer (the
   user, 2026-12-31).
2. Whether it keeps up with the reads. **Yes:** 9 requests a second with no error,
   temperatures 250 to 280 ms apart (2026-12-31).
3. Whether a read is taken with addresses in it that are not listed. **No**
   (2026-12-31).
4. Which bits of `0x022d` are alarm 1 and 2.
5. What it reads with the thermocouple pulled. **A loose wire read up to 299 °C,
   and an open one -115 °C with "valid" still 1.** Its run mode is 10, fault, also
   when it is told to stop, with 0 % out (2026-12-31).
6. Whether writing "run" again to a controller that runs disturbs it. **No:** its
   output climbed through the refreshes (2026-12-31).
7. What "run" does to one that is in fault, waiting, or in its menu. Not tried;
   "stop" does stop one that waits (2026-12-31).
8. After a power cut: its run mode, and whether the set point is the stored
   one. That tells whether `0x0220` really is volatile. **It waits, mode 5, with the
   stored set point, 45.0,** so the one written to `0x0224` is not kept (2026-12-31).
9. Whether `%HI` limits a relay output too. M5451 7.5.9 says so, 7.5 names
   only pulse and analog outputs.

## Steps

- [x] **24.1 The decisions, this document, the roadmap, AGENTS.md.**
  *Check:* the user accepted the rows of what was "To settle" (2026-12-31).
- [x] **24.2 The settings it came with, the front panel, and the line, with no
  heat.** The heater's switch is off. First its settings as found are recorded in
  this document, before any is changed but what the line needs; then the user
  sets the table above. A read-only test, `bench_cnpt.rs` (written), prints the
  settings, and gives answers 1 to 5 as far as `u16` reads can: two registers
  are a float once put together.
  *Result, 2026-12-31:* recorded, set, and read back, 125 registers. The sensor error
  latch has no register and was not seen.
  *Check:* the record is complete; its temperature is what its display shows; the output limit, the
  adaptive tuning, and the power-up setting read back as set.
- [x] **24.3 The port:** `0x10`, `f32`, `equals`, and a fault bit from another
  read. The simulator's plain registers take `0x10` too. The words of two
  messages about a wrong instrument file changed, since they name the types there
  are; nothing else about the E5CC did.
  *Check:* messages against the Modbus organisation's published examples; a
  value that is no number makes its read stale; a lost answer to a `0x10` is
  sent again whole; no allocation in the task; every test of the E5CC passes
  unchanged.
- [x] **24.4 The instrument file and the simulator.** The simulated one was made to
  refuse what the real one refused.
  *Check:* the tests of `crates/vc-rt/tests/temperature.rs` that go through a
  port run on both controllers; `port_cost` before and after.
  With one E5CC, twice each: median 1.15 µs a cycle before, 1.24 and 1.27 after; 99 %
  4.3 and 4.8 before, 4.4 and 5.5 after.
- [x] **24.5 The bench set-up,** `tools/bench/heater-omega`, and its sheet;
  `bench_heater.rs` takes either set-up, by `HEATER_ON` on the real bus, and runs
  both on the simulator in CI. Its check of the output limit holds for both.
- [x] **24.6 On the bench, writes with no heat.** The heater's switch off and its
  contactor open, `it_takes_a_set_point_run_and_stop` in `bench_cnpt.rs`.
  *Result, 2026-12-31:*
  - **Set point 1 at `0x0220` is not what it controls to.** It takes a value there,
    and its PID went on with the stored 45 °C, also in run. Written to `0x0224`, the
    set point its PID uses, it follows. The file, the simulator, and a test were
    changed. The stored one stayed 45.
  - **Its own set point limit does not hold over the line:** it took 61 with a limit
    of 60. What is left is the device file's `max`, the contactor at 70 °C, and the
    controller's alarm at 80 °C.
  - Run, and 1 °C under the set point: the output stayed at 0 for 7 s, then climbed to
    its limit of 5 % in 10 s, and never above. That is faster than M5451's formula gives
    with P 2.0 and I 0.1, so I acts more strongly than was worked out.
  - Stop: 0 % read back in 0.5 s. Left in run and VacuumCore started again: told to
    stop after 2.2 s. No error on the line.
  - Not shown yet: answers 5, 7, 8, and 9, which come with step 24.7.
- [x] **24.7 On the bench, with heat.** The user at the heater's switch.
  First the output limit, answer 9: a set point of 30 °C, and off by hand if
  the output is on for more than its 5 %. Then `bench_heater`'s checks, as in step
  17.8: heat to 30 °C, the relay cuts the heat, thermocouple pulled, line
  unplugged, power cut while running, restart while running.
  *Check:* each passes, or is listed with what happened.
  *First heat, 2026-12-31* (`real_heat`, passed), P 2.0, I 0, d 24, limit 5 %, cycle
  10 s, the user at the switch: from 22.6 °C, at full output until 27.2 °C, at
  temperature after 46 s, stopped after 58 s with 32.3 °C and rising. **It overshot to
  33.0 °C** by the controller's own peak, 1 °C past the tolerance, with the output at 0
  from 29.1 °C on: the heat was in the heater already. A lower P is to be tried.
  Answer 9: the relay seems to keep the limit. By the run of 2026-12-30 at full output
  this heater takes some 17 J for 1 °C; 5 % of 100 W for 38 s is 190 J, or 11 °C, and
  it rose 10.4. The relay's own times were not measured.
  *Second heat, the same day,* P 1.0: passed, at temperature after 40 s, stopped at
  31.0 °C, 31.2 °C at the most seen after it. **But the output was rising, 2.5 % at 30.8 °C,**
  above the set point, where P alone gives 0. In both runs, wherever the output was
  between its limits, some 5.5 % more was asked for than P and D make by M5451's
  formula. Fitted with a model of the heater, that would hold it near 34.6 °C with
  P 1.0 and 32.4 with 2.0, both out of tolerance: a lower P was the wrong way. It also
  explains the quick climb of step 24.6. Measured with no heat
  (`what_its_output_is_made_of`): 3.69, 1.74, and 0.03 % at 1.74, 3.62, and 5.52 °C above
  the set point, so a constant of about 5 %, there at once and again after a stop. That is
  its highest output, so its integral seems to start full, and with I at 0 never
  empties. This firmware has no control offset in its menu (M5451 7.5.6). With a P of
  5.0 it costs 1 °C.
  *Third heat, the same day,* P 5.0, I 0, D 100, to be held for 150 s (`real_hold`):
  **failed.** At temperature after 48 s and level at 30.1 °C, then the constant 5 % kept
  its output at the limit for 16 s, and it went to 32.4 °C. After 30 s out of tolerance
  the device faulted with `deviation`, stopped the controller, and opened the contactor,
  as it should. Next: a lower output limit, which makes the constant smaller if it is
  the limit, and the heater slower.
  *Fourth, the same day,* output limit 2 %, P 2.0, I 0.1, D 24: **no heat at all.** At 2 %
  for 60 s it cooled from 25.0 to 24.4 °C, and the check for no heat stopped it. 2 % of a
  10 s cycle is 0.2 s, perhaps too short for the relay to be closed at all; whether the
  heater's switch was on is to be confirmed by the user. It fits the third heat, in
  which the temperature stood still while 1.6 to 3.4 % was asked for. At 5 % a pulse is
  0.5 s, which is 50 J, and warms this heater by nearly 3 °C. So a mechanical relay
  cannot hold it steady, whatever the gains: the heater is too strong and too light for it. That
  is the bench's, and holding 30 °C for long is no criterion of this goal.
  *Thermocouple pulled, the same day,* limit back at 5 %: the script failed, and the
  heat was cut. The loose wire read above 70 °C, so the contactor tripped on its limit
  and sent the device Off, where the script wanted Fault, and it took the Omega's own
  fault mode for not stopped. The script and the simulated controller now know both.
  **That its fault mode makes the temperature not valid is what matters here** (row 8 of
  "Settled"): by "valid" alone, -115 °C would let the contactor close.
  Run again: **passed.** Pulled while heating from 28.9 °C: `io_invalid`, 0 %, the
  contactor open and refused. Put back: valid at 27.2 °C, not seen in run again (its run
  mode is read twice a second), and nothing on until Reset.
  *Serial line unplugged, the same day:* **passed.** Lost, `io_invalid`, the contactor open
  and refused. Put back: the controller stopped, and nothing on until Reset.
  *The relay alone, the same day,* first run: **failed by the script.** With the relay told
  off at 26.0 °C the temperature rose to 32.4 °C over 48 s and then stood still, while
  5.0 % was asked for all along. Two to four pulses of 50 J before that account for the
  rise, and 5 % through a closed relay would go on at some 0.3 °C/s, so it looks cut, but
  60 s is too short to show it.
  Second run, watched for 150 s: **not decided, by the script.** Told off at 26.1 °C, it
  rose to 35.0 °C by 56 s, stood still to 90 s with 5.0 % asked for, and fell to 33.3 °C
  by 150 s. But it was above the set point of 30 °C, so from 88 s on the controller took
  its output back to 0 by itself, and most of the fall came after that. To be run again
  with the relay told off at 31 °C and a set point of 50 °C, so that 5 % is asked for
  to the end.
  Third run: **passed.** Told off at 31.1 °C, it rose to 37.0 °C by 30 s, then cooled
  without a stop to 31.4 °C at 150 s, 3.9 °C of it in the last 76 s, with 5.0 % asked for
  in every reading. The heater's switch stayed on throughout (the user).
  *VacuumCore restarted, the same day:* not yet a result. The first run did not begin, the
  heater being above 30 °C. In the second the contactor was in fault before any heat was
  asked for. The cause fits the test program, which is no real-time one: held up for
  40 ms it ran the cycles it had missed one after the other, and three cycles without an
  answer are a lost bus. Shown on the bench with everything off. It now leaves missed
  cycles out, as the runner does; held up for 60 ms it loses nothing (three runs), for
  80 ms it still does, near the 100 ms watchdog of the output terminals.
  Third run: **passed,** stopped 2.3 s after the start.
  *Power cut while running, the same day,* first run: silent for 11.8 s, then back with
  the stored set point, 45.0, and 0 % out, still 0 % 5 s later. The script's "runs again
  by itself" is not to be trusted: it looked only for "stopped". 20 °C under its set
  point it would ask for 5 % if it ran, as it did before the cut, so it seems to wait
  for a person, as set.
  Second run, with the run mode printed: **passed.** Run mode 6 before the cut; back after
  11.3 s in mode 5, which waits for a person, 0 % out, still so 5 s later. VacuumCore then
  stopped it from there. Its first reading after the cut was 0.0 °C, not marked as bad,
  and a real one came within 5 s.
  **Its display goes on showing the stored set point,** 45.0, and not the 30 it
  controlled to. A person at the panel is misled by that; the set point in force is on
  VacuumCore's screen.
- [x] **24.8 Documents:** target-setup section 14; the kind's document names
  the CNPT among its models and says that a controller may start by itself
  when power comes back; the add-device skill if it changed.
  *Check:* the user approves the assumptions that changed.
  *Written 2026-12-31:* target-setup section 14, the kind's models and two lines for the
  builder, and the skill. TEMP-A7 now says that it may also heat to a set point stored in the
  instrument, and the user approved the assumptions (2026-12-31).
  *The set point on its display:* M5451 5.3 says that it is set point 1, and M5458 that
  its present value is `0x0220`. That one and `0x0224` can be written side by side: each
  kept its own number for 19 s through refreshes, stopped, with the stored one still
  45 (`two_set_points_stopped`), and the same in run. **The display follows neither:** it stayed
  at 45.0 throughout (the user, `two_set_points_running`), so by elimination it shows the stored
  one, `0x02e2`. That is non-volatile, and M5458 wants such registers written only during
  configuration, so VacuumCore does not write it and the display stays as it is. Not tried:
  set point mode 3, "set externally" (`0x02e0`, non-volatile), which neither manual explains.
- [x] **24.9 On the target, and the version.** A pair of 30-minute runs the same day, 0.23.0 against this one with the controller on its line, judged
  as D216 says; `cargo xtask ci` and
  `cargo xtask trials --check`; version 0.24.0.
  *The timing pair is met* (2027-01-01, `docs/target-setup.md`, "The Omega on the target"):
  maxima 80 and 75 µs, 99.9 % within 57 µs in both, 0 overruns, and no error in about
  17 000 requests over 30 minutes. The version: 2027-01-01.
- [x] **24.10 The controller's own settings, before it is returned.** It gets back the
  settings it came with, from the USB stick, the stored set point of 45.0 among them, and
  they are read back against the record of 24.2. Its serial settings may stay. Part of 24.9
  until 2027-01-01; no code waits for it.
  *Done 2027-01-01.* The user loaded them from the stick, and `the_settings` read them back:
  of the 125 registers only the live temperature, peak, and valley differ from the record.
  **It needs a restart after the load:** until then `0x0440`, the read-only hardware type of
  output 3 (the analog output), read 0 in place of 4112, in two reads. After one it read
  4112, and the controller was idle with its output at 0 %. Not read, as in 24.2: the menu
  passwords, the ramp and soak programs, and the rest of output 3's settings.

24.3 to 24.5 need no controller. 24.2 comes first because its answers can change
the instrument file.

## Acceptance criteria

- With the controller on the line, `cnpt.pv` is what its display shows, to its
  last digit, and the Maintenance tab shows no timeout and no error over 10
  minutes.
- `temp.set 30` with the contactor on: it runs, its display shows 30.0, and the
  device goes Settling, then At temperature. `temp.off`: stopped within a second.
  *Its display cannot show 30.0* (24.8): it shows the stored set point. The set point in
  force is read back instead. Accepted so by the user on 2027-01-01.
- The output is never above 5 % on the bench.
- Thermocouple pulled: the device faults and the contactor opens, within the
  stale limit. Put back: nothing heats until a Reset and a new set point.
- Line unplugged while heating: `io_invalid` within the stale limit, and the
  contactor opens. Plugged in: it is told to stop.
- Its power cut while heating, for longer than the stale limit, and put back: no
  heat until a person asks for it.
- A set point is never written in halves, and no register that the manual marks
  non-volatile is written, both shown by a test on the simulator's port.
- An instrument file with `f32` on the last register of a read, with a `step` of
  0 or less, or with both `equals` and `bit` is refused, naming the signal.
- `tools/bench/heater` and its E5CC do what they did: same tests, same sheet,
  same timelines.
- Timing on the real bus as in every goal.

## Settled

Accepted by the user on 2026-12-31.

| # | Question | Answer |
|---|---|---|
| 1 | **What drives the SSR on the bench today:** the relay with a supply of its own, or the analog output? | The relay: as found, it has the PID and the analog output is off. **The user to confirm before heating** |
| 2 | Is the E5CC off the line? | Yes, one controller at a time. Both have address 1 |
| 3 | The order: this before the clean-up of the demo tool's behaviors | Yes, as the user asked for it as the next goal |
| 4 | The kind | `temperature_controller`, unchanged |
| 5 | How a float gets into the image | In steps of `step`, 0.01 °C, in the `i32` slot. The other way, a slot that can hold a float, touches everything that reads the image |
| 6 | A float that is no number | The answer is not taken, and the read goes stale |
| 7 | Stop | Run mode 8, `stop`, which keeps the controller's own alarms |
| 8 | The controller in its own fault mode | Its temperature is not valid, so the device faults |
| 9 | After a power cut | `wAIt` on its panel. As shipped it would heat again by itself if the contactor were closed |
| 10 | Its sensor error latch | Off. VacuumCore has told it to stop by then, and Reset stays in one place |
| 11 | Baud and frame | 9 600, 8E1: the terminal's stored settings stay |
| 12 | The catalogue name | `CNPT`, Omega's name for the series, since M5458 is one manual for all of it. The file says that only the CN16DPT-305-C24 was tried |
| 13 | How its settings are put back | Its own save to a USB stick before the first change, and a load at the end. The panel may not take all the digits of P, I, and D, nor show the output's rate |
| 14 | The release | 0.24.0. Files of 0.23 load unchanged |

## Risks

| Risk | Mitigation |
|---|---|
| The heater overshoots as on 2026-12-30, when 8 s at 100 % took it from 25 to 71 °C | The limit is read back in 24.2, before any heat; answer 9 is tried at 30 °C with a person at the switch; the contactor opens at 70 °C |
| There is no thermal cut-out on the bench | As before: a person at the switch, and never left heating alone |
| The mechanical relay wears, or cannot close for 5 % of a short cycle | A cycle long enough for it, chosen in 24.7. A DC pulse model would be the better buy for an SSR |
| The controller answers too slowly for the reads | Longer periods, and `stale_ms` with them; both are in files |
| The refresh of "run" upsets the PID | Answer 6, before any heat |
| Changes in the port break the E5CC | Its tests are not touched. Trying it on the real line again means wiring it back, which this goal does not plan |
| The manuals are wrong: M5458 swaps the descriptions of RTU and ASCII and has addresses out of order | Every register used is compared with the display |

## Sources

Read 2026-12-31.

- Omega, Platinum Series User's Guide, M5451: sections 3 (wiring), 6.6
  (communication), 6.7 (safety features), 7.3 to 7.5 (alarms, outputs, PID),
  8 (operating modes). https://assets.omega.com/manuals/M5451.pdf
- Omega, Platinum Series Modbus Interface, M5458/0716: sections 2 and 3.
  https://assets.omega.com/manuals/M5458.pdf
- Omega, CNPT series data sheet: outputs, isolation, "To Order".
  https://assets.dwyeromega.com/spec/CNPT_SERIES.pdf
