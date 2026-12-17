use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

/// A version is part of every request, never mutable global state. Old request
/// files that omit it keep their original main-branch meaning.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Version {
    #[default]
    #[serde(rename = "0.111.1")]
    Main,
    #[serde(rename = "0.113.1")]
    Beta113,
    #[serde(rename = "0.115.0")]
    Beta115,
}

#[derive(Serialize)]
pub struct Release {
    pub version: Version,
    pub branch: &'static str,
    pub label: &'static str,
    pub build: &'static str,
    pub card_unlocks: bool,
    pub merchant: bool,
}

pub const RELEASES: [Release; 3] = [
    Release {
        version: Version::Main,
        branch: "public",
        label: "默认主线",
        build: "26655341",
        card_unlocks: false,
        merchant: false,
    },
    Release {
        version: Version::Beta113,
        branch: "public-beta",
        label: "历史 Beta",
        build: "26660232",
        card_unlocks: true,
        merchant: true,
    },
    Release {
        version: Version::Beta115,
        branch: "public-beta",
        label: "公开 Beta",
        build: "27301894",
        card_unlocks: true,
        merchant: true,
    },
];

impl Version {
    pub fn release(self) -> &'static Release {
        RELEASES
            .iter()
            .find(|x| x.version == self)
            .expect("version metadata")
    }
    pub fn data(self) -> &'static Catalog {
        match self {
            Self::Main => &DATA,
            Self::Beta113 => &BETA_113,
            Self::Beta115 => &BETA_115,
        }
    }
    pub(crate) fn rounded(self) -> bool {
        self == Self::Beta115
    }
    pub fn split_shuffle(self) -> bool {
        matches!(self, Self::Beta113 | Self::Beta115)
    }
    // Only enable these predictions for a build with matching game observations.
    pub fn detailed_rewards(self) -> bool {
        matches!(self, Self::Beta113 | Self::Beta115)
    }
}
pub const TIERS: [&str; 3] = ["Common", "Uncommon", "Rare"];
pub const STANDARD_SEATS: usize = 4;
pub const SIMULATED_SEATS: usize = 8;
pub const ANCIENTS: [&[&str]; 3] = [
    &["Neow"],
    &["Orobas", "Pael", "Tezcatara", "Darv"],
    &["Nonupeipe", "Tanx", "Vakuu", "Darv"],
];
pub const CURSES: [&str; 10] = [
    "cursed_pearl",
    "dowsing_rod",
    "hefty_tablet",
    "large_capsule",
    "leafy_poultice",
    "neows_bones",
    "neows_sacrifice",
    "precarious_shears",
    "silken_tress",
    "silver_crucible",
];
pub const REGULAR: [&str; 14] = [
    "arcane_scroll",
    "booming_conch",
    "fishing_rod",
    "golden_pearl",
    "kaleidoscope",
    "lead_paperweight",
    "lost_coffer",
    "massive_scroll",
    "neows_torment",
    "new_leaf",
    "phial_holster",
    "precise_scissors",
    "scroll_boxes",
    "winged_boots",
];
pub const PAIRS: [[&str; 2]; 3] = [
    ["lava_rock", "small_capsule"],
    ["nutritious_oyster", "stone_humidifier"],
    ["neows_talisman", "pomander"],
];

pub fn options(multi: bool) -> Vec<&'static str> {
    CURSES
        .into_iter()
        .take(if multi { 9 } else { 10 })
        .chain(REGULAR)
        .chain(PAIRS.into_iter().flatten())
        .filter(|s| {
            *s != if multi {
                "winged_boots"
            } else {
                "massive_scroll"
            }
        })
        .collect()
}
pub fn positive_allowed(value: &str, curse: &str, multi: bool) -> bool {
    match value {
        "massive_scroll" => multi,
        "winged_boots" => !multi,
        "golden_pearl" => curse != "cursed_pearl",
        "arcane_scroll" => curse != "hefty_tablet",
        "new_leaf" => curse != "leafy_poultice",
        "phial_holster" | "lost_coffer" => curse != "neows_sacrifice",
        "precise_scissors" => curse != "precarious_shears",
        "lava_rock" | "small_capsule" => curse != "large_capsule",
        _ => true,
    }
}

pub type Pools = BTreeMap<String, Vec<String>>;
/// Pre-sorted by card type and rarity, preserving the order of the reward pool.
pub(crate) type ShopCards = [[Vec<String>; 3]; 3];
#[derive(Clone, Deserialize, Serialize)]
pub struct Deck {
    pub solo: Pools,
    pub multi: Pools,
    pub bags: Pools,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub potions: Pools,
    // [unlocked group count][solo/multi], built once to keep scans allocation-free.
    #[serde(skip)]
    partial_cards: Vec<[Pools; 2]>,
    #[serde(skip)]
    shop_cards: Vec<[ShopCards; 2]>,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Region {
    pub weak: Vec<String>,
    pub normal: Vec<String>,
    pub elite: Vec<String>,
    pub boss: Vec<String>,
    pub events: Vec<String>,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct MerchantPools {
    /// Character card type by ID, plus the two colorless pools by rarity.
    pub types: BTreeMap<String, String>,
    pub solo: Pools,
    pub multi: Pools,
    pub excluded: Vec<String>,
}
/// Act, party size and ancient are known before a route is played. Notes on
/// gold, health, cards or inventories never remove an event from a search.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct EventRule {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub acts: Vec<usize>,
    pub solo: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub blocked_by: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Catalog {
    pub roster: BTreeMap<String, Deck>,
    pub maps: BTreeMap<String, Region>,
    pub tags: BTreeMap<String, Vec<u8>>,
    pub shared: Pools,
    pub late: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub card_unlocks: BTreeMap<String, [Vec<String>; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merchant: Option<MerchantPools>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub event_rules: BTreeMap<String, EventRule>,
}

impl Catalog {
    pub fn event_allowed(&self, id: &str, act: usize, multi: bool, ancient: Option<&str>) -> bool {
        self.event_rules.get(id).is_none_or(|rule| {
            (!rule.solo || !multi)
                && (rule.acts.is_empty() || rule.acts.contains(&act))
                && ancient.is_none_or(|a| a != rule.blocked_by)
        })
    }

    pub fn candidate_count(
        &self,
        region: &Region,
        act: usize,
        multi: bool,
        ancient: Option<&str>,
    ) -> usize {
        region
            .events
            .iter()
            .filter(|id| self.event_allowed(id, act, multi, ancient))
            .count()
    }

    /// The ancient may have consumed a forbidden event, leaving every
    /// allowed item in the raw queue. Do not subtract a second position.
    pub fn event_max(&self, region: &Region, act: usize, multi: bool) -> usize {
        self.candidate_count(region, act, multi, None)
            .min(region.events.len() - 1)
    }
}
pub static DATA: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/main.json")).expect("invalid catalog")
});
static BETA_113: LazyLock<Catalog> = LazyLock::new(|| beta_catalog(Version::Beta113));
static BETA_115: LazyLock<Catalog> = LazyLock::new(|| beta_catalog(Version::Beta115));

/// Only the changed parts of the fully unlocked pools are stored twice.
fn beta_catalog(version: Version) -> Catalog {
    #[derive(Deserialize)]
    struct Cards {
        solo: Pools,
        multi: Pools,
    }
    #[derive(Deserialize)]
    struct Fool {
        v113: Cards,
        v115: Cards,
        bags: Pools,
    }
    #[derive(Deserialize)]
    struct Changes {
        fool_first_group: Vec<String>,
        removed: Vec<String>,
        types: BTreeMap<String, String>,
    }
    #[derive(Deserialize)]
    struct Delta {
        events: Pools,
        fool: Fool,
        delta115: Changes,
        unlocks113: BTreeMap<String, [Vec<String>; 3]>,
        potions113: BTreeMap<String, Pools>,
    }
    let Delta {
        events,
        fool,
        delta115,
        unlocks113,
        mut potions113,
    } = serde_json::from_str(include_str!("../data/beta.json")).expect("invalid beta catalog");
    let mut data = DATA.clone();
    for (region, events) in events {
        data.maps.get_mut(&region).expect("unknown region").events = events;
    }
    let Cards { solo, multi } = match version {
        Version::Beta113 => fool.v113,
        Version::Beta115 => fool.v115,
        Version::Main => unreachable!(),
    };
    data.roster.insert(
        "Fool".into(),
        Deck {
            solo,
            multi,
            bags: fool.bags,
            potions: Pools::new(),
            partial_cards: vec![],
            shop_cards: vec![],
        },
    );
    if version.detailed_rewards() {
        let mut stock: MerchantPools =
            serde_json::from_str(include_str!("../data/merchant113.json"))
                .expect("invalid merchant pools");
        data.card_unlocks = unlocks113;
        if version == Version::Beta115 {
            data.event_rules = serde_json::from_str(include_str!("../data/events115.json"))
                .expect("invalid 0.115.0 event rules");
            data.card_unlocks.get_mut("Fool").expect("Fool packs")[0] = delta115.fool_first_group;
            for id in delta115.removed {
                stock.types.remove(&id);
            }
            stock.types.extend(delta115.types);
        }
        data.merchant = Some(stock);
        for (hero, deck) in &mut data.roster {
            deck.potions = potions113.remove(hero).expect("character potions");
            for tier in TIERS {
                deck.potions
                    .get_mut(tier)
                    .expect("potion rarity")
                    .extend_from_slice(&potions113["shared"][tier]);
            }
            let groups = &data.card_unlocks[hero];
            let stock = data.merchant.as_ref().expect("merchant data");
            // Build all progress levels once, instead of looking up hundreds
            // of card types in a string map for every seat of every seed.
            let index_shop = |cards: &Pools| {
                ["Attack", "Skill", "Power"].map(|kind| {
                    TIERS.map(|tier| {
                        cards[tier]
                            .iter()
                            .filter(|id| stock.types[*id] == kind)
                            .cloned()
                            .collect()
                    })
                })
            };
            for n in 0..groups.len() {
                let filtered = [&deck.solo, &deck.multi].map(|cards| {
                    let mut filtered = cards.clone();
                    for pool in filtered.values_mut() {
                        pool.retain(|id| !groups[n..].iter().any(|group| group.contains(id)));
                    }
                    filtered
                });
                deck.shop_cards.push(filtered.each_ref().map(index_shop));
                deck.partial_cards.push(filtered);
            }
            deck.shop_cards
                .push([&deck.solo, &deck.multi].map(index_shop));
        }
    }
    data
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Party {
    #[serde(default)]
    pub version: Version,
    pub players: Vec<String>,
    #[serde(default)]
    pub ascension: u8,
    #[serde(default)]
    pub picks: Vec<String>,
    /// Number of class card packs unlocked per seat, in timeline order.
    /// This parameter does not simulate other timeline unlocks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_unlocks: Vec<u8>,
    /// Number of uninterrupted normal fights before the first normal merchant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shop_after: Option<u8>,
}
impl Party {
    pub(crate) fn shop_cards(&self, seat: usize) -> &'static ShopCards {
        let deck = &self.version.data().roster[&self.players[seat]];
        let level = self.card_unlocks.get(seat).copied().unwrap_or(3);
        &deck.shop_cards[level as usize][usize::from(self.multi())]
    }
    pub fn multi(&self) -> bool {
        self.players.len() > 1
    }
    pub fn cards(&self, seat: usize) -> &'static Pools {
        let deck = &self.version.data().roster[&self.players[seat]];
        match self.card_unlocks.get(seat) {
            Some(&n) if n < 3 => &deck.partial_cards[n as usize][usize::from(self.multi())],
            _ if self.multi() => &deck.multi,
            _ => &deck.solo,
        }
    }
    pub fn pick(&self, i: usize) -> &str {
        self.picks.get(i).map(String::as_str).unwrap_or("")
    }
    pub fn check(&self) -> Result<(), String> {
        self.check_for_simulation(false)
    }
    pub(crate) fn check_for_simulation(&self, enabled: bool) -> Result<(), String> {
        // Extra seats are only for the explicitly enabled, loopback benchmark.
        let eight = enabled && self.players.len() == SIMULATED_SEATS;
        if (!eight && !(1..=STANDARD_SEATS).contains(&self.players.len()))
            || self
                .players
                .iter()
                .any(|h| !self.version.data().roster.contains_key(h))
        {
            return Err("请为 1–4 个席位分别选择当前版本可用的角色。".into());
        }
        if self.ascension > 10 {
            return Err("进阶等级需为 0–10。".into());
        }
        if self
            .shop_after
            .is_some_and(|n| n > 3 || self.version.data().merchant.is_none())
        {
            return Err("首店库存支持 v0.113.1 和 v0.115.0，进店前的连续普通战可填 0–3。".into());
        }
        if !self.card_unlocks.is_empty()
            && (self.version.data().card_unlocks.is_empty()
                || self.card_unlocks.len() != self.players.len()
                || self.card_unlocks.iter().any(|&n| n > 3))
        {
            return Err("角色卡牌解锁组数支持 v0.113.1 和 v0.115.0，每人填 0–3。".into());
        }
        let available = options(self.multi());
        if (!self.picks.is_empty() && self.picks.len() != self.players.len())
            || self.picks.iter().any(|p| {
                (p == "neows_bones" && self.version != Version::Beta115)
                    || (!p.is_empty() && !available.contains(&p.as_str()))
            })
        {
            return Err("请检查开局领取设置，涅奥骨骰领取推算仅支持 v0.115.0。".into());
        }
        Ok(())
    }
}
