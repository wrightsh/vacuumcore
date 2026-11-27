# Goal 5 — Command registry, access levels, and command log

Status: done 2026-11-27. Written 2026-11-25 (D51 to D59); login, levels, and
tabs redesigned 2026-11-26 (D60 to D62). Idle logout per level, D63.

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
4. People **log in** with a name and a password. There is one account
   per level (Operator, Process, Service, Engineer, Admin), named after
   it, in VacuumCore's own password file. With nobody logged in, the
   station is at Viewer. An idle station logs out by itself.
5. Each command needs a minimum level. **Every tab is open to everyone**;
   only actions are locked. Defaults are in code. `access.toml` can raise
   any of them, and lower one only with an explicit `lower` marker that
   gives a reason.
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

No new hardware. The target needs the log directory, the directory for
the password file (`/var/lib/vacuumcore/`), and
`/etc/vacuumcore/access.toml`, which `docs/target-setup.sh install`
creates (step 5.9). The first password is set with
`vc-operator --set-password admin`.

## Design for this goal

### Where things live

```
crates/vc-api           + registry: CommandId, CommandSpec, Level; Request, Outcome
crates/vc-rt            + outcome ring from the cyclic task
crates/vc-gateway       new: Session, Policy, Gateway, access.toml, the password
                        file (Users), command log writer
crates/vc-panel         takes a Gateway instead of a ClientEnd; the login dialog
crates/vc-host          + --access, --users, --set-password
apps/vc-operator        login, level in the header, All off, the Settings
                        window, Datalog tab
apps/vc-bench           the same login; goes through the gateway
docs/target-setup.sh    password-file and log directories, access.toml
```

- `vc-gateway` has no egui dependency, so the service in Goal 8 can use it
  as it is.
- Nothing here is specific to Linux: passwords are hashed with the
  `argon2` crate, and everything builds and tests on macOS and non-RT
  Linux, as AGENTS.md requires.

### The path of a command

```
 vc-operator / vc-bench
        │  submit(&session, Request)
        ▼
 Gateway (non-RT, UI thread, never blocks)
   1. resolve      id + target → vc_api::Command        else: denied, unknown
   2. level        policy.required(id, device)           else: denied, level
   3. state        DeviceStatus::refusal() on latest     else: refused, <reason>
   4. log          the request, with the tab it came from and a sequence number
   5. push         onto the SPSC queue                   else: denied, queue full
        │
        ▼
 cyclic task: applies it or rejects it, and pushes an Outcome
        │
        ▼
 Gateway drains outcomes each frame → log entry gets its result
```

- All off skips steps 2 and 3. It is never denied for a level or a state.
- The tab a request came from is recorded and never checked (D61).
- Step 3 uses the latest snapshot, so it can disagree with the cyclic
  task by a cycle. The cyclic task's decision is final; the log records
  both if they differ.
- The UI asks the gateway, not the policy, whether to enable a button:
  `gateway.check(&session, &request)` returns the same answer `submit`
  would, without logging or sending. That way a disabled button and a
  refused submit can never disagree.

### Command registry (in `vc-api`)

```rust
pub enum Level { Viewer, Operator, Process, Service, Engineer, Admin }   // Ord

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
| `io.set_digital` | `SetDigital` with `Manual` | Engineer |
| `io.toggle` | `SetDigital` with `Toggle` | Engineer |
| `io.set_analog` | `SetAnalog` | Engineer |
| every device command: `valve.open`, `mfc.set_flow`, `turbo.start`, `turbo.stop`, `rf.on`, `rf.off`, … | Open, SetFlow, Start, Stop, RfOn, RfOff, … | Service |
| `<kind>.reset` | Reset, for every kind with faults | Service |

- What each level is for (D61): Operator runs the tool from the Run tab;
  Process adds what recipe editing needs; Service has every device
  control on the Manual tab and resets faults; Engineer controls the I/O
  directly; Admin changes the tool's definition and the passwords.
  Operator, Process, and Admin get their commands as the Run tab
  (Goal 6), recipes (Goal 7), and tool editing are built.
- The earlier rule that a command towards the safe state (`turbo.stop`,
  `rf.off`) defaults one level below the one that started it is dropped:
  every device control is Service, and All off is open to everyone.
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

- **Six levels**, lowest first: Viewer, Operator, Process, Service,
  Engineer, Admin. Viewer is the logged-out state.
- **One account per level**, named after it: you log in as `service` with
  the service password, and the name alone sets the level. There are no
  personal accounts, so the command log shows the level, not the person.
- **The password file** is VacuumCore's own (`vc_gateway::Users`): a TOML
  file with one table per level holding an Argon2id hash (a PHC string
  with its own salt). It is `/var/lib/vacuumcore/users.toml` on the real
  bus, `users.toml` in the per-user configuration directory on the
  simulator, or `--users <file>`. It is written whole, through a
  temporary file, readable only by its owner, and read afresh at each
  login.
- **What it protects.** The file is written by the station account, so
  anyone with a shell on the machine can replace it. Levels keep people
  at the screen to their job; they are not a defence against someone
  with the machine's own login. Recorded so nobody relies on more.
- **Setting passwords.** A new station has no file, so nobody can log
  in; viewing and All off work. `vc-operator --set-password <level>` (or
  `vc-bench`) asks for the password twice on the terminal, without
  showing it, and writes the file. After that, admin sets every level's
  password in Settings. A password needs at least 8 characters. A level
  with no password cannot log in.
- **A wrong name, a wrong password, and a level with no password** all
  get the same answer, "wrong name or password", after a one-second
  wait.
- **The login runs on a worker thread.** The hash is slow on purpose and
  a refusal waits besides. The screen keeps updating, and the dialog
  shows "Checking…". The dialog has a name and a password and nothing
  else; it is the same on the simulator and the real bus, and in
  `vc-bench`.
- **Session.** The header shows `Logged in: Service` and Log out, or
  `Viewer` and Log in. Logging out returns the station to Viewer.
  Nothing on screen closes when the level drops: the tab and the tray
  stay, and their actions lock.
- **Idle logout is per level** (D63). Each level has its own setting,
  kept beside its password in the password file: log out after so many
  minutes with no input (1 to 1440), or never. Admin sets it in Settings
  → Login, and a change applies at once to a session of that level. A
  level with nothing set uses `idle_logout_min` from `access.toml`
  (default 15).

### Tabs and the Settings window

- **Every tab is open at every level** (D61), logged in or not. A tab
  shows what it shows to everyone; each action on it needs its command's
  level, and a control the session may not use is greyed, with "Needs
  Service" on hover. A Viewer can open Maintenance and watch the I/O.
- **All off** is in the header, beside the session, on every tab. It is
  enabled at every level and with nobody logged in. The button in the
  Maintenance panel stays.
- **Settings is a window** (D62), opened from the header, with its
  categories in a panel on the left:
  - **Login**: who is logged in, Log in or Log out, the idle time, and,
    for Admin, the password and the idle logout of each level.
  - **Appearance**: the theme, and reloading, importing, and exporting
    themes.
  - **Manual canvas**: how pressures are shown, and what an MFC's icon
    shows.

### `access.toml`

On the target it is `/etc/vacuumcore/access.toml`. On a development
machine, `--access <file>`, or the code defaults if none is given.

```toml
[session]
idle_logout_min = 15      # for a level with no idle logout of its own

[commands]
"rf.on" = "engineer"      # raise: always fine
"*.reset" = { level = "process", lower = "process engineers clear faults on this tool" }

[system.loadlock]
"valve.open" = { level = "operator", lower = "operators vent the loadlock between lots" }

[device."gas.mfc1"]
"mfc.set_flow" = "engineer"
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
- An unknown id, kind, verb, system, device, level, or table is an error.
  There are no `[tabs]` and no `[groups]` tables (D60, D61); a file that
  has one is refused.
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
 "user":"service","level":"service","source":"vc-operator","tab":"manual",
 "target":"chamber.v1","command":"valve.open","value":null,
 "result":"applied","cycle":1849302}
{"time":"2026-11-25T20:41:09.020-05:00","kind":"command","seq":4183,
 "user":"","level":"viewer","source":"vc-operator","tab":"alarms",
 "target":"gas.mfc1","command":"mfc.reset","value":null,
 "result":"denied: needs service"}
{"time":"2026-11-25T20:55:00.004-05:00","kind":"session",
 "user":"service","event":"auto-logout"}
```

- **What is logged.** Every request, whatever its result: `applied`,
  `rejected: <reason>` (by the cyclic task), `refused: <reason>` (by the
  device's state, before sending), `denied: needs <level>`,
  `denied: queue full`, `no outcome`. Also session events (`login`,
  `logout`, `auto-logout`, `password changed` with the level it was for,
  `login failed` with the name tried, never the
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
`color.log.denied`, for a denied, refused, or rejected row in the command
log, checked for contrast on every panel colour. It is `{warning.text}`
in the dark theme; in the light theme `warning.text` is 4.2:1 on
`panel.sunken`, so `log.denied` there is its own `#7a4f00`. The planned
`size.lock_icon` is not needed: no tab is locked (D61).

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
- Application (`egui_kittest`, both themes): as Viewer, every tab opens,
  the tray's commands are disabled with "Needs Service", and All off
  works; as Process, Reset is disabled, and as Service it works; raw I/O
  on Maintenance needs Engineer; auto-logout after the idle time leaves
  the tab and the tray and locks their actions; logging in with a name
  and a password; the Settings window and its three categories; admin
  sets a level's password there; the Commands subtab shows a row for
  each command.
- Passwords: a level logs in with its own password and only that; one
  answer for every kind of refusal; hashes are salted and the file is
  readable only by its owner; Viewer and short passwords are refused; a
  broken file is reported.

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
  (D59). *Superseded 2026-11-26 by D60:* logins no longer use PAM or
  Linux accounts, so `vc-authd` was never deployed. The two test
  accounts on the target are no longer needed.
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
- [x] **5.6 Login and levels.** The password file and `--set-password`,
  the login dialog on a worker thread, the session in the header,
  auto-logout, disabled commands with their reason, All off in the
  header, the Settings window with its Login, Appearance, and Manual
  canvas categories, password changes for Admin, the same login in
  `vc-bench`, the theme token.
  *Check:* the application tests above; checked on screen.
  *Result (2026-11-26):* built, tested, and checked on screen by the
  operator. First built on 2026-11-25 with PAM, `vc-authd`, Linux
  groups, tab levels, and a dev login, then redesigned (D60 to D62) and
  rebuilt; none of that remains. As built:
  - `vc_gateway::Users` is the password file, and the `Authenticator`
    the login dialog calls. `Session` is nobody or one level's account.
    Denials read "Needs Service".
  - `vc_host::users` picks the file, and `--set-password <level>` (both
    applications) sets one from the terminal with `rpassword`.
  - The login dialog (`vc_panel::LoginDialog`) is shared by both
    applications. The password is overwritten when the check ends;
    egui's text field may keep its own copy while the dialog is open.
  - `vc-operator` starts with nobody logged in, on the Manual tab. The
    header has the tabs, then All off, the session, and Settings.
  - Buttons in the tray, the Alarms tab, and the Maintenance panel are
    enabled by `gateway.check`, with the reason on hover. The tray shows
    Reset only when the device has something to reset, as before. The
    panel asks about every command it can send once a frame.
  - The idle time counts from the last pointer or key input, and is the
    logged-in level's own (D63). `vc-bench` has no idle logout.
  - Settings changes passwords on the UI thread; a hash takes a few tens
    of milliseconds. They are not yet logged; `password changed` entries
    come with the log (5.7), as do logins and logouts.
  - Tests: nine operator tests for access, login, and Settings (both
    themes where it matters), five for the password file, and the
    gateway and `access.toml` tests on the new levels.

- [x] **5.7 Command log.** The entry format, the writer thread, daily
  files, the log directory, the failure handling.
  *Check:* the command-log tests.
  *Result (2026-11-26):* `crates/vc-gateway/src/log.rs`; five tests in
  `crates/vc-gateway/tests/log.rs` and one operator test. As built:
  - `CommandLog` is the writer thread, fed through a bounded channel
    (4096) that never blocks. While the disk refuses, entries wait in the
    thread up to 10 000, then are counted; a `lost` line with the count
    is written first when writing works again. A failed write is retried
    once a second, and files are synced once a second and on close.
  - The gateway writes a request once its result is final: at once when
    denied or refused, at its outcome when sent, as `no outcome` after
    100 cycles without one or at shutdown. The file is therefore in
    order of results; the `seq` gives the order asked. It also writes
    `policy` entries when the log is attached, session events, and
    `shutdown`, and keeps every entry in memory (the last 10 000) for the
    Datalog tab, even while the disk refuses.
  - Session events: `login`, `logout`, `auto-logout`, `login failed`
    (the name tried, and the reason), `password changed` and
    `idle logout changed` (by admin, with the level as the detail).
  - Keys in each line are in alphabetical order, not as in the example
    above. Times are local with the UTC offset.
  - The directory: `--log-dir`, or `/var/log/vacuumcore` on the real
    bus, or `log` in the per-user data directory
    (`~/.local/share/vacuumcore/log` on Linux) on the simulator. The
    application prints it at startup.
  - The status bar says "Command log not writing: …" in the error colour
    (in `vc-bench`, the panel's notice line).
  - Checked on the simulator: a SIGTERM exit writes the `shutdown`
    entry, now that a signal closes the window (merged fix `5b3698e`).
- [x] **5.8 Datalog tab.** The tab, the Commands subtab, the filters,
  earlier days.
  *Check:* `egui_kittest`; checked on screen.
  *Result (2026-11-26):* built, tested, and checked on screen by the
  operator. `apps/vc-operator/src/datalog.rs`; two unit tests and two
  operator tests (both themes). As built:
  - The tab sits between Alarms and Maintenance, with a Commands subtab
    button. Today's rows come from `gateway.entries()`, taken as they
    are written (`gateway.entries_written()`), so they show at once and
    while the file cannot be written. An earlier day is read on a worker
    thread when picked ("Loading…"); the list of days is read from the
    log directory every 5 s while the tab shows.
  - Filters: day, user, a system (its devices) or one device, result
    (all, applied, not applied), and "Sessions and policy" for the rows
    that are not commands. A device or result filter hides those rows.
  - Rows that were not applied (denied, refused, rejected, no outcome)
    are drawn in `log.denied`. Each row's accessible label is
    `<time> <user> <command> <target> <result>`, with `-` for nobody.
  - Session rows show the event as the command and its detail as the
    target; policy rows show the key, the scope, and what was lowered.
  - Only the visible rows are laid out, so 10 000 rows cost what a
    screenful does. Found on the target (5.9): the rows jumped while
    scrolling, because the grid drew them 32 points apart while
    `show_rows` was told 24, so the block of rows re-anchored every few
    steps. The grid and `show_rows` now share one row height and the
    UI's item spacing; a test scrolls in 5-point steps and checks that a
    row moves exactly with the scroll.
- [x] **5.9 On the target.** `docs/target-setup.sh install` creates
  `/var/lib/vacuumcore/` for the password file, the log directory, and a
  commented `/etc/vacuumcore/access.toml`. Set the passwords and run the
  acceptance criteria. Results into `docs/target-setup.md`.
  *Check:* the acceptance criteria below.
  *Result (2026-11-26 and 27):* every acceptance criterion below passes
  on the target; the results are in `docs/target-setup.md`, "Access levels
  and the command log on the target". The 30-minute timing run gave
  181 µs and 0 overruns with no bus losses, against Goal 4's 230 µs.
  Found and fixed on the way: the setup script's `access` step looped
  (it called the script's own `install`); the Datalog rows jumped while
  scrolling; and the Maintenance panel offered a slider for an analog
  output a device owns, which sent the device's own value back as an
  edit. Two deviations from the criteria as written: the read-only log
  was made read-only before the start, not during the run, because an
  open file stays writable; and its warning shows from the first entry
  the log has to write.

## Acceptance criteria

Access:

- On a new station, `vc-operator --set-password admin` sets the first
  password; before it, nobody can log in and All off works.
- With nobody logged in, the station is at Viewer: every tab opens,
  every device and I/O control is disabled with the level it needs, and
  All off works.
- Logging in as `service` with its password shows `Logged in: Service`
  in the header; a valve opens and closes from Manual and a fault
  resets; the raw I/O on Maintenance is disabled with "Needs Engineer".
- Logging in as `engineer` enables the raw I/O.
- A wrong password, and a level with no password, are refused with the
  same message, and the attempt is logged.
- Admin sets another level's password in Settings, and it works at the
  next login. Nobody below Admin sees the password form.
- After the level's idle time, the station logs out by itself; the
  screen stays as it was, with its actions locked. A level set to never
  stays logged in. Admin changes a level's idle logout in Settings.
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
| Someone with a shell on the station replaces the password file | Accepted and written down (D60): levels are for people at the screen. The file is readable only by the station account |
| The admin password is lost | `--set-password admin` from a terminal on the machine sets a new one |
| A broken `access.toml` stops the station starting | All off needs no login; the message names the line; root fixes the file |
| Disk writes for the log disturb the cyclic task | The writer runs on a non-isolated core at normal priority; fsync once a second; the timing run checks it |
| One account per level, so the log says which level, not which person | Chosen (D60); the site's procedures cover who had the password. Auto-logout limits a session left open |
| Logged-in level and the cyclic task disagree for a cycle | The gateway checks against the latest snapshot; the task's outcome is final and is what the log keeps |
