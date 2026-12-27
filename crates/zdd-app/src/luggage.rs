use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use zdd_core::{Action, CategoryId, CategoryPlan, RelaySettings, RulePlan, Settings};

use crate::engine::Engine;
use crate::{AppError, AppResult, ErrorCode};

const FORMAT: u32 = 1;
const LARGEST: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Luggage {
    zdownloaddock: u32,
    settings: serde_json::Value,
    #[serde(default)]
    categories: Vec<Packed>,
    #[serde(default)]
    rules: Vec<RulePlan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Packed {
    id: CategoryId,
    plan: CategoryPlan,
}

impl Engine {
    pub fn pack_settings(&self) -> AppResult<String> {
        let words = |error: serde_json::Error| AppError::new(ErrorCode::NotPossibleNow, error.to_string());
        let order = self.order()?;
        let luggage = Luggage {
            zdownloaddock: FORMAT,
            settings: serde_json::to_value(Settings {
                webhooks: Vec::new(),
                relay: RelaySettings::default(),
                ..self.settings()?
            })
            .map_err(words)?,
            categories: order.categories.into_iter().map(|one| Packed { id: one.id, plan: one.plan }).collect(),
            rules: order.rules.into_iter().map(|rule| rule.plan).collect(),
        };
        serde_json::to_string_pretty(&luggage).map_err(words)
    }

    pub fn unpack_settings(self: &std::sync::Arc<Self>, text: &str) -> AppResult<Settings> {
        let wrong = |why: &str| AppError::new(ErrorCode::Input, why);
        if text.len() > LARGEST {
            return Err(wrong("This file is too large for settings."));
        }
        let luggage: Luggage =
            serde_json::from_str(text).map_err(|_| wrong("This file does not contain settings of ZDownloadDock."))?;
        if luggage.zdownloaddock > FORMAT {
            return Err(wrong("This file was written by a newer version of ZDownloadDock."));
        }
        let categories = luggage
            .categories
            .into_iter()
            .map(|one| Ok((one.id, one.plan.checked()?)))
            .collect::<AppResult<Vec<_>>>()?;
        let rules = luggage.rules.into_iter().map(|plan| Ok(plan.checked()?)).collect::<AppResult<Vec<_>>>()?;
        let current = self.settings()?;
        let mut settings = zdd_store::read_settings(&luggage.settings.to_string())?;
        settings.api = current.api;
        settings.webhooks = current.webhooks;
        settings.relay = current.relay;
        let saved = self.save_settings(settings)?;
        let known = self.order()?;
        let mut names: HashMap<CategoryId, CategoryId> = HashMap::new();
        for (old, plan) in categories {
            let same = known.categories.iter().find(|one| one.plan.name.to_lowercase() == plan.name.to_lowercase());
            let order = self.save_category(same.map(|one| one.id), plan.clone())?;
            let new = order.categories.iter().find(|one| one.plan.name == plan.name).map(|one| one.id);
            if let Some(new) = new {
                names.insert(old, new);
            }
        }
        for mut plan in rules {
            for action in &mut plan.actions {
                if let Action::Category { id } = action {
                    *id = names.get(id).copied().unwrap_or(CategoryId(0));
                }
            }
            if !known.rules.iter().any(|rule| rule.plan == plan) {
                self.save_rule(None, plan)?;
            }
        }
        Ok(saved)
    }
}
