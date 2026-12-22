// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// What one kind of card can do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSpec {
    pub id: String,
    /// The sizes it's designed for, smallest first.
    pub sizes: Vec<Size>,
    #[serde(default)]
    pub wide: bool,
    #[serde(default = "yes")]
    pub hideable: bool,
    /// It has "Hide when nothing plays".
    #[serde(default)]
    pub auto_hide: bool,
    /// Everything "Choose what it shows" offers, or empty when it has no choice.
    #[serde(default)]
    pub items: Vec<String>,
}

fn yes() -> bool {
    true
}

impl CardSpec {
    pub(super) fn supports(&self, size: Size) -> bool {
        self.sizes.contains(&size)
    }

    /// The nearest size it has; between two, the smaller.
    pub(super) fn clamp(&self, size: Size) -> Size {
        self.sizes
            .iter()
            .copied()
            .min_by_key(|s| (s.rank().abs_diff(size.rank()), s.rank()))
            .unwrap_or(Size::M)
    }

    /// Known items only, each once, in the given order.
    pub(super) fn known_items<'a>(&self, wanted: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for item in wanted {
            if self.items.iter().any(|known| known == item) && !out.iter().any(|seen| seen == item) {
                out.push(item.to_owned());
            }
        }
        out
    }
}

/// The cards a kind of device's Home can have, and its default layout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub cards: Vec<CardSpec>,
    pub default: HomeLayout,
}

impl Catalog {
    /// A phone's Home on this PC. The phone comes first, across every column:
    /// its name, how it's connected, and the main actions (mirror, send
    /// files, send the clipboard). Under it, two columns: what plays, the
    /// other actions and the notifications; the phone's controls, typing,
    /// the chat and the timeline.
    ///
    /// The live cards (the call, the webcam, what's waiting to send and the
    /// transfers) show only while there's something to show. They sat above
    /// the cards before they could be arranged too, so they start there,
    /// across every column, and a layout saved before they could be arranged
    /// gets them there. They move and resize like the rest, but can't be
    /// hidden: what they show needs seeing.
    pub fn phone() -> Catalog {
        fn spec(id: &str, sizes: &[Size], wide: bool, hideable: bool, items: &[&str]) -> CardSpec {
            CardSpec {
                id: id.to_owned(),
                sizes: sizes.to_vec(),
                wide,
                hideable,
                auto_hide: false,
                items: items.iter().map(|&i| i.to_owned()).collect(),
            }
        }
        const SML: &[Size] = &[Size::S, Size::M, Size::L];
        const SM: &[Size] = &[Size::S, Size::M];
        const QUICK_ACTIONS: &[&str] = &[
            "mirror",
            "sendFiles",
            "sendClipboard",
            "findPhone",
            "continuity",
            "webcam",
            "openApp",
            "sendFolder",
        ];
        const PHONE_CONTROLS: &[&str] =
            &["dnd", "torch", "wifi", "bt", "loc", "hotspot", "speaker", "playOnPhone", "phoneSound"];

        let mut now_playing = spec("nowPlaying", SML, true, true, &[]);
        now_playing.auto_hide = true;
        let cards = vec![
            spec("device", SML, true, false, &[]),
            now_playing,
            spec("quickActions", SML, true, true, QUICK_ACTIONS),
            spec("phoneControls", SML, false, true, PHONE_CONTROLS),
            spec("typeOnPhone", &[Size::S, Size::M], false, true, &[]),
            spec("notifications", SML, true, true, &[]),
            spec("chat", SML, false, true, &[]),
            spec("timeline", SML, true, true, &[]),
            spec("localSend", &[Size::M], false, true, &[]),
            spec("call", &[Size::M], true, false, &[]),
            spec("webcam", SM, true, false, &[]),
            spec("transfers", SM, true, false, &[]),
        ];

        let mut default = HomeLayout {
            v: VERSION,
            columns: 2,
            weights: default_weights(),
            grid: 0,
            rev: 1,
            cards: phone_cards(true, PHONE_CONTROLS),
        };
        // The PC's Home is free-form: the same two columns, on the grid.
        default.place_unplaced();
        Catalog { cards, default }
    }

    /// The default from before the phone card was the hero (`rev` 0).
    pub(super) fn default_before_hero(&self) -> HomeLayout {
        let controls: Vec<&str> = self
            .spec("phoneControls")
            .map(|s| s.items.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let mut layout =
            HomeLayout { grid: 0, rev: 0, cards: phone_cards(false, &controls), ..self.default.clone() };
        layout.place_unplaced();
        layout
    }

    pub fn spec(&self, id: &str) -> Option<&CardSpec> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub(super) fn default_card(&self, id: &str) -> Option<&Card> {
        self.default.cards.iter().find(|c| c.id == id)
    }
}

/// What Quick actions showed until its main ones moved onto the phone card.
pub(super) const QUICK_ACTIONS_BEFORE_HERO: &[&str] =
    &["mirror", "sendFiles", "sendClipboard", "findPhone", "continuity", "webcam"];
/// What it shows since: the ones the phone card doesn't have.
pub(super) const QUICK_ACTIONS_SHOWN: &[&str] = &["findPhone", "continuity", "webcam"];

/// The default's cards, in order: with the phone card across every column
/// (`hero`), or in the first one as it was.
fn phone_cards(hero: bool, controls: &[&str]) -> Vec<Card> {
    let with_items = |mut card: Card, items: &[&str]| {
        card.items = Some(items.iter().map(|&i| i.to_owned()).collect());
        card
    };
    let wide = |id: &str| {
        let mut card = Card::new(id, 0, Size::M);
        card.wide = true;
        card
    };
    let mut player = Card::new("nowPlaying", 0, Size::M);
    player.auto_hide = true;
    vec![
        wide("call"),
        wide("webcam"),
        wide("transfers"),
        if hero { wide("device") } else { Card::new("device", 0, Size::M) },
        with_items(Card::new("phoneControls", 1, Size::M), controls),
        player,
        with_items(
            Card::new("quickActions", 0, Size::M),
            if hero { QUICK_ACTIONS_SHOWN } else { QUICK_ACTIONS_BEFORE_HERO },
        ),
        Card::new("localSend", 0, Size::M),
        Card::new("typeOnPhone", 1, Size::S),
        Card::new("notifications", 0, Size::M),
        Card::new("chat", 1, Size::M),
        Card::new("timeline", 1, Size::M),
    ]
}

/// A phone's Home catalog, built once.
pub fn phone_catalog() -> &'static Catalog {
    static PHONE: LazyLock<Catalog> = LazyLock::new(Catalog::phone);
    &PHONE
}

/// Today's side column is about a third of the page, so two columns start at 3:2.
fn default_weights() -> BTreeMap<String, Vec<u32>> {
    BTreeMap::from([("2".to_owned(), vec![3, 2]), ("3".to_owned(), vec![2, 1, 1])])
}
