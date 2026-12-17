//! Return a small, party-specific page rather than the entire embedded catalog.
use super::name;
use crate::{
    catalog::{self, ANCIENTS, Party, Pools, TIERS, Version},
    query::{Kind, Rule},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Lookup {
    party: Option<Party>,
    kind: Option<Kind>,
    effects: Option<String>,
    act: Option<usize>,
    who: Option<i8>,
    query: String,
    tier: Option<String>,
    offset: usize,
    limit: Option<usize>,
}

fn pool(candidates: &mut BTreeSet<(String, String)>, pools: &Pools, tiers: &[&str]) {
    for &tier in tiers {
        if let Some(ids) = pools.get(tier) {
            candidates.extend(ids.iter().map(|v| (v.clone(), tier.to_owned())));
        }
    }
}

pub(super) fn kinds(version: Version) -> Vec<Kind> {
    use Kind::*;
    let mut kinds = vec![
        Opening, Card, Potion, Shop, Relic, Map, Boss, Ancient, Event, Elite, Enemy, Chest,
    ];
    if version.detailed_rewards() {
        kinds.extend([Capsule, Gold]);
    }
    if version.data().merchant.is_some() {
        kinds.extend([ShopCard, ShopPotion, ShopRelic]);
    }
    if !version.data().event_rules.is_empty() {
        kinds.push(EventStatic);
    }
    kinds
}

impl Lookup {
    pub(super) fn run(self) -> Result<Value, String> {
        use Kind::*;
        let party = self.party.unwrap_or_else(|| Party {
            version: Version::Beta115,
            players: vec!["Ironclad".into()],
            ascension: 0,
            picks: vec![],
            card_unlocks: vec![],
            shop_after: None,
        });
        party.check()?;
        let version = party.version;
        let data = version.data();
        let limit = self.limit.unwrap_or(30);
        let act = self.act.unwrap_or(1);
        if !(1..=100).contains(&limit) || !(1..=3).contains(&act) || self.query.chars().count() > 80
        {
            return Err("目录每页可查 1–100 项，幕数为 1–3，关键词最长 80 字。".into());
        }
        if let Some(key) = self.effects {
            if version != Version::Beta115
                || self.kind.is_some()
                || self.act.is_some()
                || self.tier.is_some()
                || self.who.is_some()
            {
                return Err(
                    "下钻目录仅支持 0.115.0。使用 effects 时请勿指定常规类型、幕或席位。".into(),
                );
            }
            let data = crate::effects::catalog();
            let pool = if key == "branches" {
                &data["branches"]
            } else {
                &data["choices"][&key]
            };
            let words = self.query.to_lowercase();
            let candidates = pool
                .as_array()
                .ok_or("未知的下钻池。")?
                .iter()
                .filter_map(|item| {
                    let label = item.as_str().or_else(|| item["event"].as_str())?;
                    let text = format!(
                        "{} {} {}",
                        label,
                        name(label),
                        item["branch"].as_str().unwrap_or("")
                    );
                    if !text.to_lowercase().contains(&words) {
                        return None;
                    }
                    Some(if item.is_string() {
                        json!({"value":label,"name":name(label)})
                    } else {
                        item.clone()
                    })
                })
                .collect::<Vec<_>>();
            let total = candidates.len();
            let end = self.offset.saturating_add(limit);
            return Ok(
                json!({"version":version,"effects":key,"total":total,"next_offset":(end<total).then_some(end),
               "items":candidates.into_iter().skip(self.offset).take(limit).collect::<Vec<_>>()}),
            );
        }
        let Some(kind) = self.kind else {
            if self.who.is_some()
                || self.tier.is_some()
                || !self.query.is_empty()
                || self.offset != 0
            {
                return Err("按名称、席位、稀有度或偏移量查目录时请指定 kind。".into());
            }
            let heroes: Vec<_> = data
                .roster
                .keys()
                .map(|id| json!({"id":id,"name":name(id)}))
                .collect();
            let mut pools = vec![];
            if version == Version::Beta115 {
                pools.extend(
                    crate::effects::catalog()["choices"]
                        .as_object()
                        .unwrap()
                        .keys()
                        .cloned(),
                );
                pools.push("branches".into());
            }
            return Ok(
                json!({"versions":catalog::RELEASES,"version":version,"party":party,"spec_schema":2,"effects":pools,
                "heroes":heroes,"kinds":kinds(version),"groups":["all","any","not","players"],
                "detailed_rewards":version.detailed_rewards(),"merchant":data.merchant.is_some(),
                "event_rules":!data.event_rules.is_empty(),"route_maps":version==Version::Beta115,
                "usage":"按实际版本和席位设置 party。传 kind 和 query 查中文名或 ID。eventstatic 为静态候选，event 为原始队列。"}),
            );
        };
        if !kinds(version).contains(&kind) {
            return Err("当前版本不提供该查询项。省略 kind 可查看支持的条件。".into());
        }
        let mut leaf = Rule {
            kind,
            act,
            who: self.who.unwrap_or(0),
            value: String::new(),
            from: 1,
            to: 1,
            tier: "Common".into(),
            min: 1,
            max_price: None,
            on_sale: false,
            children: vec![],
        };
        if !(-1..=party.players.len() as i8).contains(&leaf.who)
            || (!leaf.personal() && leaf.who != 0)
        {
            return Err("个人条件可用 who 指定席位，团队条件请省略 who。".into());
        }
        if self.tier.as_deref().is_some_and(|t| {
            !TIERS.contains(&t)
                || !matches!(
                    kind,
                    Card | Potion | Capsule | ShopCard | ShopRelic | ShopPotion | Relic | Chest
                )
        }) {
            return Err("该类型没有对应稀有度。请检查 tier 或省略它。".into());
        }

        let mut candidates = BTreeSet::<(String, String)>::new();
        let mut simple = |s: &str| {
            candidates.insert((s.to_owned(), String::new()));
        };
        match kind {
            Opening => catalog::options(party.multi()).into_iter().for_each(simple),
            Ancient => ANCIENTS[act - 1].iter().copied().for_each(simple),
            Gold => (7..=20).for_each(|n| simple(&n.to_string())),
            Map => ["Overgrowth", "Underdocks"].into_iter().for_each(simple),
            Boss | Event | EventStatic | Elite | Enemy => {
                for m in data.maps.values() {
                    let ids = match kind {
                        Boss => &m.boss,
                        Elite => &m.elite,
                        Enemy => {
                            for id in &m.weak {
                                simple(id)
                            }
                            &m.normal
                        }
                        _ => &m.events,
                    };
                    for id in ids {
                        simple(id);
                    }
                }
            }
            Chest => pool(&mut candidates, &data.shared, &TIERS),
            _ => {
                if kind == Potion {
                    simple("yes");
                    simple("no");
                }
                for (i, hero) in party.players.iter().enumerate() {
                    if leaf.who > 0 && i + 1 != leaf.who as usize {
                        continue;
                    }
                    let deck = &data.roster[hero];
                    match kind {
                        Card | ShopCard => pool(&mut candidates, party.cards(i), &TIERS),
                        Potion | ShopPotion => pool(&mut candidates, &deck.potions, &TIERS),
                        Relic | Capsule => pool(&mut candidates, &deck.bags, &TIERS),
                        ShopRelic => pool(
                            &mut candidates,
                            &deck.bags,
                            &["Common", "Uncommon", "Rare", "Shop"],
                        ),
                        Shop => pool(&mut candidates, &deck.bags, &["Shop"]),
                        _ => unreachable!("non-leaf kinds rejected above"),
                    }
                }
                if kind == ShopCard
                    && let Some(stock) = &data.merchant
                {
                    pool(
                        &mut candidates,
                        if party.multi() {
                            &stock.multi
                        } else {
                            &stock.solo
                        },
                        &TIERS,
                    );
                }
            }
        }

        let q = self.query.trim().to_lowercase();
        let mut total = 0;
        let mut items = Vec::new();
        for (id, tier) in candidates {
            if self.tier.as_ref().is_some_and(|t| *t != tier)
                || (!id.to_lowercase().contains(&q) && !name(&id).to_lowercase().contains(&q))
            {
                continue;
            }
            leaf.value = id;
            if kind == Relic {
                leaf.tier.clone_from(&tier);
            }
            leaf.to = leaf.max_position(&party);
            // Use the same validator as the search, including slot and party restrictions.
            if leaf.validate(&party).is_err() {
                continue;
            }
            total += 1;
            if total <= self.offset || items.len() >= limit {
                continue;
            }
            let mut item =
                json!({"value":leaf.value,"name":name(&leaf.value),"max_position":leaf.to});
            if !tier.is_empty() {
                item["tier"] = json!(tier);
            }
            if matches!(kind, Event | EventStatic)
                && let Some(rule) = data.event_rules.get(&leaf.value)
            {
                item["condition"] = json!(rule);
                item["allowed_without_ancient"] =
                    json!(data.event_allowed(&leaf.value, act, party.multi(), None));
            }
            items.push(item);
        }
        let end = self.offset.saturating_add(items.len());
        Ok(
            json!({"version":version,"party":party,"kind":kind,"act":act,"total":total,
            "offset":self.offset,"next_offset":(end<total).then_some(end),"items":items}),
        )
    }
}
