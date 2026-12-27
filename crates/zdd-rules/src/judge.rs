use zdd_core::{Condition, DownloadKind, FileKind, RulePlan, Test, TextMatch};

#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub name: &'a str,
    pub link: &'a str,
    pub site: &'a str,
    pub source: DownloadKind,
    pub size: Option<i64>,
    pub certain: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    Unknown,
}

impl Answer {
    fn from(fits: bool) -> Self {
        if fits { Self::Yes } else { Self::No }
    }

    fn not(self) -> Self {
        match self {
            Self::Yes => Self::No,
            Self::No => Self::Yes,
            Self::Unknown => Self::Unknown,
        }
    }
}

pub fn judge(rule: &RulePlan, facts: &Facts<'_>) -> Answer {
    let mut open = false;
    for condition in &rule.conditions {
        match (ask(condition, facts), rule.all) {
            (Answer::Unknown, _) => open = true,
            (Answer::No, true) => return Answer::No,
            (Answer::Yes, false) => return Answer::Yes,
            _ => {}
        }
    }
    if open { Answer::Unknown } else { Answer::from(rule.all && !rule.conditions.is_empty()) }
}

fn ask(condition: &Condition, facts: &Facts<'_>) -> Answer {
    let answer = match &condition.test {
        Test::Name { how, words } => about_name(facts, words.iter().any(|word| text_fits(*how, facts.name, word))),
        Test::Link { how, words } => Answer::from(words.iter().any(|word| text_fits(*how, facts.link, word))),
        Test::Ending { endings } => about_name(facts, ending_fits(endings, facts.name)),
        Test::Type { kinds } => about_name(facts, kinds.contains(&FileKind::of(facts.name))),
        Test::Site { sites } => Answer::from(site_fits(sites, facts.site)),
        Test::Source { kinds } => Answer::from(kinds.contains(&facts.source)),
        Test::Size { at_least, at_most } => match facts.size {
            Some(size) => {
                Answer::from(at_least.is_none_or(|least| size >= least) && at_most.is_none_or(|most| size <= most))
            }
            None => Answer::Unknown,
        },
    };
    if condition.not { answer.not() } else { answer }
}

fn about_name(facts: &Facts<'_>, fits: bool) -> Answer {
    if fits || facts.certain { Answer::from(fits) } else { Answer::Unknown }
}

pub(crate) fn ending_fits(endings: &[String], name: &str) -> bool {
    let name = name.to_lowercase();
    endings.iter().any(|ending| {
        name.strip_suffix(ending.as_str()).and_then(|stem| stem.strip_suffix('.')).is_some_and(|stem| !stem.is_empty())
    })
}

pub(crate) fn site_fits(sites: &[String], site: &str) -> bool {
    let site = site.to_lowercase();
    let site = site.strip_prefix("www.").unwrap_or(&site);
    sites.iter().any(|wanted| {
        site.strip_suffix(wanted.as_str()).is_some_and(|before| before.is_empty() || before.ends_with('.'))
    })
}

fn text_fits(how: TextMatch, text: &str, wanted: &str) -> bool {
    let (text, wanted) = (text.to_lowercase(), wanted.to_lowercase());
    match how {
        TextMatch::Contains => text.contains(&wanted),
        TextMatch::Begins => text.starts_with(&wanted),
        TextMatch::Ends => text.ends_with(&wanted),
        TextMatch::Pattern => pattern_fits(&wanted, &text),
    }
}

fn pattern_fits(pattern: &str, text: &str) -> bool {
    let (pattern, text): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut at, mut from) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while from < text.len() {
        match pattern.get(at) {
            Some('*') => {
                star = Some((at + 1, from));
                at += 1;
            }
            Some(sign) if *sign == '?' || *sign == text[from] => {
                at += 1;
                from += 1;
            }
            _ => match star {
                Some((after, begun)) => {
                    star = Some((after, begun + 1));
                    at = after;
                    from = begun + 1;
                }
                None => return false,
            },
        }
    }
    pattern[at..].iter().all(|sign| *sign == '*')
}
