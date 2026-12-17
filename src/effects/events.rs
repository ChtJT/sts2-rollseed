//! Conditional first-act outcomes. A prediction assumes the branch is
//! entered. Presence in a shuffled candidate list never proves that.
use super::{Id, Seat, Stream};
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Branch {
    pub event: Id,
    pub branch: Id,
    pub slot: Id,
    pub stream: Id,
    pub items: &'static [Id],
    pub count: usize,
}

const fn entry(
    event: Id,
    branch: Id,
    slot: Id,
    stream: Id,
    count: usize,
    items: &'static [Id],
) -> Branch {
    Branch {
        event,
        branch,
        slot,
        stream,
        count,
        items,
    }
}

// Order is significant for both Trash Heap rows. Fixed replacements have
// one destination. Empty candidate lists use the player's unlocked pool.
pub const BRANCHES: &[Branch] = &[
    entry("MorphicGrove", "GROUP", "cards", "E", 2, &[]),
    entry("AromaOfChaos", "LET_GO", "cards", "E", 1, &[]),
    entry("WhisperingHollow", "HUG", "cards", "E", 1, &[]),
    entry(
        "TrashHeap",
        "DIVE_IN",
        "relics",
        "E",
        1,
        &[
            "DARKSTONE_PERIAPT",
            "DREAM_CATCHER",
            "HAND_DRILL",
            "MAW_BANK",
            "THE_BOOT",
        ],
    ),
    entry(
        "TrashHeap",
        "GRAB",
        "cards",
        "E",
        1,
        &[
            "CALTROPS",
            "CLASH",
            "DISTRACTION",
            "DUAL_WIELD",
            "ENTRENCH",
            "HELLO_WORLD",
            "OUTMANEUVER",
            "REBOUND",
            "RIP_AND_TEAR",
            "STACK",
        ],
    ),
    entry("WoodCarvings", "BIRD", "cards", "fixed", 1, &["PECK"]),
    entry(
        "WoodCarvings",
        "TORUS",
        "cards",
        "fixed",
        1,
        &["TORIC_TOUGHNESS"],
    ),
    entry("WoodCarvings", "SNAKE", "enchant", "fixed", 1, &["SLITHER"]),
    entry("UnrestSite", "REST", "cards", "fixed", 1, &["POOR_SLEEP"]),
    entry(
        "ByrdonisNest",
        "TAKE",
        "cards",
        "fixed",
        1,
        &["BYRDONIS_EGG"],
    ),
    entry(
        "DrowningBeacon",
        "BOTTLE",
        "potions",
        "fixed",
        1,
        &["GLOWWATER_POTION"],
    ),
    entry(
        "DrowningBeacon",
        "CLIMB",
        "relics",
        "fixed",
        1,
        &["FRESNEL_LENS"],
    ),
    entry(
        "LuminousChoir",
        "REACH_INTO_THE_FLESH",
        "cards",
        "fixed",
        1,
        &["SPORE_MIND"],
    ),
    entry(
        "RoomFullOfCheese",
        "SEARCH",
        "relics",
        "fixed",
        1,
        &["CHOSEN_CHEESE"],
    ),
    entry(
        "SunkenStatue",
        "GRAB_SWORD",
        "relics",
        "fixed",
        1,
        &["SWORD_OF_STONE"],
    ),
    entry("TeaMaster", "BONE_TEA", "relics", "fixed", 1, &["BONE_TEA"]),
    entry(
        "TeaMaster",
        "EMBER_TEA",
        "relics",
        "fixed",
        1,
        &["EMBER_TEA"],
    ),
    entry(
        "TeaMaster",
        "TEA_OF_DISCOURTESY",
        "relics",
        "fixed",
        1,
        &["TEA_OF_DISCOURTESY"],
    ),
    entry(
        "TheLegendsWereTrue",
        "NAB_THE_MAP",
        "cards",
        "fixed",
        1,
        &["SPOILS_MAP"],
    ),
    entry(
        "WaterfallOfObviousSecrets",
        "BE_NICE",
        "cards",
        "fixed",
        1,
        &["DINGY_DAGGER"],
    ),
    entry("Wellspring", "BATHE", "cards", "fixed", 1, &["GUILTY"]),
    entry(
        "WuppyInTrouble",
        "BE_CAUTIOUS",
        "relics",
        "fixed",
        1,
        &["WUPPY"],
    ),
    entry(
        "WuppyInTrouble",
        "HELP_IMMEDIATELY",
        "relics",
        "fixed",
        1,
        &["WUPPY"],
    ),
    // These outcomes need a snapshot at entry. Never award speculative
    // points or silently treat a missing snapshot as a negative result.
    entry("WhisperingHollow", "GOLD", "potions", "stateful", 2, &[]),
    entry("BrainLeech", "SHARE_KNOWLEDGE", "cards", "stateful", 5, &[]),
    entry("BrainLeech", "RIP", "cards", "stateful", 3, &[]),
    entry("UnrestSite", "KILL", "relics", "stateful", 1, &[]),
    entry(
        "LuminousChoir",
        "OFFER_TRIBUTE",
        "relics",
        "stateful",
        1,
        &[],
    ),
    entry("RoomFullOfCheese", "GORGE", "cards", "stateful", 8, &[]),
    entry("TheFutureOfPotions", "POTION", "cards", "stateful", 3, &[]),
    entry(
        "TheLegendsWereTrue",
        "SLOWLY_FIND_AN_EXIT",
        "potions",
        "stateful",
        1,
        &[],
    ),
    entry("ThisOrThat", "ORNATE", "relics", "stateful", 1, &[]),
    entry(
        "WaterfallOfObviousSecrets",
        "NEGOTIATE",
        "cards",
        "stateful",
        1,
        &[],
    ),
    entry(
        "WaterfallOfObviousSecrets",
        "BEAT_UP",
        "relics",
        "stateful",
        1,
        &[],
    ),
    entry("Wellspring", "BOTTLE", "potions", "stateful", 1, &[]),
    entry("WuppyInTrouble", "IGNORE", "potions", "stateful", 1, &[]),
];

pub fn branch(name: &str, action: &str) -> Option<&'static Branch> {
    BRANCHES
        .iter()
        .find(|b| b.event == name && b.branch == action)
}

/// The event stream is independent of the reward, transformation, and
/// non-combat generation streams. Only Morphic Grove shares its draw across
/// seats. A shared draw can still produce different cards for each player.
#[derive(Debug, Default, Serialize)]
pub struct Draw {
    pub items: Vec<Id>,
    pub transforms: Vec<[Id; 2]>,
    pub shared: bool,
    pub opened: usize,
    pub steps: usize,
    #[cfg(test)]
    pub state: String,
}

static SOURCES: std::sync::LazyLock<super::Map<'static, Id>> = std::sync::LazyLock::new(|| {
    use super::DATA;
    let mut lookup = super::Map::new();
    for (&k, pool) in &DATA.cards {
        for c in pool
            .iter()
            .filter(|c| matches!(c.1, "Common" | "Uncommon" | "Rare"))
        {
            lookup.insert(c.0, k);
        }
    }
    for (&k, deck) in &DATA.deck {
        for &id in deck {
            lookup.insert(id, k);
        }
    }
    for &id in &DATA.extra_sources {
        lookup.insert(id, "COLORLESS");
    }
    for &id in &DATA.transform_curses {
        lookup.insert(id, "CURSE");
    }
    for id in &DATA.unselectable {
        lookup.remove(id);
    }
    lookup
});

impl Seat {
    pub fn event_outcome(self, b: &'static Branch) -> Option<Vec<Id>> {
        self.event_draw(b, &[], None, 0).map(|out| out.items)
    }
    pub fn event_draw(
        mut self,
        b: &Branch,
        sources: &[Id],
        colorless: Option<u8>,
        extra: usize,
    ) -> Option<Draw> {
        use super::DATA;
        if extra > super::MAX_OFFSET || colorless.is_some_and(|x| x > 5) {
            return None;
        }
        if let Some(level) = colorless {
            self.colorless = level;
        }
        let (key, opened) = match (b.stream, b.event) {
            ("fixed", _) if sources.is_empty() => {
                return Some(Draw {
                    items: b.items.to_vec(),
                    ..Draw::default()
                });
            }
            ("E", "MorphicGrove") => ("MORPHIC_GROVE", 0),
            ("E", "AromaOfChaos") => ("AROMA_OF_CHAOS", 0),
            ("E", "TrashHeap") => ("TRASH_HEAP", 0),
            ("E", "WhisperingHollow") => ("WHISPERING_HOLLOW", 1),
            _ => return None,
        };
        let shared = key == "MORPHIC_GROVE";
        let mut rng = Stream::new(
            if shared { self.base } else { self.personal() },
            key,
            opened + extra,
        );
        let mut out = Draw {
            shared,
            opened,
            ..Draw::default()
        };
        if !b.items.is_empty() {
            if !sources.is_empty() {
                return None;
            }
            out.items.push(rng.pick(b.items));
        } else {
            if !sources.is_empty() && sources.len() != b.count {
                return None;
            }
            for index in 0..b.count {
                let raw = sources.get(index).copied().unwrap_or("STRIKE_*");
                let src = match raw {
                    "STRIKE_*" | "DEFEND_*" => DATA.deck[self.hero]
                        .iter()
                        .copied()
                        .find(|c| c.starts_with(raw.trim_end_matches('*')))?,
                    other => other,
                };
                let pool = match *SOURCES.get(src)? {
                    "CURSE" => DATA
                        .transform_curses
                        .iter()
                        .copied()
                        .filter(|&x| x != src)
                        .collect::<Vec<_>>(),
                    class => self
                        .cards(class)
                        .map(|c| c.0)
                        .filter(|&id| id != src)
                        .collect(),
                };
                if pool.is_empty() {
                    return None;
                }
                let dst = rng.pick(&pool);
                out.transforms.push([src, dst]);
                out.items.push(dst);
            }
        }
        out.steps = rng.used;
        #[cfg(test)]
        {
            out.state = rng.dice.state().map(|v| format!("{v:016x}")).join("");
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::hash;
    use serde_json::Value;
    use std::{collections::BTreeMap, fs, path::Path};
    #[test]
    fn separate_display_draw_and_unknown_state() {
        let party =
            serde_json::from_value(serde_json::json!({"version":"0.115.0","players":["Ironclad"]}))
                .unwrap();
        let seat = Seat::new(&party, hash("CX79FHSKHB1L"), 0).unwrap();
        let result = |name, action| seat.event_outcome(branch(name, action).unwrap());
        assert_eq!(result("WhisperingHollow", "HUG").unwrap(), ["COLOSSUS"]);
        assert_eq!(
            result("MorphicGrove", "GROUP").unwrap(),
            ["FLAME_BARRIER", "IMPERVIOUS"]
        );
        assert_eq!(
            result("AromaOfChaos", "LET_GO").unwrap(),
            ["INFERNAL_BLADE"]
        );
        assert_eq!(result("TrashHeap", "DIVE_IN").unwrap(), ["DREAM_CATCHER"]);
        assert_eq!(result("TrashHeap", "GRAB").unwrap(), ["DUAL_WIELD"]);
        assert!(result("UnrestSite", "KILL").is_none());
    }

    #[test]
    fn optional_branch_observations() {
        let Ok(dir) = std::env::var("PHASE_B_EVENTS") else {
            return;
        };
        let mut counts = BTreeMap::new();
        let text = fs::read_to_string(Path::new(&dir)).unwrap();
        for line in text.lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let Some(b) = BRANCHES.iter().find(|b| {
                super::super::same_id(b.event, row["key"].as_str().unwrap())
                    && b.branch == row["id"]
            }) else {
                continue;
            };
            let slot = row["slot"].as_u64().unwrap() as usize;
            let party=serde_json::from_value(serde_json::json!({"version":"0.115.0","players":vec!["Ironclad";row["n"].as_u64().unwrap() as usize]})).unwrap();
            let ctx = Seat::new(&party, hash(row["seed"].as_str().unwrap()), slot).unwrap();
            let offset = usize::from(row["label"].as_str().unwrap().eq_ignore_ascii_case("event"));
            let Some(got) = ctx.event_draw(b, &[], None, offset).map(|out| out.items) else {
                assert_eq!(b.stream, "stateful");
                continue;
            };
            let observed = match b.slot {
                "relics" => &row["extra"],
                "potions" => &row["potions"],
                "cards" => &row["cards"],
                "enchant" => continue,
                _ => unreachable!(),
            };
            assert_eq!(
                serde_json::json!(got),
                *observed,
                "{} {} {} {}",
                b.event,
                b.branch,
                row["seed"],
                row["label"]
            );
            *counts.entry(b.stream).or_insert(0usize) += 1;
        }
        eprintln!("Event outcomes checked {counts:?}");
        assert_eq!((counts["E"], counts["fixed"]), (205, 640));
    }
}
