// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

use super::*;

/// One change to a layout: a menu item, a key, a chip or a drag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Op {
    SetSize {
        card: String,
        size: Size,
    },
    /// One size larger (`by` > 0) or smaller.
    StepSize {
        card: String,
        by: i32,
    },
    Hide {
        card: String,
    },
    /// Back on Home, at the end of the order, starting at column `x` when given.
    Show {
        card: String,
        #[serde(default)]
        x: Option<usize>,
    },
    /// To `index` in the order, starting at column `x` and `w`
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
        if obj.get("rev").and_then(Value::as_u64).is_some_and(|rev| rev > 0) {
            layout.bring_from_hero(catalog);
        }
        Some(layout)
    }

    /// A Home saved by a test build whose phone card ran across the page with
    /// the main actions on it (`rev` 1, never in a release). One nobody had
    /// changed becomes the default. An arranged one keeps every card's place,
    /// width and size; Quick actions gets the actions the phone card had, so
    /// none of them is gone from Home.
    fn bring_from_hero(&mut self, catalog: &Catalog) {
        const ON_THE_PHONE_CARD: [&str; 3] = ["mirror", "sendFiles", "sendClipboard"];
        if let Some(card) = self.cards.iter_mut().find(|card| card.id == "quickActions") {
            let chosen = card.items.take().unwrap_or_default();
            let missing = ON_THE_PHONE_CARD.iter().filter(|&&item| !chosen.iter().any(|c| c == item));
            card.items = Some(missing.map(|&item| item.to_owned()).chain(chosen.iter().cloned()).collect());
        }
        // That build's default differed only in the phone card's place, and in
        // having no Phone as microphone yet.
        let untouched = self.cards.len() == catalog.default.cards.len()
            && self.cards.iter().zip(&catalog.default.cards).all(|(card, default)| {
                let mut before = Card { fresh: card.fresh, ..default.clone() };
                if before.id == "device" {
                    (before.wide, before.x, before.w) = (true, 0, GRID_COLUMNS);
                }
                if let Some(items) = &mut before.items {
                    items.retain(|item| item != "phoneMic");
                }
                *card == before
            });
        if untouched {
            self.cards = catalog.default.cards.clone();
        }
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
        let mut next = self.clone();
        let changed = match op {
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
            Op::Show { card, x } => next.show(card, *x),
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
        next.sync_lanes(catalog);
        (next != *self).then_some(next)
    }

    fn show(&mut self, id: &str, x: Option<usize>) -> bool {
        let Some(i) = self.index_of(id) else { return false };
        if !self.cards[i].hidden {
            return false;
        }
        let mut card = self.cards.remove(i);
        card.hidden = false;
        card.fresh = false;
        // Its kept width, at the end of the order: under everything in its columns.
        card.w = card.w.clamp(1, GRID_COLUMNS);
        card.x = x.unwrap_or(card.x).min(GRID_COLUMNS - card.w);
        self.cards.push(card);
        true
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
