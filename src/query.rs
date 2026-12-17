//! Validated, recursively scoped predicates. An unbound "any" on two leaves
//! may match two different seats. A Players node binds its entire subtree.
use crate::{catalog::*, engine::Run, merchant::Section};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    All,
    Any,
    Not,
    Players,
    Opening,
    Capsule,
    Card,
    Potion,
    Gold,
    ShopCard,
    ShopPotion,
    ShopRelic,
    Shop,
    Relic,
    Map,
    Boss,
    Ancient,
    Event,
    EventStatic,
    Elite,
    Enemy,
    Chest,
}
use Kind::*;

fn one() -> usize {
    1
}
fn common() -> String {
    "Common".into()
}

/// A distinct target needs a distinct position. For items drawn without
/// replacement the windows for the same ID must intersect. Earliest deadline
/// first is an exact matching algorithm for contiguous integer intervals.
fn check_slots<'a>(
    rules: impl Iterator<Item = &'a Rule>,
    unique: bool,
    label: &str,
) -> Result<(), String> {
    let mut windows = BTreeMap::new();
    for r in rules {
        let span = windows.entry(r.value.as_str()).or_insert((r.from, r.to));
        if unique {
            span.0 = span.0.max(r.from);
            span.1 = span.1.min(r.to);
        }
    }
    let mut jobs: Vec<_> = windows.into_values().collect();
    jobs.sort_unstable_by_key(|&(_, end)| end);
    let mut occupied = BTreeSet::new();
    for (start, end) in jobs {
        if !(start..=end).any(|slot| occupied.insert(slot)) {
            return Err(format!(
                "{label}的位置条件互相冲突，请放宽范围或减少必选目标。"
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub kind: Kind,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub who: i8,
    #[serde(default = "one")]
    pub act: usize,
    #[serde(default = "one")]
    pub from: usize,
    #[serde(default = "one")]
    pub to: usize,
    #[serde(default = "common")]
    pub tier: String,
    #[serde(default = "one")]
    pub min: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_price: Option<u16>,
    #[serde(default)]
    pub on_sale: bool,
    #[serde(default)]
    pub children: Vec<Rule>,
}
impl Rule {
    pub(crate) fn personal(&self) -> bool {
        matches!(
            self.kind,
            Opening
                | Capsule
                | Card
                | Potion
                | Gold
                | Shop
                | Relic
                | ShopCard
                | ShopPotion
                | ShopRelic
        )
    }

    fn shop_item_possible(&self, p: &Party, seat: usize) -> bool {
        let data = p.version.data();
        let Some(stock) = &data.merchant else {
            return false;
        };
        let deck = &data.roster[&p.players[seat]];
        let id = &self.value;
        let overlaps = |a, b| self.from <= b && self.to >= a;
        match self.kind {
            ShopRelic => {
                (self.to == 3 && deck.bags["Shop"].contains(id))
                    || (self.from <= 2
                        && !stock.excluded.contains(id)
                        && TIERS.iter().any(|&t| deck.bags[t].contains(id)))
            }
            ShopPotion => deck.potions.values().any(|pool| pool.contains(id)),
            ShopCard => {
                let neutral = if p.multi() { &stock.multi } else { &stock.solo };
                if !self.on_sale
                    && ((overlaps(6, 6) && neutral["Uncommon"].contains(id))
                        || (overlaps(7, 7) && neutral["Rare"].contains(id)))
                {
                    return true;
                }
                let Some(kind) = stock.types.get(id) else {
                    return false;
                };
                let valid_slot = match kind.as_str() {
                    "Attack" => overlaps(1, 2),
                    "Skill" => overlaps(3, 4),
                    "Power" => overlaps(5, 5),
                    _ => false,
                };
                valid_slot
                    && p.cards(seat).iter().any(|(tier, pool)| {
                        (tier != "Rare" || p.ascension < 7 || p.shop_after != Some(0))
                            && pool.contains(id)
                    })
            }
            _ => false,
        }
    }

    fn regions(&self) -> &'static [&'static str] {
        match self.act {
            1 => &["Overgrowth", "Underdocks"],
            2 => &["Hive"],
            _ => &["Glory"],
        }
    }

    pub(crate) fn in_region(&self, party: &Party, name: &str) -> bool {
        let data = party.version.data();
        let region = &data.maps[name];
        match self.kind {
            Map => self.value == name,
            Boss => region.boss.contains(&self.value),
            Event => self.from < region.events.len() && region.events.contains(&self.value),
            EventStatic => {
                region.events.contains(&self.value)
                    && data.event_allowed(&self.value, self.act, party.multi(), None)
                    && self.from <= data.event_max(region, self.act, party.multi())
            }
            Elite => region.elite.contains(&self.value),
            Enemy => {
                let weak = if self.act == 1 { 3 } else { 2 };
                (self.from <= weak && region.weak.contains(&self.value))
                    || (self.to > weak && region.normal.contains(&self.value))
            }
            _ => true,
        }
    }

    fn has_value(&self, party: &Party) -> bool {
        let id = self.value.as_str();
        match self.kind {
            Opening => options(party.multi()).contains(&id),
            ShopCard | ShopPotion | ShopRelic => {
                let mut seats = 0..party.players.len();
                match self.who {
                    -1 => seats.all(|i| self.shop_item_possible(party, i)),
                    0 => seats.any(|i| self.shop_item_possible(party, i)),
                    n => self.shop_item_possible(party, n as usize - 1),
                }
            }
            Gold => {
                let range = if party.ascension >= 3 {
                    7..=15
                } else {
                    10..=20
                };
                party.version.detailed_rewards() && range.into_iter().any(|n| n.to_string() == id)
            }
            Potion if matches!(id, "yes" | "no") => true,
            Card | Shop | Relic | Capsule | Potion => {
                party.players.iter().enumerate().any(|(i, h)| {
                    if self.who > 0 && self.who as usize != i + 1 {
                        return false;
                    }
                    let d = &party.version.data().roster[h];
                    if self.kind == Capsule {
                        party.version.detailed_rewards()
                            && TIERS.iter().any(|&t| d.bags[t].contains(&self.value))
                    } else if self.kind == Potion {
                        d.potions.values().any(|v| v.contains(&self.value))
                    } else if self.kind == Card {
                        let pools = party.cards(i);
                        pools.values().any(|v| v.contains(&self.value))
                    } else {
                        let tier = if self.kind == Shop {
                            "Shop"
                        } else {
                            self.tier.as_str()
                        };
                        d.bags[tier].contains(&self.value)
                    }
                })
            }
            Map => matches!(id, "Overgrowth" | "Underdocks"),
            Boss | Elite | Enemy | Event | EventStatic => self
                .regions()
                .iter()
                .any(|name| self.in_region(party, name)),
            Ancient => ANCIENTS[self.act - 1].contains(&id),
            Chest => {
                party
                    .version
                    .data()
                    .shared
                    .values()
                    .any(|v| v.contains(&self.value))
                    && (self.act != 3 || !party.version.data().late.contains(&self.value))
            }
            _ => false,
        }
    }

    pub fn validate(&self, party: &Party) -> Result<(), String> {
        self.validate_for_simulation(party, false)
    }
    pub(crate) fn validate_for_simulation(
        &self,
        party: &Party,
        simulation: bool,
    ) -> Result<(), String> {
        party.check_for_simulation(simulation)?;
        let mut nodes = 0;
        self.check(party, false, true, 0, &mut nodes)
    }

    /// Assumes a checked party and act. Also used by the local tool catalog.
    pub(crate) fn max_position(&self, p: &Party) -> usize {
        match self.kind {
            Card | Potion | Gold | ShopPotion | ShopRelic => 3,
            ShopCard => 7,
            Shop | Relic => {
                let tier = if self.kind == Shop {
                    "Shop"
                } else {
                    &self.tier
                };
                p.players
                    .iter()
                    .map(|h| p.version.data().roster[h].bags[tier].len())
                    .min()
                    .unwrap()
            }
            Event | EventStatic => self
                .regions()
                .iter()
                .map(|&name| {
                    let data = p.version.data();
                    let region = &data.maps[name];
                    if self.kind == EventStatic {
                        data.event_max(region, self.act, p.multi())
                    } else {
                        region.events.len() - 1
                    }
                })
                .max()
                .unwrap(),
            Enemy => (if p.multi() { 15 } else { 16 }) - self.act,
            Elite => 15,
            _ => 1,
        }
    }

    pub(crate) fn check(
        &self,
        p: &Party,
        bound: bool,
        required: bool,
        depth: usize,
        nodes: &mut usize,
    ) -> Result<(), String> {
        *nodes += 1;
        if *nodes > 100 || depth > 10 {
            return Err("条件最多 100 项、10 层。".into());
        }
        if self.on_sale && self.kind != ShopCard {
            return Err("仅首店卡牌可以指定打折。".into());
        }
        if self.max_price.is_some_and(|n| {
            !(1..=999).contains(&n) || !matches!(self.kind, ShopCard | ShopRelic | ShopPotion)
        }) {
            return Err("最高标价仅适用于首店商品，可填 1–999。".into());
        }
        let n = p.players.len();
        if matches!(self.kind, All | Any | Not | Players) {
            if self.children.is_empty() || (self.kind == Not && self.children.len() != 1) {
                return Err("请补全条件组，排除组只能包含一个条件或组合。".into());
            }
            if self.kind == Players && (bound || !(1..=n).contains(&self.min)) {
                return Err("人数条件不能嵌套，匹配人数需在队伍规模内。".into());
            }
            for c in &self.children {
                c.check(
                    p,
                    bound || self.kind == Players,
                    required && matches!(self.kind, All | Players),
                    depth + 1,
                    nodes,
                )?;
            }
            if required && matches!(self.kind, All | Players) {
                self.contradictions(p, bound || self.kind == Players)?;
            }
            return Ok(());
        }
        if !self.children.is_empty()
            || self.who < -1
            || self.who > n as i8
            || ((bound || !self.personal()) && self.who != 0)
            || (bound && !self.personal())
        {
            return Err("请检查席位。人数分组中仅允许未指定席位的个人条件。".into());
        }
        if !(1..=3).contains(&self.act) || !TIERS.contains(&self.tier.as_str()) {
            return Err("幕数或遗物稀有度无效。".into());
        }
        if self.kind == EventStatic {
            let data = p.version.data();
            if data.event_rules.is_empty() {
                return Err("本版本没有事件前提数据，请改查原始事件队列。".into());
            }
            if !data.event_allowed(&self.value, self.act, p.multi(), None) {
                return Err(format!(
                    "当前幕数或队伍人数不满足「{}」的事件前提。",
                    self.value
                ));
            }
        }
        let max = self.max_position(p);
        if self.from < 1 || self.from > self.to || self.to > max {
            return Err(format!("位置范围应在 1–{max} 之间。"));
        }
        if !self.has_value(p) {
            return Err(format!("当前队伍或幕数不支持「{}」。", self.value));
        }
        if required && matches!(self.kind, Card | Shop | Relic | Capsule | Potion) {
            let mut possible = 0;
            for (i, hero) in p.players.iter().enumerate() {
                if self.who > 0 && self.who as usize != i + 1 {
                    continue;
                }
                let deck = &p.version.data().roster[hero];
                let allowed = match self.kind {
                    Card => {
                        let cards = p.cards(i);
                        let wheel_possible = p.version.detailed_rewards()
                            && matches!(
                                p.pick(i),
                                "large_capsule" | "small_capsule" | "neows_bones"
                            );
                        let earliest: usize = if p.ascension >= 7 { 3 } else { 2 };
                        let earliest = if wheel_possible {
                            earliest.div_ceil(2)
                        } else {
                            earliest
                        };
                        cards["Common"].contains(&self.value)
                            || cards["Uncommon"].contains(&self.value)
                            || (self.to >= earliest && cards["Rare"].contains(&self.value))
                    }
                    Potion => {
                        matches!(self.value.as_str(), "yes" | "no")
                            || deck.potions.values().any(|v| v.contains(&self.value))
                    }
                    Capsule => TIERS.iter().any(|&t| deck.bags[t].contains(&self.value)),
                    Shop => deck.bags["Shop"].contains(&self.value),
                    _ => deck.bags[&self.tier].contains(&self.value),
                };
                possible += usize::from(allowed);
            }
            if possible == 0 || (self.who == -1 && possible < n) {
                return Err(format!(
                    "「{}」在所选席位或位置范围内无法出现，请调整玩家或范围。",
                    self.value
                ));
            }
        }
        Ok(())
    }

    // Reorder siblings only, preserving logical scopes and search order.
    pub(crate) fn prioritize(&mut self, version: Version) {
        for child in &mut self.children {
            child.prioritize(version);
        }
        if matches!(self.kind, All | Any | Players) {
            // An AND can reject a seed with one rare store predicate.
            // In an OR, frequent rewards are better early positive matches.
            let early_shops = version.split_shuffle() && self.kind != Any;
            self.children.sort_by_key(|child| child.cost(early_shops));
        }
    }
    fn cost(&self, early_shops: bool) -> u8 {
        match self.kind {
            Map => 0,
            Opening => 1,
            Shop if early_shops && self.to <= 3 => 2,
            ShopRelic if early_shops => 3,
            Card | Potion | Gold if early_shops && self.to > 1 => 4,
            Card | Potion | Gold | ShopPotion => 2,
            Event | EventStatic if self.act == 1 => 5,
            Chest | ShopRelic => 5,
            Shop | Relic | Capsule => 6,
            ShopCard => 8,
            All | Any | Players | Not => self
                .children
                .iter()
                .map(|c| c.cost(false))
                .min()
                .unwrap_or(7),
            _ => 7,
        }
    }

    /// Only walk through AND. Do not carry seat bindings into/out of
    /// independent player groups or promote alternatives to requirements.
    pub(crate) fn mandatory<'a>(&'a self, out: &mut Vec<&'a Self>) {
        match self.kind {
            All => self.children.iter().for_each(|child| child.mandatory(out)),
            Players | Any | Not => (),
            _ => out.push(self),
        }
    }

    // Reject obvious contradictions only in a positive conjunction. Never
    // collapse independent existential conditions into the same player.
    fn contradictions(&self, p: &Party, bound: bool) -> Result<(), String> {
        let mut rules = Vec::new();
        for child in &self.children {
            child.mandatory(&mut rules);
        }
        let mut darv = false;
        for act in 1..=3 {
            let targets = |kind| {
                rules
                    .iter()
                    .filter(|c| c.kind == kind && c.act == act)
                    .map(|c| c.value.as_str())
                    .collect::<BTreeSet<_>>()
            };
            if targets(Boss).len() > if act == 3 && p.ascension == 10 { 2 } else { 1 } {
                return Err(format!("第 {act} 幕无法同时出现这些首领。"));
            }
            let ancient = targets(Ancient);
            if ancient.len() > 1 {
                return Err(format!("第 {act} 幕只能出现一位先古。"));
            }
            if ancient.contains("Darv") && std::mem::replace(&mut darv, true) {
                return Err("第二幕与第三幕不能同时出现 Darv。".into());
            }
            if act == 3
                && let Some(&name) = ancient.first()
            {
                let data = p.version.data();
                let max = data.candidate_count(&data.maps["Glory"], 3, p.multi(), Some(name));
                for r in rules.iter().filter(|r| r.kind == EventStatic && r.act == 3) {
                    if !data.event_allowed(&r.value, 3, p.multi(), Some(name)) || r.from > max {
                        return Err("第三幕先古与所选事件候选或位置互相冲突。".into());
                    }
                }
            }
            if targets(Chest).len() > p.players.len() {
                return Err(format!("第 {act} 幕宝箱的不同遗物数不能超过队伍人数。"));
            }
            for kind in [Event, EventStatic, Enemy, Elite] {
                check_slots(
                    rules
                        .iter()
                        .copied()
                        .filter(|r| r.kind == kind && r.act == act),
                    matches!(kind, Event | EventStatic),
                    "事件或遭遇",
                )?;
            }
        }
        if !["Overgrowth", "Underdocks"].iter().any(|m| {
            rules
                .iter()
                .filter(|c| c.kind == Map || c.act == 1)
                .all(|c| c.in_region(p, m))
        }) {
            return Err("第一幕区域、首领、事件或遭遇条件互相冲突。".into());
        }
        for i in 0..p.players.len() {
            // Unbound "any player" may refer to different people per leaf.
            let seat = rules.iter().copied().filter(|c| {
                c.personal() && (bound || !p.multi() || c.who == -1 || c.who == i as i8 + 1)
            });
            let mut wants: BTreeSet<&str> = seat
                .clone()
                .filter(|c| c.kind == Opening)
                .map(|c| c.value.as_str())
                .collect();
            if !bound && !p.pick(i).is_empty() {
                wants.insert(p.pick(i));
            }
            let curses: Vec<_> = wants
                .iter()
                .copied()
                .filter(|id| CURSES.contains(id))
                .collect();
            if curses.len() > 1
                || wants.len() - curses.len() > 2
                || PAIRS
                    .iter()
                    .any(|pair| pair.iter().all(|x| wants.contains(x)))
                || curses
                    .iter()
                    .any(|bad| wants.iter().any(|v| !positive_allowed(v, bad, p.multi())))
            {
                return Err("同一玩家的开局选项互斥，或超过两个正面和一个诅咒选项。".into());
            }
            let sale = seat
                .clone()
                .filter(|c| c.on_sale)
                .map(|c| &c.value)
                .collect::<BTreeSet<_>>();
            if sale.len() > 1 {
                return Err("同一玩家的首店只能有一张打折卡。".into());
            }
            for kind in [ShopRelic, ShopCard, ShopPotion, Shop, Gold] {
                check_slots(
                    seat.clone().filter(|c| c.kind == kind),
                    kind != Gold,
                    "同一玩家的商店或金币",
                )?;
            }
            for tier in TIERS {
                check_slots(
                    seat.clone().filter(|c| c.kind == Relic && c.tier == tier),
                    true,
                    "同一玩家的遗物袋",
                )?;
            }
            for pos in 1..=3 {
                let drops = seat
                    .clone()
                    .filter(|c| c.kind == Potion && c.from == pos && c.to == pos)
                    .map(|r| r.value.as_str())
                    .collect::<BTreeSet<_>>();
                if (drops.contains("no") && drops.len() > 1)
                    || drops.len() > 1 + usize::from(drops.contains("yes"))
                {
                    return Err("同一场战斗的药水掉落条件互相冲突。".into());
                }
            }
            for special in seat.clone().filter(|r| r.kind == ShopRelic && r.from == 3) {
                if seat.clone().any(|r| {
                    r.kind == Shop
                        && ((r.to == 1 && r.value != special.value)
                            || (r.from > 1 && r.value == special.value))
                }) {
                    return Err("首店第三栏和商店专属遗物序列的第一项必须一致。".into());
                }
            }
            if bound {
                break;
            }
        }
        Ok(())
    }

    pub fn matches(&self, run: &Run<'_>) -> bool {
        run.can_pick() && self.eval(run, None)
    }

    // Result cards only show the opening and act summary. Keep group
    // membership in the caller's order before prioritizing the search tree.
    pub(crate) fn collect_groups(&self, out: &mut Vec<Self>) {
        if self.kind == Players {
            out.push(self.clone());
        } else {
            for child in &self.children {
                child.collect_groups(out);
            }
        }
    }

    pub(crate) fn matching_seats<'a>(&'a self, r: &'a Run<'_>) -> impl Iterator<Item = usize> + 'a {
        (0..r.party.players.len()).filter(|&i| self.children.iter().all(|c| c.eval(r, Some(i))))
    }

    pub(crate) fn eval(&self, r: &Run<'_>, seat: Option<usize>) -> bool {
        let seats = 0..r.party.players.len();
        match self.kind {
            All => self.children.iter().all(|c| c.eval(r, seat)),
            Any => self.children.iter().any(|c| c.eval(r, seat)),
            Not => !self.children[0].eval(r, seat),
            Players => self.matching_seats(r).take(self.min).count() >= self.min,
            _ if self.personal() => {
                if let Some(i) = seat {
                    return self.player(r, i);
                }
                match self.who {
                    -1 => seats.into_iter().all(|i| self.player(r, i)),
                    0 => seats.into_iter().any(|i| self.player(r, i)),
                    x => self.player(r, x as usize - 1),
                }
            }
            Map => r.map() == self.value.as_str(),
            Chest => r.chests()[self.act - 1].contains(&self.value.as_str()),
            Event => self.window(r.events(self.act)),
            EventStatic => {
                let data = r.party.version.data();
                let multi = r.party.multi();
                let ancient = (self.act == 3).then(|| r.act(3).ancient);
                r.events(self.act)
                    .iter()
                    .filter(|id| data.event_allowed(id, self.act, multi, ancient))
                    .take(self.to)
                    .skip(self.from - 1)
                    .any(|id| *id == self.value.as_str())
            }
            _ => {
                let a = r.act(self.act);
                match self.kind {
                    Boss => a.bosses.contains(&self.value.as_str()),
                    Ancient => a.ancient == self.value.as_str(),
                    Elite => self.window(&a.elites),
                    Enemy => self.window(&a.enemies),
                    _ => false,
                }
            }
        }
    }
    fn window(&self, items: &[&str]) -> bool {
        items
            .iter()
            .take(self.to)
            .skip(self.from - 1)
            .any(|s| *s == self.value.as_str())
    }
    pub(crate) fn item_matches(&self, a: &crate::merchant::Item) -> bool {
        a.id == self.value
            && (!self.on_sale || a.sale)
            && self.max_price.is_none_or(|price| a.cost <= price)
    }

    pub(crate) fn battle_matches(&self, b: &crate::engine::Battle) -> bool {
        let id = self.value.as_str();
        match self.kind {
            Card => b.cards.contains(&id) || b.extra_cards.is_some_and(|v| v.contains(&id)),
            Gold => b.gold.is_some_and(|n| id.parse::<u8>() == Ok(n)),
            Potion => match id {
                "yes" => b.potion,
                "no" => !b.potion,
                _ => b.potion_id == Some(id),
            },
            _ => false,
        }
    }

    fn player(&self, r: &Run<'_>, i: usize) -> bool {
        match self.kind {
            Opening => r.offer(i).contains(&self.value.as_str()),
            Capsule => r.capsule(i).contains(&self.value.as_str()),
            ShopRelic if self.from == 3 && self.max_price.is_none() => {
                r.shop_order(i, 1)[0] == self.value
            }
            ShopCard | ShopPotion | ShopRelic => {
                let section = match self.kind {
                    ShopCard => Section::Cards,
                    ShopRelic => Section::Relics,
                    _ => Section::Potions,
                };
                let items = r.shelf(i, section);
                items
                    .iter()
                    .take(self.to)
                    .skip(self.from - 1)
                    .any(|a| self.item_matches(a))
            }
            Shop => self.window(r.shop_order(i, self.to)),
            Relic => self.window(&r.bags(i)[self.tier.as_str()]),
            Card | Potion | Gold => r.with_fights(i, self.to, |fights| {
                fights[self.from - 1..]
                    .iter()
                    .any(|b| self.battle_matches(b))
            }),
            _ => false,
        }
    }
}
