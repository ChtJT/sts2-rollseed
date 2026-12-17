use crate::catalog::*;
use crate::merchant::{self, Inventory};
use crate::rng::{Dice, hash};
use serde::Serialize;
use std::{cell::OnceCell, collections::BTreeMap};

type Id = &'static str;
pub type Bags = BTreeMap<Id, Vec<Id>>;
pub type Offer = [Id; 3];

// In the beta builds each shuffle owns a child stream. Even shuffling
// a singleton (e.g. Darv) advances the parent by one draw.
fn shuffle<T>(version: Version, rng: &mut Dice, items: &mut [T]) {
    if version.split_shuffle() {
        Dice::new(rng.draw()).shuffle(items);
    } else {
        rng.shuffle(items);
    }
}

fn opening(personal: u64, party: &Party) -> Offer {
    let multi = party.multi();
    let mut rng = Dice::stream(personal, "NEOW");
    let curse = CURSES[rng.index(if multi { 9 } else { 10 })];
    let mut pool = [""; 16];
    let mut len = 0;
    for item in REGULAR {
        if positive_allowed(item, curse, multi) {
            pool[len] = item;
            len += 1;
        }
    }
    for pair in PAIRS {
        // Large Capsule suppresses a coin flip as well as both rewards.
        if positive_allowed(pair[0], curse, multi) {
            pool[len] = pair[rng.index(2)];
            len += 1;
        }
    }
    shuffle(party.version, &mut rng, &mut pool[..len]);
    [pool[0], pool[1], curse]
}

#[derive(Serialize, Debug)]
pub struct Battle {
    pub potion: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub potion_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gold: Option<u8>,
    pub cards: [Id; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_cards: Option<[Id; 3]>,
    #[serde(skip)]
    pub(crate) rarity_after: f32,
}

pub(crate) fn potion_tier(rng: &mut Dice) -> usize {
    let roll = rng.fraction();
    if roll < 0.10 {
        2
    } else if roll < 0.35 {
        1
    } else {
        0
    }
}

fn reward_cost(pick: &str, hero: &str) -> usize {
    match pick {
        "arcane_scroll" | "small_capsule" => 1,
        "large_capsule" => 2,
        "hefty_tablet" => 3,
        "scroll_boxes" if hero == "Defect" => 8,
        "lead_paperweight" | "scroll_boxes" => 6,
        "massive_scroll" => 9,
        "lost_coffer" => 11,
        "kaleidoscope" => 18,
        _ => 0,
    }
}

// Three consecutive ordinary encounters. Each prior card in a bundle is removed
// before the next index is sampled. Upgrade rolls consume draws even in Act 1.
fn rewards(personal: u64, party: &Party, seat: usize, granted: &[Id]) -> [Battle; 3] {
    let hero = &party.players[seat];
    let pool = party.cards(seat);
    let tiers = TIERS.map(|t| &pool[t]);
    let detailed = party.version.detailed_rewards();
    let statue = granted.contains(&"WhiteBeastStatue");
    let wheel = granted.contains(&"PrayerWheel");
    let aubergine = granted.contains(&"AmethystAubergine");
    let mut rng = Dice::stream(personal, "rewards");
    rng.skip(reward_cost(party.pick(seat), hero));
    let (base, step) = if party.ascension >= 7 {
        (0.0149_f32, 0.005)
    } else {
        (0.03, 0.01)
    };
    let mut pity = -0.05_f32;
    let mut chance = 0.4_f32;
    std::array::from_fn(|_| {
        // White Beast Statue skips the drop roll. A fixed gold payout still
        // consumes the normal gold draw. Potion type follows gold.
        let potion = statue || rng.fraction() < chance;
        if !statue {
            chance += if potion { -0.1 } else { 0.1 };
        }
        let amount = if party.ascension >= 3 {
            7 + rng.index(9)
        } else {
            10 + rng.index(11)
        };
        let gold = detailed.then_some(if aubergine { 15 } else { amount as u8 });
        let potion_id = if potion && detailed {
            let tier = potion_tier(&mut rng);
            let options = &party.version.data().roster[hero].potions[TIERS[tier]];
            Some(options[rng.index(options.len())].as_str())
        } else {
            if potion {
                rng.skip(2);
            }
            None
        };
        // Prayer Wheel offers two independently deduplicated bundles. Rarity
        // progress carries across both bundles and the next encounter.
        let mut bundle = || {
            let mut used = [(0, 0); 3];
            std::array::from_fn(|k| {
                let roll = rng.fraction();
                let rare = base + pity;
                let tier = if roll < rare {
                    2
                } else if roll < rare + 0.37 {
                    1
                } else {
                    0
                };
                pity = if tier == 2 { -0.05 } else { pity + step };
                let index = rng.excluding(tiers[tier].len(), tier, &used[..k]);
                used[k] = (tier, index);
                rng.draw();
                tiers[tier][index].as_str()
            })
        };
        Battle {
            potion,
            potion_id,
            gold,
            cards: bundle(),
            extra_cards: wheel.then(bundle),
            rarity_after: pity,
        }
    })
}

fn shuffled(version: Version, rng: &mut Dice, pool: &'static [String]) -> Vec<Id> {
    let mut ids: Vec<_> = pool.iter().map(String::as_str).collect();
    shuffle(version, rng, &mut ids);
    ids
}

// Standard, fully unlocked game. Six shared rarity queues precede four
// personal queues per seat. On main the costs are the sums of (length - 1).
fn upfront(seed: u64, players: usize, version: Version) -> Dice {
    let mut rng = Dice::stream(seed, "up_front");
    rng.skip(if version.split_shuffle() {
        6 + 4 * players
    } else {
        112 + 118 * players
    });
    rng
}
fn inventory(seed: u64, party: &Party, seat: usize) -> Bags {
    let mut rng = upfront(seed, seat, party.version);
    let mut result = Bags::new();
    for tier in ["Uncommon", "Common", "Rare", "Shop"] {
        let mut order = shuffled(
            party.version,
            &mut rng,
            &party.version.data().roster[&party.players[seat]].bags[tier],
        );
        if tier == "Shop" {
            order.reverse();
        }
        result.insert(tier, order);
    }
    result
}

pub(crate) fn relic_tier(rng: &mut Dice) -> usize {
    let roll = rng.fraction();
    if roll < 0.5 {
        0
    } else if roll < 0.83 {
        1
    } else {
        2
    }
}

fn chests(seed: u64, party: &Party) -> [Vec<Id>; 3] {
    let data = party.version.data();
    let mut setup = Dice::stream(seed, "up_front");
    let mut rolls = Dice::stream(seed, "treasure_room_relics");
    let mut stock = ["Uncommon", "Common", "Rare"]
        .map(|k| shuffled(party.version, &mut setup, &data.shared[k]).into_iter());
    std::array::from_fn(|i| {
        // Even an uncontested beta award shuffles the remaining choices.
        if i > 0 && party.version.split_shuffle() {
            rolls.draw();
        }
        (0..party.players.len())
            .map(|_| {
                // Stock is shuffled in Uncommon, Common, Rare order.
                let tier = [1, 0, 2][relic_tier(&mut rolls)];
                stock[tier]
                    .find(|id| i != 2 || !data.late.iter().any(|v| v.as_str() == *id))
                    .expect("empty treasure pool")
            })
            .collect()
    })
}

fn clashes(data: &Catalog, prev: Id, next: Id) -> bool {
    if prev == next {
        return true;
    }
    match (data.tags.get(prev), data.tags.get(next)) {
        (Some(a), Some(b)) => a.iter().any(|t| b.contains(t)),
        _ => false,
    }
}

// Reject repeated tags without removing the rejected candidate. When every
// remaining entry conflicts, the first draw is used rather than retrying.
fn encounters(
    data: &Catalog,
    rng: &mut Dice,
    target: &mut Vec<Id>,
    group: &'static [String],
    count: usize,
) {
    let mut bag = Vec::<Id>::with_capacity(group.len());
    for _ in 0..count {
        if bag.is_empty() {
            bag.extend(group.iter().map(String::as_str));
        }
        let mut index = rng.index(bag.len());
        if let Some(&prev) = target.last()
            && clashes(data, prev, bag[index])
            && bag.iter().any(|x| !clashes(data, prev, x))
        {
            while clashes(data, prev, bag[index]) {
                index = rng.index(bag.len());
            }
        }
        target.push(bag.remove(index));
    }
}

#[derive(Serialize, Debug)]
pub struct Act {
    pub map: Id,
    pub bosses: Vec<Id>,
    pub ancient: Id,
    pub events: Vec<Id>,
    pub enemies: Vec<Id>,
    pub elites: Vec<Id>,
}

fn first(seed: u64) -> Id {
    ["Overgrowth", "Underdocks"][Dice::stream(seed, "act_selection").index(2)]
}

fn world(seed: u64, party: &Party) -> [Act; 3] {
    let data = party.version.data();
    let mut rng = upfront(seed, party.players.len(), party.version);
    if party.version.split_shuffle() {
        rng.draw(); // shuffle the single shared ancient before distribution
    }
    let second = rng.index(2) == 1;
    let third = rng.index(2) == 1 && !second;
    let maps = [first(seed), "Hive", "Glory"];
    std::array::from_fn(|i| {
        let map = maps[i];
        let region = &data.maps[map];
        let mut events = shuffled(party.version, &mut rng, &region.events);
        events.remove(0); // The ancient room consumes the initial position.
        let total = if party.multi() { 14 } else { 15 };
        let weak = if i == 0 { 3 } else { 2 };
        let mut enemies = Vec::with_capacity(total - i);
        encounters(data, &mut rng, &mut enemies, &region.weak, weak);
        encounters(
            data,
            &mut rng,
            &mut enemies,
            &region.normal,
            total - i - weak,
        );
        let mut elites = Vec::with_capacity(15);
        encounters(data, &mut rng, &mut elites, &region.elite, 15);
        let first = &region.boss[rng.index(region.boss.len())];
        let mut bosses = vec![first.as_str()];
        let ancient = ANCIENTS[i][rng.index([1, 3 + second as usize, 3 + third as usize][i])];
        if i == 2 && party.ascension == 10 {
            let k = rng.index(region.boss.len() - 1);
            bosses.push(
                region
                    .boss
                    .iter()
                    .filter(|x| *x != first)
                    .nth(k)
                    .unwrap()
                    .as_str(),
            );
        }
        Act {
            map,
            bosses,
            ancient,
            events,
            enemies,
            elites,
        }
    })
}

/// Lazily compute only the streams required by a filter. Each seed belongs to
/// one worker. No mutable random state is shared across seeds or branches.
pub struct Run<'a> {
    code: &'a str,
    seed: u64,
    pub party: &'a Party,
    offers: [OnceCell<Offer>; SIMULATED_SEATS],
    capsules: [OnceCell<Vec<Id>>; SIMULATED_SEATS],
    battles: [OnceCell<[Battle; 3]>; SIMULATED_SEATS],
    inventories: [OnceCell<Bags>; SIMULATED_SEATS],
    shops: [OnceCell<Inventory>; SIMULATED_SEATS],
    acts: OnceCell<[Act; 3]>,
    chests: OnceCell<[Vec<Id>; 3]>,
}
impl<'a> Run<'a> {
    /// Inputs must have passed Party::check and rng::normalize.
    pub fn new(code: &'a str, party: &'a Party) -> Self {
        Self {
            code,
            seed: hash(code),
            party,
            offers: Default::default(),
            capsules: Default::default(),
            battles: Default::default(),
            inventories: Default::default(),
            shops: Default::default(),
            acts: OnceCell::new(),
            chests: OnceCell::new(),
        }
    }
    pub fn map(&self) -> Id {
        first(self.seed)
    }
    pub fn acts(&self) -> &[Act; 3] {
        self.acts.get_or_init(|| world(self.seed, self.party))
    }
    pub fn chests(&self) -> &[Vec<Id>; 3] {
        self.chests.get_or_init(|| chests(self.seed, self.party))
    }
    pub fn offer(&self, i: usize) -> &Offer {
        self.offers[i].get_or_init(|| opening(self.seed.wrapping_add(i as u64), self.party))
    }
    pub fn fights(&self, i: usize) -> &[Battle; 3] {
        self.battles[i].get_or_init(|| {
            let actual = match self.party.pick(i) {
                "small_capsule" | "large_capsule" => self.capsule(i),
                _ => &[],
            };
            rewards(self.seed.wrapping_add(i as u64), self.party, i, actual)
        })
    }
    /// Preview only. Observing an offered capsule must never advance the
    /// actual reward stream or consume the player's initial relic bag.
    pub fn capsule(&self, i: usize) -> &[Id] {
        if !self.party.version.detailed_rewards() {
            return &[];
        }
        self.capsules[i].get_or_init(|| {
            let offer = self.offer(i);
            let count = if offer.contains(&"large_capsule") {
                2
            } else if offer.contains(&"small_capsule") {
                1
            } else {
                return Vec::new();
            };
            let mut rng = Dice::stream(self.seed.wrapping_add(i as u64), "rewards");
            let mut taken = [0; 3];
            let bags = self.bags(i);
            (0..count)
                .map(|_| {
                    let tier = relic_tier(&mut rng);
                    let id = bags[TIERS[tier]][taken[tier]];
                    taken[tier] += 1;
                    id
                })
                .collect()
        })
    }
    pub fn bags(&self, i: usize) -> &Bags {
        self.inventories[i].get_or_init(|| inventory(self.seed, self.party, i))
    }
    /// Independent beta shuffles mean a merchant-only query can stop each
    /// Fisher-Yates shuffle as soon as the relevant tail is known. Queries
    /// that needed the full bags already use the cached order instead.
    pub(crate) fn shop_relics(
        &self,
        seat: usize,
        tiers: [usize; 2],
        excluded: &[String],
    ) -> [Id; 3] {
        let deck = &self.party.version.data().roster[&self.party.players[seat]].bags;
        let skip = usize::from(tiers[0] == tiers[1]);
        let eligible = |id: &str| !excluded.iter().any(|x| x == id);
        const MAX_BAG: usize = 64;
        if self.inventories[seat].get().is_some()
            || !self.party.version.split_shuffle()
            || TIERS.iter().any(|&t| deck[t].len() > MAX_BAG)
        {
            let bags = self.bags(seat);
            let draw = |tier: usize, n: usize| {
                bags[TIERS[tier]]
                    .iter()
                    .copied()
                    .rev()
                    .filter(|id| eligible(id))
                    .nth(n)
                    .expect("no eligible relic")
            };
            return [draw(tiers[0], 0), draw(tiers[1], skip), bags["Shop"][0]];
        }
        let mut initial = upfront(self.seed, seat, self.party.version);
        let uncommon = initial.draw();
        let seeds = [initial.draw(), uncommon, initial.draw()];
        let mut special = Dice::new(initial.draw());
        let draw = |tier: usize, mut n: usize| {
            let mut rng = Dice::new(seeds[tier]);
            let items = &deck[TIERS[tier]];
            let mut order: [u8; MAX_BAG] = std::array::from_fn(|i| i as u8);
            for last in (0..items.len()).rev() {
                let index = rng.index(last + 1);
                let id = items[order[index] as usize].as_str();
                order[index] = order[last];
                if eligible(id) {
                    if n == 0 {
                        return id;
                    }
                    n -= 1;
                }
            }
            unreachable!("no eligible merchant relic")
        };
        let shop = &deck["Shop"];
        [
            draw(tiers[0], 0),
            draw(tiers[1], skip),
            &shop[special.index(shop.len())],
        ]
    }
    pub fn merchant(&self, i: usize) -> Option<&Inventory> {
        let pools = self.party.version.data().merchant.as_ref()?;
        Some(
            self.shops[i]
                .get_or_init(|| merchant::first(self, i, self.seed.wrapping_add(i as u64), pools)),
        )
    }
    pub fn can_pick(&self) -> bool {
        self.party
            .picks
            .iter()
            .enumerate()
            .all(|(i, p)| p.is_empty() || self.offer(i).contains(&p.as_str()))
    }
    pub fn summary(&self) -> serde_json::Value {
        use serde_json::json;
        let players: Vec<_> = self
            .party
            .players
            .iter()
            .enumerate()
            .map(|(i, hero)| {
                let mut player = json!({
                    "hero":hero,"pick":self.party.pick(i),"offer":self.offer(i),
                    "fights":self.fights(i),"bags":self.bags(i)
                });
                if self.party.version.detailed_rewards() {
                    player["capsule"] = json!(self.capsule(i));
                }
                if let Some(shop) = self.merchant(i) {
                    player["merchant"] = json!(shop);
                }
                player
            })
            .collect();
        let mut out = json!({"version":self.party.version,"seed":self.code,"players":players,"acts":self.acts(),"chests":self.chests()});
        if self.party.players.len() > STANDARD_SEATS {
            out["simulation"] = json!(true);
        }
        out
    }
}
