//! Fast necessary checks for the two independent-shuffle builds. Every
//! surviving seed still goes through Rule::matches. Unsupported leaves, nested
//! options, negations and unknown seat bindings never act as hard filters.
use crate::{
    catalog::{CURSES, PAIRS, Party, REGULAR, TIERS, positive_allowed},
    engine::{potion_tier, relic_tier},
    query::{Kind::*, Rule},
    rng::Dice,
};

#[derive(Clone, Copy)]
struct Position {
    len: usize,
    pos: usize,
}
impl Position {
    fn compile(ids: &[String], id: &str) -> Option<Self> {
        if ids.iter().filter(|s| *s == id).count() != 1 {
            return None;
        }
        Some(Self {
            len: ids.len(),
            pos: ids.iter().position(|s| s == id)?,
        })
    }
    /// Track one item through a shuffle, using zero-based [lo, hi).
    fn within(self, mut rng: Dice, lo: usize, hi: usize) -> bool {
        if lo >= hi {
            return false;
        }
        let mut pos = self.pos;
        for last in (lo.max(1)..self.len).rev() {
            let j = rng.index(last + 1);
            if j == pos {
                return last < hi;
            }
            if pos == last {
                pos = j
            }
        }
        lo == 0
    }
}
#[derive(Clone, Copy, Default)]
struct Slot {
    len: u8,
    pos: u8,
    flips: u8,
    pair: u8,
    side: u8,
}
#[derive(Clone)]
enum Gate {
    Tail {
        draw: usize,
        len: usize,
        mask: u64,
        one: bool,
    },
    Potion {
        seat: u64,
        tier: usize,
        pos: Position,
    },
    Bag {
        draw: usize,
        pos: Position,
        lo: usize,
        hi: usize,
    },
    Event {
        draw: usize,
        regions: [Option<Position>; 2],
        lo: usize,
        hi: usize,
    },
    Chest {
        tier: usize,
        pos: Position,
        n: usize,
        act: usize,
        late: usize,
    },
    Curse {
        seat: u64,
        n: usize,
        index: usize,
    },
    Offer {
        seat: u64,
        n: usize,
        slots: [Slot; 10],
    },
}
fn child_shuffle(seed: u64, k: usize) -> Dice {
    let mut r = Dice::stream(seed, "up_front");
    r.skip(k);
    Dice::new(r.draw())
}
impl Gate {
    fn rank(&self) -> usize {
        match self {
            Self::Curse { .. } => 0,
            Self::Potion { .. } => 1,
            Self::Tail { one: true, .. } => 2,
            Self::Tail { .. } => 3,
            Self::Bag { pos, lo, .. } if pos.len - lo <= 3 => 4,
            Self::Offer { .. } => 5,
            Self::Bag { .. } => 6,
            Self::Event { .. } => 7,
            Self::Chest { .. } => 8,
        }
    }
    fn build(r: &Rule, p: &Party) -> Option<Self> {
        let d = p.version.data();
        let n = p.players.len();
        // Raw indices only. Filtering blocked events moves the candidate
        // window forward, so EventStatic cannot use this test.
        if r.kind == Event && r.act == 1 {
            let regions = ["Overgrowth", "Underdocks"]
                .map(|m| Position::compile(&d.maps[m].events, &r.value));
            if ["Overgrowth", "Underdocks"]
                .iter()
                .any(|m| d.maps[*m].events.iter().filter(|x| *x == &r.value).count() > 1)
            {
                return None;
            }
            return Some(Self::Event {
                // Shared and personal inventories, then the three ancient draws.
                draw: 6 + 4 * n + 3,
                regions,
                lo: r.from,
                hi: r.to + 1,
            });
        }
        if r.kind == Chest {
            let mut pools = TIERS
                .iter()
                .enumerate()
                .filter(|(_, k)| d.shared[**k].contains(&r.value));
            let (tier, k) = pools.next()?;
            if pools.next().is_some() {
                return None;
            }
            let ids = &d.shared[*k];
            let pos = Position::compile(ids, &r.value)?;
            // Widen the tail for every item that could be skipped in Act 3.
            let late = if r.act == 3 {
                ids.iter().filter(|x| d.late.contains(x)).count()
            } else {
                0
            };
            return Some(Self::Chest {
                tier,
                pos,
                n,
                act: r.act,
                late,
            });
        }
        let i = match r.who {
            1..=8 => r.who as usize - 1,
            -1 => 0,
            0 if n == 1 => 0,
            _ => return None,
        };
        let deck = &d.roster[&p.players[i]];
        let seat = i as u64;
        match r.kind {
            Opening => {
                let n = if p.multi() { 9 } else { 10 };
                if let Some(index) = CURSES.iter().position(|&x| x == r.value) {
                    return Some(Self::Curse { seat, n, index });
                }
                let slots = CURSES.map(|curse| {
                    let mut s = Slot {
                        pos: 255,
                        ..Slot::default()
                    };
                    for id in REGULAR {
                        if positive_allowed(id, curse, p.multi()) {
                            if id == r.value {
                                s.pos = s.len
                            }
                            s.len += 1;
                        }
                    }
                    for pair in PAIRS {
                        if positive_allowed(pair[0], curse, p.multi()) {
                            s.flips += 1;
                            if let Some(idx) = pair.iter().position(|&x| x == r.value) {
                                s.pos = s.len;
                                s.pair = s.flips;
                                s.side = idx as u8;
                            }
                            s.len += 1;
                        }
                    }
                    s
                });
                Some(Self::Offer { seat, n, slots })
            }
            ShopPotion if r.to == 1 => {
                let mut pools = TIERS
                    .iter()
                    .enumerate()
                    .filter(|(_, k)| deck.potions[**k].contains(&r.value));
                let (tier, k) = pools.next()?;
                if pools.next().is_some() {
                    return None;
                }
                Some(Self::Potion {
                    seat,
                    tier,
                    pos: Position::compile(&deck.potions[*k], &r.value)?,
                })
            }
            ShopRelic | Shop | Relic => {
                let mut pools = ["Uncommon", "Common", "Rare", "Shop"]
                    .into_iter()
                    .enumerate()
                    .filter(|(_, k)| deck.bags[*k].contains(&r.value));
                let (t, k) = pools.next()?;
                if pools.next().is_some() {
                    return None;
                }
                let ids = &deck.bags[k];
                let draw = 6 + 4 * i + t;
                if r.kind == ShopRelic {
                    if !(2..=64).contains(&ids.len()) {
                        return None;
                    }
                    let ex = &d.merchant.as_ref()?.excluded;
                    // A forbidden draw can move the target past either of the
                    // first two positions. Keep such seeds for the full model.
                    let mut mask = 0;
                    for (j, x) in ids.iter().enumerate() {
                        if *x == r.value || t != 3 && ex.contains(x) {
                            mask |= 1u64 << j
                        }
                    }
                    Some(Self::Tail {
                        draw,
                        len: ids.len(),
                        mask,
                        one: t == 3 || r.to == 1,
                    })
                } else {
                    let pos = Position::compile(ids, &r.value)?;
                    let (lo, hi) = if r.kind == Shop {
                        if t != 3 {
                            return None;
                        }
                        (ids.len() - r.to, ids.len() + 1 - r.from)
                    } else {
                        if r.tier != k {
                            return None;
                        }
                        (r.from - 1, r.to)
                    };
                    Some(Self::Bag { draw, pos, lo, hi })
                }
            }
            _ => None,
        }
    }
    #[inline]
    fn ok(&self, h: u64) -> bool {
        match *self {
            Self::Tail {
                draw,
                len,
                mask,
                one,
            } => {
                let mut r = child_shuffle(h, draw);
                let i = r.index(len);
                if mask >> i & 1 != 0 {
                    return true;
                }
                if one {
                    return false;
                }
                let j = r.index(len - 1);
                mask >> (if j == i { len - 1 } else { j }) & 1 != 0
            }
            Self::Bag { draw, pos, lo, hi } => pos.within(child_shuffle(h, draw), lo, hi),
            Self::Curse { seat, n, index } => {
                Dice::stream(h.wrapping_add(seat), "NEOW").index(n) == index
            }
            Self::Offer { seat, n, ref slots } => {
                let mut rng = Dice::stream(h.wrapping_add(seat), "NEOW");
                let s = slots[rng.index(n)];
                if s.pos == 255 {
                    return false;
                }
                for k in 1..=s.flips {
                    let v = rng.index(2);
                    if k == s.pair && v != s.side as usize {
                        return false;
                    }
                }
                (Position {
                    len: s.len as usize,
                    pos: s.pos as usize,
                })
                .within(Dice::new(rng.draw()), 0, 2)
            }
            Self::Potion { seat, tier, pos } => {
                let mut r = Dice::stream(h.wrapping_add(seat), "shops");
                r.skip(5);
                potion_tier(&mut r) == tier && r.index(pos.len) == pos.pos
            }
            Self::Event {
                draw,
                regions,
                lo,
                hi,
            } => {
                let m = Dice::stream(h, "act_selection").index(2);
                regions[m].is_some_and(|pos| pos.within(child_shuffle(h, draw), lo, hi))
            }
            Self::Chest {
                tier,
                n,
                act,
                pos,
                late,
            } => {
                let mut rolls = Dice::stream(h, "treasure_room_relics");
                let mut lo = 0;
                let mut take = 0;
                for a in 1..=act {
                    if a > 1 {
                        rolls.draw();
                    }
                    lo += take;
                    take = 0;
                    for _ in 0..n {
                        take += usize::from(relic_tier(&mut rolls) == tier)
                    }
                }
                take != 0 && pos.within(child_shuffle(h, [1, 0, 2][tier]), lo, lo + take + late)
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Prefilter {
    gates: Vec<Gate>,
    any: bool,
}
impl Prefilter {
    pub(crate) fn new(rule: &Rule, party: &Party) -> Self {
        if !party.version.split_shuffle() {
            return Self::default();
        }
        let compile = |branch: &Rule| {
            let mut leaves = Vec::new();
            branch.mandatory(&mut leaves);
            leaves
                .into_iter()
                .filter_map(|r| Gate::build(r, party))
                .collect::<Vec<_>>()
        };
        let any = rule.kind == Any;
        let mut gates = Vec::new();
        if any {
            // An OR can be rejected only if every branch can be rejected.
            for branch in &rule.children {
                let Some(gate) = compile(branch).into_iter().min_by_key(Gate::rank) else {
                    return Self::default();
                };
                gates.push(gate);
            }
        } else {
            gates = compile(rule);
            gates.sort_by_key(Gate::rank);
            gates.truncate(4);
        }
        Self { gates, any }
    }
    pub(crate) fn enabled(&self) -> bool {
        !self.gates.is_empty()
    }
    #[inline]
    pub(crate) fn permits(&self, h: u64) -> bool {
        if self.any {
            self.gates.iter().any(|g| g.ok(h))
        } else {
            self.gates.iter().all(|g| g.ok(h))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::Version,
        engine::Run,
        rng::{ALPHABET, SeedBlock, hash},
    };
    use serde_json::json;
    #[test]
    fn mandatory_filters_never_discard_reference_positives() {
        let mut dice = Dice::new(12345);
        let mut tested = 0;
        for version in [Version::Beta113, Version::Beta115] {
            for n in [1, 2, 3, 4, 8] {
                for _ in 0..512 {
                    let mut bytes = [0u8; 12];
                    for b in &mut bytes {
                        *b = ALPHABET[dice.index(34)];
                    }
                    let code = std::str::from_utf8(&bytes).unwrap();
                    let h = hash(code);
                    let split = SeedBlock::new(bytes);
                    assert_eq!(split.at(0), Some(h));
                    let heroes = [
                        "Silent",
                        "Defect",
                        "Ironclad",
                        "Fool",
                        "Regent",
                        "Necrobinder",
                    ];
                    let p = Party {
                        version,
                        players: (0..n).map(|_| heroes[dice.index(6)].into()).collect(),
                        ascension: dice.index(11) as u8,
                        picks: vec![],
                        shop_after: Some(dice.index(4) as u8),
                        card_unlocks: (0..n).map(|_| dice.index(4) as u8).collect(),
                    };
                    let run = Run::new(code, &p);
                    let mut check = |v| {
                        let r: Rule = serde_json::from_value(v).unwrap();
                        assert!(r.matches(&run));
                        let g = Gate::build(&r, &p).unwrap();
                        assert!(g.ok(h), "{code} {r:?}");
                        tested += 1;
                    };
                    for i in 0..n {
                        for x in run.offer(i) {
                            check(json!({"kind":"opening","who":i+1,"value":x}))
                        }
                        let bags = run.bags(i);
                        let stock = run.merchant(i).unwrap();
                        for (j, item) in stock.relics.iter().enumerate() {
                            check(
                                json!({"kind":"shoprelic","who":i+1,"value":item.id,"from":j+1,"to":j+1,"max_price":item.cost}),
                            );
                        }
                        check(json!({"kind":"shoppotion","who":i+1,"value":stock.potions[0].id}));
                        for t in ["Common", "Uncommon", "Rare", "Shop"] {
                            let idx = dice.index(bags[t].len());
                            check(
                                json!({"kind":if t=="Shop"{"shop"}else{"relic"},"tier":if t=="Shop"{"Common"}else{t},"who":i+1,"value":bags[t][idx],"from":idx+1,"to":idx+1}),
                            );
                        }
                    }
                    for (a, items) in run.chests().iter().enumerate() {
                        for id in items {
                            check(json!({"kind":"chest","value":id,"act":a+1}));
                        }
                    }
                    let events = run.events(1);
                    for k in [0, dice.index(events.len()), events.len() - 1] {
                        check(json!({"kind":"event","value":events[k],"from":k+1,"to":k+1}));
                    }
                }
            }
        }
        assert!(tested > 200_000);
    }
}
