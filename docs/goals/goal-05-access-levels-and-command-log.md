# Goal 5 — Command registry, access levels, and command log

Status: in progress. Written 2026-11-25 (D51 to D59). Steps 5.1 to 5.5 done.

## Outcome

Every command has a name, every person has a level, and every command is
written down.

1. A **command registry** in `vc-api` gives every command a stable id
   (`valve.open`, `rf.on`, `io.set_digital`, `all_off`), a label, its
   parameter, and a default access level. The tray, the panel, and the
   command log all take their names from it.
2. A **command gateway** (`crates/vc-gateway`) is the only way a client
   reaches the cyclic task. It knows who is asking, checks their level and
   the device's state, logs the request, and only then puts the command on
   the queue. The cyclic task never sees a user.
3. The cyclic task reports an **outcome** for every command it receives,
   so the log records what actually happened, not just what was asked.
4. People **log in** to `vc-operator` with their Linux account through
   PAM. Their level (Viewer, Operator, Engineer, Maintenance, Admin) comes
   from their Linux groups. With nobody logged in, the station is at
   Viewer. An idle station logs out by itself.
5. Each command needs a minimum level, and **each tab needs a level to
   open**. Defaults are in code. `access.toml` can raise any of them, and
   lower one only with an explicit `lower` marker that gives a reason.
6. **All off is always available**, at every level, with nobody logged in,
   from a button that is visible on every tab.
7. Every command, accepted or not, goes to the **command log**: daily
   files on disk, shown in a new **Datalog** tab under a **Commands**
   subtab. Logins, logouts, and failed logins are logged too.

## Not in this goal

The MCP server, `vc-cli`, scripts, and agents (Goal 8, with the service
split; the agent rule is already decided in D58). Systems and behavior
trees (Goal 6). Process-data logging, trends, alarm history (Goal 7; they
become more subtabs of Datalog). A graphical editor for `access.toml`.
Log retention and rotation beyond one file per day (Goal 7). Signed or
tamper-evident logs. Badge or card readers. Per-user settings: the theme
and display choices stay per station account.

Software access levels are an operational control. They are not a safety
function and are never documented as one (AGENTS.md, safety rules).

## Bench hardware

No new hardware. The target needs the Linux groups, the PAM service file,
`vc-authd` and its socket, the log directory, and `/etc/vacuumcore/access.toml`, which
`docs/target-setup.sh install` creates (step 5.9). Two test accounts on
the target, one Engineer and one Maintenance, are enough for the checks.

## Design for this goal

### Where things live

```
crates/vc-api           + registry: CommandId, CommandSpec, Level; Request, Outcome
crates/vc-rt            + outcome ring from the cyclic task
crates/vc-gateway       new: Session, Policy, Gateway, access.toml, command log writer
crates/vc-panel         takes a Gateway instead of a ClientEnd
apps/vc-authd           new: root PAM helper, socket-activated (Linux only)
apps/vc-operator        login, level in the header, tab levels, All off, Datalog tab
apps/vc-bench           level from the OS user's groups; goes through the gateway
docs/target-setup.sh    groups, PAM service, log directory, access.toml
```

- `vc-gateway` has no egui dependency, so the service in Goal 8 can use it
  as it is.
- PAM is used only by `vc-authd`, which is Linux only and builds behind
  its `pam` feature. `vc-gateway` talks to it over a Unix socket and has
  no PAM dependency, so everything else builds and tests on macOS and
  non-RT Linux, as AGENTS.md requires.

### The path of a command

```
 vc-operator / vc-bench
        │  submit(&session, Request)
        ▼
 Gateway (non-RT, UI thread, never blocks)
   1. resolve      id + target → vc_api::Command        else: denied, unknown
   2. tab level    the tab the request came from         else: denied, tab
   3. level        policy.required(id, device)           else: denied, level
   4. state        DeviceStatus::refusal() on latest     else: refused, <reason>
   5. log          the request, with a sequence number
   6. push         onto the SPSC queue                   else: denied, queue full
        │
        ▼
 cyclic task: applies it or rejects it, and pushes an Outcome
        │
        ▼
 Gateway drains outcomes each frame → log entry gets its result
```

- All off skips steps 2 to 4. It is never denied for a level, a tab, or
  a state.
- Step 4 uses the latest snapshot, so it can disagree with the cyclic
  task by a cycle. The cyclic task's decision is final; the log records
  both if they differ.
- The UI asks the gateway, not the policy, whether to enable a button:
  `gateway.check(&session, &request)` returns the same answer `submit`
  would, without logging or sending. That way a disabled button and a
  refused submit can never disagree.

### Command registry (in `vc-api`)

```rust
pub enum Level { Viewer, Operator, Engineer, Maintenance, Admin }   // Ord

pub struct CommandId(&'static str);

pub struct CommandSpec {
    pub id: CommandId,
    pub label: &'static str,          // button text, today's command_label()
    pub target: Target,               // Tool | Signal | Device(DeviceKind)
    pub param: Option<Param>,         // SetFlow, SetPower, SetAnalog: a number
    pub default_level: Level,
}

pub fn specs() -> &'static [CommandSpec];
pub fn spec(id: &str) -> Option<&'static CommandSpec>;
// None when the device is not in the description or lacks the command.
pub fn id_of(command: &Command, description: &IoDescription) -> Option<CommandId>;
pub fn device_spec(kind: DeviceKind, command: DeviceCommand) -> Option<&'static CommandSpec>;
pub fn device_label(kind: DeviceKind, command: DeviceCommand) -> &'static str;
```

Ids and default levels:

| Id | Command | Default level |
|---|---|---|
| `all_off` | `Command::AllOff` | Viewer, fixed |
| `io.set_digital` | `SetDigital` with `Manual` | Maintenance |
| `io.toggle` | `SetDigital` with `Toggle` | Maintenance |
| `io.set_analog` | `SetAnalog` | Maintenance |
| `two_position.actuate`, `.return` | Actuate, Return | Engineer |
| `valve.open`, `.close` | Open, Close | Engineer |
| `mfc.set_flow` | SetFlow | Engineer |
| `turbo.start` | Start | Engineer |
| `turbo.stop` | Stop | Operator |
| `rf.set_power`, `rf.on` | SetPower, RfOn | Engineer |
| `rf.off` | RfOff | Operator |
| `rf.regulate_forward`, `rf.regulate_load` | SetMode | Engineer |
| `<kind>.reset` | Reset, for every kind with faults | Maintenance |

- Commands that take a device towards its safe state (`turbo.stop`,
  `rf.off`) default one level lower than the command that started it, so
  an Operator can stop what an Engineer started.
- `DeviceKind::commands()` stays as it is. A test checks that every
  command it lists has exactly one spec, and an exhaustive `match` over
  `DeviceCommand` in `id_of` makes a new command without an id a compile
  error.
- `vc_panel::devices::command_label` is replaced by the registry's
  label, so there is one list of names.
- The registry is plain static data: nothing in it allocates, and the
  cyclic task never uses it.

### Command outcomes (in `vc-api` and `vc-rt`)

```rust
pub struct Request { pub seq: u32, pub command: Command }   // Copy, on the queue

pub struct Outcome { pub seq: u32, pub cycle: u64, pub result: CommandResult }  // Copy

pub enum CommandResult {
    Applied,
    Rejected(RejectReason),
}

pub enum RejectReason {
    UnknownTarget, WrongKind, OwnedByDevice, NotExchanging, AlreadyPending,
    NotANumber, RefusedByDevice, OverriddenByAllOff,
}
```

- The queue carries `Request` instead of `Command`. A second bounded SPSC
  ring carries `Outcome`s back, wait-free on both sides.
- The cyclic task pushes one outcome per request, in the cycle it handles
  it: `apply` decides every reason but `RefusedByDevice`, which the
  device's `step` decides later in the same cycle. `rejected_commands` in
  the snapshot stays, and counts the same requests the outcomes reject.
- `OwnedByDevice`: setting an output a device owns. A `SetAnalog` on an
  owned output used to be accepted and then overwritten by the device; it
  is now rejected, as `SetDigital` already was.
- `OverriddenByAllOff`: a device command accepted earlier in a cycle that
  an All off in the same cycle replaces before the device runs.
- `CyclicTask::step` takes the requests and an `OutcomeSink`: the link's
  outcome ring in the runner, a `Vec` in tests. The ring holds
  `local::OUTCOMES_PER_COMMAND` (4) times as many entries as the command
  queue. `ClientEnd::send` takes a `Request`, or a bare `Command` as
  request 0, and `ClientEnd::outcomes()` drains the ring. Until the
  gateway drains it (5.4), the panel and the operator do not, and their
  outcomes are counted as lost.
- If the outcome ring is full, the task drops the outcome and counts it
  in a new `Snapshot::outcomes_lost`. It never waits. The log then shows
  the request as `no outcome`.
- The shutdown cycles' All off is the task's own and has no request. The
  gateway logs it as a `shutdown` event when the application closes.

### Levels and login

- **Levels from Linux groups.** `vc-viewer`, `vc-operator`, `vc-engineer`,
  `vc-maintenance`, `vc-admin`. A user's level is the highest group they
  are in. A user in none of them cannot log in ("not a VacuumCore user").
  The names can be changed in `access.toml`. These groups are separate
  from the existing `vacuumcore` group, which only grants real-time
  limits and bus access to the account that runs the program.
- **Authentication through PAM**, with its own service file,
  `/etc/pam.d/vacuumcore`, so a site can add LDAP or SSSD without changes
  to VacuumCore. Groups are read through NSS (`getgrouplist`), so
  directory groups work too.
- **The privilege problem (Q7, closed by D59).** VacuumCore does not run
  as root (`docs/target-setup.md`, section 4), and Debian's `pam_unix`
  lets an unprivileged process check only its own user's password through
  `unix_chkpwd`. Step 5.1 confirmed this on the target: a test program
  running as the station account was refused for a test account with the
  correct password, and the same program run as root logged it in and
  read its groups. So logins go through **`vc-authd`**, a small root
  helper:
  - systemd socket `vacuumcore-authd.socket` on
    `/run/vacuumcore/authd.sock`, mode 0660, group `vacuumcore`, with
    `Accept=yes`: one short-lived `vc-authd` per connection, so no
    long-running root process.
  - One request per connection: a JSON line `{"user":…,"password":…}`.
    One JSON line back: `{"ok":true,"user":…,"groups":[…]}` or
    `{"ok":false,"error":…}`. The groups come from `getgrouplist`.
  - It checks the caller with `SO_PEERCRED` and serves only members of
    `vacuumcore`. It runs `pam_authenticate` and `pam_acct_mgmt` on the
    `vacuumcore` service, and nothing else: no session, no level, no
    log. The level is worked out by the gateway from the groups, using
    the names in `access.toml`, so `vc-authd` never reads that file.
  - It never logs or echoes the password, and zeroes its copy after use.
    PAM's own delay on a wrong password limits guessing.
  - If the socket is missing, login fails with "login service not
    running" and the station stays at Viewer; All off is unaffected.
  - Goal 8's service uses the same socket unchanged.
- **The login runs on a worker thread.** PAM can take seconds (a wrong
  password is delayed on purpose). The screen keeps updating, and the
  dialog shows "Checking…".
- **On the simulator** there is a dev login: pick a name and a level, no
  password. It exists only with `--backend sim`, and the status bar says
  "dev login". On the real bus, only PAM.
- **vc-bench** has no login screen. It takes its level from the groups of
  the OS user running it, because that person has already logged in to
  the machine. On the simulator it starts at Maintenance.
- **Session.** The header shows `j.smith · Engineer · Log out`, or
  `Viewer · Log in` with nobody logged in. Logging out returns the station
  to Viewer. After `idle_logout_min` minutes with no input (default 15)
  the station logs out by itself. When the level drops, an open tray
  closes, and a tab the new level cannot open switches to Run.

### Tab levels

| Tab | Default level to open |
|---|---|
| Run | Viewer |
| Manual | Operator |
| Recipe | Engineer |
| Alarms | Viewer |
| Datalog | Viewer |
| Maintenance | Maintenance |
| Settings | Viewer |

- A tab the session cannot open is shown greyed, with a lock and "Needs
  Engineer" on hover. It is not hidden, so people know it exists.
- Opening a tab does not grant its commands: a command still needs its
  own level. An Operator on the Manual tab sees the trays with the
  Engineer commands disabled, each saying which level it needs.
- **All off** moves to the header, beside the session, on every tab.
  It is enabled at every level and with nobody logged in. The button in
  the Maintenance panel stays.

### `access.toml`

On the target it is `/etc/vacuumcore/access.toml`. On a development
machine, `--access <file>`, or the code defaults if none is given.

```toml
[groups]                  # optional; these are the defaults
viewer = "vc-viewer"
operator = "vc-operator"
engineer = "vc-engineer"
maintenance = "vc-maintenance"
admin = "vc-admin"

[session]
idle_logout_min = 15

[tabs]
recipe = "maintenance"    # raise: always fine

[commands]
"rf.on" = "maintenance"
"*.reset" = { level = "engineer", lower = "engineers clear faults on this tool" }

[system.loadlock]
"valve.open" = { level = "operator", lower = "operators vent the loadlock between lots" }

[device."gas.mfc1"]
"mfc.set_flow" = "maintenance"
```

- **Keys.** An exact id (`rf.on`), all of one kind (`valve.*`), or one verb
  across kinds (`*.reset`).
- **Which entry applies.** Scopes, from most to least specific: `device`,
  `system`, `commands`, then the code default. Within a scope, an exact id
  beats `kind.*`, which beats `*.verb`. If `kind.*` and `*.verb` both
  match in one scope, the higher level wins.
- **Raising** is always accepted.
- **Lowering** means an entry gives a lower level than would apply without
  it. That entry must be a table with `level` and a non-empty `lower`
  reason, or the file does not load. A typo or a stray edit can therefore
  never open anything up.
- `all_off` cannot appear in the file. Naming it is an error.
- An unknown id, kind, verb, tab, system, device, or level is an error.
- **Errors stop startup** with a message that names the line. Unlike a
  theme, a broken access file is not a warning, because running on the
  defaults could be looser than the site intended.
- **Every lowering is reported.** At startup each one is printed and
  written to the command log as a `policy` entry with its reason, and the
  Maintenance tab lists them under "Access lowered from the defaults".
- **Ownership.** On the real bus the file must be owned by root and not
  writable by group or others, or startup stops. Admins edit it with
  sudo. On the simulator this is only a warning.
- The file is read at startup only. Changing it means restarting the
  application.

### Command log

One entry per line, JSON, one file per day:
`commands-2026-11-25.jsonl`.

```json
{"time":"2026-11-25T20:41:07.512-05:00","kind":"command","seq":4182,
 "user":"j.smith","level":"engineer","source":"vc-operator","tab":"manual",
 "target":"chamber.v1","command":"valve.open","value":null,
 "result":"applied","cycle":1849302}
{"time":"2026-11-25T20:41:09.020-05:00","kind":"command","seq":4183,
 "user":"","level":"viewer","source":"vc-operator","tab":"alarms",
 "target":"gas.mfc1","command":"mfc.reset","value":null,
 "result":"denied: needs maintenance"}
{"time":"2026-11-25T20:55:00.004-05:00","kind":"session",
 "user":"j.smith","event":"auto-logout"}
```

- **What is logged.** Every request, whatever its result: `applied`,
  `rejected: <reason>` (by the cyclic task), `refused: <reason>` (by the
  device's state, before sending), `denied: needs <level>`, `denied: tab`,
  `denied: queue full`, `no outcome`. Also session events (`login`,
  `logout`, `auto-logout`, `login failed` with the name tried, never the
  password), `policy` entries at startup, and `shutdown`.
- **Target** is the device name (`<system>.<name>`), the signal name, or
  `tool` for All off. **Value** is in the device's unit.
- **Where.** `/var/log/vacuumcore/` on the target, owned by the
  `vacuumcore` group and writable by it. On a development machine, the
  per-user data directory (`$XDG_DATA_HOME/vacuumcore/log`, and the
  macOS equivalent). `--log-dir <dir>` overrides both.
- **Never blocks.** The gateway hands entries to a writer thread through
  a bounded channel. The writer appends and flushes each line, and calls
  fsync once a second and on shutdown. If the channel is full, entries are
  counted and a `lost N entries` line is written when there is room again.
- **When writing fails** (disk full, permissions), commands keep working
  and All off keeps working. The status bar shows "Command log not
  writing" in the error colour, and the entries wait in memory up to a
  bound, then are counted as lost. Stopping control because the disk is
  full would be worse than an incomplete log (D57).
- **Not tamper-evident.** Anyone with write access to the directory can
  change the files. That is acceptable for this goal and recorded here so
  nobody relies on more.

### Datalog tab

A new tab between Alarms and Maintenance, with one subtab in this goal:
**Commands**. Goal 7 adds process data and trends as further subtabs.

- A table, newest first: time of day, user, level, source, target,
  command, value, result. Denied, refused, and rejected rows use the
  warning colour; `applied` is plain.
- **Filters:** a day (any day with a file), user, system or device,
  result (all, applied, not applied), and whether to show session and
  policy entries.
- Today's entries appear as they happen. Earlier days are read from their
  file when picked, on a worker thread.
- The table reads the log through the gateway's in-memory list of
  today's entries, so it works even while the writer is failing.
- Every row has an accessible label, for the `egui_kittest` checks:
  `<time> <user> <command> <target> <result>`.

### Theme tokens

Using the AGENTS.md procedure, in one commit with both built-in themes:
`size.lock_icon`, and `color.log.denied` defaulting to
`"{warning.text}"`. The lock and the denied rows must pass the contrast
check in both themes.

### Tests

- Registry: every command in `DeviceKind::commands()` has one spec; ids
  are unique; `id_of` covers every `Command`.
- Cyclic task: each `RejectReason` produces its outcome; a full outcome
  ring is counted and never blocks; the `no_alloc` test still passes.
- Gateway: for each level, which commands are allowed and denied; All off
  at every level with no session; `check` and `submit` agree on every
  command and level.
- `access.toml`: one test per kind of bad file; precedence; a lowering
  without `lower` fails; `all_off` fails; ownership check.
- Command log: against a temporary directory: one entry per request for
  every result; a day change starts a new file; a failing writer shows
  the warning and commands still go out.
- Application (`egui_kittest`, both themes): as Viewer, the Manual tab is
  locked and All off works; as Engineer, Open works and Reset is
  disabled with "Needs Maintenance"; auto-logout after the idle time
  closes the tray and returns to Run; the Commands subtab shows a row for
  each of these.
- `vc-authd`: the request and reply format and the `SO_PEERCRED` check
  with a fake authenticator; PAM itself as an ignored test, run on the
  target with the test accounts.

## Steps

- [x] **5.1 Decisions and the PAM check.** Settle the design above
  (D51 to D58). On the target, check whether the station account can
  verify another user's password through PAM, and pick the shadow group
  or `vc-authd` (closes Q7).
  *Check:* this document leaves nothing open; a second account logs in
  from an unprivileged test program on the target.
  *Result (2026-11-25):* with two test accounts, `vctest-eng` and
  `vctest-maint`, a PAM test program (service `vacuumcore`, which falls
  back to `/etc/pam.d/other`) run as the station account was refused
  for `vctest-eng` with the correct password; run as root it logged in
  and listed the groups. The limit is real, so the answer is `vc-authd`
  (D59). The unprivileged login itself is checked through `vc-authd` in
  5.6.
- [x] **5.2 Command registry.** `Level`, `CommandId`, `CommandSpec`, the
  table above, `id_of`, the panel and tray using the registry's labels.
  *Check:* the registry tests; the existing panel and operator tests pass
  unchanged.
  *Result (2026-11-25):* `crates/vc-api/src/registry.rs`; six registry
  tests, and every existing test passes unchanged. The exhaustive match
  is in `device_command_id`, over `DeviceCommand` with the kind inside.
- [x] **5.3 Command outcomes.** `Request`, `Outcome`, the outcome ring,
  `outcomes_lost`.
  *Check:* the cyclic-task tests above, `no_alloc` included; the
  timing on the bench target does not change.
  *Result (2026-11-25):* `crates/vc-api/src/outcome.rs`, the link, and
  the task; four outcome tests in `crates/vc-rt/tests/devices.rs`, and
  `no_alloc` checks one outcome per request. On the target, the Goal 4
  run-2 conditions gave 202 µs maximum latency and 0 overruns over
  190 327 cycles with no bus losses, against 230 µs in Goal 4 (`docs/target-setup.md`).
- [x] **5.4 Gateway.** `vc-gateway` with `Session`, the code-default
  policy, `submit`, `check`, outcomes; `vc-panel`, `vc-operator`, and
  `vc-bench` go through it, with a dev session on the simulator.
  *Check:* the gateway tests; every existing test passes with a
  Maintenance dev session.
  *Result (2026-11-25):* `crates/vc-gateway` (`Session`, `Policy`, `Tab`,
  `Gateway`, `Record`); ten gateway tests in
  `crates/vc-gateway/tests/gateway.rs` against a real cyclic task on the
  simulator, and every existing test passes with a Maintenance dev
  session. As built:
  - `submit(&session, tab, Command)` and `check(…)` take a `vc_api::Command`
    and resolve it with `id_of`; resolving a name and a target from text
    waits for `vc-cli` and the MCP server (Goal 8).
  - `poll()` once a frame takes the snapshot, drains the outcomes into
    the records, and marks a request `NoOutcome` after 100 cycles without
    one. The records are kept in memory (the last 10 000) until the
    command log (5.7) writes them.
  - The gateway does not know which outputs a device owns; the cyclic
    task rejects those with `OwnedByDevice`, and the record keeps it.
  - Until 5.6, `vc-operator` and `vc-bench` run a Maintenance dev session
    named after `$USER`, on both backends, and the buttons are still
    enabled from the device's state; 5.6 switches them to `check`.
  - The `soak` example still uses the link directly: it is a timing tool
    with no user.
- [x] **5.5 `access.toml`.** Parsing, precedence, the `lower` marker,
  the ownership check, the startup report.
  *Check:* the `access.toml` tests.
  *Result (2026-11-25):* `crates/vc-gateway/src/access.rs` and
  `Policy::from_toml` / `Policy::load`; fifteen tests in
  `crates/vc-gateway/tests/access.rs` against the demo tool, and an
  operator test of the Maintenance list. As built:
  - `--access <file>` is a common option of both applications
    (`vc_host::load_policy`). With none, the real bus reads
    `/etc/vacuumcore/access.toml` if it exists and otherwise says it uses
    the built-in levels; the simulator uses the built-in levels.
  - "Lower than would apply without it" is checked for every device and
    command the entry reaches, so an entry can need `lower` against
    another entry, not only against the default.
  - An entry under `[device.…]` or `[system.…]` that reaches no command
    there is an error. Under `[commands]` it is not, so one file can serve
    tools with different devices.
  - An unquoted dotted id (`rf.on = …`) arrives as a table; the message
    says to quote it.
  - `idle_logout_min` is a whole number from 1 to 1440.
  - A table's own name (an unknown system or device) is reported on its
    header line.
  - The ownership check is on the file only, not its directory.
  - Lowerings are printed at startup and listed in the Maintenance tab;
    the `policy` entries in the command log come with the log (5.7).
- [ ] **5.6 Login and levels.** `vc-authd` (feature `pam`) and its client
  in the gateway, the dev login, the login dialog on a worker thread, the session in the
  header, auto-logout, tab levels, disabled commands with their reason,
  All off in the header, `vc-bench` levels from OS groups, the theme
  tokens.
  *Check:* the application tests above; checked on screen.
- [ ] **5.7 Command log.** The entry format, the writer thread, daily
  files, the log directory, the failure handling.
  *Check:* the command-log tests.
- [ ] **5.8 Datalog tab.** The tab, the Commands subtab, the filters,
  earlier days.
  *Check:* `egui_kittest`; checked on screen.
- [ ] **5.9 On the target.** `docs/target-setup.sh install` creates the
  groups, the PAM service file, `vc-authd` and its socket unit, the log directory,
  and a commented `/etc/vacuumcore/access.toml`. Run the acceptance
  criteria with the two test accounts. Results into
  `docs/target-setup.md`.
  *Check:* the acceptance criteria below.

## Acceptance criteria

Access:

- With nobody logged in, the station is at Viewer: Run, Alarms, Datalog,
  and Settings open, the other tabs are locked, and All off works.
- An Engineer test account logs in with its Linux password, sees its
  name and level in the header, can open and close a valve from Manual,
  and sees Reset disabled with "Needs Maintenance".
- A Maintenance account can open Maintenance and reset a fault.
- An account in no `vc-*` group cannot log in, and the attempt is logged.
- After the idle time, the station logs out by itself, closes the tray,
  and returns to Run.
- A lowering in `access.toml` without `lower` stops startup with a
  message naming the line. With `lower`, it is printed at startup, logged,
  and listed in Maintenance.
- On the real bus, an `access.toml` that is group-writable stops startup.

Log:

- Every command sent during the acceptance run, from either application,
  appears once in the Commands subtab and in the day's file, with the
  user, level, and result. Denied and refused requests appear too.
- With the log directory made read-only during a run, commands and All
  off keep working, and the status bar says the log is not writing.

Timing and faults:

- The Goal 4 timing run, repeated with a user logged in and the Datalog
  tab visible, is no worse than Goal 4's result (D50).
- Closing the application, `kill -9`, and a cable pull leave every
  output off, as in Goals 2 to 4. A `shutdown` entry is written on a clean
  close.

## Risks

| Risk | Mitigation |
|---|---|
| PAM cannot check other users' passwords from the station account | Confirmed in 5.1; `vc-authd` runs PAM as root, one process per connection (D59) |
| A root helper widens the attack surface | Socket open only to `vacuumcore`, checked again with `SO_PEERCRED`; does PAM and nothing else; no long-running process |
| A site locks everyone out (no one in the groups, or a broken `access.toml`) | All off works at Viewer; root can fix the groups or the file; the message names the problem |
| Disk writes for the log disturb the cyclic task | The writer runs on a non-isolated core at normal priority; fsync once a second; the timing run checks it |
| People share one account, so the log says less than it seems | Not solvable in software; the site's procedures. Auto-logout limits it |
| Logged-in level and the cyclic task disagree for a cycle | The gateway checks against the latest snapshot; the task's outcome is final and is what the log keeps |
