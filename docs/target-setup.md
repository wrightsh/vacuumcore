# Target setup: Debian, PREEMPT_RT, IgH master

What the target machine needs, as done on the Goal 1 bench machine. The
commands live in [`target-setup.sh`](target-setup.sh); this file says what
they do and records what was measured.

## Bench machine

| Item | Value |
|---|---|
| CPU | Intel Celeron J1900, 4 cores, no hyper-threading |
| RAM | 2 GB |
| OS | Debian 12 (bookworm) |
| Kernel | `6.1.0-54-rt-amd64` (`linux-image-rt-amd64`, `PREEMPT_RT`) |
| EtherCAT port | `enp1s0`, Realtek RTL8111/8168/8411 rev 07, driver `r8169` |
| Second port | `enp3s0`, same chip, unused |
| Kernel command line | `isolcpus=2,3` |

## 1. Operating system

- Debian 12 on x86-64 (decision D11) with a desktop for the bench panel.
- Install the packaged real-time kernel and matching headers, and boot it:

  ```
  sudo apt install linux-image-rt-amd64 linux-headers-rt-amd64
  uname -v            # must contain PREEMPT_RT
  ```

## 2. Real-time tuning

- BIOS: limit deep C-states and disable power saving on the EtherCAT NIC.
- Kernel command line: cores 2 and 3 are isolated with `isolcpus=2,3`. The
  cyclic task will be pinned to core 3 in step 1.7. The Debian RT kernel is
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
  --disable-eoe --disable-initd`. Only the generic driver is built
  (decision D5); Ethernet over EtherCAT is not used.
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

## 4. Permissions

- Group `vacuumcore`; the installing user is added to it. Log out and in
  again afterwards.
- udev rule: `/dev/EtherCAT0` is mode `0660`, group `vacuumcore`.
- `/etc/security/limits.d/vacuumcore.conf`: `rtprio 95` and
  `memlock unlimited` for the group. From Goal 3 the systemd unit sets
  `LimitRTPRIO` / `LimitMEMLOCK` instead.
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
- First contact with the bus, before the real backend exists:

  ```
  cargo run -p vc-igh-sys --features igh --example blink
  ```

  blinks EL2008 output 1 at 1 Hz for 20 s and prints the EL1008 inputs.
- The bench panel on the real bus (step 1.6):

  ```
  cargo run -p vc-bench --features igh -- --backend igh
  ```

- Hardware test: opens the bus, waits for OP, and checks that input 1
  follows output 1 through the loopback wiring.

  ```
  cargo test -p vc-ethercat --features igh -- --ignored --test-threads 1
  ```

## 7. Development machines

No setup beyond a Rust toolchain. Build without the `igh` feature and the
simulated backend is used.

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
