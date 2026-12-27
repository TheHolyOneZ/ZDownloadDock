use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use url::Url;
use zdd_core::file_name::component;
use zdd_core::{
    Action, Activity, Category, CategoryId, CategoryPlan, Change, Download, DownloadId, DownloadKind, Field, Header,
    Options, Priority, Rule, RuleId, RulePlan, Status, StreamWish, clean_tags,
};
use zdd_http::{TransferError, part_path};
use zdd_rules::{Date, Decision, Facts, Words, decide, fill_folder, fill_name, unknown_word};
use zdd_store::{Arrangement, NewActivity, NewDownload, Store, StoreError};

use crate::access::blocking;
use crate::engine::{AppEvent, Engine, Wish};
use crate::links::Rejected;
use crate::mover::move_into;
use crate::{AppError, AppResult, ErrorCode};

const ACTIVITY_SHOWN: u32 = 1000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", default)]
pub struct Wishes {
    pub folder: Option<String>,
    pub category: Option<CategoryId>,
    pub tags: Vec<String>,
    pub paused: bool,
    pub headers: Vec<Header>,
    pub name: Option<String>,
    pub stream: Option<StreamWish>,
    #[serde(skip)]
    pub start_at: Option<i64>,
    #[serde(skip)]
    pub known: Option<(String, Option<i64>)>,
    #[serde(skip)]
    pub ask: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub categories: Vec<Category>,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "which", rename_all = "snake_case")]
pub enum WhichRules {
    All,
    One { id: RuleId },
    Draft { plan: Box<RulePlan> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub download: DownloadId,
    pub name: String,
    pub because: Vec<String>,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Sorted {
    pub batch: Option<i64>,
    pub done: u32,
    pub problems: Vec<Rejected>,
}

pub(crate) struct Subject<'a> {
    pub(crate) name: &'a str,
    pub(crate) link: &'a str,
    pub(crate) source: DownloadKind,
    pub(crate) size: Option<i64>,
    pub(crate) certain: bool,
}

pub(crate) struct Placed {
    pub(crate) directory: String,
    pub(crate) name: String,
    pub(crate) connections: Option<u32>,
}

pub(crate) struct Sorting {
    order: Order,
    base: PathBuf,
    date: Date,
}

struct Step {
    id: DownloadId,
    before: Arrangement,
    after: Arrangement,
    because: Vec<String>,
}

fn site_of(link: &str) -> String {
    let site = Url::parse(link).ok().and_then(|url| url.host_str().map(str::to_lowercase)).unwrap_or_default();
    site.strip_prefix("www.").map(ToOwned::to_owned).unwrap_or(site)
}

fn today(now: i64) -> Date {
    let zoned =
        jiff::Timestamp::from_millisecond(now).unwrap_or_default().to_zoned_datetime(jiff::tz::TimeZone::system());
    Date { year: zoned.year(), month: zoned.month(), day: zoned.day() }
}

fn problem(name: &str, reason: impl Into<String>) -> Rejected {
    Rejected { text: name.to_owned(), reason: reason.into() }
}

impl Sorting {
    fn words<'a>(&'a self, name: &'a str, site: &'a str, category: Option<CategoryId>) -> Words<'a> {
        let known = self.order.categories.iter().find(|known| Some(known.id) == category);
        Words { name, site, category: known.map(|known| known.plan.name.as_str()), date: self.date }
    }

    fn plain(&self, now: &Arrangement, by_hand: &[Field]) -> Arrangement {
        let mine = |field: Field| by_hand.contains(&field);
        let mut plain = now.clone();
        if !mine(Field::Folder) {
            plain.directory = self.base.to_string_lossy().into_owned();
        }
        if !mine(Field::Category) {
            plain.category = None;
        }
        if !mine(Field::Tags) {
            plain.tags = Vec::new();
        }
        if !mine(Field::Priority) {
            plain.priority = Priority::Normal;
        }
        let own = &mut plain.options;
        for (field, clear) in [
            (Field::SpeedLimit, (|own: &mut Options| own.speed_limit = None) as fn(&mut Options)),
            (Field::Connections, |own| own.connections = None),
            (Field::Network, |own| own.network = None),
            (Field::Extract, |own| own.extract = None),
            (Field::ExtractTo, |own| own.extract_to = None),
            (Field::RemoveArchive, |own| own.remove_archive = None),
        ] {
            if !mine(field) {
                clear(own);
            }
        }
        plain
    }

    fn arrange(
        &self,
        rules: &[Rule],
        subject: &Subject<'_>,
        now: &Arrangement,
        by_hand: &[Field],
    ) -> (Arrangement, Decision) {
        let site = site_of(subject.link);
        let facts = Facts {
            name: subject.name,
            link: subject.link,
            site: &site,
            source: subject.source,
            size: subject.size,
            certain: subject.certain,
        };
        let mine = |field: Field| by_hand.contains(&field);
        let chosen = now.category.filter(|_| mine(Field::Category));
        let decision = decide(rules, &self.order.categories, &facts, chosen);
        let mut next = now.clone();
        if !mine(Field::Category) {
            next.category = decision.category.or(next.category);
        }
        let words = self.words(subject.name, &site, next.category);
        let folder = |path: &String| fill_folder(path, &words, &self.base).to_string_lossy().into_owned();
        if let Some(path) = decision.folder.as_ref().filter(|_| !mine(Field::Folder)) {
            next.directory = folder(path);
        }
        if let Some(to) =
            decision.rename.as_ref().filter(|_| !mine(Field::Name) && subject.source != DownloadKind::Torrent)
        {
            next.name = fill_name(to, &words);
        }
        next.tags = clean_tags(next.tags.into_iter().chain(decision.tags.clone()).collect());
        if let Some(priority) = decision.priority.filter(|_| !mine(Field::Priority)) {
            next.priority = priority;
        }
        let own = &mut next.options;
        if !mine(Field::SpeedLimit) {
            own.speed_limit = decision.speed_limit.or(own.speed_limit);
        }
        if !mine(Field::Connections) {
            own.connections = decision.connections.or(own.connections);
        }
        if !mine(Field::Network) {
            own.network = decision.network.clone().or_else(|| own.network.take());
        }
        if !mine(Field::Extract) {
            own.extract = decision.extract.or(own.extract);
        }
        if !mine(Field::ExtractTo) {
            own.extract_to = decision.extract_to.as_ref().map(folder).or_else(|| own.extract_to.take());
        }
        if !mine(Field::RemoveArchive) {
            own.remove_archive = decision.remove_archive.or(own.remove_archive);
        }
        (next, decision)
    }

    pub(crate) fn plan_new(&self, subject: &Subject<'_>, wishes: &Wishes, now: i64) -> NewDownload {
        let mut by_hand = Vec::new();
        let mut start = Arrangement {
            name: subject.name.to_owned(),
            directory: self.base.to_string_lossy().into_owned(),
            category: None,
            tags: Vec::new(),
            priority: Priority::Normal,
            options: Options {
                headers: if matches!(subject.source, DownloadKind::Http | DownloadKind::Stream) {
                    wishes.headers.clone()
                } else {
                    Vec::new()
                },
                ..Options::default()
            },
        };
        if let Some(folder) = &wishes.folder {
            start.directory.clone_from(folder);
            by_hand.push(Field::Folder);
        }
        if let Some(category) = wishes.category {
            start.category = Some(category);
            by_hand.push(Field::Category);
        }
        if wishes.name.is_some() {
            by_hand.push(Field::Name);
        }
        let tags = clean_tags(wishes.tags.clone());
        if !tags.is_empty() {
            start.tags = tags;
            by_hand.push(Field::Tags);
        }
        let (mut planned, decision) = self.arrange(&self.order.rules, subject, &start, &by_hand);
        let asks = wishes.ask && wishes.folder.is_none();
        planned.options.ask_place = asks.then_some(true);
        if subject.source == DownloadKind::Stream {
            planned.options.stream = wishes.stream.clone();
        }
        NewDownload {
            kind: subject.source,
            url: subject.link.to_owned(),
            name: subject.name.to_owned(),
            directory: planned.directory,
            priority: planned.priority,
            options: planned.options,
            category: planned.category,
            tags: planned.tags,
            by_hand,
            paused: asks || wishes.paused || (decision.pause && !decision.open),
            start_at: wishes.start_at,
            created_at: now,
        }
    }
}

fn differences(before: &Arrangement, after: &Arrangement) -> Vec<Change> {
    let mut changes = Vec::new();
    if before.directory != after.directory {
        changes.push(Change::Folder { from: before.directory.clone(), to: after.directory.clone() });
    }
    if before.name != after.name {
        changes.push(Change::Name { from: before.name.clone(), to: after.name.clone() });
    }
    if before.category != after.category {
        changes.push(Change::Category { from: before.category, to: after.category });
    }
    let missing = |from: &[String], to: &[String]| -> Vec<String> {
        from.iter().filter(|tag| !to.contains(tag)).cloned().collect()
    };
    let (added, removed) = (missing(&after.tags, &before.tags), missing(&before.tags, &after.tags));
    if !added.is_empty() || !removed.is_empty() {
        changes.push(Change::Tags { added, removed });
    }
    if before.priority != after.priority {
        changes.push(Change::Priority { from: before.priority, to: after.priority });
    }
    if before.options != after.options {
        changes.push(Change::Options { from: Box::new(before.options.clone()), to: Box::new(after.options.clone()) });
    }
    changes
}

fn check_words(plan: &RulePlan) -> AppResult<()> {
    for action in &plan.actions {
        let (Action::Folder { path: text } | Action::ExtractTo { path: text } | Action::Rename { to: text }) = action
        else {
            continue;
        };
        no_unknown_word(text)?;
    }
    Ok(())
}

fn no_unknown_word(text: &str) -> AppResult<()> {
    match unknown_word(text) {
        Some(word) => {
            Err(AppError::new(ErrorCode::Input, format!("“{{{word}}}” is not a word that can be filled in.")))
        }
        None => Ok(()),
    }
}

impl From<zdd_core::RuleProblem> for AppError {
    fn from(problem: zdd_core::RuleProblem) -> Self {
        Self::new(ErrorCode::Input, problem.0)
    }
}

impl Engine {
    pub fn order(&self) -> AppResult<Order> {
        let store = self.store();
        Ok(Order { categories: store.categories()?, rules: store.rules()? })
    }

    fn tell_order(&self) -> AppResult<Order> {
        let order = self.order()?;
        self.emit(AppEvent::Order { order: order.clone() });
        Ok(order)
    }

    pub fn save_category(&self, id: Option<CategoryId>, plan: CategoryPlan) -> AppResult<Order> {
        let plan = plan.checked()?;
        if let Some(folder) = &plan.folder {
            no_unknown_word(folder)?;
        }
        let same =
            |known: &Category| Some(known.id) != id && known.plan.name.to_lowercase() == plan.name.to_lowercase();
        if self.store().categories()?.iter().any(same) {
            return Err(AppError::new(ErrorCode::Input, format!("There already is a category “{}”.", plan.name)));
        }
        self.store().save_category(id, &plan)?;
        self.tell_order()
    }

    pub fn remove_category(&self, id: CategoryId) -> AppResult<Order> {
        let changed = {
            let mut store = self.store();
            let mine: Vec<DownloadId> =
                store.list()?.iter().filter(|download| download.category == Some(id)).map(|one| one.id).collect();
            store.remove_category(id)?;
            mine.iter().map(|id| store.get(*id)).collect::<Result<Vec<_>, _>>()?
        };
        self.changed(changed);
        self.tell_order()
    }

    pub fn order_categories(&self, ids: &[CategoryId]) -> AppResult<Order> {
        self.store().order_categories(ids)?;
        self.tell_order()
    }

    pub fn save_rule(&self, id: Option<RuleId>, plan: RulePlan) -> AppResult<Order> {
        let plan = plan.checked()?;
        check_words(&plan)?;
        self.store().save_rule(id, &plan)?;
        self.tell_order()
    }

    pub fn remove_rule(&self, id: RuleId) -> AppResult<Order> {
        self.store().remove_rule(id)?;
        self.tell_order()
    }

    pub fn order_rules(&self, ids: &[RuleId]) -> AppResult<Order> {
        self.store().order_rules(ids)?;
        self.tell_order()
    }

    pub(crate) fn sorting(&self, store: &Store) -> AppResult<Sorting> {
        Ok(Sorting {
            order: Order { categories: store.categories()?, rules: store.rules()? },
            base: self.folder(&store.settings()?),
            date: today(self.clock.now()),
        })
    }

    pub(crate) fn check_wishes(&self, wishes: &Wishes) -> AppResult<Wishes> {
        let mut wishes = wishes.clone();
        wishes.folder = wishes.folder.map(|path| path.trim().to_owned()).filter(|path| !path.is_empty());
        if wishes.folder.as_deref().is_some_and(|folder| !Path::new(folder).is_absolute()) {
            return Err(AppError::new(ErrorCode::Input, "Choose a folder with its full path."));
        }
        let headers = Options { headers: wishes.headers, ..Options::default() };
        wishes.headers =
            headers.checked().map_err(|problem| AppError::new(ErrorCode::Input, problem.to_string()))?.headers;
        Ok(wishes)
    }

    fn twin(&self, store: &Store, id: DownloadId, name: &str, size: Option<i64>) -> Result<Option<String>, StoreError> {
        let Some(size) = size.filter(|size| *size > 0) else { return Ok(None) };
        if !store.settings()?.ask_twice || store.options(id)?.again == Some(true) {
            return Ok(None);
        }
        let known = store.same_file(id, name, size)?;
        Ok(known.into_iter().find_map(|other| {
            let path = Path::new(&other.directory).join(&other.name);
            match other.status {
                Status::Completed => path.exists().then(|| path.to_string_lossy().into_owned()),
                Status::Connecting | Status::Active | Status::Verifying => Some(other.name),
                _ => None,
            }
        }))
    }

    pub(crate) fn place(&self, id: DownloadId, name: &str, size: Option<i64>) -> Result<Placed, TransferError> {
        let inside = |error: AppError| TransferError::Ledger(error.message);
        self.place_inner(id, name, size).map_err(inside)?
    }

    fn place_inner(&self, id: DownloadId, name: &str, size: Option<i64>) -> AppResult<Result<Placed, TransferError>> {
        let (download, entries, pause, network) = {
            let mut store = self.store();
            let download = store.get(id)?;
            if store.is_placed(id)? {
                let connections = store.options(id)?.connections;
                return Ok(Ok(Placed { directory: download.directory, name: download.name, connections }));
            }
            if download.kind != DownloadKind::Torrent
                && let Some(twin) = self.twin(&store, id, name, size)?
            {
                store.rename(id, name)?;
                return Ok(Err(TransferError::Twin(twin)));
            }
            let sorting = self.sorting(&store)?;
            let by_hand = store.by_hand(id)?;
            let known = store.arrangement(id)?;
            let name = if by_hand.contains(&Field::Name) { known.name.clone() } else { name.to_owned() };
            let name = name.as_str();
            let now = Arrangement { name: name.to_owned(), ..known };
            let before = sorting.plain(&now, &by_hand);
            let subject = Subject { name, link: &download.url, source: download.kind, size, certain: true };
            let (after, decision) = sorting.arrange(&sorting.order.rules, &subject, &before, &by_hand);
            let changes = differences(&before, &after);
            let download = store.arrange(&[(id, after.clone())])?.remove(0);
            store.note_placed(id, size)?;
            let mut changes = changes;
            if decision.pause {
                changes.push(Change::Paused);
            }
            let entries = if changes.is_empty() || decision.because.is_empty() {
                Vec::new()
            } else {
                let at = self.clock.now();
                store.add_activity(&[NewActivity {
                    at,
                    download: id,
                    name: after.name.clone(),
                    because: decision.because,
                    changes,
                }])?
            };
            (download, entries, decision.pause, now.options.network != after.options.network)
        };
        let options = self.store().options(id)?;
        self.limit_running(id, &options);
        let placed = Placed {
            directory: download.directory.clone(),
            name: download.name.clone(),
            connections: options.connections,
        };
        self.changed(vec![download]);
        self.tell_activity(entries);
        if pause {
            self.ask_to_stop(id, Wish::Pause);
        } else if network {
            self.ask_to_stop(id, Wish::Wait);
        }
        Ok(Ok(placed))
    }

    fn tell_activity(&self, entries: Vec<Activity>) {
        if !entries.is_empty() {
            self.emit(AppEvent::Activity { entries });
        }
    }

    pub fn activity(&self) -> AppResult<Vec<Activity>> {
        Ok(self.store().activity(ACTIVITY_SHOWN)?)
    }

    pub fn clear_activity(&self) -> AppResult<()> {
        Ok(self.store().clear_activity()?)
    }

    fn step_for(
        &self,
        store: &Store,
        sorting: &Sorting,
        rules: &[Rule],
        download: &Download,
    ) -> AppResult<Option<Step>> {
        let by_hand = store.by_hand(download.id)?;
        let before = store.arrangement(download.id)?;
        let subject = Subject {
            name: &download.name,
            link: &download.url,
            source: download.kind,
            size: download.total_bytes,
            certain: download.status == Status::Completed || store.is_placed(download.id)?,
        };
        let (mut after, decision) = sorting.arrange(rules, &subject, &before, &by_hand);
        if download.status == Status::Completed {
            after.options.clone_from(&before.options);
            after.priority = before.priority;
        }
        if !self.can_move(download) {
            after.directory.clone_from(&before.directory);
            after.name.clone_from(&before.name);
        }
        let step = Step { id: download.id, before, after, because: decision.because };
        Ok(Some(step).filter(|step| !step.because.is_empty() && step.before != step.after))
    }

    fn can_move(&self, download: &Download) -> bool {
        self.wish_of(download.id).is_none()
            && !(download.kind == DownloadKind::Torrent && download.status != Status::Completed)
    }

    fn steps(&self, which: &WhichRules, ids: Option<&[DownloadId]>) -> AppResult<Vec<Step>> {
        let store = self.store();
        let mut sorting = self.sorting(&store)?;
        let all = std::mem::take(&mut sorting.order.rules);
        let rules: Vec<Rule> = match which {
            WhichRules::All => all,
            WhichRules::One { id } => all.into_iter().filter(|rule| rule.id == *id).collect(),
            WhichRules::Draft { plan } => {
                let plan = (**plan).clone().checked()?;
                check_words(&plan)?;
                vec![Rule { id: RuleId(0), plan }]
            }
        };
        let rules: Vec<Rule> = rules
            .into_iter()
            .map(|mut rule| {
                rule.plan.enabled |= *which != WhichRules::All;
                rule
            })
            .collect();
        if *which != WhichRules::All {
            for category in &mut sorting.order.categories {
                category.plan.endings.clear();
                category.plan.sites.clear();
            }
        }
        let mut steps = Vec::new();
        for download in store.list()?.iter().filter(|one| ids.is_none_or(|ids| ids.contains(&one.id))) {
            steps.extend(self.step_for(&store, &sorting, &rules, download)?);
        }
        Ok(steps)
    }

    pub fn try_rules(&self, which: &WhichRules, ids: Option<&[DownloadId]>) -> AppResult<Vec<Proposal>> {
        let steps = self.steps(which, ids)?.into_iter();
        Ok(steps
            .map(|step| Proposal {
                download: step.id,
                name: step.before.name.clone(),
                changes: differences(&step.before, &step.after),
                because: step.because,
            })
            .collect())
    }

    pub async fn run_rules(self: &Arc<Self>, which: WhichRules, ids: Option<Vec<DownloadId>>) -> AppResult<Sorted> {
        let engine = Arc::clone(self);
        blocking(move || {
            let steps = engine.steps(&which, ids.as_deref())?;
            engine.follow(steps)
        })
        .await
    }

    fn follow(&self, steps: Vec<Step>) -> AppResult<Sorted> {
        let mut sorted = Sorted::default();
        let mut entries = Vec::new();
        let mut changed = Vec::new();
        for mut step in steps {
            let place = |of: &Arrangement| (of.directory.clone(), of.name.clone());
            if place(&step.before) != place(&step.after) {
                match self.carry(&step) {
                    Ok(name) => step.after.name = name,
                    Err(error) => {
                        sorted.problems.push(problem(&step.before.name, error.message));
                        continue;
                    }
                }
            }
            let mut store = self.store();
            changed.extend(store.arrange(&[(step.id, step.after.clone())])?);
            drop(store);
            self.limit_running(step.id, &step.after.options);
            sorted.done += 1;
            entries.push(NewActivity {
                at: self.clock.now(),
                download: step.id,
                name: step.after.name.clone(),
                changes: differences(&step.before, &step.after),
                because: step.because,
            });
        }
        if !entries.is_empty() {
            let entries = self.store().add_activity(&entries)?;
            sorted.batch = entries.first().map(|entry| entry.batch);
            self.tell_activity(entries);
        }
        self.changed(changed);
        self.wake.notify_one();
        Ok(sorted)
    }

    fn carry(&self, step: &Step) -> AppResult<String> {
        let refuse = |text: String| AppError::new(ErrorCode::NotPossibleNow, text);
        let download = self.store().get(step.id)?;
        if !self.can_move(&download) {
            return Err(refuse("It is in use right now. Pause it first.".into()));
        }
        let (from, to) = (Path::new(&step.before.directory), Path::new(&step.after.directory));
        let failed =
            |error: std::io::Error| AppError::new(ErrorCode::Folder, format!("It could not be moved: {error}"));
        if download.status == Status::Completed {
            let source = from.join(&step.before.name);
            if !source.exists() {
                return Err(AppError::new(ErrorCode::NotFound, "The file is no longer in its folder."));
            }
            let moved = move_into(&source, to, &step.after.name).map_err(failed)?;
            return Ok(moved.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default());
        }
        let tag = step.id.to_string();
        let part = part_path(from, &step.before.name, &tag);
        if part.exists() {
            let next = part_path(to, &step.after.name, &tag);
            let name = next.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            move_into(&part, to, &name).map_err(failed)?;
        }
        Ok(step.after.name.clone())
    }

    fn by_user(&self, ids: &[DownloadId], fields: &[Field], change: impl Fn(&mut Arrangement)) -> AppResult<Vec<Step>> {
        let mut store = self.store();
        let mut steps = Vec::new();
        for id in ids {
            let before = store.arrangement(*id)?;
            let mut after = before.clone();
            change(&mut after);
            store.note_by_hand(*id, fields)?;
            if before != after {
                steps.push(Step { id: *id, before, after, because: Vec::new() });
            }
        }
        Ok(steps)
    }

    pub fn set_category(&self, ids: &[DownloadId], category: Option<CategoryId>) -> AppResult<Sorted> {
        let mut steps = self.by_user(ids, &[Field::Category], |one| one.category = category)?;
        {
            let store = self.store();
            let sorting = self.sorting(&store)?;
            let plan = sorting.order.categories.iter().find(|known| Some(known.id) == category);
            let folder = plan.and_then(|known| known.plan.folder.clone());
            for step in &mut steps {
                let download = store.get(step.id)?;
                let fresh = !store.is_placed(step.id)? && download.status != Status::Completed;
                if fresh && !store.by_hand(step.id)?.contains(&Field::Folder) {
                    let site = site_of(&download.url);
                    let words = sorting.words(&download.name, &site, category);
                    let path = folder.as_deref().map(|folder| fill_folder(folder, &words, &sorting.base));
                    step.after.directory = path.unwrap_or_else(|| sorting.base.clone()).to_string_lossy().into_owned();
                }
            }
        }
        self.follow(steps)
    }

    pub fn place_downloads(
        &self,
        ids: &[DownloadId],
        folder: Option<&str>,
        category: Option<CategoryId>,
    ) -> AppResult<()> {
        if folder.is_some_and(|folder| !Path::new(folder).is_absolute()) {
            return Err(AppError::new(ErrorCode::Input, "Choose a folder with its full path."));
        }
        if category.is_some() {
            self.set_category(ids, category)?;
        }
        if let Some(folder) = folder {
            let steps = self.by_user(ids, &[Field::Folder], |one| folder.clone_into(&mut one.directory))?;
            self.follow(steps)?;
        }
        self.resume(ids)
    }

    pub fn change_tags(&self, ids: &[DownloadId], add: Vec<String>, remove: &[String]) -> AppResult<Sorted> {
        let add = clean_tags(add);
        let steps = self.by_user(ids, &[Field::Tags], |one| {
            let mut tags: Vec<String> = one.tags.iter().filter(|tag| !remove.contains(tag)).cloned().collect();
            tags.extend(add.iter().cloned());
            one.tags = clean_tags(tags);
        })?;
        self.follow(steps)
    }

    pub async fn move_files(self: &Arc<Self>, ids: Vec<DownloadId>, folder: String) -> AppResult<Sorted> {
        if !Path::new(&folder).is_absolute() {
            return Err(AppError::new(ErrorCode::Input, "Choose a folder with its full path."));
        }
        let engine = Arc::clone(self);
        blocking(move || {
            let steps = engine.by_user(&ids, &[Field::Folder], |one| one.directory.clone_from(&folder))?;
            engine.follow(steps)
        })
        .await
    }

    pub async fn move_to_category(self: &Arc<Self>, ids: Vec<DownloadId>) -> AppResult<Sorted> {
        let engine = Arc::clone(self);
        blocking(move || {
            let mut steps = Vec::new();
            {
                let store = engine.store();
                let sorting = engine.sorting(&store)?;
                for id in ids {
                    let download = store.get(id)?;
                    let before = store.arrangement(id)?;
                    let plan = sorting.order.categories.iter().find(|known| Some(known.id) == download.category);
                    let Some(folder) = plan.and_then(|known| known.plan.folder.clone()) else { continue };
                    let site = site_of(&download.url);
                    let words = sorting.words(&download.name, &site, download.category);
                    let mut after = before.clone();
                    after.directory = fill_folder(&folder, &words, &sorting.base).to_string_lossy().into_owned();
                    if before != after {
                        steps.push(Step { id, before, after, because: Vec::new() });
                    }
                }
            }
            engine.follow(steps)
        })
        .await
    }

    pub async fn rename_file(self: &Arc<Self>, id: DownloadId, name: String) -> AppResult<Sorted> {
        let clean = component(name.trim());
        if name.trim().is_empty() || clean != name.trim() {
            return Err(AppError::new(ErrorCode::Input, "This name cannot be used for a file."));
        }
        let engine = Arc::clone(self);
        blocking(move || {
            if engine.store().get(id)?.kind == DownloadKind::Torrent {
                return Err(AppError::new(ErrorCode::NotPossibleNow, "Files of a torrent keep their names."));
            }
            let steps = engine.by_user(&[id], &[Field::Name], |one| one.name.clone_from(&clean))?;
            engine.follow(steps)
        })
        .await
    }

    pub async fn undo(self: &Arc<Self>, batch: i64) -> AppResult<Sorted> {
        let engine = Arc::clone(self);
        blocking(move || engine.take_back(batch)).await
    }

    fn take_back(&self, batch: i64) -> AppResult<Sorted> {
        let entries = self.store().activity_in(batch)?;
        let mut sorted = Sorted::default();
        let mut changed = Vec::new();
        for entry in entries {
            match self.take_back_one(&entry) {
                Ok(download) => {
                    self.store().activity_undone(entry.id, self.clock.now())?;
                    changed.push(download);
                    sorted.done += 1;
                }
                Err(error) => sorted.problems.push(problem(&entry.name, error.message)),
            }
        }
        self.changed(changed);
        if sorted.done > 0 {
            self.emit(AppEvent::ActivityUndone { batch });
        }
        self.wake.notify_one();
        Ok(sorted)
    }

    fn take_back_one(&self, entry: &Activity) -> AppResult<Download> {
        let gone = || AppError::new(ErrorCode::NotFound, "It is no longer in the list.");
        let later = || AppError::new(ErrorCode::NotPossibleNow, "It was changed again afterwards.");
        let id = entry.download.ok_or_else(gone)?;
        let before = {
            let store = self.store();
            if store.is_hidden(id)? {
                return Err(gone());
            }
            store.arrangement(id)?
        };
        let mut after = before.clone();
        for change in &entry.changes {
            match change {
                Change::Folder { from, to } => {
                    if before.directory != *to {
                        return Err(later());
                    }
                    after.directory.clone_from(from);
                }
                Change::Name { from, to } => {
                    if before.name != *to && !entry.changes.iter().any(|other| matches!(other, Change::Folder { .. })) {
                        return Err(later());
                    }
                    after.name.clone_from(from);
                }
                Change::Category { from, to } if before.category == *to => {
                    let known = self.store().categories()?;
                    after.category = from.filter(|id| known.iter().any(|category| category.id == *id));
                }
                Change::Priority { from, to } if before.priority == *to => after.priority = *from,
                Change::Options { from, to } if before.options == **to => after.options = (**from).clone(),
                Change::Tags { added, removed } => {
                    let kept = after.tags.iter().filter(|tag| !added.contains(tag)).cloned();
                    after.tags = clean_tags(kept.chain(removed.iter().cloned()).collect());
                }
                Change::Category { .. } | Change::Priority { .. } | Change::Options { .. } | Change::Paused => {}
            }
        }
        if before.directory != after.directory || before.name != after.name {
            let step = Step { id, before: before.clone(), after: after.clone(), because: Vec::new() };
            after.name = self.carry(&step)?;
        }
        let mut store = self.store();
        store.note_by_hand(id, &[Field::Folder, Field::Name, Field::Category, Field::Tags, Field::Priority])?;
        let mut changed = store.arrange(&[(id, after)])?;
        Ok(changed.remove(0))
    }
}
