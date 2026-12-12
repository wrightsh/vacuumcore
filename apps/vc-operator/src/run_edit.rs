//! What edit mode offers from the tool (Goal 10, D113): the behaviors
//! that suit each object type, their recipes, the readings, the owners,
//! and a new object of each type, usable at once (D85). Nothing here names
//! a device kind: readings come from `IoDescription::variables` (D112).

use vc_api::IoDescription;
use vc_api::behavior::Owner;
use vc_config::{AskedPlace, ButtonDef, Cell, ObjectKind, ObjectType, VariableRow};
use vc_gateway::{Gateway, RecipeFile};

use crate::behaviors::recipe_target;

/// A behavior a button can name.
#[derive(Clone, Debug, PartialEq)]
pub struct BehaviorChoice {
    /// `owner.behavior`, as the file names it.
    pub name: String,
    /// `Tool: Prepare`.
    pub title: String,
    /// It runs on a recipe.
    pub recipe: bool,
    /// For one that runs on a recipe: the behavior its recipes are
    /// written for, `chamber.process`.
    pub target: Option<String>,
}

/// A reading a variable table's row can name.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadingChoice {
    /// `system.device.reading`.
    pub name: String,
    /// `chamber · mfc_ar · Setpoint`.
    pub title: String,
    /// `mfc_ar Setpoint`: a row's name when none is typed.
    pub short: String,
    pub setpoint: bool,
}

/// Everything edit mode offers, read from the tool.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub behaviors: Vec<BehaviorChoice>,
    pub readings: Vec<ReadingChoice>,
    /// `tool` and each system that has a state, with its title.
    pub owners: Vec<(String, String)>,
}

impl Choices {
    pub fn of(description: &IoDescription) -> Self {
        let mut behaviors = Vec::new();
        let mut owners = Vec::new();
        for owner in &description.owners {
            let owner_title = match owner.owner {
                Owner::Tool => "Tool".to_owned(),
                Owner::System(n) => description
                    .systems
                    .get(usize::from(n))
                    .map(|s| {
                        if s.title.is_empty() {
                            s.name.clone()
                        } else {
                            s.title.clone()
                        }
                    })
                    .unwrap_or_else(|| owner.name.clone()),
            };
            owners.push((owner.name.clone(), owner_title.clone()));
            for b in &owner.behaviors {
                let target = recipe_target(description, owner, b);
                behaviors.push(BehaviorChoice {
                    name: format!("{}.{}", owner.name, b.name),
                    title: format!("{owner_title}: {}", b.title.as_deref().unwrap_or(&b.name)),
                    recipe: target.is_some(),
                    target,
                });
            }
        }
        let readings = description
            .variables()
            .into_iter()
            .filter_map(|v| {
                let device = description.devices.get(v.device.index())?;
                let short = device.name.rsplit('.').next().unwrap_or(&device.name);
                let title = format!(
                    "{} · {short} · {}",
                    device.name.split('.').next().unwrap_or(""),
                    v.reading.title()
                );
                Some(ReadingChoice {
                    name: v.name,
                    title,
                    short: format!("{short} {}", v.reading.title()),
                    setpoint: v.reading.is_setpoint(),
                })
            })
            .collect();
        Choices {
            behaviors,
            readings,
            owners,
        }
    }

    /// The behaviors a type's list offers: no recipe behaviors for a
    /// behavior button, only those for a recipe type (D113).
    pub fn behaviors_for(&self, t: ObjectType) -> impl Iterator<Item = &BehaviorChoice> {
        let recipe = t != ObjectType::Button;
        self.behaviors.iter().filter(move |b| b.recipe == recipe)
    }

    pub fn behavior(&self, name: &str) -> Option<&BehaviorChoice> {
        self.behaviors.iter().find(|b| b.name == name)
    }

    /// The readings, setpoints first for a Setpoint list and last for a
    /// Readback list (D112). Either has every reading.
    pub fn readings_for(&self, setpoint: bool) -> Vec<&ReadingChoice> {
        let mut out: Vec<&ReadingChoice> = self.readings.iter().collect();
        out.sort_by_key(|r| r.setpoint != setpoint);
        out
    }

    pub fn reading(&self, name: &str) -> Option<&ReadingChoice> {
        self.readings.iter().find(|r| r.name == name)
    }
}

/// The recipes written for `target`, valid or not.
pub fn recipes_for<'a>(gateway: &'a Gateway, target: &'a str) -> Vec<&'a RecipeFile> {
    gateway
        .recipes()
        .map(|r| r.for_behavior(target).collect())
        .unwrap_or_default()
}

/// A new object's size, before it is placed.
pub fn default_size(t: ObjectType) -> Cell {
    match t {
        ObjectType::Button | ObjectType::RecipeButton => [8, 3],
        ObjectType::RecipeSelect => [8, 5],
        ObjectType::Variables => [16, 2],
        ObjectType::Status => [16, 1],
    }
}

/// A new object of type `t`, usable at once (D85, D113): the first
/// behavior that suits it, a recipe button's first valid recipe, a table
/// with one row, a status line for the tool. `Err` says why the type
/// cannot be added on this tool, for its ribbon entry.
pub fn new_kind(t: ObjectType, choices: &Choices, gateway: &Gateway) -> Result<ObjectKind, String> {
    let button = |b: &BehaviorChoice| ButtonDef {
        behavior: b.name.clone(),
        text: None,
        confirm: false,
        confirm_abort: false,
        confirm_retry: false,
    };
    match t {
        ObjectType::Button => choices
            .behaviors_for(t)
            .next()
            .map(|b| ObjectKind::Button(button(b)))
            .ok_or_else(|| "this tool has no behavior that runs without a recipe".to_owned()),
        ObjectType::RecipeButton => {
            let mut any = false;
            for b in choices.behaviors_for(t) {
                any = true;
                let target = b.target.as_deref().unwrap_or_default();
                if let Some(file) = recipes_for(gateway, target)
                    .into_iter()
                    .find(|f| f.is_valid())
                {
                    return Ok(ObjectKind::RecipeButton {
                        button: button(b),
                        recipe: file.name.clone(),
                        asked: AskedPlace::Prompt,
                    });
                }
            }
            Err(if any {
                "there is no valid recipe yet: make one on the Recipe tab".to_owned()
            } else {
                "this tool has no behavior that runs a recipe".to_owned()
            })
        }
        ObjectType::RecipeSelect => choices
            .behaviors_for(t)
            .next()
            .map(|b| ObjectKind::RecipeSelect {
                button: button(b),
                asked: AskedPlace::Prompt,
                list: None,
            })
            .ok_or_else(|| "this tool has no behavior that runs a recipe".to_owned()),
        ObjectType::Variables => choices
            .readings_for(false)
            .first()
            .map(|r| ObjectKind::Variables {
                rows: vec![VariableRow {
                    name: r.short.clone(),
                    setpoint: None,
                    readback: Some(r.name.clone()),
                }],
            })
            .ok_or_else(|| "this tool has no device with a reading".to_owned()),
        ObjectType::Status => choices
            .owners
            .first()
            .map(|(name, _)| ObjectKind::Status {
                owner: name.clone(),
            })
            .ok_or_else(|| "this tool has no behaviors, so nothing has a state".to_owned()),
    }
}
