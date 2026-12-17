use super::{DATA, Id, Outcome, events, same_id};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

/// Canonical identifiers, shared by the spec parser and the web selectors.
/// Do not expose RNG weights or full card tables in the catalog response.
static CHOICES: LazyLock<BTreeMap<Id, Vec<Id>>> = LazyLock::new(|| {
    let data = &*DATA;
    let mut pools: BTreeMap<Id, BTreeSet<Id>> = BTreeMap::new();
    pools
        .entry("direct")
        .or_default()
        .extend(data.neow.iter().copied().filter(|&v| v != "NEOWS_BONES"));
    pools
        .entry("attachedCurse")
        .or_default()
        .extend(data.curse.iter().copied());
    pools
        .entry("finalCurses")
        .or_default()
        .extend(data.curse.iter().copied().chain(["GREED"]));
    pools.entry("relics").or_default().extend(
        data.shared
            .iter()
            .filter(|(k, _)| **k != "Shop")
            .flat_map(|(_, items)| items.iter().map(|(id, _)| *id))
            .chain(data.personal.values().flat_map(|m| {
                m.iter()
                    .filter(|(k, _)| **k != "Shop")
                    .flat_map(|(_, items)| items.iter().copied())
            })),
    );
    pools.entry("potions").or_default().extend(
        data.potions
            .values()
            .flatten()
            .map(|row| row.0)
            .chain(["AMBERGRIS"]),
    );
    pools.entry("cards").or_default().extend(
        data.cards
            .values()
            .flatten()
            .filter(|c| matches!(c.1, "Common" | "Uncommon" | "Rare"))
            .map(|c| c.0),
    );
    pools
        .entry("source")
        .or_default()
        .extend(data.deck.values().flatten().copied());
    pools
        .entry("detail")
        .or_default()
        .extend(data.heroes.into_iter().chain(data.tome.values().copied()));
    for (key, rows) in &data.ancients {
        let choices = pools.entry(key).or_default();
        choices.extend(
            rows.iter()
                .flatten()
                .copied()
                .filter(|&id| id != "$SPECIAL"),
        );
        if *key == "OROBAS" {
            choices.extend(["SEA_GLASS", "PRISMATIC_GEM"]);
        }
        if key.starts_with("DARV") {
            choices.insert("DUSTY_TOME");
        }
    }
    pools.remove("OROBAS_SPECIAL");
    let mut targets = pools["cards"].clone();
    targets.extend(data.transform_curses.iter().copied());
    let mut sources = targets.clone();
    sources.extend(data.extra_sources.iter().copied());
    sources.extend(pools["source"].iter().copied());
    sources.retain(|id| !data.unselectable.contains(id));
    pools.insert("eventSources", sources);
    pools.insert("eventTargets", targets);
    pools
        .into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect()
});

pub fn lookup(pool: &str, id: &str) -> Option<Id> {
    CHOICES.get(pool)?.iter().copied().find(|c| same_id(c, id))
}

pub fn offer_ids(name: &str, act: usize) -> &'static [Id] {
    let pool = match (name, act) {
        ("DARV", 2) => "DARV2",
        ("DARV", 3) => "DARV3",
        _ => name,
    };
    CHOICES.get(pool).map_or(&[], |v| v.as_slice())
}

pub fn catalog() -> Value {
    let gates: BTreeMap<_, _> = super::ANCIENTS
        .into_iter()
        .map(|name| (name, super::gates(name)))
        .collect();
    json!({"choices":&*CHOICES,"branches":events::BRANCHES,"max_g":super::MAX_OFFSET,"gates":gates})
}

impl Outcome {
    /// Curses newly held after this claim, excluding pre-existing curses.
    /// The first eligible removal can remove a curse granted by child one.
    pub fn final_curses(&self) -> Vec<Id> {
        if self.root != "NEOWS_BONES" {
            return self.curses.clone();
        }
        let mut held = Vec::new();
        for step in &self.steps {
            for change in &step.changes {
                if let Some(c) = lookup("finalCurses", &change[1..]) {
                    if change.starts_with('+') {
                        held.push(c);
                    } else if let Some(pos) = held.iter().position(|&item| item == c) {
                        held.remove(pos);
                    }
                }
            }
        }
        held.extend_from_slice(&self.curses);
        held
    }
}
