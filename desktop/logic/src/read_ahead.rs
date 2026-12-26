// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Which parts of a file on another device to keep in memory while it plays:
//! a stretch after the place being read, fetched ahead of it, and what was
//! read lately, up to a limit. Only decides; `video_player` does the reading.

use std::collections::BTreeMap;

/// The file is fetched and kept in blocks of this size.
pub const BLOCK: u64 = 1 << 20;
/// The most kept at once.
const MOST: usize = 64;
/// How far ahead is fetched: this many seconds of the video, between these
/// two numbers of blocks.
const AHEAD_SECONDS: f64 = 20.0;
const AHEAD_LEAST: u64 = 4;
const AHEAD_MOST: u64 = 32;
/// Once it ran dry, this much is fetched before it plays on.
const ENOUGH_SECONDS: f64 = 3.0;
/// How many blocks are fetched at once.
const AT_ONCE: usize = 2;

/// `T` is a block's bytes.
#[derive(Debug)]
pub struct ReadAhead<T> {
    /// The file's size, once known.
    size: Option<u64>,
    /// How many blocks ahead to fetch.
    ahead: u64,
    /// How many of them are enough to play on after it ran dry.
    enough: u64,
    /// The block being read.
    at: u64,
    /// The block a reader waits for now.
    needed: Option<u64>,
    blocks: BTreeMap<u64, (u64, T)>,
    /// Counts up, to tell which block was used longest ago.
    clock: u64,
    fetching: Vec<u64>,
}

impl<T> Default for ReadAhead<T> {
    fn default() -> Self {
        ReadAhead {
            size: None,
            ahead: AHEAD_LEAST,
            enough: 1,
            at: 0,
            needed: None,
            blocks: BTreeMap::new(),
            clock: 0,
            fetching: Vec::new(),
        }
    }
}

impl<T> ReadAhead<T> {
    pub fn size(&self) -> Option<u64> {
        self.size
    }

    pub fn set_size(&mut self, size: u64) {
        self.size = Some(size);
    }

    /// The video lasts this long: how many bytes a second of it takes says
    /// how far ahead to fetch.
    pub fn set_duration(&mut self, seconds: f64) {
        let Some(size) = self.size.filter(|_| seconds > 0.0) else { return };
        let blocks = |of: f64| (size as f64 / seconds * of / BLOCK as f64).ceil() as u64;
        self.ahead = blocks(AHEAD_SECONDS).clamp(AHEAD_LEAST, AHEAD_MOST);
        self.enough = blocks(ENOUGH_SECONDS).clamp(1, self.ahead);
    }

    /// Whether enough is here, from the place being read, to play on.
    pub fn has_enough(&self) -> bool {
        let end = self.size.map_or(u64::MAX, |size| size.div_ceil(BLOCK));
        (self.at..self.at + self.enough).all(|block| block >= end || self.blocks.contains_key(&block))
    }

    /// Whether `block` is being fetched.
    pub fn is_fetching(&self, block: u64) -> bool {
        self.fetching.contains(&block)
    }

    /// Whether nothing is being fetched.
    pub fn is_idle(&self) -> bool {
        self.fetching.is_empty()
    }

    /// Whether a reader waits for a block.
    pub fn is_waiting(&self) -> bool {
        self.needed.is_some()
    }

    /// Whether a reader waits for `block`.
    pub fn needs(&self, block: u64) -> bool {
        self.needed == Some(block)
    }

    /// Someone reads at `offset`: the block there, if it's here.
    pub fn read(&mut self, offset: u64) -> Option<&T> {
        self.at = offset / BLOCK;
        self.clock += 1;
        match self.blocks.get_mut(&self.at) {
            Some((used, block)) => {
                *used = self.clock;
                self.needed = None;
                Some(block)
            }
            None => {
                self.needed = Some(self.at);
                None
            }
        }
    }

    /// The next block to fetch, now being fetched. Before the size is known,
    /// just the one a reader waits for.
    pub fn fetch_next(&mut self) -> Option<u64> {
        if self.fetching.len() >= AT_ONCE {
            return None;
        }
        let last = self.size.map(|size| size.div_ceil(BLOCK));
        let wanted = |block: &u64| {
            last.is_none_or(|last| *block < last)
                && !self.blocks.contains_key(block)
                && !self.fetching.contains(block)
        };
        let next = match last {
            None => self.needed.filter(wanted),
            Some(_) => (self.at..=self.at + self.ahead).find(wanted),
        }?;
        self.fetching.push(next);
        Some(next)
    }

    /// Blocks being fetched that nobody will read any more, after a jump:
    /// they are no longer being fetched.
    pub fn drop_stale(&mut self) -> Vec<u64> {
        if self.needed.is_none_or(|needed| self.fetching.contains(&needed)) {
            return Vec::new();
        }
        let ahead = self.at..=self.at + self.ahead;
        let (keep, stale) = std::mem::take(&mut self.fetching).into_iter().partition(|b| ahead.contains(b));
        self.fetching = keep;
        stale
    }

    /// `block` came. What was used longest ago makes room for it.
    pub fn arrived(&mut self, block: u64, bytes: T) {
        self.fetching.retain(|b| *b != block);
        if self.needed == Some(block) {
            self.needed = None;
        }
        self.clock += 1;
        self.blocks.insert(block, (self.clock, bytes));
        let ahead = self.at..=self.at + self.ahead;
        while self.blocks.len() > MOST {
            let oldest = self
                .blocks
                .iter()
                .filter(|(block, _)| !ahead.contains(block))
                .min_by_key(|(_, (used, _))| *used)
                .map(|(block, _)| *block);
            match oldest {
                Some(oldest) => self.blocks.remove(&oldest),
                None => break,
            };
        }
    }

    /// `block` couldn't be fetched.
    pub fn failed(&mut self, block: u64) {
        self.fetching.retain(|b| *b != block);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    /// A file of `blocks` blocks with everything there is to fetch fetched.
    fn filled(blocks: u64, seconds: f64) -> (ReadAhead<u64>, Vec<u64>) {
        let mut file = ReadAhead::default();
        file.set_size(blocks * MB);
        file.set_duration(seconds);
        file.read(0);
        let fetched = fill(&mut file);
        (file, fetched)
    }

    fn fill(file: &mut ReadAhead<u64>) -> Vec<u64> {
        let mut fetched = Vec::new();
        while let Some(block) = file.fetch_next() {
            file.arrived(block, block);
            fetched.push(block);
        }
        fetched
    }

    #[test]
    fn it_reads_ahead_so_far_and_stops() {
        // 1 MB a second: 20 seconds ahead of the block being read.
        let (mut file, fetched) = filled(600, 600.0);
        assert_eq!(fetched, (0..=20).collect::<Vec<_>>());
        assert_eq!(file.fetch_next(), None, "nothing more while nobody reads on");
        assert_eq!(file.read(3 * MB + 5), Some(&3));
        assert_eq!(fill(&mut file), [21, 22, 23]);
        // A heavy video goes by the limit, a light one by the least.
        assert_eq!(filled(600, 10.0).1.len() as u64, AHEAD_MOST + 1);
        assert_eq!(filled(600, 100_000.0).1.len() as u64, AHEAD_LEAST + 1);
        // And never past the end.
        assert_eq!(filled(3, 1.0).1, [0, 1, 2]);
    }

    #[test]
    fn before_the_size_is_known_only_whats_needed_comes() {
        let mut file = ReadAhead::<u64>::default();
        assert_eq!(file.fetch_next(), None);
        assert!(file.read(0).is_none());
        assert_eq!(file.fetch_next(), Some(0));
        assert_eq!(file.fetch_next(), None);
        file.set_size(5 * MB + 1);
        file.arrived(0, 0);
        assert_eq!((file.fetch_next(), file.fetch_next(), file.fetch_next()), (Some(1), Some(2), None));
    }

    #[test]
    fn after_it_ran_dry_a_few_seconds_are_enough() {
        // 1 MB a second.
        let (mut file, _) = filled(600, 600.0);
        assert!(file.has_enough());
        assert!(file.read(100 * MB).is_none());
        for block in 100..102 {
            assert!(!file.has_enough());
            file.arrived(block, block);
        }
        assert!(!file.has_enough());
        file.arrived(102, 102);
        assert!(file.has_enough());
        // At the end, what's left is.
        assert!(file.read(599 * MB).is_none());
        file.arrived(599, 599);
        assert!(file.has_enough());
    }

    #[test]
    fn a_jump_drops_what_was_on_its_way() {
        let (mut file, _) = filled(600, 600.0);
        file.read(2 * MB);
        assert_eq!((file.fetch_next(), file.fetch_next()), (Some(21), Some(22)));
        assert!(file.drop_stale().is_empty(), "both are wanted");
        file.read(300 * MB);
        assert_eq!(file.fetch_next(), None, "no room for the new place");
        assert_eq!(file.drop_stale(), [21, 22]);
        assert_eq!(file.fetch_next(), Some(300));
        assert!(file.drop_stale().is_empty());
        // One that comes anyway is kept: it was paid for.
        file.arrived(21, 21);
        assert_eq!(file.read(21 * MB), Some(&21));
    }

    #[test]
    fn memory_has_a_limit_and_the_index_stays_while_its_used() {
        let (mut file, _) = filled(2000, 100.0);
        for block in 0..500 {
            file.read(1999 * MB);
            for want in [1999, block] {
                if file.read(want * MB).is_none() {
                    file.arrived(want, want);
                }
            }
            fill(&mut file);
            assert!(file.blocks.len() <= MOST);
            assert!(file.blocks.contains_key(&1999));
            assert!(file.blocks.contains_key(&block));
        }
    }

    #[test]
    fn a_failed_block_can_be_asked_for_again() {
        let mut file = ReadAhead::<u64>::default();
        file.read(0);
        assert_eq!(file.fetch_next(), Some(0));
        file.failed(0);
        assert_eq!(file.fetch_next(), Some(0));
    }
}
