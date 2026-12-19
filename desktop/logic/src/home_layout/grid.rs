// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// A direction for Move up, Move down and the keyboard's Left and Right.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// One change to a layout: a menu item, a key, a chip or (later) a drag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Op {
    /// One step within the card's column or band (up, down), or to the next
    /// column at the same position, or its end (left, right). `lanes` is how
    /// many columns show.
    Move {
        card: String,
        dir: Dir,
        lanes: usize,
    },
    /// To `index` in the list, in column `lane`.
    MoveTo {
        card: String,
        index: usize,
        lane: usize,
    },
    SetSize {
        card: String,
        size: Size,
    },
    /// One size larger (`by` > 0) or smaller.
    StepSize {
        card: String,
        by: i32,
    },
    SetWide {
        card: String,
        on: bool,
    },
    Hide {
        card: String,
    },
    /// Back on Home, at the end of column `lane`. On a grid: at the end of
    /// the order, starting at column `x` when given.
    Show {
        card: String,
        #[serde(default)]
        lane: usize,
        #[serde(default)]
        x: Option<usize>,
    },
    /// On a grid: to `index` in the order, starting at column `x` and `w`
    /// columns wide, at `size` when given. One drag, resize or key step.
    Place {
        card: String,
        index: usize,
        x: usize,
        w: usize,
        #[serde(default)]
        size: Option<Size>,
    },
    SetAutoHide {
        card: String,
        on: bool,
    },
    SetItems {
        card: String,
        items: Vec<String>,
    },
}

/// Where a card is: the top band, the columns, or the bottom band.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Band {
    Top,
    Lanes,
    Bottom,
}

/// A card's place on the page, in pixels.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Every shown card's place, and how tall the cards are together.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub rects: BTreeMap<String, Rect>,
    pub height: f64,
}

impl HomeLayout {
    /// Reads a saved layout, keeping what makes sense: unknown cards are
    /// dropped (and a repeated one keeps its first place), cards an update
    /// added come in after their neighbor in the default, sizes the card
    /// doesn't have become the nearest it has, columns stay 0 to 2, Wide
    /// stays on cards that can be wide, a card that can't be hidden isn't,
    /// and "Choose what it shows" keeps known items (or its defaults, when
    /// none are left). `None` when it isn't a layout this version reads.
    pub fn from_value(value: &Value, catalog: &Catalog) -> Option<HomeLayout> {
        let obj = value.as_object()?;
        if let Some(v) = obj.get("v")
            && v.as_u64() != Some(VERSION)
        {
            return None;
        }
        let raw_cards = obj.get("cards")?.as_array()?;
        let on_grid = obj.get("grid").and_then(Value::as_u64) == Some(GRID_COLUMNS as u64);
        let columns = obj
            .get("columns")
            .and_then(Value::as_i64)
            .map_or(catalog.default.columns, |c| c.clamp(1, MAX_LANES as i64) as usize);
        let mut weights = catalog.default.weights.clone();
        if let Some(saved) = obj.get("weights").and_then(Value::as_object) {
            for (key, list) in saved {
                if let Some(read) = read_weights(key, list) {
                    weights.insert(key.clone(), read);
                }
            }
        }
        let mut cards: Vec<Card> = Vec::new();
        for raw in raw_cards {
            if let Some(card) = read_card(raw, catalog, on_grid)
                && !cards.iter().any(|c| c.id == card.id)
            {
                cards.push(card);
            }
        }
        let mut layout = HomeLayout { v: VERSION, columns, weights, grid: 0, cards };
        layout.merge_new_ids(catalog);
        if !on_grid {
            // Saved in columns: onto the grid the way the columns looked.
            normalize(&mut layout.cards);
            for card in &mut layout.cards {
                card.x = 0;
                card.w = 0;
            }
        }
        layout.place_unplaced();
        Some(layout)
    }

    /// Each column's first grid column and span when `lanes` columns show,
    /// from the weights: 3:2 is 7 + 5, 2:1:1 is 6 + 3 + 3.
    fn lane_spans(&self, lanes: usize) -> Vec<(usize, usize)> {
        let lanes = lanes.clamp(1, MAX_LANES);
        let weights = self
            .weights
            .get(&lanes.to_string())
            .filter(|w| w.len() == lanes && w.iter().all(|&v| v > 0))
            .cloned()
            .unwrap_or_else(|| vec![1; lanes]);
        let sum: u32 = weights.iter().sum();
        let mut spans = Vec::with_capacity(lanes);
        let (mut start, mut sofar) = (0, 0);
        for (i, &weight) in weights.iter().enumerate() {
            sofar += weight;
            let end = if i + 1 == lanes {
                GRID_COLUMNS
            } else {
                // Every column keeps at least one grid column.
                let end = (GRID_COLUMNS as f64 * f64::from(sofar) / f64::from(sum)).round() as usize;
                end.clamp(start + 1, GRID_COLUMNS - (lanes - 1 - i))
            };
            spans.push((start, end - start));
            start = end;
        }
        spans
    }

    /// Puts the cards that aren't on the grid yet where their column (or
    /// band) is: full width when wide. In list order, the grid then looks
    /// just like the columns did.
    pub(super) fn place_unplaced(&mut self) {
        let spans = self.lane_spans(self.columns);
        for card in self.cards.iter_mut().filter(|c| c.w == 0) {
            let (x, w) =
                if card.wide { (0, GRID_COLUMNS) } else { spans[effective_lane(card.lane, spans.len())] };
            card.x = x;
            card.w = w;
        }
        self.grid = GRID_COLUMNS;
    }

    /// Keeps `lane` (the column holding the card's middle) and `wide` (all
    /// the columns, on a card that can be wide) in step with the grid, for
    /// an older build that reads them.
    fn sync_lanes(&mut self, catalog: &Catalog) {
        let spans = self.lane_spans(self.columns);
        let columns = self.columns;
        for card in self.cards.iter_mut().filter(|c| c.w > 0) {
            // Twice the middle, so it stays a whole number.
            let middle = card.x * 2 + card.w;
            card.lane = spans.iter().position(|&(x, w)| middle < (x + w) * 2).unwrap_or(spans.len() - 1);
            card.wide =
                columns > 1 && card.w == GRID_COLUMNS && catalog.spec(&card.id).is_some_and(|spec| spec.wide);
        }
    }

    /// Cards the app has that this layout lacks, after their neighbor in the
    /// default and hidden when the default hides them, with a New pill.
    fn merge_new_ids(&mut self, catalog: &Catalog) {
        for (i, default_card) in catalog.default.cards.iter().enumerate() {
            if self.cards.iter().any(|c| c.id == default_card.id) {
                continue;
            }
            let at = catalog.default.cards[..i]
                .iter()
                .rev()
                .find_map(|before| self.index_of(&before.id))
                .map_or(0, |found| found + 1);
            let mut card = default_card.clone();
            card.fresh = true;
            self.cards.insert(at, card);
        }
    }

    pub(super) fn index_of(&self, id: &str) -> Option<usize> {
        self.cards.iter().position(|c| c.id == id)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    /// The default for the device's kind, keeping how many columns it wants.
    pub fn reset(&self, catalog: &Catalog) -> HomeLayout {
        HomeLayout { columns: self.columns, ..catalog.default.clone() }
    }

    /// Drops every New pill, once edit mode has shown them. Whether any was there.
    pub fn clear_fresh(&mut self) -> bool {
        let mut any = false;
        for card in &mut self.cards {
            any |= std::mem::take(&mut card.fresh);
        }
        any
    }

    /// The layout after `op`, or `None` when it changes nothing or isn't
    /// allowed (an unknown card, a size it doesn't have, hiding the device).
    pub fn apply(&self, op: &Op, catalog: &Catalog) -> Option<HomeLayout> {
        let on_grid = self.grid > 0;
        // Columns and bands don't exist on a grid, and the grid only on a grid.
        let fits = match op {
            Op::Move { .. } | Op::MoveTo { .. } | Op::SetWide { .. } => !on_grid,
            Op::Place { .. } => on_grid,
            _ => true,
        };
        if !fits {
            return None;
        }
        let mut next = self.clone();
        let changed = match op {
            Op::Move { card, dir, lanes } => next.move_card(card, *dir, *lanes),
            Op::MoveTo { card, index, lane } => next.move_to(card, *index, *lane),
            Op::SetSize { card, size } => {
                let spec = catalog.spec(card)?;
                let i = next.index_of(card)?;
                spec.supports(*size) && std::mem::replace(&mut next.cards[i].size, *size) != *size
            }
            Op::StepSize { card, by } => {
                let spec = catalog.spec(card)?;
                let i = next.index_of(card)?;
                let at = spec.sizes.iter().position(|&s| s == spec.clamp(next.cards[i].size))?;
                let to = match by.signum() {
                    1 => at + 1,
                    -1 => at.checked_sub(1)?,
                    _ => return None,
                };
                let size = *spec.sizes.get(to)?;
                next.cards[i].size = size;
                true
            }
            Op::SetWide { card, on } => {
                let spec = catalog.spec(card)?;
                let i = next.index_of(card)?;
                spec.wide && std::mem::replace(&mut next.cards[i].wide, *on) != *on
            }
            Op::Hide { card } => {
                let spec = catalog.spec(card)?;
                let i = next.index_of(card)?;
                let target = &mut next.cards[i];
                if !spec.hideable || target.hidden {
                    return None;
                }
                target.hidden = true;
                target.fresh = false;
                true
            }
            Op::Show { card, lane, x } => next.show(card, *lane, *x),
            Op::Place { card, index, x, w, size } => {
                let spec = catalog.spec(card)?;
                let i = next.index_of(card)?;
                if next.cards[i].hidden || size.is_some_and(|s| !spec.supports(s)) {
                    return None;
                }
                let mut placed = next.cards.remove(i);
                if let Some(size) = size {
                    placed.size = *size;
                }
                placed.w = (*w).clamp(1, GRID_COLUMNS);
                placed.x = (*x).min(GRID_COLUMNS - placed.w);
                let at = (*index).min(next.cards.len());
                next.cards.insert(at, placed);
                true
            }
            Op::SetAutoHide { card, on } => {
                let spec = catalog.spec(card)?;
                let i = next.index_of(card)?;
                spec.auto_hide && std::mem::replace(&mut next.cards[i].auto_hide, *on) != *on
            }
            Op::SetItems { card, items } => {
                let spec = catalog.spec(card)?;
                let i = next.index_of(card)?;
                let chosen = spec.known_items(items.iter().map(String::as_str));
                if chosen.is_empty() {
                    return None;
                }
                next.cards[i].items.replace(chosen.clone()) != Some(chosen)
            }
        };
        if !changed {
            return None;
        }
        if on_grid {
            next.sync_lanes(catalog);
        } else {
            normalize(&mut next.cards);
        }
        (next != *self).then_some(next)
    }

    fn move_card(&mut self, id: &str, dir: Dir, lanes: usize) -> bool {
        let lanes = lanes.clamp(1, MAX_LANES);
        let Some(i) = self.index_of(id) else { return false };
        if self.cards[i].hidden {
            return false;
        }
        if self.cards[i].wide {
            return self.move_wide(i, dir);
        }
        let lane = effective_lane(self.cards[i].lane, lanes);
        let in_lane = |c: &Card, lane: usize| !c.hidden && !c.wide && effective_lane(c.lane, lanes) == lane;
        match dir {
            Dir::Up | Dir::Down => {
                let target = if dir == Dir::Up {
                    (0..i).rev().find(|&j| in_lane(&self.cards[j], lane))
                } else {
                    (i + 1..self.cards.len()).find(|&j| in_lane(&self.cards[j], lane))
                };
                let Some(j) = target else { return false };
                // Removing it first leaves the neighbor where inserting at `j`
                // lands before it (up) or after it (down).
                let card = self.cards.remove(i);
                self.cards.insert(j, card);
                true
            }
            Dir::Left | Dir::Right => {
                let to = if dir == Dir::Left { lane.checked_sub(1) } else { Some(lane + 1) };
                let Some(to) = to.filter(|&t| t < lanes) else { return false };
                let rank = self.cards[..i].iter().filter(|c| in_lane(c, lane)).count();
                let there: Vec<usize> =
                    (0..self.cards.len()).filter(|&j| in_lane(&self.cards[j], to)).collect();
                let mut card = self.cards.remove(i);
                card.lane = to;
                let shift = |j: usize| if j > i { j - 1 } else { j };
                let at = match (there.get(rank), there.last()) {
                    (Some(&j), _) => shift(j),
                    (None, Some(&last)) => shift(last) + 1,
                    (None, None) => i,
                };
                self.cards.insert(at, card);
                true
            }
        }
    }

    /// Up and down within a band; past its edge, to the near end of the other band.
    fn move_wide(&mut self, i: usize, dir: Dir) -> bool {
        let first_lane = self.cards.iter().position(|c| !c.hidden && !c.wide);
        let on_top = first_lane.is_none_or(|f| i < f);
        let same_band = |j: usize, c: &Card| {
            c.wide && !c.hidden && first_lane.is_none_or(|f| if on_top { j < f } else { j > f })
        };
        match dir {
            Dir::Left | Dir::Right => false,
            Dir::Up => {
                if let Some(j) = (0..i).rev().find(|&j| same_band(j, &self.cards[j])) {
                    let card = self.cards.remove(i);
                    self.cards.insert(j, card);
                    true
                } else if let (false, Some(f)) = (on_top, first_lane) {
                    let card = self.cards.remove(i);
                    self.cards.insert(f, card);
                    true
                } else {
                    false
                }
            }
            Dir::Down => {
                if let Some(j) = (i + 1..self.cards.len()).find(|&j| same_band(j, &self.cards[j])) {
                    let card = self.cards.remove(i);
                    self.cards.insert(j, card);
                    true
                } else if on_top && first_lane.is_some() {
                    let card = self.cards.remove(i);
                    let after =
                        self.cards.iter().rposition(|c| !c.hidden && !c.wide).map_or(0, |last| last + 1);
                    self.cards.insert(after, card);
                    true
                } else {
                    false
                }
            }
        }
    }

    fn move_to(&mut self, id: &str, index: usize, lane: usize) -> bool {
        let Some(i) = self.index_of(id) else { return false };
        let mut card = self.cards.remove(i);
        if !card.wide {
            card.lane = lane.min(MAX_LANES - 1);
        }
        let at = index.min(self.cards.len());
        self.cards.insert(at, card);
        true
    }

    pub(super) fn show(&mut self, id: &str, lane: usize, x: Option<usize>) -> bool {
        let Some(i) = self.index_of(id) else { return false };
        if !self.cards[i].hidden {
            return false;
        }
        let mut card = self.cards.remove(i);
        card.hidden = false;
        card.fresh = false;
        if self.grid > 0 {
            // Its kept width, at the end of the order: under everything in its columns.
            card.w = card.w.clamp(1, GRID_COLUMNS);
            card.x = x.unwrap_or(card.x).min(GRID_COLUMNS - card.w);
            self.cards.push(card);
            return true;
        }
        card.lane = lane.min(MAX_LANES - 1);
        let at = if card.wide {
            self.cards.len()
        } else {
            match self.cards.iter().rposition(|c| !c.hidden && !c.wide) {
                Some(last) => last + 1,
                None => self.cards.iter().take_while(|c| c.wide && !c.hidden).count(),
            }
        };
        self.cards.insert(at, card);
        true
    }

    /// Each column's left edge and width.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn lane_geometry(&self, width: f64, lanes: usize) -> Vec<(f64, f64)> {
        let lanes = lanes.clamp(1, MAX_LANES);
        if lanes == 1 {
            return vec![(0.0, width)];
        }
        let weights = self
            .weights
            .get(&lanes.to_string())
            .filter(|w| w.len() == lanes && w.iter().all(|&v| v > 0))
            .cloned()
            .unwrap_or_else(|| vec![1; lanes]);
        let sum: u32 = weights.iter().sum();
        let usable = width - GUTTER * (lanes - 1) as f64;
        let mut x = 0.0;
        weights
            .iter()
            .map(|&v| {
                let w = (usable * f64::from(v) / f64::from(sum)).round();
                let lane = (x, w);
                x += w + GUTTER;
                lane
            })
            .collect()
    }

    /// Where every shown card goes, given each card's height: the top band
    /// stacked, then each lane card at the bottom of its column in list
    /// order, then the bottom band below the tallest column. Hidden cards and
    /// the ones in `gone` (nothing to show right now) take no space.
    #[cfg_attr(not(test), allow(dead_code))] // Drag (phase 2) places candidate slots with it.
    pub fn place(
        &self,
        heights: &BTreeMap<String, f64>,
        width: f64,
        lanes: usize,
        gone: &BTreeSet<String>,
    ) -> Placement {
        let geometry = self.lane_geometry(width, lanes);
        let shown: Vec<&Card> = self.cards.iter().filter(|c| !c.hidden && !gone.contains(&c.id)).collect();
        let height_of = |c: &Card| heights.get(&c.id).copied().unwrap_or(0.0);
        let mut rects = BTreeMap::new();
        let mut y = 0.0;
        let top = shown.iter().take_while(|c| c.wide).count();
        for &card in &shown[..top] {
            let h = height_of(card);
            rects.insert(card.id.clone(), Rect { x: 0.0, y, w: width, h });
            y += h + GUTTER;
        }
        let mut tops = vec![y; geometry.len()];
        let mut any_lane_card = false;
        for card in shown[top..].iter().copied().filter(|c| !c.wide) {
            any_lane_card = true;
            let lane = effective_lane(card.lane, geometry.len());
            let (x, w) = geometry[lane];
            let h = height_of(card);
            rects.insert(card.id.clone(), Rect { x, y: tops[lane], w, h });
            tops[lane] += h + GUTTER;
        }
        if any_lane_card {
            y = tops.iter().copied().fold(y, f64::max);
        }
        for card in shown[top..].iter().copied().filter(|c| c.wide) {
            let h = height_of(card);
            rects.insert(card.id.clone(), Rect { x: 0.0, y, w: width, h });
            y += h + GUTTER;
        }
        Placement { rects, height: (y - GUTTER).max(0.0) }
    }

    /// Each shown card's band.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn bands(&self, gone: &BTreeSet<String>) -> BTreeMap<&str, Band> {
        let mut seen_lane_card = false;
        let mut out = BTreeMap::new();
        for card in self.cards.iter().filter(|c| !c.hidden && !gone.contains(&c.id)) {
            let band = if !card.wide {
                seen_lane_card = true;
                Band::Lanes
            } else if seen_lane_card {
                Band::Bottom
            } else {
                Band::Top
            };
            out.insert(card.id.as_str(), band);
        }
        out
    }

    /// Where a dragged card lands: of every place in the list and column it
    /// could go, the one whose slot is nearest `want` (the card's top-left
    /// corner as dragged), counting vertical distance a little more and
    /// preferring fewer list and column changes. Places that would push
    /// another card into a different band aren't offered, and a wide card
    /// only goes to the bands. Ties go to the smallest list change.
    #[cfg_attr(not(test), allow(dead_code))] // Drag (phase 2) uses it.
    pub fn best_slot(
        &self,
        id: &str,
        want: (f64, f64),
        heights: &BTreeMap<String, f64>,
        width: f64,
        lanes: usize,
        gone: &BTreeSet<String>,
    ) -> Option<HomeLayout> {
        const EPSILON: f64 = 1e-9;
        let lanes = lanes.clamp(1, MAX_LANES);
        let from = self.index_of(id)?;
        let me = self.cards[from].clone();
        let mut rest = self.cards.clone();
        rest.remove(from);
        let others_before: BTreeMap<&str, Band> =
            self.bands(gone).into_iter().filter(|&(other, _)| other != id).collect();
        let my_lane = effective_lane(me.lane, lanes);
        let lane_choices: Vec<usize> = if me.wide { vec![me.lane] } else { (0..lanes).collect() };

        let mut best: Option<(f64, usize, bool, HomeLayout)> = None;
        for i in 0..=rest.len() {
            // Right after a hidden card is the same place as right before it.
            if i > 0 && i < rest.len() && rest[i - 1].hidden {
                continue;
            }
            for &lane in &lane_choices {
                let mut candidate = me.clone();
                candidate.lane = lane;
                let mut cards = rest.clone();
                cards.insert(i, candidate);
                normalize(&mut cards);
                let trial = HomeLayout { cards, ..self.clone() };
                let same_bands = {
                    let others_after: BTreeMap<&str, Band> =
                        trial.bands(gone).into_iter().filter(|&(other, _)| other != id).collect();
                    others_after == others_before
                };
                if !same_bands {
                    continue;
                }
                let Some(rect) = trial.place(heights, width, lanes, gone).rects.get(id).copied() else {
                    continue;
                };
                let moved_lane = !me.wide && lane != my_lane;
                let index_change = i.abs_diff(from);
                let distance = (rect.x - want.0).hypot((rect.y - want.1) * 1.2)
                    + 0.5 * index_change as f64
                    + if moved_lane { 0.25 } else { 0.0 };
                let better = match &best {
                    None => true,
                    Some((d, changes, lane_change, _)) => {
                        distance < d - EPSILON
                            || ((distance - d).abs() <= EPSILON
                                && (index_change, moved_lane) < (*changes, *lane_change))
                    }
                };
                if better {
                    best = Some((distance, index_change, moved_lane, trial));
                }
            }
        }
        best.map(|(_, _, _, layout)| layout)
    }
}

/// `n` positive weights for an `n`-column key ("2" or "3").
fn read_weights(key: &str, list: &Value) -> Option<Vec<u32>> {
    let lanes: usize = key.parse().ok().filter(|n| (2..=MAX_LANES).contains(n))?;
    let values: Vec<u32> = list
        .as_array()?
        .iter()
        .map(|v| v.as_u64().filter(|&w| (1..=12).contains(&w)).map(|w| w as u32))
        .collect::<Option<_>>()?;
    (values.len() == lanes).then_some(values)
}

/// One saved card; `on_grid` reads its columns too (else they're placed later).
fn read_card(raw: &Value, catalog: &Catalog, on_grid: bool) -> Option<Card> {
    let obj = raw.as_object()?;
    let id = obj.get("id")?.as_str()?;
    let spec = catalog.spec(id)?;
    let fallback = catalog.default_card(id).cloned().unwrap_or_else(|| Card::new(id, 0, spec.clamp(Size::M)));
    let flag = |name: &str| obj.get(name).and_then(Value::as_bool).unwrap_or(false);
    let lane = obj
        .get("lane")
        .and_then(Value::as_i64)
        .map_or(fallback.lane, |lane| lane.clamp(0, MAX_LANES as i64 - 1) as usize);
    let size = obj.get("size").and_then(Value::as_str).and_then(Size::parse).unwrap_or(fallback.size);
    let items = if spec.items.is_empty() {
        None
    } else {
        let saved = obj
            .get("items")
            .and_then(Value::as_array)
            .map(|list| spec.known_items(list.iter().filter_map(Value::as_str)))
            .unwrap_or_default();
        Some(if saved.is_empty() {
            fallback.items.clone().unwrap_or_else(|| spec.items.clone())
        } else {
            saved
        })
    };
    let column = |name: &str| obj.get(name).and_then(Value::as_u64);
    let (x, w) = match column("w").filter(|_| on_grid) {
        Some(w) => {
            let w = w.clamp(1, GRID_COLUMNS as u64) as usize;
            // No start saved is the first column, never the default's: a
            // layout saved before x was always written left out a 0 (#1196).
            let x = column("x").map_or(0, |x| x.min(GRID_COLUMNS as u64) as usize);
            (x.min(GRID_COLUMNS - w), w)
        }
        // No columns saved: placed later from its lane, as a layout in columns is.
        None => (0, 0),
    };
    Some(Card {
        id: id.to_owned(),
        lane,
        size: spec.clamp(size),
        wide: spec.wide && flag("wide"),
        hidden: spec.hideable && flag("hidden"),
        folded: flag("folded"),
        auto_hide: spec.auto_hide && flag("autoHide"),
        fresh: flag("new"),
        items,
        x,
        w,
    })
}
