use super::{DATA, Delta, Id, Outcome, Seat, Stream, Streams, opening, same_id};
use serde::Serialize;

pub const ANCIENTS: [Id; 7] = [
    "DARV",
    "VAKUU",
    "OROBAS",
    "NONUPEIPE",
    "PAEL",
    "TANX",
    "TEZCATARA",
];

/// The eligibility of a *candidate* can change the pool used for another
/// candidate in its row. Keep exact draws and gameplay assumptions separate.
pub fn gates(name: &str) -> &'static [Id] {
    match name {
        "OROBAS" => &["TOUCH_OF_OROBAS", "ARCHAIC_TOOTH"],
        "PAEL" => &["PAELS_CLAW", "PAELS_TOOTH"],
        "TEZCATARA" => &["NUTRITIOUS_SOUP"],
        "NONUPEIPE" => &["BEAUTIFUL_BRACELET"],
        "TANX" => &["TRI_BOOMERANG"],
        _ => &[],
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Offer {
    pub ancient: Id,
    pub options: [Id; 3],
    pub details: [Id; 3],
    pub delta: Delta,
    pub draws: usize,
}

impl Seat {
    /// Eligibility for a starting deck after removals. A changed or enchanted
    /// deck needs explicit candidate flags from the player.
    pub fn starter_exclusions(self, deck: &[&str], has_starter: bool) -> Option<Vec<Id>> {
        let mut available = DATA.deck[self.hero].clone();
        for &card in deck {
            let i = available.iter().position(|id| *id == card)?;
            available.swap_remove(i);
        }
        let count = |prefix: &str| deck.iter().filter(|id| id.starts_with(prefix)).count();
        let attacks = deck
            .iter()
            .filter(|id| {
                DATA.cards[self.hero]
                    .iter()
                    .any(|c| c.0 == **id && c.4 == "Attack")
            })
            .count();
        Some(
            [
                ("TOUCH_OF_OROBAS", !has_starter),
                (
                    "ARCHAIC_TOOTH",
                    count("STRIKE_") + count("DEFEND_") == deck.len(),
                ),
                ("PAELS_CLAW", count("DEFEND_") < 3),
                ("PAELS_TOOTH", deck.len() < 5),
                ("BEAUTIFUL_BRACELET", deck.len() < 4),
                ("TRI_BOOMERANG", attacks < 3),
                ("NUTRITIOUS_SOUP", count("STRIKE_") == 0),
            ]
            .into_iter()
            .filter_map(|(id, skip)| skip.then_some(id))
            .collect(),
        )
    }

    pub fn ancient(self, name: &str, act: usize, excluded: &[Id]) -> Option<Offer> {
        if !(2..=3).contains(&act) {
            return None;
        }
        let key = ANCIENTS.into_iter().find(|k| same_id(k, name))?;
        if excluded.iter().any(|id| !gates(key).contains(id)) {
            return None;
        }
        let mut e = Stream::new(self.personal(), key, 0);
        let mut streams = Streams::new(self, Delta::default());
        predict(self, key, act, excluded, &mut e, &mut streams)
    }

    /// This G offset is the player's counter at claim time. Seeing the cape
    /// among the three options alone consumes no non-combat generation draws.
    pub fn cape(self, g: usize) -> Option<Outcome> {
        if g > MAX_OFFSET {
            return None;
        }
        let mut streams = Streams::new(
            self,
            Delta {
                g,
                ..Delta::default()
            },
        );
        Some(opening::resolve(
            self,
            &mut streams,
            "DISTINGUISHED_CAPE",
            None,
        ))
    }
}

pub const MAX_OFFSET: usize = 1024;

pub(super) fn predict(
    ctx: Seat,
    name: Id,
    act: usize,
    excluded: &[Id],
    e: &mut Stream,
    streams: &mut Streams,
) -> Option<Offer> {
    let table = match (name, act) {
        ("DARV", 2) => "DARV2",
        ("DARV", 3) => "DARV3",
        _ => name,
    };
    let pools = DATA.ancients.get(table)?;
    let mut details = [""; 3];
    let mut options = [""; 3];
    let active = |pool: &[Id]| {
        pool.iter()
            .copied()
            .filter(|v| !excluded.contains(v))
            .collect::<Vec<_>>()
    };
    if pools.len() == 1 {
        let mut choices = active(&pools[0]);
        if name == "DARV" {
            e.skip(choices.len());
        }
        e.shuffle(&mut choices);
        options.copy_from_slice(choices.get(..3)?);
        if name == "DARV" && e.index(2) == 0 {
            options[2] = "DUSTY_TOME";
            details[2] = streams.r.pick(&[DATA.tome[ctx.hero]]);
        }
    } else {
        // Orobas draws both the character and the weighted special before
        // seeing whether the first row will actually show it.
        let (other, special) = if name == "OROBAS" {
            let others = ctx.other_classes();
            let class = if others.is_empty() {
                ctx.hero
            } else {
                e.pick(&others)
            };
            (class, e.pick(&DATA.ancients["OROBAS_SPECIAL"][0]))
        } else {
            ("", "")
        };
        for (i, row) in pools.iter().enumerate() {
            let pool = active(row);
            if pool.is_empty() {
                return None;
            }
            let id = e.pick(&pool);
            options[i] = if id == "$SPECIAL" { special } else { id };
            if options[i] == "SEA_GLASS" {
                details[i] = other;
            }
        }
    }
    Some(Offer {
        ancient: name,
        options,
        details,
        draws: e.used,
        delta: streams.delta(),
    })
}
