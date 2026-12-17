use crate::catalog::*;
use crate::rng::{Dice, hash};
use serde::Serialize;
use std::{cell::OnceCell, collections::BTreeMap};

type Id = &'static str;
pub type Bags = BTreeMap<Id, Vec<Id>>;
pub type Offer = [Id; 3];

fn opening(personal: u64, multi: bool) -> Offer {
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
    rng.shuffle(&mut pool[..len]);
    [pool[0], pool[1], curse]
}

#[derive(Serialize, Debug)]
pub struct Battle {
    pub potion: bool,
    pub cards: [Id; 3],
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
fn rewards(personal: u64, party: &Party, seat: usize) -> [Battle; 3] {
    let hero = &party.players[seat];
    let deck = &DATA.roster[hero];
    let pool = if party.multi() {
        &deck.multi
    } else {
        &deck.solo
    };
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
        let potion = rng.fraction() < chance;
        chance += if potion { -0.1 } else { 0.1 };
        rng.skip(if potion { 3 } else { 1 });
        let mut cards = [""; 3];
        for k in 0..3 {
            let roll = rng.fraction();
            let rare = base + pity;
            let tier = if roll < rare {
                "Rare"
            } else if roll < rare + 0.37 {
                "Uncommon"
            } else {
                "Common"
            };
            pity = if tier == "Rare" { -0.05 } else { pity + step };
            let allowed = pool[tier]
                .iter()
                .map(String::as_str)
                .filter(|id| !cards[..k].contains(id));
            let index = rng.index(allowed.clone().count());
            let chosen = allowed.into_iter().nth(index).expect("empty reward pool");
            cards[k] = chosen;
            rng.draw();
        }
        Battle { potion, cards }
    })
}

fn shuffled(rng: &mut Dice, pool: &'static [String]) -> Vec<Id> {
    let mut ids: Vec<_> = pool.iter().map(String::as_str).collect();
    rng.shuffle(&mut ids);
    ids
}

// Fully unlocked standard rules, main 0.111.1 only. In this build the shared
// shuffle costs 112 draws and every personal bag costs 31+25+37+25 draws.
fn upfront(seed: u64, players: usize) -> Dice {
    let mut rng = Dice::stream(seed, "up_front");
    rng.skip(112 + 118 * players);
    rng
}
fn inventory(seed: u64, party: &Party, seat: usize) -> Bags {
    let mut rng = upfront(seed, seat);
    let mut result = Bags::new();
    for tier in ["Uncommon", "Common", "Rare", "Shop"] {
        let mut order = shuffled(&mut rng, &DATA.roster[&party.players[seat]].bags[tier]);
        if tier == "Shop" {
            order.reverse();
        }
        result.insert(tier, order);
    }
    result
}

fn chests(seed: u64, players: usize) -> [Vec<Id>; 3] {
    let mut setup = Dice::stream(seed, "up_front");
    let mut rolls = Dice::stream(seed, "treasure_room_relics");
    let mut stock =
        ["Uncommon", "Common", "Rare"].map(|k| shuffled(&mut setup, &DATA.shared[k]).into_iter());
    std::array::from_fn(|i| {
        (0..players)
            .map(|_| {
                let r = rolls.fraction();
                let tier = if r < 0.5 {
                    1
                } else if r < 0.83 {
                    0
                } else {
                    2
                };
                stock[tier]
                    .find(|id| i != 2 || !DATA.late.iter().any(|v| v.as_str() == *id))
                    .expect("empty treasure pool")
            })
            .collect()
    })
}

fn clashes(prev: Id, next: Id) -> bool {
    if prev == next {
        return true;
    }
    match (DATA.tags.get(prev), DATA.tags.get(next)) {
        (Some(a), Some(b)) => a.iter().any(|t| b.contains(t)),
        _ => false,
    }
}

// Reject repeated tags without removing the rejected candidate. When every
// remaining entry conflicts, the first draw is used rather than retrying.
fn encounters(rng: &mut Dice, target: &mut Vec<Id>, group: &'static [String], count: usize) {
    let mut bag = Vec::<Id>::with_capacity(group.len());
    for _ in 0..count {
        if bag.is_empty() {
            bag.extend(group.iter().map(String::as_str));
        }
        let mut index = rng.index(bag.len());
        if let Some(&prev) = target.last()
            && clashes(prev, bag[index])
            && bag.iter().any(|x| !clashes(prev, x))
        {
            while clashes(prev, bag[index]) {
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
    let mut rng = upfront(seed, party.players.len());
    let second = rng.index(2) == 1;
    let third = rng.index(2) == 1 && !second;
    let maps = [first(seed), "Hive", "Glory"];
    std::array::from_fn(|i| {
        let map = maps[i];
        let region = &DATA.maps[map];
        let mut events = shuffled(&mut rng, &region.events);
        events.remove(0); // The ancient room consumes the initial position.
        let total = if party.multi() { 14 } else { 15 };
        let weak = if i == 0 { 3 } else { 2 };
        let mut enemies = Vec::with_capacity(total - i);
        encounters(&mut rng, &mut enemies, &region.weak, weak);
        encounters(&mut rng, &mut enemies, &region.normal, total - i - weak);
        let mut elites = Vec::with_capacity(15);
        encounters(&mut rng, &mut elites, &region.elite, 15);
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
    offers: [OnceCell<Offer>; 4],
    battles: [OnceCell<[Battle; 3]>; 4],
    inventories: [OnceCell<Bags>; 4],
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
            battles: Default::default(),
            inventories: Default::default(),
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
        self.chests
            .get_or_init(|| chests(self.seed, self.party.players.len()))
    }
    pub fn offer(&self, i: usize) -> &Offer {
        self.offers[i].get_or_init(|| opening(self.seed.wrapping_add(i as u64), self.party.multi()))
    }
    pub fn fights(&self, i: usize) -> &[Battle; 3] {
        self.battles[i].get_or_init(|| rewards(self.seed.wrapping_add(i as u64), self.party, i))
    }
    pub fn bags(&self, i: usize) -> &Bags {
        self.inventories[i].get_or_init(|| inventory(self.seed, self.party, i))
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
                json!({
                    "hero":hero,"pick":self.party.pick(i),"offer":self.offer(i),
                    "fights":self.fights(i),"bags":self.bags(i)
                })
            })
            .collect();
        json!({"seed":self.code,"players":players,"acts":self.acts(),"chests":self.chests()})
    }
}
