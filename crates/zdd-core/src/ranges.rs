use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
}

impl ByteRange {
    pub const fn new(start: u64, end: u64) -> Option<Self> {
        if start < end { Some(Self { start, end }) } else { None }
    }

    pub const fn len(self) -> u64 {
        self.end - self.start
    }

    pub const fn is_empty(self) -> bool {
        self.start >= self.end
    }

    pub fn split_half(self, smallest: u64) -> Option<(Self, Self)> {
        if self.len() < smallest.saturating_mul(2).max(2) {
            return None;
        }
        let middle = self.start + self.len().div_ceil(2);
        Some((Self { start: self.start, end: middle }, Self { start: middle, end: self.end }))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RangeSet {
    ranges: Vec<ByteRange>,
}

impl RangeSet {
    pub const fn new() -> Self {
        Self { ranges: Vec::new() }
    }

    pub fn from_ranges(ranges: impl IntoIterator<Item = ByteRange>) -> Self {
        let mut set = Self::new();
        for range in ranges {
            set.insert(range);
        }
        set
    }

    pub fn insert(&mut self, range: ByteRange) {
        if range.is_empty() {
            return;
        }
        let first = self.ranges.partition_point(|r| r.end < range.start);
        let last = self.ranges.partition_point(|r| r.start <= range.end);
        let merged = self.ranges[first..last]
            .iter()
            .fold(range, |acc, r| ByteRange { start: acc.start.min(r.start), end: acc.end.max(r.end) });
        self.ranges.splice(first..last, [merged]);
    }

    pub fn covered(&self) -> u64 {
        self.ranges.iter().map(|r| r.len()).sum()
    }

    pub fn contains(&self, range: ByteRange) -> bool {
        let index = self.ranges.partition_point(|r| r.end < range.end);
        self.ranges.get(index).is_some_and(|r| r.start <= range.start && range.end <= r.end)
    }

    pub fn missing(&self, total: u64) -> Vec<ByteRange> {
        let mut gaps = Vec::new();
        let mut at = 0;
        for range in &self.ranges {
            if range.start >= total {
                break;
            }
            gaps.extend(ByteRange::new(at, range.start));
            at = range.end;
        }
        gaps.extend(ByteRange::new(at, total));
        gaps
    }

    pub fn is_complete(&self, total: u64) -> bool {
        total == 0 || self.ranges.first().is_some_and(|r| r.start == 0 && r.end >= total)
    }

    pub fn iter(&self) -> impl Iterator<Item = ByteRange> + '_ {
        self.ranges.iter().copied()
    }
}
