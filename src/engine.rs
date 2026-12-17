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
        Dice::new(rng.draw())
            .rounded(version.rounded())
            .shuffle(items);
    } else {
        rng.shuffle(items);
    }
}

fn opening(personal: u64, party: &Party) -> Offer {
    let multi = party.multi();
    let mut rng = Dice::stream(personal, "NEOW").rounded(party.version.rounded());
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

#[derive(Serialize, Debug, PartialEq)]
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
fn rewards<const N: usize>(
    personal: u64,
    party: &Party,
    seat: usize,
    granted: &[Id],
    cost: usize,
) -> [Battle; N] {
    let hero = &party.players[seat];
    let pool = party.cards(seat);
    let tiers = TIERS.map(|t| &pool[t]);
    let detailed = party.version.detailed_rewards();
    let has = |id: &str| granted.iter().any(|g| crate::effects::same_id(g, id));
    let statue = has("WhiteBeastStatue");
    let wheel = has("PrayerWheel");
    let aubergine = has("AmethystAubergine");
    let mut rng = Dice::stream(personal, "rewards").rounded(party.version.rounded());
    rng.skip(cost);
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

const MAX_BAG: usize = 64;

/// Yield the tail of a beta Fisher-Yates shuffle in draw order. When a
/// position leaves the active prefix its previous value is never read again.
fn tail(items: &'static [String], mut rng: Dice) -> impl Iterator<Item = Id> {
    debug_assert!(items.len() <= MAX_BAG);
    let mut order: [u8; MAX_BAG] = std::array::from_fn(|i| i as u8);
    (0..items.len()).rev().map(move |last| {
        let index = rng.index(last + 1);
        let id = items[order[index] as usize].as_str();
        order[index] = order[last];
        id
    })
}

// Standard, fully unlocked game. Six shared rarity queues precede four
// personal queues per seat. On main the costs are the sums of (length - 1).
fn upfront(seed: u64, players: usize, version: Version) -> Dice {
    let mut rng = Dice::stream(seed, "up_front").rounded(version.rounded());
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
    let mut setup = Dice::stream(seed, "up_front").rounded(party.version.rounded());
    let mut rolls = Dice::stream(seed, "treasure_room_relics").rounded(party.version.rounded());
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

fn world_start(seed: u64, party: &Party) -> (Dice, [usize; 3]) {
    let mut rng = upfront(seed, party.players.len(), party.version);
    if party.version.split_shuffle() {
        rng.draw(); // shuffle the single shared ancient before distribution
    }
    let second = rng.index(2) == 1;
    let third = rng.index(2) == 1 && !second;
    (rng, [1, 3 + second as usize, 3 + third as usize])
}

fn events(version: Version, rng: &mut Dice, region: &'static Region) -> Vec<Id> {
    let mut order = shuffled(version, rng, &region.events);
    order.remove(0); // The ancient room consumes the initial position.
    order
}

struct Stage {
    act: Act,
    next: Dice,
    ancient_counts: [usize; 3],
}

fn generate_act(
    map: Id,
    i: usize,
    party: &Party,
    mut rng: Dice,
    ancient_counts: [usize; 3],
) -> Stage {
    let data = party.version.data();
    let region = &data.maps[map];
    let events = events(party.version, &mut rng, region);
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
    let ancient = ANCIENTS[i][rng.index(ancient_counts[i])];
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
    Stage {
        act: Act {
            map,
            bosses,
            ancient,
            events,
            enemies,
            elites,
        },
        next: rng,
        ancient_counts,
    }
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
    shops: [merchant::Shelves; SIMULATED_SEATS],
    shop_orders: [OnceCell<Vec<Id>>; SIMULATED_SEATS],
    event_queues: [OnceCell<Vec<Id>>; 3],
    stages: [OnceCell<Stage>; 3],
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
            shop_orders: Default::default(),
            event_queues: Default::default(),
            stages: Default::default(),
            chests: OnceCell::new(),
        }
    }
    pub(crate) fn code(&self) -> &str {
        self.code
    }

    /// 1-based positions after the initial event was consumed. Static checks
    /// do not know a future player's gold, health or inventory.
    pub fn event_position(&self, act: usize, event: &str, effective: bool) -> Option<usize> {
        if !(1..=3).contains(&act) {
            return None;
        }
        let data = self.party.version.data();
        let ancient = (effective && act == 3).then(|| self.act(act).ancient);
        self.events(act)
            .iter()
            .filter(|id| !effective || data.event_allowed(id, act, self.party.multi(), ancient))
            .position(|&id| id == event)
            .map(|i| i + 1)
    }

    pub fn map(&self) -> Id {
        first(self.seed)
    }
    fn region(&self, index: usize) -> Id {
        match index {
            0 => self.map(),
            1 => "Hive",
            _ => "Glory",
        }
    }
    fn before_act(&self, index: usize) -> (Dice, [usize; 3]) {
        if index == 0 {
            world_start(self.seed, self.party)
        } else {
            let prev = self.stage(index - 1);
            (prev.next.clone(), prev.ancient_counts)
        }
    }
    fn stage(&self, index: usize) -> &Stage {
        self.stages[index].get_or_init(|| {
            let (rng, counts) = self.before_act(index);
            generate_act(self.region(index), index, self.party, rng, counts)
        })
    }
    pub(crate) fn act(&self, number: usize) -> &Act {
        &self.stage(number - 1).act
    }
    pub fn acts(&self) -> [&Act; 3] {
        std::array::from_fn(|i| self.act(i + 1))
    }
    pub(crate) fn events(&self, act: usize) -> &[Id] {
        let i = act - 1;
        if let Some(stage) = self.stages[i].get() {
            return &stage.act.events;
        }
        self.event_queues[i].get_or_init(|| {
            let (mut rng, _) = self.before_act(i);
            let version = self.party.version;
            events(version, &mut rng, &version.data().maps[self.region(i)])
        })
    }
    pub fn chests(&self) -> &[Vec<Id>; 3] {
        self.chests.get_or_init(|| chests(self.seed, self.party))
    }
    pub fn offer(&self, i: usize) -> &Offer {
        self.offers[i].get_or_init(|| opening(self.seed.wrapping_add(i as u64), self.party))
    }
    pub fn fights(&self, i: usize) -> &[Battle; 3] {
        self.battles[i].get_or_init(|| self.reward_prefix(i))
    }
    pub fn seat(&self, i: usize) -> Option<crate::effects::Seat> {
        crate::effects::Seat::new(self.party, self.seed, i)
    }
    pub fn outcome(&self, i: usize, key: &str) -> Option<crate::effects::Outcome> {
        let ctx = self.seat(i)?;
        let key = self
            .offer(i)
            .iter()
            .find(|id| crate::effects::same_id(key, id))?;
        ctx.opening(key)
    }
    fn reward_prefix<const N: usize>(&self, i: usize) -> [Battle; N] {
        let pick = self.party.pick(i);
        let hero = &self.party.players[i];
        // Bone children share streams and the middle of the party's
        // reward sequence depends on both Defect Scroll Box rolls.
        if (pick == "neows_bones" || (pick == "scroll_boxes" && hero == "Defect"))
            && let Some(out) = self.outcome(i, pick)
        {
            let grants: Vec<_> = out.relics().collect();
            return rewards(
                self.seed.wrapping_add(i as u64),
                self.party,
                i,
                &grants,
                out.delta.r,
            );
        }
        let actual = match pick {
            "small_capsule" | "large_capsule" => self.capsule(i),
            _ => &[],
        };
        rewards(
            self.seed.wrapping_add(i as u64),
            self.party,
            i,
            actual,
            reward_cost(pick, hero),
        )
    }
    /// Only simulate the requested encounters. A later, longer query starts
    /// at the same immutable seed, so earlier predicates cannot consume RNG.
    pub(crate) fn with_fights<T>(
        &self,
        i: usize,
        count: usize,
        f: impl FnOnce(&[Battle]) -> T,
    ) -> T {
        if let Some(all) = self.battles[i].get() {
            return f(&all[..count]);
        }
        match count {
            1 => f(&self.reward_prefix::<1>(i)),
            2 => f(&self.reward_prefix::<2>(i)),
            3 => f(self.fights(i)),
            _ => unreachable!("checked fight count"),
        }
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
            let mut rng = Dice::stream(self.seed.wrapping_add(i as u64), "rewards")
                .rounded(self.party.version.rounded());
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
    pub(crate) fn shop_order(&self, i: usize, to: usize) -> &[Id] {
        if !self.party.version.split_shuffle()
            || self.inventories[i].get().is_some()
            || self.shop_orders[i]
                .get()
                .is_some_and(|seen| seen.len() < to)
        {
            return &self.bags(i)["Shop"];
        }
        self.shop_orders[i].get_or_init(|| {
            let version = self.party.version;
            let mut rng = upfront(self.seed, i, version);
            rng.skip(3); // One child shuffle per non-shop rarity.
            let deck = &version.data().roster[&self.party.players[i]];
            let items = &deck.bags["Shop"];
            if to <= 3 && items.len() <= MAX_BAG {
                return tail(items, Dice::new(rng.draw()).rounded(version.rounded()))
                    .take(3)
                    .collect();
            }
            let mut order = shuffled(version, &mut rng, items);
            order.reverse();
            order
        })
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
        let mut special = Dice::new(initial.draw()).rounded(self.party.version.rounded());
        let draw = |tier: usize, n: usize| {
            tail(
                &deck[TIERS[tier]],
                Dice::new(seeds[tier]).rounded(self.party.version.rounded()),
            )
            .filter(|id| eligible(id))
            .nth(n)
            .expect("eligible merchant relic")
        };
        let shop = &deck["Shop"];
        [
            draw(tiers[0], 0),
            draw(tiers[1], skip),
            &shop[special.index(shop.len())],
        ]
    }
    pub(crate) fn shelf(&self, i: usize, section: merchant::Section) -> &[merchant::Item] {
        self.shops[i].items(self, i, self.seed.wrapping_add(i as u64), section)
    }
    pub fn merchant(&self, i: usize) -> Option<Inventory> {
        self.party.version.data().merchant.as_ref()?;
        Some(self.shops[i].inventory(self, i, self.seed.wrapping_add(i as u64)))
    }
    pub fn can_pick(&self) -> bool {
        self.party
            .picks
            .iter()
            .enumerate()
            .all(|(i, p)| p.is_empty() || self.offer(i).contains(&p.as_str()))
    }
    pub(crate) fn preview(&self, groups: Vec<Vec<usize>>) -> serde_json::Value {
        use serde_json::json;
        let players: Vec<_> = self.party.players.iter().enumerate().map(|(i, hero)| {
            json!({"hero":hero,"offer":self.offer(i),"pick":self.party.pick(i),"capsule":self.capsule(i)})
        }).collect();
        let acts = self.acts().each_ref().map(|a| {
            json!({
                "map":a.map,"bosses":a.bosses,"ancient":a.ancient
            })
        });
        let mut out = json!({"version":self.party.version,"seed":self.code,"compact":true,
            "players":players,"acts":acts,"groups":groups});
        if self.party.players.len() > STANDARD_SEATS {
            out["simulation"] = json!(true);
        }
        out
    }
    /// Rich conditional results are opt-in for inspection. Never multiply
    /// search result payloads by all the options a player didn't take.
    pub fn detailed(&self) -> serde_json::Value {
        use crate::effects::{events::BRANCHES, gates};
        use serde_json::json;
        let mut out = self.summary();
        if self.party.version != Version::Beta115 {
            return out;
        }
        for i in 0..self.party.players.len() {
            let seat = self.seat(i).expect("checked player");
            let opening: Vec<_> = self
                .offer(i)
                .iter()
                .filter_map(|id| seat.opening(id))
                .collect();
            let after = opening
                .iter()
                .find(|x| crate::effects::same_id(x.root, self.party.pick(i)))
                .map_or(0, |x| x.delta.g);
            let mut ancients = Vec::new();
            for act in [2, 3] {
                let name = self.act(act).ancient;
                let Some(offer) = seat.ancient(name, act, &[]) else {
                    continue;
                };
                let mut row = json!({"act":act,"offer":offer,"gates":gates(offer.ancient)});
                if offer.options.contains(&"DISTINGUISHED_CAPE") {
                    row["g"] = json!(after);
                    row["cape"] = json!(seat.cape(after));
                }
                ancients.push(row);
            }
            let mut branches = Vec::new();
            for b in BRANCHES {
                let Some(effective) = self.event_position(1, b.event, true) else {
                    continue;
                };
                if b.stream == "stateful" {
                    continue;
                }
                branches.push(
                    json!({"event":b.event,"branch":b.branch,"effective":effective,
                    "raw":self.event_position(1,b.event,false),"items":seat.event_outcome(b)}),
                );
            }
            branches.sort_by_key(|x| x["effective"].as_u64());
            let finals: Vec<_> = opening.iter().flat_map(|o| o.final_curses()).collect();
            out["players"][i]["effects"] = json!({"opening":opening,"bone_curses":finals,"ancients":ancients,"events":branches});
        }
        out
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::merchant::Section;

    #[test]
    fn conditional_streams_match_complete_predictions_in_any_order() {
        for version in [Version::Main, Version::Beta113, Version::Beta115] {
            for n in 0..256 {
                let seed = format!("SAMPLE{n:06}");
                let size = [1, 2, 3, 4, 8][n % 5];
                let heroes = [
                    "Ironclad",
                    "Silent",
                    "Defect",
                    "Regent",
                    "Necrobinder",
                    "Fool",
                ];
                let count = if version == Version::Main { 5 } else { 6 };
                let mut party = Party {
                    version,
                    players: (0..size)
                        .map(|i| heroes[(n + i) % count].to_string())
                        .collect(),
                    ascension: (n % 11) as u8,
                    picks: vec![],
                    shop_after: version.detailed_rewards().then_some((n % 4) as u8),
                    card_unlocks: if version.detailed_rewards() {
                        (0..size).map(|i| ((n + i) % 4) as u8).collect()
                    } else {
                        vec![]
                    },
                };
                if n % 2 == 0 {
                    let preview = Run::new(&seed, &party);
                    party.picks = (0..size).map(|i| preview.offer(i)[0].to_string()).collect();
                }
                party.check_for_simulation(true).unwrap();
                let full = Run::new(&seed, &party);
                let lazy = Run::new(&seed, &party);
                assert_eq!(lazy.events(1), full.acts()[0].events);
                for act in 1..=3 {
                    assert_eq!(lazy.events(act), full.acts()[act - 1].events);
                    assert!(lazy.stages[act - 1].get().is_none());
                    assert_eq!(lazy.act(act).bosses, full.act(act).bosses);
                    assert!(lazy.stages[act..].iter().all(|s| s.get().is_none()));
                }
                for i in 0..size {
                    let shops = &full.bags(i)["Shop"];
                    let preview = Run::new(&seed, &party);
                    for n in [1, 3, 2, 4, 1, shops.len()] {
                        assert_eq!(&preview.shop_order(i, n)[..n], &shops[..n]);
                    }
                    assert_eq!(lazy.shop_order(i, shops.len()), shops);
                    if version.split_shuffle() {
                        assert!(lazy.inventories[i].get().is_none());
                    }
                    if let Some(shop) = full.merchant(i) {
                        assert_eq!(lazy.shelf(i, Section::Potions), shop.potions);
                        assert_eq!(lazy.shelf(i, Section::Relics), shop.relics);
                        assert!(lazy.battles[i].get().is_none());
                    }
                    for end in [2, 1, 3] {
                        lazy.with_fights(i, end, |f| assert_eq!(f, &full.fights(i)[..end]));
                    }
                }
                assert_eq!(full.summary(), lazy.summary());
            }
        }
    }
}
