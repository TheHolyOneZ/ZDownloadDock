use serde::{Deserialize, Serialize};

const DAY: u16 = 24 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Outside {
    #[default]
    Pause,
    Slow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub enabled: bool,
    pub days: Vec<u8>,
    pub from: u16,
    pub to: u16,
    pub outside: Outside,
    pub slow_limit: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Open,
    Slow(u64),
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub weekday: u8,
    pub minute: u16,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            enabled: false,
            days: (0..7).collect(),
            from: 23 * 60,
            to: 7 * 60,
            outside: Outside::Pause,
            slow_limit: 1_000_000,
        }
    }
}

impl Schedule {
    pub fn checked(mut self) -> Self {
        self.days.retain(|day| *day < 7);
        self.days.sort_unstable();
        self.days.dedup();
        self.from = self.from.min(DAY - 1);
        self.to = self.to.min(DAY - 1);
        self.slow_limit = self.slow_limit.max(1_000);
        self
    }

    pub fn mode(&self, now: Moment) -> Mode {
        if !self.enabled || self.covers(now) {
            return Mode::Open;
        }
        match self.outside {
            Outside::Pause => Mode::Closed,
            Outside::Slow => Mode::Slow(self.slow_limit.unsigned_abs()),
        }
    }

    pub fn next_opening(&self, now: Moment) -> Option<Moment> {
        (0..=7u8)
            .map(|ahead| (ahead, (now.weekday + ahead) % 7))
            .find(|(ahead, day)| self.days.contains(day) && (*ahead > 0 || self.from > now.minute))
            .map(|(_, weekday)| Moment { weekday, minute: self.from })
    }

    fn covers(&self, now: Moment) -> bool {
        let today = self.days.contains(&now.weekday);
        let yesterday = self.days.contains(&((now.weekday + 6) % 7));
        if self.from < self.to {
            today && (self.from..self.to).contains(&now.minute)
        } else {
            (today && now.minute >= self.from) || (yesterday && now.minute < self.to)
        }
    }
}
