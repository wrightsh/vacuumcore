# Target setup: Debian, PREEMPT_RT, IgH master

What the target machine needs, as done on the Goal 1 bench machine. The
commands live in [`target-setup.sh`](target-setup.sh); this file says what
they do and records what was measured.

`configs/` became `tools/` in 0.15.0 (D157). The results below name
each file as it was when they were taken; the command blocks give the
new places, with the `--tool` form of section 11 beside them. Old and new names are in the table "The list (step 15.2)"
of [goal 15](goals/goal-15-tool-folders-and-files.md).

## Bench machine

The bench moved to Debian 13 (decision D26):

| Item | Value |
|---|---|
| CPU | Intel Core i5-10505, 6 cores, 12 threads |
| RAM | 8 GB |
| OS | Debian 13 (trixie) |
| Kernel | `6.12.122+deb13-rt-amd64` (`linux-image-rt-amd64`, `PREEMPT_RT`) |
| EtherCAT port | `enp1s0`, Intel I210, driver `igb` |
| Second port | `enp0s31f6`, Intel I219-LM, normal network |
| Kernel command line | `isolcpus=managed_irq,domain,5 nohz_full=5 rcu_nocbs=5 irqaffinity=0-4` and more (`cat /proc/cmdline`). The cyclic task runs with `--rt --rt-cpu 5`. Until 2026-11-30 it was `isolcpus=2,8` with `--rt-cpu 2`, as older sections say |
| Firmware | Secure Boot off |

Except for the second cyclictest baseline, the measurements in this file
were taken on the Goal 1 machine below, running Debian 12.

| Item | Value (Goal 1 machine) |
|---|---|
| CPU | Intel Celeron J1900, 4 cores, no hyper-threading |
| RAM | 2 GB |
| OS | Debian 12 (bookworm) |
| Kernel | `6.1.0-54-rt-amd64` (`linux-image-rt-amd64`, `PREEMPT_RT`) |
| EtherCAT port | `enp1s0`, Realtek RTL8111/8168/8411 rev 07, driver `r8169` |
| Second port | `enp3s0`, same chip, unused |
| Kernel command line | `isolcpus=2,3` |

## 1. Operating system

- Debian 13 on x86-64 (decision D26) with a desktop for the bench panel.
  Debian 12 also works; the script handles both.
- Install the packaged real-time kernel and matching headers, and boot it:

  ```
  sudo apt install linux-image-rt-amd64 linux-headers-rt-amd64
  uname -v            # must contain PREEMPT_RT
  ```

## 2. Real-time tuning

- BIOS: limit deep C-states and disable power saving on the EtherCAT NIC.
- Secure Boot off. With it on, Debian turns on kernel lockdown and the
  self-built IgH modules are rejected (`modprobe: ERROR: could not insert
  'ec_master': Key was rejected by service`). Signing the modules with an
  enrolled MOK would also work but has to be redone after every IgH build
  and kernel update. The setup script stops early if lockdown is on.
- Hyper-threading: isolate both threads of a physical core, or the
  sibling thread runs other work on the same core as the cyclic task.
  `/sys/devices/system/cpu/cpuN/topology/thread_siblings_list` names the
  pair. On the Debian 13 machine the isolated CPU is now 5, with the cyclic
  task on it (`--rt-cpu 5`, `RT_CPU=5` for the baseline); plain `--rt` uses
  core 3, which is not isolated there.
- Kernel command line: cores 2 and 3 are isolated with `isolcpus=2,3`. The
  cyclic task is pinned to core 3 (`vc-bench --rt`). The Debian RT kernel is
  built with `CONFIG_NO_HZ_FULL` and `CONFIG_RCU_NOCB_CPU`, so `nohz_full=3
  rcu_nocbs=3` can be added if step 1.7 needs them; the baseline below was
  taken without.
- Baseline: `sudo docs/target-setup.sh baseline` runs `cyclictest` at
  priority 90 with a 1 ms interval on core 3 for an hour while `stress-ng`
  loads CPU, I/O, and memory. Result in [Measurements](#measurements).

## 3. IgH EtherCAT Master

`sudo docs/target-setup.sh install` does all of this section and the next.

- Source: <https://gitlab.com/etherlab.org/ethercat>, tag `1.6.13` on the
  `stable-1.6` branch, checked out to `~/src/ethercat`. Library, command-line
  tool, and kernel modules are built from this one checkout so they cannot
  drift apart.
- Configure: `--prefix=/usr/local --sysconfdir=/etc --enable-generic
  --disable-eoe --disable-initd --with-systemdsystemunitdir=yes`. Only the
  generic driver is built (decision D5); Ethernet over EtherCAT is not used.
  The unit directory comes from systemd's pkg-config file, which Debian 13
  ships in `systemd-dev` (Debian 12 had it in `systemd`). Without it,
  configure used to succeed and `make install` silently skipped
  `ethercat.service`; `=yes` makes configure stop instead.
- Any earlier IgH installation is removed first, both distribution packages
  (`ethercat-master`, `ethercat-dkms`, `libethercat`, `libethercat-dev`,
  and `linuxcnc-ethercat`, which depends on them) and an earlier
  `make install` (pass its source tree as `OLD_IGH_TREE`). Two copies of
  `libethercat` on the library path is exactly the mismatch the Goal 1 risk
  table warns about.
- `/etc/ethercat.conf`:

  ```
  MASTER0_DEVICE="<MAC of the EtherCAT port>"
  DEVICE_MODULES="generic"
  UPDOWN_INTERFACES="enp1s0"
  ```

  With the generic driver the interface must be up before the master
  starts; `UPDOWN_INTERFACES` makes `ethercatctl` do that.
- The EtherCAT port is dedicated: no IP configuration, and NetworkManager is
  told to leave it alone (`/etc/NetworkManager/conf.d/90-ethercat.conf`).
- The `ethercat` systemd service is enabled and started.

### After a kernel update

The IgH modules are built for one kernel and are not rebuilt on their own
(no DKMS). After a kernel update and a reboot, `ethercat.service` fails,
`/dev/EtherCAT0` is missing, and VacuumCore reports that the master is not
running. `ls /lib/modules/$(uname -r)/ethercat` shows nothing for the new
kernel. Seen on 2026-11-27, `6.12.117` to `6.12.118` RT.

Rebuild only the modules, against the running kernel. Its headers come
with the kernel package. If they are missing, install
`linux-headers-$(uname -r)`.

```
cd ~/src/ethercat
./configure --prefix=/usr/local --sysconfdir=/etc \
    --enable-generic --disable-eoe --disable-initd \
    --with-systemdsystemunitdir=yes
make -j"$(nproc)" all modules
sudo make modules_install
sudo depmod
sudo systemctl restart ethercat
ethercat slaves
```

- Rerun `configure`: it records the kernel's header directory
  (`LINUX_SOURCE_DIR` in `config.log`), so a plain `make` builds for the old
  kernel again.
- Use `modules_install`, not `install`. `make install` also replaces
  `/etc/ethercat.conf` with IgH's template, which blanks `MASTER0_DEVICE`,
  `DEVICE_MODULES`, and `UPDOWN_INTERFACES`, and the service then fails to
  start. If that happens, put back the three lines shown above (the MAC of
  `enp1s0`, `generic`, `enp1s0`), then run `sudo systemctl daemon-reload` and
  restart the service. `sudo docs/target-setup.sh install` does both
  (rebuild and configuration) in one go, at the cost of a full reinstall.
- `modules_install` prints `SSL error … signing_key.pem` for each module.
  The modules are left unsigned, which is fine on this machine: it boots
  without EFI Secure Boot and kernel lockdown is `[none]`
  (`cat /sys/kernel/security/lockdown`).
- The previous kernel's modules stay in place, so booting the older kernel
  from the boot menu also works until it is removed.

## 4. Permissions

- Group `vacuumcore`; the installing user is added to it. Log out and in
  again afterwards.
- udev rule: `/dev/EtherCAT0` is mode `0660`, group `vacuumcore`.
- `/etc/security/limits.d/vacuumcore.conf`: `rtprio 95` and
  `memlock unlimited` for the group. From the service split the systemd unit sets
  `LimitRTPRIO` / `LimitMEMLOCK` instead.
- udev rule: `/dev/cpu_dma_latency` is mode `0660`, group `vacuumcore`, so
  the cyclic task can keep the CPUs out of deep idle states while it runs.
  Added in step 1.7; run `sudo docs/target-setup.sh install` again on a
  machine set up before that.
- VacuumCore does not run as root.

## 5. Check the bus before running any of our code

```
ethercat master        # link up, slaves responding
ethercat slaves -v     # coupler, EL1008, EL2008 with vendor/product IDs
ethercat cstruct       # PDO layout; compare with the table in the Goal 1 plan
```

## 6. Building VacuumCore on the target

- Rust stable from <https://rustup.rs> (user install, no root).
- `clang` and `libclang-dev` for bindgen (installed by the script).
- `cargo xtask ci --igh` builds and tests with the IgH backend.
- `cargo xtask ci`, with or without `--igh`, also compiles the real-bus
  bench tests (`apps/vc-bench/tests/bench_*.rs`, which sit behind the `igh`
  feature and `#[ignore]`) whenever the IgH master is installed: it runs
  `cargo test --release -p vc-bench --features igh --no-run` and
  `cargo clippy -p vc-bench --features igh --tests -- -D warnings`. It only
  compiles them; nothing in `ci` opens the bus. The master counts as
  installed when `ecrt.h` is where `vc-igh-sys/build.rs` looks: in
  `IGH_INCLUDE_DIR` if set, else in `pkg-config --variable=includedir
  libethercat`, else in `/usr/local/include` or `/usr/include`. Elsewhere
  (macOS, Linux without IgH) the step is skipped with one line saying why,
  and `ci` still passes.
- First contact with the bus, before the real backend exists:

  ```
  cargo run -p vc-igh-sys --features igh --example blink
  ```

  blinks EL2008 output 1 at 1 Hz for 20 s and prints the EL1008 inputs.
- The bench panel on the real bus, real-time:

  ```
  cargo run --release -p vc-bench --features igh -- --backend igh --rt
  ```

  `--rt` runs the cyclic thread under `SCHED_FIFO` priority 80 on core 3
  with all memory locked, and fails with a reason if it cannot. The status
  bar shows what is in effect, and the timing of the run is printed when
  the window closes.
- Timing without a panel or a bus, on the simulator:

  ```
  cargo run --release -p vc-rt --example soak -- --seconds 3600 --rt --max-latency-us 100
  ```

- Hardware test: opens the bus, waits for OP, and checks that input 1
  follows output 1 through the loopback wiring.

  ```
  cargo test -p vc-ethercat --features igh -- --ignored --test-threads 1
  ```

## 7. Development machines

No EtherCAT or real-time setup. Build without the `igh` feature and the
simulated backend is used. The packages and toolchain for a fresh Debian
install are in the README, under "Setting up a new machine", which also
walks through this file's steps for a new bench target.

## 8. Process data

A system behavior with a log shape records a file per run (Goal 12,
D131). On the real bus the runs directory is
`/var/lib/vacuumcore/runs`, under the station account's data directory
(0700), which VacuumCore makes on first use; `--runs-dir <dir>` names
another. With the simulator it is `tools/<tool>/runs` in the per-user
data directory, one for each tool (Goal 15; 0.13 used `runs` there for
every tool). The program prints where it writes at startup:

```
process data: /var/lib/vacuumcore/runs
```

- **Layout.** `<system>/<year>/<month>/<run id>.vcrun`, a run's id
  being its local start time, system, and behavior
  (`20261214-163836-bench-recipe`), and `index.jsonl` in each month: a
  line as each run starts and as it ends.
- **Size.** A row is 12 bytes and 4 for each entry, at 10 rows a second
  by default and one a second while Held. The demo's descum, 11
  readings, is about 2 MB an hour; the bench's `recipe`, 3 readings,
  1.1 MB an hour (measured, step 12.12); the most a shape can have, 64
  readings, about 10 MB an hour. Nothing is deleted. Below
  `[process_data] warn_free_gb` free in `access.toml` (5 GB unless
  set, 0 for no warning) the status bar says so, and a run
  that cannot be written goes on with its rows counted as lost.
- **Copying it off the tool.** A run's file is written only while it
  runs; once its `end` line is in the month's index, it does not
  change. Copy the whole directory, a system's folder, or a month, as
  files:

  ```
  rsync -a station@tool:/var/lib/vacuumcore/runs/ ./runs/
  ```

  Another machine reads them with `--runs-dir ./runs`: the Process data
  subtab lists and charts them, and rebuilds a month's index from its
  files if the index is missing. A file copied while its run was still
  going reads as cut short, with every whole row. For a spreadsheet,
  Export in the chart's tray writes each selected run as CSV with a
  JSON file of its header and end, into a folder chosen on the
  station.

## 9. System settings and check results

A system's settings (Goal 13, D141) are declared in its behavior file
and valued in `settings.json`, beside the behaviors directory: on the
real bus `/var/lib/vacuumcore/settings.json`, beside
`/var/lib/vacuumcore/behaviors`; with the simulator in
`tools/<tool>/` in the per-user config directory (Goal 15), or beside
`--behaviors <dir>` when one is named.

- **The file need not exist.** A system reads each setting's default
  until an Engineer saves a value in the Settings window, "System
  settings", which writes the file. Only saved values are written.
- **A bad file stops startup**, naming the system and the setting: a
  value out of its range, a setting or system not declared, or an
  unknown key. Nothing is clamped. Put it right by hand, or move it
  aside to start at the defaults.
- **A behavior file in the behaviors directory replaces the built-in
  one** for its owner. A copy saved before Goal 13 has no settings and
  no checks; move it aside to get the demo's.
- **Copying it to another tool.** It holds values for that tool's
  systems: copy it only between tools with the same behavior files.
  The log has every save, with each setting's old and new value.

Results (D144 to D149) need nothing set up: the recorder writes them
into a run's file and the month's index when the run ends, so a copy of
the runs directory (section 8) carries them. Datalog's Results subtab
reads them from the indexes; a month's index rebuilt from its files has
them too.

To see the Results subtab with data on a development machine, the
`record_checks` example writes twenty of the demo's flow checks on the
simulator, a day apart and ending today:

```
cargo run --release -p vc-gateway --example record_checks -- <runs dir> 20
```

## 10. The layout

The Manual tab's drawing (Goal 14, D155) is `layout.json`, beside the
behaviors directory: on the real bus `/var/lib/vacuumcore/layout.json`,
beside `/var/lib/vacuumcore/behaviors`; with the simulator in
`tools/<tool>/` in the per-user config directory (Goal 15), or beside
`--behaviors <dir>` when one is named. `vc-operator --layout <file>`
names another; `vc-bench` has no
Manual canvas and reads none.

- **The file need not exist.** The demo tool draws its own layout until
  one is saved, and a tool with none is a plain grid of its devices.
  An Admin lays it out with Edit on the Manual tab and Save, which
  writes the file (through a temporary file beside it) and logs the
  save with the user. A save is allowed while a behavior runs.
- **A bad file stops startup**, naming the file and every problem with
  its system and device or shape: an unknown key, a place outside the
  grid, a device placed twice, a rectangle whose `to` is not below and
  right of its `from`. A device the file leaves out is a warning, drawn
  along the bottom. Put it right by hand, or move the file aside to
  start from the plain grid (or the demo's own).
- **A 0.13 `layout.toml` is not read.** Startup names the file and the
  converter. On a development machine:

  ```
  cargo xtask layout-json <layout.toml> <layout.json>
  ```

  Each comment becomes the `note` of the entry after it, and the
  converter checks that what it writes reads back the same. Copy the
  result to the target beside the behaviors directory.
- **Copying it to another tool.** Places are by system and device name:
  copy it only to a tool with the same systems and device names. A
  device the other tool lacks is ignored with a warning; a system it
  lacks stops startup.

## 11. Tool folders

From 0.15.0 a tool is a folder with a `tool.toml` (Goal 15, D157): its
bus and device files, and optionally its layout, run screen,
behaviors, and recipes. The repository's are under `tools/`; the
bench's set-ups are folders under `tools/bench/`.

- **Starting one.** `--tool <folder>` in place of `--config` and
  `--devices`. The bench as a small tool:

  ```
  cargo run --release -p vc-operator --features igh -- --backend igh --rt \
      --rt-cpu 5 --tool tools/bench/small-tool
  ```

  This is the same bus and devices as the `--config
  tools/bench/mfc/bus.toml --devices tools/bench/small-tool/devices.toml`
  of 0.14, and the folder's behaviors, recipes, and run screen as well,
  where the station has saved none of its own. Every flag of 0.14 still
  works and comes before the folder, file by file, so a command line
  from 0.14 starts the same.
- **The station's own tool.** With none of `--tool`, `--config`, or
  `--devices`, on the real bus both applications start the folder
  `/etc/vacuumcore/tool` if there is one, and otherwise start as 0.14
  did. It may be a folder of its own or a link to one, such as a
  set-up in the checkout, made from the checkout:

  ```
  sudo ln -s "$PWD/tools/bench/small-tool" /etc/vacuumcore/tool
  ```

  A link is followed, so a `bus` that `tool.toml` names outside the
  folder (`../mfc/bus.toml`) is found beside the folder it points to;
  the Files table and `--where` show that folder and the link. A copied
  folder needs what it names outside itself copied too, or named by its
  full path. On the simulator, `vc-operator` with no flags runs the
  built-in demo, `rie`; `vc-bench` runs the bench bus as before.
- **Where everything is.** `--where`, in either application, prints a
  table of every file and folder it would read or write, why each is
  there (a flag by name, the tool folder, built in, the station, the
  station file, the default), and its state (missing, saved, the
  number of files, writable or read-only, the free space for process
  data), then exits without opening the bus. It needs no `igh`
  feature, so a development machine can show what the target would
  use:

  ```
  cargo run --release -p vc-operator -- --backend igh \
      --tool tools/bench/small-tool --where
  ```

  The operator shows the same table in Settings → Files, with Copy for
  each path.
- **What did not move on the target.** A station on the real bus is one
  tool, so its data stays where 0.14 had it: behaviors, recipes,
  `run.json`, `layout.json`, and `settings.json` under
  `/var/lib/vacuumcore/`, runs in `/var/lib/vacuumcore/runs`, the
  command log in `/var/log/vacuumcore/`, users in
  `/var/lib/vacuumcore/users.toml`, and `/etc/vacuumcore/access.toml`.
  The tool folder is read, never written. The one new file is
  `station.json`, beside the behaviors directory, which holds the
  recipe folder chosen on the Recipes row of Settings → Files (D164);
  a folder chosen in 0.14, kept in the operator's `operator.json`, is
  named at startup and not used, so choose it again there.
- **On a development machine,** what each tool saves is kept apart,
  under `tools/<name>/` in the per-user config and data directories.
  Files an earlier version saved directly in those directories are
  named at startup and in the Files table (as "0.13", the release whose
  places they are), and never read or moved: copy them into the tool's
  own folder to use them.

## 12. A chiller by contact

A chiller with contact inputs and outputs, such as an SMC HRZ in its DIO
REMOTE mode, needs no serial line and no kind of its own (Goal 17): it is a
two-position device on a digital output. The set point stays on the
chiller's panel, and there is no temperature in VacuumCore. **An example,
not tried on a chiller;** the contacts, their ratings, and which way each
one switches are in its manual.

| Chiller | VacuumCore |
|---|---|
| Run/stop contact input | An output, `do.ch5`, through a relay if the input wants a dry contact |
| Running, a contact output | An input, `di.ch3` |
| Alarm, a contact output | An input, `di.ch4`, set or wired so that it is **on while there is no alarm**: a cut wire then reads as an alarm |

```toml
[[system]]
name = "bench"
title = "Bench"

[[device]]
name = "chiller"
system = "bench"
type = "two_position"
output = "do.ch5"
actuated_input = "di.ch3"     # it says that it runs
actuate_timeout_ms = 30000
rest_travel_ms = 5000
on_fault = "hold"             # a lost running signal does not stop it

# What needs cooling, here a turbo pump, needs it running and well.
[[device]]
name = "turbo"
system = "bench"
type = "turbo_pump"
output = "do.ch6"
at_speed_input = "di.ch5"
accel_timeout_ms = 600000
rundown_ms = 600000
on_fault = "off"

[[device.interlock]]
commands = ["turbo.start"]
require = [
  { device = "chiller", state = "actuated" },
  { signal = "di.ch4", on = true },
]
reason = "the chiller must run and have no alarm"
```

- **It stops with the output:** on All off, on a lost bus, and when the
  program ends or the terminal's watchdog drops it. Where the coolant must
  go on, wire run/stop to something else and keep only the two inputs, or
  wait for the serial kind, which leaves a chiller running (D178).
- The interlock is equipment protection, not a safety function. What must
  not run without coolant has a flow switch of its own, in hardware.

## 13. An E5CC on an EL6021

For the bench heater (`tools/bench/heater`, Goal 17) and any Omron E5CC on a
serial line. From the manuals, and tried with a real E5CC and a small heater on
2026-12-30 (steps 17.2a and 17.8). The contactor is a relay on `do.ch6`, in series
with the SSR. **The bench has no thermal cut-out,** by the
user's decision; a tool's heater has one. Sources: Omron H175-E1-17, sections 1-1 and 5-1; Beckhoff
EL600x/EL602x documentation 6.2.0, sections "Level interfaces", "LEDs and
connector assignments", and "Object description" (`0x4073` to `0x4075`).

### The line

| EL6021 | E5CC | |
|---|---|---|
| 1 (TxD+) and 2 (RxD+), joined | 13, B (+) | |
| 5 (TxD-) and 6 (RxD-), joined | 14, A (-) | |
| 4 or 8 (shield) | not connected | Shield at one end |

- 13 and 14 are the numbers of the E5CC with screw terminals. An E5CC-B has
  B (+) on 17 and 18, and A (-) on 19 and 20.
- **The loopback wires of step 17.2 must be off.** They joined 1 to 2 and 5
  to 6 as above, but with the terminal in another mode and nothing else on
  it.
- **Terminate both ends,** and only the ends: 120 Ω, 1/2 W, between the
  joined + and the joined - at the EL6021, which has none inside, and between
  13 and 14 of the last E5CC. The EL6021 has bias resistors inside; two
  EL6021 on one line are not planned for.
- Shielded twisted pair, one line from instrument to instrument with short
  branches, 500 m at most, and up to 32 units counting the EL6021. Away from the
  heater's and the RF generator's cables.
- **One master.** No configuration tool on the line while VacuumCore runs.

### The terminal

VacuumCore reads the stored baud rate, frame, and duplex at the start and
refuses to run when the first two are not the bus file's or the last is not
half, printing the commands that set them (D179). Run what it prints once,
and start it again: it makes the terminal load its settings.

- **Why half duplex:** without it the terminal hears its own requests. A
  write is answered by its own repetition, so every write would look taken, a
  stop too, with no instrument there. Beckhoff gives full as the default; the
  bench terminal had half when it was tested (17.2).
- **Point to point is not looked at.** It must be 0, which is the default.
  The loopback example of 17.2 changes it and puts it back, unless it is
  killed with `kill -9`. To look, with nothing else using the master:
  `ethercat upload -p 6 0x4075 4 --type bool`.

### The E5CC's front panel

Settings are changed with the up and down keys; the mode key goes to the
next one.

1. Hold the level key for 3 s: the initial setting level. **Its control
   output is off from here until you leave.** The first setting is the input
   type:

   | Setting | Shipped | Set to |
   |---|---|---|
   | `in-t`, input type | 5: K, whole degrees, -200 to 1300 °C | **6: K in 0.1 °C, -20.0 to 500.0 °C** |

   Then, further on in the same level, alarm 2, which `tools/bench/heater`
   takes as a fault of the controller:

   | Setting | Found on the bench's, a used one | Set to |
   |---|---|---|
   | `alt2`, alarm 2 type | 2: upper limit, counted from the set point | **8: absolute upper limit** |
   | `al-2`, alarm value 2, in the operation level | 0.0 | above the device file's `max` and the contactor's limit |

   With type 2 and 0.0 the alarm is on whenever the temperature is above the
   set point, stopped or not, and the controller is always in Fault.
   `alt1` is not shown on a model with heater burnout detection, as the 802
   is, while its auxiliary output 1 is assigned to the burnout alarm.

   And for the heater, before it has power. The values are the bench's, for a
   small cartridge heater that is far too strong for its load; another heater
   is tuned again:

   | Setting | Found on the bench's | Set to |
   |---|---|---|
   | Self-tuning | on, Omron's default | **off:** a new set point can start it, with a step of the output |
   | MV upper limit | 100.0 % | **5.0 %:** 8 s at 100 % took the heater from 25 to 71 °C |
   | Highest set point | | 60.0, the device file's `max` |
   | P, I, D | 6.7 °C, 103 s, 18 s | 50.0 °C, 80 s, 12 s |

   The 5 % is not a protection: held there, a fit of the runs says that this
   heater levels off at 70 to 100 °C. Autotune was not used: the manuals read
   do not say that the MV upper limit holds during it.

   The input type must agree with `decimals` in the bus file: type 6 is `decimals = 1`,
   type 5 is `decimals = 0`. With type 5 and `decimals = 1`, 80.0 °C is sent
   as 800 °C. Compare `e5cc.decimal_point` on the Maintenance tab with
   `decimals`; VacuumCore does not.
2. Press the level key briefly: the communications setting level.

   | Setting | Shipped | Set to |
   |---|---|---|
   | `psel`, protocol | `cwf`, CompoWay/F | **`mod`, Modbus** |
   | `u-no`, unit number | 1 | the bus file's `address`, 1 to 99, each one once |
   | `bps`, baud rate in kbit/s | 9.6 | 9.6 |
   | `prty`, parity | even | even: with Modbus this is 8E1 |
   | `sdwt`, wait before answering | 20 ms | 20 ms |

   Data length and stop bits are not shown with Modbus: always 8, and 1 stop
   bit with parity or 2 without.
3. Press the level key briefly, back to the initial setting level, and hold
   it for 1 s to leave. Then turn the E5CC off and on: the
   communications settings count only after a reset.

Communications writing (`cmwt`) and RAM write mode need no setting:
VacuumCore turns both on at the start and whenever the instrument is back.

### The first start

Before the heater has power, with the bus file alone
(`--config tools/bench/heater/bus.toml`), so that no device owns the
registers and they can be set by hand on the Maintenance tab:

1. The instrument is Answering, the port's errors are 0,
   and the poll time is about 100 ms.
2. `e5cc.pv` is what the E5CC shows, to the decimal point, and
   `e5cc.decimal_point` is 1.
3. A set point of 30.0 °C shows as 30.0 on the E5CC. Only then go on to run,
   the contactor, and power.

`bench_e5cc` does the first of these without a window, and prints the
settings of a used E5CC without writing any:

```
cargo test --release -p vc-bench --features igh --test bench_e5cc \
    -- --ignored --test-threads 1 --nocapture
```

What to look at first when it does not answer:

| On the Maintenance tab | Likely |
|---|---|
| No answer, and nothing else | + and - swapped; point to point on, above; the wrong unit number; the protocol still CompoWay/F; no reset after a change |
| Bad check, malformed, parity, framing | Another baud rate or parity; no termination; a second master; noise |
| Refused | Communications writing off; a register that the model does not have |

This is process control. What protects against over-temperature is a cut-out
of its own on the heater, in hardware, outside the E5CC and VacuumCore.

## 14. An Omega CN16DPT on an EL6021

For the bench heater (`tools/bench/heater-omega`, Goal 24) and any controller of
Omega's Platinum series on a serial line. From the manuals, and tried with a real
CN16DPT-305-C24 and the bench's small heater on 2026-12-31 (steps 24.6 and 24.7);
no other model has been tried. The contactor is a relay on `do.ch6`, in series with
the SSR, and **the bench has no thermal cut-out,** as in section 13. Sources: Omega
M5451 (user's guide) and M5458 (Modbus).

### The wiring

The line, on the Omega's 10-pin input connector. The terminal, its settings, and
what section 13 says of cable, ends, and one master are the same.

| EL6021 | Omega | |
|---|---|---|
| 1 (TxD+) and 2 (RxD+), joined | 9 (`RX/A`), which is + here | The manual does not say so. The other way round the bench's did not answer |
| 5 (TxD-) and 6 (RxD-), joined | 10 (`TX/B`), which is - here | |
| not connected on the bench | 8, isolated ground | |

The thermocouple is on 2 and 3 of the same connector. The Omega names no
termination of its own.

The output, on its 8-pin connector, for a -305, which has a relay and an analog
output:

| Omega | To |
|---|---|
| 5, common, and 6, normally open | 24 V, through the relay, to the SSR's control input |
| 4, normally closed | not connected. On it the SSR would be on whenever the relay is off |
| 7 and 8 | **The Omega's own supply, mains.** Off before any wire is touched |

- **A mechanical relay is a poor switch for an SSR.** It wears, and a short pulse
  may not close it: 2 % of a 10 s cycle, 0.2 s, gave no heat. At 5 % each pulse
  warms the bench's heater by nearly 3 °C, so it cannot be held steady there. A model
  with a DC pulse output suits an SSR better and needs no other code.

### Before it is changed

A used controller holds the settings of another heater. Save them to a USB stick
from its panel, and print them, which writes nothing:

```
cargo test --release -p vc-bench --features igh --test bench_cnpt \
    the_settings -- --ignored --nocapture
```

It needs the serial settings below first. **Do not let it run with adaptive tuning
on:** that changes its P, I, and D.

### The Omega's front panel

Before the heater has power. The names are those on the bench's controller, whose
menus differ in places from the manual.

| Setting | Menu | As shipped | Set to |
|---|---|---|---|
| Protocol | `CoMM` `SER` `PRot` | Omega | Modbus, RTU |
| Bus | `C.PAR` `bUS.F` | RS-232 | 485 |
| Baud, parity, data, stop | `C.PAR` | 19.2, odd, 8, 1 | 9600, even, 8, 1 |
| Address | `AddR` | | the bus file's `address` |
| Input, unit | `INPt`, `RdG` | | K, °C |
| **Highest output** | `PidS` `PoHi` | **100 %** | **5.0 %** for the bench's heater, which is far too strong for its load |
| Lowest output | `PidS` `Polo` | -100 % | 0 |
| **Adaptive tuning** | `PidS` `AdPt` | **on** | **off** |
| P, I, D | `PidS` `GAIN` | | 2.0, 0.1, 24 on the bench; another heater is tuned again |
| **Power-up** | `SFty` `PwoN` | runs again | **`ENbL`**, to wait for a person. A newer one has `wAIt` |
| Highest set point | `SFty` `SP.LM` `SP.HI` | | 60.0, the device file's `max` |
| Open thermocouple | `SEN.M` `o.CRk` | on | on |
| Sensor error latch | `SEN.M` `E.LAt` | | off |
| Alarm 1 | `ALM.1`, `ALR.H` | off | above 80 °C, absolute, not latched |
| The relay | `oUt` `dtR1` | PID, 5 s | PID, with a cycle of 10 s |
| The analog output | `oUt` | PID | off |

- **The stored set point** is what it goes back to after a power cut. VacuumCore
  does not write it. On the bench it is 45.0 °C; a low one is safer.
- **No autotune** with a limited output: the manual does not say that the limit
  holds during one.
- The 5 % is not a protection, as in section 13.

### What to know when it runs

- **Its display goes on showing the stored set point,** not the one it controls to. The
  set point in force is on VacuumCore's screen. Neither volatile set point register changes the
  display, and the stored one is not for writing at every set point. A low stored set point
  at least does not look like one that is in use.
- **Its own set point limit does not hold over the line:** it took 61 with a limit
  of 60. The device file's `max` is what holds.
- **After a power cut it waits** (run mode 5) with 0 % out, once it is set to, and
  VacuumCore tells it to stop when it answers. As shipped it would heat to its stored
  set point, if the heater had power.
- **An open thermocouple read -115 °C, "valid",** and a loose one up to 299 °C. What
  makes the temperature not valid is its fault mode, run mode 10.
- **With I at 0 it adds a constant** of about its highest output to what P and D
  ask for, and settles above the set point. Give it some I.

### The first start

Before the heater has power, its switch off:

1. `the_settings`, above: `PoHi` 5, adaptive tuning off, the alarm, the limits.
2. `it_takes_a_set_point_run_and_stop`, in the same file: it tells the controller to run and to stop.
3. Then `bench_heater` with `HEATER_ON=omega`, a person at the heater's switch: first
   `real_heat`, then the faults, of which `real_relay_cuts_the_heat` shows that the contactor
   alone cuts the heat.

When it does not answer: the two wires swapped, the serial menu, or a restart of
the controller after a change there.

This is process control. What protects against over-temperature is a cut-out of
its own on the heater, in hardware, outside the Omega and VacuumCore.

## Measurements

Filled in by Goal 1 step 1.1.

### Bus

2026-11-15, IgH 1.6.13, generic driver on `enp1s0`:

```
$ ethercat slaves
0  0:0  PREOP  +  EK1100 EtherCAT-Koppler (2A E-Bus)
1  0:1  PREOP  +  EL1008 8K. Dig. Eingang 24V, 3ms
2  0:2  PREOP  +  EL2008 8K. Dig. Ausgang 24V, 0.5A
```

| Position | Terminal | Vendor ID | Product code | Revision |
|---|---|---|---|---|
| 0 | EK1100 | 0x00000002 | 0x044c2c52 | 0x00120000 |
| 1 | EL1008 | 0x00000002 | 0x03f03052 | 0x00100000 |
| 2 | EL2008 | 0x00000002 | 0x07d83052 | 0x00100000 |

`ethercat cstruct` agrees with the table in the Goal 1 plan: EL1008 has
SM0 as input with PDOs 0x1A00–0x1A07 mapping 0x6000:01 … 0x6070:01,
watchdog disabled; EL2008 has SM0 as output with PDOs 0x1600–0x1607 mapping
0x7000:01 … 0x7070:01, watchdog enabled. Every entry is one bit.

### Bus with the Goal 2 terminals (step 2.1)

2026-11-16, IgH 1.6.13. The EL2008 and EL1008 have swapped places since
the listing above.

```
$ ethercat slaves
0  0:0  PREOP  +  EK1100 EtherCAT-Koppler (2A E-Bus)
1  0:1  PREOP  +  EL2008 8K. Dig. Ausgang 24V, 0.5A
2  0:2  PREOP  +  EL1008 8K. Dig. Eingang 24V, 3ms
3  0:3  PREOP  +  EL3062 2K.Ana. Eingang 0-10V
4  0:4  PREOP  +  EL4002 2K. Ana. Ausgang 0-10V, 12bit
5  0:5  PREOP  +  EL3314 4K. Ana. Eingang Thermoelement (TC)
6  0:6  PREOP  +  EL2624 4K. Relais Ausgang, Schließer (125V AC / 30V DC)
```

| Position | Terminal | Product code | Revision | Mailbox | E-bus current |
|---|---|---|---|---|---|
| 0 | EK1100 | 0x044c2c52 | 0x00120000 | — | supplies 2000 mA |
| 1 | EL2008 | 0x07d83052 | 0x00100000 | — | 110 mA |
| 2 | EL1008 | 0x03f03052 | 0x00100000 | — | 90 mA |
| 3 | EL3062 | 0x0bf63052 | 0x00100000 | CoE, FoE | 130 mA |
| 4 | EL4002 | 0x0fa23052 | 0x00100000 | CoE, FoE | 140 mA |
| 5 | EL3314 | 0x0cf23052 | 0x00110000 | CoE, FoE | 200 mA |
| 6 | EL2624 | 0x0a403052 | 0x00120000 | — | 200 mA |

Vendor ID 0x00000002 for all. `ethercat pdos` gave the layouts in the
Goal 2 plan (`docs/goals/goal-02-analog-io-and-catalogue.md`); the
catalogue files under `catalog/beckhoff/` are written from that output.
Not in the default assignment and not used: the EL3062 compact PDOs
0x1A01 and 0x1A03, and the EL3314 output PDOs 0x1600–0x1603 (SM2, size 0).

CoE values read with `ethercat upload` in PREOP, nothing written:

| Terminal | Object | Value | Meaning |
|---|---|---|---|
| EL3062 | 0x8000:01 user scale, :02 presentation | 0, 0 | default signed presentation, no user scaling |
| EL3062 | 0x6000:11, 0x6010:11 | 4, 0 | EL4002 outputs at 0 V |
| EL4002 | 0x8000:01 user scale, :02 presentation | 0, 0 | default |
| EL4002 | 0x8000:05 watchdog, :13 default output | 0, 0 | watchdog mode 0 with a default output of 0; behaviour is tested in step 2.7 |
| EL3314 | 0x8000:02 presentation | 0 | signed, 0.1 °C per count |
| EL3314 | 0x8000:0C cold-junction compensation | 0 | internal |
| EL3314 | 0x8000:19, 0x8010:19 TC element | 1, 1 | see the note below |
| EL3314 | 0x6000:11 (type K thermocouple) | 281 | 28.1 °C, error bit 0 |
| EL3314 | 0x6010:11 (wire link) | 338 | 33.8 °C, the terminal's own temperature, error bit 0 |
| EL3314 | 0x6020:11, 0x6030:11 (open) | 12000 | 1200.0 °C with error bit 1 |

Note on the TC element: the terminal reports 1, and open channels read
1200.0 °C, which is the top of the type J range (type K ends at 1370 °C).
That suggests this terminal was left set to type J by an earlier user, and
that 0 is type K and 1 is type J. Confirmed in Goal 2 step 2.5: the bench
file writes 0 to channels 1 and 2 at startup
(`ethercat upload -p 5 --type uint16 0x8000 0x19` reads 0), and the type K
thermocouple on channel 1 then reads 20–21 °C, about room temperature.

### FFI spike (step 1.2)

`blink` on the bench, output 1 looped back to input 1:

```
master 0: 3 slave(s), link up: 1
EL1008 at position 1, EL2008 at position 2
activated: domain 2 byte(s), outputs at 0, inputs at 1
cycle   100: output 1 on , working counter 3 (complete), 3 slave(s) responding, AL states 0x8
cycle   102: inputs 0b00000001
cycle   152: inputs 0b00000000
cycle   202: inputs 0b00000001
```

The terminals reach OP within the first second (the first 0.5 s "on" phase
is spent getting there). After that the input follows the output two
cycles behind, 50 cycles on and 50 off. On exit the terminals drop back to
PREOP.

### cyclictest baseline

2026-11-15, `sudo docs/target-setup.sh baseline`: one hour, priority 90,
1 ms interval, pinned to isolated core 3, `stress-ng --cpu 2 --io 1 --vm 1`
on the two non-isolated cores. Kernel command line `isolcpus=2,3` only.

```
T: 0 (27855) P:90 I:1000 C:3600000 Min:      8 Act:   10 Avg:   11 Max:     107
```

| Latency | µs |
|---|---|
| Minimum | 8 |
| Average | 11 |
| Maximum | 107 |

Notes:

- The maximum is just over the 100 µs proposed in the Goal 1 timing
  criteria, so that figure is at the floor of this machine as configured.
  Step 1.7 either tunes further (`nohz_full=3 rcu_nocbs=3`, BIOS C-states)
  or the criterion is adjusted.
- `cyclictest` holds `/dev/cpu_dma_latency` at 0 while it runs, which keeps
  the CPU out of deep C-states. VacuumCore has to do the same in step 1.7
  to see comparable numbers.
- This is one run and gives no histogram; it does not show how often
  the latency comes near the maximum.

#### Debian 13 machine

2026-11-19, `sudo RT_CPU=2 docs/target-setup.sh baseline`: one hour,
priority 90, 1 ms interval, pinned to core 2, `stress-ng --cpu 12 --io 1
--vm 1` on the ten non-isolated CPUs. Kernel command line `isolcpus=2,8`
only (core 2 and its hyper-thread sibling), Secure Boot off, no other
tuning.

```
T: 0 ( 2205) P:90 I:1000 C:3600000 Min:      0 Act:    2 Avg:    1 Max:     138
```

| Latency | µs |
|---|---|
| Minimum | 0 |
| Average | 1 |
| Maximum | 138 |

Notes:

- Typical latency is about ten times lower than on the J1900, but the
  maximum is higher, and above the 100 µs in the Goal 1 timing criteria.
  A rare spike against a low average usually comes from outside the
  scheduler: firmware SMIs, or interrupts and kernel housekeeping still
  landing on core 2. Not investigated yet. Candidates are
  `nohz_full=2,8 rcu_nocbs=2,8`, `irqaffinity` away from 2 and 8, and the
  BIOS C-state, turbo and power-management settings.
- At the 10 ms cycle (D8) 138 µs is 1.4 % of the period.
- One run, no histogram, as above.

### Cyclic task timing (step 1.7)

2026-11-16, first runs of the `soak` example: the cyclic task on the
simulated bench bus, 10 ms period, release build, machine otherwise idle
(no `stress-ng`), 20 s and 10 s.

| Run | Period min / mean / max (µs) | Max latency (µs) | Overruns |
|---|---|---|---|
| `--rt --cpu 3` (FIFO 80, memory locked, no C-state hold) | 9618 / 10000 / 10428 | 494 | 0 |
| ordinary thread | 3559 / 10010 / 15983 | 6564 | 1 |
| `cyclictest -m -p 80 -a 3 -i 10000`, same user, 15 s | — | 509 | — |
| `--rt --cpu 2` after the udev rule (C-states held), 30 s | 9983 / 9999 / 10017 | 28 | 0 |
| `vc-bench --backend igh --rt`, real bus, panel open, no `stress-ng`, 53 825 cycles (about 9 min) | 9916 / 9999 / 10083 | 96 | 0 |
| the same, 1 213 120 cycles (about 3 h 22 min), no `stress-ng` seen | 9929 / 9999 / 10070 | 82 | 0 |
| the same, under `stress-ng --cpu 2 --io 1 --vm 1` for its full hour, 513 283 cycles (about 1 h 25 min) | 9987 / 9999 / 10006 | 26 | 0 |

Notes:

- The process could not open `/dev/cpu_dma_latency`: the device is
  root-only until the udev rule above is installed. `cyclictest` run as
  the same user has the same problem and the same result, about 500 µs,
  so this is the CPU waking from a deep idle state and not the loop. Core
  3 offers C6N (300 µs exit latency), C6S (500 µs), C7 (1.2 ms), and C7S
  (10 ms). The 107 µs baseline above was taken as root, with the hold in
  place.
- With the udev rule installed the hold works and the maximum latency
  drops from 494 µs to 28 µs. That run was on core 2 because the panel was
  running on core 3 at the time, on the real bus.
- 2026-11-17: the panel ran on the real bus for over three hours with no
  overrun and an 82 µs maximum latency. No `stress-ng` process was seen
  around that run, so treat it as unloaded.
- 2026-11-17: the step 1.7 check is met. With `stress-ng --cpu 2 --io 1
  --vm 1 --timeout 3600` running its full hour beside the panel on the
  real bus: 0 overruns, 26 µs maximum latency. The loaded run is better
  than the unloaded ones (82 and 96 µs). This is probably because the load
  keeps the cores out of idle states that the C-state hold does not cover.
  That is a guess, not measured.

### Fault and shutdown checks (step 1.8)

On the real bus, `vc-bench --backend igh --rt`, with `do.ch1` and
`do.ch2` switched on (EL2008 LEDs 1 and 2 lit) before each check:

| Check | Expected |
|---|---|
| Close the panel window | LEDs off; the timing line is printed |
| Ctrl-C in the terminal | LEDs off; "SIGINT: outputs switched off, exiting" |
| `kill -9 $(pidof vc-bench)` | LEDs off within the EL2008 watchdog time (about 100 ms) |
| Pull the EtherCAT cable | Status bar shows "link down" within a second; "Bus losses 1" and the notice appear |
| Re-plug the cable | Bus returns to OP; LEDs stay off until switched on again |

Results, 2026-11-17: all five behaved as expected.

### IgH backend from the bus file (Goal 2 step 2.5)

2026-11-17, on the bench:

- `vc-bench --scan` printed the seven slaves at the positions and types
  of `configs/bench.toml`.
- `cargo test --release -p vc-ethercat --features igh -- --ignored
  --test-threads 1` passed in 2.6 s.
- The bench file with position 3 changed to an EL4002 (and its sim links
  removed) was refused before activation:

  ```
  the bus does not match the bus file (1 difference):
    pos  bus file        on the bus
      0  coupler EK1100  EK1100      ok
      1  do EL2008       EL2008      ok
      2  di EL1008       EL1008      ok
      3  ai EL4002       EL3062      wrong type
      4  ao EL4002       EL4002      ok
      5  tc EL3314       EL3314      ok
      6  relay EL2624    EL2624      ok
  ```

- With `vc-bench --backend igh --rt` running, `ethercat slaves` showed
  all seven in OP, and `ethercat upload -p 5 --type uint16 0x80n0 0x19`
  read 0 for channels 1 and 2 (written at startup by the bench file) and
  1 for channel 3 (left as found).
- In the panel: every slave heading showed OP, the EL4002→EL3062
  loopback followed, and the type K thermocouple on EL3314 channel 1 read
  20–21 °C (room temperature), which confirms element 0 is type K.

### Analog checks (Goal 2 step 2.6)

2026-11-17: the EL4002 outputs were measured with a DMM and the EL3062
loopback agreed with them. Reported as good, but the individual readings
were not written down. Fill in the table on the next pass.

| EL4002 set (V) | DMM ch1 | EL3062 ch1 | DMM ch2 | EL3062 ch2 |
|---|---|---|---|---|
| 0 | | | | |
| 2.5 | | | | |
| 5 | | | | |
| 7.5 | | | | |
| 10 | | | | |

2.6 checks still to do (acceptance criteria in the Goal 2 plan):

- [x] Relays 1–4 switch from the panel and EL1008 inputs 5–8 follow. A
  toggle request above 1 Hz runs at 1 Hz and the panel shows 1 Hz as the
  actual frequency. 2026-11-17.
- [x] EL4002 channel rescaled in a bus file: with
  `--config configs/bench-sccm.toml` (channel 1 as `ao.flow`, 0–500 sccm
  over 0–10 V), the panel commands in sccm and the meter and the
  looped-back EL3062 channel read the matching voltage. Same binary as
  for `configs/bench.toml`. 2026-11-17; individual readings not
  recorded.
- [x] EL3314 channels 3 and 4 (open) are shown invalid with the reason
  "error". 2026-11-17.
- [x] EL3314 channel 1 (type K) rises when the junction is warmed: 20–21 °C
  in room air, 31 °C held near the terminal's wiring, 98 °C in water
  shortly off the boil. 2026-11-17.
- [x] EL3314 channel 2 (wire link): 37.5 °C, against 31 °C from the
  channel 1 thermocouple held near the wiring. A shorted input reads the
  terminal's own cold-junction temperature, measured inside the housing,
  so it can sit above the air at the connector. Accepted as checked
  2026-11-17 without a reference thermometer.
- [x] Changing `tc_type` in the file changes 0x80n0:19 on the terminal.
  With `configs/bench-tc-j.toml` running, `ethercat upload -p 5 --type
  uint16 0x8000 0x19` read 1 (channel 2 stayed 0); after a run with
  `configs/bench.toml` it read 0 again. The value stays on the terminal
  after the program exits. 2026-11-17.
- [x] Two slices swapped on the rail stop startup with both positions
  named: with the EL3314 and EL2624 swapped, positions 5 and 6 were
  reported as "wrong type". A spare EL2008 added at the end was reported
  as "not in the file". 2026-11-17. Not tried: editing the file to match
  and running again (the file check in step 2.5 covers the same code
  path from the other side).
- [x] A catalogue file for a terminal not on the bench runs on the
  simulator with no code change: the panel test
  `a_different_bus_and_a_new_terminal_type_need_no_code` in
  `apps/vc-bench/src/app.rs` adds an invented terminal type from catalogue
  text and drives its panel. Runs in CI.
- [x] The Goal 1 timing criteria with the larger process image: all seven
  slaves exchanged, panel open, `stress-ng --cpu 2 --io 1 --vm 1` for its
  full hour (3603 s): 366 869 cycles, period 9985 / 9999 / 10009 µs, 26–27
  µs maximum latency, 0 overruns. No crash, no core file. 2026-11-17.

### Fault checks with the analog and relay outputs (Goal 2 step 2.7)

The bus files now set the EL4002 watchdog explicitly: `chN.watchdog =
"default_output"` and `chN.default_output = 0` (objects 0x80n0:05 and
0x80n0:13), so a channel goes to 0 V when process data stops, whatever an
earlier user left on the terminal. Before this the terminal already read
0 and 0. A one-byte write to the 2-bit watchdog object is accepted
(`ethercat download -p 4 --type uint8 0x8000 0x05 0`), and the bus
reaches OP with the new startup writes.

Before each check, on the real bus (`vc-bench --backend igh --rt`), with a
meter on EL4002 channel 2: set `ao.ch1.value` to 5 V and `ao.ch2.value`
to 7.5 V, and switch on relays 1–4 (EL1008 inputs 5–8 lit).

| Check | Expected | Result |
|---|---|---|
| Close the panel window | Meter 0 V, relays open (inputs 5–8 off), before the process exits | Pass |
| `kill -9 $(pidof vc-bench)` | The same within the watchdog time (about 100 ms) | Pass |
| Pull the EtherCAT cable | Analog inputs shown as "no process data" within a second; meter 0 V and relays open (terminal watchdogs); "Bus losses 1" | Pass |
| Re-plug the cable | Bus back to OP; relays open and 0 V until commanded again | Pass, after 10–20 s |

Results 2026-11-17: all four as expected. After a re-plug the bus took
10–20 s to exchange process data again. Most of that is the master's own
recovery: it rescans the bus, reads each slave's SII, and reconfigures
all seven, including the CoE startup writes to the three analog
terminals. Nothing in VacuumCore waits on it. Outputs stayed off
throughout, as required. Not timed in Goal 1 for comparison; worth
measuring if a shorter recovery is ever needed.

Hold-last-value check, 2026-11-17, with `configs/bench-ao-hold.toml`
(`chN.watchdog = "hold_last"`, 0x80n0:05 = 2). After the run both
channels read 2 on the terminal; a run with `configs/bench.toml` put them
back to 0.

| Check | Expected | Result |
|---|---|---|
| Close the panel window | 0 V (VacuumCore's own shutdown) | Pass |
| `kill -9` | EL4002 holds its last value; relays open | Pass |
| Pull the cable | EL4002 holds its last value; relays open | Pass |
| Re-plug the cable | 0 V once the bus is back (VacuumCore switched outputs off on the loss) | Pass |

So the EL4002 watchdog numbering in the catalogue is confirmed on the
bench: 0 = default output, 2 = hold last value. 1 (ramp) is from the
documentation and not tested.

### Bench valve (Goal 3 step 3.7)

Date 2026-11-23, Debian 13 machine. Wiring added: EL2008 output 2 to EL1008
input 2, output 3 to input 3. `do.ch1` is the valve output (an LED); the
test plays the limit switches through `do.ch2` (open) and `do.ch3`
(closed). Run with:

```
cargo test --release -p vc-bench --features igh --test bench_valve \
    -- --ignored --test-threads 1 --nocapture
```

| Check | Result |
|---|---|
| Open switches `do.ch1` on, and its loopback `di.ch1` follows | pass |
| Open switch played 290 ms after the command shows Open and a time | 0.300 s |
| 100 played operations (50 open, 50 close), switch played 29 cycles after the command | min 310 / mean 310.0 / max 310 ms |
| Switch not played: `OpenTimeout`, output off (`on_fault = off`) | after 2.000 s |
| Closed switch back, then Reset: valve returns to Closed | pass |
| Raw command to `do.ch1` is rejected and counted; the output stays off | pass |

The 310 ms is the 290 ms played delay plus the bus round trip and the
EL1008's 3 ms filter, which the resolution of one cycle turns into one
extra cycle at the 10 ms period. It was the same on all 100 operations. The
suite passed on two consecutive runs.

Finding: opening the master straight after another session's master was
released can cost a few cycles of working counter, from cycle 26 to 42
after the first one (the slaves are still in OP and are reconfigured). The
cyclic task counts that as a bus loss after three bad cycles, and the valve
faults `IoInvalid` with its output off. That is the specified behaviour; the
test waits for 100 quiet cycles and resets before it starts. A panel
started right after another run may therefore start with the valve in
Fault until Reset.

Checked by hand on the bench (2026-11-23): the panel with the Devices
section looks as intended, and a cable pull with the valve open gives Fault.

`kill -9` of the panel with the valve faulted left `do.ch1` off for each
`on_fault` setting (`off`, `on`, `hold`).

### Pressure gauge (Goal 4 step 4.7)

Date 2026-11-23, Debian 13 machine. `ao.ch2` plays the gauge's output through
the loopback wire to `ai.ch2`. Device file `configs/bench-gauge-devices.toml`:
log conversion, 1 V per decade, 6 V at 1 mbar, range 1e-4 to 100 mbar.

```
cargo test --release -p vc-bench --features igh --test bench_gauge \
    -- --ignored --test-threads 1 --nocapture
```

| Played | Expected | Read | State |
|---|---|---|---|
| 3.0 V | 1.000e-3 mbar | 9.750e-4 mbar | Ok |
| 4.0 V | 1.000e-2 mbar | 9.676e-3 mbar | Ok |
| 6.0 V | 1.000e0 mbar | 9.525e-1 mbar | Ok |
| 7.0 V | 1.000e1 mbar | 9.441e0 mbar | Ok |
| 1.0 V | below range | held at 1e-4 mbar | UnderRange |
| 9.0 V | above range | held at 100 mbar | OverRange |

The readings are 2.5 to 5.6 % low, which at one volt per decade is 11 to
25 mV of loopback error. The test allows 0.05 V. One run.

### Mass flow controller (Goal 4 step 4.8)

Date 2026-11-24, Debian 13 machine. Bus file `configs/bench-mfc.toml`
(EL4002 channel 1 and EL3062 channel 1 both scaled 0-10 V to 0-500 sccm),
device file `configs/bench-mfc-devices.toml` (tolerance 2 % of full scale,
settle 200 ms). The loopback wire from `ao.ch1` to `ai.ch1` plays the MFC;
a meter was on `ao.ch1`.

```
cargo test --release -p vc-bench --features igh --test bench_mfc \
    -- --ignored --test-threads 1 --nocapture
```

| Setpoint | Meter on `ao.ch1` | Flow read back | Settled in | State |
|---|---|---|---|---|
| 125 sccm (2.50 V) | 2.496 V | 124.7 sccm | 0.030 s | Controlling |
| 250 sccm (5.00 V) | 4.995 V | 249.5 sccm | 0.030 s | Controlling |
| 400 sccm (8.00 V) | 7.99 V | 399.0 sccm | 0.030 s | Controlling |
| 0 sccm | not noted | — | — | Idle |

The output is within 10 mV of its setpoint, and the readback is 0.1 to
0.25 % low, well inside the 10 sccm tolerance. Each setpoint was held for
4 s with no deviation. The settling time is the three-cycle trip through
the loopback, as the wire has no lag of its own. No bus losses or rejected
commands. One run.

### Turbo pump (Goal 4 step 4.9)

Date 2026-11-24, Debian 13 machine. Bus file `configs/bench.toml`, device
file `configs/bench-turbo-devices.toml` (acceleration timeout 5 s, rundown
2 s, 50 ms input filter). `do.ch4` is the start output (its LED); the test
plays the pump's contacts through `relay.ch2` to `di.ch6` (at speed) and
`relay.ch3` to `di.ch7` (accelerating).

```
cargo test --release -p vc-bench --features igh --test bench_turbo \
    -- --ignored --test-threads 1 --nocapture
```

| Step | Result |
|---|---|
| Start, accelerating played for 1 s, then at speed | AtSpeed; reached speed in 1.040 to 1.050 s |
| Stop | output off, Stopped after a 2.00 s rundown |
| At speed released while at speed | SpeedLost, output off |
| Accelerating held, at speed never played | AccelTimeout at 5.00 s, output off |
| Both contacts on | InputConflict |

Eight runs:

- **Run 1 failed, and found a bug.** Reset in the cycle after the relays were
  switched off faulted the pump again at once (InputConflict). The relay
  contacts take a few cycles to open, and the conflict was still timed from
  before the fault. Reset now restarts the filter (D46).
- **Run 2 failed once, not reproduced since.** During the acceleration-timeout
  step it faulted IoInvalid instead. The EL1008 has no channel fault bits, so
  on this bus that means the task declared the bus lost: three cycles without
  complete process data. Neither the kernel log nor the bus-loss count was
  captured. The test now fails at the first step after a bus loss, naming it
  and printing the bus state.
- **Runs 3 to 8 passed every step,** with no bus losses or rejected commands.
- **Four further attempts failed before the bus was opened.** One printed
  "Failed to reserve master: Device or resource busy" (`RequestMaster`):
  another process held the master at that moment. No process had it open
  afterwards, so the holder had exited. The other three, between runs 3 and
  4 and from a different shell, ended the same way in 0.00 s, most likely
  for the same reason.
- **No frames were lost on the wire.** `ethercat master` afterwards showed
  0 lost frames in about 10 million. If run 2 was a bus loss, it was a
  working-counter mismatch rather than lost frames.

If the bus loss in run 2 comes back, capture `sudo dmesg | grep -i ethercat`
straight after, and note whether it coincides with a relay switching.

2026-12-23, version 0.16.0, after the pump was made to begin with a
rundown (D174): one run, passed. The first rundown ended in `stopped`,
at speed after 1.050 s, a 2.00 s rundown, then the three faults as
above. The EL3314 is off the rail, so the test now takes another bus
file from `VC_BENCH_BUS`, as `bench_behavior` does; without it, it stops
at the terminals that differ, before anything is driven:

```
VC_BENCH_BUS="$PWD/target/bench-mfc-no-tc.toml" cargo test --release \
    -p vc-bench --features igh --test bench_turbo \
    -- --ignored --test-threads 1 --nocapture
```

### RF generator (Goal 4 step 4.10)

Date 2026-11-25, Debian 13 machine. Bus file `configs/bench-rf.toml` (both
analog loopbacks scaled 0-10 V to 0-1250 W), device file
`configs/bench-rf-devices.toml` (tolerance 2 % of the setpoint with a 5 W
floor, ramp timeout 3 s, reflected limit 100 W for 0.5 s). `do.ch5` is RF
on (its LED). `ao.ch1` is the setpoint, read back as forward power on
`ai.ch1`. The test plays reflected power on `ao.ch2` and the status
contacts through `relay.ch1` to `relay.ch4`; a meter was on `ao.ch1`.

```
cargo test --release -p vc-bench --features igh --test bench_rf \
    -- --ignored --test-threads 1 --nocapture
```

| Step | Meter on `ao.ch1` | Result |
|---|---|---|
| 500 W (4.00 V) | 3.99 V | On; forward 498.7 W; ramped in 0.030 s |
| 1000 W (8.00 V) | 7.99 V | On; forward 997.6 W; ramped in 0.030 s |
| RF off | not noted | Off; forward to 0 W |
| Reflected 150 W | | ReflectedHigh; RF off, forward 0.2 W |
| RF status released | | RfLost; RF off, forward 0.1 W |
| Overtemp closed | | Overtemp; RF off, forward 0.1 W |
| AC on released | | NotReady; RF off, forward 0.1 W |
| RF status never closed | | RampTimeout at 3.00 s; RF off, forward 0.1 W |
| RF on after Reset | | refused: the fault cleared the setpoint (behaviour since changed to RF on at 0 W, D48) |

The output is within 10 mV of its setpoint, as for the MFC, and forward
power reads 0.25 % low through the loopback. After
every fault, forward power falling to about 0 W shows the setpoint at zero
on the wire, not only in the task. The ramp time is the three-cycle trip
through the loopback. No bus losses; the one rejected command was the
deliberate RF on. One run.

Second run (2026-11-25), after the 0 W and regulation changes (D48): the
same results for every step above (forward 498.7 and 997.7 W, every fault
with RF off and forward at 0.1 to 0.2 W, ramp timeout at 3.00 s), then RF
on at 0 W after Reset: On, forward 0.1 W. The regulation output `do.ch6`
went on for load with RF off; switching back with RF on was refused; it
went off for forward once RF was off. No bus losses; the one rejected
command was the deliberate one.

`kill -9` with RF on (2026-11-25): `vc-bench --backend igh` with these two
files, RF on through the Devices row with `relay.ch1` and `relay.ch2`
closed, then `pkill -9 vc-bench`. The `do.ch5` LED went off and the meter
on `ao.ch1` went to 0 V, as the EL2008 and EL4002 watchdogs require.

### The operator on the target (Goal 4 step 4.11)

2026-11-25, Debian 13 machine (`isolcpus=managed_irq,domain,2,8
nohz_full=2,8 rcu_nocbs=2,8 irqaffinity=0 threadirqs`, set before these
runs). `vc-operator` on the real
bus with the bench as a small tool: `configs/bench-mfc.toml` with
`configs/bench-tool-devices.toml` (a valve, a gauge, an MFC, and a turbo
pump in one "Bench" subtab). The Manual tab was showing throughout, and
`stress-ng --cpu 2 --io 1 --vm 1 --timeout 1800` ran beside it. The
criterion (D49): zero overruns and a maximum latency under 200 µs over 30
minutes.

```
cargo run --release -p vc-operator --features igh -- --backend igh --rt \
    --rt-cpu 2 --config tools/bench/mfc/bus.toml \
    --devices tools/bench/small-tool/devices.toml
```

From 0.15.0, `--tool tools/bench/small-tool` in place of `--config` and
`--devices` names the same two files (section 11).

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns | Bus losses |
|---|---|---|---|---|---|---|
| 1 | 3, not isolated (plain `--rt`, by mistake) | 174 970 | 9771 / 9999 / 10279 | 294 µs | 0 | 2 |
| 2 | 2, isolated (`--rt-cpu 2`) | 196 829 | 9773 / 9999 / 10227 | 230 µs | 0 | 0 |
| 3: `vc-bench` instead, same files and load | 2, isolated | 179 353 | 9747 / 9999 / 10256 | 267 µs | 0 | 1 |

- **Run 2 misses the latency criterion,** 230 µs against 200 µs, with no
  overruns and no bus losses. On this machine `cyclictest` alone reached
  138 µs under load (above). No `vc-bench` soak has been run on this
  machine, so how much the operator's GUI adds is not known. The 26 to 96 µs
  bench-panel results above are from the J1900. One candidate is the GUI
  and the cyclic thread sharing a process: memory the GUI frees makes the
  kernel interrupt every core the process runs on, the isolated one
  included. The service split separates them. Not measured.
- **Run 3 shows the operator's GUI is not what adds the latency:** the
  much lighter bench panel did no better. Its window showed about 150 µs
  for most of the half hour; the maximum went to about 250 µs when the
  operator unlocked the screen. Its one bus loss came just before the
  window was closed, after that unlock, and run 1's first loss came as the
  operator sat back down. So waking the desktop (the display, the graphics
  driver, or firmware power management) appears to stall the machine
  briefly, the isolated core included. Not investigated. To separate it,
  repeat a run with screen locking and blanking off and nobody at the
  machine.
- **`--rt` alone pins the cyclic thread to core 3,** the isolated core on
  the J1900. On this machine that is an ordinary core; use `--rt-cpu 2`.
- **Run 1 lost the bus twice** with the operator idle, about 14 minutes
  apart. Every output went to its safe value and the devices faulted, as
  specified; the bus came back by itself with the outputs still off. The
  master reported 0 lost frames throughout, so frames came back late, not
  lost: three cycles in a row without a complete exchange count as a loss.
  The likely path: the master uses the generic driver (`ec_generic` over
  `igb` on `enp1s0`, an Intel I210), so replies go through the Linux
  network stack, and the card's interrupts are all on CPU 0 at FIFO 50,
  among the `stress-ng` load. Run 2, with the cyclic thread on the
  isolated core, lost nothing. Not proven. Options, none tried: move the
  card's interrupt to an isolated core and raise its priority, or build
  IgH's native igb driver for this kernel.
- `ethercat crc` during run 1 showed saturated (255) error counters on the
  EK1100's ports 0 and 1 and the EL3314's port 1, with forwarded errors
  downstream. The counters accumulate from power-up and probably include
  the cable pulls of Goals 2 and 3, so they say nothing about today. Clear
  them and watch them during a run before reading anything into them.

### Command outcomes on the target (Goal 5 step 5.3)

2026-11-25, the same machine, kernel line, files, command, and load as
run 2 of step 4.11 above, with the Manual tab showing and screen blanking
off (DPMS disabled, screensaver timeout 0). The cyclic task now reports
one outcome per request; the operator does not drain them yet (step 5.4),
so each is dropped and counted.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns | Bus losses |
|---|---|---|---|---|---|---|
| Goal 4 run 2, for comparison | 2, isolated | 196 829 | 9773 / 9999 / 10227 | 230 µs | 0 | 0 |
| 5.3 | 2, isolated | 190 327 | 9816 / 10000 / 10194 | 202 µs | 0 | 0 |

- No worse than Goal 4, so the outcome ring does not change the timing.
  The lower maximum is within run-to-run spread; with blanking off, the
  desktop-wake stalls of Goal 4 probably did not occur. The 200 µs
  criterion of D49 is still missed by 2 µs.
- No bus losses, as the operator watched (the application prints no
  bus-loss count when it closes).

### Access levels and the command log on the target (Goal 5 step 5.9)

2026-11-26, the same machine and kernel. Set up with
`sudo docs/target-setup.sh install`, which now ends with the `access`
step: `/var/lib/vacuumcore/` (the station account, 0700),
`/var/log/vacuumcore/` (root and group `vacuumcore`, 2775), and
`/etc/vacuumcore/access.toml` (root, 0644, from
`configs/access/access.example.toml`). Passwords for admin, service, and
engineer were set with `vc-operator --backend igh --set-password <level>`;
operator and process were left without one.

**Setup incident.** The first version of the `access` step called
`install -d …` to make the directories. Inside the script that name is
the script's own `install` function, so it started the whole IgH install
again, which called `access` again, in a loop. Each pass stopped the
master and reinstalled IgH 1.6.13, and `make install` reset
`/etc/ethercat.conf` to its defaults; the step that writes the interface
and starts the master never ran. Fixed by calling `command install`.
Running `install` once more rebuilt the same version, wrote the
configuration, and started the master with all seven slaves.

Startup checks:

| Check | Result |
|---|---|
| A lowering with no `lower` (copy of the installed file, simulator) | Stops: "line 40: "valve.open" in [commands] lowers valve.open on v1 from service to operator; write it as { level = "operator", lower = "<reason>" }" |
| The same with a reason | Printed at startup, and a `policy` entry in the log with its line and reason |
| The installed `access.toml` on the real bus | Accepted; the log was written to `/var/log/vacuumcore/`, its file taking group `vacuumcore` |
| `access.toml` made group-writable, real bus | Stops: "writable by its group (mode 664); run `sudo chmod go-w` on it", before the cyclic task starts |

Access at the screen, real bus, `vc-operator` with
`configs/bench-mfc.toml` and `configs/bench-tool-devices.toml`, every
step checked by the operator and found in `/var/log/vacuumcore/` once:

| Check | Result |
|---|---|
| Logged out | Every tab opens; device and I/O controls greyed with the level they need; All off applied at Viewer, from Run |
| `service` | Valve reset, opened, and closed, all applied; raw I/O on Maintenance greyed "Needs Engineer" |
| `engineer` | `do.ch6` and `relay.ch3` on and off from Maintenance, applied |
| Wrong password; `operator` with none set | "wrong name or password" for both; `login failed` entries with the name tried |
| `admin` sets the operator password in Settings | `password changed` (detail `operator`); operator then logs in; engineer sees no password form |
| Idle logout | Admin set Service to 1 min (`idle logout changed`, `service: 1 min`); service was logged out 60 s after logging in (`auto-logout`) |
| Datalog → Commands | Every command and session event above, newest first |
| `vc-bench`, `engineer` | `login`, `do.ch7` on and off applied with their cycles, `shutdown`, in the same file |

Command log not writable, real bus: `/var/log/vacuumcore` and the day's
file made read-only (`chmod a-w`) before starting `vc-operator`. The log
keeps its file open once it has written, and Linux lets an open file be
written after its permissions change, so the check makes them read-only
before the start rather than during a run, as a full disk or wrong
ownership would be.

| Check | Result |
|---|---|
| Status bar | "Command log not writing: …" in red, from the first entry the log had to write (it does not touch the disk before then) |
| Control | `do.ch2`, `do.ch3`, `do.ch7` on, and All off twice, all applied |
| Permissions restored during the run | The message cleared; every waiting entry was written in order, then `shutdown`; no `lost` line |

Timing (D49, D50): the Goal 4 run-2 setup again (`--rt --rt-cpu 2`,
`configs/bench-mfc.toml` with `configs/bench-tool-devices.toml`,
`stress-ng --cpu 2 --io 1 --vm 1 --timeout 1800`), with a level logged in
and the Datalog tab showing. A first try on 2026-11-26 was stopped after
2.5 minutes (14 850 cycles, 147 µs, 0 overruns). The full run, 2026-11-27,
16:45 to 17:16:

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| Goal 4 run 2, for comparison | 2, isolated | 196 829 | 9773 / 9999 / 10227 | 230 µs | 0 |
| Goal 5 step 5.3 | 2, isolated | 190 327 | 9816 / 10000 / 10194 | 202 µs | 0 |
| Goal 5 step 5.9 | 2, isolated | 181 799 | 9842 / 10000 / 10161 | 181 µs | 0 |

- No worse than Goal 4, so the gateway, the login, the command log and
  its writer thread, and the Datalog tab do not disturb the cyclic task.
  Commands were sent during the run (valve, outputs, at 17:05) and logged.
- No bus losses, as the operator watched (the application prints no
  bus-loss count when it closes).
- 181 µs is also under D49's 200 µs, which Goal 4 missed. One run is not
  enough to say the Goal 4 follow-up is closed: blanking was off this
  time, as in 5.3, and the desktop-wake stalls were the suspected cause.

Faults (2026-11-27), real bus, logged in as engineer with the valve
open, the turbo pump started, an MFC flow set, and raw outputs on, each
checked by the operator at the bench:

| Check | Outputs | Log |
|---|---|---|
| Close the window | All LEDs off, meter to 0 V | The commands, then `shutdown` |
| `pkill -9 -x vc-operator` | All off within about a second (terminal watchdogs) | The commands, and no `shutdown`, as expected |
| Pull the EtherCAT cable, plug it back, then close | Off at the pull; stayed off when the bus came back, until commanded | Commands while the cable was out: `rejected: bus not exchanging`; applied again after; `shutdown` on close |

Found in these runs: each `mfc.set_flow` from the Maintenance panel was
followed two cycles later by an `io.set_analog` on `ao.flow`, rejected
with "owned by a device". The panel drew a slider for an analog output a
device owns, and when the MFC moved that output the slider sent it as an
edit. Fixed: the panel shows an owned analog output read-only, with its
owner, as it already did for digital outputs.

Found here: the Datalog rows jumped while scrolling. The grid drew rows
32 points apart while `show_rows` was told 24, so the visible block
re-anchored every few steps; the two now share one row height (see the
Goal 5 document, step 5.8).

### Software interlocks on the target (Goal 6 step 6.8)

2026-11-27, the same machine and kernel. The bench as a small tool with
interlocks, `configs/bench-interlock-devices.toml` on `configs/bench.toml`:
oxygen (`do.ch2`) and hydrogen (`do.ch3`) block each other; the gate valve
(`do.ch5`) opens only with the gauge `g1` (`ao.ch2` playing `ai.ch2`)
below 0.1 mbar and closes only with the arm switch (`relay.ch4` playing
`di.ch8`) on, and that one cannot be overridden. Every output is an LED.

Before the bench run: the igh bench tests from Goal 4
(`apps/vc-bench/tests/bench_*.rs`) no longer compiled. They still called
`CyclicTask::step` without the outcome sink added in Goal 5 step 5.3, and
`cargo xtask ci` does not build the `igh` feature's tests. Fixed (each
now sends `Request`s and passes `Discard`), and `cargo test --release -p
vc-bench --features igh --no-run` builds all six.

| Check | Result |
|---|---|
| A device file with an interlock on `valve.reset` (copy of the bench file) | Stops: "device `chamber.v_gate`, interlock 2, key `commands`: `valve.reset` cannot be interlocked: it moves the device towards its safe state, or only clears a fault" |

Bench test, real bus (`cargo test --release -p vc-bench --features igh
--test bench_interlocks -- --ignored --test-threads 1 --nocapture`),
passed in 9.6 s with no bus loss at any step, and again on a second run:

| Step | Result | LEDs the test expects |
|---|---|---|
| Open hydrogen and oxygen in one cycle | Oxygen applied, hydrogen `rejected: interlocked`; hydrogen stayed closed | `do.ch2` on, `do.ch3` off |
| Hydrogen open | Oxygen's Open interlocked | `do.ch2` off, `do.ch3` on |
| Oxygen overridden | Oxygen opened beside hydrogen | both on |
| All off | Both closed; the override released | both off |
| Gauge at 7 V (10 mbar) and 5.5 V (about 0.3 mbar) | The gate valve's Open interlocked | `do.ch5` off |
| Gauge at 4 V (0.01 mbar) | Opened | `do.ch5` on |
| `relay.ch4` off (arm out) | Close interlocked, with and without the override | `do.ch5` on |
| All off with the arm out | Closed (D68) | `do.ch5` off |

The first run failed at the gauge step, on the test: All off had switched
off `relay.ch4`, which plays the arm switch, so both of the gate valve's
interlocks were unmet. On the bench the "arm" is an output, so All off
moves it; the test now plays it home again after All off and checks that.

At the screen, real bus, `vc-operator --backend igh --rt --rt-cpu 2
--config configs/bench.toml --devices configs/bench-interlock-devices.toml`,
20:35 to 20:41, as the command log in `/var/log/vacuumcore/` shows it:

| Check | Log |
|---|---|
| Hydrogen open (admin), then oxygen | Oxygen's Open was sent only after `interlock.override` (service, 20:35:57 and 20:36:21): never while blocked |
| All off with an override on | Applied (20:36:15); the next oxygen Open needed a new override |
| Logging out with an override on | `logout`, then the gateway's own `interlock.release` on `gasbox.v_o2`, at Viewer, `cause` `logout`, applied |
| Gate valve and the gauge | `ao.ch2` from 7 V down through 5.5 and 5.0 V to 4.0 V (engineer), then the gate valve's Open, applied |
| Gate valve and the arm switch | Close sent only with `relay.ch4` on (20:39:51, 20:40:10), never while it was off, with or without the override |
| Startup | `policy`: `interlock 2` on `chamber.v_gate`, "robot arm must be home: cannot be overridden" |

The operator checked the screen throughout: the blocked commands' hover
reasons, the override's confirmation, the icon badge, the header
indicator, and "Needs Engineer" in the raise check below. The reasons
read in mbar, the unit the device file writes them in, not the pressure
setting: a `reason` is the file's own text, and a threshold is in the
gauge's unit (by design; nothing to change).

There are no `refused: interlocked` rows: a control the gateway refuses is
disabled and sends nothing. Refusals are logged when a request gets past
the gateway's snapshot, as the bench test's two Opens in one cycle show.

The `access.toml` raise (`"interlock.override" = "engineer"` for
`gasbox.v_o2`): on the real bus a copy owned by the user was refused at
startup, "owned by uid 1000, not root", as D56 requires; `sudo` cannot
run in the Claude app's terminal, so the check was made on the simulator
with the same files (a warning only there). The log has the `policy`
entry "interlock.override … needs engineer" for `gasbox.v_o2`, and
service's override of `gasbox.v_h2` was applied.

Timing (D49, D50), first run, 2026-11-27, 20:49 to 21:40: `--rt
--rt-cpu 2`, `configs/bench.toml` with `configs/bench-interlock-devices.toml`,
`stress-ng --cpu 2 --io 1 --vm 1 --timeout 1800` beside it, the Manual tab
showing.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| Goal 5 step 5.9, for comparison | 2, isolated | 181 799 | 9842 / 10000 / 10161 | 181 µs | 0 |
| Goal 6 step 6.8, first run | 2, isolated | 302 104 | 9623 / 9999 / 10377 | 387 µs | 0 |
| (A short run earlier, no load, at the screen checks) | 2, isolated | 36 473 | 9895 / 9999 / 10129 | 142 µs | 0 |

- **Not accepted.** Worse than Goal 5 and over D49's 200 µs. The monitor
  was let turn off a couple of times during the run, the condition under
  which Goal 4's spikes appeared (D50); Goal 5's 181 µs was with blanking
  off. Latency is the cyclic thread's wake-up delay, which the interlock
  check (a few comparisons per command, in the cycle) does not change.
- The override was not held throughout: service's idle logout (1 minute
  since the Goal 5 check) logged out twice, at 20:52:16 and 20:56:39, and
  each time the gateway released oxygen's override, `cause`
  `auto-logout`, as D67 says. Admin was logged in from 21:02 with no
  override on.
- Rerun to make: blanking and the screen lock off, and the override set
  by a level whose idle logout is off, so it stays on for the 30 minutes.

Second run, 21:42 to 21:57 (stopped after about 15 minutes, not 30), the
same setup, with admin logged in and oxygen's override set at 21:42:42 and
on until the window closed:

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| Goal 6 step 6.8, second run (about 15 min) | 2, isolated | 89 312 | 9862 / 10000 / 10134 | 150 µs | 0 |

- `stress-ng` ran beside it and the screen stayed on. Better than Goal 5's
  181 µs, with the override on throughout. Accepted by the operator on
  this shorter run (D69).

Full 30-minute run, after Goal 6 merged (main at `a82d8c5`, which adds
only the `xtask ci` bench-test build), 2026-11-27: the same command line
and files. Admin logged in at 22:27:53 and set oxygen's override at
22:27:57. The override stayed on until the window closed at 22:59:19, and
the command log has no logout or release for it in between. `stress-ng`
ran from 22:29:00 to 22:59:01 and completed. X screensaver timeout 0,
DPMS disabled, the Manual tab showing.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| Goal 6 step 6.8, second run (about 15 min), for comparison | 2, isolated | 89 312 | 9862 / 10000 / 10134 | 150 µs | 0 |
| Goal 6, full 30-minute run | 2, isolated | 190 197 | 9782 / 9999 / 10228 | 271 µs | 0 |

- Zero overruns, but the maximum latency (271 µs) is over D49's 200 µs, and
  higher than Goal 5's 181 µs and the 15-minute run's 150 µs. The screen
  could not blank, so blanking is not the cause this time. The figure is
  a single maximum, so this run cannot say when in the 30 minutes it
  happened.
- **Not met**, recorded by the operator as a follow-up (D69, revised). Goal
  6's 150 µs was the shorter run; over the full 30 minutes the criterion
  does not hold, even with the screen kept on.


Faults, real bus, admin logged in, oxygen overridden and open with
hydrogen and the gate valve open (`do.ch2`, `do.ch3`, `do.ch5` lit), each
checked by the operator at the bench:

| Check | Outputs |
|---|---|
| Close the window | All LEDs off |
| `pkill -9 -x vc-operator` | All LEDs off |
| Pull the EtherCAT cable, plug it back, then close | **Failed:** off at the pull, but all three came back on when the cable was plugged in; off again on close |

The cable pull found a fault in the cyclic task, older than Goal 6: a
device was faulted on a lost bus only through its inputs going invalid,
and these three valves have no switches, so no inputs. They stayed `Open`
with their outputs asked on, and drove them again when the bus came back.
Fixed (D70): a lost bus is invalid input for every device. A test with a
travel-time valve, `bus_loss_faults_a_valve_with_no_switches_and_its_output_stays_off`
in `crates/vc-rt/tests/devices.rs`, checks it for each `on_fault`.

Repeated with the fix, the same three valves lit: at the pull all three
went off, and they **stayed off** when the cable was plugged back in, each
valve in Fault until reset.

Not played on the bench: a gauge with an invalid reading. An EL3062 at 0
to 10 V never flags its channel, and pulling the cable stops every
command anyway; the simulator tests cover it
(`crates/vc-rt/tests/interlocks.rs`).

### Behaviors on the target (Goal 7 step 7.12)

2026-11-29, the same machine and kernel, main at `6f6180e`. The bench as a
small tool with behaviors: `configs/bench-tool-devices.toml` on
`configs/bench-mfc.toml`, with `configs/bench-behaviors/` (D86, D87). The
demo-tool checks run on the simulator on the same machine.

Before the bench: `cargo test --release -p vc-bench --features igh
--no-run` builds all seven bench tests, `bench_behavior` included, and
`vc-operator` builds with `--features igh`.

Startup with a bad behavior file, simulator, `vc-operator --behaviors
<dir>` with the demo's three files copied and one changed:

| Check | Result |
|---|---|
| An unknown key, `colour`, on `pump_down`'s first `command` node | Stops: "behavior file …/chamber.json: owner `chamber`, behavior `pump_down`, node root.children[1], key `colour`: unknown key" |
| A `command` node in `tool.json`, first in `prepare` | Stops: "behavior file …/tool.json: owner `tool`, behavior `prepare`, node root.children[0], key `kind`: a tool behavior cannot have a `command` node: the tool commands no device; run a system's behavior with a `run` node" |

Bench test, real bus (`cargo test --release -p vc-bench --features igh
--test bench_behavior -- --ignored --test-threads 1 --nocapture`): passed,
the behaviors run in 10.3 s, 1312 cycles, 13.2 s with opening the bus. In
order: `exercise` refused in Manual, then in Behavior run to `Succeeded`
(v2 open, the MFC controlling at 100 sccm over the loopback, then idle and
closed); `cycle` through three openings of v2 with the flow stepping
between 100 and 200 sccm, then stopped; `rest` to `Succeeded`; `spin` with
the turbo's at speed played from `relay.ch2`, to `Succeeded` with the pump
`Stopped`; back to Manual, no event lost.

Acceptance at the screen, demo tool on the simulator (`vc-operator
--behaviors <empty dir>`, so the demo's built-in files, and saves into that
directory), each checked and passed by the operator:

| Check | Result |
|---|---|
| `tool.prepare` with both systems in Behavior | Ends with the tool `ready`, the chamber `high_vacuum`, the gas box `flowing`; `pumping_down` and `starting` on the way; each node shown running in turn on the Tool, Chamber, and Gas box subtabs |
| `v_h2` opened by hand, then `argon_oxygen` | Fails at "Open gas valves" with "interlocked: H2 valve must be closed", on the node and in the log |
| `--sim-force ai_mfc.ar_flow=0`, then `argon_oxygen` | Fails at "Set flows", naming `mfc_ar` |
| `--sim-force ai.ch1.value=19661` (1 Torr), then `tool.prepare` | `pump_down` fails at its wait after 60 s, the chamber `unknown`, and `tool.prepare` fails with it |
| Modes | In Behavior, Open in the tray disabled with "Chamber is in Behavior mode"; in Manual, Start disabled with "Chamber is in Manual"; with an override on `gasbox.v_o2` the gas box cannot go to Behavior; the chamber to Manual during `pump_down` stops it, the cause in the log |
| Levels | As Viewer and Operator, the switch, Start, and Stop say "Needs Service" and Edit "Needs Admin"; with `[behavior."chamber.vent"]` lowered to Operator (`--access`), Operator starts `chamber.vent` and no other |
| Editing, as Admin | A new behavior of a `command` node and a `wait` saves, is in the list and in `chamber.json`, and runs; a `command` node with no device cannot be saved; Save refused while it runs; still there after a restart |

Faults, real bus, `vc-operator --backend igh --rt --config
configs/bench-mfc.toml --devices configs/bench-tool-devices.toml
--behaviors configs/bench-behaviors`: as Engineer, `do.ch3` on and v1
reset from Maintenance, Bench to Behavior, `cycle` running (v2 on `do.ch5`
blinking, the MFC stepping, every command `applied` in the log), each
checked by the operator at the bench:

| Check | Result |
|---|---|
| Close the window | Every output off; `shutdown` in the log (10:58:23) |
| `pkill -9 -x vc-operator` | Every output off |
| Pull the EtherCAT cable, plug it back | Every output off at the pull and after; no behavior running and Bench in Manual after the cable was back |

The first of these sessions printed 9368 cycles, period 9881 / 10000 /
10136 µs, max latency 149 µs, 0 overruns, with `cycle` running for its
last 22 s (not a timing run).

Timing (D82): two runs on the same day, the same command line with `--rt
--rt-cpu 5` (the isolated core is now 5: `isolcpus=managed_irq,domain,5
nohz_full=5 rcu_nocbs=5 irqaffinity=0 threadirqs`), `stress-ng --cpu 5
--io 1 --vm 1 --timeout 1800` beside it, X screensaver timeout 0 and DPMS
disabled. Run A has no behavior and the Manual tab showing; run B has
`cycle` running on Bench and the Behaviors tab showing.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: no behavior, 2026-11-29, about 11:02 to 11:28 | 5, isolated | 155 463 | 9866 / 10000 / 10134 | 141 µs | 0 |
| B: `cycle` running, 2026-11-29, later the same day | 5, isolated | 218 133 | 9879 / 10000 / 10137 | 152 µs | 0 |

- Run A ended early, after 25.9 minutes (the operator had to leave), not
  30. The command log has no behavior entry in it.
- The screen locked and went black at about 20 to 25 minutes, although
  `xset q` had shown the screensaver timeout 0 and DPMS disabled at the
  start. The desktop is XFCE: `xfce4-power-manager` has DPMS enabled in
  its own settings and `light-locker` was running, so either can blank
  and lock past `xset`. Goal 4's latency spikes came with blanking (D50);
  this run's 141 µs maximum includes that stretch.
- Run B ran 36.4 minutes, longer than `stress-ng`'s 30, with the screen
  blanking and lock turned off.
- Against D82: 0 overruns in both, but run B's maximum latency is 11 µs
  above run A's, so the criterion as written is not met. The two runs
  differ in more than the behavior: A was shorter and had the screen blank,
  B was longer and did not.

### Interlock trips on the target (Goal 8 step 8.8)

2026-11-30, the same machine. `configs/bench-interlock-devices.toml` with
`on_lost = "valve.close"` on the gate valve (`do.ch5`, an LED). Bench
test: `cargo test --release -p vc-bench --features igh --test bench_trips
-- --ignored --test-threads 1 --nocapture`.

| Run | Result |
|---|---|
| 1 | Both tests failed opening the bus: `LinkDown`. The port had no carrier and the master saw no slaves; nothing was driven. The link was up for run 2 (7 slaves) |
| 2, `a_delay_on_the_bench` | Passed: with a 500 ms delay, 200 ms above 0.1 mbar left the valve open, 1 s closed it |
| 2, `trips_on_the_bench` | Failed in its setup, before any trip: the gate valve was in Fault. The test did not print why |
| 3, after the change below: `a_delay_on_the_bench` | Passed again |
| 3, `trips_on_the_bench` | Passed every step, with no bus loss after setup. 6 bus losses while the bus started had faulted all three valves `IoInvalid`; they were reset |

The Goal 6 test, `bench_interlocks`, on the same file with `on_lost` in
it: passed every step in 9.6 s, the time it took in Goal 6, with no bus
loss after setup and no Reset needed. It opens the bus once, and not
straight after another test in the same program.

The operator watched the LEDs and they matched the printed lines.

Run 3's steps, as the task reported them: tripped at 10 mbar, the output off in the cycle the
reading crossed (866); Open refused; closed still at 0.01 mbar, and opened
again; open at 10 mbar under the override, and tripped at its release;
held with the arm out, and tripped when it was home; off in the cycle of
All off with a trip held.

At the screen, real bus, `vc-operator --backend igh --rt --rt-cpu 5` with
the same files, as `/var/log/vacuumcore/` has it:

| Check | Log |
|---|---|
| Startup | `policy`: `interlock 1 on_lost` on `chamber.v_gate`, "sends valve.close when lost; can be overridden" |
| Logging out with the override on and the pressure lost | Override 19:46:47, `ao.ch2` to 7 V 19:46:54, and no trip for the 8.6 s until `logout` 19:47:03; the gateway's `interlock.release` (cycle 6453, `cause` `logout`) and the `trip`, applied, in the same cycle. The operator saw the LED go off by itself |
| Bus lost with the gate open and a trip held | `ao.ch2` to 7 V in cycle 13178, held by "robot arm must be home" in 13180. `valve.reset` four times `rejected: bus not exchanging` (19:48:49 to 19:48:59), then applied to all three valves (gate: 19:49:07). No `trip` and no command to the gate from then until the operator's Open at 19:49:24. The operator watched the LED: good |
| Closing the window with the gate open and a trip held | Set up again, held in cycle 21087, `shutdown` 19:49:37. The operator watched the LED: good |
| `kill -9` (`pkill -KILL -x vc-operator`) with the gate open and a trip held | Held in cycle 3899 (19:50:21) and nothing after it: no `shutdown`. The shell printed "Killed"; the master was then idle with the 7 slaves in PREOP. The LED went off, "a second or two" after by the operator's estimate: longer than the watchdog's 100 ms, and not measured |

The EL2008's sync-manager watchdog, read afterwards from its registers:
divider (0x400) 2498, so a 100 µs tick; time (0x420) 1000, so 100 ms;
status (0x440) 0, expired; expiry count (0x442) 6.

Repeated to see the delay, held in cycle 3147 (19:53:29), killed beside a
printed "KILL": the LED went off very close to the text, and the operator
put the earlier "second or two" down to their own timing. The expiry count
went from 6 to 7, so the watchdog expired once more. The time was judged
by eye, not counted from frames.

The lost bus put `ao.ch2` at its safe value, 0 V, so the pressure condition
held again when the bus came back: this check did not have the condition
lost after Reset. `no_trip_switches_an_output_on` covers that, on the
simulator.

That session, with no load and not a timing run: 21 838 cycles, period min
9893 / mean 9999 / max 10119 µs, max latency 138 µs, 0 overruns.

After run 2: a bus that drops while starting faults every valve, as
`bench_valve.rs` already allowed for, and neither this test nor
`bench_interlocks` reset them. Both now do, only for an `IoInvalid` fault
after a counted startup loss, and print it. That this was run 2's cause is
likely, not shown: run 3 met the same fault in the same place, and run 2
did not print its own.

Timing (D49, D82), 2026-11-30: `--rt --rt-cpu 5`, `configs/bench.toml`,
`stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800` beside it, started just
before the application, `xfce4-power-manager` DPMS off and `light-locker`
stopped. In both runs the gate is open, the arm out, and the gauge at 7 V
(10 mbar). Run A's file is the bench file without its `on_lost` line,
rather than the Goal 7 files the criterion names, so that the trip is the
only difference; run B's has it, so the trip is held and tried again every
cycle.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: no trip, 19:57 to about 20:29 | 5, isolated | 192 659 | 9887 / 10000 / 10133 | 150 µs | 0 |
| B, first attempt, bus lost at 20:35:24, not counted | 5, isolated | 55 455 | 9893 / 10000 / 10114 | 143 µs | 0 |
| B, second attempt, bus lost at 20:57:34, not counted | 5, isolated | 63 391 | 9880 / 10000 / 10117 | 139 µs | 0 |
| A again: no trip, 21:02 to 21:32 | 5, isolated | 181 420 | 9892 / 10000 / 10130 | 143 µs | 0 |
| B, third attempt: trip held, 21:34 to 22:04 | 5, isolated | 182 221 | 9869 / 10000 / 10131 | 143 µs | 0 |

Run B, first attempt, 20:29:55, **not counted: the bus was lost** some time
before 20:37:38 (the log does not record a bus loss, so the moment is not
known). It had been set up as A, with the trip held from cycle 3719
(20:30:33); `stress-ng` was started after that, at 20:30:39, where A's was
started before the application. A lost bus clears a held trip and turns
everything off, so from there the run no longer tested what it was for.
Read while it was still running, with the bus back and the 7 slaves in OP:

- `ethercat master`: 0 lost frames; 295 456 sent and 295 455 received on
  the device.
- `enp1s0`: no receive, transmit, CRC, or drop errors. The EK1100's lost
  link count (0x310) is 1; the cable pull at 19:48 accounts for one. So
  nothing points at the cable. Its receive error counters are saturated
  (255) and say nothing about when.
- The card's interrupts are all on CPU 0 at FIFO 50 and NET_RX is nearly
  all there, beside `stress-ng`; the master's `EtherCAT-OP` thread is not
  real-time. IO pressure was 12 to 15 % ("some"), memory pressure 0.

The first reading of this was late frames, as in Goal 4 step 4.11's run 1.
The kernel log (`sudo dmesg`) does not support that: no datagram timed out
or went unmatched, and it names one terminal. At 20:35:24 slave 5, the
EL3314, went to SAFEOP with AL status 0x001B, "Sync manager watchdog"; the
working counter went to 8/9, and back to 9/9 within a second or so once the
master had acknowledged it.

- Read after the application closed: the EL3314's hardware watchdog expiry
  count (0x442) is 0, so its firmware reported this, not the chip's
  watchdog. The output terminals' counts are 9 (EL2008, 7 at 19:56), 12
  (EL4002), and 9 (EL2624). The EL2008's two more are what the two clean
  closes since account for, if each costs one, so it seems not to have
  gone 100 ms without data at 20:35:24.
- The EL3314 also reported 0x001B after the kill at 19:54:59, with the same
  count of 0, where every terminal had really stopped getting data.
- The trip check uses no signal of the EL3314, and the same terminal is in
  run A. Why its firmware saw a gap is not known. One event does not show
  that the trip has no part in it.

The application's line, for the 9.2 minutes it ran (bus loss included): 55 455
cycles, period min 9893 / mean 10000 / max 10114 µs, max latency 143 µs, 0
overruns. So the cyclic thread was on time throughout, the loss included.
The kernel log for the whole evening has that error at four times. At
three the data had really stopped, and slaves 3, 4, and 5 all reported it
within a second: the cable pulled (19:49:02, on reconnecting) and the two
kills (19:50:29, 19:54:59). At 20:35:24 slave 5 reported it alone, with
nothing stopped. Run A's 32 minutes have none, nor do the bench tests, the
one with 6 startup losses included, so those were something else.

The operator was not at the computer when it happened, and saw the `do.ch5`
LED off, and that it stayed off.

Run B, second attempt, 20:50:39, **not counted: the bus was lost again**,
before 20:59:12. `stress-ng` was started first (20:50:26), as in A, so
that difference is gone; held from cycle 3482 (20:51:15). Read while it was
running, with the bus back and the 7 slaves in OP: 0 lost frames, no new
carrier change, no slave port errors beyond the EK1100's old ones. The
output terminals' watchdog counts (EL2008 9, EL4002 12, EL2624 9) are the
ones read before this run, so none of them went 100 ms without data.

The kernel log: at 20:57:34, 6 min 54 s after the start and 6 min 19 s
after the trip was held, slave 5 (the EL3314) alone reported 0x001B again;
working counter 8/9, and 9/9 a second later. The same event as the first
(5 min 29 s and 4 min 51 s).

The trip cannot be called unlikely on this any more. A ran 32.1 minutes
with no loss; B lost the bus twice, the first time after 5.5 minutes and
the second after 6.9. If losses came by chance at that rate in both, 32
minutes without one would be well under a 2 % chance. Something differs
between the runs. Run A is to be repeated before anything is changed.

Run A again, 21:02:10 to 21:32:24 (30.2 minutes), set up the same way: no
loss, and no watchdog or working-counter message in the kernel log between
the bus reaching OP and the close. So A has 62 minutes with no loss, and B
two losses in 12.4 minutes up to them. If losses came at one rate in both,
both falling in B would have about a 3 % chance: suspicious, not proof.

Run B, third attempt, 21:34:31 to 22:04:53 (30.4 minutes), the trip held
from cycle 2230 (21:34:53), 30.0 minutes: the operator saw no loss. The
output terminals' watchdog counts are then 12 (EL2008), 15 (EL4002), and
12 (EL2624), each three more than during the second attempt, for the three
closes since (B, A, B). The kernel log between the bus
reaching OP (21:34:33) and the close (22:04:53) has no watchdog, slave
state, or working counter message: no loss.

Against D82: 0 overruns in all of them, and B's 143 µs is no worse than
A's 150 and 143 µs. The losses are not explained. Over all the runs, A has
62.3 minutes and no loss, B 42.8 minutes (up to each loss, and the third)
and two; at one rate in both, both would fall in B about 17 times in 100.
So the data no longer point at the trip in particular, and do not clear it.

The operator's note afterwards: **the screen still went black, after about
15 minutes**, with `xfce4-power-manager` DPMS off, `light-locker` stopped,
and the X screensaver timeout and DPMS off by `xset`. So blanking was not
off in these runs, whatever the settings above say, and what does it is
not known. In which runs was not noted; the 30-minute ones were long
enough for it. The two losses came at 5.5 and 6.9 minutes, before it.

### Recipes on the target (Goal 9 step 9.10)

2026-12-02, the same machine, branch `goal-9/target` on main at
`c64e549`. The cyclic task on the isolated core 5 (`--rt-cpu 5`). The
EL3314 is off the rail since Goal 8 (see the open issue below), so the
bus file is a throwaway, git-ignored `target/bench-mfc-no-tc.toml`:
`configs/bench-mfc.toml` without it, the EL2624 at position 5. The bench
as a small tool, `configs/bench-tool-devices.toml`, with
`configs/bench-behaviors/` and its new `recipe` behavior (per step a
flow on `mfc1`, a time, and `v2` open or closed, repeated until
stopped), and `configs/bench-recipes/flow_steps.json` (100 sccm with
`v2` open, 200 sccm closed, 50 sccm open, 1 s each).

Bench test, real bus (`VC_BENCH_BUS=$PWD/target/bench-mfc-no-tc.toml
cargo test --release -p vc-bench --features igh --test bench_behavior
-- --ignored --test-threads 1 --nocapture`): passed, the behaviors run
in 15.5 s, 1792 cycles. With Goal 7's behaviors, `recipe` loaded with
`flow_steps` and started: each step's flow controlling over the
loopback with `v2` as the step says, then step 1 again, then Stop and
`rest` to `Succeeded`.

At the screen, real bus, `vc-operator --backend igh --rt --rt-cpu 5
--config target/bench-mfc-no-tc.toml --devices
configs/bench-tool-devices.toml --behaviors configs/bench-behaviors
--recipes configs/bench-recipes` ("EtherCAT: 6 slaves match the bus
file"), as Admin, Bench in Behavior, `recipe` started from the
Behaviors tab's list with `flow_steps`, each checked by the operator:

| Check | Result |
|---|---|
| The run on screen | The step line on the Behaviors and Manual tabs; the step's column marked on the Recipe tab |
| The log | `behavior.start` on `bench.recipe` with `flow_steps`, its hash (`88ef10622134`), and every step's values; a `step` entry as each step began (Low, High, Settle, round again), each followed by its `v2` and flow commands, all `applied` |
| Close the window during a step | Every output off; `shutdown` in the log (21:33:54) |
| `pkill -9 -x vc-operator` during a step | Every output off |
| Pull the EtherCAT cable during a step, plug it back | Every output off at the pull and after |

The first of these sessions printed 12 901 cycles, period 9873 / 10000 /
10134 µs, max latency 165 µs, 0 overruns (not a timing run).

Timing (D82): two 30-minute runs on the same day, the command line above,
`stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800` beside it, the screen
allowed to blank. Run A has no behavior and the Manual tab showing; run B
has `recipe` on `flow_steps` running throughout and the Behaviors tab
showing.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: no behavior, 2026-12-02, about 21:39 to 22:13 | 5, isolated | 201 711 | 9880 / 10000 / 10128 | 142 µs | 0 |
| B: `recipe` running, 2026-12-02 22:14 to 2026-12-03 07:48 | 5, isolated | 3 448 711 | 9890 / 10000 / 10116 | 133 µs | 0 |

- Run A ran 33.6 minutes. The command log has its login (21:39:32) and
  its shutdown (22:13:03) and nothing between them: no behavior ran.
- Run B was left overnight: 3 448 711 cycles, 9.6 hours. `stress-ng`
  ran only its first 30 minutes (`--timeout 1800`); the rest was the
  recipe alone with the screen blanked. The log has its login (22:13:59),
  `recipe` started with `flow_steps` (22:14:16), and its shutdown
  (07:48:37), with the last step logged 0.3 s before it: 23 604 steps,
  7868 rounds of the three, every command `applied`, no stop, no lost bus
  and no refusal between.
- Both runs meet D82: no overrun, and the recipe running costs no
  latency (133 µs with it, 142 µs without).

Acceptance at the screen, 2026-12-03, demo tool on the simulator
(`vc-operator --behaviors <empty dir> --recipes <empty dir>`, so the
demo's built-in behaviors and its recipes written into the empty folder
at the first start), each checked and passed by the operator:

| Check | Result |
|---|---|
| A new recipe, as Process | `new_recipe` for `chamber.process`, three steps, one copied, saved; the file in the folder, `recipe.save` with its hash in the log |
| 800 W typed on the tab | Marked "above 600 W", Save disabled |
| 800 W typed into `oxide_etch.json` by hand | Listed as invalid with the step and `rf_power`, at startup and on the tab; Start refuses it with the same reason |
| As Operator | The recipe opens and reads; Save says it needs Process |
| `oxide_etch` run | The step line on the Behaviors tab, its column marked on the Recipe tab; the start in the log with name, hash and values, one `step` entry per step |
| A save during the run | The run unchanged; the next start logs the new hash (`f0670dda0199` before, `467f191d2adc` after) |
| `tool.run_recipe` with `descum` | Pumps the chamber down, runs `descum`, ends `recipe_done` |
| Start with no recipe | The screen offers none: Start on a recipe behavior opens the picker, which has only recipes and Cancel. The gateway's refusal ("needs a recipe", logged "refused: needs a recipe") is covered by `start_with_no_recipe_is_refused_with_needs_a_recipe` |
| All off during a step | The behavior stopped (`all off` in the log), every output off |
| `mfc_ar` full scale lowered to 80 (`--devices` a copy of the demo's) | `oxide_etch` (argon 100) invalid after the restart: "ar_flow 100 sccm is above 80 sccm, what `chamber.mfc_ar` takes", for both steps; nothing clamped |

A parameter added to a shape, and the notice naming it when a recipe is
opened, was seen in the step 9.7 review and is covered by
`the_notice_names_an_added_and_a_removed_parameter_and_a_narrowed_device`.

### The run screen on the target (Goal 10 step 10.10)

2026-12-06, the same machine, branch `goal-10/target` on main at
`53a3d61`. The cyclic task on the isolated core 5 (`--rt-cpu 5`), the
bus file `target/bench-mfc-no-tc.toml` and the bench tool as in 9.10.
New for this step: `configs/bench-run.json`, the bench's run screen,
given with the new `--run-screen <file>` option (without it the screen
is `run.json` beside the behaviors directory, and the repository's
`configs/` holds no `run.json` there). On it: a button each for
`exercise`, `cycle`, `rest` and `spin`; a recipe button on `recipe` with
`flow_steps`; a recipe selector on `recipe` with its asked values on the
object; a table of `g1`'s pressure and `mfc1`'s setpoint and flow; and
a status line for the bench. The gateway test
`the_bench_screen_matches_the_bench_tool` checks that every name on it
is on the bench tool.

Acceptance at the screen, demo tool on the simulator (`vc-operator
--behaviors <empty dir> --recipes <empty dir>`), checked and passed by
the operator: as Operator, Prepare started from the Run tab with its
button reading Stop while the Behaviors tab's Start still needs Service;
`oxide_etch` chosen in the selector, 45 s typed for the Etch time and
run, the chamber's status line showing the state, recipe, step and the
step's time to 45 s; the table showing the chamber pressure falling in a
pump down and the argon setpoint and flow in a step; as Viewer
everything visible and each greyed action saying what it needs. The
other criteria are covered by tests (the goal's step results list them).

At the screen, real bus, `vc-operator --backend igh --rt --rt-cpu 5
--config target/bench-mfc-no-tc.toml --devices
configs/bench-tool-devices.toml --behaviors configs/bench-behaviors
--recipes configs/bench-recipes --run-screen configs/bench-run.json`
("EtherCAT: 6 slaves match the bus file"), Bench put in Behavior at
Service from the Manual tab, then as Operator from the Run tab, checked
and passed by the operator: `exercise` started and stopped by its
button; `flow_steps` started by its recipe button and from the selector
and stopped by Stop; the table's `mfc1` flow following its setpoint
through the steps and the status line showing the run; as Viewer the
buttons greyed with what they need. The log has each as `run.start` or
`run.stop` with `"tab":"run"`, the recipe's start with its name, hash
(`88ef10622134`) and values, all `applied`. That session printed 11 443
cycles, period 9887 / 9999 / 10128 µs, max latency 157 µs, 0 overruns
(not a timing run).

Timing (D82): two 30-minute runs on the same evening, the command line
above, `stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800` beside it, the
screen allowed to blank, and in both `recipe` on `flow_steps` started
from the Run tab and running to the end, so the runs differ only in the
tab showing. Run A has the Manual tab showing; run B the Run tab, with
its table, status line and Stop button.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: Manual tab, 2026-12-06 17:22 to 17:52 | 5, isolated | 183 236 | 9883 / 9999 / 10131 | 138 µs | 0 |
| B: Run tab, 2026-12-06 17:52 to 18:28 | 5, isolated | 213 600 | 9891 / 10000 / 10113 | 141 µs | 0 |

- Both runs meet D82: no overrun, and the Run tab costs no latency:
  141 µs with it and 138 µs without is within the spread between runs
  (9.10's two were 142 and 133 µs, the higher one without a behavior).
- In both the recipe ran to the shutdown: the last step entry is 0.1 s
  (A) and 1.1 s (B) before it, every command `applied`, no stop and no
  refusal.
- The log lost behavior entries in both runs while the screen was
  blank: see the open issue below. The cyclic task was not affected.

### Throttle valve (Goal 11 step 11.3)

There is no MKS 153E on the bench (2026-12-11); the bench wires play
one, and the bench is as it is now, without the EL3314.
`configs/bench-apc.toml` and `configs/bench-apc-devices.toml`:

| Part of the 153E | Bench wire |
|---|---|
| Pressure set point (J1 pin 9) | `ao.ch1`, 0-10 V for 0-1000 mTorr, meter on it |
| Pressure output (pin 4) | `ai.ch1`, on the loopback from `ao.ch1`: a valve that holds its set point at once |
| Position output (pin 6) | `ai.ch2`, played through the loopback from `ao.ch2` (`ao.position_play`) |
| Manual open line (pin 19) | `relay.ch1` |
| Manual close line (pin 18) | `relay.ch2` |
| Open limit switch (pin 22) | `di.ch2`, played through the extra wire from `do.ch2` |
| Closed limit switch (pin 23) | `di.ch3`, played through the extra wire from `do.ch3` |

The bench check:

```
cargo test --release -p vc-bench --features igh --test bench_throttle_valve \
    -- --ignored --test-threads 1 --nocapture
```

It opens and closes the valve, playing each limit switch about 0.3 s
after the command; lets a travel timeout and both limit switches fault
it; holds 250 mTorr (2.50 V on the meter) with the position played at
40 %; opens it with a set point of 0; and ends with All off. Each step
prints the bus losses since the bus settled. Listen for relay 1 on open
and on a set point of 0, relay 2 on close, and neither in a fault or
after All off.

In the operator, the bench file's interlock uncommented (`apc.open`
needs `di.ch8`, played by `relay.ch4`):

```
vc-operator --backend igh --rt --rt-cpu 5 --config tools/bench/apc/bus.toml \
    --devices <a copy of tools/bench/apc/devices.toml, interlock uncommented>
```

From 0.15.0, `--tool tools/bench/apc --devices <the copy>`: the flag
comes before the folder's device file (section 11).

Results, 2026-12-11, branch `goal-11/throttle-valve-bench` on main at
`12bc2d7`, the bench check above: passed in 8.9 s. Every step reported
0 bus losses since the bus settled. Open in 0.320 s (the switch played
29 cycles after the command, as in 3.7). Travel timeout and both limit
switches each faulted it with both relays released. 250 mTorr read back
as 249.5 mTorr and settled in 0.030 s, the position played at 40 % read
39.9 %, and it held for 4 s with no deviation. A set point of 0 ended
in Controlling with relay 1 closed. All off left it Idle with every
output off. No command refused.

The same evening, the operator on the real bus with the bench files
(`vc-operator --backend igh --rt --rt-cpu 5 --config
configs/bench-apc.toml --devices configs/bench-apc-devices.toml`, a
build with `--features igh`): the throttle valve opened, closed, and
took a set pressure from the Manual tab's tray; checked and passed by
the operator. "EtherCAT: 6 slaves match the bus file"; the session
printed 14 260 cycles, period 9873 / 10000 / 10115 µs, max latency
153 µs, 0 overruns (not a timing run).

### Abort, hold, and retry on the target (Goal 11 step 11.13)

2026-12-12, the same machine, branch `goal-11/target` on main at
`3307920`. The cyclic task on the isolated core 5 (`--rt-cpu 5`), the
bus file `target/bench-mfc-no-tc.toml` and the bench tool as in 10.10.
New for this step: `bench.hold_cycle` ("Hold every 10 s") in
`configs/bench-behaviors/bench.json`, with a button on
`configs/bench-run.json`. It is a `hold` (100 retries) around a pass
that opens v2 and flows 100 sccm through `mfc1` for 10 s counted while
`mfc1` is controlling, then fails on purpose; `on_hold` and `on_abort`
set the flow to zero and close v2. v1's closed switch must be played
from `do.ch3`: with it off, v1 faults about 2 s after each Retry, since
Retry resets every faulted device of the system (D118), and that fault
holds the pass.

Acceptance at the screen, demo tool on the simulator (`vc-operator
--sim-force ai_rf.forward=6553`, so the RF generator faults as the
Descum step turns it on), checked and passed by the operator:
`tool.run_recipe` on `descum` from the Run tab holds the chamber with
RF off, the flows at zero, and the throttle valve open, and the tool's
status line says where and why; three Retries, then only Abort;
Abort of the process alone, and the tool goes on to its unload; Abort
of a load-lock behavior with no `on_abort` marks it Halted; Abort is
greyed while `tool.prepare` runs `pump_down`. Found at the screen: the
tool's button showed only an Abort of the whole run while the process
it started was held, so nothing on the demo's screen could retry it.
Fixed with the user's choice (D128): the tool's button shows the held
process's Retry above an Abort of the process alone.

On the real bus (`vc-operator --backend igh --rt --rt-cpu 5 --config
target/bench-mfc-no-tc.toml --devices configs/bench-tool-devices.toml
--behaviors configs/bench-behaviors --recipes configs/bench-recipes
--run-screen configs/bench-run.json`, "EtherCAT: 6 slaves match the bus
file"), checked and passed by the operator: `hold_cycle` started,
held at "End of pass", retried, and aborted from the Run tab, the flow
off and v2 closed after each hold and the abort. The `ao.ch1` to
`ai.ch1` loopback pulled during a pass: "device fault: bench.mfc1" held
it at 1.4 s counted; with the wire back, Retry finished the pass 8.9 s
later, the 8.6 s left and the flow's settling. Found in the log: a
Retry of the selected `bench.exercise` on the Behaviors tab retried the
held `hold_cycle` and was logged as `exercise`'s. Fixed (D129): an
Abort, a Retry, or a Halt naming another behavior is refused, in the
task and the gateway.

Timing (D82): two 30-minute runs on the same evening, the command line
above, `stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800` beside it, the
Run tab showing. Run A is the Goal 10 files' run, `recipe` on
`flow_steps`; run B is `hold_cycle`, retried every minute or two.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: `flow_steps`, 2026-12-12 18:31 to 19:01 | 5, isolated | 181 032 | 9829 / 9999 / 10145 | 176 µs | 0 |
| B: `hold_cycle` held and retried, 19:02 to 19:34 | 5, isolated | 187 637 | 9871 / 10000 / 10129 | 149 µs | 0 |

- Both runs meet D82: no overrun, and the run with holds and retries
  peaked lower than the one without (149 µs and 176 µs).
- Run A: 2 445 commands, all `applied`, no `lost` entry, the recipe
  running to the shutdown. Run B: 20 holds and 19 retries, all 101
  commands `applied`. 16 of its holds were v1's fault (`do.ch3` was
  off); the hold and retry path ran throughout either way.

Shutdown, with `hold_cycle` flowing, checked by the operator: closing
the application, `pkill -9 -x vc-operator`, and an EtherCAT cable pull
each left every output off.

### Process data on the target (Goal 12 step 12.14)

2026-12-14, the same machine, branch `goal-12/target` on main at
`28fdc7c`, version 0.12.0. The cyclic task on the isolated core 5
(`--rt-cpu 5`), the bus file `target/bench-mfc-no-tc.toml` and the
bench tool as in 11.13, `do.ch3` on.

At the screen, demo tool on the simulator (`vc-operator --behaviors
configs/demo-tool/behaviors --recipes configs/demo-tool/recipes
--runs-dir target/demo-runs`), checked and passed by the operator: a
descum drawn on sccm, mTorr, and W panes on one X axis, its step edges
named and its setpoints dashed; an entry unticked takes its line, and
its pane with the last one; a Y range typed for one pane holds while
the others stay automatic, and a double-click returns it; the
pump-down's pressure on a logarithmic axis from 700 Torr to 1e-4 Torr,
where `pump_down` ends; two descum runs with the O₂ flow changed
between them, the table naming the step, the parameter, and both
values; a run cut short by `kill -9`, listed as cut short and drawn to
its last row. With the 13 runs written for step 12.9
(`--runs-dir target/sample-runs`): ten descum runs with only
`apc.pressure` ticked start step 2 at one X lined up by step and at
different X by time, and a thirteenth is refused with the reason.

A row of 64 entries, the most a log shape has, timed on core 5 with
`taskset -c 5 cargo test --release -p vc-system --test rows --
--ignored --nocapture`: 100 000 rows, mean 308 ns, median 307 ns,
99.9 % 391 ns, max 5319 ns (not under real-time priority). No tool here
has 64 readings, and a shape cannot name one twice.

Timing (D82): two runs on the same evening, `stress-ng --cpu 5 --io 1
--vm 1 --timeout 1800` beside each, the Run tab showing, `recipe` on
`flow_steps` repeating. Run A has the Goal 11 behavior files, no log
(`--behaviors target/bench-timing-a`); run B logs `recipe`'s 3
readings every cycle, also while Held (`target/bench-timing-b`,
`period_ms` and `held_period_ms` 10).

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: no log | 5, isolated | 198 521 | 9857 / 10000 / 10133 | 150 µs | 0 |
| B: a row every cycle, 19:13 to 19:50 | 5, isolated | 222 590 | 9865 / 10000 / 10148 | 180 µs | 0 |

- No overrun in either. The criterion "no worse with" is not met as
  written: run B peaked 30 µs higher. Accepted by the user as the
  spread between two runs, not the cost of logging: a row costs about
  0.3 µs on the cyclic core, the file is written by the recorder on
  another core, and Goal 11's two runs on one evening differed by
  27 µs, the higher in the run doing less.
- Run B's file: 216 954 rows, every one 10 ms after the last, 0 lost,
  5.3 MB for 36 minutes, ended by All off (`halted`, "all off").

Run B's file on the chart, the whole run in view: it did not lock up,
but the cursor lagged by about half a second. Measured off screen, a
frame took 98 ms lined up by step and 14 ms by time, before
tessellation: about 2 200 step edges each a plot item in each pane, and
the line broken at each of some 6 500 parts, each kept whole. Fixed
(D138): 0.6 ms a frame either way.

Closing the window, `kill -9`, and pulling the EtherCAT cable, each
during a run on the real bus: every output went off, checked by the
operator.

### System settings and check results on the target (Goal 13 step 13.15)

2026-12-16, the same machine, branch `goal-13/target` at
`1919317`, version 0.13.0. The cyclic task on the isolated core 5
(`--rt-cpu 5`), the bus file `target/bench-mfc-no-tc.toml`, the bench
tool as in 11.13, `do.ch3` on.

New for this step: `flow_check` in `configs/bench-behaviors/bench.json`,
a bench version of the demo's checks. The bench system declares three
settings (`check_flow`, 100 sccm; `check_time`, 5 s;
`flow_drift_limit`, 5 sccm/min); the tree opens v2, sets the flow to
`check_flow`, waits 1 s, and holds it for `check_time` in a window
`flow`; two `rate` results read the window: the MFC's flow in sccm/min,
limited by `flow_drift_limit`, and the gauge's pressure in mbar/min.
The bench gauge is in mbar, so a flow by rate of rise, which needs a
pressure in Torr, cannot run here; the demo's checks are on the
simulator (`crates/vc-gateway/tests/demo_checks.rs`). The same check
runs on the simulator in `crates/vc-gateway/tests/bench_checks.rs`.

Timing (D82): two 30-minute runs on the same evening, `stress-ng --cpu
5 --io 1 --vm 1 --timeout 1800` beside each, the Run tab showing. Run
A has the Goal 12 run, `recipe` on `flow_steps` repeating
(`--behaviors configs/bench-behaviors`); run B has a tool behavior
that runs `bench.flow_check` over and over (`--behaviors
target/bench-timing-13`: the bench file and a `tool.json` with
`check_forever`, a `repeat` of a `run`).

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: `flow_steps` | 5, isolated | 191 448 | 9859 / 10000 / 10142 | 185 µs | 0 |
| B: `flow_check` throughout, 19:30 to 20:07 | 5, isolated | 224 066 | 9867 / 10000 / 10160 | 167 µs | 0 |

- Both meet D82: no overrun, and the run with the checks peaked lower
  than the one without (167 µs and 185 µs).
- Run B wrote 323 runs of `flow_check`, none with a lost row: 322
  succeeded, each with both results; one, halted when `check_forever`
  was aborted, has none, with "the run ended halted". The flow's drift
  was −0.15 to +0.16 sccm/min, all in limit; the pressure's rate 0,
  the gauge's voltage being played back constant. Each window had 50
  rows at 100 ms (4.9 s, the first and last edge rows apart).
- With `stress-ng` beside it the window sometimes stopped drawing for a
  second or two: "Running 75.2 s" on the Run tab stood still and then
  jumped. That is the window waiting for one of five cores against
  seven stressors at ordinary priority; the cyclic task, on its own
  core at real-time priority, is what the table measures.

At the screen, checked and passed by the operator, after run B:
Datalog's Results subtab drew the 322 flow drifts by date with the
limit as a line, and Open run showed the run's flow with its window
shaded. Check time saved at 2 s and the drift limit at 1 sccm/min in
Settings, System settings, and one more `flow_check`: its window had 20
rows (1.9 s) and recorded a limit of 1, and the limit line stepped from
5 to 1 at that run, the earlier runs' limits as they were.

Closing the application, `pkill -9 -x vc-operator`, and pulling the
EtherCAT cable, each during a `flow_check`: the flow went to 0 and v2
closed, checked by the operator.

### Editors on the target (Goal 14 step 14.12)

2026-12-18, the same machine. Run A on the tag `v0.13.0` (`16f30b6`),
run B on branch `goal-14/target` at `551c335`, version 0.14.0. The
cyclic task on the isolated core 5 (`--rt-cpu 5`), the bus file
`target/bench-mfc-no-tc.toml`, the bench tool as in 13.15, `do.ch3` on.
Run B adds `--layout target/bench-layout.json`: without it the layout
would be saved beside the behaviors directory, here
`configs/layout.json` in the repository.

Timing (D82): two runs on the same day, the command line of 13.15,
`stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800` beside each, `recipe`
on `flow_steps` repeating. Before run B's stress, at Admin, a line was
drawn on the Manual tab's editor and saved once, which wrote
`target/bench-layout.json`; through the run the editor stayed open and
a line's point was dragged now and then.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: 0.13, `flow_steps` | 5, isolated | 520 128 | 9876 / 10000 / 10131 | 138 µs | 0 |
| B: 0.14, layout editor open, a line dragged | 5, isolated | 185 696 | 9877 / 10000 / 10127 | 155 µs | 0 |

- Against D82: 0 overruns in both, but run B's maximum latency is 17 µs
  above run A's, so the criterion as written is not met, as in Goal 7
  step 7.12.
- The runs differ in more than the editor: run A's cycles are about 87
  minutes, so `stress-ng` was beside it for only its first 30; run B's
  are about 31 minutes, nearly all under the stress.
- Both are within what this machine has shown under the stress: 13.15's
  two runs on 0.13 peaked at 185 µs and 167 µs, and all are under D49's
  200 µs.

At the screen, checked and passed by the operator on 0.14:

- The light theme, with its warm grey background (`#f6f5f3`), reads
  well on the target's screen; the seed stays `#93918c` (D156).
- A layout saved during a run of `flow_steps` was accepted and the run
  went on.
- A TOML file given to `--layout` (`target/bench-dmm.toml`) stopped
  startup with the file's name and `cargo xtask layout-json`. The same
  with the 0.13 layout file `xtask/fixtures/demo-tool-layout-0.13.toml`
  on the simulator. A layout file with an unknown key is the test
  `an_unknown_key_names_its_system_and_the_key` in `vc-config`.

Closing the application, `pkill -9 -x vc-operator`, and pulling the
EtherCAT cable, each during a run: every output went off, checked by
the operator.

### Tool folders on the target (Goal 15 step 15.10)

2026-12-20, the same machine. Run A on the tag `v0.14.0` (`45fbbbe`),
with the command line of 14.12; run B on branch `goal-15/target` at
`47a086f`, version 0.15.0, with the bench as a tool folder:

```
target/release/vc-operator --backend igh --rt --rt-cpu 5 \
  --tool tools/bench/small-tool --config target/bench-mfc-no-tc.toml
```

`--config` comes after `--tool` and takes the bus file's place, as every
0.14 flag does. Both on the isolated core 5, `do.ch3` on.

Timing (D165): two runs on the same day, `stress-ng --cpu 5 --io 1 --vm 1
--timeout 1800` beside each, `recipe` on `flow_steps` repeating.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: 0.14, the 0.14 flags | 5, isolated | 184 691 | 9881 / 10000 / 10122 | 153 µs | 0 |
| B: 0.15, `--tool tools/bench/small-tool` | 5, isolated | 198 506 | 9845 / 10000 / 10112 | 159 µs | 0 |

- Against D165: 0 overruns in both, both under 200 µs, and run B 6 µs
  above run A, within 35 µs. Under D82 as written it would not have
  been met. D165 was written from this machine's earlier runs after
  these two.
- The tool folder is read once at startup; nothing of Goal 15 runs on
  the cyclic core.
- Both runs used the target's places of 0.13: `/etc/vacuumcore/access.toml`,
  `/var/lib/vacuumcore/runs`, and `/var/log/vacuumcore`, printed at
  startup. Run B's first start had no recipe in
  `/var/lib/vacuumcore/recipes` (run A took `--recipes
  configs/bench-recipes`), so it copied the tool's `flow_steps` there
  with a note; later starts did not.

Closing the application, `pkill -9 -x vc-operator`, and pulling the
EtherCAT cable, each during a run on 0.15: every output went off,
checked by the operator. The `strace` check of every path opened was
not made (`strace` is not installed on the target); the paths were
checked against `--where` and the Files table by the tests and at the
screen.

### Kernel 6.12.122 and the native igb driver (2026-12-21)

After the update to `6.12.122+deb13-rt-amd64` and the module rebuild
([After a kernel update](#after-a-kernel-update)), a quick timing check on
the generic driver, then the same on IgH's native `igb` driver. IgH
1.6.13, `vc-operator` 0.15.0:

```
target/release/vc-operator --backend igh --rt --rt-cpu 5 \
  --tool tools/bench/small-tool --config target/bench-mfc-no-tc.toml
```

`stress-ng --cpu 5 --io 1 --vm 1 --timeout 600` beside each.

| Driver | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns | Lost frames |
|---|---|---|---|---|---|---|
| `ec_generic` over `igb` | 5, isolated | 59 999 | 9868 / 9999 / 10152 | 163 µs | 0 | 0 |
| `ec_igb` | 5, isolated | 59 996 | 9889 / 9999 / 10129 | 155 µs | 0 | 0 |

- These are not a D165 pair: 10 minutes each, not 30, with no recipe
  running and no output commanded.
- No sign of a timing regression from the kernel: both are under 200 µs
  and close to step 15.10's 153 and 159 µs.
- The 8 µs between the drivers is within the spread of two runs that
  differ in nothing (D165), so no gain from `ec_igb` was measured. The
  machine is back on the generic driver, as D5 says.
- The latency is how late the cyclic thread wakes, not how long a reply
  takes. So this does not settle whether `ec_igb` would prevent the late
  replies suspected in step 4.11's bus losses.

To try `ec_igb` again: add `--enable-igb` to the `configure` line, build
and install the modules as after a kernel update, then stop the service
**before** changing `DEVICE_MODULES` to `"igb"` in `/etc/ethercat.conf`,
and start it again. A `restart` after the change tries to unload the wrong
driver and fails. The same order goes back to `"generic"`. `enp1s0` is gone
from the network interfaces while `ec_igb` runs. The usual rebuild after a
kernel update does not build `ec_igb`, so a machine left on `"igb"` would
come up without a bus.

### Device documents on the target (Goal 16 step 16.12)

2026-12-23, the same machine, kernel 6.12.122. Run A on the tag `v0.15.0`
(`e82247c`); run B on version 0.16.0, branch `goal-16/version` on
`7080935`:

```
target/release/vc-operator --backend igh --rt --rt-cpu 5 \
  --tool tools/bench/small-tool --config target/bench-mfc-no-tc.toml
```

Timing (D165): two runs on the same evening, `stress-ng --cpu 5 --io 1
--vm 1 --timeout 1800` beside each, `do.ch3` on, `recipe` on
`flow_steps` repeating.

| Run | Cyclic core | Cycles | Period min / mean / max (µs) | Max latency | Overruns |
|---|---|---|---|---|---|
| A: 0.15 | 5, isolated | 168 713 | 9866 / 10000 / 10130 | 161 µs | 0 |
| B: 0.16 | 5, isolated | 186 978 | 9859 / 10000 / 10136 | 167 µs | 0 |

- Against D165: 0 overruns in both, both under 200 µs, and run B 6 µs
  above run A, within 35 µs.
- Run A is 28 minutes, not 30: it was closed before its load ended. The
  user kept it. A shorter run A has less time to reach a high latency, so
  it does not make B look better.
- `ethercat master` showed 0 lost frames after both.

Closing the application, pulling the EtherCAT cable, and `pkill -9 -f
vc-operator-0.16`, each on 0.16 with `do.ch3` on and `recipe` running:
every output went off, checked by the operator. The turbo pump's test
was run the same evening; see "Turbo pump" above.

### The evaporator's devices on the bench (Goal 21 step 21.9)

Run 2026-12-27: the scripts of step 2 passed, and the outputs went off in step 4.
The timing of step 3 was accepted by the user for now, with a 30-minute pair
owed. This is the list that was followed, with the results at its end.

There is no cryo pump, indexer, or dome on the bench: its wires play their
sensors. The rail as `ethercat slaves` showed it on 2026-12-27 is EK1100,
EL2008, EL1008, EL3062, EL4002, EL2624, EL6021, and all four bus files are for
that one. If a terminal has been added or taken off since, the program says
which before it starts, and nothing is switched.

**1. Wires.** Every one is from an earlier goal. Look that each is still there,
with the 24 V off:

| From | To | Used by |
|---|---|---|
| EL2624 relay 1 | EL1008 input 5 | indexer: index |
| EL2624 relay 2 | EL1008 input 6 | cryo: compressor runs; indexer: bit 1; dome: once a turn |
| EL2624 relay 3 | EL1008 input 7 | indexer: bit 2 |
| EL2624 relay 4 | EL1008 input 8 | indexer: bit 3; cryo and dome: interlock |
| EL2008 output 1 | EL1008 input 1 | indexer: interlock; step 4: once a turn |
| EL4002 channel 1 | EL3062 channel 1 | cryo: sensor's voltage; dome: its speed read back |

Each relay's other contact is at 24 V. Nothing but LEDs may be on EL2008
outputs 4, 5, and 6. Put a voltmeter on EL4002 channel 1, and one on channel 2
for step 4.

**2. The three scripts,** about two minutes together. Close every other program
that uses the bus first; "Device or resource busy" means that one still does.

```
cargo test --release -p vc-bench --features igh --test bench_evaporator \
    -- --ignored --test-threads 1 --nocapture
```

One alone: put `the_cryo_pump`, `the_geneva_indexer`, or `the_rotation_drive`
before the `--`. Each line that begins with `LOOK` is held for about three
seconds, to compare with the meter and the LEDs:

| Script | What to see |
|---|---|
| Cryo pump | About 0.41 V at 290 K and 2.02 V at 12 K. Output 4 on from Start, and still on in the `warm` fault; off when the interlock is lost and after All off |
| Geneva indexer | Output 4 on in a move and off at the pocket. From 3 to 1, output 5 comes on half a second before output 4. Both off after All off |
| Rotation drive | 5.00 V at 30 turns a minute, 1.25 V while it parks, and 0 V in a fault, when parked, and after All off |

Keep what they print: the three temperatures, the times to the motor and the
speed going off, and the bus losses, which must be 0.

**3. Timing** (D165, D216), both runs on the same day, about 30 minutes each, with the
screen's lock and blanking off. Run A is the program as it was before this
goal, `99eea28`, with only the measurements of D215 added, in `target/bench-a/`:

```
target/bench-a/vc-operator --backend igh --rt --rt-cpu 5 \
    --tool tools/bench/small-tool --config target/bench-a/bus.toml
```

Start `recipe` on `flow_steps`, and again whenever it ends. Beside it, in
another terminal:

```
stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800
```

Close the window when `stress-ng` ends, and keep the line with the cycles. Then
run B, the program with the three kinds, in `target/bench-b/`. Both are copies,
so that no build or `cargo run` replaces them:

```
target/bench-b/vc-operator --backend igh --rt --rt-cpu 5 \
    --tool tools/bench/evaporator
```

Run C is the new program on run A's set-up, used as run A is:

```
target/bench-b/vc-operator --backend igh --rt --rt-cpu 5 \
    --tool tools/bench/small-tool --config target/bench-a/bus.toml
```

For run B, log in as Admin. On the Maintenance tab set `ao.ch1.value` to 0.405 V, which is
290 K, before anything else: at 0 V the cryo pump faults. On the Manual tab:

- `cryo`: Start. Output 6 goes on, and it is `cooling`.
- `crucible`: Go to pocket 2. Output 4 goes on, and it is `moving`.
- `dome`: Start at 30. The meter on channel 2 shows 5.00 V, and it is `starting`.

Their time-outs are three hours long in this set-up, so all three stay on with
nobody playing them. Run `stress-ng` beside it as in run A. It passes with 0
overruns in both, both maximum latencies under 200 µs, and the 99.9 % level of run
B at most 35 µs above run A's (D216).

**4. Outputs off,** with the three devices on as in run B, each from a new
start. Look at outputs 4 and 6 and the meter on channel 2 each time:

- Close the window.
- `pkill -9 -x vc-operator`
- Pull the EtherCAT cable. Put it back: the outputs stay off, and the devices
  say `io_invalid`.

The LEDs go off and the meter goes to 0 V within about 0.1 s.

| Check | Result |
|---|---|
| Cryo pump script, 2026-12-27 | Passed. 10, 15, and 20 K played read 10.11, 15.05, and 20.04 K. Compressor lost 520 ms after its contact opened, cool-down time-out after 5000 ms |
| Geneva indexer script, 2026-12-27 | Passed. The motor went off 20 ms after the index relay was set, and came on 500 ms after the direction. `MoveTimeout` after 3000 ms, `WrongPosition` and `NoPosition` after 20 ms, `Overran` and `PositionLost` after 70 ms |
| Rotation drive script, 2026-12-27 | Passed. The speed at zero 20 ms after the sensor relay was set, start time-out after 12000 ms |
| The three scripts together | 113 s, 0 bus losses at every step |
| Meter and LEDs as the `LOOK` lines say | Not looked at, by the user's choice: the numbers read back through the loopback wires are taken |
| Run A, 2026-12-27 | 191 188 cycles, period 9838 / 10000 / 10157 µs, max latency 181 µs, 0 overruns |
| Run B, 2026-12-27 | 195 593 cycles, period 9824 / 10000 / 10195 µs, max latency 204 µs, 0 overruns. **Not met:** over 200 µs, though 23 µs above run A |
| Run A again, 2026-12-27, after a reboot | 183 265 cycles, period 9858 / 9999 / 10143 µs, max latency 149 µs, 0 overruns |
| Run B again, the same | 185 127 cycles, period 9838 / 10000 / 10188 µs, max latency 198 µs, 0 overruns. **Not met:** 49 µs above run A, where 35 is allowed |
| A 30-minute pair by D216 | Not run then: the user accepted the timing for now (2026-12-27) on the three 10-minute runs below. Run 2026-12-28 and met, under "The simulator window's goal on the target" |
| Off after closing, `kill -9`, cable pulled, 2026-12-27 | LEDs 4 and 6 went off in all three, seen by the user. After the cable was back each device took a Reset, so each had faulted, and by the command log none was started before it. The dome's speed was not metered |

A relay on the bench is seen one cycle later than on the simulator, 20 ms in
place of 10: its contact and the EL1008's filter. The measured speed, 56.1 for a
pulse a second, is read 70 ms after the next pulse was due, and falls while it
waits for one.

Run B of 2026-12-27 does not meet D165. It is the first run on core 5 over
200 µs, and run A, without the new kinds, was at 181 µs already, against a mean
of 152. The figure is how late the thread wakes, taken before the cycle's work
begins, so the three kinds' own work is not in it. The program sent no command
from 19:05 until it was closed at 19:36.

The second pair, after a reboot, does not meet it either, so chance is a weaker
explanation: run B was above run A by 23 and by 49 µs, where nine earlier pairs
went from −27 to +30. The pairs do not say what it comes from, because they
differ in two things at once: the program, and what it runs. Run A has the small
bench tool with `flow_steps` repeating, and run B has the three new kinds waiting
with their outputs on. In the cyclic task the new program differs only in the new
kinds' own code. Next is run C, the new program on run A's set-up: against run A
it shows the program alone, and against run B the set-up alone.

The runs above gave one number each, their worst cycle. From here on the program
prints a second line (D215): the mean delay, what 99.9 % of the wake-ups are
within, how many were over 100, 150, and 200 µs, and how long the cycles' work
took. To find the cause, runs A, C, and B of 10 minutes each are enough
(`stress-ng ... --timeout 600`): 60 000 cycles show the spread. The step is
judged by a pair of 30-minute runs (D216).

| 10-minute run | Max latency | The second line |
|---|---|---|
| A, 63 435 cycles | 199 µs | mean 24.3, 99.9 % within 154 µs, over 100/150/200: 2323/86/0; work mean 63.2, max 463.4 µs |
| C, 62 720 cycles | 149 µs | mean 18.2, 99.9 % within 123 µs, over: 465/0/0; work mean 62.0, max 448.8 µs |
| B, 65 224 cycles | 127 µs | mean 26.0, 99.9 % within 106 µs, over: 135/0/0; work mean 78.5, max 456.5 µs |

2026-12-27, in that order between 21:00 and 21:44, 0 overruns in each. Run B is the
best of the three by its late wake-ups and run A, the old program, the worst, so
neither the program nor the new kinds make the thread wake later. What the two
failed pairs show is how much this machine differs from run to run: the old
program alone had maxima of 181, 149, and 199 µs that evening.

Run B's work was 16 µs a cycle longer on average, and why is not known. It is not
the kinds' own code: the task without the bus takes 0.95 µs a cycle on the small
tool and 0.86 µs on the three kinds. It is 0.8 % of a cycle in all.

In run B `ao.ch1` was at 0.4 and then 0.5 V: the Maintenance tab's field did not
take 0.405. It sent each digit as it was typed, 0 V first. It now sends the whole
value on Enter (D214).

### The simulator window's goal on the target (Goal 22 step 22.9)

Run 2026-12-28; every check met. Goal 22 adds nothing to the cyclic task on the real bus: its loop
that can pause is used with the simulator only. This run shows that. The set-up,
the wires, and the rail are those of "The evaporator's devices on the bench"
above.

**1. Timing** (D216), both runs on the same day, 30 minutes each, with the
screen's lock and blanking off and every other program that uses the bus closed.
Run A is the program from before Goal 21, the same one as there, so that this
pair is also the one Goal 21 owes. Run B is `main` with Goal 22, `4ae16d0`, in
`target/bench-22b/`.

Run A. Start `recipe` on `flow_steps`, and again whenever it ends:

```
target/bench-a/vc-operator --backend igh --rt --rt-cpu 5 \
    --tool tools/bench/small-tool --config target/bench-a/bus.toml
```

Run B. As Admin, set `ao.ch1.value` to 0.405 V on the Maintenance tab and press
Enter, before anything else. Then on the Manual tab: `cryo` Start, `crucible` Go
to pocket 2, `dome` Start at 30:

```
target/bench-22b/vc-operator --backend igh --rt --rt-cpu 5 \
    --tool tools/bench/evaporator
```

Beside each, in another terminal, and close the window when it ends:

```
stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800
```

Keep both lines that each run prints at its end. It passes with 0 overruns in
both, both maximum latencies under 200 µs, and the 99.9 % level of run B at most
35 µs above run A's. If it does not, the program from just before Goal 22,
`39d592f`, is in `target/bench-22a/`: on run B's set-up it shows Goal 22 alone.

**2. Nothing of the simulator.** In run B, look that the status bar has no button
for the simulator window.

**3. Outputs off,** with the three devices on as in run B, each from a new start:
close the window; `pkill -9 -x vc-operator`; pull the EtherCAT cable. Outputs 4 and
6 go off each time, and stay off when the cable is back.

| Check | Result |
|---|---|
| Run A, 2026-12-28 | 190 261 cycles, period 9871 / 10000 / 10144 µs, max latency 149 µs, 0 overruns. Mean 18.0, 99.9 % within 110 µs, over 100/150/200: 554/0/0; work mean 63.1, max 470.2 µs. `stress-ng` beside it for its 30 minutes |
| Run B, 2026-12-28 | 186 364 cycles, period 9858 / 10000 / 10139 µs, max latency 168 µs, 0 overruns. Mean 36.6, 99.9 % within 129 µs, over 100/150/200: 2550/21/0; work mean 99.6, max 478.9 µs. The three devices were started in the first 38 s and got no other command; `stress-ng` beside it for its 30 minutes |
| The pair by D216 | **Met.** 0 overruns, both maxima under 200 µs, the 99.9 % level of B 19 µs above A's, where 35 is allowed |
| No simulator button on the real bus, 2026-12-28 | None, seen by the user |
| Off after closing, `kill -9`, cable pulled, 2026-12-28 | Outputs 4 and 6 went off in all three, seen by the user |

Run B's work took 36 µs a cycle longer on average than run A's. Yesterday's
10-minute pair, before Goal 22, differed by 15 µs in the same way, with 78.5 µs
for run B. Why is not known in either case, nor whether Goal 22 has a part in it:
`target/bench-22a/` on run B's set-up would show that. The longest cycle's work is
as it was, 479 µs of 10,000.

### Faults by hand against their trials (Goal 23 step 23.10)

Run 2026-12-29 by the user; all four faults went as their trials say. The user chose
them the same day. Each was made on the real bus and held against its cell, so that it
is known where the simulator and the hardware differ. This is the list that was
followed, with the results at its end. The set-up is `tools/bench/trials`: behavior `flow` opens a valve, asks for
250 sccm for 20 s, and shuts both. The rail is that of "The evaporator's devices on
the bench" above.

**1. Before.** Nothing but an LED on EL2008 output 1. Close every other program that
uses the bus. A voltmeter on EL4002 channel 1 is useful. Two loop wires are used:

| From | To | Plays |
|---|---|---|
| EL2008 output 1 | EL1008 input 1 | the valve's open switch |
| EL4002 channel 1 | EL3062 channel 1 | the flow that is read back |

Pull a wire at its **output** end, so that the end that hangs loose is not live, and
keep it clear of everything else. Pull nothing but these two and the EtherCAT cable.

**2. Start** the program and log in as Service or higher. On the Behaviors tab put
"By hand" in Behavior.

```
target/bench-23/vc-operator --backend igh --rt --rt-cpu 5 --tool tools/bench/trials
```

**3. Run `flow` once with nothing broken.** It succeeds after 20.56 s. If it does
not, the rest says nothing.

**4. The faults,** one run of `flow` each. "During the flow" is some 5 to 15 s after
the start. After each, put the wire or the cable back, press Reset on both devices,
and put "By hand" in Behavior again where it is in Manual.

| | Fault | The trial says |
|---|---|---|
| a | The switch's wire pulled before the start | `v1` faults with `open_timeout` 2.00 s after the start, and the run fails at 2.04 s. No flow is asked for |
| b | The switch's wire pulled during the flow | `v1` faults with `position_lost` 0.06 s after the pull; then the flow is set to 0, and the run fails 0.04 s after the fault |
| c | The flow's wire pulled during the flow | `mfc1` faults with `deviation` 1.00 s after the pull; the valve is told to shut 0.04 s after the fault, and the run fails 0.34 s after it |
| d | The EtherCAT cable pulled during the flow | Within 0.02 s the bus is lost, the run is halted, and both devices fault with `io_invalid` |

Look at the LED and the meter each time: both are to go off, in d by the terminals'
own watchdogs, within about 0.1 s. In a trial of a to c the last lines say that the
valve is not shut or the flow not idle. That is because the device is in Fault, which
is all that can be known there: nothing is simulated behind these two.

The command log has every time but that of the pull. For c the run's process data
has the flow each 0.1 s, so it shows when that fell.

**5. Results**

| Fault | Date | Real bus | Against the trial |
|---|---|---|---|
| none | 2026-12-29 | Succeeded after 20.59 s | 0.03 s later than 20.56 s: `flowing` came at 0.27 s and not 0.24 s, by the way through the terminals and the wires. The rest is the same |
| a | 2026-12-29 | The run aborted at 2.01 s for `v1`'s fault and failed at 2.04 s. No flow was asked for: setpoint 0 throughout | The same, to the cycle |
| b | 2026-12-29 | Aborted at 7.30 s for `v1`'s fault, flow set to 0 after 0.02 s, failed after 0.03 s | The same from the abort on. The 0.06 s from the pull to the fault cannot be checked: nothing records the pull |
| c | 2026-12-29 | The flow read 249.6 sccm, then 197.9 at 6.90 s, 0.4 at 7.00 s, and 0.1 or less from 7.60 s. Aborted at 7.91 s for `mfc1`'s fault, valve told to shut after 0.03 s, failed after 0.33 s | The same from the abort on. The fault came 1.0 to 1.1 s after the flow began to fall, where the trial has 1.00 s |
| d | 2026-12-29 | Halted at 8.12 s, bus lost, "By hand" in Manual | The same: the run was halted, not aborted. The 0.02 s from the pull cannot be checked |

The user watched the outputs and said that all four looked good. 28 625 cycles in the
session, 0 overruns, max latency 188 µs.

What differs from the simulator:

- A wire that is pulled does not read 0 at once: the open input fell within about
  0.1 s, and then read 0.03 to 0.4 sccm. The trial sets it to 0 in one cycle. It
  changes nothing here, since the time runs from where the flow leaves its band.
- After the cable a Reset was refused, "bus not exchanging", 25 to 36 s after the
  bus was lost, and taken at 54 s. When the cable was put back was not noted, so
  this is not the time the bus needs. The simulator does not have that wait at all,
  which every document of the trials says.

### The trials' goal on the target (Goal 23 step 23.12)

Run 2026-12-29; every check met. Goal 23 adds nothing to the cyclic task on the real bus; the application
gained `--replay`. The set-up, the wires, and the rail are those of "The evaporator's
devices on the bench" above.

**1. Timing** (D216), both runs on the same day, 30 minutes each, with the screen's
lock and blanking off and every other program that uses the bus closed. Both do the
same thing on the same set-up. Run A is the program from before Goal 23, `4ae16d0`,
which was run B of Goal 22; no code changed from there to the start of this goal. Run B
is the program with it, in `target/bench-23/`.

Run A:

```
target/bench-22b/vc-operator --backend igh --rt --rt-cpu 5 \
    --tool tools/bench/small-tool --config target/bench-a/bus.toml
```

Run B:

```
target/bench-23/vc-operator --backend igh --rt --rt-cpu 5 \
    --tool tools/bench/small-tool --config target/bench-a/bus.toml
```

In each, log in as Service or higher, put "Bench" in Behavior, and start `recipe` on
`flow_steps`, which repeats until it is stopped. Beside it, in another terminal, and close the window when it ends:

```
stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800
```

Keep both lines that each run prints at its end. It passes with 0 overruns in both,
both maximum latencies under 200 µs, and the 99.9 % level of run B at most 35 µs above
run A's.

**2. Nothing of this goal on the real bus.** In run B the status bar has no button for
the simulator window. `--replay` with `--backend igh` is refused by name.

**3. Outputs off,** with `recipe` running, so that the LED on EL2008 output 5 blinks
and the meter on EL4002 channel 1 steps. Both go off each time: close the window (the end
of run B will do); from a new start, `pkill -9 -x vc-operator`. The cable was pulled in
step 23.10, with this same program.

| Check | Result |
|---|---|
| Run A, 2026-12-29 | 184 098 cycles, period 9869 / 9999 / 10146 µs, max latency 163 µs, 0 overruns. Mean 19.1, 99.9 % within 119 µs, over 100/150/200: 1341/4/0; work mean 64.0, max 545.0 µs. `recipe` ran, `stress-ng` beside it for its 30 minutes |
| Run B, 2026-12-29 | 185 334 cycles, period 9853 / 10000 / 10151 µs, max latency 170 µs, 0 overruns. Mean 18.6, 99.9 % within 124 µs, over 100/150/200: 1697/10/0; work mean 62.5, max 600.2 µs. The same beside it; 150 MB of memory was free at its start, where run A had 511 |
| The pair by D216 | **Met.** 0 overruns, both maxima under 200 µs, the 99.9 % level of B 5 µs above A's, where 35 is allowed |
| No simulator button on the real bus, 2026-12-29 | None, seen by the user |
| `--replay` with `--backend igh`, 2026-12-29 | Refused before the bus is opened: "--replay is for the simulator: a trial is never run on the real bus" |
| Off after closing, 2026-12-29 | The LED and the meter went off, seen by the user, at the end of both runs with `recipe` running |
| Off after `kill -9`, 2026-12-29 | The LED and the meter went off, seen by the user. `recipe` had run for 37 s, and the log ends in the middle of a step with no `shutdown` entry |
| Off after the cable was pulled, 2026-12-29 | In step 23.10, fault d, watched by the user |

### Serial instruments on the target (Goal 17 step 17.15)

Run 2026-12-30. **Timing** (D216), both runs on the same day, 30 minutes each, from the
operator application on the small bench set-up, with `recipe` on `flow_steps` running and
`stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800` beside it. The heater's switch was off.

- Run A is version 0.16.0, the program from before Goal 17, with only the lines that
  print the spread (D215) added, and the same bus without the port.
- Run B is this branch, with the EL6021's port and the E5CC in the bus file, polled at
  9600 baud all through. After 10 minutes one wire of the serial line was taken off, and
  put back a minute later.

| Check | Result |
|---|---|
| Run A | 184 201 cycles, period 9932 / 9999 / 10066 µs, max latency 77 µs, 0 overruns. Mean 7.4, 99.9 % within 52 µs, none over 100 µs; work mean 22.8, max 205.9 µs. The screen was locked for 16 s of it, at 14:28:35 |
| Run B | 182 265 cycles, period 9933 / 9999 / 10072 µs, max latency 78 µs, 0 overruns. Mean 7.7, 99.9 % within 55 µs, none over 100 µs; work mean 28.0, max 250.0 µs |
| The pair by D216 | **Met.** 0 overruns, both maxima under 200 µs, the 99.9 % level of B 3 µs above A's, where 35 is allowed |
| The line unplugged and back, in run B | Logged as `lost` at 15:16:57 and `back` at 15:17:58, `recipe` running on. Two timeouts and one malformed answer up to the loss, after 6514 polls |

- **A first run B gave no timing.** `light-locker` locked the screen at 14:56:37, and the
  window was not drawn from then on. At the end the window did not close within 3 s of
  SIGTERM, so the program exited without its last lines. The log's last six minutes and
  its `shutdown` entry were lost: what waits for the window is only in memory. The run
  file was complete, so the cyclic task had gone on. The run was repeated with
  XFCE's presentation mode on, which kept the screen from locking. Fixed 2026-12-31
  (D227), and tested on this computer on the simulator, with a display that was stopped
  from answering: an instrument lost after that was in the log while the program ran on,
  and SIGTERM ended the log with `shutdown` and printed the timing. The program of run B
  lost both in the same test. Not yet repeated with the real screen lock or on the bus.
- **Not to be compared with the runs before this day.** On the morning of 2026-12-30 a
  second 8 GB memory module was fitted, in DIMM2 beside the one in DIMM1. The day before, the pair of
  Goal 23 had 99.9 % within 119 and 124 µs and maxima of 163 and 170 µs, with nearly the
  same program as run B here. The memory is the likely reason, by two channels in place of
  one, but it was not tested by taking the module out, and the computer was also started
  again in between.

### The Omega on the target (Goal 24 step 24.9)

Run 2027-01-01. **Timing** (D216), both runs on the same morning, 30 minutes each, made as
those of Goal 17 above: the operator application on the small bench set-up, `recipe` on
`flow_steps`, `stress-ng --cpu 5 --io 1 --vm 1 --timeout 1800` beside it, the heater's switch
off, and XFCE's presentation mode on.

- Run A is version 0.23.0, on the same bus without the port, so the Omega is not polled.
- Run B is this branch (commit `2064082`), with the EL6021's port and the CN16DPT in the bus
  file, polled at 9600 baud all through.

| Check | Result |
|---|---|
| Run A | 183 043 cycles, period 9928 / 10000 / 10066 µs, max latency 80 µs, 0 overruns. Mean 8.0, 99.9 % within 57 µs, none over 100 µs; work mean 24.8, max 196.4 µs |
| Run B | 184 966 cycles, period 9929 / 10000 / 10069 µs, max latency 75 µs, 0 overruns. Mean 9.1, 99.9 % within 57 µs, none over 100 µs; work mean 33.5, max 267.8 µs |
| The pair by D216 | **Met.** 0 overruns, both maxima under 200 µs, the 99.9 % level of B the same as A's, where 35 µs more is allowed |
| The line in run B | No errors in about 17 000 requests over 30 minutes, read by the user on the Maintenance tab; no `lost` entry in the log |

- **Work per cycle is 8.7 µs more in B**, 0.09 % of a cycle. That is the port, its
  instrument, and whatever else differs between the two versions; they were not separated.

### Cyclic control integrity on the target (Goal 25 step 25.7)

Run 2027-01-02. All of it passed.
**1. Timing** (D216, D246), both runs on the same morning, 30 minutes each, made as
those of Goal 24 above with `target/bench-25/run.sh a` and then `b`: the operator
application on the small bench set-up, `recipe` on `flow_steps`, `stress-ng --cpu 5 --io 1
--vm 1 --timeout 1800` beside it, the heater's switch off, and XFCE's presentation mode on.
Run A is version 0.24.0 with its own tool files, run B is 0.25.0. Both are on the same bus
file, without the serial port's instrument.

It passes with 0 overruns in both, both maximum latencies under 200 µs, the 99.9 % level of
run B at most 35 µs above run A's, and in each the longest work of a cycle at most 5 ms.

**2. Outputs off,** with 0.25.0 and `recipe` running, so that the LED on EL2008 output 5
blinks and the meter on EL4002 channel 1 steps. Both go off each time: All off; the window
closed (the end of run B will do); from a new start, `pkill -9 -x vc-operator-b`.

| Check | Result |
|---|---|
| Run A | 184 947 cycles, period 9921 / 9999 / 10078 µs, max latency 91 µs, 0 overruns. Mean 10.3, 99.9 % within 60 µs, none over 100 µs; work mean 32.3, max 217.9 µs |
| Run B | 182 424 cycles, period 9924 / 10000 / 10074 µs, max latency 81 µs, 0 overruns. Mean 10.3, 99.9 % within 60 µs, none over 100 µs; work mean 34.1, max 198.8 µs |
| The pair by D216, and the work by D246 | **Met.** 0 overruns, both maxima under 200 µs, the 99.9 % level of B the same as A's, where 35 µs more is allowed; the longest work 0.22 ms, where 5 is allowed |
| Off when the program is closed | **Yes.** LED and meter seen to go off by the user at the end of run B, which SIGTERM closed with `recipe` running |
| Off after All off | **Yes,** seen by the user |
| Off after `kill -9` | **Yes,** seen by the user |

- **Work per cycle is 1.8 µs more in B**, 0.02 % of a cycle.
- **At the end of run A the window did not close within 3 s of SIGTERM.** That is version
  0.24.0. The outputs were off by then, and the log has its `shutdown` and the timing its
  lines, as D227 has it. Why the window did not answer was not looked for; run B's closed
  in time.

### Where the wake-up latency comes from (2026-12-21)

*Later:* these are from before the second memory module of 2026-12-30, after which the
latency was about half (the section above). They have not been repeated since.

A quick look at why the worst case is about 150 µs, with short
`cyclictest` runs on the isolated core 5, without VacuumCore or the bus.
Kernel 6.12.122 and the command line of 2026-12-01. **Nothing tried
helped, and every setting was put back.**

```
cyclictest -m -q -p 80 -a 5 -t 1 -i 10000 -D 60 -h 400
```

"Full load" is `stress-ng --cpu 5 --io 1 --vm 1`. All at a 10 ms interval:

| Run | Length | Average | Maximum |
|---|---|---|---|
| Quiet | 15 s | 37 µs | 111 µs |
| `stress-ng --cpu 5` only | 15 s | 39 µs | 162 µs |
| Full load | 60 s | 41 µs | 135 µs |
| Full load, core 5 kept from idling by a `SCHED_IDLE` loop | 15 s | 56 µs | 167 µs |
| Full load, a second thread waking core 5 every 1 ms | 15 s | 38 µs | 110 µs |
| Quiet, `kernel.timer_migration=0` | 15 s | 39 µs | 130 µs |
| Full load, `kernel.timer_migration=0` | 60 s | 54 µs | 155 µs |
| Quiet, uncore minimum 4.3 GHz (default 800 MHz) | 15 s | 36 µs | 121 µs |
| Full load, uncore minimum 4.3 GHz | 60 s | 47 µs | 132 µs |

- **Not the load, and not idle states:** a quiet machine is about as late
  as a loaded one, and keeping core 5 awake does not help.
- **Not timer migration:** by default, 10 ms timers of core 5 fire on
  other cores (2 timer interrupts on core 5 for 800 wake-ups). With
  migration off they fire on core 5, and the latency is no better.
- **Use a 10 ms interval to compare with VacuumCore.** At 1 ms the average
  was 2 to 22 µs from run to run, so the 1 ms baseline in this file reads
  better than the cyclic task can do. The average rises to about 40 µs by
  4 to 5 ms and then stays level.
- **Kernel tracers, 15 s each, quiet:** `timerlat` at 10 ms had the timer
  interrupt up to 46 µs late and the thread up to 94 µs late, with a median
  of 2.3 µs. `osnoise` counted no interrupt, softirq, or thread on core 5,
  so the isolation works. It counted about 1300 short stalls a second that
  it puts down to hardware, the longest 26 µs.
- What is left is most likely this machine's hardware or firmware. That is
  an inference: the cause was not found. For tighter timing, run the
  command above on another machine before tuning this one further.

### Owed: the throttle valve on a real MKS 153E

When a 153E is on the bench, before anything is driven (D124, Goal 11
step 11.3), check from MKS's manual and at the valve, and record here:

1. The polarity of the manual open and close lines (J1 pins 19 and 18):
   whether a relay contact to ground drives them, as the bench file
   assumes, or they need a level.
2. What the valve does with every output off: 0 V set point and both
   lines released. The simulator assumes it opens under its own
   control; VacuumCore calls that Idle and only watches.
3. Which line wins if both are driven. The simulator holds the valve
   still; VacuumCore never drives both.
4. Whether the valve can leave its end while its line is on, as when the
   supply fails or it is moved by hand, and what its limit switches then
   say. VacuumCore does not notice it: the valve stays `open` or
   `closed`, and an interlock that requires that state is still met
   (found in Goal 16 step 16.9). With the answer to 2, decide whether it
   should fault, as a valve does with `position_lost`: a fault switches
   every output off, which may open a valve that was held closed.

Then run the bench check above on the real valve, with its own
transducer or its pressure input played from `ao.ch2`, and settle the
travel, settle, and deviation times for the device file.

### Fixed: the log lost behavior entries while the window was not drawn

Found in step 10.10's timing runs (2026-12-06). The cyclic task hands
behavior events (each step, each command a behavior sends, state
changes) to a ring of 1024 (`vc_api::local::EVENT_CAPACITY`), and the
gateway empties it in `Gateway::poll`, which the operator application
calls once a frame. With the screen blanked, the window was not drawn,
so nothing emptied the ring: the next 1024 events were kept, every
event after that was dropped, and when the screen woke to close the
application the kept ones were written with that moment's time.

- Run A: entries from about 17:31 on were written late, and the events
  of cycles 135 921 to 182 787 were lost (about 17:44 to 17:52, 469 s
  of steps); the kept ones were written at 17:52:12.
- Run B: entries from 17:57 on were written late, and cycles 77 712 to
  212 304 were lost (about 18:05 to 18:28, 1346 s); the kept ones were
  written at 18:28:05.
- Command outcomes (`run.start`, `run.stop`) were not lost: none was
  sent while the screen was blank.
- 9.10's overnight run B logged all 23 604 steps with the screen
  "blanked", so the window was still drawn then; what differs today
  (blanking allowed by the session's settings rather than off by
  `xset`) is not yet pinned down.

Fixed (D114): the gateway's ring drain thread empties the event and
outcome rings every 10 ms whether or not the window is drawn, each
behavior and trip entry is dated by its event's cycle, and anything
dropped is logged as a `lost` entry with the counts. The tests in
`crates/vc-gateway/tests/ring_drain.rs` push three ringfuls with no
`poll` and find every one, and check that an entry written late keeps
its cycle's time.

Confirmed on the target, 2026-12-06 19:34:10 to 20:04:45: a 30-minute
run built with the fix, `stress-ng` beside it, and `flow_steps` started
from the Run tab. The screen blanked for several minutes during it (the
operator's observation; the log does not record it).

- 184 810 cycles: period min 9862 / mean 9999 / max 10 132 µs, maximum
  latency 165 µs, 0 overruns (10.10: 138 and 141 µs).
- 3759 entries, 1250 of them steps, in cycle order from 19:34:21 to
  20:04:44, the largest gap between two 1.57 s (one step's length).
- Each entry's time is within 0.010 s (one cycle, with the log's
  millisecond rounding) of what the cycle numbers give, so none was
  dated at the moment the screen woke.
- No `lost` entry.

### Open issue: the EL3314 drops out alone

2026-11-30: twice, at 20:35:24 and 20:57:34, the EL3314 alone went to SAFEOP
with AL status 0x001B and came back in about a second, with the bus otherwise
exchanging and the cyclic thread on time (above). The task counts that as a
lost bus, rightly: three cycles with an incomplete working counter. Its own
hardware watchdog count stayed 0 and no other terminal reported anything.
Not known why. Both were in runs of the operator application under
`stress-ng` with a trip held; neither the trip's absence nor its presence
has been shown to matter. The next day's runs, below, replaced the list of
what to look at next.

The operator also saw, once that evening (time not noted), a Zigbee light
above the station brighten by itself. It may be unrelated. It may also be a
sign of interference or a supply disturbance that reached both, from a
terminal or from outside; nothing recorded tells these apart. If it happens
again, note the time, to hold against the kernel log. To look at: the 24 V
supply and its grounding and shields, the relay contacts and what they
switch, and whether a loss and the light coincide.

#### 2026-12-01: run A lost the bus too, and a run without the EL3314

The kernel command line was changed and the computer rebooted before these
runs: `isolcpus=managed_irq,domain,5 nohz_full=5 rcu_nocbs=5
irqaffinity=0-4 rcu_nocb_poll intel_pstate=disable processor.max_cstate=1
intel_idle.max_cstate=0 nosoftlockup tsc=reliable i915.enable_dc=0
i915.disable_power_well=0`. The block was switched off and its terminals
reseated. The load, the two files, and the setup are those of 8.8 above.
`stress-ng` was given 30 minutes for the first three rows (the second and
third ran past its end) and 8 hours for the last two.

| Run | Cycles | Max latency | Minutes to loss or end | Loss |
|---|---|---|---|---|
| B, 11:10:21 | 38 463 | 141 µs | 3.5 | 11:13:50 |
| A, 11:19:54 | 232 497 | 148 µs | 38.7 | none |
| B, 12:05:56, left on the Run tab | 263 821 | 139 µs | 44.0 | none |
| A, 12:53:26 (no `on_lost`) | 1 122 992 | 160 µs | 68.0, then 119 more with the outputs safe | 14:01:25 |
| B, 16:08:02, **EL3314 removed** | 841 140 | 166 µs | 140.2 | none |

0 overruns in all of them. Both losses were the same event as on 11-30: the
EL3314 alone to SAFEOP with AL status 0x001B, the working counter 8/9 and
9/9 again within a second or so. The time after the loss at 14:01:25 is not
counted as A.

Tally, minutes to each loss or end, both days:

| | Minutes | Losses |
|---|---|---|
| A, EL3314 fitted | 169.0 | 1 |
| B, EL3314 fitted | 90.3 | 3 |
| B, EL3314 removed | 140.2 | 0 |

- **The trip is not needed for a loss**: A has no `on_lost` and lost the
  bus. Whether it makes one likelier is not known; at one rate in A and B,
  at least three of four falling in B has about a 12 % chance. On the
  simulator, with the same inputs, A and B wrote the same outputs in all
  236 445 cycles compared (held for 232 497).
- **Reseating and the new command line did not fix it.** A
  loss does not need the screen to have blanked (11:13:50 came 3.5 minutes
  in). The one 44-minute B left on the Run tab, with the screen on, was
  clean; one run does not show that the tab matters.
- The EL3314 reports "sync manager watchdog" with none armed by our
  configuration: SM2 has length 0, is disabled, and has its watchdog bit
  clear, and SM3, inputs, has it disabled. (From the catalogue, the
  terminal's PDO listing and the IgH source; the live registers were not
  read in OP.) Its hardware count (0x442) stayed 0. Frames: 0 lost, no
  NIC errors, port CRC counts 0 since the 11:08 reset. So the terminal's
  firmware raised it. What upsets the firmware is not known: the terminal,
  its E-bus supply or contacts, or its thermocouple wiring.
- The EL3314: HW 02, SW 02, EEPROM revision 0017. Channels 3 and 4 are open
  and report an error.
- Without it, six terminals (the EL2624 at position 5), 8/8, no message in
  the kernel log during the run. At the rate seen with it, 4 losses in 259.3
  minutes, 140.2 clean minutes has about an 18 % chance by luck, so this
  points at it and does not show it. About 4.8 h clean in total is 5 %,
  9.3 h is 1 %.

Not explained: the forwarded-error counts went from 4 to 10 over the run
that lost the bus at 14:01:25, where each start earlier that day had added
2, and the B that lost the bus that day had 0. The EL1008's PDI watchdog
count read 1 then, with no earlier reading. Counters were not reset before
the 16:08 run, so its EK1100 port 1 count of 255 cannot be placed.

Screen: blank on return from the 14:01:25 run, time not known, with
`light-locker` not running. `xfce4-power-manager` was running with DPMS on
and off after 31 minutes, its settings file written while the settings
window was open, so what it was before is not known. Suspected, not shown.

Next: the same run overnight (`ethercat crc reset` first), then the
EL3314 refitted without its thermocouples, to tell the terminal from its
wiring. Another terminal dropping would point at the E-bus supply or the
coupler. Whether a pass without the EL3314 counts for 8.8 is not decided.
While it is out, `configs/bench.toml` does not match the block.

### Open issue: an output pulses on when the cable is put back

Found by the user on 2026-12-30, in Goal 19 step 19.10. Relay 1 was on when the
EtherCAT cable came out. It went off, as it should. When the cable was put back
it closed for a moment, long before the bus ran again: its light and that of the
input its contact is wired to both flashed, for about 30 ms by a phone's video, which
is about one of its frames. Not every time: of six pulls at 10 ms, three gave none, one did for
certain, and in the first two it was seen at least once.

**Any output that is on when the cable comes out can do this,** however long the
cable was out. Until it is fixed: switch off the supply of what must not pulse
(gas, a heater, RF) before the cable is put back. What a pulse would make
dangerous needs an interlock in hardware in any case.

**The cause is the network card** (an Intel I210, driver `igb`, under IgH's generic
driver). For some milliseconds after the pull the computer does not know that the link
is gone and hands over more frames. The card keeps them, and sends them as soon
as the link is back. They still say "on". VacuumCore's next frame says "off".
At 10 ms a cycle a frame falls into that time only now and then.

Shown with `bench_cable`, which sends every 1 ms and counts the frames that IgH
has sent and not got back, against before the pull:

| Pull | With the cable out | With it back |
|---|---|---|
| 3 pulls | 7, 5, 7 missing | 0, 0, 0 |
| 1 pull | 7 | 0 |
| 1 pull | 0 | 0 |
| 4 pulls, the card reset while the cable was out | 3, 5, 6, 7 | 4, 6, 7, 8 |

- Without a reset every frame came back, so the terminals were sent it.
- **With a reset none did.** One more is missing each time: a new one, lost as the
  link started. The bus came back as usual. The reset, as root:
  `ip link set enp1s0 down`, a second later `ip link set enp1s0 up`.
- No relay flashed at 1 ms, as expected: the last frames kept there already say
  "off".
- The pulse itself was not seen in the same pull as the frame that made it: the
  counts at 10 ms were taken in two pulls, which kept no frame and gave no flash.
- Earlier cable pulls in this file say that the outputs stayed off once the cable
  was back. They were judged by eye and would have missed a flash.

Not built: a service that resets the port each time the link drops
(`ROADMAP.md`).

**IgH's own `igb` driver would not cure it,** by its source (1.6.13, for kernel 6.12);
not tried. It looks at the link every 2 s only and never empties the card. So up to 2 s of
frames could be kept, and nearly all would say "off", since VacuumCore switches off within
three cycles: a relay would seldom have time to move, though a fast output may. When the
look at the link falls just after the pull, the last frame kept still says "on". The next
look can then be 2 s after the cable is back, so that pulse would last until the
terminal's watchdog ends it, some 100 ms.

### Wanted: a screen that can go black without costing latency

The operator wants the station's screen to be able to blank with no effect
on the cyclic thread. Goals 4 and 6 had latency spikes with blanking (D50);
Goal 7's run A (141 µs), and by the operator's note at least some of this
evening's 30-minute runs (143 to 150 µs), had a black screen and no spike,
so being black may not be the cause, and waking up may. To test: one thing at a time, with the moments of blanking
and waking noted against a latency log with times (the application prints
only one maximum for the whole run, and does not log bus losses, so neither
can be placed in time today).

### Open issue: rare segfault at panel startup

2026-11-17: `vc-bench --backend igh --rt` crashed with "Segmentation
fault" right after "EtherCAT: 7 slaves match the bus file", before the
window appeared. The bus check had passed, so the bus was about to be
activated or had just been. Nothing was left behind: core dumps were off
and the kernel log was not readable. Starts on the 17th:

| Setup | Starts | Crashes |
|---|---|---|
| Real bus, panel, `--rt` (about 10 by hand, 170 in loops of 4 s each) | about 180 | 2 |
| Real bus, panel, `--rt`, under gdb | 41 | 0 |
| Real bus, `--rt`, no panel (a throwaway probe) | 41 | 0 |
| Simulator, panel, `--rt` | 30 | 0 |

So about 1 start in 100, seen only with the real bus and the panel
together. The counts are too small to rule out the other setups. The
crash comes before any output can be switched on, and the terminals'
watchdogs hold the outputs off, so it does not leave anything driven.
Read-through of the code that runs at that point found nothing: the IgH
calls added in step 2.5 match the 1.6.13 library source, and the RT
setup touches only its own arguments.

To catch it, run the panel from a shell with core dumps enabled; a crash
leaves `core` in the current directory (ignored by git):

```
ulimit -c unlimited
cargo run --release -p vc-bench --features igh -- --backend igh --rt
gdb -batch -ex "thread apply all bt" target/release/vc-bench core
```

2026-12-29: once on the simulator too, with no real bus and no `--rt`:
`vc-operator --tool rie --replay '…'` (Goal 23, step 23.9), from `cargo run` in
a terminal, crashed before a window appeared. The last line it printed was the
note on the recipes, and the last in the command log the `replay` line, so
the cyclic thread was running. Core dumps were off again. Starts on that day
in loops, from no terminal, at most five at once:

| Setup (simulator, `vc-operator`) | Starts | Crashes |
|---|---|---|
| By hand, `--replay`, from the terminal | 5 | 1 |
| `--replay`, in loops | 350 | 0 |
| `--sim-window`, no replay, in loops | 33 | 0 |
| Neither, in loops | 237 | 0 |

It may be the same crash or another. If it is the same, it does not need the
real bus. At 1 start in 100, 620 clean ones would come by luck about once in
500 times, so on this setup it is rarer, or needs something that the loops do
not have, such as the terminal. Whether replay has a part in it is not known.
There is no `gdb` on the target; a small library that prints a backtrace on
SIGSEGV, loaded with `LD_PRELOAD`, does without.

### Fixed: segfault on exit after SIGTERM

2026-11-26: on the simulator, `pkill -TERM -x vc-operator` with the window
open printed "signal SIGTERM: outputs switched off, exiting" and then the
shell reported "Segmentation fault" (exit 139). The outputs were already
off; the crash was in process teardown. Closing the window exited cleanly.

Cause: the signal thread (`vc-signals`, `crates/vc-host/src/signals.rs`)
switched the outputs off and then called `std::process::exit` itself. `exit`
runs the C libraries' exit handlers and destructors (X11, Mesa) on that
thread while the GUI thread is still drawing through them. That is a race,
and the crash depends on where the GUI thread happens to be. The eframe
`BadAccess` panic seen after "outputs switched off" on 2026-11-17 (see the
`bench-crash-hunt` skill) is the same race. It could not be reproduced
here: 179 SIGTERM exits of the old `vc-operator` on the simulator (115 one
at a time at 0.6 to 4 s after start, 64 with eight running at once) all
exited 143. So it is rare on this machine, and no backtrace was taken.

Fix: the signal thread still runs the shutdown cycles first, then asks the
window to close (`ViewportCommand::Close` and a repaint, set up by each
app's `main` through `SignalExit::on_signal_close`). `eframe::run_native`
returns as for a normal close, `on_exit` prints the timing line, and
`SignalExit::finish` exits from the main thread with `128 + signal` (143
for SIGTERM). A signal that comes before the window exists closes it as soon
as `main` sets it up. If the window has not closed within 3 s of the
signal, the signal thread exits itself, as before. After the fix: 20 SIGTERM exits in a row each for `vc-operator`
and `vc-bench`, all exit 143 with the timing line, about 0.2 s from the
signal to the exit.

The open startup segfault above does not look related. That crash comes
before the window appears, with no signal sent, and only with the real bus.
This one is at exit after a signal, on the simulator.
