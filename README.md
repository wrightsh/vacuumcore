# VacuumCore

Open-source control core for vacuum process equipment common to the
semiconductor industry: RIE, PECVD, sputter, and similar tools.

VacuumCore is the **background service**. It owns the fieldbus, runs the
real-time control loop, and executes the state machines and behavior trees
that drive the tool. The operator-facing application is a second program in
this repository that talks to VacuumCore over an API.

> Status: see [ROADMAP.md](ROADMAP.md) for what works today and what is
> in progress.

## The model

A tool is a tree:

```
Tool                      e.g. an RIE
└── System                e.g. process chamber, loadlock
    └── Device            e.g. valve, MFC, pump, gauge
        └── I/O           digital / analog inputs and outputs
```

- **I/O** is Beckhoff EtherCAT terminals, reached through the
  [IgH EtherCAT Master](https://gitlab.com/etherlab.org/ethercat).
- **Devices** run state machines that control their I/O.
- **Systems** run behavior trees that control their devices.
- **Recipes** give a system's behavior the values of one run: its
  parameters, and a list of steps. A recipe never names a device.
- **The run screen** is where an operator runs the tool: buttons that
  start behaviors and recipes, tables of readings, and status lines, on
  a canvas an Admin lays out.

## Platform

- Debian with a PREEMPT_RT kernel (target)
- Rust, Cargo workspace
- IgH EtherCAT Master 1.6
- `egui` for any UI that ships from this repository (bench and diagnostic panels)

Development on macOS or non-RT Linux is supported through a simulated I/O
backend; only the IgH backend needs the target platform.

## Setting up a new machine

Two kinds of machine:

- **Development:** any Debian desktop. Builds everything and runs the bench
  panel against the simulated bus. No EtherCAT, no real-time kernel.
- **Bench target:** a dedicated Debian 13 machine with a PREEMPT_RT kernel,
  the IgH EtherCAT master, and an Ethernet port for the bus only. This is
  what runs the real terminals. [docs/target-setup.md](docs/target-setup.md)
  explains each step and records the measurements.

The bench target runs Debian 13 (trixie) (decision D26). The target setup
was first done on Debian 12 (bookworm); the script works on both.

### Development machine

1. Packages. The libraries in the second line are what the panel window
   loads at run time; a Debian desktop normally has them already.

   ```bash
   sudo apt update
   sudo apt install build-essential pkg-config git curl \
       libgl1 libegl1 libxkbcommon-x11-0 libx11-xcb1 libxcursor1 libxi6 libxrandr2 libwayland-client0
   ```

2. Rust, from rustup rather than Debian's packages, which are too old (the
   workspace needs Rust 1.86 and edition 2024):

   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   source ~/.cargo/env
   rustup component add rustfmt clippy
   ```

3. The repository. Over SSH, add a key to your GitHub account first; or
   use the `https://` URL.

   ```bash
   git clone git@github.com:wrightsh/vacuumcore.git
   cd vacuumcore
   ```

4. Check it builds and passes, then open the panel on the simulator:

   ```bash
   cargo xtask ci
   cargo run --release -p vc-bench
   ```

   `cargo xtask ci` runs formatting, clippy, a check of the device
   documents, every test, and last the trials, as the GitHub workflow does.
   The trials take some minutes; `--no-trials` leaves them out. The panel shows the bench bus from
   `tools/bench/bus.toml` with its outputs looped back to its inputs.

   On a HiDPI screen under X11, the panel takes its scale from `Xft.dpi`,
   not from XFCE's or GNOME's window scaling, which only GTK apps read.
   Set the scale for the session in `~/.xsessionrc`, then log in again:

   ```bash
   export WINIT_X11_SCALE_FACTOR=2
   ```

5. Run the operator application on the simulator. With no flags it
   runs the demo tool, an RIE, from `tools/rie/`:

   ```bash
   cargo run --release -p vc-operator
   ```

   A tool is a folder under `tools/`, started with `--tool` and its name
   (a built-in tool) or its folder:

   ```bash
   cargo run --release -p vc-operator -- --tool evaporator
   cargo run --release -p vc-operator -- --tool test-two-systems
   cargo run --release -p vc-operator -- --tool tools/bench/small-tool
   ```

   What you save (behaviors, recipes, the run screen, the layout,
   settings) and what is recorded (runs and the command log) are kept
   for each tool in your config and data directories; the tool folder
   itself is never written. To see where every file is and why, open
   Settings → Files, or print the same table without starting the tool:

   ```bash
   cargo run --release -p vc-operator -- --where
   ```

   The simulator models the plant behind the terminals. To see what it has
   of a tool, and what can go wrong with each part:

   ```bash
   cargo run --release -p vc-operator -- --sim-list
   ```

   Set a fault from that list with `--sim-fault`, from the start or a number
   of seconds after it. This one leaks 5 Torr·l/s into the chamber at 150 s,
   by when `Pump down` can have reached high vacuum:

   ```bash
   cargo run --release -p vc-operator -- --sim-fault ai.ch1.value:leak=5@150
   ```

   It may repeat. A tool's bus file can hold the same as `[[sim.fault]]`
   entries (`target`, `fault`, `value`, `after_s`).

   To watch the plant itself, open the simulator window with its button in
   the status bar, or from the start:

   ```bash
   cargo run --release -p vc-operator -- --sim-window
   ```

   It draws each part as it actually is, beside what the tool reads of it,
   and the gas that flows between them. Drag to move the picture and scroll to
   zoom. Click a part to make something go wrong with it. Pause, or Space, stops
   the simulator between two cycles, and Step runs some more; until then
   every command waits, All off too. What a tool does on the
   simulator shows its logic against a model, not against the hardware.

6. See what a tool does when something breaks. The trials run every behavior
   with each simulated fault at each point, and judge the run. The results are in
   `docs/trials/`, the failing ones first. To run one of them again:

   ```bash
   cargo xtask trials --tool rie --cell 'chamber.vent / chamber.g_chamber:dead @ before'
   ```

   To watch it, paused one cycle before its fault, with the simulator window open:

   ```bash
   cargo run --release -p vc-operator -- --tool rie --replay 'chamber.vent / chamber.g_chamber:dead @ before'
   ```

   After a change to a behavior, this runs it and the tool behaviors that run it,
   and says what is not as it was approved, in seconds:

   ```bash
   cargo xtask trials --tool rie --check --behavior chamber.vent
   ```

   `--as-started` tries what you saved on the Behaviors tab in place of the tool
   folder's files. A tool of your own needs a `trials.toml`, and a folder for its
   results, named with `--out`.

### Bench target

Do the development steps first, then:

1. **Real-time kernel.** Install it and reboot into it:

   ```bash
   sudo apt install linux-image-rt-amd64 linux-headers-rt-amd64
   sudo reboot
   uname -v          # must contain PREEMPT_RT
   ```

2. **Isolate two cores** for the cyclic task. In `/etc/default/grub`, add
   `isolcpus=2,3` to `GRUB_CMDLINE_LINUX_DEFAULT`, for example
   `GRUB_CMDLINE_LINUX_DEFAULT="quiet isolcpus=2,3"`, then:

   ```bash
   sudo update-grub
   sudo reboot
   cat /sys/devices/system/cpu/isolated     # 2-3
   ```

   On a CPU with hyper-threading, isolate both threads of a physical core
   instead (`cat /sys/devices/system/cpu/cpu2/topology/thread_siblings_list`
   names the pair; the current bench uses `isolcpus=2,8`). Pass the core you
   run on to `vc-bench --rt-cpu` and to the setup script as `RT_CPU` (the
   default is core 3).

3. **BIOS:** turn Secure Boot off (the self-built IgH modules are unsigned
   and the kernel rejects them otherwise). Limit deep C-states and turn off
   power saving on the EtherCAT port, if the firmware has those settings.

4. **Find the EtherCAT port.** Plug the cable from the EK1100 into the port
   you will use for the bus and nothing else, and note its name:

   ```bash
   ip -br link
   ```

5. **IgH master, permissions, and limits.** The script builds IgH 1.6.13
   from source into `~/src/ethercat`, removes any packaged IgH, configures
   master 0 on that port, keeps NetworkManager off it, and creates the
   `vacuumcore` group with real-time limits. Replace `enp1s0` with your
   port's name:

   ```bash
   sudo ETHERCAT_IFACE=enp1s0 docs/target-setup.sh install
   ```

   Log out and back in afterwards so you are in the `vacuumcore` group
   (`id` lists it).

6. **Check the bus** before running any VacuumCore code. All slaves should
   be listed, in PREOP:

   ```bash
   ethercat master
   ethercat slaves
   ```

7. **Build with EtherCAT and check against the bench.** These need the
   terminals and wiring described in the Goal 2 plan; `--scan` prints a bus
   file for whatever is on the rail if it differs from
   `tools/bench/bus.toml`.

   ```bash
   cargo xtask ci --igh
   cargo run --release -p vc-bench --features igh -- --scan
   cargo test --release -p vc-ethercat --features igh -- --ignored --test-threads 1
   cargo run --release -p vc-bench --features igh -- --backend igh --rt
   ```

8. **Optional tools** for timing and crash hunting (`stress-ng` and
   `cyclictest` are already installed by the script):

   ```bash
   sudo apt install gdb
   sudo docs/target-setup.sh baseline     # cyclictest under load, 1 hour
   ```

## Documents

| File | What it covers |
|---|---|
| [ROADMAP.md](ROADMAP.md) | What works, what is in progress, what is next |
| [docs/devices/](docs/devices/README.md) | How each kind of device works, what it assumes, and the devices of each tool |
| [docs/architecture.md](docs/architecture.md) | Long-term structure and the rules that hold across goals |
| [docs/goals/goal-01-digital-io.md](docs/goals/goal-01-digital-io.md) | Goal 1: EL1008 / EL2008 bench panel |
| [docs/goals/goal-02-analog-io-and-catalogue.md](docs/goals/goal-02-analog-io-and-catalogue.md) | Goal 2: analog I/O and the terminal catalogue |
| [docs/goals/goal-03-device-state-machines.md](docs/goals/goal-03-device-state-machines.md) | Goal 3: device state machines, the valve, and their I/O |
| [docs/goals/goal-04-operator-application.md](docs/goals/goal-04-operator-application.md) | Goal 4: the operator application, its themes, and more device types |
| [docs/goals/goal-05-access-levels-and-command-log.md](docs/goals/goal-05-access-levels-and-command-log.md) | Goal 5: the command registry, login levels, and the command log |
| [docs/goals/goal-06-software-interlocks.md](docs/goals/goal-06-software-interlocks.md) | Goal 6: software interlocks between devices, and their override |
| [docs/goals/goal-07-behavior-trees.md](docs/goals/goal-07-behavior-trees.md) | Goal 7: system and tool behavior trees, and the Behaviors tab |
| [docs/goals/goal-08-interlock-trips.md](docs/goals/goal-08-interlock-trips.md) | Goal 8: interlocks that act when their conditions are lost |
| [docs/goals/goal-09-recipe-editor.md](docs/goals/goal-09-recipe-editor.md) | Goal 9: recipes, behavior parameters, and the Recipe tab |
| [docs/goals/goal-10-run-screen.md](docs/goals/goal-10-run-screen.md) | Goal 10: the run screen, its objects, and its edit mode |
| [docs/goals/goal-11-abort-hold-retry.md](docs/goals/goal-11-abort-hold-retry.md) | Goal 11: abort, hold, and retry for behaviors, and a throttle valve |
| [docs/goals/goal-12-process-data.md](docs/goals/goal-12-process-data.md) | Goal 12: a file of readings per run, and the chart of runs |
| [docs/goals/goal-13-system-settings-and-check-results.md](docs/goals/goal-13-system-settings-and-check-results.md) | Goal 13: settings of a system, and results calculated from a run |
| [docs/goals/goal-14-editors.md](docs/goals/goal-14-editors.md) | Goal 14: one ribbon for every editor, and the layout editor |
| [docs/goals/goal-15-tool-folders-and-files.md](docs/goals/goal-15-tool-folders-and-files.md) | Goal 15: a folder per tool, and where every file is |
| [docs/goals/goal-16-device-documents.md](docs/goals/goal-16-device-documents.md) | Goal 16: the device documents and tool sheets |
| [docs/goals/goal-17-serial-instruments.md](docs/goals/goal-17-serial-instruments.md) | Goal 17: serial instruments, Modbus on an EL6021 |
| [docs/goals/goal-18-simulated-plant-and-faults.md](docs/goals/goal-18-simulated-plant-and-faults.md) | Goal 18: the simulated plant, and faults at run time |
| [docs/goals/goal-19-rf-auto-match.md](docs/goals/goal-19-rf-auto-match.md) | Goal 19: an RF match that tunes by itself |
| [docs/goals/goal-20-simulated-plasma.md](docs/goals/goal-20-simulated-plasma.md) | Goal 20: a simulated plasma that has to be struck (done) |
| [docs/goals/goal-21-evaporator-devices.md](docs/goals/goal-21-evaporator-devices.md) | Goal 21: a cryo pump, a Geneva indexer, a rotation drive, and a simulated evaporator |
| [docs/goals/goal-22-simulator-window.md](docs/goals/goal-22-simulator-window.md) | Goal 22: a window on the simulated plant, with faults by a click, pause, and step |
| [docs/goals/goal-23-trials.md](docs/goals/goal-23-trials.md) | Goal 23: trials, which judge every behavior under every simulated fault |
| [docs/goals/goal-24-omega-platinum.md](docs/goals/goal-24-omega-platinum.md) | Goal 24: Omega CN16DPT temperature controller over Modbus RTU |
| [docs/goals/goal-25-cyclic-control-integrity.md](docs/goals/goal-25-cyclic-control-integrity.md) | Goal 25: cyclic control integrity (current) |
| [docs/review/README.md](docs/review/README.md) | Production review, findings and remediation roadmap |
| [docs/trials/rie.md](docs/trials/rie.md) | The trials of the demo tool: what each behavior does under each simulated fault. Built, not edited |
| [docs/trials/evaporator.md](docs/trials/evaporator.md) | The same for the simulated evaporator |
| [docs/target-setup.md](docs/target-setup.md) | Debian, PREEMPT_RT, and IgH master setup |
| [docs/decisions.md](docs/decisions.md) | Decisions made so far and questions still open |
| [AGENTS.md](AGENTS.md) | Rules for contributors and coding agents |

## Licence

MIT. See [LICENSE](LICENSE).

The licence covers the code. It does not cover the VacuumCore name or any
logo: forks are welcome, but please give them a name of their own.

VacuumCore is an independent project and is not affiliated with, sponsored
by, or endorsed by Beckhoff Automation, IgH, MKS Instruments, or any other
company named in this repository. EtherCAT® is a registered trademark and
patented technology, licensed by Beckhoff Automation GmbH, Germany. Other
product names are trademarks of their owners and are used only to describe
the hardware VacuumCore works with.

## Not a safety system

> **Warning.** VacuumCore controls equipment that can involve high
> voltage, RF, hazardous gases, and vacuum. Its interlocks, behaviors, and
> abort handling protect the equipment and the process only, and they act
> only while the software and the fieldbus are running. Personnel safety
> must come from hardwired interlocks and safety relays that work without
> VacuumCore.
>
> VacuumCore is experimental software, provided as is, without warranty of
> any kind (see [LICENSE](LICENSE)). You use it at your own risk and are
> responsible for the safety of any tool you connect it to.
