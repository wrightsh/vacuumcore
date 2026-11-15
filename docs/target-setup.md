# Target setup: Debian, PREEMPT_RT, IgH master

Outline of what the target machine needs. Step 1.1 of Goal 1 turns this into
exact, tested commands for the chosen hardware; until then treat versions and
package names as assumptions to verify.

## 1. Operating system

- Debian 12 on x86-64 (decision D11), minimal install plus a desktop for the
  bench panel. Upgrade to 13 only if the IgH build or the jitter baseline
  requires it.
- EtherCAT port: Realtek RTL8168/8411, kernel driver `r8169` (decision D10).
- Install the packaged real-time kernel (`linux-image-rt-amd64`) and its
  matching headers (needed to build the IgH modules). Boot it and confirm
  `uname -v` reports `PREEMPT_RT`.

## 2. Real-time tuning

- BIOS: limit deep C-states, consider disabling hyper-threading if jitter
  demands it, disable power saving on the EtherCAT NIC.
- Kernel command line: isolate one core for the cyclic task
  (`isolcpus`, `nohz_full`, `rcu_nocbs` for that core).
- Baseline: run `cyclictest` for at least an hour under load and record the
  result in this file. This is the floor VacuumCore's own jitter is judged
  against.

## 3. IgH EtherCAT Master

- Source: <https://gitlab.com/etherlab.org/ethercat>, branch `stable-1.6`.
- Build with the generic driver enabled and the native drivers disabled
  (see decision D5). Install modules, the `ethercat` command-line tool, and
  `libethercat`.
- Configure `/etc/ethercat.conf`: set `MASTER0_DEVICE` to the MAC address of
  the dedicated EtherCAT NIC and `DEVICE_MODULES="generic"`.
- Enable and start the `ethercat` systemd service.
- The EtherCAT NIC is dedicated: no IP configuration, not managed by
  NetworkManager.

## 4. Permissions

- udev rule so a `vacuumcore` group can open `/dev/EtherCAT0`.
- Real-time priority and memory locking for that group
  (`rtprio` and `memlock` limits now; `LimitRTPRIO` / `LimitMEMLOCK` in the
  systemd unit from Goal 3).
- VacuumCore does not run as root.

## 5. Check the bus before running any of our code

```
ethercat master        # link up, slaves responding
ethercat slaves -v     # expect coupler, EL1008, EL2008 with vendor/product IDs
ethercat cstruct       # PDO layout; compare with the table in the Goal 1 plan
```

## 6. Development machines

No setup beyond a Rust toolchain. Build without the `igh` feature and the
simulated backend is used.
