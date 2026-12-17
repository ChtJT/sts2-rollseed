//! First normal Act 1 merchant. This is a snapshot before purchases, discounts
//! from owned relics, restocking and other route-specific effects.
use crate::{
    catalog::{MerchantPools, Pools, TIERS},
    engine::{Run, potion_tier, relic_tier},
    rng::Dice,
};
use serde::Serialize;

#[derive(Serialize, Debug, Clone, Copy)]
pub struct Item {
    pub id: &'static str,
    pub cost: u16,
    pub sale: bool,
}
impl Item {
    fn new(id: &'static str, cost: u16) -> Self {
        Self {
            id,
            cost,
            sale: false,
        }
    }
}

#[derive(Serialize, Debug)]
pub struct Inventory {
    pub after: u8,
    pub cards: [Item; 7],
    pub relics: [Item; 3],
    pub potions: [Item; 3],
    pub removal: u16,
}

fn price(rng: &mut Dice, base: u16, spread: f32) -> u16 {
    let scale = 1.0 - spread + 2.0 * spread * rng.fraction();
    (base as f32 * scale).round_ties_even() as u16
}

fn relics(rng: &mut Dice, run: &Run<'_>, seat: usize, data: &MerchantPools) -> [Item; 3] {
    let bags = run.bags(seat);
    let mut remaining = TIERS.map(|t| bags[t].iter().rev());
    let mut result = std::array::from_fn(|slot| {
        if slot == 2 {
            return Item::new(bags["Shop"][0], 200);
        }
        let tier = relic_tier(rng);
        // Shop stock draws from the back of the personal bag. The first two
        // relic slots can share a rarity, in which case the second continues
        // at the same cursor, including any ineligible entries already skipped.
        let id = remaining[tier]
            .find(|id| !data.excluded.iter().any(|x| x == **id))
            .expect("no eligible relic");
        Item::new(id, [175, 225, 275][tier])
    });
    for entry in &mut result {
        entry.cost = price(rng, entry.cost, 0.15);
    }
    result
}

fn take(rng: &mut Dice, choices: impl Iterator<Item = &'static str> + Clone) -> &'static str {
    let index = rng.index(choices.clone().count());
    choices.into_iter().nth(index).expect("empty merchant pool")
}

fn potions(rng: &mut Dice, pool: &'static Pools) -> [Item; 3] {
    let mut used = [""; 3];
    std::array::from_fn(|slot| {
        let tier = potion_tier(rng);
        let eligible = pool[tier]
            .iter()
            .map(String::as_str)
            .filter(|id| !used[..slot].contains(id));
        used[slot] = take(rng, eligible);
        let cost = match tier {
            "Common" => 50,
            "Uncommon" => 75,
            _ => 100,
        };
        Item::new(used[slot], cost)
    })
}

fn cards(
    rng: &mut Dice,
    run: &Run<'_>,
    seat: usize,
    data: &'static MerchantPools,
    after: u8,
) -> [Item; 7] {
    let pity = if after == 0 {
        -0.05
    } else {
        run.fights(seat)[after as usize - 1].rarity_after
    };
    let rare = pity
        + if run.party.ascension >= 7 {
            0.045
        } else {
            0.09
        };
    let pool = run.party.cards(seat);
    let neutral = if run.party.multi() {
        &data.multi
    } else {
        &data.solo
    };
    let mut used = [""; 5];
    let mut bases = [0; 7];
    let mut result = std::array::from_fn(|slot| {
        let (id, base) = if slot < 5 {
            let kind = ["Attack", "Attack", "Skill", "Skill", "Power"][slot];
            let roll = rng.fraction();
            let tier = if roll < rare {
                "Rare"
            } else if roll < rare + 0.37 || slot == 4 {
                "Uncommon"
            } else {
                "Common"
            };
            let eligible = pool[tier]
                .iter()
                .map(String::as_str)
                .filter(|id| data.types[*id] == kind && !used[..slot].contains(id));
            used[slot] = take(rng, eligible);
            let base = match tier {
                "Common" => 50,
                "Uncommon" => 75,
                _ => 150,
            };
            (used[slot], base)
        } else {
            let (tier, base) = if slot == 5 {
                ("Uncommon", 86)
            } else {
                ("Rare", 172)
            };
            let choices = &neutral[tier];
            (choices[rng.index(choices.len())].as_str(), base)
        };
        rng.draw(); // The upgrade roll is consumed even at zero chance.
        bases[slot] = base;
        Item::new(id, price(rng, base, 0.05))
    });
    // Discount is applied to a new price roll for one character card.
    let sale = rng.index(5);
    result[sale].sale = true;
    result[sale].cost = price(rng, bases[sale], 0.05) / 2;
    result
}

pub(crate) fn first(
    run: &Run<'_>,
    seat: usize,
    personal: u64,
    data: &'static MerchantPools,
) -> Inventory {
    let mut rng = Dice::stream(personal, "shops");
    let after = run.party.shop_after.unwrap_or(1);
    let deck = &run.party.version.data().roster[&run.party.players[seat]];
    Inventory {
        after,
        relics: relics(&mut rng, run, seat, data),
        potions: potions(&mut rng, &deck.potions),
        cards: cards(&mut rng, run, seat, data, after),
        removal: if run.party.ascension >= 6 { 100 } else { 75 },
    }
}
