// SPDX-License-Identifier: GPL-3.0-or-later
//! Home you can arrange (#476): which cards a device's Home shows, in what
//! order, column and size, and the rules that change them.
//!
//! A layout is one ordered list of cards. Each card has a lane (a column on
//! the widest layout), a named size and, where the card allows it, a Wide
//! flag that takes it out of the lanes into a band above or below them.
//! Positions never depend on another card's height, so nothing changes
//! column when a card grows. Nothing here knows about Qt: the Home page asks
//! these rules for every change, and the Android app has the same rules in
//! `HomeLayout.kt`. Both run the cases in `docs/design/home-layout-cases.json`.
//!
//! The PC's Home goes further (free-form): its layouts sit on a grid of
//! [`GRID_COLUMNS`] columns, where each card starts at any column (`x`) and
//! spans any number of them (`w`). Cards still keep their order: each one
//! sits right under the lowest card already in its columns, so there are no
//! holes and every gap is one gutter. A card's height stays its content at
//! its size. A layout saved before the grid comes onto it on load, looking
//! just as its columns did, and `lane` and `wide` are kept in step for an
//! older build that reads them.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap};
use serde_json::{Map, Value};

mod catalog;
mod grid;
mod history;

pub use catalog::*;
pub use grid::*;
pub use history::*;

/// The layout format. It changes only for a breaking change; a loader for
/// every older version stays.
pub const VERSION: u64 = 1;
/// The most columns Home shows.
pub const MAX_LANES: usize = 3;
/// The narrowest a column gets before Home shows one fewer.
pub const LANE_MIN_WIDTH: f64 = 300.0;
/// The gap between cards and between columns.
pub const GUTTER: f64 = 16.0;
/// Steps one edit session can undo.
pub const UNDO_STEPS: usize = 50;
/// The columns of a free-form Home's grid.
pub const GRID_COLUMNS: usize = 12;
/// The narrowest a card shows on the grid: on a narrow window it takes more columns.
pub const CARD_MIN_WIDTH: f64 = 240.0;
/// The layout phones use until one has its own.
pub const DEFAULT_PHONE: &str = "default:phone";
/// Where a saved layout that can't be read is kept, once, to look at later.
const CORRUPT_KEY: &str = "corrupt";

/// A card's named size. Each card has only the sizes it's designed for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    S,
    #[default]
    M,
    L,
}

impl Size {
    fn parse(text: &str) -> Option<Size> {
        match text {
            "s" => Some(Size::S),
            "m" => Some(Size::M),
            "l" => Some(Size::L),
            _ => None,
        }
    }

    fn rank(self) -> usize {
        match self {
            Size::S => 0,
            Size::M => 1,
            Size::L => 2,
        }
    }
}

/// One card on Home.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    /// Its column on the widest layout, 0 to 2. When fewer columns show, it
    /// shows in the last one there is, and keeps this for when there's room.
    #[serde(default)]
    pub lane: usize,
    #[serde(default)]
    pub size: Size,
    /// Across all columns, in the band above or below them.
    #[serde(default, skip_serializing_if = "is_false")]
    pub wide: bool,
    /// Off Home, keeping its place and settings for when it comes back.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Folded to its header (the phone app's chevron); kept as it is here.
    #[serde(default, skip_serializing_if = "is_false")]
    pub folded: bool,
    /// Hides itself while it has nothing to show (Now playing).
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_hide: bool,
    /// Added by an update and not seen in edit mode yet: it shows a New pill.
    #[serde(default, rename = "new", skip_serializing_if = "is_false")]
    pub fresh: bool,
    /// What it shows, in order, for cards with "Choose what it shows".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<String>>,
    /// On the grid: its first column, 0 to 11. Always written, 0 too: a
    /// layout saved before that left it out for the first column, and it's
    /// read as 0 (#1196).
    #[serde(default)]
    pub x: usize,
    /// On the grid: how many columns it spans, 1 to 12 (0 until it's on the grid).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub w: usize,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

impl Card {
    fn new(id: &str, lane: usize, size: Size) -> Card {
        Card {
            id: id.to_owned(),
            lane,
            size,
            wide: false,
            hidden: false,
            folded: false,
            auto_hide: false,
            fresh: false,
            items: None,
            x: 0,
            w: 0,
        }
    }
}

/// A device's Home.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeLayout {
    pub v: u64,
    /// The most columns the user wants, 1 to 3.
    pub columns: usize,
    /// Column widths by column count ("2", "3"), as relative weights.
    pub weights: BTreeMap<String, Vec<u32>>,
    /// [`GRID_COLUMNS`] for a free-form layout (the PC's), 0 for one in
    /// columns and bands (lanes).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub grid: usize,
    /// In reading order: the top band, the lane cards, the bottom band. On a
    /// grid, the order cards are placed in.
    pub cards: Vec<Card>,
}

/// Visible wide cards before the first visible lane card form the top band;
/// every other wide card moves to the bottom band. Lane cards and hidden
/// cards keep their order.
pub fn normalize(cards: &mut Vec<Card>) {
    let mut seen_lane_card = false;
    let (mut top, mut middle, mut bottom) = (Vec::new(), Vec::new(), Vec::new());
    for card in cards.drain(..) {
        if card.wide && !card.hidden {
            if seen_lane_card { bottom.push(card) } else { top.push(card) }
        } else {
            seen_lane_card |= !card.hidden;
            middle.push(card);
        }
    }
    cards.extend(top);
    cards.extend(middle);
    cards.extend(bottom);
}

/// How many columns fit in `grid_width`: each is at least [`LANE_MIN_WIDTH`].
/// The Home page counts the same way; the cases pin both down.
#[cfg_attr(not(test), allow(dead_code))]
pub fn lanes_that_fit(grid_width: f64) -> usize {
    let fit = ((grid_width + GUTTER) / (LANE_MIN_WIDTH + GUTTER)).floor();
    if fit.is_finite() { (fit.max(1.0) as usize).min(MAX_LANES) } else { 1 }
}

/// How many columns show: what the user asked for, or fewer when they don't fit.
#[cfg_attr(not(test), allow(dead_code))]
pub fn lanes_for_width(grid_width: f64, columns: usize) -> usize {
    columns.clamp(1, MAX_LANES).min(lanes_that_fit(grid_width))
}

/// The column a card saved in `lane` shows in when `lanes` show.
pub fn effective_lane(lane: usize, lanes: usize) -> usize {
    lane.min(lanes.max(1) - 1)
}

/// Every device's Home: by device ID, plus [`DEFAULT_PHONE`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HomeLayouts {
    pub layouts: BTreeMap<String, HomeLayout>,
    /// The first saved layout that couldn't be read, kept once as it was.
    pub corrupt: Option<String>,
}

impl HomeLayouts {
    pub fn is_empty(&self) -> bool {
        self.layouts.is_empty() && self.corrupt.is_none()
    }

    /// The device's own layout, else its kind's, else the default.
    pub fn get(&self, device: &str, catalog: &Catalog) -> HomeLayout {
        self.layouts
            .get(device)
            .or_else(|| self.layouts.get(DEFAULT_PHONE))
            .cloned()
            .unwrap_or_else(|| catalog.default.clone())
    }

    /// The first change makes the device's own copy.
    pub fn set(&mut self, device: &str, layout: HomeLayout) {
        self.layouts.insert(device.to_owned(), layout);
    }

    /// "Use for all phones": the device's layout becomes every phone's, and
    /// the other phones (`others`) drop their own.
    pub fn use_for_all(&mut self, device: &str, others: &[String], catalog: &Catalog) {
        let layout = self.get(device, catalog);
        self.layouts.remove(device);
        for other in others {
            self.layouts.remove(other);
        }
        self.layouts.insert(DEFAULT_PHONE.to_owned(), layout);
    }

    /// Drops the New pills on the layout the device shows (its own, or its
    /// kind's), once edit mode has shown them. Whether there were any.
    pub fn clear_fresh(&mut self, device: &str) -> bool {
        let key = if self.layouts.contains_key(device) { device } else { DEFAULT_PHONE };
        self.layouts.get_mut(key).is_some_and(HomeLayout::clear_fresh)
    }

    /// An unpaired device's layout goes with it. Whether it had one.
    pub fn forget(&mut self, device: &str) -> bool {
        self.layouts.remove(device).is_some()
    }

    fn from_value(value: &Value, catalog: &Catalog) -> HomeLayouts {
        let mut out = HomeLayouts::default();
        let Some(obj) = value.as_object() else {
            if !value.is_null() {
                out.corrupt = Some(value.to_string());
            }
            return out;
        };
        out.corrupt = obj.get(CORRUPT_KEY).and_then(Value::as_str).map(str::to_owned);
        for (key, saved) in obj.iter().filter(|(key, _)| key.as_str() != CORRUPT_KEY) {
            match HomeLayout::from_value(saved, catalog) {
                Some(layout) => {
                    out.layouts.insert(key.clone(), layout);
                }
                None => {
                    match key.parse::<nectarlink_protocol::DeviceId>() {
                        Ok(id) => {
                            tracing::warn!(device = %id.short(), "a saved Home layout can't be read; using the default");
                        }
                        Err(_) => tracing::warn!("a saved Home layout can't be read; using the default"),
                    }
                    out.corrupt.get_or_insert_with(|| saved.to_string());
                }
            }
        }
        out
    }
}

impl Serialize for HomeLayouts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map =
            serializer.serialize_map(Some(self.layouts.len() + usize::from(self.corrupt.is_some())))?;
        for (key, layout) in &self.layouts {
            map.serialize_entry(key, layout)?;
        }
        if let Some(corrupt) = &self.corrupt {
            map.serialize_entry(CORRUPT_KEY, corrupt)?;
        }
        map.end()
    }
}

/// Never fails: a layout that can't be read falls back to the default (and
/// is kept once), so one bad entry doesn't cost the rest of the settings.
impl<'de> Deserialize<'de> for HomeLayouts {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(HomeLayouts::from_value(&value, phone_catalog()))
    }
}

/// The layout as the Home page reads it.
pub fn to_json(layout: &HomeLayout) -> String {
    serde_json::to_string(layout).unwrap_or_default()
}

/// A layout the Home page sends back (a preview it built with [`HomeLayout::apply`]).
pub fn from_json(text: &str, catalog: &Catalog) -> Option<HomeLayout> {
    let value: Value = serde_json::from_str(text).ok()?;
    HomeLayout::from_value(&value, catalog)
}

/// An op the Home page sends.
pub fn op_from_json(text: &str) -> Option<Op> {
    serde_json::from_str(text).ok()
}

/// The catalog as the Home page reads it.
pub fn catalog_json(catalog: &Catalog) -> String {
    let mut obj = Map::new();
    obj.insert("cards".into(), serde_json::to_value(&catalog.cards).unwrap_or(Value::Null));
    obj.insert("default".into(), serde_json::to_value(&catalog.default).unwrap_or(Value::Null));
    obj.insert("maxLanes".into(), Value::from(MAX_LANES));
    obj.insert("laneMinWidth".into(), Value::from(LANE_MIN_WIDTH));
    obj.insert("gutter".into(), Value::from(GUTTER));
    obj.insert("gridColumns".into(), Value::from(GRID_COLUMNS));
    obj.insert("cardMinWidth".into(), Value::from(CARD_MIN_WIDTH));
    Value::Object(obj).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The cards that show only while something is going on, in the default's order.
    const LIVE: [&str; 3] = ["call", "webcam", "transfers"];

    /// The cases the Android app runs too.
    const CASES: &str = include_str!("../../../docs/design/home-layout-cases.json");

    fn cases() -> Value {
        serde_json::from_str(CASES).expect("home-layout-cases.json is JSON")
    }

    fn case_catalog(cases: &Value) -> Catalog {
        serde_json::from_value(cases["catalog"].clone()).expect("the cases' catalog reads")
    }

    /// "id lane size [wide] [hidden] [autoHide] [new]", as the cases write cards.
    fn parse_compact(text: &str, catalog: &Catalog) -> Card {
        let mut parts = text.split_whitespace();
        let id = parts.next().expect("an id");
        let lane = parts.next().and_then(|l| l.parse().ok()).expect("a lane");
        let size = parts.next().and_then(Size::parse).expect("a size");
        let mut card = Card::new(id, lane, size);
        card.items = catalog.default_card(id).and_then(|c| c.items.clone());
        for flag in parts {
            match flag {
                "wide" => card.wide = true,
                "hidden" => card.hidden = true,
                "autoHide" => card.auto_hide = true,
                "new" => card.fresh = true,
                other => panic!("unknown flag {other} in {text}"),
            }
        }
        card
    }

    fn compact(card: &Card) -> String {
        let size = match card.size {
            Size::S => "s",
            Size::M => "m",
            Size::L => "l",
        };
        let mut text = format!("{} {} {size}", card.id, card.lane);
        for (on, flag) in
            [(card.wide, "wide"), (card.hidden, "hidden"), (card.auto_hide, "autoHide"), (card.fresh, "new")]
        {
            if on {
                text.push(' ');
                text.push_str(flag);
            }
        }
        text
    }

    fn compact_all(layout: &HomeLayout) -> Vec<String> {
        layout.cards.iter().map(compact).collect()
    }

    fn layout_of(case: &Value, catalog: &Catalog) -> HomeLayout {
        match case.get("layout").and_then(Value::as_array) {
            Some(cards) => HomeLayout {
                cards: cards.iter().map(|c| parse_compact(c.as_str().expect("a card"), catalog)).collect(),
                ..catalog.default.clone()
            },
            None => catalog.default.clone(),
        }
    }

    fn strings(value: &Value) -> Vec<String> {
        value
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    }

    fn heights(case: &Value) -> BTreeMap<String, f64> {
        case["heights"]
            .as_object()
            .map(|h| h.iter().map(|(k, v)| (k.clone(), v.as_f64().expect("a height"))).collect())
            .unwrap_or_default()
    }

    fn gone(case: &Value) -> BTreeSet<String> {
        strings(&case["gone"]).into_iter().collect()
    }

    fn check_items(case: &Value, layout: &HomeLayout) {
        if let Some(expected) = case.get("expectItems").and_then(Value::as_object) {
            for (id, items) in expected {
                let card = layout.card(id).unwrap_or_else(|| panic!("{}: no {id}", case["name"]));
                assert_eq!(
                    card.items.clone().unwrap_or_default(),
                    strings(items),
                    "{}: {id}'s items",
                    case["name"]
                );
            }
        }
    }

    #[test]
    fn shared_normalize_cases() {
        let cases = cases();
        let catalog = case_catalog(&cases);
        for case in cases["normalize"].as_array().unwrap() {
            let mut cards: Vec<Card> = case["cards"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| parse_compact(c.as_str().unwrap(), &catalog))
                .collect();
            normalize(&mut cards);
            let ids: Vec<String> = cards.iter().map(|c| c.id.clone()).collect();
            assert_eq!(ids, strings(&case["expect"]), "{}", case["name"]);
        }
    }

    #[test]
    fn shared_lane_cases() {
        let cases = cases();
        for case in cases["lanes"].as_array().unwrap() {
            let width = case["width"].as_f64().unwrap();
            let columns = case["columns"].as_u64().unwrap() as usize;
            assert_eq!(
                lanes_for_width(width, columns),
                case["expect"].as_u64().unwrap() as usize,
                "{width} px, {columns} columns"
            );
        }
        for case in cases["effectiveLane"].as_array().unwrap() {
            let lane = case["lane"].as_u64().unwrap() as usize;
            let lanes = case["lanes"].as_u64().unwrap() as usize;
            assert_eq!(
                effective_lane(lane, lanes),
                case["expect"].as_u64().unwrap() as usize,
                "{lane} in {lanes}"
            );
        }
    }

    #[test]
    fn shared_load_cases() {
        let cases = cases();
        let catalog = case_catalog(&cases);
        for case in cases["load"].as_array().unwrap() {
            let loaded = HomeLayout::from_value(&case["input"], &catalog);
            if case["expect"].is_null() {
                assert_eq!(loaded, None, "{}", case["name"]);
                continue;
            }
            let loaded = loaded.unwrap_or_else(|| panic!("{} should load", case["name"]));
            assert_eq!(compact_all(&loaded), strings(&case["expect"]), "{}", case["name"]);
            if let Some(columns) = case.get("expectColumns") {
                assert_eq!(loaded.columns, columns.as_u64().unwrap() as usize, "{}", case["name"]);
            }
            if let Some(weights) = case.get("expectWeights") {
                let expected: BTreeMap<String, Vec<u32>> = serde_json::from_value(weights.clone()).unwrap();
                assert_eq!(loaded.weights, expected, "{}", case["name"]);
            }
            check_items(case, &loaded);
        }
    }

    #[test]
    fn shared_op_cases() {
        let cases = cases();
        let catalog = case_catalog(&cases);
        for case in cases["ops"].as_array().unwrap() {
            let layout = layout_of(case, &catalog);
            let op: Op = serde_json::from_value(case["op"].clone())
                .unwrap_or_else(|e| panic!("{}: the op reads: {e}", case["name"]));
            let result = layout.apply(&op, &catalog);
            if case["expect"].is_null() {
                assert_eq!(result, None, "{} changes nothing", case["name"]);
                continue;
            }
            let result = result.unwrap_or_else(|| panic!("{} should change the layout", case["name"]));
            assert_eq!(compact_all(&result), strings(&case["expect"]), "{}", case["name"]);
            check_items(case, &result);
        }
    }

    #[test]
    fn shared_place_cases() {
        let cases = cases();
        let catalog = case_catalog(&cases);
        for case in cases["place"].as_array().unwrap() {
            let layout = layout_of(case, &catalog);
            let placed = layout.place(
                &heights(case),
                case["width"].as_f64().unwrap(),
                case["lanes"].as_u64().unwrap() as usize,
                &gone(case),
            );
            let expected = case["expect"].as_object().unwrap();
            assert_eq!(placed.rects.len(), expected.len(), "{}: how many cards show", case["name"]);
            for (id, xyw) in expected {
                let rect = placed.rects.get(id).unwrap_or_else(|| panic!("{}: {id} shows", case["name"]));
                let xyw: Vec<f64> = xyw.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
                assert_eq!([rect.x, rect.y, rect.w], [xyw[0], xyw[1], xyw[2]], "{}: {id}", case["name"]);
            }
            assert_eq!(placed.height, case["height"].as_f64().unwrap(), "{}: height", case["name"]);
        }
    }

    #[test]
    fn shared_best_slot_cases() {
        let cases = cases();
        let catalog = case_catalog(&cases);
        for case in cases["bestSlot"].as_array().unwrap() {
            let layout = layout_of(case, &catalog);
            let want = case["want"].as_array().unwrap();
            let best = layout
                .best_slot(
                    case["card"].as_str().unwrap(),
                    (want[0].as_f64().unwrap(), want[1].as_f64().unwrap()),
                    &heights(case),
                    case["width"].as_f64().unwrap(),
                    case["lanes"].as_u64().unwrap() as usize,
                    &gone(case),
                )
                .unwrap_or_else(|| panic!("{} finds a slot", case["name"]));
            assert_eq!(compact_all(&best), strings(&case["expect"]), "{}", case["name"]);
        }
    }

    #[test]
    fn the_cases_catalog_has_a_default_card_for_every_card() {
        let cases = cases();
        let catalog = case_catalog(&cases);
        for spec in &catalog.cards {
            assert!(catalog.default_card(&spec.id).is_some(), "{} has a default", spec.id);
        }
    }

    #[test]
    fn the_phone_default_is_todays_home() {
        let catalog = Catalog::phone();
        let ids: Vec<&str> = catalog.default.cards.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "call",
                "webcam",
                "transfers",
                "device",
                "phoneControls",
                "nowPlaying",
                "quickActions",
                "localSend",
                "typeOnPhone",
                "notifications",
                "chat",
                "timeline"
            ]
        );
        // Today's main column, then the side column.
        let lane = |n: usize| -> Vec<&str> {
            catalog.default.cards.iter().filter(|c| c.lane == n && !c.wide).map(|c| c.id.as_str()).collect()
        };
        assert_eq!(lane(0), ["device", "nowPlaying", "quickActions", "localSend", "notifications"]);
        assert_eq!(lane(1), ["phoneControls", "typeOnPhone", "chat", "timeline"]);
        assert_eq!(catalog.default.columns, 2);
        assert_eq!(catalog.default.weights["2"], [3, 2]);
        // Camera tiles moved into Quick actions; Now playing hides when nothing plays.
        let quick = catalog.default.card("quickActions").unwrap();
        assert_eq!(
            quick.items.as_deref().unwrap(),
            ["mirror", "sendFiles", "sendClipboard", "findPhone", "continuity", "webcam"]
        );
        assert!(catalog.default.card("nowPlaying").unwrap().auto_hide);
        assert!(catalog.default.cards.iter().all(|c| !c.hidden && !c.fresh));
        // Only the live cards are across every column (above the rest, as before).
        let wide: Vec<&str> =
            catalog.default.cards.iter().filter(|c| c.wide).map(|c| c.id.as_str()).collect();
        assert_eq!(wide, LIVE);
        for card in &catalog.default.cards {
            let spec = catalog.spec(&card.id).unwrap();
            assert!(spec.supports(card.size), "{}'s default size", card.id);
            assert_eq!(card.items.is_some(), !spec.items.is_empty(), "{}'s items", card.id);
        }
        assert_eq!(catalog.cards.len(), catalog.default.cards.len());
        assert!(!catalog.spec("device").unwrap().hideable);
    }

    #[test]
    fn layouts_round_trip_through_json() {
        let catalog = Catalog::phone();
        let mut layout = catalog.default.clone();
        let mut edit =
            |id: &str, change: fn(&mut Card)| change(layout.cards.iter_mut().find(|c| c.id == id).unwrap());
        edit("phoneControls", |c| c.hidden = true);
        edit("nowPlaying", |c| c.size = Size::L);
        edit("notifications", |c| c.wide = true);
        edit("transfers", |c| c.size = Size::S);
        normalize(&mut layout.cards);
        let text = to_json(&layout);
        assert_eq!(from_json(&text, &catalog), Some(layout));
        // Flags that are off aren't written: only the live cards are wide.
        let plain = to_json(&catalog.default);
        assert!(!plain.contains("\"hidden\"") && !plain.contains("\"new\""));
        assert_eq!(plain.matches("\"wide\":true").count(), LIVE.len());
        assert!(plain.contains("\"autoHide\":true"));
    }

    /// The phone's default as it was before the grid: in columns and bands.
    fn in_lanes(mut layout: HomeLayout) -> HomeLayout {
        layout.grid = 0;
        for card in &mut layout.cards {
            card.x = 0;
            card.w = 0;
        }
        layout
    }

    /// Each card as "id x w", in order.
    fn spans(layout: &HomeLayout) -> Vec<String> {
        layout.cards.iter().map(|c| format!("{} {} {}", c.id, c.x, c.w)).collect()
    }

    fn place(card: &str, index: usize, x: usize, w: usize) -> Op {
        Op::Place { card: card.into(), index, x, w, size: None }
    }

    #[test]
    fn hidden_cards_keep_their_place_and_settings_for_coming_back() {
        let catalog = Catalog::phone();
        let start = in_lanes(catalog.default.clone());
        let sized =
            start.apply(&Op::SetSize { card: "notifications".into(), size: Size::L }, &catalog).unwrap();
        let hidden = sized.apply(&Op::Hide { card: "notifications".into() }, &catalog).unwrap();
        assert_eq!(hidden.index_of("notifications"), sized.index_of("notifications"));
        let gone = BTreeSet::new();
        let heights: BTreeMap<String, f64> = hidden.cards.iter().map(|c| (c.id.clone(), 100.0)).collect();
        assert!(!hidden.place(&heights, 1000.0, 2, &gone).rects.contains_key("notifications"));
        let back =
            hidden.apply(&Op::Show { card: "notifications".into(), lane: 1, x: None }, &catalog).unwrap();
        let card = back.card("notifications").unwrap();
        assert_eq!((card.size, card.lane, card.hidden), (Size::L, 1, false));
        // At the end of its new column.
        let last_in_lane_1 = back.cards.iter().rfind(|c| !c.hidden && !c.wide && c.lane == 1).unwrap();
        assert_eq!(last_in_lane_1.id, "notifications");
    }

    #[test]
    fn merged_lanes_come_back_when_there_is_room() {
        let catalog = Catalog::phone();
        let mut layout = catalog.default.clone();
        layout.columns = 3;
        layout.cards.iter_mut().find(|c| c.id == "timeline").unwrap().lane = 2;
        let heights: BTreeMap<String, f64> = layout.cards.iter().map(|c| (c.id.clone(), 100.0)).collect();
        let gone = BTreeSet::new();
        let narrow = layout.place(&heights, 800.0, lanes_for_width(800.0, 3), &gone);
        let wide = layout.place(&heights, 1400.0, lanes_for_width(1400.0, 3), &gone);
        let chat_x = narrow.rects["chat"].x;
        assert_eq!(narrow.rects["timeline"].x, chat_x, "lane 2 shows in lane 1");
        assert!(narrow.rects["timeline"].y > narrow.rects["chat"].y, "list order kept");
        assert!(wide.rects["timeline"].x > wide.rects["chat"].x, "widening restores it");
        assert_eq!(layout.card("timeline").unwrap().lane, 2);
    }

    #[test]
    fn steps_through_only_the_sizes_a_card_has() {
        let catalog = Catalog::phone();
        let layout = catalog.default.clone();
        let grow = |l: &HomeLayout, id: &str| l.apply(&Op::StepSize { card: id.into(), by: 1 }, &catalog);
        let typed = grow(&layout, "typeOnPhone").unwrap();
        assert_eq!(typed.card("typeOnPhone").unwrap().size, Size::M);
        assert_eq!(grow(&typed, "typeOnPhone"), None);
        assert_eq!(grow(&layout, "localSend"), None);
        let shrink = layout.apply(&Op::StepSize { card: "chat".into(), by: -1 }, &catalog).unwrap();
        assert_eq!(shrink.card("chat").unwrap().size, Size::S);
        assert_eq!(layout.apply(&Op::StepSize { card: "chat".into(), by: 0 }, &catalog), None);
    }

    #[test]
    fn ops_on_unknown_cards_change_nothing() {
        let catalog = Catalog::phone();
        let layout = catalog.default.clone();
        for op in [
            Op::Hide { card: "ghost".into() },
            Op::SetSize { card: "ghost".into(), size: Size::S },
            Op::Move { card: "ghost".into(), dir: Dir::Up, lanes: 2 },
            Op::MoveTo { card: "ghost".into(), index: 0, lane: 0 },
            Op::Show { card: "ghost".into(), lane: 0, x: None },
            place("ghost", 0, 0, 6),
        ] {
            assert_eq!(layout.apply(&op, &catalog), None, "{op:?}");
        }
    }

    #[test]
    fn ops_read_the_json_the_home_page_sends() {
        assert_eq!(
            op_from_json(r#"{"op":"move","card":"chat","dir":"up","lanes":2}"#),
            Some(Op::Move { card: "chat".into(), dir: Dir::Up, lanes: 2 })
        );
        assert_eq!(
            op_from_json(r#"{"op":"setItems","card":"quickActions","items":["mirror"]}"#),
            Some(Op::SetItems { card: "quickActions".into(), items: vec!["mirror".into()] })
        );
        assert_eq!(
            op_from_json(r#"{"op":"stepSize","card":"chat","by":-1}"#),
            Some(Op::StepSize { card: "chat".into(), by: -1 })
        );
        assert_eq!(op_from_json(r#"{"op":"explode","card":"chat"}"#), None);
        assert_eq!(op_from_json("not json"), None);
    }

    #[test]
    fn undo_keeps_fifty_steps_and_redo_clears_on_a_new_change() {
        let catalog = Catalog::phone();
        let mut history = History::default();
        let mut current = catalog.default.clone();
        history.begin_session(current.clone());
        let mut steps = Vec::new();
        for i in 0..60 {
            let next = HomeLayout { columns: 1 + i % 3, ..current.clone() };
            steps.push(current.clone());
            history.record(current.clone());
            current = next;
        }
        let mut undone = 0;
        while let Some(previous) = history.undo(current.clone()) {
            current = previous;
            undone += 1;
        }
        assert_eq!(undone, UNDO_STEPS);
        assert_eq!(current, steps[60 - UNDO_STEPS]);
        assert!(history.can_redo());
        let redone = history.redo(current.clone()).unwrap();
        assert_eq!(redone, steps[60 - UNDO_STEPS + 1]);
        history.record(redone);
        assert!(!history.can_redo());
    }

    #[test]
    fn leaving_edit_mode_can_put_the_whole_session_back() {
        let catalog = Catalog::phone();
        let start = catalog.default.clone();
        let mut history = History::default();
        history.begin_session(start.clone());
        let a = start.apply(&Op::Hide { card: "chat".into() }, &catalog).unwrap();
        history.record(start.clone());
        let b = a.apply(&Op::SetSize { card: "notifications".into(), size: Size::L }, &catalog).unwrap();
        history.record(a);
        assert!(history.end_session(&b));
        assert_eq!(history.revert_session(b.clone()), Some(start.clone()));
        assert_eq!(history.revert_session(b.clone()), None, "only once");
        assert_eq!(history.undo(start.clone()), Some(b), "and the revert can be undone");

        // A session that changed nothing has nothing to put back.
        history.begin_session(start.clone());
        assert!(!history.end_session(&start));
        assert_eq!(history.revert_session(start.clone()), None);
    }

    #[test]
    fn devices_use_their_kinds_layout_until_they_have_their_own() {
        let catalog = Catalog::phone();
        let mut store = HomeLayouts::default();
        assert_eq!(store.get("a1", &catalog), catalog.default);
        let mine = catalog.default.apply(&Op::Hide { card: "chat".into() }, &catalog).unwrap();
        store.set("a1", mine.clone());
        assert_eq!(store.get("a1", &catalog), mine);
        assert_eq!(store.get("b2", &catalog), catalog.default);

        store.set("b2", catalog.default.reset(&catalog));
        store.use_for_all("a1", &["b2".to_owned()], &catalog);
        assert_eq!(store.layouts.keys().collect::<Vec<_>>(), [DEFAULT_PHONE]);
        assert_eq!(store.get("b2", &catalog), mine);
        assert_eq!(store.get("c3", &catalog), mine);
        assert!(!store.forget("b2"));
        assert!(!store.clear_fresh("b2"), "no New pills on a layout that was made here");
        store.layouts.get_mut(DEFAULT_PHONE).unwrap().cards[0].fresh = true;
        assert!(store.clear_fresh("b2"));
        assert!(!store.layouts.contains_key("b2"), "clearing pills doesn't give a phone its own layout");
        store.set("c3", catalog.default.clone());
        assert!(store.forget("c3"));
    }

    #[test]
    fn a_layout_that_cant_be_read_is_kept_once_and_the_rest_load() {
        let good = to_json(&Catalog::phone().default);
        let text = format!(r#"{{"a1": {good}, "b2": {{"cards": 7}}, "c3": [1, 2]}}"#);
        let store: HomeLayouts = serde_json::from_str(&text).unwrap();
        assert_eq!(store.layouts.keys().collect::<Vec<_>>(), ["a1"]);
        assert_eq!(store.corrupt.as_deref(), Some(r#"{"cards":7}"#));
        // Saved and read again, the kept text stays the first one.
        let again: HomeLayouts = serde_json::from_str(&serde_json::to_string(&store).unwrap()).unwrap();
        assert_eq!(again, store);
        let with_more: HomeLayouts = serde_json::from_value(json!({
            "corrupt": "first",
            "d4": "not a layout"
        }))
        .unwrap();
        assert_eq!(with_more.corrupt.as_deref(), Some("first"));
        assert!(with_more.layouts.is_empty());
        // Not even a map: nothing loads, and it's kept.
        let odd: HomeLayouts = serde_json::from_value(json!([1])).unwrap();
        assert_eq!(odd.corrupt.as_deref(), Some("[1]"));
        assert_eq!(serde_json::from_value::<HomeLayouts>(Value::Null).unwrap(), HomeLayouts::default());
    }

    #[test]
    fn the_phone_default_is_on_the_grid_as_todays_two_columns() {
        let catalog = Catalog::phone();
        assert_eq!(catalog.default.grid, GRID_COLUMNS);
        for card in &catalog.default.cards {
            let expected = if card.wide {
                (0, GRID_COLUMNS)
            } else if card.lane == 0 {
                (0, 7)
            } else {
                (7, 5)
            };
            assert_eq!((card.x, card.w), expected, "{} spans its column (3:2 is 7 + 5)", card.id);
        }
    }

    #[test]
    fn a_layout_in_columns_comes_onto_the_grid_as_it_looked() {
        let catalog = Catalog::phone();
        let saved = json!({ "v": 1, "columns": 3, "weights": { "3": [2, 1, 1] }, "cards": [
            { "id": "device", "lane": 0, "size": "m" },
            { "id": "chat", "lane": 1, "size": "m" },
            { "id": "timeline", "lane": 2, "size": "m" },
            { "id": "notifications", "lane": 0, "size": "m", "wide": true },
            { "id": "typeOnPhone", "lane": 1, "size": "s" }
        ] });
        let layout = HomeLayout::from_value(&saved, &catalog).unwrap();
        assert_eq!(layout.grid, GRID_COLUMNS);
        let span = |id: &str| {
            let card = layout.card(id).unwrap();
            (card.x, card.w)
        };
        assert_eq!(span("device"), (0, 6), "2:1:1 is 6 + 3 + 3");
        assert_eq!(span("chat"), (6, 3));
        assert_eq!(span("timeline"), (9, 3));
        assert_eq!(span("typeOnPhone"), (6, 3));
        assert_eq!(span("notifications"), (0, 12), "wide is every column");
        // The wide card still goes below the columns, as it showed.
        assert_eq!(layout.cards.last().unwrap().id, "notifications");
        // Cards an update added come onto the grid too.
        assert!(layout.cards.iter().all(|c| c.w > 0));

        let one = json!({ "v": 1, "columns": 1, "cards": [{ "id": "chat", "lane": 1, "size": "m" }] });
        let one = HomeLayout::from_value(&one, &catalog).unwrap();
        assert_eq!((one.card("chat").unwrap().x, one.card("chat").unwrap().w), (0, 12));

        let even = json!({ "v": 1, "columns": 2, "weights": { "2": [1, 1] }, "cards": [
            { "id": "chat", "lane": 1, "size": "m" }
        ] });
        let even = HomeLayout::from_value(&even, &catalog).unwrap();
        assert_eq!((even.card("chat").unwrap().x, even.card("chat").unwrap().w), (6, 6));
    }

    #[test]
    fn a_grid_layout_keeps_its_order_and_columns_and_stays_inside_the_grid() {
        let catalog = Catalog::phone();
        let saved = json!({ "v": 1, "columns": 2, "grid": 12, "cards": [
            { "id": "chat", "lane": 1, "size": "m", "x": 3, "w": 4 },
            { "id": "notifications", "lane": 0, "size": "l", "x": 0, "w": 12, "wide": true },
            { "id": "device", "lane": 0, "size": "m", "x": 10, "w": 5 },
            { "id": "timeline", "lane": 1, "size": "m", "x": 99, "w": 0 },
            { "id": "typeOnPhone", "lane": 1, "size": "s" }
        ] });
        let layout = HomeLayout::from_value(&saved, &catalog).unwrap();
        // The saved cards (an update's new ones come in between, after their neighbors).
        let saved_cards = HomeLayout {
            cards: layout.cards.iter().filter(|c| !c.fresh).cloned().collect(),
            ..layout.clone()
        };
        let ids: Vec<&str> = saved_cards.cards.iter().map(|c| c.id.as_str()).collect();
        // A full-width card mid-list stays mid-list: no bands on a grid.
        assert_eq!(ids, ["chat", "notifications", "device", "timeline", "typeOnPhone"]);
        assert_eq!(
            spans(&saved_cards),
            [
                "chat 3 4",
                "notifications 0 12",
                // Past the edge: moved in, keeping its width.
                "device 7 5",
                // At least one column.
                "timeline 11 1",
                // No columns saved: where its column is (column 1 of 3:2 is 7 + 5).
                "typeOnPhone 7 5",
            ]
        );
        assert!(layout.cards.iter().all(|c| c.w >= 1 && c.x + c.w <= GRID_COLUMNS));
        // A grid of another size isn't read as one: its cards go where their columns are.
        let odd = json!({ "v": 1, "columns": 2, "grid": 16, "cards": [
            { "id": "chat", "lane": 1, "size": "m", "x": 0, "w": 3 }
        ] });
        let odd = HomeLayout::from_value(&odd, &catalog).unwrap();
        assert_eq!((odd.card("chat").unwrap().x, odd.card("chat").unwrap().w), (7, 5));
    }

    #[test]
    fn place_moves_and_resizes_a_card_in_one_step() {
        let catalog = Catalog::phone();
        let start = catalog.default.clone();
        let next = start.apply(&place("timeline", 0, 2, 8), &catalog).unwrap();
        assert_eq!(next.cards[0].id, "timeline");
        assert_eq!((next.cards[0].x, next.cards[0].w), (2, 8));
        assert_eq!(next.cards.len(), start.cards.len());
        // Its column for an older build: the middle (column 6) is in the first.
        assert_eq!(next.cards[0].lane, 0);
        // Kept inside the grid: a width of 1 to 12, starting where it fits.
        let clamped = start.apply(&place("chat", 99, 11, 40), &catalog).unwrap();
        let chat = clamped.cards.last().unwrap();
        assert_eq!((chat.id.as_str(), chat.x, chat.w), ("chat", 0, 12));
        assert!(!chat.wide, "chat can't be wide, even across every column");
        let narrow = start.apply(&place("chat", 1, 11, 0), &catalog).unwrap();
        assert_eq!((narrow.card("chat").unwrap().x, narrow.card("chat").unwrap().w), (11, 1));
        // Wide for an older build: every column, on a card that can be wide.
        let wide = start.apply(&place("notifications", 6, 0, 12), &catalog).unwrap();
        assert!(wide.card("notifications").unwrap().wide);
        let back = wide.apply(&place("notifications", 6, 0, 7), &catalog).unwrap();
        assert!(!back.card("notifications").unwrap().wide);
        // With a size, both at once.
        let sized = Op::Place { card: "chat".into(), index: 7, x: 7, w: 5, size: Some(Size::L) };
        let sized = start.apply(&sized, &catalog).unwrap();
        assert_eq!(sized.card("chat").unwrap().size, Size::L);
        // Refused: where it already is, a size it doesn't have, a hidden card.
        let at = start.index_of("chat").unwrap();
        assert_eq!(start.apply(&place("chat", at, 7, 5), &catalog), None);
        let bad = Op::Place { card: "typeOnPhone".into(), index: 0, x: 0, w: 6, size: Some(Size::L) };
        assert_eq!(start.apply(&bad, &catalog), None);
        let hidden = start.apply(&Op::Hide { card: "chat".into() }, &catalog).unwrap();
        assert_eq!(hidden.apply(&place("chat", 0, 0, 6), &catalog), None);
    }

    #[test]
    fn columns_and_bands_ops_dont_apply_to_a_grid_and_place_only_to_one() {
        let catalog = Catalog::phone();
        let grid = catalog.default.clone();
        for op in [
            Op::Move { card: "chat".into(), dir: Dir::Up, lanes: 2 },
            Op::MoveTo { card: "chat".into(), index: 0, lane: 0 },
            Op::SetWide { card: "notifications".into(), on: true },
        ] {
            assert_eq!(grid.apply(&op, &catalog), None, "{op:?}");
        }
        assert_eq!(in_lanes(grid.clone()).apply(&place("chat", 0, 0, 6), &catalog), None);
        // The rest work on both.
        assert!(grid.apply(&Op::SetSize { card: "chat".into(), size: Size::L }, &catalog).is_some());
        assert!(grid.apply(&Op::StepSize { card: "chat".into(), by: -1 }, &catalog).is_some());
        assert!(grid.apply(&Op::SetAutoHide { card: "nowPlaying".into(), on: false }, &catalog).is_some());
    }

    #[test]
    fn empty_grid_columns_survive_hiding_and_restoring_cards() {
        let catalog = Catalog::phone();
        let mut layout = catalog.default.clone();
        for card in &catalog.default.cards {
            if catalog.spec(&card.id).unwrap().hideable {
                layout = layout.apply(&Op::Hide { card: card.id.clone() }, &catalog).unwrap();
            }
        }
        // Only the phone and full-width live cards remain. Leave room on
        // either side of the phone and between it and the restored chat.
        let layout = layout.apply(&place("device", 0, 1, 3), &catalog).unwrap();
        let layout = from_json(&to_json(&layout), &catalog).unwrap();
        let device = layout.card("device").unwrap();
        assert_eq!((device.x, device.w), (1, 3));
        let restored =
            layout.apply(&Op::Show { card: "chat".into(), lane: 0, x: Some(6) }, &catalog).unwrap();
        assert_eq!(restored.card("device"), Some(device));
        let chat = restored.card("chat").unwrap();
        assert_eq!((chat.x, chat.w), (6, 5));
        assert_eq!(from_json(&to_json(&restored), &catalog), Some(restored));
    }

    #[test]
    fn a_card_shown_again_on_a_grid_goes_last_with_its_width() {
        let catalog = Catalog::phone();
        let start = catalog.default.apply(&place("chat", 1, 3, 4), &catalog).unwrap();
        let hidden = start.apply(&Op::Hide { card: "chat".into() }, &catalog).unwrap();
        let back = hidden.apply(&Op::Show { card: "chat".into(), lane: 0, x: Some(10) }, &catalog).unwrap();
        let chat = back.cards.last().unwrap();
        assert_eq!((chat.id.as_str(), chat.hidden, chat.x, chat.w), ("chat", false, 8, 4));
        let kept = hidden.apply(&Op::Show { card: "chat".into(), lane: 0, x: None }, &catalog).unwrap();
        assert_eq!((kept.card("chat").unwrap().x, kept.card("chat").unwrap().w), (3, 4));
    }

    #[test]
    fn grid_layouts_round_trip_and_read_the_ops_the_page_sends() {
        let catalog = Catalog::phone();
        let layout = catalog.default.apply(&place("timeline", 0, 0, 12), &catalog).unwrap();
        let text = to_json(&layout);
        assert!(text.contains("\"grid\":12"));
        assert_eq!(from_json(&text, &catalog), Some(layout));
        assert_eq!(
            op_from_json(r#"{"op":"place","card":"chat","index":2,"x":3,"w":4}"#),
            Some(place("chat", 2, 3, 4))
        );
        assert_eq!(
            op_from_json(r#"{"op":"place","card":"chat","index":2,"x":3,"w":4,"size":"l"}"#),
            Some(Op::Place { card: "chat".into(), index: 2, x: 3, w: 4, size: Some(Size::L) })
        );
        assert_eq!(
            op_from_json(r#"{"op":"show","card":"chat","lane":0,"x":5}"#),
            Some(Op::Show { card: "chat".into(), lane: 0, x: Some(5) })
        );
        assert_eq!(
            op_from_json(r#"{"op":"show","card":"chat","lane":1}"#),
            Some(Op::Show { card: "chat".into(), lane: 1, x: None })
        );
    }

    /// Saved and read back three times, as the PC does on every start: by
    /// itself (what the page sends back) and inside every phone's layouts
    /// (the settings file). Nothing changes on the way.
    fn assert_loads_as_saved(layout: &HomeLayout, catalog: &Catalog, what: &str) {
        let mut current = layout.clone();
        for round in 0..3 {
            let read = from_json(&to_json(&current), catalog)
                .unwrap_or_else(|| panic!("{what}: round {round} reads"));
            assert_eq!(spans(&read), spans(layout), "{what}: round {round}, columns");
            assert_eq!(read, *layout, "{what}: round {round}");
            current = read;
        }
        let mut store = HomeLayouts::default();
        store.set("a1", layout.clone());
        store.set(DEFAULT_PHONE, layout.clone());
        for round in 0..3 {
            let text = serde_json::to_string(&store).expect("layouts write");
            store = serde_json::from_str(&text).expect("layouts read");
            assert_eq!(store.get("a1", catalog), *layout, "{what}: settings round {round}");
            assert_eq!(store.get("b2", catalog), *layout, "{what}: settings round {round}, another phone");
        }
    }

    #[test]
    fn a_card_moved_to_the_first_column_stays_there_after_a_restart() {
        // #1196: a card the default has in the right column, moved to the
        // left edge, went back to the right after the app started again.
        let catalog = Catalog::phone();
        let mut layout = catalog.default.clone();
        for op in [place("phoneControls", 1, 0, 5), place("chat", 7, 0, 7), place("timeline", 8, 0, 4)] {
            layout = layout.apply(&op, &catalog).unwrap_or_else(|| panic!("{op:?} changes the layout"));
        }
        for id in ["phoneControls", "chat", "timeline"] {
            assert_eq!(layout.card(id).unwrap().x, 0, "{id} starts at the first column");
        }
        assert_loads_as_saved(&layout, &catalog, "moved to the first column");
        // A first column is written, so a build that still reads a missing
        // one as the default's keeps it too.
        let written: Value = serde_json::from_str(&to_json(&layout)).unwrap();
        assert!(written["cards"].as_array().unwrap().iter().all(|c| c.get("x").is_some()));

        // A layout saved before that (no "x" for the first column) loads as it looked.
        let mut old = serde_json::to_value(&layout).unwrap();
        for card in old["cards"].as_array_mut().unwrap() {
            if card["x"] == 0 {
                card.as_object_mut().unwrap().remove("x");
            }
        }
        assert_eq!(HomeLayout::from_value(&old, &catalog), Some(layout.clone()));
        // A hidden card keeps its first column too, for when it comes back.
        let hidden = layout.apply(&Op::Hide { card: "chat".into() }, &catalog).unwrap();
        assert_loads_as_saved(&hidden, &catalog, "hidden at the first column");
        let back = from_json(&to_json(&hidden), &catalog)
            .unwrap()
            .apply(&Op::Show { card: "chat".into(), lane: 0, x: None }, &catalog)
            .unwrap();
        assert_eq!((back.card("chat").unwrap().x, back.card("chat").unwrap().w), (0, 7));
    }

    #[test]
    fn every_card_at_every_column_loads_as_it_was_saved() {
        let catalog = Catalog::phone();
        for card in &catalog.default.cards {
            let index = catalog.default.index_of(&card.id).unwrap();
            let hideable = catalog.spec(&card.id).unwrap().hideable;
            for w in [1, 3, 4, 5, 6, 7, 11, 12] {
                for x in 0..=GRID_COLUMNS - w {
                    let placed = catalog
                        .default
                        .apply(&place(&card.id, index, x, w), &catalog)
                        .unwrap_or_else(|| catalog.default.clone());
                    assert_eq!((placed.card(&card.id).unwrap().x, placed.card(&card.id).unwrap().w), (x, w));
                    let what = format!("{} at {x} across {w}", card.id);
                    assert_loads_as_saved(&placed, &catalog, &what);
                    if hideable {
                        let hidden = placed.apply(&Op::Hide { card: card.id.clone() }, &catalog).unwrap();
                        assert_loads_as_saved(&hidden, &catalog, &format!("{what}, hidden"));
                    }
                }
            }
        }
    }

    #[test]
    fn a_home_with_every_kind_of_card_loads_and_saves_unchanged() {
        let catalog = Catalog::phone();
        let mut layout = HomeLayout { columns: 3, ..catalog.default.clone() };
        for op in [
            // The phone card Small: Now playing shows as its own card.
            Op::SetSize { card: "device".into(), size: Size::S },
            Op::SetAutoHide { card: "nowPlaying".into(), on: false },
            place("nowPlaying", 1, 0, 12),
            Op::SetItems { card: "quickActions".into(), items: vec!["webcam".into(), "mirror".into()] },
            Op::Place { card: "phoneControls".into(), index: 0, x: 0, w: 6, size: Some(Size::L) },
            place("typeOnPhone", 3, 9, 3),
            place("timeline", 2, 0, 3),
            Op::StepSize { card: "notifications".into(), by: 1 },
            // Off Home, and the card that only shows while a device is near.
            Op::Hide { card: "chat".into() },
            Op::Hide { card: "localSend".into() },
        ] {
            layout = layout.apply(&op, &catalog).unwrap_or_else(|| panic!("{op:?} changes the layout"));
        }
        // Folded on the phone, and a card an update added that edit mode hasn't shown.
        layout.cards.iter_mut().find(|c| c.id == "notifications").unwrap().folded = true;
        layout.cards.iter_mut().find(|c| c.id == "typeOnPhone").unwrap().fresh = true;
        assert_loads_as_saved(&layout, &catalog, "every kind of card");

        // The same with the phone card Medium, where the player folds into it
        // (the page does that; the saved card stays as it is), and with Now
        // playing hiding while nothing plays.
        let folded = layout
            .apply(&Op::SetSize { card: "device".into(), size: Size::M }, &catalog)
            .and_then(|l| l.apply(&Op::SetAutoHide { card: "nowPlaying".into(), on: true }, &catalog))
            .unwrap();
        assert_eq!(spans(&folded), spans(&layout), "folding the player moves nothing");
        assert_loads_as_saved(&folded, &catalog, "player in the phone card");
    }

    #[test]
    fn a_change_to_one_card_leaves_the_others_where_they_are() {
        let catalog = Catalog::phone();
        let start = catalog
            .default
            .apply(&place("chat", 7, 0, 7), &catalog)
            .and_then(|l| l.apply(&place("phoneControls", 1, 0, 5), &catalog))
            .unwrap();
        let others = |l: &HomeLayout, id: &str| -> Vec<String> {
            l.cards.iter().filter(|c| c.id != id).map(|c| format!("{} {} {}", c.id, c.x, c.w)).collect()
        };
        for (id, op) in [
            ("notifications", Op::SetSize { card: "notifications".into(), size: Size::L }),
            ("timeline", Op::StepSize { card: "timeline".into(), by: -1 }),
            ("nowPlaying", Op::SetAutoHide { card: "nowPlaying".into(), on: false }),
            ("quickActions", Op::SetItems { card: "quickActions".into(), items: vec!["mirror".into()] }),
            ("localSend", Op::Hide { card: "localSend".into() }),
            ("typeOnPhone", place("typeOnPhone", 0, 2, 4)),
        ] {
            let next = start.apply(&op, &catalog).unwrap_or_else(|| panic!("{op:?} changes the layout"));
            assert_eq!(others(&next, id), others(&start, id), "{op:?}");
            let read = from_json(&to_json(&next), &catalog).unwrap();
            assert_eq!(others(&read, id), others(&start, id), "{op:?}, saved and read");
        }
    }

    #[test]
    fn one_phones_change_leaves_the_other_phones_alone() {
        let catalog = Catalog::phone();
        let round_trip = |store: &HomeLayouts| -> HomeLayouts {
            serde_json::from_str(&serde_json::to_string(store).unwrap()).unwrap()
        };
        let mut store = HomeLayouts::default();
        let a1 = catalog.default.apply(&place("chat", 7, 0, 7), &catalog).unwrap();
        let b2 = catalog.default.apply(&Op::Hide { card: "timeline".into() }, &catalog).unwrap();
        store.set("a1", a1.clone());
        store.set("b2", b2.clone());

        let a1_next = a1.apply(&place("phoneControls", 1, 0, 5), &catalog).unwrap();
        store.set("a1", a1_next.clone());
        let mut store = round_trip(&store);
        assert_eq!(store.get("a1", &catalog), a1_next);
        assert_eq!(store.get("b2", &catalog), b2, "b2 keeps its own");
        assert_eq!(store.get("c3", &catalog), catalog.default, "a phone without one keeps the default");

        // "Use for all phones" is the one change that reaches every phone.
        store.use_for_all("a1", &["b2".to_owned()], &catalog);
        let mut store = round_trip(&store);
        for phone in ["a1", "b2", "c3"] {
            assert_eq!(store.get(phone, &catalog), a1_next, "{phone} uses a1's Home");
        }
        // After that, changing one phone gives it its own: the rest keep the shared one.
        let b2_own = store.get("b2", &catalog).apply(&place("typeOnPhone", 5, 0, 3), &catalog).unwrap();
        store.set("b2", b2_own.clone());
        let mut store = round_trip(&store);
        assert_eq!(store.get("b2", &catalog), b2_own);
        assert_eq!(store.get("a1", &catalog), a1_next);
        assert_eq!(store.get("c3", &catalog), a1_next);
        // Edit mode dropping New pills on a phone without its own touches only pills.
        store.layouts.get_mut(DEFAULT_PHONE).unwrap().cards[0].fresh = true;
        assert!(store.clear_fresh("a1"));
        assert_eq!(round_trip(&store).get("a1", &catalog), a1_next);
        assert!(!store.layouts.contains_key("a1"));
    }

    #[test]
    fn the_catalog_json_names_every_card_and_the_default() {
        let parsed: Value = serde_json::from_str(&catalog_json(&Catalog::phone())).unwrap();
        assert_eq!(parsed["cards"].as_array().unwrap().len(), 12);
        assert_eq!(parsed["cards"][0]["id"], "device");
        assert_eq!(parsed["default"]["cards"][0]["id"], "call");
        assert_eq!(parsed["maxLanes"], 3);
        assert_eq!(parsed["cards"][1]["autoHide"], true);
        assert_eq!(parsed["cards"][0]["hideable"], false);
        assert_eq!(parsed["gridColumns"], 12);
        assert_eq!(parsed["cardMinWidth"], 240.0);
        assert_eq!(parsed["default"]["grid"], 12);
    }

    #[test]
    fn the_live_cards_start_at_the_top_across_every_column_and_cant_be_hidden() {
        let catalog = Catalog::phone();
        let first: Vec<&str> = catalog.default.cards[..LIVE.len()].iter().map(|c| c.id.as_str()).collect();
        assert_eq!(first, LIVE);
        for id in LIVE {
            let card = catalog.default.card(id).unwrap();
            assert_eq!((card.x, card.w, card.wide), (0, GRID_COLUMNS, true), "{id}");
            assert!(!catalog.spec(id).unwrap().hideable, "{id}");
            assert_eq!(catalog.default.apply(&Op::Hide { card: id.into() }, &catalog), None, "{id}");
        }
        // Saved as hidden (by hand, say), they still show.
        let text =
            to_json(&catalog.default).replace(r#""id":"transfers""#, r#""id":"transfers","hidden":true"#);
        assert!(!from_json(&text, &catalog).unwrap().card("transfers").unwrap().hidden);
    }

    #[test]
    fn the_live_cards_move_and_resize_like_the_others() {
        let catalog = Catalog::phone();
        let start = catalog.default.clone();
        // Under the notifications, in the first column.
        let at = start.index_of("notifications").unwrap();
        let moved = start.apply(&place("transfers", at, 0, 7), &catalog).unwrap();
        assert_eq!(moved.index_of("transfers"), Some(at));
        let transfers = moved.card("transfers").unwrap();
        assert_eq!((transfers.x, transfers.w, transfers.lane, transfers.wide), (0, 7, 0, false));
        // The others stay where they were.
        let others = |l: &HomeLayout| -> Vec<String> {
            l.cards
                .iter()
                .filter(|c| c.id != "transfers")
                .map(|c| format!("{} {} {}", c.id, c.x, c.w))
                .collect()
        };
        assert_eq!(others(&moved), others(&start));
        assert_loads_as_saved(&moved, &catalog, "transfers moved");
        // Every column again: wide for an older build.
        let back = moved.apply(&place("transfers", 0, 0, 12), &catalog).unwrap();
        assert!(back.card("transfers").unwrap().wide);
        // Their sizes: transfers and the webcam have Small;
        // the call has one size.
        for id in ["webcam", "transfers"] {
            let small = start.apply(&Op::SetSize { card: id.into(), size: Size::S }, &catalog).unwrap();
            assert_eq!(small.card(id).unwrap().size, Size::S, "{id}");
            assert_eq!(start.apply(&Op::SetSize { card: id.into(), size: Size::L }, &catalog), None, "{id}");
        }
        assert_eq!(start.apply(&Op::StepSize { card: "call".into(), by: -1 }, &catalog), None);
        assert_eq!(start.apply(&Op::StepSize { card: "call".into(), by: 1 }, &catalog), None);
        let narrow = start.apply(&place("call", 0, 7, 5), &catalog).unwrap();
        assert_eq!((narrow.card("call").unwrap().x, narrow.card("call").unwrap().w), (7, 5));
    }

    #[test]
    fn a_home_saved_before_the_live_cards_gets_them_at_the_top_and_keeps_the_rest() {
        let catalog = Catalog::phone();
        // A Home from the release before, arranged on the grid: the phone
        // controls moved to the left and the chat made wider.
        let saved = json!({ "v": 1, "columns": 2, "weights": { "2": [3, 2], "3": [2, 1, 1] }, "grid": 12, "cards": [
            { "id": "device", "lane": 0, "size": "m", "x": 0, "w": 7 },
            { "id": "phoneControls", "lane": 0, "size": "l", "x": 0, "w": 5,
              "items": ["dnd", "torch", "wifi", "bt", "loc", "hotspot", "speaker", "playOnPhone", "phoneSound"] },
            { "id": "nowPlaying", "lane": 0, "size": "m", "autoHide": true, "x": 0, "w": 7 },
            { "id": "quickActions", "lane": 0, "size": "m", "items": ["mirror", "sendFiles"], "x": 0, "w": 7 },
            { "id": "localSend", "lane": 0, "size": "m", "x": 0, "w": 7 },
            { "id": "typeOnPhone", "lane": 1, "size": "s", "x": 7, "w": 5 },
            { "id": "notifications", "lane": 0, "size": "m", "x": 0, "w": 7 },
            { "id": "chat", "lane": 1, "size": "m", "x": 5, "w": 7 },
            { "id": "timeline", "lane": 1, "size": "m", "hidden": true, "x": 7, "w": 5 }
        ] });
        let layout = HomeLayout::from_value(&saved, &catalog).unwrap();
        assert_eq!(
            spans(&layout),
            [
                "call 0 12",
                "webcam 0 12",
                "transfers 0 12",
                "device 0 7",
                "phoneControls 0 5",
                "nowPlaying 0 7",
                "quickActions 0 7",
                "localSend 0 7",
                "typeOnPhone 7 5",
                "notifications 0 7",
                "chat 5 7",
                "timeline 7 5",
            ]
        );
        // The live cards are new (a pill in Customize); the saved cards are as they were.
        for card in &layout.cards {
            assert_eq!(card.fresh, LIVE.contains(&card.id.as_str()), "{}", card.id);
        }
        let kept = HomeLayout { cards: layout.cards[LIVE.len()..].to_vec(), ..layout.clone() };
        assert_eq!(
            serde_json::to_value(&kept).unwrap()["cards"],
            saved["cards"],
            "the saved cards load unchanged"
        );
        assert_eq!(layout.card("phoneControls").unwrap().size, Size::L);
        assert!(layout.card("timeline").unwrap().hidden);
        assert_loads_as_saved(&layout, &catalog, "saved before the live cards");

        // Saved in columns (before the grid): the live cards make a band above them.
        let lanes = json!({ "v": 1, "columns": 2, "cards": [
            { "id": "notifications", "lane": 0, "size": "m", "wide": true },
            { "id": "device", "lane": 0, "size": "m" },
            { "id": "chat", "lane": 1, "size": "m" }
        ] });
        let layout = HomeLayout::from_value(&lanes, &catalog).unwrap();
        let ids: Vec<&str> = layout.cards.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids[..LIVE.len() + 1], ["call", "webcam", "transfers", "notifications"]);
        for id in LIVE {
            assert_eq!((layout.card(id).unwrap().x, layout.card(id).unwrap().w), (0, GRID_COLUMNS), "{id}");
        }
        assert_eq!((layout.card("device").unwrap().x, layout.card("device").unwrap().w), (0, 7));
        assert_eq!((layout.card("chat").unwrap().x, layout.card("chat").unwrap().w), (7, 5));
    }

    #[test]
    fn a_home_with_the_live_cards_moved_loads_as_it_was_saved() {
        let catalog = Catalog::phone();
        let mut layout = catalog.default.clone();
        for op in [
            place("transfers", 11, 7, 5),
            Op::SetSize { card: "transfers".into(), size: Size::S },
            place("call", 4, 0, 7),
            Op::SetSize { card: "webcam".into(), size: Size::S },
        ] {
            layout = layout.apply(&op, &catalog).unwrap_or_else(|| panic!("{op:?} changes the layout"));
        }
        assert_loads_as_saved(&layout, &catalog, "live cards moved");
        // Once Customize has shown the New pills, they're gone for good.
        let mut seen = HomeLayout::from_value(&serde_json::to_value(&layout).unwrap(), &catalog).unwrap();
        seen.cards.iter_mut().for_each(|c| c.fresh = true);
        assert!(seen.clear_fresh());
        assert_eq!(seen, layout);
    }

    #[test]
    fn legacy_saved_layout_drops_removed_send_queue_card() {
        let catalog = Catalog::phone();
        let saved = json!({ "v": 1, "columns": 2, "grid": 12, "cards": [
            { "id": "sendQueue", "lane": 0, "size": "m", "x": 0, "w": 12 },
            { "id": "device", "lane": 0, "size": "m", "x": 0, "w": 7 }
        ] });
        let layout = HomeLayout::from_value(&saved, &catalog).unwrap();
        assert!(layout.card("sendQueue").is_none());
        assert!(layout.card("device").is_some());
    }
}
