//! Estimate work, never query truth. Materialize the marginal odds once per
//! scenario, map and seat. Leaving one card out then costs only arithmetic.
//! Independent draws, eligibility and correlations are approximations.
use super::{
    Expr, Form, Kind, Program, Rule,
    drill::{Check, Relation, Set, Target},
    expr::leaf,
};
use crate::{
    catalog::{self, Party},
    effects,
    estimate::{MAX_ESTIMATE, Model, at_least, opening},
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn pool_rate(v: &Set, n: usize, slots: usize) -> f64 {
    let n = n.max(1);
    let mut p = 1.;
    for i in 0..v.all.len() {
        p *= slots.saturating_sub(i) as f64 / n.saturating_sub(i).max(1) as f64;
    }
    let remaining = slots.saturating_sub(v.all.len()) as i32;
    let rest = n.saturating_sub(v.all.len()).max(1) as f64;
    if !v.any.is_empty() {
        p *= 1. - (1. - (v.any.len() as f64 / rest).min(1.)).powi(remaining);
    }
    p * (1. - (v.none.len() as f64 / rest).min(1.)).powi(remaining)
}

fn card_count(p: &Party, i: usize) -> usize {
    p.cards(i).values().map(Vec::len).sum()
}

fn marginal(check: &Check, model: &Model<'_>, i: usize) -> f64 {
    let party = model.party;
    match check {
        Check::Opening { key, take, parts } => {
            if *take && party.pick(i) != *key {
                return 0.;
            }
            let mut p = model.chance(&leaf(Kind::Opening, key), Some(i));
            let pool = catalog::options(party.multi()).len().saturating_sub(1);
            let mut required = BTreeSet::new();
            for part in parts {
                if *key == "neows_bones" && part.parent != "NEOWS_BONES" {
                    required.insert(part.parent);
                }
                let (n, draws) = match part.target {
                    Target::Direct => {
                        required.extend(part.set.all.iter().copied());
                        let rest = Set {
                            all: vec![],
                            any: part.set.any.clone(),
                            none: part.set.none.clone(),
                        };
                        p *= pool_rate(&rest, pool, 2usize.saturating_sub(part.set.all.len()));
                        continue;
                    }
                    Target::Attached => (10, 1),
                    Target::Held => (11, 2),
                    Target::Relics => {
                        let d = &party.version.data().roster[&party.players[i]];
                        (
                            catalog::TIERS.iter().map(|t| d.bags[*t].len()).sum(),
                            if part.parent == "LARGE_CAPSULE" { 2 } else { 1 },
                        )
                    }
                    Target::Group(_) | Target::Added => match part.parent {
                        "HEFTY_TABLET" => (party.cards(i)["Rare"].len(), 3),
                        "ARCANE_SCROLL" => (party.cards(i)["Rare"].len(), 1),
                        "LEAD_PAPERWEIGHT" => (66, 2),
                        "MASSIVE_SCROLL" => (6, 3),
                        _ => (card_count(party, i), 3),
                    },
                    Target::Transform(_) => (card_count(party, i), 1),
                    Target::Potions => (48, if part.parent == "PHIAL_HOLSTER" { 2 } else { 1 }),
                };
                p *= pool_rate(&part.set, n, draws);
            }
            for j in 0..required.len() {
                p *= 2_usize.saturating_sub(j) as f64 / pool.saturating_sub(j).max(1) as f64;
            }
            p
        }
        Check::Ancient(a) => catalog::ANCIENTS[a.act - 1]
            .iter()
            .copied()
            .filter(|k| a.identity.matches(&[k]))
            .map(|name| {
                let Some(id) = effects::ANCIENTS.iter().find(|k| effects::same_id(k, name)) else {
                    return 0.;
                };
                let ids = effects::offer_ids(id, a.act);
                if a.offer.all.iter().any(|v| !ids.contains(v))
                    || a.take.is_some_and(|k| !ids.contains(&k))
                {
                    return 0.;
                }
                let p = model.chance(
                    &Rule {
                        act: a.act,
                        ..leaf(Kind::Ancient, name)
                    },
                    None,
                );
                let slots = a.to - a.from + 1;
                let size = ids.len().saturating_sub(a.excluded.len()).max(1);
                let take = if a.take.is_some_and(|k| !a.offer.all.contains(&k)) {
                    slots as f64 / size as f64
                } else {
                    1.
                };
                let cape = a.cape.as_ref().map_or(1., |c| pool_rate(c, 10, 2));
                p * take * cape * pool_rate(&a.offer, size, slots) * pool_rate(&a.detail, 6, 1)
            })
            .sum(),
        Check::Order {
            act,
            effective,
            a,
            rel,
        } => {
            let data = party.version.data();
            let map = &data.maps[[model.first, "Hive", "Glory"][act - 1]];
            let len = if *effective {
                data.event_max(map, *act, party.multi())
            } else {
                map.events.len().saturating_sub(1)
            }
            .max(1);
            let prob = |id: &str, from, to| {
                model.chance(
                    &Rule {
                        act: *act,
                        from,
                        to,
                        ..leaf(
                            if *effective {
                                Kind::EventStatic
                            } else {
                                Kind::Event
                            },
                            id,
                        )
                    },
                    None,
                )
            };
            match rel {
                Relation::Before(b) => 0.5 * prob(a, 1, len) * prob(b, 1, len),
                Relation::Immediately(b) => prob(a, 1, len) * prob(b, 1, len) / len as f64,
                Relation::At(k) => prob(a, *k, *k),
            }
        }
        Check::Outcome { branch, items, .. } => {
            let exists = model.chance(
                &Rule {
                    to: 100,
                    ..leaf(Kind::EventStatic, branch.event)
                },
                None,
            );
            exists
                * pool_rate(
                    items,
                    if branch.items.is_empty() {
                        card_count(party, i)
                    } else {
                        branch.items.len()
                    },
                    branch.count,
                )
        }
    }
}

enum Chance<'a> {
    Omitted,
    Fixed(&'a str, f64),
    And(Vec<Chance<'a>>),
    Or(Vec<Chance<'a>>),
    Invert(Box<Chance<'a>>),
    Seats(Vec<Chance<'a>>, usize),
}
impl<'a> Chance<'a> {
    fn of(e: &'a Expr, m: &Model<'_>, seat: Option<usize>, paths: &mut BTreeSet<&'a str>) -> Self {
        let seats = 0..m.party.players.len();
        match &e.form {
            Form::All(v) => Self::And(v.iter().map(|c| Self::of(c, m, seat, paths)).collect()),
            Form::Any(v) => Self::Or(v.iter().map(|c| Self::of(c, m, seat, paths)).collect()),
            Form::Not(v) => Self::Invert(Box::new(Self::of(v, m, seat, paths))),
            Form::Seats { mask, k, parts } => Self::Seats(
                seats
                    .filter(|i| *mask == 0 || mask & (1 << i) != 0)
                    .map(|i| {
                        Self::And(
                            parts
                                .iter()
                                .map(|c| Self::of(c, m, Some(i), paths))
                                .collect(),
                        )
                    })
                    .collect(),
                *k,
            ),
            Form::Cover { parts, .. } => Self::And(
                parts
                    .iter()
                    .map(|c| {
                        Self::Or(
                            seats
                                .clone()
                                .map(|i| Self::of(c, m, Some(i), paths))
                                .collect(),
                        )
                    })
                    .collect(),
            ),
            form => {
                paths.insert(&e.path);
                let p = match form {
                    Form::Classic(v) => m.chance(v, seat),
                    // No independent probability model for a connected walk.
                    Form::Route(_) => return Self::Omitted,
                    Form::Advanced(c) => marginal(c, m, seat.unwrap_or(0)),
                    _ => unreachable!(),
                };
                Self::Fixed(&e.path, p.clamp(0., 1.))
            }
        }
    }

    fn probability(&self, skip: &str) -> Option<f64> {
        match self {
            Self::Omitted => None,
            Self::Fixed(id, p) => (*id != skip).then_some(*p),
            Self::Invert(c) => Some(1. - c.probability(skip)?),
            Self::And(v) => v
                .iter()
                .filter_map(|c| c.probability(skip))
                .reduce(|a, b| a * b),
            Self::Or(v) => v
                .iter()
                .filter_map(|c| c.probability(skip))
                .reduce(|a, b| a + (1. - a) * b),
            Self::Seats(v, k) => {
                let mut values = v.iter().filter_map(|c| c.probability(skip)).peekable();
                values.peek()?;
                Some(at_least(values, *k))
            }
        }
    }
}

impl Program {
    pub(crate) fn forecast(&self) -> (u64, Vec<Value>) {
        let mut paths = BTreeSet::new();
        let models: Vec<_> = self
            .parties
            .iter()
            .map(|p| {
                let claims = p
                    .picks
                    .iter()
                    .filter(|s| !s.is_empty())
                    .map(|s| opening(s, p.multi()))
                    .product::<f64>();
                let maps = ["Overgrowth", "Underdocks"].map(|first| {
                    self.must
                        .as_ref()
                        .map(|expr| Chance::of(expr, &Model { party: p, first }, None, &mut paths))
                });
                (claims, maps)
            })
            .collect();
        let estimate = |skip: &str| {
            let mut rate = 0.;
            for (claims, maps) in &models {
                let chance = maps
                    .iter()
                    .map(|c| c.as_ref().and_then(|x| x.probability(skip)).unwrap_or(1.))
                    .sum::<f64>()
                    * 0.5;
                rate += (1. - rate) * claims * chance;
            }
            if rate.is_finite() && rate > 0. {
                (rate.recip().ceil() as u64).clamp(1, MAX_ESTIMATE)
            } else {
                MAX_ESTIMATE
            }
        };
        let base = estimate("");
        let mut easier: Vec<_> = paths
            .into_iter()
            .map(|path| (estimate(path), path))
            .filter(|(n, _)| *n < base)
            .collect();
        easier.sort_unstable();
        let hints = easier
            .into_iter()
            .take(3)
            .map(|(n, path)| json!({"path":path,"without":n}))
            .collect();
        (base, hints)
    }
}
