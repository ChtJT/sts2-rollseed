//! First normal Act 1 merchant. This is a snapshot before purchases, discounts
//! from owned relics, restocking and other route-specific effects.
use crate::{
    catalog::{MerchantPools, Pools, TIERS},
    engine::{Run, potion_tier, relic_tier},
    rng::Dice,
};
use serde::Serialize;
use std::cell::OnceCell;

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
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
    let tiers = [relic_tier(rng), relic_tier(rng)];
    let ids = run.shop_relics(seat, tiers, &data.excluded);
    std::array::from_fn(|slot| {
        let base = if slot == 2 {
            200
        } else {
            [175, 225, 275][tiers[slot]]
        };
        Item::new(ids[slot], price(rng, base, 0.15))
    })
}

fn potions(rng: &mut Dice, pool: &'static Pools) -> [Item; 3] {
    let mut used = [(0, 0); 3];
    std::array::from_fn(|slot| {
        let tier = potion_tier(rng);
        let choices = &pool[TIERS[tier]];
        let index = rng.excluding(choices.len(), tier, &used[..slot]);
        used[slot] = (tier, index);
        Item::new(&choices[index], [50, 75, 100][tier])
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
        run.with_fights(seat, after as usize, |fights| {
            fights[after as usize - 1].rarity_after
        })
    };
    let rare = pity
        + if run.party.ascension >= 7 {
            0.045
        } else {
            0.09
        };
    let pool = run.party.shop_cards(seat);
    let neutral = if run.party.multi() {
        &data.multi
    } else {
        &data.solo
    };
    let mut previous = [(0, 0); 1];
    let mut bases = [0; 7];
    let mut result = std::array::from_fn(|slot| {
        let (id, base) = if slot < 5 {
            let roll = rng.fraction();
            let tier = if roll < rare {
                2
            } else if roll < rare + 0.37 || slot == 4 {
                1
            } else {
                0
            };
            // Two attacks, two skills, one power. Only the second card
            // of a pair can repeat the previous card of the same type.
            let choices = &pool[slot / 2][tier];
            let index = rng.excluding(choices.len(), tier, &previous[..slot % 2]);
            previous[0] = (tier, index);
            (choices[index].as_str(), [50, 75, 150][tier])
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

pub(crate) enum Section {
    Relics,
    Potions,
    Cards,
}

#[derive(Default)]
pub(crate) struct Shelves {
    relics: OnceCell<[Item; 3]>,
    potions: OnceCell<[Item; 3]>,
    cards: OnceCell<[Item; 7]>,
}

impl Shelves {
    // Two rarity rolls and three price rolls precede potions. Each of the
    // three potions then consumes two draws. Neither needs card reward odds.
    pub fn items(&self, run: &Run<'_>, seat: usize, personal: u64, section: Section) -> &[Item] {
        let data = run.party.version.data();
        let Some(stock) = data.merchant.as_ref() else {
            return &[];
        };
        match section {
            Section::Relics => self.relics.get_or_init(|| {
                relics(
                    &mut Dice::stream(personal, "shops").rounded(run.party.version.rounded()),
                    run,
                    seat,
                    stock,
                )
            }),
            Section::Potions => self.potions.get_or_init(|| {
                let mut rng = Dice::stream(personal, "shops").rounded(run.party.version.rounded());
                rng.skip(5);
                potions(&mut rng, &data.roster[&run.party.players[seat]].potions)
            }),
            Section::Cards => self.cards.get_or_init(|| {
                let mut rng = Dice::stream(personal, "shops").rounded(run.party.version.rounded());
                rng.skip(5 + 6);
                cards(
                    &mut rng,
                    run,
                    seat,
                    stock,
                    run.party.shop_after.unwrap_or(1),
                )
            }),
        }
    }

    pub fn inventory(&self, run: &Run<'_>, seat: usize, personal: u64) -> Inventory {
        let get = |section| self.items(run, seat, personal, section);
        Inventory {
            after: run.party.shop_after.unwrap_or(1),
            relics: get(Section::Relics).try_into().expect("three relics"),
            potions: get(Section::Potions).try_into().expect("three potions"),
            cards: get(Section::Cards).try_into().expect("seven cards"),
            removal: if run.party.ascension >= 6 { 100 } else { 75 },
        }
    }
}
