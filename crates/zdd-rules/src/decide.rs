use zdd_core::{Action, Category, CategoryId, Priority, Rule};

use crate::judge::{Answer, Facts, ending_fits, judge, site_fits};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decision {
    pub folder: Option<String>,
    pub category: Option<CategoryId>,
    pub tags: Vec<String>,
    pub rename: Option<String>,
    pub priority: Option<Priority>,
    pub speed_limit: Option<i64>,
    pub connections: Option<u32>,
    pub network: Option<String>,
    pub extract: Option<bool>,
    pub extract_to: Option<String>,
    pub remove_archive: Option<bool>,
    pub pause: bool,
    pub because: Vec<String>,
    pub open: bool,
}

fn first<T: Clone>(place: &mut Option<T>, value: &T) -> bool {
    if place.is_some() {
        return false;
    }
    *place = Some(value.clone());
    true
}

impl Decision {
    fn take(&mut self, action: &Action, categories: &[Category]) -> bool {
        match action {
            Action::Folder { path } => first(&mut self.folder, path),
            Action::Category { id } => {
                categories.iter().any(|category| category.id == *id) && first(&mut self.category, id)
            }
            Action::Tags { tags } => {
                let before = self.tags.len();
                for tag in tags {
                    if !self.tags.contains(tag) {
                        self.tags.push(tag.clone());
                    }
                }
                self.tags.len() > before
            }
            Action::Rename { to } => first(&mut self.rename, to),
            Action::Priority { priority } => first(&mut self.priority, priority),
            Action::SpeedLimit { limit } => first(&mut self.speed_limit, limit),
            Action::Connections { most } => first(&mut self.connections, most),
            Action::Network { key } => first(&mut self.network, key),
            Action::Extract { extract } => first(&mut self.extract, extract),
            Action::ExtractTo { path } => first(&mut self.extract_to, path),
            Action::RemoveArchive { remove } => first(&mut self.remove_archive, remove),
            Action::Pause => !std::mem::replace(&mut self.pause, true),
        }
    }
}

pub fn decide(rules: &[Rule], categories: &[Category], facts: &Facts<'_>, chosen: Option<CategoryId>) -> Decision {
    let mut decision = Decision { category: chosen, ..Decision::default() };
    for rule in rules.iter().filter(|rule| rule.plan.enabled) {
        match judge(&rule.plan, facts) {
            Answer::No => {}
            Answer::Unknown => decision.open = true,
            Answer::Yes => {
                let mut mattered = false;
                for action in &rule.plan.actions {
                    mattered |= decision.take(action, categories);
                }
                if mattered {
                    decision.because.push(rule.plan.name.clone());
                }
            }
        }
    }
    if decision.category.is_none() {
        let found = categories.iter().find(|category| {
            let plan = &category.plan;
            let (by_ending, by_site) = (!plan.endings.is_empty(), !plan.sites.is_empty());
            (by_ending || by_site)
                && (!by_ending || ending_fits(&plan.endings, facts.name))
                && (!by_site || site_fits(&plan.sites, facts.site))
        });
        if let Some(category) = found {
            decision.category = Some(category.id);
            decision.because.push(category.plan.name.clone());
        }
    }
    let category = categories.iter().find(|category| Some(category.id) == decision.category);
    if let Some(category) = category {
        if decision.folder.is_none() {
            decision.folder.clone_from(&category.plan.folder);
        }
        decision.extract = decision.extract.or(category.plan.extract);
    }
    decision
}
