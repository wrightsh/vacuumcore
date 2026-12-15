//! `access.toml`: levels above (or, with a reason, below) the code
//! defaults (D56).
//!
//! Every problem is an error that names the line, because running on the
//! defaults could be looser than the site intended.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use toml::Spanned;
use toml::de::{DeTable, DeValue};
use vc_api::behavior::Owner;
use vc_api::registry::{
    BEHAVIOR_ABORT, BEHAVIOR_DELETE, BEHAVIOR_HALT, BEHAVIOR_RETRY, BEHAVIOR_SAVE, BEHAVIOR_START,
    RUN_ABORT, RUN_RETRY, RUN_START, SYSTEM_SET_BEHAVIOR, SYSTEM_SET_MANUAL,
};
use vc_api::{CommandId, DeviceId, IoDescription, Level, registry::Target};

use crate::policy::{Lowering, Policy};

/// A problem in an access file.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("access file {file}{}: {problem}", line.map(|l| format!(", line {l}")).unwrap_or_default())]
pub struct AccessError {
    pub file: String,
    /// `None` for a problem with the file as a whole.
    pub line: Option<usize>,
    pub problem: String,
}

/// Longest idle time accepted, a day.
const MAX_IDLE_LOGOUT_MIN: u64 = 24 * 60;
/// The most `[process_data] warn_free_gb` may be: 100 TB.
const MAX_WARN_FREE_GB: u64 = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Exact(CommandId),
    Kind(&'static str),
    Verb(&'static str),
}

impl Key {
    fn matches(self, id: CommandId) -> bool {
        match self {
            Key::Exact(k) => k == id,
            Key::Kind(kind) => id.kind() == Some(kind),
            Key::Verb(verb) => id.verb() == Some(verb),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Scope {
    Commands,
    System(String),
    Device(usize),
    /// One behavior: its owner's place in the description's owners, and
    /// its place among the owner's behaviors.
    Behavior(usize, usize),
}

#[derive(Clone, Debug)]
struct Entry {
    scope: Scope,
    /// The table it was in, for messages.
    table: String,
    text: String,
    key: Key,
    level: Level,
    lower: Option<String>,
    line: usize,
}

struct Parser<'a> {
    file: &'a str,
    text: &'a str,
}

impl Parser<'_> {
    fn line(&self, offset: usize) -> usize {
        let end = offset.min(self.text.len());
        self.text.as_bytes()[..end]
            .iter()
            .filter(|b| **b == b'\n')
            .count()
            + 1
    }

    fn err<T>(&self, offset: usize, problem: impl Into<String>) -> Result<T, AccessError> {
        self.err_line(self.line(offset), problem)
    }

    fn err_line<T>(&self, line: usize, problem: impl Into<String>) -> Result<T, AccessError> {
        Err(AccessError {
            file: self.file.to_owned(),
            line: Some(line),
            problem: problem.into(),
        })
    }

    fn table<'t, 'i>(
        &self,
        value: &'t Spanned<DeValue<'i>>,
        name: &str,
    ) -> Result<&'t DeTable<'i>, AccessError> {
        match value.get_ref() {
            DeValue::Table(t) => Ok(t),
            other => self.err(
                value.span().start,
                format!("`{name}` must be a table, not a {}", other.type_str()),
            ),
        }
    }

    fn string<'t>(
        &self,
        value: &'t Spanned<DeValue<'_>>,
        what: &str,
    ) -> Result<&'t str, AccessError> {
        match value.get_ref() {
            DeValue::String(s) => Ok(s.as_ref()),
            other => self.err(
                value.span().start,
                format!("{what} must be a string, not a {}", other.type_str()),
            ),
        }
    }

    fn level_name(&self, value: &Spanned<DeValue<'_>>) -> Result<Level, AccessError> {
        let name = self.string(value, "a level")?;
        Level::from_name(name).map_or_else(
            || {
                let names: Vec<_> = Level::ALL.iter().map(|l| l.name()).collect();
                self.err(
                    value.span().start,
                    format!("unknown level \"{name}\"; one of {}", names.join(", ")),
                )
            },
            Ok,
        )
    }

    /// `"engineer"` or `{ level = "operator", lower = "why" }`.
    fn level(
        &self,
        key: &str,
        value: &Spanned<DeValue<'_>>,
    ) -> Result<(Level, Option<String>), AccessError> {
        let DeValue::Table(table) = value.get_ref() else {
            return Ok((self.level_name(value)?, None));
        };
        let at = value.span().start;
        if !table
            .keys()
            .any(|k| matches!(k.get_ref().as_ref(), "level" | "lower"))
        {
            let inner = table.keys().next().map_or("…", |k| k.get_ref().as_ref());
            return self.err(
                at,
                format!(
                    "`{key}` is a table; write a command id in quotes, as \"{key}.{inner}\" = …"
                ),
            );
        }
        let (mut level, mut lower) = (None, None);
        for (k, v) in table {
            match k.get_ref().as_ref() {
                "level" => level = Some(self.level_name(v)?),
                "lower" => {
                    let reason = self.string(v, "`lower`")?.trim();
                    if reason.is_empty() {
                        return self.err(v.span().start, "the `lower` reason is empty");
                    }
                    lower = Some(reason.to_owned());
                }
                other => {
                    return self.err(
                        k.span().start,
                        format!("unknown key `{other}`; an entry has `level` and `lower`"),
                    );
                }
            }
        }
        match level {
            Some(level) => Ok((level, lower)),
            None => self.err(at, format!("`{key}` has no `level`")),
        }
    }

    fn command_key(&self, key: &Spanned<std::borrow::Cow<'_, str>>) -> Result<Key, AccessError> {
        let text: &str = key.get_ref().as_ref();
        let at = key.span().start;
        if text == CommandId::ALL_OFF.as_str() {
            return self.err(
                at,
                "all_off cannot be set: All off is allowed at every level",
            );
        }
        let specs = vc_api::specs();
        if let Some(kind) = text.strip_suffix(".*") {
            return match specs
                .iter()
                .find_map(|s| s.id.kind().filter(|k| *k == kind))
            {
                Some(kind) => Ok(Key::Kind(kind)),
                None => self.err(at, format!("unknown kind `{kind}` in \"{text}\"")),
            };
        }
        if let Some(verb) = text.strip_prefix("*.") {
            return match specs
                .iter()
                .find_map(|s| s.id.verb().filter(|v| *v == verb))
            {
                Some(verb) => Ok(Key::Verb(verb)),
                None => self.err(at, format!("unknown verb `{verb}` in \"{text}\"")),
            };
        }
        // An id Goal 11 replaced stops startup with what replaced it, so
        // that abort is never left at a level nobody chose (D123).
        if let Some((_, new)) = vc_api::registry::RENAMED
            .iter()
            .find(|(old, _)| *old == text)
        {
            let new: Vec<String> = new.iter().map(|id| format!("\"{id}\"")).collect();
            let new = match new.split_last() {
                Some((last, [one])) => format!("{one} and {last}"),
                Some((last, rest)) if !rest.is_empty() => {
                    format!("{}, and {last}", rest.join(", "))
                }
                _ => new.join(""),
            };
            return self.err(
                at,
                format!("\"{text}\" is no longer a command (Goal 11): set {new} in its place"),
            );
        }
        match vc_api::spec(text) {
            Some(spec) => Ok(Key::Exact(spec.id)),
            None => self.err(at, format!("unknown command \"{text}\"")),
        }
    }

    fn entries(
        &self,
        scope: Scope,
        table_name: String,
        table: &DeTable<'_>,
        out: &mut Vec<Entry>,
    ) -> Result<(), AccessError> {
        for (key, value) in table {
            let text: &str = key.get_ref().as_ref();
            // A dotted key written without quotes arrives as a table.
            if let DeValue::Table(t) = value.get_ref()
                && !t
                    .keys()
                    .any(|k| matches!(k.get_ref().as_ref(), "level" | "lower"))
            {
                self.level(text, value)?;
            }
            let parsed = self.command_key(key)?;
            let (level, lower) = self.level(text, value)?;
            out.push(Entry {
                scope: scope.clone(),
                table: table_name.clone(),
                text: text.to_owned(),
                key: parsed,
                level,
                lower,
                line: self.line(key.span().start),
            });
        }
        Ok(())
    }
}

/// Where a command can be sent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    /// A signal.
    Signal,
    Device(usize),
    /// An owner, by its place in the description's owners: a system's
    /// mode, stopping, and the behavior commands where a behavior has no
    /// entry of its own.
    Owner(usize),
    /// One behavior of that owner.
    Behavior(usize, usize),
}

/// One command at one place: where a level applies.
#[derive(Clone, Copy)]
struct Slot {
    at: At,
    id: CommandId,
}

impl Policy {
    /// Read the access file at `path` for the tool in `description`.
    pub fn load(path: &Path, description: &IoDescription) -> Result<Self, AccessError> {
        let file = path.display().to_string();
        let text = std::fs::read_to_string(path).map_err(|e| AccessError {
            file: file.clone(),
            line: None,
            problem: format!("could not read it: {e}"),
        })?;
        Self::from_toml(&file, &text, description)
    }

    /// The access file `text`, loaded under the name `file`, for the tool
    /// in `description`.
    pub fn from_toml(
        file: &str,
        text: &str,
        description: &IoDescription,
    ) -> Result<Self, AccessError> {
        let p = Parser { file, text };
        let root = match DeTable::parse(text) {
            Ok(root) => root,
            Err(e) => {
                return Err(AccessError {
                    file: file.to_owned(),
                    line: e.span().map(|s| p.line(s.start)),
                    problem: e.message().trim().to_owned(),
                });
            }
        };
        let mut policy = Policy::defaults();
        let mut entries = Vec::new();
        let systems: HashSet<&str> = description
            .systems
            .iter()
            .filter(|s| !s.name.is_empty())
            .map(|s| s.name.as_str())
            .collect();

        for (key, value) in root.get_ref() {
            let name: &str = key.get_ref().as_ref();
            let at = key.span().start;
            match name {
                "session" => {
                    for (k, v) in p.table(value, name)? {
                        if k.get_ref().as_ref() != "idle_logout_min" {
                            return p.err(
                                k.span().start,
                                format!("unknown key `{}` in [session]", k.get_ref()),
                            );
                        }
                        let minutes = match v.get_ref() {
                            DeValue::Integer(i) if i.radix() == 10 => {
                                i.as_str().parse::<u64>().ok()
                            }
                            _ => None,
                        };
                        match minutes {
                            Some(m @ 1..=MAX_IDLE_LOGOUT_MIN) => {
                                policy.idle_logout = Duration::from_secs(m * 60);
                            }
                            _ => {
                                return p.err(
                                    v.span().start,
                                    format!(
                                        "idle_logout_min must be a whole number of minutes from 1 to {MAX_IDLE_LOGOUT_MIN}"
                                    ),
                                );
                            }
                        }
                    }
                }
                "process_data" => {
                    for (k, v) in p.table(value, name)? {
                        if k.get_ref().as_ref() != "warn_free_gb" {
                            return p.err(
                                k.span().start,
                                format!("unknown key `{}` in [process_data]", k.get_ref()),
                            );
                        }
                        let gb = match v.get_ref() {
                            DeValue::Integer(i) if i.radix() == 10 => {
                                i.as_str().parse::<u64>().ok()
                            }
                            _ => None,
                        };
                        match gb {
                            Some(gb @ 0..=MAX_WARN_FREE_GB) => {
                                policy.runs_warn_free_bytes = gb * 1_000_000_000;
                            }
                            _ => {
                                return p.err(
                                    v.span().start,
                                    format!(
                                        "warn_free_gb must be a whole number of GB from 0 to {MAX_WARN_FREE_GB}"
                                    ),
                                );
                            }
                        }
                    }
                }
                "commands" => {
                    p.entries(
                        Scope::Commands,
                        "commands".into(),
                        p.table(value, name)?,
                        &mut entries,
                    )?;
                }
                "system" => {
                    for (k, v) in p.table(value, name)? {
                        let system: &str = k.get_ref().as_ref();
                        if !systems.contains(system) {
                            return p.err(k.span().start, format!("unknown system `{system}`"));
                        }
                        let table = p.table(v, system)?;
                        let scope = Scope::System(system.to_owned());
                        p.entries(scope, format!("system.{system}"), table, &mut entries)?;
                    }
                }
                "device" => {
                    for (k, v) in p.table(value, name)? {
                        let device: &str = k.get_ref().as_ref();
                        let Some(n) = description.devices.iter().position(|d| d.name == device)
                        else {
                            return p.err(k.span().start, format!("unknown device \"{device}\""));
                        };
                        let table = p.table(v, device)?;
                        p.entries(
                            Scope::Device(n),
                            format!("device.\"{device}\""),
                            table,
                            &mut entries,
                        )?;
                    }
                }
                "behavior" => {
                    for (k, v) in p.table(value, name)? {
                        let behavior: &str = k.get_ref().as_ref();
                        let found = description
                            .owners
                            .iter()
                            .enumerate()
                            .find_map(|(o, owner)| {
                                let name = behavior.strip_prefix(owner.name.as_str())?;
                                let name = name.strip_prefix('.')?;
                                let b = owner.behaviors.iter().position(|b| b.name == name)?;
                                Some((o, b))
                            });
                        let Some((owner, b)) = found else {
                            return p.err(
                                k.span().start,
                                format!(
                                    "unknown behavior \"{behavior}\"; write the owner and the behavior in quotes, as [behavior.\"chamber.vent\"]"
                                ),
                            );
                        };
                        let table = p.table(v, behavior)?;
                        p.entries(
                            Scope::Behavior(owner, b),
                            format!("behavior.\"{behavior}\""),
                            table,
                            &mut entries,
                        )?;
                    }
                }
                "all_off" => {
                    return p.err(
                        at,
                        "all_off cannot be set: All off is allowed at every level",
                    );
                }
                other => {
                    return p.err(
                        at,
                        format!(
                            "unknown table `{other}`; expected session, commands, system, device, or behavior"
                        ),
                    );
                }
            }
        }

        resolve(&p, description, &entries, &mut policy)?;
        policy.lowerings.sort_by_key(|l| l.line);
        Ok(policy)
    }
}

/// Apply `entries` to every place a command can be sent, checking that
/// each device or system entry applies somewhere and that every lowering
/// has a reason.
fn resolve(
    p: &Parser<'_>,
    description: &IoDescription,
    entries: &[Entry],
    policy: &mut Policy,
) -> Result<(), AccessError> {
    let mut system_of: HashMap<usize, &str> = HashMap::new();
    for system in &description.systems {
        for d in &system.devices {
            if !system.name.is_empty() {
                system_of.insert(d.index(), system.name.as_str());
            }
        }
    }
    let mut slots = Vec::new();
    for (n, device) in description.devices.iter().enumerate() {
        for &command in &device.commands {
            if let Some(id) = vc_api::registry::device_command_id(device.kind, command)
                && !slots
                    .iter()
                    .any(|s: &Slot| s.at == At::Device(n) && s.id == id)
            {
                slots.push(Slot {
                    at: At::Device(n),
                    id,
                });
            }
        }
    }
    // The override commands apply to each device with an interlock that
    // can be overridden (D67).
    for (n, device) in description.devices.iter().enumerate() {
        if device.can_override() {
            for id in [
                vc_api::registry::INTERLOCK_OVERRIDE,
                vc_api::registry::INTERLOCK_RELEASE,
            ] {
                slots.push(Slot {
                    at: At::Device(n),
                    id,
                });
            }
        }
    }
    // Commands with no place of their own: those on a signal, the recipe
    // library's (Goal 9), and the run screen's save (Goal 10), which
    // `[commands]` sets for the tool. All off is always Viewer.
    for spec in vc_api::specs() {
        let tool = spec.target == Target::Tool && spec.id != CommandId::ALL_OFF;
        if tool || matches!(spec.target, Target::Signal(_) | Target::Recipe) {
            slots.push(Slot {
                at: At::Signal,
                id: spec.id,
            });
        }
    }
    // The mode of each system that can run behaviors, and the behavior
    // commands (Goal 7): at each behavior, and at its owner for stopping
    // and for a behavior made later. A start from the Run tab is set per
    // behavior like any start (D109).
    const OF_A_BEHAVIOR: [CommandId; 4] =
        [BEHAVIOR_START, BEHAVIOR_SAVE, BEHAVIOR_DELETE, RUN_START];
    for (o, owner) in description.owners.iter().enumerate() {
        let mut at_owner = vec![
            BEHAVIOR_ABORT,
            BEHAVIOR_RETRY,
            BEHAVIOR_HALT,
            RUN_ABORT,
            RUN_RETRY,
        ];
        at_owner.extend(OF_A_BEHAVIOR);
        if let Owner::System(_) = owner.owner {
            at_owner.extend([SYSTEM_SET_MANUAL, SYSTEM_SET_BEHAVIOR]);
            // Its settings (Goal 13), whether or not it declares any yet.
            at_owner.push(vc_api::registry::SETTINGS_SAVE);
        }
        slots.extend(at_owner.into_iter().map(|id| Slot {
            at: At::Owner(o),
            id,
        }));
        for b in 0..owner.behaviors.len() {
            slots.extend(OF_A_BEHAVIOR.map(|id| Slot {
                at: At::Behavior(o, b),
                id,
            }));
        }
    }
    let system_scope = |o: usize| match description.owners[o].owner {
        Owner::Tool => None,
        Owner::System(_) => Some(Scope::System(description.owners[o].name.clone())),
    };
    let scopes = |slot: Slot| -> Vec<Scope> {
        let mut scopes = Vec::new();
        match slot.at {
            At::Signal => {}
            At::Device(d) => {
                scopes.push(Scope::Device(d));
                if let Some(system) = system_of.get(&d) {
                    scopes.push(Scope::System((*system).to_owned()));
                }
            }
            At::Owner(o) => scopes.extend(system_scope(o)),
            At::Behavior(o, b) => {
                scopes.push(Scope::Behavior(o, b));
                scopes.extend(system_scope(o));
            }
        }
        scopes.push(Scope::Commands);
        scopes
    };
    let applies = |e: &Entry, slot: Slot, scopes: &[Scope]| {
        scopes.contains(&e.scope) && e.key.matches(slot.id)
    };

    // The level for `slot`, leaving out entry `skip`, and the entry that
    // gave it.
    let level_for = |slot: Slot, scopes: &[Scope], skip: Option<usize>| -> (Level, Option<usize>) {
        for scope in scopes {
            let found: Vec<usize> = (0..entries.len())
                .filter(|n| {
                    Some(*n) != skip
                        && entries[*n].scope == *scope
                        && entries[*n].key.matches(slot.id)
                })
                .collect();
            if let Some(n) = found
                .iter()
                .find(|n| matches!(entries[**n].key, Key::Exact(_)))
            {
                return (entries[*n].level, Some(*n));
            }
            // `kind.*` and `*.verb` both matching: the higher wins.
            if let Some(n) = found.iter().max_by_key(|n| entries[**n].level) {
                return (entries[*n].level, Some(*n));
            }
        }
        let default = vc_api::spec(slot.id.as_str()).map_or(Level::Admin, |s| s.default_level);
        (default, None)
    };

    let mut used = vec![false; entries.len()];
    let mut lowered: BTreeMap<usize, Level> = BTreeMap::new();
    for &slot in &slots {
        let scopes = scopes(slot);
        for (n, e) in entries.iter().enumerate() {
            if applies(e, slot, &scopes) {
                used[n] = true;
            }
        }
        let (level, winner) = level_for(slot, &scopes, None);
        let Some(w) = winner else { continue };
        let (without, _) = level_for(slot, &scopes, Some(w));
        if level < without {
            let e = &entries[w];
            if e.lower.is_none() {
                let place = match slot.at {
                    At::Signal => String::new(),
                    At::Device(d) => format!(" on {}", description.devices[d].name),
                    At::Owner(o) => format!(" on {}", description.owners[o].name),
                    At::Behavior(o, b) => {
                        let owner = &description.owners[o];
                        format!(" of {}.{}", owner.name, owner.behaviors[b].name)
                    }
                };
                return p.err_line(
                    e.line,
                    format!(
                        "\"{}\" in [{}] lowers {}{place} from {} to {}; write it as {{ level = \"{}\", lower = \"<reason>\" }}",
                        e.text,
                        e.table,
                        slot.id,
                        without.name(),
                        level.name(),
                        level.name()
                    ),
                );
            }
            let from = lowered.entry(w).or_insert(without);
            *from = (*from).max(without);
        }
        let default = vc_api::spec(slot.id.as_str()).map_or(Level::Admin, |s| s.default_level);
        match slot.at {
            At::Signal if level != default => {
                policy.commands.insert((None, slot.id), level);
            }
            At::Device(d) if level != default => {
                let device = u16::try_from(d).ok().map(DeviceId);
                policy.commands.insert((device, slot.id), level);
            }
            At::Owner(o) if level != default => {
                let owner = description.owners[o].owner;
                policy.owners.insert((owner, slot.id), level);
            }
            // Always kept: it stands over the owner's level, which may
            // itself differ from the default.
            At::Behavior(o, b) => {
                let owner = &description.owners[o];
                let name = owner.behaviors[b].name.clone();
                policy.behaviors.push((owner.owner, name, slot.id, level));
            }
            _ => {}
        }
    }
    for (n, e) in entries.iter().enumerate() {
        if !used[n] {
            let what = match &e.scope {
                Scope::Device(d) => format!("device {}", description.devices[*d].name),
                Scope::System(s) => format!("system {s} or any device of it"),
                Scope::Behavior(o, b) => {
                    let owner = &description.owners[*o];
                    format!("behavior {}.{}", owner.name, owner.behaviors[*b].name)
                }
                // A general rule may name commands this tool does not have.
                Scope::Commands => continue,
            };
            return p.err_line(
                e.line,
                format!("\"{}\" in [{}] is not a command of {what}", e.text, e.table),
            );
        }
    }
    for (w, from) in lowered {
        let e = &entries[w];
        policy.lowerings.push(Lowering {
            line: e.line,
            scope: e.table.clone(),
            key: e.text.clone(),
            level: e.level,
            from,
            reason: e.lower.clone().unwrap_or_default(),
        });
    }
    Ok(())
}

/// What is wrong with an access file owned by `uid` with permission bits
/// `mode`, or `None` if it is owned by root and writable only by its owner.
pub fn ownership_problem(uid: u32, mode: u32) -> Option<String> {
    if uid != 0 {
        return Some(format!("owned by uid {uid}, not root"));
    }
    if mode & 0o022 != 0 {
        return Some(format!(
            "writable by {} (mode {:o}); run `sudo chmod go-w` on it",
            match (mode & 0o020 != 0, mode & 0o002 != 0) {
                (true, true) => "group and others",
                (true, false) => "its group",
                _ => "others",
            },
            mode & 0o7777
        ));
    }
    None
}

impl Policy {
    /// Check that the access file at `path` is owned by root and not
    /// writable by group or others (D56). Always `Ok` where file
    /// ownership does not exist.
    pub fn check_ownership(path: &Path) -> Result<(), AccessError> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let file = path.display().to_string();
            let meta = std::fs::metadata(path).map_err(|e| AccessError {
                file: file.clone(),
                line: None,
                problem: format!("could not read its permissions: {e}"),
            })?;
            if let Some(problem) = ownership_problem(meta.uid(), meta.mode()) {
                return Err(AccessError {
                    file,
                    line: None,
                    problem,
                });
            }
        }
        #[cfg(not(unix))]
        let _ = path;
        Ok(())
    }
}
