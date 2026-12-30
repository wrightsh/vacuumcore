# Goal 17 — Serial instruments

Status: done; steps 17.1 to 17.15 (D176 to D185), at the bench on 2026-12-30, version
0.17.0. What was not shown there is under "Where this stands". The user
answered the first round of questions on 2026-12-23: a heater is two
devices, a contactor and a controller; a chiller keeps running; a
chiller is a kind of its own, in a later goal; this goal only keeps
room for it. The table
under "To settle" says which rows are the user's. Written 2026-12-23
from the user's description: accommodate an Omron E5CC-QX2ASM-802
temperature controller, with a Beckhoff EL6021 on hand; compare the
ways to connect RS-485 devices; and allow for a chiller such as an SMC
HRZ. The table under "To settle" lists every choice as a proposal of
this document or as a question for the user. The user accepted
the proposals on 2026-12-24.

Written against the repository at 0.16.0 (Goal 16 done on the target
2026-12-23), and from public documents only (the clean-room rule):
Omron's E5CC-800 data sheet and communications manual H175, Beckhoff's
EL600x/EL602x documentation, and SMC's HRZ catalogue and operation
manual. "Sources" at the end lists them. What those documents did not
settle is marked "to check" and has a step.

## Where this stands (for whoever picks it up)

As of 2026-12-30.

- **Settled with the user:** pathway A; a heater as two devices, with
  the two interlocks under "A heater is two devices"; a chiller keeps
  running, is a kind of its own, and is not in this goal; the bench
  load is the user's cartridge heater and K-type thermocouple.
- **On the bench:** the EL6021 is on the bus at position 6. It is the
  older terminal (hardware `V00.01`, the `0x3003`/`0x3103` image, the
  `0x4073` to `0x4076` settings); "Beckhoff EL6021" below has what
  was read from it. It is stored at 9600 baud, 8E1, half duplex. A used
  E5CC-QX2ASM-802 is on its line, with a K thermocouple and a small
  cartridge heater on an SSR; no 120 Ω at the ends of a very short line.
- **Done at the bench on 2026-12-30:** the line at 9600 and 38400 baud
  (17.2a); heating, the thermocouple and the line pulled, and a power cycle
  (17.8); the timing pair (17.15).
- **The contactor** is a relay on `do.ch6`, in series with the SSR, fitted
  and tried the same day. A person also has a switch in the heater's supply.
  The relay is rated 6 A, the heater is 100 W at 110 V, some 0.9 A, and the
  contact is on the SSR's power side (the user, 2026-12-30).
- **No thermal cut-out on the bench,** by the user's decision of 2026-12-30:
  nothing in hardware acts on over-temperature there. A tool's heater still
  has one of its own.
- **Not verified:** a power cycle of the E5CC while VacuumCore polls it; everything about the
  HRZ's serial side beyond "Modicon Modbus".
- The steps were written before the bench findings and do not all
  say "older terminal"; where a step and "Beckhoff EL6021" differ,
  that section is the newer.

## Outcome

An instrument that speaks Modbus on a serial line is part of a tool as
a terminal is: described by a file, read and written through the
process image, and owned by a device with a state machine.

1. **A serial port on the bus.** The EL6021 is a terminal in the
   catalogue. A bus file says it is a port and gives its baud rate and
   frame.
2. **Modbus in the cyclic task.** A master for Modbus RTU, stepped
   once a cycle, with no allocation: one request at a time, a timeout,
   a retry, and counters.
3. **An instrument is a file, not code.** `catalog/omron/e5cc.toml`
   names the registers that are read and written and gives each a
   signal name, a type, and a scaling. The bus file places an
   instrument on a port at an address. Its registers are then signals
   like any terminal's.
4. **A temperature controller kind.** A device with a temperature
   setpoint, a temperature readback, and run and stop: Off, Settling,
   At temperature, Fault. The heater's power is another device, a
   contactor on a real digital output, and interlocks tie the two.
5. **Temperature in interlocks, trees, recipes, and logs.** A
   condition on a temperature; `until at_temperature`; a setpoint as
   a recipe value; setpoint and temperature as readings.
6. **On the simulator.** A simulated port, a simulated Modbus
   instrument behind it, and a thermal model, so that CI exercises the
   frames and the kind with no hardware.
7. **Seen on screen.** The Maintenance tab shows each port and each
   instrument: answering or lost, and its counters.
8. **Several instruments on a port, and several ports.** Each
   instrument has an address; a second line is a second terminal.
9. **Room for a chiller.** Not built here. The port, the instrument
   file, and the start-up rules are shaped so that a chiller is a
   file, a kind, and a simulator model later, with no change to them.

## Not in this goal

A chiller: its instrument file, its kind, and Modbus ASCII if it
needs it are a later goal; "Room for a chiller" says what this goal
does for it. A serial port on the host (USB or a COM port) and a
Modbus TCP gateway: compared below, left out. CompoWay/F. Modbus as a
slave. ASCII protocols of other instruments (an MKS 153E's RS-232, a
gauge controller). Editing an instrument's parameters on screen (PID,
alarms, input type): they are set on its front panel, and the kind's
document lists them. Autotune. A ramp in VacuumCore: the E5CC has an
SP ramp of its own. PID in VacuumCore on an EL3314 and a digital
output. Heating and cooling control. Multi-SP. Recording a
temperature outside a run (trends are a future goal). More than one
port type: the EL6021 and, by its file alone, its relatives.

Nothing here is a safety function, and no document says so. A heater's
over-temperature protection is a hardware limit device with its own
sensor that cuts the heater's power, outside VacuumCore and outside
the E5CC. What VacuumCore adds is equipment protection and process
correctness (AGENTS.md, safety rules).

## The hardware, from its public documents

### Omron E5CC-QX2ASM-802

| | |
|---|---|
| Control output 1 | Voltage output, for driving an SSR |
| Auxiliary outputs | 2 relays (alarms) |
| Supply | 100 to 240 VAC |
| Input | Universal: thermocouple, Pt, analog |
| Option 802 | RS-485, and one heater-burnout (CT) input |
| Event inputs | **None** on the 802 (the 801 has two and no RS-485) |
| Remote SP input, transfer output | None in the 800 series models listed |

So the only way to give this controller a setpoint from outside is
RS-485, and it has no wired RUN/STOP input. Both shape the design.

Communications (H175):

- RS-485, two-wire, half duplex. CompoWay/F or Modbus, chosen on the
  front panel. 9 600, 19 200, 38 400, or 57 600 baud. Unit number 0
  to 99.
- Modbus needs 8 data bits, with even or odd parity and 1 stop bit,
  or no parity and 2 stop bits.
- "Send data wait time": 0 to 99 ms, 20 ms by default, before it
  answers. A host waits at least 2 ms after an answer before its next
  request.
- **Registers, two-byte mode:**

  | Address | Holds |
  |---|---|
  | 2000 | PV |
  | 2001 | Status |
  | 2002 | Internal set point (after its own ramp) |
  | 2003 | Heater current 1 |
  | 2004 | MV monitor (heating) |
  | 2103 | Set point |
  | 2104 | Alarm value 1 |

- **Operation commands** are a write of one word to address 0000: a
  command code and its value. Communications writing (code 00: 00
  off, 01 on), RUN/STOP (code 01: 00 run, 01 stop), write mode (code
  04: 00 backup, 01 RAM). `01 06 00 00 01 01` stops unit 1.
- A write is refused with "operation error" while communications
  writing is off. Other errors: function code, variable address,
  variable data.
- **Write life.** In backup mode every written value goes to
  non-volatile memory, whose writes are limited; the manual
  recommends RAM write mode for frequent writes. In RAM mode a value
  is lost at power-off.
- The sections read name no host timeout: an E5CC that hears nothing
  goes on controlling at its last setpoint. To check at the bench.

Read in H175 on 2026-12-24 (step 17.6), still to be seen on an
instrument (17.8):

- **Status** (section 3-2). `2001` is its lower half: bit 2 A/D converter
  error, 6 input error, 8 control output, 10 heater burnout, 12 and 13
  alarms 1 and 2. `2407` is its upper half: bit 4 RAM write mode, 8
  stopped, 9 communications writing on.
- **Decimal point** (5-1). PV and the set points are whole numbers
  without their decimal point; `2410` holds the number of places, 0 to 3.
- **RAM write mode** needs communications writing on, and set values
  return to those in non-volatile memory at each power-up. Turning
  communications writing off saves the present values, as does going back
  to backup mode. The manual does not say in which write mode it powers
  up.

The front-panel defaults and the RS-485 terminal numbers were read in
17.14 (`docs/target-setup.md`, section 13).

### Beckhoff EL6021

- One RS-422/RS-485 channel. In the process image: 22 data bytes each
  way, a control word, and a status word. An 864-byte receive buffer
  and a 128-byte send buffer in the terminal.
- **Handshake.** To send: write up to 22 bytes and their count, toggle
  Transmit request, wait for Transmit accepted to toggle. To receive:
  the terminal toggles Receive request with a count; read, then
  toggle Receive accepted. Init request and Init accepted reset it,
  and are needed after its settings change.
- Data moves at most every second cycle: 22 bytes per 20 ms at a
  10 ms cycle, about 1 100 bytes a second. The buffers take a burst.
- Status bits: buffer full, parity error, framing error, overrun.
- Settings are CoE objects: `0x8000` from hardware 03 (baud rate up to
  115 200, data frame 8N1, 8E1, 8O1, 8N2 and more, half duplex,
  point-to-point, "transfer rate optimization", "send FIFO data
  continuous"); the older `0x4073` to `0x4076` before that. On
  hardware below 03 a startup write must be made at SafeOp to Op, not
  PreOp to SafeOp, where the IgH master makes its configured writes.
- Its relatives have the same interface: EL6022 (two channels,
  RS-422/485), EL6001 and EL6002 (RS-232), the EP6002 box. Each would
  be a catalogue file.

**The terminal on the bench,** read by the user on 2026-12-23 at
position 6:

- `ethercat slaves -v`: vendor `0x00000002`, product code
  `0x17853052`, revision number `0x00000000`, CoE with SDO info, PDO
  assignment and PDO configuration allowed, no distributed clocks,
  190 mA.
- Hardware version (`0x1009`): `V00.01`. Below 03, so Beckhoff's note
  on where startup settings must be written applies to it.
- `ethercat pdos`: the older image. RxPDO `0x1602` with `0x3003:01`
  "Ctrl", 16 bits, and `0x3003:02` to `:17`, "Data Out 0" to "21";
  TxPDO `0x1a02` with `0x3103:01` "Status", 16 bits, and `0x3103:02`
  to `:17`, "Data In 0" to "21". The 22 bytes each way are there; the
  control and status are one word each, not separate bits. Two
  smaller images can be assigned in its place (`0x1600`/`0x1a00`, 3
  data bytes; `0x1601`/`0x1a01`, 5).
- `ethercat sdos`: no `0x8000`. Settings are the older ones, each
  listed as writable in PreOp, SafeOp, and Op: `0x4073` baud rate,
  `0x4074` data frame, `0x4075` feature bits (`:01` half duplex,
  `:02` and `:03` XON/XOFF, `:04` point to point, `:05` send FIFO
  data continuous, `:06` transfer rate optimization), `0x4076`
  receive buffer full notification. Diagnostics: `0x4070` and
  `0x4071`, the bytes in the send and receive buffers; `0x4072`,
  buffer overflow, parity, framing, overrun, buffer full.
- As found, `0x4073` read 6 and `0x4074` read 3, which by Beckhoff's
  tables are 9 600 baud and 8N1, the defaults.
- **It stores its settings.** `0x4074` written as 4 from the command
  line in PreOp read back as 4, and as 4 again after a power cycle of
  the bus.

What follows from it:

- The catalogue file is written for this older terminal: `ctrl` and
  `status` as 16-bit signals, out of which the port's handshake takes
  its bits, and `baud`, `frame`, and the feature bits as parameters
  on `0x4073` to `0x4075`. A newer EL6021, with `0x8000` and the
  newer image, would be a second catalogue entry told apart by its
  revision number.
- A setting does not depend on a write at every start. At worst it
  is set once when a terminal is commissioned; VacuumCore reads it
  back at start and refuses to run a port whose terminal does not
  have the bus file's baud rate and frame (D179).
- **The bits of the two words,** from Beckhoff's "Control and status
  word", large process image. Control: 0 transmit request (toggle), 1
  receive accepted (toggle), 2 init request, 3 send continuous, 8 to 15
  the output length. Status: 0 transmit accepted (toggle), 1 receive
  request (toggle), 2 init accepted, 3 buffer full, 4 parity error, 5
  framing error, 6 overrun error, 8 to 15 the input length.
- **A changed setting needs an Init request** to take effect; the
  terminal then loads `0x4073`, `0x4074`, and `0x4075`.
- **Frames and baud rates** ("Communication features"): 7E1 1, 7O1 2,
  8N1 3, 8E1 4, 8O1 5, 8N2 11; 9 600 6, 19 200 7, 38 400 8, 57 600 9,
  115 200 10.
- **Transfer rate optimization** is on: received bytes are handed over
  after a pause of about 16 bit times, or when 22 have come, so a short
  answer usually arrives in one piece. The answer's length still
  decides where it ends.
- **In force on the line:** 9 600 and 8E1, by the time a long message
  takes (17.2).

### SMC HRZ (a chiller, as the example)

- Standard: a contact input/output connector (D-sub 25) and serial
  RS-485 (D-sub 9), protocol Modicon Modbus. Options: analog
  communication (C), DeviceNet (D).
- Over RS-485: write run/stop and the circulating fluid temperature
  setting; read the fluid temperature, flow, discharge pressure,
  resistivity (with the DI kit), alarm information, and status.
- Three modes, chosen on its panel: LOCAL; DIO REMOTE (start and stop
  by contact only, setpoint on the panel); SER REMOTE (start, stop,
  and setpoint by RS-485 only).
- Contact signals: run/stop inputs, alarm and status outputs, 24 VDC.
- **Not found in public documents read for this draft:** the HRZ's
  communication specification with its baud rate, whether it is
  Modbus ASCII or RTU, and its register addresses. SMC's HRS series
  is ASCII only; the newer HRR and HRL offer both. The design below
  therefore keeps the framing a property of the port.

## Pathways

### For the bytes: how an RS-485 line reaches VacuumCore

| # | Pathway | For | Against |
|---|---|---|---|
| A | **EL6021 on the E-bus; Modbus in the cyclic task** | On hand. One I/O path: the backend, the image, bus time, the simulator, and a lost bus all mean what they mean today. A register becomes a signal, so devices, interlocks, sheets, and the raw panel need nothing new. Bounded work per cycle | A new layer in the task. About 80 ms a request at 9 600 baud. Requests are best kept to 22 bytes |
| B | EL6021 as a byte tunnel; Modbus in a thread outside the task | Protocol code may allocate and block | The task still runs the handshake; two more rings; values reach devices from outside the image; nothing gained over A |
| C | A serial port on the host: an RS-485 COM port or a USB adapter; Modbus in a non-real-time thread | Least protocol work; a library could do it; no cycle limit on speed | A second I/O path that the cyclic task does not own and the backend trait does not describe; values enter the task through a new ring with no bus time; USB adapters drop and re-enumerate; a second cable to the PC; a new dependency; the simulator needs a second model |
| D | Ethernet: a serial device server or a Modbus TCP gateway | Instruments far from the rack; several lines | As C, plus a box to buy and configure, an IP network on a second interface (the EtherCAT one is the master's), and a socket in the service |
| E | An EtherCAT gateway that is itself the Modbus master and maps registers to PDOs | No protocol code at all: a catalogue file | Not on hand; several hundred dollars; the register map lives in the gateway's own configuration tool, outside the tool folder; a failure mode per box |
| F | The IgH master's own serial support (`ec_tty`) | Already written | As far as its documentation says it is a kernel-side interface for a kernel application; VacuumCore owns the master from user space. To confirm in 17.2; at most a public reference for the handshake, with nothing copied |

**Chosen: A** (D176). It is the only pathway in which a serial instrument
is under the rules the rest of the tool is under, and the hardware is
on the bench. C is the fallback if 17.2 finds the EL6021 cannot be
made to work under IgH; the protocol code of A is written as plain
data and a `step`, so it could be stepped from a thread too.

### For the instrument: what else could carry the same information

| Instrument | Without serial | With serial |
|---|---|---|
| E5CC-QX2ASM-802 | An alarm relay to a digital input; the heater's supply through a contactor on a digital output. No setpoint, no temperature: this model has no analog path | Everything: PV, SP, RUN/STOP, status, heater current, MV |
| HRZ | **Run/stop and alarm by contact I/O, with terminals and kinds VacuumCore has today**: a two-position device on a digital output, its alarm on a digital input, an interlock on it. Setpoint on the chiller's panel. With option C, a setpoint and a temperature on analog terminals | Setpoint, temperature, flow, pressure, alarm codes |
| A heater with no controller | An EL3314 thermocouple and an SSR on a digital output, with the loop closed in VacuumCore | |

Two things follow:

- **The chiller has a first rung that costs nothing.** Wired by
  contact, it is a two-position device today. Serial is for a tool
  that sets the fluid temperature from a recipe or logs it.
- **The E5CC needs a wire beside the serial line** (see "What off
  means"), and that wire is the "without serial" row.

Closing the loop in VacuumCore (the last row) is a different goal: it
puts a heater's control in software that can stop, where the E5CC
keeps controlling on its own. Not proposed.

## What off means

Every goal so far ends with: closing the application, `kill -9`, and
a cable pull leave every output off. A register is not an output in
that sense. After a cable pull the E5CC goes on at its last setpoint;
nothing VacuumCore owns can tell it to stop.

The rule (D177):

- **A register is what an instrument was last told.** It stands when
  the bus is lost, when the program ends, and when the line is cut.
  No document calls a register an output that goes off.
- **What must be off is switched by a real output,** and that output
  is a device of its own (the user's choice): the heater's contactor,
  a `contactor` on a digital output with a watchdog (D182). All
  off, a lost bus, `kill -9`, and a cable pull drop it as they drop
  every output. "A heater is two devices" below has the interlocks.
- **Stop is also sent, and not relied on.** On Off, on All off, and
  on a fault with `on_fault = "off"`, the port sends RUN/STOP = stop.
  It takes about a tenth of a second and can fail; the device does
  not wait for it to be Off.
- **At start, and when an instrument comes back,** the port sends its
  set-up writes (communications writing on, RAM write mode) and then
  every output register's present value, so an E5CC that was left
  running by a crash is told to stop when the program starts.
- The temperature controller's document and its tray say of every
  such device: "holds its last command when the bus is lost".

A chiller is the opposite case (the user's choice): it keeps running
when VacuumCore stops or restarts. "Room for a chiller" says what
that asks of the port.

### A heater is two devices

The user's choice, 2026-12-23. The contactor is simple, and "when is
it safe to heat" is written on it, where a person looks for it.

```toml
[[device]]
name = "k_chuck"                 # the heater's contactor
system = "chamber"
type = "contactor"              # a kind of its own since D182
output = "do.ch6"
switch_ms = 100

# Heat only with a valid temperature below a limit. A lost instrument
# has no valid temperature, so a cut serial line opens the contactor.
[[device.interlock]]
commands = ["contactor.on"]
require = [{ device = "tc_chuck", temperature_below = 250.0 }]
reason = "chuck temperature known and below 250 °C"
on_lost = "contactor.off"

[[device]]
name = "tc_chuck"                # the E5CC
system = "chamber"
type = "temperature_controller"
setpoint = "e5cc.sp"
temperature = "e5cc.pv"
run_output = "e5cc.run"

# No setpoint without power: otherwise it would only time out.
[[device.interlock]]
commands = ["temp.set"]
require = [{ device = "k_chuck", state = "on" }]
reason = "heater contactor must be closed"
on_lost = "temp.off"
```

- **What each link does.** The contactor's interlock is where the
  tool's own conditions go (water flowing, chamber closed, a
  temperature limit). When one is lost the contactor opens, and the
  controller's interlock then sends it `temp.off`, so it ends Off
  and not in a settle timeout.
- **A cut serial line.** The temperature goes stale, a condition on
  it is not met, and the contactor's trip opens it. The E5CC cannot
  be told anything and has no power to heat with.
- **A controller fault with the line good** (settle timeout,
  deviation) leaves the contactor to the tool: a behavior's
  `on_abort` or `on_hold` opens it, or keeps it for a retry.
- **In a tree:** close the contactor, then `temp.set` with `until
  at_temperature`. To rest: `temp.off`, then open the contactor.
- **Nothing forces the two interlocks to be written.** The kind's
  document gives this section as its "for the tool builder", and a
  tool sheet shows, under "Named by", whether any device's interlock
  reads the controller's temperature.
- **Hardware, outside VacuumCore:** one of the E5CC's alarm relays
  can be wired in series with the contactor's coil, so the E5CC's own
  high alarm opens it with no software. It uses the same sensor, so
  it is not the independent limit device named under "Not in this
  goal".

## Design for this goal

### Where things live

```
catalog/beckhoff        + el6021.toml
catalog/omron           new: e5cc.toml, an instrument file
crates/vc-serial        new: the port handshake, Modbus frames, the
                          master's transaction, the poll list. Plain
                          data and `step`; no bus, no clock, no
                          allocation after construction
crates/vc-config        + instrument files in the catalogue; a port
                          and instruments in a bus file; their signals
                          in the resolved bus; the kind's section and
                          keys; the temperature condition; [sim]
crates/vc-api           + DeviceKind::TemperatureController, its
                          commands, states, faults, readings; port and
                          instrument status in the snapshot; the
                          events "instrument lost" and "back"
crates/vc-device        + temperature_controller.rs
crates/vc-io            + ports between the backend and the image; the
                          simulator's port, instrument, and heater
crates/vc-rt            + stepping the ports; the kind in the device
                          loop
crates/vc-gateway       + the log entries for an instrument lost and
                          back
crates/vc-panel, apps   + the port on the Maintenance tab; the kind's
                          icon and tray
crates/vc-devdoc, docs  + the kind's document; instruments on a tool
                          sheet
tools/bench             + a set-up `heater`
```

No new dependency outside the workspace: CRC-16 and the frames are a
few dozen lines.

### Words

| Word | Meaning |
|---|---|
| Port | A terminal that carries a serial line: an EL6021 named as one in the bus file |
| Instrument | A device on a port that answers at an address: an E5CC, a chiller |
| Instrument file | A catalogue file for an instrument type: its registers as signals |
| Register signal | A signal of the process image whose value is a register of an instrument |
| Poll | One request and its answer, or its timeout |
| Round | Every read of every instrument on a port, once |
| Stale | A register signal with no good answer for longer than its limit |
| Data frame | How one byte is put on the wire: its data bits, parity, and stop bits, as in 8E1. A setting of the port (`frame` in the bus file, `0x4074` on the terminal) that every instrument on the line must share |
| Message | One Modbus request or answer: an address, a function code, data, and a check. This document also calls it a frame in places ("a frame is split", "RTU or ASCII framing"); where the two could be confused, read "message" |

### In the cyclic task

```
 1. receive process data
 2. take the bus time
 3. apply requests
 4. read inputs into image
 4a. step the ports: bytes in, answers into register signals
 5–7. trees, devices                       (unchanged)
 8. write outputs to image
 8a. step the ports: changed output registers into requests, bytes out
 9. send process data
```

- The port's raw signals (the 22 bytes each way, the control and
  status words) belong to the port and to nothing else, by the rule
  that every I/O point has one owner. They are shown on the raw panel
  and cannot be forced there while the port runs.
- A port does a bounded amount each cycle: at most 22 bytes each way,
  one CRC over at most 64 bytes, one step of one transaction.
- Nothing allocates. `no_alloc` covers a poll, a timeout, and a lost
  instrument.
- A lost bus resets the port: Init again when the bus is back, then
  each instrument's set-up writes.

### The port (`vc-serial`)

- **The handshake** is a state machine over the control and status
  signals: Init, idle, sending (toggle and wait for the accept),
  receiving (read, toggle the accept). It gives the layer above a byte
  pipe: "send these up to 22 bytes", "here are up to 22 bytes".
- **A request is at most 22 bytes** in this goal, so it leaves the
  terminal in one piece. (Modbus ASCII, for a later instrument,
  doubles a frame: its read request is 17 characters and still
  fits.) Read holding registers and write single register are 8
  bytes; a write of up to 6 registers is 21. A longer frame sent in
  two pieces could have a gap that an RTU slave takes for the end of
  the frame; the terminal's "send continuous" is the way past that,
  left for when a frame needs it.
- **An answer's end** is known from its length (the function code and
  the byte count say it), not from silence on the line, which the
  task cannot see. A CRC that fails, a wrong address, or a short
  answer at the timeout is a failed poll.
- **Framing is the port's:** `modbus-rtu` in this goal; `modbus-ascii`
  is the same transaction with another frame and check, added with
  the chiller if its specification asks for it. Instruments with
  different serial settings need different ports.
- **Timeouts and retries.** `timeout_ms` (200 by default) from the
  send being accepted; one retry; then the next poll. `gap_ms` (5 by
  default) after an answer before the next request.
- **Order.** A pending write goes before the next read, but no two
  output writes in a row hold off a read that is due: a setpoint that
  changes every cycle would otherwise stop the reads, and the
  temperature would go stale. A new value goes before any instrument's
  refresh. Reads go round the instruments in turn, one read at a time;
  an instrument's first read goes ahead once it has waited for half the
  stale limit (D185). An instrument with
  no good answer rests for one timeout, so that the others are not
  starved. One that has not answered
  for the stale limit is lost, and is then tried once a second, not
  every round, so that it does not slow the others.
- **Counters,** per instrument, in the snapshot: polls, timeouts, CRC
  errors, exceptions by code, the last round's time; per port: buffer
  full, parity, framing, and overrun as the terminal reports them.

**What it should cost, to be measured in 17.2.** At 10 ms a cycle and
9 600 baud, 8E1: the request reaches the terminal one or two cycles
after it is written (20 ms), is on the wire for 9 ms, the E5CC waits
its 20 ms, answers 15 bytes in 17 ms, and the answer is in the image
one or two cycles later: about 80 ms a poll, 12 polls a second. One
E5CC read in one request is refreshed 5 to 10 times a second. At
38 400 baud the wire time nearly goes and the cycles remain: about
50 ms. A log at 100 ms repeats values between polls, which the chart
draws as steps.

### The bus file

```toml
[[slave]]
position = 7
type = "EL6021"
name = "com"

[slave.port]
protocol = "modbus-rtu"
baud = 9600
frame = "8E1"
timeout_ms = 200

[[instrument]]
name = "tc_chuck"
port = "com"
address = 1
type = "E5CC"

[instrument.param]
decimals = 1            # as the input type is set on the front panel
```

- A slave with `[slave.port]` must be a terminal whose catalogue file
  says it can be a port. `baud` and `frame` are checked against what
  the terminal offers, then read back from the terminal before the
  cyclic thread starts; a difference stops startup and names both
  values. Nothing is written (D179).
- An instrument's signals are named `<instrument>.<signal>`
  (`tc_chuck.pv`), beside the terminals' (`ai.ch1.value`), and are
  bound in a device file the same way.
- Refused, naming the file and the key: an unknown port or type; an
  address used twice on a port; a protocol the instrument file does
  not list; a port with no instrument is a warning.
- `check_bus` and the starter file know the EL6021 as a terminal. An
  instrument cannot be found by the bus scan; that an instrument
  answers is seen on the Maintenance tab, and not answering does not
  stop startup: the signals are stale and the device says so.

### The instrument file

`catalog/omron/e5cc.toml` is the example. The keys, settled in 17.6:

| Table | Keys |
|---|---|
| (top) | `name`, `description`, `protocol` (a list; `modbus-rtu`). A catalogue file with `protocol` is an instrument's |
| `[[setup]]` | `register`, `value`: written in order at the start and when it comes back |
| `[[read]]` | The first is the one that matters, and goes first on a full line (D185). `register`, `count` (at most 29 registers), `every_ms`, `function`: `holding` (default), `input`, `coils`, `discrete` |
| `[signal.<name>]`, an input | `register`, `type` (`i16`, `u16`) or `bit`, `function`, `scale`, `fault` |
| `[signal.<name>]`, an output | `direction = "output"`, `register`, `type` or `on` and `off`, `scale`, `refresh_ms` (5 000), `at_start` (`send`, `adopt`), `readback` (an input, with `adopt`) |

`scale` is `{ raw, eng, unit }`, as a terminal's, or `{ decimals, unit }`,
where `decimals` names a parameter that the bus file must give.

- **Each read has a signal of its own,** `stale` (`stale.1`, `stale.2`
  when there are several), on while it has no recent good answer. Every
  input of that read has it among its faults, so the rule for a
  terminal's faulted input covers a stale one with no new code.
- **An input register signal** takes its value from the last good
  answer. It is in fault, as a terminal signal with a `fault` list is,
  while it is stale: no good answer for `stale_ms` (1 000 by default,
  and at least three of its read periods). A device sees it as an
  input that is not valid.
- **An output register signal** is written when its slot's value
  differs from the last value the instrument acknowledged, and again
  every `refresh_ms`, so an instrument that was power-cycled gets its
  values back. A write that is refused (an exception) is counted and
  reported, and tried again at the refresh.
- **Set-up writes** go first, at start and whenever the instrument
  answers again after being lost.
- **A read names its function,** holding registers by default, so a
  file can read input registers or coils when an instrument has them.
- **`at_start` on an output register signal:** `"send"` (the
  default) writes the slot's value when the instrument first
  answers, which stops an E5CC left running. `"adopt"` reads the
  instrument's own value first and takes it as the slot's, through a
  `readback` register the signal names; a device kind that allows it
  then begins in the state the instrument is in. No kind of this
  goal uses `"adopt"`; it is here so that a chiller needs no change
  to the port.
- **Scaling** is the catalogue's, with one addition: `decimals`, a
  count of implied decimal places taken from a parameter of the
  instrument in the bus file, since the E5CC's PV and SP are whole
  numbers whose decimal point depends on its input type.
- A slot is an `i32`; a 16-bit register fits. A 32-bit value over two
  registers has a `type` of its own when an instrument needs one.
- Written from public manuals only, with the manual and its section
  in the file's comments, as the terminal files are.

### The temperature controller kind (`temperature_controller`)

Added with the add-device skill, whose step 0 asks the user each of
the following; the tables are proposals to start from.

| Role | Direction | Required | On the E5CC |
|---|---|---|---|
| `setpoint` | analog out | yes | `sp` (2103) |
| `temperature` | analog in | yes | `pv` (2000) |
| `run_output` | digital out | yes (D181) | `run` (the RUN/STOP operation command) |
| `alarm_input` | digital in | no | An auxiliary relay on a digital input, or a status bit |
| `power` | analog in | no; shown only | `mv` (2004) |

- **Device file keys:** `min` and `max` (the setpoint's range, °C);
  `tolerance` (°C, absolute); `settle_ms`; `settle_timeout_ms`
  (minutes to hours for a heater); `deviation_ms`; `on_fault = "off"`
  or `"hold"`.
- **Commands:** `temp.set` (a value in °C), `temp.off`, `temp.reset`.
- **States:** Off, Settling, At temperature, Fault. `off` and
  `at_temperature` are settled.
- **Faults:** settle timeout; deviation while At temperature; no
  valid temperature (the instrument's input error, or its signals
  stale: the instrument is lost); the alarm input, which is a fault in
  every state, Off too, and always stops the controller (D181).
- **Outputs.** Off and Fault with `"off"`: `run_output` off, the
  setpoint left as it is. `"hold"`: both kept, for a chuck that must
  not cool in a deviation. All off: `run_output` off, sent when the
  line allows. The kind has no output on a terminal; the heater's
  power is the contactor's.
- **Readings:** temperature (a measurement), setpoint (what it was
  told), power in % where there is one.
- **Recipes:** `temp.set` is a value place; its range is `min` to
  `max`.
- **Interlocks, to review with the user as for every kind:**

  | | |
  |---|---|
  | Can be interlocked | `temp.set` |
  | Never | `temp.off`, `temp.reset` |
  | States a condition may require | `off`, `at_temperature` |
  | `on_lost` | `temp.off`; nothing to send when Off |
  | New condition form | `{ device = "h_chuck", temperature_below = 60.0 }` and `temperature_above`, with the gauge's rules: not valid is not met |

- **In `on_abort` and `on_hold`:** `temp.off`, `until off`; or left
  on, by the tree's author, where the process wants the chuck hot
  through a hold.
- **Assumptions the kind's document will carry** (Goal 16), among
  them: the instrument controls by itself and VacuumCore only sets
  it; the heater's power goes through a contactor that another device
  owns, and with it open the heater has no power, whatever the
  instrument does; the instrument keeps its last command when it
  hears nothing; its own alarms and a hardware limit, not VacuumCore,
  protect against over-temperature.

A chiller is a kind of its own, later (the user's choice): its
symbol differs, and flow, pressure, and resistivity mean nothing for
a heater. The temperature condition is written for any kind with a
temperature reading, so a chiller's can be named in an interlock the
same way.

### The simulator

- **A simulated port** behind the simulator's EL6021: it runs the
  terminal's side of the handshake on the same signals, so the task's
  port code is the code under test.
- **A simulated instrument** behind it: a register table and the
  Modbus slave's side of a frame, with the E5CC's operation commands
  and its refusal while communications writing is off.
- **A heater model** in the bus file's `[sim]` section:

  ```toml
  [[sim.heater]]
  instrument = "tc_chuck"
  enable = "do.ch6"        # the contactor's output: no heat without it
  ambient_c = 22.0
  max_c = 400.0            # where it would settle at full power
  time_constant_s = 120.0
  ```

  The simulated controller drives PV toward SP, first order, while it
  is in RUN and the enable signal is on, and toward ambient otherwise.
- **Faults to play:** no answer; an answer with a bad CRC; an
  exception; an answer late by a time; an input error bit; the
  instrument power-cycled (its RAM values and RUN state gone).

### Screens

- **Maintenance tab:** under the raw panel, a row per port and per
  instrument: answering or lost, the counters, the last round's time.
  Register signals are in the raw panel like any signals, an input
  marked when it is stale.
- **Manual tab:** the kind's icon and tray: state, setpoint,
  temperature, output, the fault. The add-device skill asks whether
  the user's icon set has one.
- **Alarms and the log:** "instrument lost" and "instrument back" as
  events on the ring, logged with the port, the instrument, and the
  counters, as a trip is.

### On the bench

- The E5CC on the EL6021, two wires and a common, terminated at both
  ends; the E5CC set to Modbus, 9 600, 8 bits, even parity, 1 stop
  bit, unit 1.
- The user's K-type thermocouple on its input, and a small cartridge
  heater through an SSR on its voltage output. This is a real load,
  the first on the bench (the bench rule so far is indicator loads),
  so step 17.8 settles, before power is on: the heater's wattage and
  what it is mounted in; the SSR; the contactor, driven by the EL2008
  or an EL2624 relay within its rating, not carrying the heater's
  current itself unless the rating allows; and a thermal cut-out on
  the heater block.
- `tools/bench/heater`: the bus file with the port and the
  instrument, and a device file with the contactor and the
  controller, as under "A heater is two devices".
- **The E5CC arrives some days after the terminal.** Until then: the
  handshake with the terminal wired back on itself (transmit pair to
  receive pair, point to point), which needs no instrument; and
  everything on the simulator.

### Several instruments, several ports

- **On one port:** RS-485 is a bus. Each instrument has its own
  address, and the port polls them in turn. Two or three E5CCs on the
  one EL6021 is the ordinary case.
- **What it costs:** the round is the sum of the polls. At about
  80 ms a poll, three E5CCs with one read each are each refreshed
  about four times a second at 9 600 baud, and about six at 38 400.
  A write waits for at most the poll in hand.
- **One set of serial settings per port:** baud rate, frame, and
  RTU or ASCII. Instruments that cannot agree need a port each: a
  second EL6021, or an EL6022 with two channels. Nothing limits the
  number of ports.
- **A lost instrument** is tried once a second and does not hold up
  the others.
- **The line itself:** a daisy chain, terminated at both ends, with
  each instrument's unit number set on its panel before it joins.

### Room for a chiller

Not built in this goal. What is decided here so that it fits later:

| Decision now | Why a chiller needs it |
|---|---|
| Framing belongs to the port; the transaction does not know it | An SMC chiller may speak Modbus ASCII with 7 data bits. Then it is a second frame in `vc-serial` and a port of its own |
| An instrument file is data: reads with a function, bits, scaling | `catalog/smc/hrz.toml` is a file, once SMC's communication specification is in hand |
| `at_start = "adopt"` and `readback` on an output register | A chiller keeps running through a restart (the user's choice): the port must take its run state from it, not send stop |
| A kind may begin in the state its instrument is in | The chiller kind begins Running when the chiller runs, as the turbo pump begins in a rundown (D174) |
| A register is not an output; All off sends what it can | All off does not have to stop a chiller: its kind says what All off does to it, and its document says so |
| The temperature condition is for any kind with a temperature | "RF on only while the coolant is below 30 °C" |
| A kind per instrument family, each with its icon | Flow, discharge pressure, and resistivity are the chiller's readings, not options on a heater |
| Several ports | The chiller's own line |

- **By contact, with no code, today:** an HRZ in DIO REMOTE is a
  two-position device on a digital output with its alarm on a
  digital input. It stops when the output drops, so it suits a tool
  where that is wanted; it gives no setpoint and no temperature.
- **One thing a chiller would add to the rules:** a device that All
  off leaves running. AGENTS.md's "outputs default to off" stays true
  of outputs; the chiller's goal writes the decision for a register
  that is kept.

### Files that change

- New: `catalog/beckhoff/el6021.toml`, `catalog/omron/e5cc.toml`,
  `crates/vc-serial`, the kind's three files under `docs/devices/`,
  `tools/bench/heater`.
- A bus file gains `[slave.port]`, `[[instrument]]`, and
  `[[sim.heater]]`; a device file gains the kind and the temperature
  condition. Every file of 0.16 loads unchanged.
- The release is 0.17.0.

### Tests

- `vc-serial`, with no bus: the handshake against a scripted
  terminal, each toggle and Init; CRC-16 against the standard's
  examples; a read, a write, an exception, a short answer, a bad CRC,
  a timeout and its retry; a write before a read; the round with one
  instrument lost; a read whose answer would not fit refused when the
  poll list is built; `no_alloc`.
- `vc-config`: the EL6021's file; an instrument file and each
  refusal; a bus file with a port and instruments, each refusal with
  the file and the key; `decimals`; every shipped file still loads.
- `vc-io` and `vc-rt`, on the simulator: PV in a device within one
  round of the register changing; SP written on a change and at the
  refresh; stale after the limit and good again on an answer; the
  set-up writes after a power cycle; a lost bus resets the port.
- `vc-device`: the kind's state machine, each fault, each `on_fault`.
- The kind's scenarios and document (`cargo xtask device-docs
  --check`).
- Screens with `egui_kittest`, by label.

## Steps

- [x] **17.1 Decisions and this document.** The questions below; D176
  onward; the roadmap; AGENTS.md's scope rule.
  *Check:* the user has accepted or changed each row of "To settle".
  *Done 2026-12-24:* the user accepted every proposal, chose the bench
  set-up only (row 9), and chose to refuse a port whose stored settings
  differ (row 8b). D176 to D180, the roadmap, and AGENTS.md's scope rule.
- [x] **17.2 The terminal, before the design is built on it.** At the
  bench, with no instrument: a throwaway example beside
  `vc-igh-sys`'s that runs the handshake with the terminal wired back
  on itself and counts the cycles a byte takes; that its stored
  settings are in force in Op; what the IgH master offers for serial
  terminals.
  *Check:* bytes sent come back. If the EL6021 cannot be made to
  work under IgH, this document is changed to pathway C before
  anything else is written.
  *So far (2026-12-23):* the terminal's identity, image, objects,
  and hardware version are read, and it keeps a setting through a
  power cycle ("Beckhoff EL6021" above).
  *Done 2026-12-24:* `serial_loopback`, in `vc-igh-sys`'s examples, with
  1 (TxD+) wired to 2 (RxD+) and 5 (TxD-) to 6 (RxD-). Twenty messages of
  each length; every byte came back, with no error bit. Cycles from the
  request, and the time to the last byte:

  | Bytes | Accepted | First back, 10 ms | Last back, 10 ms | At 5 ms | At 2 ms |
  |---|---|---|---|---|---|
  | 1 | 4 | 4 | 4, 40 ms | 20 ms | 10 ms |
  | 8 | 4 | 5 | 5, 50 ms | 30 ms | 18 ms |
  | 15 | 4 | 5 to 6 | 5 to 6, 51 ms | 35 ms | 26 ms |
  | 22 | 4 | 6 | 6, 60 ms | 45 ms | 32 ms |
  | 110 | 4 | 6 | 22, 220 ms | 145 ms | 134 ms |

  - Init is accepted after 4 cycles and released after 4 more. Every
    answer of the terminal takes 4 cycles whatever the cycle time, not the
    two of Beckhoff's rate: at 10 ms that is 22 bytes per 40 ms, about 550
    a second. A poll at 10 ms and 9 600 baud is now reckoned at about
    100 ms, not 80; the E5CC shows it (17.2a).
  - The stored settings are in force in Op: at 2 ms the 88 bytes between
    the last two rows took 102 ms, where 9 600 8E1 needs 101 and 8N1 92.
  - A terminal that has just left Op refuses CoE for a moment
    (`Input/output error`). The check of the stored settings at start
    (D179) must try again for a few seconds, or a quick restart fails.
  - The IgH master's serial support (`ectty.h`) is a kernel-side
    interface, so pathway F is out.
  - The feature bits were put back: half duplex on, point to point off.
- [x] **17.2a The E5CC on the line,** when it arrives: the same
  example reads PV; the time of a poll at 9 600 and at 38 400.
  *Check:* PV on the terminal's screen and on the E5CC agree. Steps
  17.3 to 17.7 do not wait for this.
  *Done 2026-12-30:* a used E5CC-QX2ASM-802 answers at 9 600, 8E1,
  read by the cyclic task's own port code (`bench_e5cc`, in `vc-bench`'s
  tests), on a short line without termination. 273 requests, no timeout,
  no CRC, parity, or framing error, nothing refused. 208 requests in
  20 s, so about 96 ms a poll, where 100 was reckoned; a new temperature
  every 100 to 250 ms, once 410. The set-up writes were taken: writing on,
  RAM mode, stopped. PV read 37.0 falling to 35.8 °C.
  Its alarms were on: both are type 2, upper limit from the set point,
  with the value 0. `tools/bench/heater` took alarm 1 as a fault; it takes
  alarm 2 now, because the panel of an 802 does not show alarm 1's type, and
  alarm 2 must be set there first (`docs/target-setup.md`, section 13).
  PV read 18.0 to 18.1 °C where the panel had shown 17.7 a few minutes
  before, at room temperature.
  At 38 400, both ends changed for it, on the same line: 291 requests, no
  timeout and no error. 222 requests in 20 s, which is about all that the
  instrument file asks for, so a poll takes 90 ms at most; a new temperature
  every 90 to 190 ms, where 9 600 had 100 to 250 and once 410. The bench
  stays at 9 600.
- [x] **17.3 The EL6021 in the catalogue:** its signals and
  parameters, for the older terminal; the starter file; the
  simulator's terminal.
  *Done 2026-12-24:* `catalog/beckhoff/el6021.toml`, with a `[port]`
  section that names the handshake's signals and the stored baud rate and
  frame. Those two are not `param`s, so no bus file can write them (D179).
  The simulator takes the terminal as it takes any; its side of the
  handshake comes with the simulated port (17.7).
- [x] **17.4 `vc-serial`, the handshake.**
  *Check:* its tests.
  *Done 2026-12-24:* `Handshake`, with `step`, `send`, and counters. It
  initialises the terminal at the start, after a reset, and when a step
  of the handshake has no answer for 1 s. Tested against a scripted
  terminal that answers after 1 and after 4 cycles; not yet run against
  the real one, which comes with 17.7.
- [x] **17.5 `vc-serial`, Modbus RTU:** frames, the transaction, the
  poll list, counters.
  *Check:* its tests, `no_alloc` included.
  *Done 2026-12-24:* `rtu` (messages), `Master` (the poll list), and
  `Port` (the handshake and the master, stepped twice a cycle). Tested
  against scripted instruments behind the scripted terminal; not yet in
  the cyclic task or on the bench. What was settled in writing it:

  - Every request is 8 bytes: reads (functions 1 to 4) and write single
    register. No instrument of this goal needs a write of several. A read
    is at most 29 registers, so that an answer is at most 64 bytes.
  - The timeout runs again from each piece of an answer, so a long answer
    at a low baud rate is not cut off. After a bad answer the line is
    left for one timeout before the retry, and what comes is thrown away.
  - Reads and output writes take turns when both are due (see "The
    port"). Within an instrument the outputs take turns too, so a ramp of
    the setpoint does not hold off a stop: under half a second in the
    test.
  - A refused output write makes the instrument's set-up be sent again:
    it may have been power-cycled too briefly to be lost.
  - When the terminal itself takes no request, every instrument on the
    port becomes lost.
  - `at_start = "adopt"` is left to 17.13, whose test it is.
- [x] **17.6 Instrument files and the bus file:** parse, check,
  resolve to signals.
  *Done 2026-12-24:* the E5CC's file, written from H175;
  `[slave.port]` and `[[instrument]]`; registers as signals after those
  of the terminals, so every index of 0.16 stays. A port's own signals
  cannot be bound to a device or played by a simulator model. Until 17.7
  the applications refuse to run a bus with a port: nothing would poll
  it, and its registers would read 0 and look valid.
- [x] **17.7 Ports in the task and the simulator:** the two port
  steps, stale signals, the snapshot, the events; the simulated port,
  instrument, and heater.
  *Check:* the task tests on the simulator.
  *Done 2026-12-24:* `vc_io::Ports`, stepped by the cyclic task after the
  inputs are read and before the outputs are written; the simulated
  terminal, line, and E5CC (`sim_port.rs`), with `[[sim.heater]]`; the
  events, logged as `instrument` with `lost` or `back`; the check of the
  stored settings (D179), which asks a terminal for up to 5 s, since one
  just let go by another program refuses at first. `--sim-instrument`
  plays the faults from the command line. The applications run a bus with
  a port. What was found and settled:

  - Two faults in 17.5's master, found by the task tests with two E5CCs on
    a port and one of them silent. A retry was taken for a request that
    the terminal had refused, which made every instrument on the port
    lost for a moment. And an instrument kept the line for all of its
    reads, so a silent one with three made its neighbour stale. Now the
    turn passes with each read, and an instrument with no good answer
    rests for one timeout.
  - The port's outputs are refused to everyone else (`owned by a serial
    port`), and the raw panel shows them read-only.
  - When the program ends, stop is not sent: the 3 shutdown cycles are
    30 ms, and a write takes about 100 ms. The contactor drops, as D177
    wants. An E5CC left in RUN is told to stop at the next start.
  - An instrument type other than the E5CC is simulated as registers that
    keep what is written.
  - **Cost** of the two port steps, with
    `cargo run --release -p vc-io --example port_cost`, on the isolated
    core, without real-time priority, against the simulator:

    | Ports × E5CCs | One cycle after another, median | Every 10 ms, median | 99 % | Longest |
    |---|---|---|---|---|
    | 1 × 1 | 0.16 µs | 12 µs | 54 µs | 75 µs |
    | 4 × 4 | 1.6 µs | 82 µs | 170 µs | 209 µs |

    Nearly all of it is the cold caches of a core that has slept. One port
    takes less than 1 % of a 10 ms cycle.
  - Not checked: the port's code and the settings check on the real
    terminal.
- [x] **17.8 The E5CC's file, on the bench:** the status bits and the
  decimal point from the manual and the bench; the heater's wiring
  and its thermal cut-out, before power; PV read, SP written, RUN and
  STOP, the set-up writes after a power cycle. Also whether an E5CC
  that loses power for less than the stale limit comes back in backup
  write mode with nothing refused: every refresh would then write its
  non-volatile memory. `status.ram_mode` shows it; if so, the set-up is
  sent again when that bit goes off. And that `decimal_point` agrees
  with the bus file's `decimals`, which could then be checked at run
  time.
  *Check:* from the raw panel, with no device yet.
  *So far (2026-12-30),* stopped and with no heat: set points of 30.0 and
  45.5 °C were taken; 61.0 was refused with exception 3, the highest set
  point on its panel being 60.0, and the one before it stayed.
  `decimal_point` is 1, as in the bus file. The bench has no contactor yet: a
  person has a switch in the heater's supply. The bench files are lowered to
  60 °C (set point), 70 (contactor), and 80 (alarm 2, on the panel). Open:
  the thermal cut-out (heat was tried next, below).
  After a power cycle with nothing of VacuumCore's running, read before
  anything was written: stopped, RAM write mode and communications writing
  still on, output 0 %. The set point was 30.0, the last one given on its
  panel, and not the 0.0 written over the line: that one was in RAM only.
  Not tried: a power cycle while it runs, and one shorter than the stale
  limit while VacuumCore polls it.
  RUN was taken (`bench_heater`): the E5CC put out 100 % and went back to
  STOP. In the first run the heater's switch was off, and the test gave up
  after 20 s without warming, as it should. In the next, from 24.9 °C to a
  set point of 30.0, some 8 s of full output overshot: 32 °C when the output
  went to 0 %, 45 °C, where the test gave up, some 7 s later, and 71 °C at
  the thermocouple within about a minute, stopped and at 0 % all the while.
  The stored PID values (6.7 °C, 103, 18) do not suit this heater, and the
  contactor's limit and alarm 2 act too late to hold a temperature back once
  the heat is in. The PID values were the same before the power cycle and
  after the heat, so neither changed them. Self-tuning (`2D15`) is on, which
  is Omron's default: a set point more than about 15 °C away can start it,
  with a step of the output. Before more heat: self-tuning off and a low MV
  upper limit (`2A05`, 100.0 % now), on the panel.
  A model fitted to the next run (two lags of 4 and 18 s, a time constant of
  173 s, 0.09 °C/s for each %; 0.04 °C rms): 60 °C needs 2.5 to 4 %, and 5 %
  for good would level off at 70 to 100 °C. The upper figure is the fit's and
  the lower one agrees better with the run at full output.
  With self-tuning off and the MV upper limit at 5.0 %, from 22.7 °C to a set
  point of 30.0 (`bench_heater`, passed): Settling, then At temperature after
  104 s, at 28.3 °C, inside the tolerance of 2 °C. The hottest was 28.4 when
  it was told to stop, so it had not reached 30: the output came in short
  pushes with the stored PID values. `temp.off` was read back as stopped, at
  0 %, after 0.75 s.
  Two wires taken off while it was told to heat, each put back within the
  same run (`bench_heater`, run by the user, both passed):
  - One wire of the thermocouple: Fault, the contactor's output off, and the
    E5CC stopped at 0 %. The fault was `Alarm` and not `IoInvalid`, as the
    criterion below has it: with the thermocouple open the E5CC's reading
    most likely runs up through alarm 2's 80 °C before it calls the sensor
    open, and the device takes what comes first. The temperature is shown as
    not known all the same. Left so; a finding, not a fault in the tool.
  - One wire of the serial line: Fault with `IoInvalid`, the instrument lost,
    and the contactor's output off. Connected again, the E5CC said it was
    stopped, and nothing had started by itself. Run a second time, for its
    lamp: STOP came on only when the line was back, so it runs on without
    the line, as assumed (D177).
  In both the contactor's output could not be switched on without a reading,
  and Reset led to Off.
  Left in RUN with VacuumCore gone, and its power cycled with nobody writing
  to it (`bench_heater`, run by the user, the heater's switch off): it ran on
  at 5 % until then, and came back stopped, at 0 %, in RAM write mode, 6.2 s
  after it went silent, and was still stopped 5 s later. So RUN sent in RAM
  mode was not kept. Not known: whether it is a setting of this E5CC, and
  what it does after RUN given on its panel; the contactor stays what is
  relied on. RAM write mode is kept through a power-up, so refreshes do not
  reach its non-volatile memory, and the set-up need not be sent again when
  `status.ram_mode` goes off.
  Left in RUN again, with no power cycle, and VacuumCore started: it said
  that it was stopped 3.7 s after the start, 2.4 s of it on the bus.
  Open: PID values for this heater. Its autotune is not used: the manuals
  read do not say that the MV upper limit holds during it. To try first, from
  the model: P 80.0 °C, I 150 s, D 12 s. The model with the stored values does
  not show the short pushes that the E5CC made, so its own rule is not the
  model's, and the values are a start.
  Tried, from 20.6 °C to 30.0 (`bench_heater`, failed on its limit of 180 s):
  smooth, and too slow. The output began at 4.2 %, went to 0 by 30 s, and then
  stayed near 1 %; 28.1 °C after 180 s, still rising, with no overshoot. One
  model does not fit both runs well (0.6 °C rms), so what it says of other
  values is a guide only.
  Then P 50.0 °C, I 80 s, D 12 s, from 24.9 °C (passed): a smooth output, At
  temperature after 60 s at 28.3 °C, and 28.5 °C and rising 10 s later, when
  the test ended. No overshoot seen, but it was not run long enough to reach
  30. Good enough for the bench; these stay on the E5CC, and a heater in
  another mounting is tuned again.
  The contactor, a relay on `do.ch6` in series with the SSR, was fitted later
  that day (`bench_heater`, `real_relay_cuts_the_heat`, run by the user,
  passed): through it the heater went from 19.9 to 26.0 °C. Then it was
  dropped with the E5CC left in RUN and nobody to stop it. The temperature
  rose to 26.4 °C and fell to 25.6 at 60 s, while the E5CC asked for more and
  more, 5.0 % for the last 30 s: the relay alone cuts the heat. The pulled
  wires, above, were tried before it was fitted, and looked at its output only.
  The thermal cut-out was left out for the bench by the user.
- [x] **17.9 The kind: state machine, device file, simulator.** The
  add-device skill, as far as the cyclic task.
  *Done 2026-12-24 (D181):* `crates/vc-device/src/temperature.rs`, the
  device-file section, and the task, tested on the simulated E5CC and
  heater (`crates/vc-rt/tests/temperature.rs`). The bench set-up
  `tools/bench/heater`: the contactor, the controller, and the interlock
  that ties them. The tests and the CI ask for a kind in every table, so
  parts of 17.10 and 17.12 came with it: the interlock and trip tables,
  the commands in behaviors and recipes, the readings, an icon and tray,
  and the kind's document. Left to 17.10: the `temperature_below` and
  `temperature_above` conditions, the contactor's interlock that needs
  them, a behavior, and the user's look at the screen. The document's
  assumptions wait for the user's approval (17.12).
- [x] **17.9a The contactor as a kind of its own** (D182), asked for by
  the user after the first look at 17.9 on the simulator.
  *Done 2026-12-24:* `crates/vc-device/src/contactor.rs`, on the
  two-position device; its switch icon and On and Off in the tray; the
  bench heater uses it. No real contactor has been tried.
- [x] **17.10 The kind: interlocks, trips, the temperature condition,
  behaviors, readings, icon and tray.** The rest of the skill.
  *Check:* commanded from the Manual tab on the simulator and on the
  bench.
  *Done 2026-12-24 on the simulator; the bench waits for the E5CC (17.8):*
  `temperature_below` and `temperature_above` in interlocks and in
  behaviors, where a recipe parameter or a setting can stand for the
  number, `min` to `max`. A temperature that is not known meets neither.
  The code has one condition for a gauge's pressure and a temperature
  (`Condition::Threshold`, `DeviceStatus::within`); only the words in the
  files differ, so that neither can be taken for the other. The behavior
  editor offers "temperature" beside the states. `tools/bench/heater`:
  the contactor needs a temperature below 160 °C and opens when it is
  higher or not known, which nobody can override (D183), and a behavior heats, soaks, and cools down. The
  contactor stands before the controller in the file, so it opens one
  cycle after the reading.
- [x] **17.11 The Maintenance tab:** ports and instruments.
  *Check:* the screen tests; the user looks at it.
  *Done 2026-12-24 on the simulator; the user looked at it with the E5CC
  answering and silent:*
  under the terminals, a "Serial ports" table (how many of its
  instruments answer, starts of the terminal, its errors) and an
  "Instruments" table (answering or lost, the time between its last two
  answers, requests, and each way one can fail). `vc-bench` draws the
  same panel, so it has them too. An instrument's status bits are now
  marked `stale` as its values are, and the mark is that word: it was
  the number of the read. The bytes of the port's handshake are folded
  away under "Port data", and status bits go on to a next line where they
  ran off the window. Nothing in the cyclic task has changed.
- [x] **17.12 The kind's document,** with the document-device skill;
  instruments on a tool sheet.
  *Check:* the user approves the assumptions.
  *Done 2026-12-24:* the documents of both kinds came with 17.9 and
  17.9a, and the user approved them then; nothing in them has changed. A
  tool sheet now has a part for each serial port, after the devices: the
  line's settings and that they are checked and not set (D179), that what
  is written is a message and not an output (D177), and for each
  instrument its address, decimal places, when it is lost, what is
  written to it first, and a table of its registers with the devices that
  use them. A tool with no port has the sheet it had. The E5CC's registers
  are from its manual and have not been read from a real one (17.8).
- [x] **17.13 Two instruments, and the room for a chiller.** On the
  simulator: two E5CCs on one port, and a second port; an output
  register with `at_start = "adopt"`, in the port's tests only. The
  contact example for a chiller in `docs/target-setup.md`; a note in
  the roadmap's "Later" for the chiller's goal.
  *Check:* the task tests; one simulated instrument lost does not
  slow the other.
  *Done 2026-12-24, on the simulator:* with one of two lost, the other
  gets no fewer requests than with both well, and an instrument on
  another port is polled exactly as before. `at_start = "adopt"` and
  `readback` are in the instrument file and the port, used by a made-up
  instrument in the tests and by no real one; no kind of device can be
  given such a register yet (D184). The contact example is section 12 of
  `docs/target-setup.md`.
  *Found, and changed (D185): a line with three E5CCs let temperatures go
  stale.* The slow reads and the refreshes of all the instruments fell
  together ahead of the temperature, and a stale temperature faults a
  controller that is running. The user chose to put the temperature first.
  The longest time between two readings of it, all instruments well, in
  60 s on the simulator:

  | E5CCs on the line | Before | Now | Everything fresh, with `stale_ms` |
  |---|---|---|---|
  | 1 | 460 ms | 460 ms | 1 000 (the default) |
  | 2 | 840 ms | 570 ms | 1 000 |
  | 3 | 1 030 ms, stale | 580 ms | 1 000 |
  | 4 | 1 390 ms, stale | 1 060 ms | 2 000 |
  | 5 | 1 670 ms, stale | 1 590 ms | 3 000; better a second port |

  "Now" is with the `stale_ms` of its row. With four at 1 000 ms the temperatures stay fresh, but the status bits
  that are read once a second do not. A request takes about 100 ms, most of
  it the terminal's handshake, so a faster baud rate would help little.
- [x] **17.14 Documents:** architecture (a section "Serial
  instruments" and the two steps in the task's list); AGENTS.md (the
  rule on registers and outputs; the scope rule); the add-device
  skill (a kind on register signals); `docs/target-setup.md` (wiring,
  the terminal's settings, the E5CC's front-panel parameters).
  *Done 2026-12-24.* The wiring and the panel's settings are from Omron's
  H175-E1-17 and Beckhoff's 6.2.0, read that day, and not yet tried
  (`docs/target-setup.md`, section 13). The isolated CPU there is now the
  one the bench has, 5. Found while reading:
  - **The E5CC is shipped with input type 5,** K in whole degrees, where the
    bench's bus file has `decimals = 1`: it must be set to type 6 first.
  - **Half duplex was not checked at the start.** The terminal's object
    `0x4075:01` is off by Beckhoff's default. When it is off the terminal
    hears its own requests, and a Modbus write is answered by its own
    repetition: every write would look taken, a stop too, with no instrument
    on the line. The bench terminal has it on. At the user's word it is now
    checked with the baud rate and the frame (D179). Tested without the
    terminal; the first start at the bench shows it (17.2a).
- [x] **17.15 On the target.** The version, 0.17.0.
  *Check:* the acceptance criteria below.
  *Timing done 2026-12-30:* the pair is met by D216 (0 overruns, 77 and 78 µs,
  the 99.9 % level 52 and 55 µs), the line unplugged and back during the second
  run and both logged. The first try at the second run was lost to the lock
  screen, which showed that the log's last entries are lost when the program is
  ended while the window is not drawn. Both are in `docs/target-setup.md`,
  "Serial instruments on the target".
  Of the criteria below, not shown on the real E5CC: the power cycle with RUN
  set, while VacuumCore polls it (it came back stopped with nobody writing to
  it), and refusals and trips that go by the contactor's state. Those pass on
  the simulator only.

## Acceptance criteria

The port:

- With the E5CC on the EL6021, `tc_chuck.pv` on the raw panel follows
  the E5CC's display within half a second, and the Maintenance tab
  shows the instrument answering with no timeouts over 10 minutes.
- Unplugging the serial line: the instrument is "lost" within
  `stale_ms` plus one timeout, its inputs are marked stale, the log
  has the entry, and the task's timing is unchanged. Plugging it in:
  "back", the set-up writes are sent, and the values are good again.
- Power-cycling the E5CC with a setpoint of 80 °C and RUN: when it
  answers again it is given communications writing, RAM mode, the
  setpoint, and RUN, without a person.
- A bus file with two instruments at one address, an unknown
  instrument type, or a frame the terminal does not offer stops
  startup with the file and the key.
- On the simulator, an instrument made to answer with a bad CRC one
  time in ten shows the count and no stale signal.

The kind:

- With the contactor open, `temp.set 80` is refused with the
  interlock's reason. With it closed: RUN, Settling, then At
  temperature when the temperature has stayed within tolerance for
  the settle time.
- Opening the contactor while At temperature sends `temp.off`: the
  controller ends Off, with no fault.
- A setpoint outside `min` to `max` is refused with the range.
- Pulling the thermocouple: Fault with "no valid temperature", and
  the contactor's trip opens it.
- Unplugging the serial line while At temperature: the same fault
  after the stale limit, the contactor opened by its trip, and the
  E5CC, which cannot be told, has no heater power.
- `temp.off`: STOP on the E5CC's display within a second.
- Two simulated E5CCs on one port: both are read; with one lost, the
  other's round is no more than a poll longer.
- An interlock `temperature_below = 60.0` on the vent valve refuses
  the open while the chuck is hot, and while the temperature is not
  valid.
- A behavior's `temp.set {temperature}` with `until at_temperature`
  takes a recipe value, and the run file has the setpoint and the
  temperature.

Off:

- Closing the application, `kill -9`, and a cable pull on EtherCAT
  leave every output off, the heater's contactor among them, as in
  Goals 2 to 16. The E5CC's display may still show RUN; the kind's
  document says so.
- Starting the application after a `kill -9` with the E5CC in RUN:
  it is told STOP within the first seconds.

Documents:

- `docs/devices/temperature_controller.md` passes `--check` and
  answers, without the code: what each output is after each fault for
  each `on_fault`; what a lost instrument does; what the kind assumes
  about the heater's power.

Timing and faults:

- Two 30-minute runs on one day, as in D82 and D165: one on 0.16,
  one on 0.17 with the port polling and the E5CC unplugged and
  plugged in during the run. 0 overruns, and a maximum latency within
  the spread D165 allows.

## To settle

"Chose" is the user's answer; "Accepted" is this document's proposal,
accepted by the user on 2026-12-24. Nothing is open but the wiring of
row 8.

| # | Question | Proposal | How |
|---|---|---|---|
| 1 | The pathway for the bytes | A: the EL6021, Modbus in the cyclic task | Accepted |
| 2 | Registers as signals of the process image, described by an instrument file in the catalogue | Yes | Accepted |
| 3 | A register is not an output; what must be off is a real output | The heater's contactor on a digital output; STOP over serial is sent and not relied on | Chose |
| 4 | Where the contactor is | A device of its own, a two-position device, with the interlocks for when it is safe to heat; the controller has no enable output | Chose (the user's idea) |
| 4a | How the two are tied | The contactor requires a valid temperature below a limit and opens when it is lost; `temp.set` requires the contactor closed and goes off when it opens | Accepted |
| 5 | One kind for a heater's controller and a chiller | Separate kinds, each with its own symbol; the chiller's extra readings in a later goal | Chose |
| 6 | What a chiller does when VacuumCore stops or restarts | Keeps running | Chose |
| 7 | How much of the chiller is in this goal | None of it; the decisions under "Room for a chiller", and `"adopt"` in the port's tests | Chose |
| 8 | The bench load on the E5CC's output | The user's cartridge heater and K-type thermocouple; the wiring and a thermal cut-out settled in 17.8 before power | Chose; the wiring open |
| 8a | Several instruments on a port; a lost one tried once a second | Yes | Accepted |
| 8b | A port whose terminal's stored baud rate or frame differs from the bus file | Refused at start, naming both | Chose |
| 9 | The demo tool: a heated chuck in `tools/rie`, or the bench set-up only | The bench set-up only | Chose |
| 10 | Modbus RTU only, 16-bit registers, requests of at most 22 bytes | Yes; ASCII with the chiller | Accepted |
| 11 | Stale after 1 s by default; a lost instrument faults its device and does not stop startup | Yes | Accepted |
| 12 | RAM write mode on the E5CC, with every value sent again when it comes back | Yes | Accepted |
| 13 | The kind's commands, states, faults, keys, and interlock tables | The tables above, through the add-device skill's questions | Accepted |
| 14 | A temperature condition, `temperature_below` and `temperature_above` | Yes | Accepted |
| 15 | The order: the link at the bench first (17.2), then the port, then the kind | Yes | Accepted |
| 16 | The goal's number and release | 17, 0.17.0 | Accepted |

## Risks

| Risk | Mitigation |
|---|---|
| The EL6021 on hand is hardware 01, where Beckhoff says startup settings are not taken in PreOp | Found at the bench that the terminal stores a setting through a power cycle, so it can be set once and checked at every start; 17.2 shows that it is in force in Op; a current EL6021 or pathway C if not |
| Someone takes STOP over serial for the heater being off | The rule on registers; the contactor as a device; the kind's assumptions, approved by the user |
| A tool is written with a controller and no contactor, or without the two interlocks | The kind's "for the tool builder" gives the pair; the tool sheet shows what names the controller's temperature; the bench set-up is the example to copy |
| The first real load on the bench | 17.8 settles the wiring and a thermal cut-out before power; the E5CC's alarm relay in series with the contactor's coil |
| Someone takes any of this for over-temperature protection | "Not in this goal"; the fixed section 3 of the kind's document; a hardware limit device is named as what protects |
| A poll is slower than expected and a temperature lags | Measured in 17.2 before the stale limit and the read period are fixed; a higher baud rate; the round's time on screen |
| A frame is split and an instrument rejects it | Requests of at most 22 bytes; "send continuous" noted for a longer one |
| An answer's end is guessed wrong without the line's silence | The length is taken from the frame; the CRC decides; a timeout clears what is left |
| The E5CC's non-volatile memory is worn by setpoint writes | RAM write mode in the set-up writes; a write only on a change and at a slow refresh |
| RAM mode loses the setpoint at a power cycle | Set-up writes and every output register are sent when the instrument answers again |
| The decimal point is set wrong and 80.0 °C is sent as 800 | `decimals` is a required parameter with no default; step 17.8 checks PV against the display; `min` and `max` on the device |
| The front panel is used while VacuumCore runs | The setpoint is written again at the refresh; the kind's document says who owns it; the E5CC's own protect level is named in the set-up notes |
| Two masters on one line (a configuration tool left connected) | The counters show CRC errors and timeouts; the set-up notes say one master |
| Noise on RS-485 in a tool with RF | A retry; the counters; shielded twisted pair and termination in the set-up notes; the terminal's isolation |
| The port costs cycle time | A bounded step, 22 bytes and one CRC; the timing run polls throughout |
| A second instrument with other serial settings | Framing is per port; a second port is a second terminal |
| The HRZ's specification differs from what is assumed | Nothing of the chiller's serial side is written before the document is in hand; the contact path needs none of it |
| The goal grows: a port, a protocol, a file form, a kind, a condition | 17.2 first; the port without a kind is checkable at 17.8; the chiller is a goal of its own |

## Sources

- Omron, E5CC-800 data sheet: the model number legend and the
  communications specifications.
  https://www.alldatasheet.net/html-pdf/1355047/OMRON/E5CC-RX2ASM-802/3584/19/E5CC-RX2ASM-802.html
- Omron, E5[]C Digital Temperature Controllers Communications Manual,
  H175: sections 1-1, 2-3-8, 4, and 5-1.
  https://files.omron.eu/downloads/latest/manual/en/h175_e5_c_communications_manual_en.pdf
- Beckhoff, EL600x and EL602x documentation: "Operating modes and
  process data" and "Objects for commissioning".
  https://infosys.beckhoff.com/content/1033/el600x_el602x/1719169163.html
  https://infosys.beckhoff.com/content/1033/el600x_el602x/10043181323.html
- Beckhoff, EL600x and EL602x documentation as one PDF, and the
  EL6021-0021 product page (the same buffers and process image).
  https://download.beckhoff.com/download/Document/io/ethercat-terminals/el600x_el602x_en.pdf
  https://beckhoff.com/et-ee/products/i-o/ethercat-terminals/el6xxx-communication/el6021-0021.html
- SMC, Series HRZ catalogue: communication functions.
  https://ca01.smcworld.com/catalog/BEST-5-7-en/pdf/7-p1313-1346-hrz_en.pdf
- SMC, HRZ and HRW operation manuals: the communication modes.
  https://www.smcworld.com/upfiles/manual/en-jp/files/HRX-OM-K003.pdf
- SMC, HRS and HRL communication manuals, for how other SMC series
  frame Modbus.
  https://static.smc.eu/binaries/content/assets/smc_global/product-documentation/operation-manuals/en/om-communication_hrl100-200-300_en.pdf
