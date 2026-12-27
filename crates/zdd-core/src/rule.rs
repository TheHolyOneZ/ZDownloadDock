use serde::{Deserialize, Serialize};

use crate::file_name::is_name;
use crate::{DownloadId, DownloadKind, FileKind, Options, Priority};

const MOST_WORDS: usize = 200;
const MOST_PARTS: usize = 40;
const LONGEST_NAME: usize = 60;
const LONGEST_TEXT: usize = 1000;
const LONGEST_TAG: usize = 40;
const MOST_TAGS: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(transparent)]
pub struct CategoryId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(transparent)]
pub struct RuleId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Name,
    Folder,
    Category,
    Tags,
    Priority,
    SpeedLimit,
    Connections,
    Network,
    Extract,
    ExtractTo,
    RemoveArchive,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct RuleProblem(pub String);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct CategoryPlan {
    pub name: String,
    pub icon: String,
    pub folder: Option<String>,
    pub endings: Vec<String>,
    pub sites: Vec<String>,
    pub extract: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: CategoryId,
    pub plan: CategoryPlan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum TextMatch {
    Contains,
    Begins,
    Ends,
    Pattern,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "about", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Test {
    Name { how: TextMatch, words: Vec<String> },
    Link { how: TextMatch, words: Vec<String> },
    Ending { endings: Vec<String> },
    Type { kinds: Vec<FileKind> },
    Site { sites: Vec<String> },
    Source { kinds: Vec<DownloadKind> },
    Size { at_least: Option<i64>, at_most: Option<i64> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    pub not: bool,
    pub test: Test,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "does", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Action {
    Folder { path: String },
    Category { id: CategoryId },
    Tags { tags: Vec<String> },
    Rename { to: String },
    Priority { priority: Priority },
    SpeedLimit { limit: i64 },
    Connections { most: u32 },
    Network { key: String },
    Extract { extract: bool },
    ExtractTo { path: String },
    RemoveArchive { remove: bool },
    Pause,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct RulePlan {
    pub name: String,
    pub enabled: bool,
    pub all: bool,
    pub conditions: Vec<Condition>,
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: RuleId,
    pub plan: RulePlan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "what", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Change {
    Folder { from: String, to: String },
    Name { from: String, to: String },
    Category { from: Option<CategoryId>, to: Option<CategoryId> },
    Tags { added: Vec<String>, removed: Vec<String> },
    Priority { from: Priority, to: Priority },
    Options { from: Box<Options>, to: Box<Options> },
    Paused,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: i64,
    pub at: i64,
    pub batch: i64,
    pub download: Option<DownloadId>,
    pub name: String,
    pub because: Vec<String>,
    pub changes: Vec<Change>,
    pub undone_at: Option<i64>,
}

fn problem(text: impl Into<String>) -> RuleProblem {
    RuleProblem(text.into())
}

fn title(text: &str) -> Result<String, RuleProblem> {
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(problem("Give it a name."));
    }
    Ok(text.chars().take(LONGEST_NAME).collect())
}

fn unique(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for one in list {
        if !one.is_empty() && one.len() <= LONGEST_TEXT && clean.len() < MOST_WORDS && !clean.contains(&one) {
            clean.push(one);
        }
    }
    clean
}

fn endings(list: Vec<String>) -> Vec<String> {
    unique(list.into_iter().map(|ending| {
        ending
            .trim()
            .trim_start_matches(['*', '.'])
            .trim_end_matches('.')
            .to_lowercase()
            .replace(char::is_whitespace, "")
    }))
}

fn site(text: &str) -> String {
    let text = text.trim().to_lowercase();
    let text = text.split_once("://").map_or(text.as_str(), |(_, rest)| rest);
    let text = text.split(['/', '?', '#']).next().unwrap_or_default();
    let text = text.rsplit_once('@').map_or(text, |(_, host)| host);
    let text = if text.starts_with('[') { text } else { text.split(':').next().unwrap_or_default() };
    let text = text.trim_start_matches("*.").trim_matches('.');
    text.strip_prefix("www.").unwrap_or(text).to_owned()
}

fn sites(list: Vec<String>) -> Vec<String> {
    unique(list.iter().map(|text| site(text)))
}

pub fn clean_tags(list: Vec<String>) -> Vec<String> {
    let mut clean: Vec<String> = Vec::new();
    for tag in list {
        let tag: String = tag.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST_TAG).collect();
        let known = clean.iter().any(|other| other.to_lowercase() == tag.to_lowercase());
        if !tag.is_empty() && !known && clean.len() < MOST_TAGS {
            clean.push(tag);
        }
    }
    clean
}

fn folder(text: &str) -> Result<String, RuleProblem> {
    let text = text.trim();
    if text.is_empty() {
        return Err(problem("Choose a folder."));
    }
    if text.len() > LONGEST_TEXT || text.contains('\0') {
        return Err(problem("This folder cannot be used."));
    }
    if text.split(['/', '\\']).any(|part| part == "..") {
        return Err(problem("A folder cannot contain “..”."));
    }
    Ok(text.to_owned())
}

impl CategoryPlan {
    pub fn checked(mut self) -> Result<Self, RuleProblem> {
        self.name = title(&self.name)?;
        self.icon = self.icon.chars().filter(char::is_ascii_lowercase).take(20).collect();
        self.folder = match self.folder.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
            Some(text) => Some(folder(text)?),
            None => None,
        };
        self.endings = endings(self.endings);
        self.sites = sites(self.sites);
        Ok(self)
    }
}

impl Test {
    fn checked(self) -> Result<Self, RuleProblem> {
        let some = |list: &[String], what: &str| {
            if list.is_empty() { Err(problem(format!("A condition is missing {what}."))) } else { Ok(()) }
        };
        Ok(match self {
            Self::Name { how, words } => {
                let words = unique(words.into_iter().map(|word| word.trim().to_owned()));
                some(&words, "the text to look for")?;
                Self::Name { how, words }
            }
            Self::Link { how, words } => {
                let words = unique(words.into_iter().map(|word| word.trim().to_owned()));
                some(&words, "the text to look for")?;
                Self::Link { how, words }
            }
            Self::Ending { endings: list } => {
                let endings = endings(list);
                some(&endings, "the file endings")?;
                Self::Ending { endings }
            }
            Self::Site { sites: list } => {
                let sites = sites(list);
                some(&sites, "the website")?;
                Self::Site { sites }
            }
            Self::Type { kinds } if kinds.is_empty() => return Err(problem("A condition is missing the file type.")),
            Self::Source { kinds } if kinds.is_empty() => return Err(problem("A condition is missing the source.")),
            Self::Size { at_least, at_most } => {
                let (at_least, at_most) = (at_least.filter(|size| *size > 0), at_most.filter(|size| *size > 0));
                match (at_least, at_most) {
                    (None, None) => return Err(problem("A condition is missing the size.")),
                    (Some(least), Some(most)) if least > most => {
                        return Err(problem("The smallest size is larger than the largest."));
                    }
                    _ => Self::Size { at_least, at_most },
                }
            }
            other => other,
        })
    }
}

impl Action {
    fn checked(self) -> Result<Self, RuleProblem> {
        Ok(match self {
            Self::Folder { path } => Self::Folder { path: folder(&path)? },
            Self::ExtractTo { path } => Self::ExtractTo { path: folder(&path)? },
            Self::Tags { tags } => {
                let tags = clean_tags(tags);
                if tags.is_empty() {
                    return Err(problem("Write at least one tag."));
                }
                Self::Tags { tags }
            }
            Self::Rename { to } => {
                let to = to.trim().to_owned();
                if to.is_empty() || to.len() > LONGEST_TEXT {
                    return Err(problem("Write the new file name."));
                }
                if !is_name(&to) {
                    return Err(problem("A file name cannot contain / or \\."));
                }
                Self::Rename { to }
            }
            Self::SpeedLimit { limit } if limit <= 0 => return Err(problem("Write a speed limit.")),
            Self::Connections { most } => Self::Connections { most: most.clamp(1, 32) },
            Self::Network { key } if key.is_empty() => return Err(problem("Choose a network.")),
            other => other,
        })
    }

    fn same_kind(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

impl RulePlan {
    pub fn checked(mut self) -> Result<Self, RuleProblem> {
        self.name = title(&self.name)?;
        if self.conditions.is_empty() {
            return Err(problem("Add at least one condition."));
        }
        if self.actions.is_empty() {
            return Err(problem("Add at least one thing to do."));
        }
        if self.conditions.len() > MOST_PARTS || self.actions.len() > MOST_PARTS {
            return Err(problem("This rule has too many parts."));
        }
        let conditions = self.conditions.into_iter();
        self.conditions = conditions
            .map(|condition| Ok(Condition { not: condition.not, test: condition.test.checked()? }))
            .collect::<Result<_, _>>()?;
        self.actions = self.actions.into_iter().map(Action::checked).collect::<Result<_, _>>()?;
        for (index, action) in self.actions.iter().enumerate() {
            if self.actions[..index].iter().any(|other| other.same_kind(action)) {
                return Err(problem("The same action is there twice."));
            }
        }
        Ok(self)
    }
}
