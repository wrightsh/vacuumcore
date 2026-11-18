---
name: bench-crash-hunt
description: Track down an intermittent crash, hang, or panic of vc-bench (or another VacuumCore binary) on the bench target. Splits the program into parts (real bus, GUI, RT settings) and runs each many times to see which combination fails, catches core dumps, and records the result. Use when a crash happens only sometimes, especially at startup or shutdown, or when someone says "it segfaulted" and there is no backtrace.
---

# Hunting an intermittent crash on the bench

Written after the 2026-11-17 startup segfault (`docs/target-setup.md`,
"Open issue: rare segfault at panel startup"). A crash that happens 1 time
in 100 cannot be found by reading one run. The method: run each part on
its own, many times, count, then catch a core dump of a real failure.

## Before starting

- **One program holds the master.** Only one process can attach to
  EtherCAT master 0. Check `pgrep -a vc-bench` first, and ask the user not
  to start the panel while a loop runs. A second one fails with "Failed to
  reserve master: Device or resource busy". That is not the crash.
- **Outputs.** None of the loops below sends a command, so every output
  stays at its safe value. Say so to the user anyway: they own the bench.
- **The screen.** GUI loops open and close windows on the user's display
  (`DISPLAY=:0.0` from the agent shell). Tell them before starting.
- **Long loops** go in the background (`run_in_background`). Never poll
  them; wait for the notification.
- Put logs and core files in the scratchpad directory, not the repo.
  Repo-root `core` files are ignored by git (`.gitignore`), but still
  clean them up.

## 1. Gather what is already there

```bash
pgrep -a vc-bench; pgrep -a stress-ng     # what is running
ulimit -c; cat /proc/sys/kernel/core_pattern   # were core dumps on?
journalctl -b --no-pager | grep -i segfault    # kernel log, if readable
```

Read the terminal where it crashed (`read_terminal`). Note:
- the last line printed before the crash (here, "7 slaves match the bus
  file": the bus check had passed, the window had not opened);
- whether the exit summary line was printed. vc-bench prints its timing
  line from `on_exit`, so no timing line means it never reached a clean
  close;
- what ran just before (another panel, a different `--config`, stress-ng).

Ask the user one question if the terminal does not say it: right at
startup, while in use, or on close?

## 2. Read the code that runs at that moment

Before any loop, read what runs at the crash point, including C
libraries. For IgH calls, the 1.6.13 source is in `~/src/ethercat`:
`lib/*.c` is the user-space library and `master/ioctl.c` is the kernel
side. Check that every struct the kernel writes into is the size the
bindings say, and that every pointer handed to C outlives the call.
Unsafe code lives only in `crates/vc-ethercat/src/master.rs`,
`crates/vc-rt/src/rt.rs`, and `vc-igh-sys`.

## 3. Isolate: run each combination many times

The three parts that start together in vc-bench are the **real bus**
(IgH), the **GUI** (eframe, glow, Mesa, X11), and the **RT settings**
(`mlockall`, `SCHED_FIFO`, CPU pinning, the `cpu_dma_latency` hold). Run
each combination in a loop and count. Build release first:
`cargo build --release -p vc-bench --features igh`.

Exit codes from `timeout -s TERM N cmd`:
- `124`: timed out, so the program was still running and was stopped (a
  clean run);
- `139`: SIGSEGV (128 + 11);
- `134`: SIGABRT, for example a Rust abort;
- `143` or `0217` octal under gdb: exited on SIGTERM itself (also clean;
  vc-bench's handler runs the shutdown cycles and exits 128 + 15).

`$S` below is the scratchpad directory.

### a. Real bus, RT, no GUI: the startup probe

Copy [probe.rs](probe.rs) to `apps/vc-bench/examples/startup_probe.rs`,
then build it and loop. Delete the copy afterwards; it must not be
committed.

```bash
cargo build --release -p vc-bench --features igh --example startup_probe
for i in $(seq 1 40); do
  out=$(target/release/examples/startup_probe 2>&1); rc=$?
  [ $rc -ne 0 ] && echo "run $i: exit $rc: $out"
done; echo done
```

Each run prints `ok cycle 200 op true latency N us` on success. Run it
once by hand to see that line before trusting a silent loop. `op false`
is not a crash: the slaves did not reach OP within the probe's two
seconds. The first start after the bus has sat idle in PREOP can take
that long; later starts reach OP in time.

### b. GUI and RT, no bus: the simulator

```bash
for i in $(seq 1 30); do
  timeout -s TERM 3 target/release/vc-bench --rt >/dev/null 2>$S/err$i.txt; rc=$?
  [ $rc -ne 124 ] && echo "run $i exit $rc: $(tail -2 $S/err$i.txt)"
done
```

Read every stderr that shows up. On 2026-11-17 one run printed an eframe
`BadAccess` panic after "outputs switched off". That is the GUI thread
racing the process exit after a signal: real, harmless, and a different
problem. Do not mix it up with the one being hunted.

### c. Everything together: real bus, GUI, RT

```bash
for i in $(seq 1 20); do
  timeout -s TERM 4 target/release/vc-bench --backend igh --rt >$S/out$i.txt 2>$S/ierr$i.txt; rc=$?
  [ $rc -ne 124 ] && echo "run $i exit $rc: $(cat $S/out$i.txt $S/ierr$i.txt | tail -3)"
  sleep 1
done
```

The `sleep 1` gives the master time to release before the next attach.
Keep it: without it a failure may just be "busy".

Add or remove one part at a time to split further: without `--rt`, with
`--config` pointing at another bus file, with `--no-loopback` on the
simulator.

## 4. Catch the crash

### Core dumps (preferred)

The crash may need normal timing to happen, so let it run normally and
read the core afterwards:

```bash
mkdir -p $S/cores && cd $S/cores && rm -f core*
ulimit -c unlimited
for i in $(seq 1 150); do
  timeout -s TERM 4 ~/Desktop/vacuumcore/target/release/vc-bench --backend igh --rt >/dev/null 2>&1; rc=$?
  if [ $rc -ne 124 ]; then echo "run $i exit $rc"; ls core* 2>/dev/null && break; fi
  sleep 1
done; echo "finished at $i"
```

`core_pattern` on the target is the plain `core`, so the file lands in
the current directory. Read it with:

```bash
gdb -batch -ex "info threads" -ex "thread apply all bt 30" ~/Desktop/vacuumcore/target/release/vc-bench core
```

The release build has symbols but no line numbers. To get lines, rebuild
with `CARGO_PROFILE_RELEASE_DEBUG=true`. That rebuilds every dependency,
so expect it to take minutes.

For a long run the user does by hand (a timing run, say), start it from
a shell with `ulimit -c unlimited` already set. A crash at any point then
leaves a core in that directory.

### Under gdb (only if core dumps fail)

```bash
for i in $(seq 1 40); do
  (sleep 5; pkill -TERM -x vc-bench) &
  gdb -q -batch -ex "set pagination off" -ex "handle SIGTERM nostop noprint pass" \
      -ex "handle SIG32 nostop noprint" -ex run -ex "info threads" \
      -ex "thread apply all bt 30" --args target/release/vc-bench --backend igh --rt >$S/gdb$i.txt 2>&1
  wait
  grep -q SIGSEGV $S/gdb$i.txt && { echo "crash on run $i"; break; }
  sleep 1
done
```

gdb changes thread start-up timing a lot. On 2026-11-17, 41 starts under
gdb never crashed, while the same binary crashed about 1 time in 100
without it. A clean gdb loop proves nothing.

## 5. Read the counts honestly

A rare failure needs many runs before "never crashed" means anything.
If one failure in 100 starts is the rate, 30 clean runs happen 74 % of
the time by luck alone (0.99^30), and even 150 clean runs about 22 % of
the time. So:
- report counts, not conclusions: "0 in 41 without the GUI" and not "the
  bus is fine";
- say when the counts are too small to tell setups apart;
- one failure is enough to show a setup can crash.

## 6. Record and clean up

- Write the result into `docs/target-setup.md`: a short description,
  a table of setup / starts / crashes, what was ruled out by reading, and
  how to catch it next time. If it is fixed, say what fixed it and how
  many clean starts followed.
- If the crash cannot reach an output (for example, before activation,
  or with the terminal watchdogs as the backstop), say so: that is the
  safety question the user will ask first.
- Delete `apps/vc-bench/examples/startup_probe.rs` if you copied it, and
  any repo-root `core` file. Check `git status` shows nothing from the
  hunt except the doc changes.
