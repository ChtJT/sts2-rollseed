//! Validated, recursively scoped predicates. An unbound "any" on two leaves
//! may match two different seats. A Players node binds its entire subtree.
use crate::{catalog::*, engine::Run};
use serde::{Deserialize, Serialize};

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    All,
    Any,
    Not,
    Players,
    Opening,
    Card,
    Potion,
    Shop,
    Relic,
    Map,
    Boss,
    Ancient,
    Event,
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

#[derive(Debug, Clone, Deserialize, Serialize)]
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
    #[serde(default)]
    pub children: Vec<Rule>,
}
impl Rule {
    fn personal(&self) -> bool {
        matches!(self.kind, Opening | Card | Potion | Shop | Relic)
    }

    fn regions(&self) -> &'static [&'static str] {
        match self.act {
            1 => &["Overgrowth", "Underdocks"],
            2 => &["Hive"],
            _ => &["Glory"],
        }
    }

    fn in_region(&self, name: &str) -> bool {
        let region = &DATA.maps[name];
        match self.kind {
            Map => self.value == name,
            Boss => region.boss.contains(&self.value),
            Event => self.from < region.events.len() && region.events.contains(&self.value),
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
            Potion => matches!(id, "yes" | "no"),
            Card | Shop | Relic => party.players.iter().enumerate().any(|(i, h)| {
                if self.who > 0 && self.who as usize != i + 1 {
                    return false;
                }
                let d = &DATA.roster[h];
                if self.kind == Card {
                    let pools = if party.multi() { &d.multi } else { &d.solo };
                    pools.values().any(|v| v.contains(&self.value))
                } else {
                    let tier = if self.kind == Shop {
                        "Shop"
                    } else {
                        self.tier.as_str()
                    };
                    d.bags[tier].contains(&self.value)
                }
            }),
            Map => matches!(id, "Overgrowth" | "Underdocks"),
            Boss | Elite | Enemy | Event => self.regions().iter().any(|name| self.in_region(name)),
            Ancient => ANCIENTS[self.act - 1].contains(&id),
            Chest => {
                DATA.shared.values().any(|v| v.contains(&self.value))
                    && (self.act != 3 || !DATA.late.contains(&self.value))
            }
            _ => false,
        }
    }

    pub fn validate(&self, party: &Party) -> Result<(), String> {
        party.check()?;
        let mut nodes = 0;
        self.check(party, false, true, 0, &mut nodes)
    }

    fn check(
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
        let max = match self.kind {
            Card | Potion => 3,
            Shop => 26,
            Relic => DATA.roster[&p.players[0]].bags[&self.tier].len(),
            Event => [30, 27, 24][self.act - 1],
            Enemy => (if p.multi() { 15 } else { 16 }) - self.act,
            Elite => 15,
            _ => 1,
        };
        if self.from < 1 || self.from > self.to || self.to > max {
            return Err(format!("位置范围应在 1–{max} 之间。"));
        }
        if !self.has_value(p) {
            return Err(format!("当前队伍或幕数不支持「{}」。", self.value));
        }
        if required && matches!(self.kind, Card | Shop | Relic) {
            let mut possible = 0;
            for (i, hero) in p.players.iter().enumerate() {
                if self.who > 0 && self.who as usize != i + 1 {
                    continue;
                }
                let deck = &DATA.roster[hero];
                let allowed = match self.kind {
                    Card => {
                        let cards = if p.multi() { &deck.multi } else { &deck.solo };
                        let earliest = if p.ascension >= 7 { 3 } else { 2 };
                        cards["Common"].contains(&self.value)
                            || cards["Uncommon"].contains(&self.value)
                            || (self.to >= earliest && cards["Rare"].contains(&self.value))
                    }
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
    pub(crate) fn prioritize(&mut self) {
        for child in &mut self.children {
            child.prioritize();
        }
        if matches!(self.kind, All | Any | Players) {
            self.children.sort_by_key(Self::cost);
        }
    }
    fn cost(&self) -> u8 {
        match self.kind {
            Map => 0,
            Opening => 1,
            Card | Potion => 2,
            Chest => 3,
            Shop | Relic => 4,
            All | Any | Players | Not => self.children.iter().map(Self::cost).min().unwrap_or(5),
            _ => 5,
        }
    }

    // Reject obvious contradictions only in a positive conjunction. Never
    // collapse independent existential conditions into the same player.
    fn contradictions(&self, p: &Party, bound: bool) -> Result<(), String> {
        use std::collections::BTreeSet;
        for act in 1..=3 {
            let bosses: BTreeSet<_> = self
                .children
                .iter()
                .filter(|c| c.kind == Boss && c.act == act)
                .map(|c| &c.value)
                .collect();
            if bosses.len() > if act == 3 && p.ascension == 10 { 2 } else { 1 } {
                return Err(format!("第 {act} 幕无法同时出现这些首领。"));
            }
        }
        if !["Overgrowth", "Underdocks"].iter().any(|m| {
            self.children
                .iter()
                .filter(|c| c.kind == Map || c.act == 1)
                .all(|c| c.in_region(m))
        }) {
            return Err("第一幕区域、首领或遭遇条件互相冲突。".into());
        }
        for i in 0..p.players.len() {
            let mut wants: BTreeSet<&str> = self
                .children
                .iter()
                .filter(|c| {
                    c.kind == Opening
                        && (bound || !p.multi() || c.who == -1 || c.who == i as i8 + 1)
                })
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
        }
        Ok(())
    }

    pub fn matches(&self, run: &Run<'_>) -> bool {
        run.can_pick() && self.eval(run, None)
    }

    fn eval(&self, r: &Run<'_>, seat: Option<usize>) -> bool {
        let seats = 0..r.party.players.len();
        match self.kind {
            All => self.children.iter().all(|c| c.eval(r, seat)),
            Any => self.children.iter().any(|c| c.eval(r, seat)),
            Not => !self.children[0].eval(r, seat),
            Players => {
                seats
                    .filter(|&i| self.children.iter().all(|c| c.eval(r, Some(i))))
                    .take(self.min)
                    .count()
                    >= self.min
            }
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
            _ => {
                let a = &r.acts()[self.act - 1];
                match self.kind {
                    Boss => a.bosses.contains(&self.value.as_str()),
                    Ancient => a.ancient == self.value.as_str(),
                    Elite => self.window(&a.elites),
                    Enemy => self.window(&a.enemies),
                    Event => self.window(&a.events),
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
    fn player(&self, r: &Run<'_>, i: usize) -> bool {
        match self.kind {
            Opening => r.offer(i).contains(&self.value.as_str()),
            Shop => self.window(&r.bags(i)["Shop"]),
            Relic => self.window(&r.bags(i)[self.tier.as_str()]),
            Card | Potion => r.fights(i)[self.from - 1..self.to].iter().any(|b| {
                if self.kind == Card {
                    b.cards.contains(&self.value.as_str())
                } else {
                    b.potion == (self.value == "yes")
                }
            }),
            _ => false,
        }
    }
}
