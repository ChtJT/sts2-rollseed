use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};

pub const VERSION: &str = "0.111.1";
pub const TIERS: [&str; 3] = ["Common", "Uncommon", "Rare"];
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
#[derive(Deserialize, Serialize)]
pub struct Deck {
    pub solo: Pools,
    pub multi: Pools,
    pub bags: Pools,
}
#[derive(Deserialize, Serialize)]
pub struct Region {
    pub weak: Vec<String>,
    pub normal: Vec<String>,
    pub elite: Vec<String>,
    pub boss: Vec<String>,
    pub events: Vec<String>,
}
#[derive(Deserialize, Serialize)]
pub struct Catalog {
    pub roster: BTreeMap<String, Deck>,
    pub maps: BTreeMap<String, Region>,
    pub tags: BTreeMap<String, Vec<u8>>,
    pub shared: Pools,
    pub late: Vec<String>,
}
pub static DATA: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/main.json")).expect("invalid catalog")
});

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Party {
    pub players: Vec<String>,
    #[serde(default)]
    pub ascension: u8,
    #[serde(default)]
    pub picks: Vec<String>,
}
impl Party {
    pub fn multi(&self) -> bool {
        self.players.len() > 1
    }
    pub fn pick(&self, i: usize) -> &str {
        self.picks.get(i).map(String::as_str).unwrap_or("")
    }
    pub fn check(&self) -> Result<(), String> {
        if !(1..=4).contains(&self.players.len())
            || self.players.iter().any(|h| !DATA.roster.contains_key(h))
        {
            return Err("请为 1–4 个席位分别选择角色。".into());
        }
        if self.ascension > 10 {
            return Err("进阶等级需为 0–10。".into());
        }
        let available = options(self.multi());
        if (!self.picks.is_empty() && self.picks.len() != self.players.len())
            || self
                .picks
                .iter()
                .any(|p| p == "neows_bones" || (!p.is_empty() && !available.contains(&p.as_str())))
        {
            return Err("请检查开局领取设置，涅奥骨骰仅支持查询出现。".into());
        }
        Ok(())
    }
}
