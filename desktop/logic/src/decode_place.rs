// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! Where a stream is decoded on a PC with more than one graphics card (#1822).
//! The card that draws the window shows its own pictures without a copy. One
//! decoded on another card goes through the processor to get there.
//!
//! Cards go by their LUID, the number Windows gives each of them.

/// Where a decoder can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Card(u64),
    Processor,
}

/// What draws the window the pictures are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drawing {
    /// This card, or Windows' own renderer, which has a LUID too but isn't
    /// among the cards.
    Card(u64),
    /// Nothing was drawn yet. Qt takes the first card, so that one counts.
    NotYet,
    /// The processor, as asked for.
    Processor,
    /// The processor, because the graphics driver doesn't work.
    DriverFailed,
}

/// Up to this many pixels the processor decodes a stream about as fast as its
/// pictures come back from another card, and that card can stay asleep.
const PROCESSOR_UP_TO: u64 = 1920 * 1200;

/// The places to try for a stream of `size`, best first. `cards` are the PC's
/// in Windows' order, without its own renderer.
pub fn places(cards: &[u64], drawing: Drawing, size: (u32, u32)) -> Vec<Place> {
    if drawing == Drawing::DriverFailed {
        return vec![Place::Processor];
    }
    let home = match drawing {
        // With one card there's nothing to choose.
        _ if cards.len() < 2 => None,
        Drawing::Card(card) => cards.contains(&card).then_some(card),
        Drawing::NotYet => cards.first().copied(),
        Drawing::Processor | Drawing::DriverFailed => None,
    };
    let mut places: Vec<Place> =
        cards.iter().filter(|&&c| Some(c) != home).map(|&c| Place::Card(c)).collect();
    let small = u64::from(size.0) * u64::from(size.1) <= PROCESSOR_UP_TO;
    // Without a card of its own, every picture is copied anyway.
    let processor_at = if home.is_some() && small { 0 } else { places.len() };
    places.insert(processor_at, Place::Processor);
    if let Some(home) = home {
        places.insert(0, Place::Card(home));
    }
    places
}

/// Whether a decoder at `now`, chosen from `before`, stays where it is when the
/// places are `next`. `fits` is whether it can decode the stream's size.
pub fn stays(now: Place, before: &[Place], next: &[Place], fits: bool) -> bool {
    fits && (next.first() == Some(&now) || before == next)
}

/// Whether the window can show what `decoder` decodes without a copy.
pub fn shares(decoder: Place, drawing: Drawing) -> bool {
    match (decoder, drawing) {
        (Place::Card(on), Drawing::Card(draws)) => on == draws,
        // Tried: the window says when it can't.
        (Place::Card(_), Drawing::NotYet) => true,
        _ => false,
    }
}

/// Makes a decoder: with `card` while the cards may be used, else with
/// `processor`. Where the processor has none, the card is still better than no
/// picture.
pub fn make<D, E>(
    cards: bool,
    card: impl FnOnce() -> Result<D, E>,
    processor: impl FnOnce() -> Result<D, E>,
) -> Result<D, E> {
    if cards {
        return card();
    }
    processor().or_else(|error| card().map_err(|_| error))
}

/// Whether changing a decoder can hang in a graphics driver: one that's on a
/// card is let go there, wherever the next goes (`cards`). `now` is whether it's
/// on a card, `None` while it can't say yet.
pub fn touches_card(cards: bool, now: Option<bool>) -> bool {
    cards || now != Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_decoder_on_the_processor_the_card_is_used_again() {
        let make = |cards, card, processor| super::make(cards, || card, || processor);
        assert_eq!(make(true, Ok("card"), Ok("processor")), Ok("card"));
        assert_eq!(make(false, Ok("card"), Ok("processor")), Ok("processor"));
        assert_eq!(make(false, Ok("card"), Err("none")), Ok("card"));
        assert_eq!(make(false, Err("no card"), Err("none")), Err("none"));
    }

    #[test]
    fn a_decoder_on_a_card_can_hang_there_while_the_cards_are_off() {
        assert!(touches_card(false, Some(true)), "it's flushed or let go on the card");
        assert!(touches_card(false, None));
        assert!(touches_card(true, Some(false)), "the next one may go to a card");
        assert!(!touches_card(false, Some(false)));
    }

    const INTEL: u64 = 0x9000;
    const NVIDIA: u64 = 36_044;
    /// Windows' own renderer, which draws in some remote sessions.
    const BASIC: u64 = 0x1234;
    const PHONE: (u32, u32) = (864, 1920);
    const SHARPER: (u32, u32) = (1840, 4096);
    const BOTH: [u64; 2] = [INTEL, NVIDIA];

    #[test]
    fn the_card_that_draws_comes_first() {
        use Place::{Card, Processor};
        for drawing in [Drawing::Card(INTEL), Drawing::NotYet] {
            assert_eq!(places(&BOTH, drawing, PHONE), [Card(INTEL), Processor, Card(NVIDIA)]);
            assert_eq!(places(&BOTH, drawing, SHARPER), [Card(INTEL), Card(NVIDIA), Processor]);
        }
        assert_eq!(places(&BOTH, Drawing::Card(NVIDIA), PHONE), [Card(NVIDIA), Processor, Card(INTEL)]);
    }

    #[test]
    fn one_card_goes_before_the_processor_whatever_draws() {
        for drawing in [Drawing::Card(INTEL), Drawing::Card(BASIC), Drawing::NotYet, Drawing::Processor] {
            for size in [(0, 0), PHONE, SHARPER] {
                assert_eq!(places(&[INTEL], drawing, size), [Place::Card(INTEL), Place::Processor]);
            }
        }
        assert_eq!(places(&[], Drawing::NotYet, PHONE), [Place::Processor]);
    }

    #[test]
    fn a_remote_session_without_a_card_keeps_windows_order() {
        for drawing in [Drawing::Card(BASIC), Drawing::Processor] {
            assert_eq!(
                places(&BOTH, drawing, PHONE),
                [Place::Card(INTEL), Place::Card(NVIDIA), Place::Processor]
            );
        }
    }

    #[test]
    fn a_driver_that_failed_isnt_asked_again() {
        assert_eq!(places(&BOTH, Drawing::DriverFailed, SHARPER), [Place::Processor]);
        assert_eq!(places(&[INTEL], Drawing::DriverFailed, PHONE), [Place::Processor]);
    }

    #[test]
    fn a_decoder_moves_only_for_a_reason() {
        let on = |drawing, size| places(&BOTH, drawing, size);
        let (intel, small) = (Place::Card(INTEL), on(Drawing::Card(INTEL), PHONE));
        let large = on(Drawing::Card(INTEL), SHARPER);
        // Another size on the card that draws, and on one that can't decode it.
        assert!(stays(intel, &small, &large, true));
        assert!(!stays(intel, &small, &large, false));
        // On the processor, since that card couldn't: not tried again for each new size.
        assert!(stays(Place::Processor, &small, &small, true));
        assert!(!stays(Place::Processor, &small, &large, true));
        // The window went to the other card.
        assert!(!stays(intel, &small, &on(Drawing::Card(NVIDIA), PHONE), true));
        // The first picture was drawn, on the card that was expected.
        assert!(stays(Place::Processor, &on(Drawing::NotYet, PHONE), &small, true));
        // One card: never.
        let one = places(&[INTEL], Drawing::NotYet, PHONE);
        assert!(stays(Place::Processor, &one, &places(&[INTEL], Drawing::Card(BASIC), SHARPER), true));
    }

    #[test]
    fn only_the_card_that_draws_shares_its_pictures() {
        assert!(shares(Place::Card(INTEL), Drawing::Card(INTEL)));
        assert!(shares(Place::Card(INTEL), Drawing::NotYet));
        assert!(!shares(Place::Card(NVIDIA), Drawing::Card(INTEL)));
        assert!(!shares(Place::Card(INTEL), Drawing::Processor));
        assert!(!shares(Place::Processor, Drawing::Card(INTEL)));
    }
}
