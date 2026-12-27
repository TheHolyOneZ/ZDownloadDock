use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;
use zdd_core::ByteRange;

use crate::relay::FIRST_PIECE;

const PACE_WINDOW: Duration = Duration::from_millis(400);
const SILENT_AFTER: Duration = Duration::from_millis(2500);
const FIRST_BYTE_WITHIN: Duration = Duration::from_secs(8);
const FIRST_BYTE_AT_THE_END: Duration = Duration::from_secs(3);
const WORTH_SAVING: f64 = 1.5;
const SMALLEST_RESCUE: u64 = 64 * 1024;
const FAR_FASTER: f64 = 8.0;
const PIECE_SECONDS: f64 = 3.0;

#[derive(Debug, Clone, Copy)]
struct Slot {
    owner: usize,
    at: u64,
    end: u64,
    since: Instant,
    heard: Instant,
    bytes: u64,
    rate: f64,
    started: bool,
    held: bool,
    rescued: bool,
}

impl Slot {
    fn add(&mut self, bytes: u64, now: Instant) {
        self.started = true;
        self.held = false;
        self.heard = now;
        self.bytes = self.bytes.saturating_add(bytes);
        let elapsed = now.duration_since(self.since);
        if elapsed >= PACE_WINDOW {
            let seen = self.bytes as f64 / elapsed.as_secs_f64();
            self.rate = if self.rate == 0.0 { seen } else { (self.rate + seen) / 2.0 };
            self.since = now;
            self.bytes = 0;
        }
    }

    fn left(&self) -> u64 {
        self.end - self.at
    }

    fn is_stuck(&self, now: Instant) -> bool {
        let silence = now.duration_since(self.heard);
        if self.held {
            false
        } else if self.started {
            silence >= SILENT_AFTER
        } else {
            !self.rescued && silence >= FIRST_BYTE_WITHIN
        }
    }

    fn rate(&self, now: Instant) -> f64 {
        let elapsed = now.duration_since(self.since);
        if self.held || !self.started || elapsed < SILENT_AFTER {
            return self.rate;
        }
        self.rate.min(self.bytes as f64 / elapsed.as_secs_f64())
    }
}

#[derive(Debug, Default)]
pub(crate) struct Board {
    gaps: VecDeque<ByteRange>,
    slots: Vec<Slot>,
    span: Option<u64>,
}

impl Board {
    pub(crate) fn new(gaps: Vec<ByteRange>) -> Self {
        Self { gaps: gaps.into(), slots: Vec::new(), span: None }
    }

    pub(crate) fn in_order(gaps: Vec<ByteRange>, span: u64) -> Self {
        Self { span: Some(span), ..Self::new(gaps) }
    }

    pub(crate) fn lowest(&self) -> u64 {
        let open = self.slots.iter().filter(|slot| slot.left() > 0).map(|slot| slot.at);
        open.chain(self.gaps.iter().map(|gap| gap.start)).min().unwrap_or(0)
    }

    fn next_gap(&self, expected: f64) -> Option<(usize, u64)> {
        let (index, gap) = self.gaps.iter().enumerate().min_by_key(|(_, gap)| gap.start)?;
        let Some(span) = self.span else { return Some((0, self.gaps.front()?.end)) };
        let piece = ((expected * PIECE_SECONDS) as u64).clamp(FIRST_PIECE, (span / 8).max(FIRST_PIECE));
        let end = gap.end.min(gap.start.saturating_add(piece));
        (end - self.lowest() <= span).then_some((index, end))
    }

    fn take_gap(&mut self, expected: f64) -> Option<ByteRange> {
        let (index, end) = self.next_gap(expected)?;
        let gap = self.gaps.remove(index)?;
        self.gaps.extend(ByteRange::new(end, gap.end));
        ByteRange::new(gap.start, end)
    }

    pub(crate) fn claim(&mut self, owner: usize, smallest: u64, expected: f64) -> Option<ByteRange> {
        debug_assert!(self.slots.iter().all(|slot| slot.owner != owner));
        let now = Instant::now();
        let (range, rescued) = match self.take_gap(expected) {
            Some(gap) => (gap, false),
            None => {
                let (index, from) = self.best_split(smallest, expected, now)?;
                let slot = &mut self.slots[index];
                let given = ByteRange::new(from, slot.end)?;
                slot.end = from;
                (given, slot.left() == 0 && !slot.started)
            }
        };
        self.slots.push(Slot {
            owner,
            at: range.start,
            end: range.end,
            since: now,
            heard: now,
            bytes: 0,
            rate: expected,
            started: false,
            held: false,
            rescued,
        });
        Some(range)
    }

    fn best_split(&self, smallest: u64, expected: f64, now: Instant) -> Option<(usize, u64)> {
        let open = || self.slots.iter().enumerate().filter(|(_, slot)| slot.left() > 0);
        if let Some((index, slot)) = open().filter(|(_, slot)| slot.is_stuck(now)).max_by_key(|(_, slot)| slot.left()) {
            return Some((index, slot.at));
        }
        let mine =
            if expected > 0.0 { expected } else { self.slots.iter().map(|slot| slot.rate(now)).fold(1.0, f64::max) };
        let rate = |slot: &Slot| match slot.rate(now) {
            unknown if unknown <= 0.0 => mine,
            known => known,
        };
        let (index, slot) =
            open().max_by(|(_, a), (_, b)| (a.left() as f64 / rate(a)).total_cmp(&(b.left() as f64 / rate(b))))?;
        let (left, theirs) = (slot.left(), rate(slot));
        if mine >= theirs * FAR_FASTER && left as f64 / theirs > WORTH_SAVING {
            return Some((index, slot.at));
        }
        let given = (left as f64 * mine / (mine + theirs)) as u64;
        let saved = given as f64 / theirs;
        let worthwhile = given >= smallest || (saved > WORTH_SAVING && given >= SMALLEST_RESCUE);
        if worthwhile && given < left {
            return Some((index, slot.end - given));
        }
        open()
            .find(|(_, slot)| !slot.started && !slot.rescued && now.duration_since(slot.heard) >= FIRST_BYTE_AT_THE_END)
            .map(|(index, slot)| (index, slot.at))
    }

    pub(crate) fn hold(&mut self, owner: usize) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.owner == owner) {
            slot.started = true;
            slot.held = true;
            slot.heard = Instant::now();
        }
    }

    pub(crate) fn accept(&mut self, owner: usize, received: u64) -> (u64, bool) {
        let Some(slot) = self.slots.iter_mut().find(|slot| slot.owner == owner) else {
            return (0, true);
        };
        let wanted = received.min(slot.left());
        slot.at += wanted;
        slot.add(received, Instant::now());
        (wanted, slot.left() == 0)
    }

    pub(crate) fn release(&mut self, owner: usize) {
        if let Some(index) = self.slots.iter().position(|slot| slot.owner == owner) {
            let slot = self.slots.swap_remove(index);
            self.gaps.extend(ByteRange::new(slot.at, slot.end));
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        self.gaps.is_empty() && self.slots.iter().all(|slot| slot.left() == 0)
    }

    pub(crate) fn has_work(&self, smallest: u64, expected: f64) -> bool {
        self.next_gap(expected).is_some() || self.best_split(smallest, expected, Instant::now()).is_some()
    }
}
