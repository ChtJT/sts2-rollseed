//! A rough workload hint. This never rejects a seed or changes query truth.
//! Model the first map and seat scope explicitly. Other predicates are
//! approximately independent; order windows and shop prices are marginal odds.
use crate::catalog::{CURSES, PAIRS, Party, Pools, REGULAR, TIERS, positive_allowed};
use crate::query::{Kind::*, Rule};

// Upper bound that JSON clients can represent as an exact integer.
pub(crate) const MAX_ESTIMATE: u64 = 9_007_199_254_740_991;

pub fn expected_seeds(party: &Party, filter: &Rule) -> u64 {
    let picks: f64 = party
        .picks
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| opening(s, party.multi()))
        .product();
    let chance = 0.5
        * picks
        * ["Overgrowth", "Underdocks"]
            .into_iter()
            .map(|first| Model { party, first }.chance(filter, None))
            .sum::<f64>();
    if !chance.is_finite() || chance <= 0.0 {
        return MAX_ESTIMATE;
    }
    (chance.recip().ceil() as u64).clamp(1, MAX_ESTIMATE)
}

pub(crate) struct Model<'a> {
    pub party: &'a Party,
    pub first: &'a str,
}

pub(crate) fn opening(id: &str, multi: bool) -> f64 {
    let curses = &CURSES[..if multi { 9 } else { 10 }];
    if CURSES.contains(&id) {
        return if curses.contains(&id) {
            1.0 / curses.len() as f64
        } else {
            0.0
        };
    }
    let paired = PAIRS.iter().any(|pair| pair.contains(&id));
    curses
        .iter()
        .map(|curse| {
            if !positive_allowed(id, curse, multi) {
                return 0.0;
            }
            let pool = REGULAR
                .iter()
                .filter(|r| positive_allowed(r, curse, multi))
                .count()
                + PAIRS
                    .iter()
                    .filter(|pair| positive_allowed(pair[0], curse, multi))
                    .count();
            (if paired { 1.0 } else { 2.0 }) / pool as f64
        })
        .sum::<f64>()
        / curses.len() as f64
}

pub(crate) fn at_least(probabilities: impl Iterator<Item = f64>, min: usize) -> f64 {
    // Distribution for 0,1,...,min-1,at least min successes. Different
    // characters and unlock settings can have different probabilities.
    let mut dist = [0.0; crate::catalog::SIMULATED_SEATS + 1];
    dist[0] = 1.0;
    for p in probabilities {
        dist[min] += dist[min - 1] * p;
        for n in (1..min).rev() {
            dist[n] = dist[n] * (1.0 - p) + dist[n - 1] * p;
        }
        dist[0] *= 1.0 - p;
    }
    dist[min].clamp(0.0, 1.0)
}

fn chance_in(draws: usize, p: f64) -> f64 {
    1.0 - (1.0 - p.clamp(0., 1.)).powi(draws as i32)
}

fn capsule_chance(bags: &Pools, draws: f64, id: &str) -> f64 {
    TIERS
        .iter()
        .enumerate()
        .find_map(|(k, t)| {
            let pool = &bags[*t];
            pool.iter()
                .any(|item| item == id)
                .then(|| draws * [0.5, 0.33, 0.17][k] / pool.len() as f64)
        })
        .unwrap_or_default()
}

fn price_fraction(rule: &Rule, base: f64, spread: f64, sale: bool) -> f64 {
    let Some(max) = rule.max_price else {
        return 1.0;
    };
    let top = if sale {
        2.0 * f64::from(max) + 1.5
    } else {
        f64::from(max) + 0.5
    };
    ((top / base - 1.0 + spread) / (2.0 * spread)).clamp(0., 1.)
}

impl Model<'_> {
    pub(crate) fn chance(&self, r: &Rule, bound: Option<usize>) -> f64 {
        let seats = 0..self.party.players.len();
        let unique = || {
            r.children
                .iter()
                .enumerate()
                .filter(|(i, c)| !r.children[..*i].contains(c))
                .map(|(_, c)| c)
        };
        match r.kind {
            All => unique().map(|c| self.chance(c, bound)).product(),
            Any => unique().fold(0.0, |s, c| s + (1.0 - s) * self.chance(c, bound)),
            Not => 1.0 - self.chance(&r.children[0], bound),
            Players => at_least(
                seats.map(|i| unique().map(|c| self.chance(c, Some(i))).product()),
                r.min,
            ),
            _ if r.personal() => {
                if let Some(i) = bound {
                    self.personal(r, i)
                } else if r.who > 0 {
                    self.personal(r, r.who as usize - 1)
                } else {
                    let min = if r.who == -1 { seats.len() } else { 1 };
                    at_least(seats.map(|i| self.personal(r, i)), min)
                }
            }
            _ => self.shared(r),
        }
        .clamp(0., 1.)
    }

    fn shared(&self, r: &Rule) -> f64 {
        let p = self.party;
        let data = p.version.data();
        let region = &data.maps[[self.first, "Hive", "Glory"][r.act - 1]];
        let width = r.to - r.from + 1;
        let in_pool = |items: &[String], n: usize| {
            if items.contains(&r.value) {
                n.min(items.len()) as f64 / items.len() as f64
            } else {
                0.0
            }
        };
        match r.kind {
            Map => f64::from(self.first == r.value),
            Boss => in_pool(
                &region.boss,
                if r.act == 3 && p.ascension == 10 {
                    2
                } else {
                    1
                },
            ),
            Ancient => {
                if r.act == 1 {
                    return 1.;
                }
                let darv = if r.act == 2 { 0.125 } else { 0.0625 };
                if r.value == "Darv" {
                    darv
                } else {
                    (1.0 - darv) / 3.0
                }
            }
            Event => in_pool(
                &region.events,
                r.to.min(region.events.len() - 1).saturating_sub(r.from - 1),
            ),
            EventStatic => {
                if !region.events.contains(&r.value) {
                    return 0.0;
                }
                let n = region.events.len();
                let span = |len| r.to.min(len).saturating_sub(r.from - 1) as f64;
                let chance = |ancient| {
                    if !data.event_allowed(&r.value, r.act, p.multi(), ancient) {
                        return 0.0;
                    }
                    let k = data.candidate_count(region, r.act, p.multi(), ancient);
                    // The ancient consumes one item, either a blocked event
                    // or a candidate, which can itself be the requested event.
                    ((n - k) as f64 * span(k) / k as f64 + span(k - 1)) / n as f64
                };
                if r.act == 3 {
                    crate::catalog::ANCIENTS[2]
                        .iter()
                        .map(|&a| chance(Some(a)) * if a == "Darv" { 0.0625 } else { 0.3125 })
                        .sum()
                } else {
                    chance(None)
                }
            }
            Elite => in_pool(&region.elite, width),
            Enemy => {
                let weak = if r.act == 1 { 3 } else { 2 };
                let n = r.to.min(weak).saturating_sub(r.from - 1);
                in_pool(&region.weak, n) + in_pool(&region.normal, width - n)
            }
            Chest => {
                for (k, tier) in TIERS.iter().enumerate() {
                    let pool = &data.shared[*tier];
                    if pool.contains(&r.value) {
                        let n = pool
                            .iter()
                            .filter(|x| r.act != 3 || !data.late.contains(x))
                            .count();
                        return chance_in(p.players.len(), [0.5, 0.33, 0.17][k] / n.max(1) as f64);
                    }
                }
                0.
            }
            _ => 0.,
        }
    }

    fn personal(&self, r: &Rule, i: usize) -> f64 {
        let p = self.party;
        let data = p.version.data();
        let deck = &data.roster[&p.players[i]];
        let width = r.to - r.from + 1;
        let id = &r.value;
        let taken = match p.pick(i) {
            "small_capsule" => 1.,
            "large_capsule" => 2.,
            "neows_bones" => 6. / if p.multi() { 27. } else { 28. },
            _ => 0.,
        };
        let effect = |relic| {
            if taken > 0. && p.version.detailed_rewards() {
                capsule_chance(&deck.bags, taken, relic)
            } else {
                0.
            }
        };
        match r.kind {
            Opening if p.pick(i) == id => 1.,
            Opening => opening(id, p.multi()),
            Capsule => {
                let draws = if taken > 0. {
                    taken
                } else {
                    opening("small_capsule", p.multi()) + 2. * opening("large_capsule", p.multi())
                };
                capsule_chance(&deck.bags, draws, id)
            }
            Shop | Relic => {
                let pool = &deck.bags[if r.kind == Shop { "Shop" } else { &r.tier }];
                if pool.contains(id) {
                    width as f64 / pool.len() as f64
                } else {
                    0.
                }
            }
            Gold => {
                let fixed = effect("AmethystAubergine");
                fixed * f64::from(id == "15")
                    + (1. - fixed) * chance_in(width, 1.0 / if p.ascension >= 3 { 9. } else { 11. })
            }
            Potion | ShopPotion => {
                let kind = match id.as_str() {
                    "yes" | "no" => 1.0,
                    _ => TIERS
                        .iter()
                        .enumerate()
                        .map(|(k, t)| {
                            let Some(pool) = deck.potions.get(*t) else {
                                return 0.;
                            };
                            let cost = [50, 75, 100][k];
                            if pool.contains(id) && r.max_price.is_none_or(|cap| cap >= cost) {
                                [0.65, 0.25, 0.10][k] / pool.len() as f64
                            } else {
                                0.
                            }
                        })
                        .sum(),
                };
                if r.kind == ShopPotion {
                    return chance_in(width, kind);
                }
                let mut miss = 1.0;
                for j in r.from..=r.to {
                    let drop = [0.40, 0.42, 0.436][j - 1];
                    miss *= 1.0 - if id == "no" { 1. - drop } else { drop * kind };
                }
                let guaranteed = effect("WhiteBeastStatue");
                (1. - miss) * (1. - guaranteed)
                    + guaranteed
                        * if id == "no" {
                            0.
                        } else {
                            chance_in(width, kind)
                        }
            }
            Card => {
                let pools = p.cards(i);
                let Some(t) = TIERS.iter().position(|tier| pools[*tier].contains(id)) else {
                    return 0.;
                };
                let chance = |cards_per_fight: usize| {
                    let mut miss = 1.0;
                    for j in cards_per_fight * (r.from - 1)..cards_per_fight * r.to {
                        let rare = if p.ascension >= 7 {
                            0.0149 + j as f64 * 0.005
                        } else {
                            0.03 + j as f64 * 0.01
                        } - 0.05;
                        let weights = [0.63 - rare, 0.37 + rare.min(0.), rare.max(0.)];
                        miss *= 1. - weights[t] / pools[TIERS[t]].len() as f64;
                    }
                    1. - miss
                };
                // A granted Prayer Wheel makes a first-fight rare possible.
                let wheel = effect("PrayerWheel");
                if wheel > 0. {
                    (1. - wheel) * chance(3) + wheel * chance(6)
                } else {
                    chance(3)
                }
            }
            ShopRelic => {
                let Some(shop) = &data.merchant else {
                    return 0.;
                };
                if r.to == 3 && deck.bags["Shop"].contains(id) {
                    return price_fraction(r, 200., 0.15, false) / deck.bags["Shop"].len() as f64;
                }
                if shop.excluded.contains(id) {
                    return 0.;
                }
                let n = r.to.min(2).saturating_sub(r.from - 1);
                for (k, tier) in TIERS.iter().enumerate() {
                    let pool = &deck.bags[*tier];
                    if pool.contains(id) {
                        let eligible = pool.iter().filter(|x| !shop.excluded.contains(x)).count();
                        let chance = [0.50, 0.33, 0.17][k] / eligible.max(1) as f64;
                        return chance_in(
                            n,
                            chance * price_fraction(r, [175., 225., 275.][k], 0.15, false),
                        );
                    }
                }
                0.
            }
            ShopCard => {
                let Some(shop) = &data.merchant else {
                    return 0.;
                };
                let neutral = if p.multi() { &shop.multi } else { &shop.solo };
                let pool = p.shop_cards(i);
                let fights = f64::from(p.shop_after.unwrap_or(1));
                let z = if p.ascension >= 7 {
                    0.045 + fights * 0.015
                } else {
                    0.09 + fights * 0.03
                } - 0.05;
                let mut chance = 0.0;
                for slot in r.from..=r.to {
                    if slot >= 6 {
                        let ids = &neutral[TIERS[slot - 5]];
                        if !r.on_sale && ids.contains(id) {
                            chance +=
                                price_fraction(r, if slot == 6 { 86. } else { 172. }, 0.05, false)
                                    / ids.len() as f64;
                        }
                        continue;
                    }
                    let Some(tier) = pool[(slot - 1) / 2].iter().position(|row| row.contains(id))
                    else {
                        continue;
                    };
                    let weight = match tier {
                        2 => z.max(0.),
                        1 if slot == 5 => 1. - z.max(0.),
                        1 => 0.37 + z.min(0.),
                        _ => 0.63 - z,
                    };
                    let base = [50., 75., 150.][tier];
                    let normal = if r.on_sale {
                        0.
                    } else {
                        0.8 * price_fraction(r, base, 0.05, false)
                    };
                    let discount = 0.2 * price_fraction(r, base, 0.05, true);
                    chance +=
                        weight * (normal + discount) / pool[(slot - 1) / 2][tier].len() as f64;
                }
                chance.min(1.)
            }
            _ => 0.,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn a_capsule_can_make_a_first_fight_rare_reachable() {
        let mut party: Party =
            serde_json::from_value(json!({"version":"0.115.0","players":["Fool"]})).unwrap();
        let rule: Rule =
            serde_json::from_value(json!({"kind":"card","value":party.cards(0)["Rare"][0]}))
                .unwrap();
        assert!(rule.validate(&party).is_err());
        party.picks = vec!["large_capsule".to_string()];
        rule.validate(&party).unwrap();
        assert!((1..MAX_ESTIMATE).contains(&expected_seeds(&party, &rule)));
    }
    #[test]
    fn doubles_do_not_square_identical_rules_and_people_are_bound() {
        let p: Party = serde_json::from_value(json!({"players":["Ironclad","Silent"]})).unwrap();
        let r = |rule| serde_json::from_value::<Rule>(rule).unwrap();
        let a = json!({"kind":"opening","value":"silken_tress","who":1});
        assert_eq!(expected_seeds(&p, &r(a.clone())), 9);
        assert_eq!(
            expected_seeds(&p, &r(json!({"kind":"all","children":[a,a]}))),
            9
        );
        assert_eq!(
            expected_seeds(
                &p,
                &r(json!({"kind":"opening","value":"silken_tress","who":-1}))
            ),
            81
        );
        let same = r(
            json!({"kind":"players","min":2,"children":[{"kind":"opening","value":"silken_tress"}]}),
        );
        assert_eq!(expected_seeds(&p, &same), 81);
        let map = r(json!({"kind":"map","value":"Overgrowth"}));
        assert_eq!(expected_seeds(&p, &map), 2);
        assert!((at_least([0.5, 0.5, 0.5].into_iter(), 2) - 0.5).abs() < 1e-9);
    }
}
