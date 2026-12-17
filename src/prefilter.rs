//! Fast necessary checks for the two independent-shuffle builds. Every
//! surviving seed still goes through Rule::matches. Unsupported leaves, nested
//! options, negations and unknown seat bindings never act as hard filters.
use crate::{
    catalog::{CURSES, PAIRS, Party, REGULAR, TIERS, positive_allowed},
    engine::{potion_tier, relic_tier},
    fast::{Backend, Draw},
    query::{Kind::*, Rule},
    rng::{Dice, GAMMA, SeedBlock, mix, roll},
};

#[derive(Clone, Copy)]
pub(crate) struct ShopDraw {
    pub draw: usize,
    pub len: usize,
    pub mask: u64,
    pub slots: u8,
    pub rounded: bool,
}
impl ShopDraw {
    // A child shuffle starts from this exact parent output. The second
    // xoshiro word evolves to b ^ c ^ a. Avoid computing c and a on a hit.
    #[inline]
    fn allows(self, seed: u64) -> bool {
        let a = seed.wrapping_add(GAMMA);
        let b = a.wrapping_add(GAMMA);
        let word = mix(b);
        let i = crate::rng::rank_for(roll(word), self.len, self.rounded);
        if self.slots & 1 != 0 && self.mask >> i & 1 != 0 {
            return true;
        }
        if self.slots == 1 {
            return false;
        }
        let x = mix(a);
        let second = roll(word ^ x ^ mix(b.wrapping_add(GAMMA)));
        let j = crate::rng::rank_for(second, self.len - 1, self.rounded);
        let original = |k| if k == i { self.len - 1 } else { k };
        if self.slots & 2 != 0 && self.mask >> original(j) & 1 != 0 {
            return true;
        }
        if self.slots & 4 == 0 {
            return false;
        }
        // After two transitions the output word is a ^ d ^ (b << 17).
        // Undo each of the preceding virtual swaps in reverse order.
        let third = roll(x ^ mix(b.wrapping_add(2u64.wrapping_mul(GAMMA))) ^ (word << 17));
        let k = crate::rng::rank_for(third, self.len - 2, self.rounded);
        self.mask >> original(if k == j { self.len - 2 } else { k }) & 1 != 0
    }
}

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
    First(Draw),
    Darv {
        draw: usize,
        third: bool,
    },
    Tail(ShopDraw),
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
            Self::First(d) if d.size < 1 << 63 => 0,
            Self::First(_) => 1,
            Self::Darv { .. } => 4,
            Self::Potion { .. } => 1,
            Self::Tail(ShopDraw { slots: 1, .. }) => 2,
            Self::Tail(_) => 3,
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
        if r.kind == Map || matches!(r.kind, EventStatic | Boss | Elite | Enemy) && r.act == 1 {
            // Candidate windows move after exclusions. Only the region can
            // be inferred here, never the original queue position.
            let maps = ["Overgrowth", "Underdocks"];
            let index = match maps.map(|m| r.in_region(p, m)) {
                [true, false] => 0,
                [false, true] => 1,
                _ => return None,
            };
            return Draw::new("act_selection", 0, 2, index, p.version.rounded()).map(Self::First);
        }
        if r.kind == Ancient && r.value == "Darv" && matches!(r.act, 2 | 3) {
            return Some(Self::Darv {
                draw: 6 + 4 * n + 1,
                third: r.act == 3,
            });
        }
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
                    return Draw::new("NEOW", seat, n, index, p.version.rounded()).map(Self::First);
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
                    Some(Self::Tail(ShopDraw {
                        rounded: p.version.rounded(),
                        draw,
                        len: ids.len(),
                        mask,
                        slots: if t == 3 || r.to == 1 { 1 } else { 3 },
                    }))
                } else {
                    let pos = Position::compile(ids, &r.value)?;
                    if r.kind == Shop && t == 3 && r.to <= 3 && (3..=64).contains(&ids.len()) {
                        return Some(Self::Tail(ShopDraw {
                            rounded: p.version.rounded(),
                            draw,
                            len: ids.len(),
                            mask: 1u64 << pos.pos,
                            slots: (1u8 << r.to) - (1u8 << (r.from - 1)),
                        }));
                    }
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
    fn ok(&self, h: u64, rounded: bool) -> bool {
        match *self {
            Self::First(d) => d.accepts(h),
            Self::Darv { draw, third } => {
                let mut rng = Dice::stream(h, "up_front");
                rng.skip(draw);
                let second = rng.index(2) == 1;
                if third {
                    !second && rng.index(2) == 1
                } else {
                    second
                }
            }
            Self::Tail(item) => {
                let mut parent = Dice::stream(h, "up_front");
                parent.skip(item.draw);
                item.allows(parent.draw())
            }
            Self::Bag { draw, pos, lo, hi } => {
                pos.within(child_shuffle(h, draw).rounded(rounded), lo, hi)
            }
            Self::Offer { seat, n, ref slots } => {
                let mut rng = Dice::stream(h.wrapping_add(seat), "NEOW").rounded(rounded);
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
                .within(Dice::new(rng.draw()).rounded(rounded), 0, 2)
            }
            Self::Potion { seat, tier, pos } => {
                let mut r = Dice::stream(h.wrapping_add(seat), "shops").rounded(rounded);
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
                regions[m]
                    .is_some_and(|pos| pos.within(child_shuffle(h, draw).rounded(rounded), lo, hi))
            }
            Self::Chest {
                tier,
                n,
                act,
                pos,
                late,
            } => {
                let mut rolls = Dice::stream(h, "treasure_room_relics").rounded(rounded);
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
                take != 0
                    && pos.within(
                        child_shuffle(h, [1, 0, 2][tier]).rounded(rounded),
                        lo,
                        lo + take + late,
                    )
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Prefilter {
    gates: Vec<Gate>,
    branches: Vec<Vec<Gate>>,
    first: Vec<Draw>,
    shops: Vec<ShopDraw>,
    backend: Backend,
    rounded: bool,
}
impl Prefilter {
    pub(crate) fn new(rule: &Rule, party: &Party) -> Self {
        if !party.version.split_shuffle() {
            return Self::default();
        }
        let compile = |branch: &Rule| {
            let mut leaves = Vec::new();
            branch.mandatory(&mut leaves);
            let mut out = Vec::new();
            for r in leaves {
                if r.who == -1 && r.personal() {
                    for i in 0..party.players.len() {
                        let mut seat = r.clone();
                        seat.who = i as i8 + 1;
                        out.extend(Gate::build(&seat, party));
                    }
                } else {
                    out.extend(Gate::build(r, party));
                }
            }
            out
        };
        let mut out = Self {
            rounded: party.version.rounded(),
            ..Self::default()
        };
        if rule.kind == Any {
            // An OR can be rejected only if every branch can be rejected.
            // E.g. P1 has a specific potion AND two relics, OR P2 has
            // another combination. A potion alone often passes on one seat.
            for branch in &rule.children {
                let mut checks = compile(branch);
                if checks.is_empty() {
                    return Self::default();
                }
                checks.sort_by_key(Gate::rank);
                checks.truncate(3);
                out.branches.push(checks);
            }
            return out;
        }
        let mut gates = compile(rule);
        for (i, pick) in party.picks.iter().enumerate() {
            if let Some(k) = CURSES.iter().position(|x| x == pick) {
                let n = if party.multi() { 9 } else { 10 };
                gates.extend(
                    Draw::new("NEOW", i as u64, n, k, party.version.rounded()).map(Gate::First),
                );
            }
        }
        gates.sort_by_key(Gate::rank);
        for gate in gates {
            if out.first.len() + out.gates.len() + out.shops.len() >= 8 {
                break;
            }
            match gate {
                Gate::First(d) => {
                    if !out.first.contains(&d) {
                        out.first.push(d);
                    }
                }
                Gate::Tail(item) => out.shops.push(item),
                _ => out.gates.push(gate),
            }
        }
        out.shops.sort_by_key(|s| s.draw);
        if !out.first.is_empty() {
            out.backend = Backend::detect();
        }
        out
    }
    pub(crate) fn enabled(&self) -> bool {
        !self.branches.is_empty()
            || !self.gates.is_empty()
            || !self.first.is_empty()
            || !self.shops.is_empty()
    }
    pub(crate) fn sparse(&self) -> bool {
        self.first.first().is_some_and(|d| d.size < 1 << 63) || self.shops.len() >= 2
    }
    pub(crate) fn device_checks(&self) -> (&[Draw], &[ShopDraw]) {
        (&self.first, &self.shops)
    }
}
#[inline]
pub(crate) fn shop_checks(shops: &[ShopDraw], h: u64) -> bool {
    if !shops.is_empty() {
        // Seats refer to draws from one shared parent. Multiple targets
        // can share a bag and must see the very same shuffle seed.
        let mut parent = Dice::stream(h, "up_front");
        let mut next = 0;
        let mut seed = 0;
        for item in shops {
            if item.draw >= next {
                parent.skip(item.draw - next);
                seed = parent.draw();
                next = item.draw + 1;
            }
            if !item.allows(seed) {
                return false;
            }
        }
    }
    true
}
impl Prefilter {
    #[inline]
    fn rest(&self, h: u64) -> bool {
        shop_checks(&self.shops, h) && self.gates.iter().all(|g| g.ok(h, self.rounded))
    }
    pub(crate) fn visit(
        &self,
        block: SeedBlock,
        from: usize,
        len: usize,
        mut accept: impl FnMut(usize) -> bool,
    ) {
        debug_assert!(self.branches.is_empty());
        let (d, others) = match self.first.split_first() {
            Some((d, rest)) => (Some(*d), rest),
            None => (None, &[][..]),
        };
        self.backend.visit(block, from, len, d, |idx, h| {
            !others.iter().all(|d| d.accepts(h)) || !self.rest(h) || accept(idx)
        });
    }
    #[inline]
    pub(crate) fn permits(&self, h: u64) -> bool {
        if self.branches.is_empty() {
            self.first.iter().all(|d| d.accepts(h)) && self.rest(h)
        } else {
            self.branches
                .iter()
                .any(|branch| branch.iter().all(|g| g.ok(h, self.rounded)))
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
    fn all_three_shop_slots_match_full_shuffle() {
        let mut d = Dice::new(31232);
        for len in 3..=64 {
            for _ in 0..128 {
                let seed = d.draw();
                let mut order: Vec<_> = (0..len).collect();
                Dice::new(seed).shuffle(&mut order);
                for slots in 1..=7 {
                    for id in 0..len {
                        let gate = ShopDraw {
                            rounded: false,
                            draw: 0,
                            len,
                            mask: 1 << id,
                            slots,
                        };
                        let expected = order
                            .iter()
                            .rev()
                            .take(3)
                            .enumerate()
                            .any(|(i, &j)| slots & (1 << i) != 0 && id == j);
                        assert_eq!(gate.allows(seed), expected, "{len} {id} {slots}");
                    }
                }
            }
        }
    }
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
                        assert!(g.ok(h, p.version.rounded()), "{code} {r:?}");
                        tested += 1;
                    };
                    check(json!({"kind":"map","value":run.map()}));
                    for act in [2, 3] {
                        if run.act(act).ancient == "Darv" {
                            check(json!({"kind":"ancient","value":"Darv","act":act}));
                        }
                    }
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
