use serde::{Deserialize, Serialize};
use zdd_core::{Mode, Moment, Schedule};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum GateState {
    #[default]
    Open,
    Slow,
    Closed,
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    pub state: GateState,
    pub opens_in_days: Option<u8>,
    pub opens_at: Option<u16>,
}

impl Gate {
    pub(crate) fn read(schedule: &Schedule, now: Moment, skipped: bool) -> (Self, Mode) {
        let mode = schedule.mode(now);
        let state = match mode {
            Mode::Open => return (Self::default(), mode),
            _ if skipped => GateState::Skipped,
            Mode::Slow(_) => GateState::Slow,
            Mode::Closed => GateState::Closed,
        };
        let opening = schedule.next_opening(now);
        let gate = Self {
            state,
            opens_in_days: opening.map(|next| match (next.weekday + 7 - now.weekday) % 7 {
                0 if next.minute <= now.minute => 7,
                days => days,
            }),
            opens_at: opening.map(|next| next.minute),
        };
        (gate, if skipped { Mode::Open } else { mode })
    }
}
