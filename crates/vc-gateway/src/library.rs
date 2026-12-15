//! The behavior library (Goal 7, D77 to D79): the behaviors as saved,
//! their files, and what a save or a delete has to hand to the cyclic
//! task.
//!
//! One JSON file per owner in the behaviors directory. A save rewrites
//! its owner's file whole, through a temporary file, and no other.

use std::path::{Path, PathBuf};

use vc_api::behavior::{BehaviorId, LoadEntry, MAX_BEHAVIORS, Owner};
use vc_config::{
    BehaviorProblem, BehaviorSource, FileDef, ResolvedBehaviors, ResolvedBus, ResolvedDevices,
    resolve_behaviors,
};

/// What is wrong with a draft: the whole message, and, when it is inside
/// an owner's file, whose and where, so an editor can mark the node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftProblem {
    /// The owner whose file has the problem: the draft's, or another's
    /// that names what the draft takes away.
    pub owner: Option<String>,
    pub at: Option<Box<BehaviorProblem>>,
    pub text: String,
}

/// The behaviors as saved, and where their files are.
#[derive(Clone, Debug)]
pub struct Library {
    dir: PathBuf,
    devices: ResolvedDevices,
    bus: ResolvedBus,
    current: ResolvedBehaviors,
    /// Counts the loads made since startup.
    pub(crate) version: u32,
    /// Per owner and slot, the load that last changed it; 0 since startup.
    changed: Vec<[u32; MAX_BEHAVIORS]>,
}

impl Library {
    /// The library of a tool: `behaviors` as loaded at startup from `dir`
    /// (which need not exist yet) for `devices` on `bus`.
    pub fn new(
        dir: impl Into<PathBuf>,
        devices: &ResolvedDevices,
        bus: &ResolvedBus,
        behaviors: &ResolvedBehaviors,
    ) -> Self {
        Library {
            dir: dir.into(),
            devices: devices.clone(),
            bus: bus.clone(),
            current: behaviors.clone(),
            version: 0,
            changed: vec![[0; MAX_BEHAVIORS]; behaviors.owners.len()],
        }
    }

    /// Every owner's behaviors as saved, with each one's definition for
    /// the editor: the tool first, then each declared system.
    pub fn behaviors(&self) -> &ResolvedBehaviors {
        &self.current
    }

    /// The behaviors directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The load that last changed slot `slot` of owner `owner` (its place
    /// in [`behaviors`](Self::behaviors)); 0 for one unchanged since
    /// startup.
    pub fn slot_version(&self, owner: usize, slot: BehaviorId) -> u32 {
        self.changed
            .get(owner)
            .and_then(|slots| slots.get(usize::from(slot.0)))
            .copied()
            .unwrap_or(0)
    }

    /// Every owner's file with owner `owner`'s replaced by `file`, checked
    /// and compiled together, as at startup. The message names the owner,
    /// the behavior, the node, and the key.
    pub(crate) fn resolve_with(
        &self,
        owner: usize,
        file: &FileDef,
    ) -> Result<ResolvedBehaviors, String> {
        self.resolve_file(owner, file).map_err(|e| e.text)
    }

    /// What is wrong with owner `owner`'s file if it were `file`, checked
    /// against every other owner's as saved, as a save would check it.
    /// For an editor, to mark the node and to disable Save.
    pub fn check(&self, owner: &str, file: &FileDef) -> Result<(), DraftProblem> {
        let n = self
            .current
            .owners
            .iter()
            .position(|o| o.name == owner)
            .ok_or_else(|| DraftProblem {
                owner: None,
                at: None,
                text: format!("there is no owner `{owner}`"),
            })?;
        self.resolve_file(n, file).map(|_| ())
    }

    fn resolve_file(
        &self,
        owner: usize,
        file: &FileDef,
    ) -> Result<ResolvedBehaviors, DraftProblem> {
        let texts: Vec<Option<(String, String)>> = self
            .current
            .owners
            .iter()
            .enumerate()
            .map(|(n, o)| {
                let file = if n == owner { file.clone() } else { o.file() };
                // An owner with nothing has no file.
                let empty =
                    file.states.is_empty() && file.settings.is_empty() && file.behaviors.is_empty();
                (n == owner || !empty).then(|| (format!("{}.json", o.name), file.to_json()))
            })
            .collect();
        let sources: Vec<BehaviorSource<'_>> = self
            .current
            .owners
            .iter()
            .zip(&texts)
            .filter_map(|(o, text)| {
                let (file, text) = text.as_ref()?;
                Some(BehaviorSource {
                    owner: &o.name,
                    file,
                    text,
                })
            })
            .collect();
        resolve_behaviors(&sources, &self.devices, &self.bus).map_err(|e| {
            let text = e.to_string();
            match e {
                vc_config::Error::Behaviors { at: Some(at), .. } => {
                    let (owner, problem) = *at;
                    DraftProblem {
                        owner: Some(owner),
                        at: Some(Box::new(problem)),
                        text,
                    }
                }
                _ => DraftProblem {
                    owner: None,
                    at: None,
                    text,
                },
            }
        })
    }

    /// What the cyclic task must swap to go from the behaviors as saved
    /// to `new`: each slot whose compiled behavior differs, and each owner
    /// whose list of states does. A behavior's place in its owner's file
    /// is its slot, so a delete moves the ones after it; and a tool
    /// behavior is compiled against the systems' states and behaviors, so
    /// a change to a system can change the tool's trees.
    pub(crate) fn diff(&self, new: &ResolvedBehaviors) -> (Vec<LoadEntry>, Vec<(Owner, u8)>) {
        let mut entries = Vec::new();
        let mut states = Vec::new();
        for (old, new) in self.current.owners.iter().zip(&new.owners) {
            let compiled = |o: &vc_config::OwnerBehaviors, slot: usize| {
                o.behaviors
                    .get(slot)
                    .map(vc_config::ResolvedBehavior::behavior)
            };
            // A shape whose limits, options, or names changed is a change
            // too, though the task's tree is the same: its slot is loaded
            // again, so its version moves and a recipe table compiled
            // against the old shape is refused at a start (D99).
            let shape = |o: &vc_config::OwnerBehaviors, slot: usize| {
                o.behaviors.get(slot).and_then(|b| b.recipe.clone())
            };
            for slot in 0..old.behaviors.len().max(new.behaviors.len()) {
                let behavior = compiled(new, slot);
                if (behavior != compiled(old, slot) || shape(new, slot) != shape(old, slot))
                    && let Ok(slot) = u8::try_from(slot)
                {
                    entries.push(LoadEntry {
                        owner: new.owner,
                        slot: BehaviorId(slot),
                        behavior: behavior.map(Box::new),
                    });
                }
            }
            if old.states != new.states {
                let count = u8::try_from(new.states.len()).unwrap_or(u8::MAX);
                states.push((new.owner, count));
            }
        }
        (entries, states)
    }

    /// Write owner `name`'s file whole, through a temporary file.
    pub(crate) fn write(&self, name: &str, file: &FileDef) -> Result<(), String> {
        let path = self.dir.join(format!("{name}.json"));
        let temporary = self.dir.join(format!("{name}.json.tmp"));
        let said = |what: &str, path: &Path, e: std::io::Error| {
            format!("could not {what} {}: {e}", path.display())
        };
        std::fs::create_dir_all(&self.dir).map_err(|e| said("create", &self.dir, e))?;
        std::fs::write(&temporary, file.to_json()).map_err(|e| said("write", &temporary, e))?;
        std::fs::rename(&temporary, &path).map_err(|e| said("write", &path, e))
    }

    /// `new` is now what is saved, by load `version`, which changed
    /// `entries`.
    pub(crate) fn saved(&mut self, new: ResolvedBehaviors, version: u32, entries: &[LoadEntry]) {
        for entry in entries {
            let owner = new.owners.iter().position(|o| o.owner == entry.owner);
            if let Some(slot) = owner
                .and_then(|o| self.changed.get_mut(o))
                .and_then(|slots| slots.get_mut(usize::from(entry.slot.0)))
            {
                *slot = version;
            }
        }
        self.current = new;
        self.version = version;
    }
}
