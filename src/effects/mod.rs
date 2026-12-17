//! Pick outcomes measured for 0.115.0 only. Each prediction runs on a private
//! seat snapshot. Previewing one option must never advance a sibling stream.
use crate::catalog::{Party, Version};
use crate::rng::{Dice, rank, unit};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

mod ancient;
mod catalog;
pub use catalog::{catalog, lookup, offer_ids};
pub use opening::Step;
pub mod events;
pub use ancient::{ANCIENTS, MAX_OFFSET, Offer, gates};
mod opening;
pub use opening::{Group, Outcome};
#[cfg(test)]
mod tests;

type Id = &'static str;
type Map<'a, V> = BTreeMap<&'a str, V>;
#[derive(Deserialize)]
struct Card<'a>(#[serde(borrow)] &'a str, &'a str, u8, u8, &'a str);

#[derive(Deserialize)]
struct Tables<'a> {
    #[serde(borrow)]
    heroes: [&'a str; 6],
    cards: Map<'a, Vec<Card<'a>>>,
    deck: Map<'a, Vec<&'a str>>,
    potions: Map<'a, Vec<(&'a str, &'a str, u8)>>,
    shared: Map<'a, Vec<(&'a str, u8)>>,
    personal: Map<'a, Map<'a, Vec<&'a str>>>,
    neow: Vec<&'a str>,
    curse: Vec<&'a str>,
    transform_curses: Vec<&'a str>,
    extra_sources: Vec<&'a str>,
    unselectable: Vec<&'a str>,
    ancients: Map<'a, Vec<Vec<&'a str>>>,
    tome: Map<'a, &'a str>,
}
static DATA: LazyLock<Tables<'static>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../data/effects115.json")).expect("invalid 0.115.0 pools")
});

/// One public identifier can have different spellings in the original catalog
/// and the measured tables. Preserve measured order even for names with aliases.
pub(crate) fn same_id(a: &str, b: &str) -> bool {
    let clean = |c: &u8| *c != b'_';
    a.bytes()
        .filter(clean)
        .map(|c| c.to_ascii_uppercase())
        .eq(b.bytes().filter(clean).map(|c| c.to_ascii_uppercase()))
}

#[derive(Clone, Copy)]
pub struct Seat {
    base: u64,
    slot: usize,
    multi: bool,
    asc: u8,
    hero: Id,
    heroes: usize,
    levels: [u8; 6],
    colorless: u8,
    potions: u8,
    relics: u8,
}

impl Seat {
    pub fn new(party: &Party, base: u64, slot: usize) -> Option<Self> {
        if party.version != Version::Beta115 {
            return None;
        }
        let name = party.players.get(slot)?;
        let i = DATA.heroes.iter().position(|h| same_id(h, name))?;
        // The legacy setting concerns the selected class only. Other classes
        // keep their full unlocks when Kaleidoscope borrows a card pool.
        let mut levels = [3; 6];
        levels[i] = party.card_unlocks.get(slot).copied().unwrap_or(3);
        Some(Self {
            base,
            slot,
            multi: party.multi(),
            asc: party.ascension,
            hero: DATA.heroes[i],
            levels,
            heroes: 6,
            colorless: 5,
            potions: 2,
            relics: 5,
        })
    }

    fn personal(self) -> u64 {
        self.base.wrapping_add(self.slot as u64)
    }

    fn other_classes(self) -> Vec<Id> {
        DATA.heroes[..self.heroes]
            .iter()
            .copied()
            .filter(|h| *h != self.hero)
            .collect()
    }

    fn cards(self, class: Id) -> impl Iterator<Item = &'static Card<'static>> {
        let level = DATA
            .heroes
            .iter()
            .position(|h| *h == class)
            .map_or(self.colorless, |i| self.levels[i]);
        DATA.cards[class].iter().filter(move |c| {
            c.2 <= level
                && (self.multi || c.3 == 0)
                && matches!(c.1, "Common" | "Uncommon" | "Rare")
        })
    }

    /// Predict the effect conditional on this choice being present. Callers
    /// intersect with the actual opening before treating it as a search hit.
    pub fn opening(self, key: &str) -> Option<Outcome> {
        self.opening_from(key, None)
    }

    /// A chosen starter affects New Leaf, including the nested Bone roll.
    /// An unavailable starter is not interchangeable with the default card.
    pub fn opening_from(self, key: &str, source: Option<&str>) -> Option<Outcome> {
        let id = DATA.neow.iter().copied().find(|k| same_id(k, key))?;
        if (!self.multi && id == "MASSIVE_SCROLL")
            || (self.multi && matches!(id, "WINGED_BOOTS" | "SILVER_CRUCIBLE"))
            || (self.heroes < 6 && id == "KALEIDOSCOPE")
        {
            return None;
        }
        let from = match source {
            Some(src) if src != "*" => Some(DATA.deck[self.hero].iter().copied().find(|item| {
                src.strip_suffix('*')
                    .map_or_else(|| *item == src, |prefix| item.starts_with(prefix))
            })?),
            _ => None,
        };
        let mut streams = Streams::new(self, Delta::default());
        Some(opening::resolve(self, &mut streams, id, from))
    }
}

struct Stream {
    dice: Dice,
    used: usize,
}
impl Stream {
    fn new(seed: u64, name: &str, start: usize) -> Self {
        let mut dice = Dice::stream(seed, name);
        dice.skip(start);
        Self { dice, used: 0 }
    }
    fn next(&mut self) -> u64 {
        self.used += 1;
        self.dice.draw()
    }
    fn skip(&mut self, n: usize) {
        self.dice.skip(n);
        self.used += n;
    }
    fn index(&mut self, n: usize) -> usize {
        rank(self.next(), n)
    }
    fn pick<T: Copy>(&mut self, pool: &[T]) -> T {
        pool[self.index(pool.len())]
    }
    fn shuffle<T>(&mut self, pool: &mut [T]) {
        // Even a one-element pool consumes exactly one parent draw.
        let mut child = Dice::new(self.next());
        for end in (1..pool.len()).rev() {
            pool.swap(end, rank(child.draw(), end + 1));
        }
    }
}

#[derive(Clone, Copy, Default, Debug, Serialize)]
pub struct Delta {
    #[serde(rename = "Rewards", skip_serializing_if = "is_zero")]
    pub r: usize,
    #[serde(rename = "Transformations", skip_serializing_if = "is_zero")]
    pub t: usize,
    #[serde(rename = "NonCombatGeneration", skip_serializing_if = "is_zero")]
    pub g: usize,
}
fn is_zero(n: &usize) -> bool {
    *n == 0
}

struct Streams {
    r: Stream,
    g: Stream,
    t: Stream,
}
impl Streams {
    fn new(ctx: Seat, before: Delta) -> Self {
        let seed = ctx.personal();
        Self {
            r: Stream::new(seed, "rewards", before.r),
            g: Stream::new(seed, "non_combat_generation", before.g),
            t: Stream::new(seed, "transformations", before.t),
        }
    }
    fn delta(&self) -> Delta {
        Delta {
            r: self.r.used,
            g: self.g.used,
            t: self.t.used,
        }
    }
}
