//! One behavior's trials apart from the rest (step 23.8a): the check after an
//! edit, in seconds.

use vc_api::behavior::{Leaf, Owner};
use vc_bt::Kind;

use crate::{Bench, Plan, Start};

/// The part of a plan that an edit to one behavior can change.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub plan: Plan,
    /// Tried from where the behavior leaves the tool, and not in `plan`: what
    /// the edit does to these is seen only when everything is run.
    pub from_it: Vec<String>,
}

impl Plan {
    /// The trials of `name` and of every tool behavior that runs it, with
    /// their cases. `name` is `chamber.process`, or with one of its recipes
    /// `chamber.process[descum]`.
    pub fn part(&self, bench: &Bench, name: &str) -> Result<Part, String> {
        let base = without_recipe(name);
        let all = bench.behaviors.owners.iter().enumerate();
        let all = all.flat_map(|(n, o)| (0..o.behaviors.len()).map(move |b| (n, b)));
        let mut all = all.map(|(owner, b)| Start {
            owner,
            behavior: vc_api::behavior::BehaviorId(b as u8),
            recipe: None,
        });
        let edited = all.find(|s| bench.name(s) == base);
        let edited = edited.ok_or_else(|| format!("there is no behavior `{base}`"))?;
        if !self
            .behaviors
            .iter()
            .any(|b| b.name == name || base == name)
        {
            return Err(format!("`{name}` is not tried"));
        }
        let is_it = |s: &Start| (s.owner, s.behavior) == (edited.owner, edited.behavior);
        let takes = |s: &Start| is_it(s) || bench.runs(s, &edited);

        let mut plan = self.clone();
        plan.behaviors.retain(|b| match is_it(&b.case.run) {
            true => name == base || b.name == name,
            false => takes(&b.case.run),
        });
        if plan.behaviors.is_empty() {
            return Err(format!("`{name}` is not tried"));
        }
        let kept: Vec<String> = plan.behaviors.iter().map(|b| b.name.clone()).collect();
        plan.cases.retain(|c| kept.contains(&c.run.name));
        let left = self.behaviors.iter().filter(|b| !kept.contains(&b.name));
        let from_it = left.filter(|b| b.case.from.iter().any(takes));
        Ok(Part {
            from_it: from_it.map(|b| b.name.clone()).collect(),
            plan,
        })
    }
}

impl Bench {
    /// `tool` is a behavior of the tool with a node that runs `system`.
    fn runs(&self, tool: &Start, system: &Start) -> bool {
        let Owner::System(of) = self.owner(system).owner else {
            return false;
        };
        let nodes = self.owner(tool).behaviors[usize::from(tool.behavior.0)]
            .tree
            .nodes();
        nodes.iter().any(|node| {
            matches!(node.kind, Kind::Leaf(Leaf::Run { system: s, behavior })
                if (s, behavior) == (of, system.behavior))
        })
    }
}

/// `chamber.process` of `chamber.process[descum]`.
pub(crate) fn without_recipe(name: &str) -> &str {
    name.split_once('[').map_or(name, |(base, _)| base)
}
