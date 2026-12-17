use super::{DATA, Delta, Id, Map, Seat, Stream, Streams, unit};
use serde::Serialize;

/// A direct choice (or one bone child). Nested capsule drops belong to their
/// own parent; they do not count as the second bone result.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Step {
    pub id: Id,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub relics: Vec<Id>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub potions: Vec<Id>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub transforms: Vec<[Id; 2]>,
    /// Changes under the first legal choice convention, in application order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Group {
    pub kind: Id,
    pub cards: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub root: Id,
    pub steps: Vec<Step>,
    pub curses: Vec<Id>,
    pub delta: Delta,
    #[cfg(test)]
    #[serde(skip)]
    pub(super) heads: Map<'static, Vec<Id>>,
    #[cfg(test)]
    #[serde(skip)]
    pub(super) items: Vec<serde_json::Value>,
}

impl Outcome {
    pub fn relics(&self) -> impl Iterator<Item = Id> + '_ {
        self.steps
            .iter()
            .flat_map(|s| std::iter::once(s.id).chain(s.relics.iter().copied()))
    }
}

pub(super) fn relic_tier(u: f32) -> Id {
    if u < 0.50 {
        "Common"
    } else if u < 0.83 {
        "Uncommon"
    } else {
        "Rare"
    }
}
pub(super) fn potion_tier(u: f32) -> Id {
    if u <= 0.10 {
        "Rare"
    } else if u <= 0.35 {
        "Uncommon"
    } else {
        "Common"
    }
}
pub(super) fn card_tier(u: f32, asc: u8, merge: bool) -> Id {
    let (rare, uncommon) = if asc >= 7 {
        (0.0149, 0.3849)
    } else {
        (0.03, 0.40)
    };
    if u < rare {
        "Rare"
    } else if merge || u < uncommon {
        "Uncommon"
    } else {
        "Common"
    }
}
pub(super) fn claws(u: f64) -> bool {
    u < 0.01
}

fn bag(ctx: Seat) -> Map<'static, Vec<Id>> {
    let mut stream = Stream::new(ctx.base, "up_front", 6 + 4 * ctx.slot);
    ["Uncommon", "Common", "Rare", "Shop"]
        .into_iter()
        .map(|tier| {
            let mut pool: Vec<_> = DATA.shared[tier]
                .iter()
                .filter(|(_, level)| *level <= ctx.relics)
                .map(|&(id, _)| id)
                .chain(DATA.personal[ctx.hero][tier].iter().copied())
                .collect();
            stream.shuffle(&mut pool);
            pool.truncate(4);
            (tier, pool)
        })
        .collect()
}

fn mark(id: Id, upgraded: bool) -> String {
    if upgraded {
        format!("{id}+")
    } else {
        id.to_owned()
    }
}

fn reward(ctx: Seat, r: &mut Stream, source: Id, class: Id, seen: &[String]) -> Id {
    let multi_only = source == "MASSIVE_SCROLL";
    let tier = card_tier(
        unit(r.next()) as f32,
        ctx.asc,
        multi_only || source == "LEAD_PAPERWEIGHT",
    );
    let cards: Vec<_> = ctx
        .cards(class)
        .chain(
            ctx.cards("COLORLESS")
                .take(if multi_only { usize::MAX } else { 0 }),
        )
        .filter(|c| {
            c.1 == tier
                && (!multi_only || c.3 == 1)
                && !seen.iter().any(|id| id.trim_end_matches('+') == c.0)
        })
        .map(|c| c.0)
        .collect();
    let id = r.pick(&cards);
    r.next();
    id
}

fn bottle(ctx: Seat, stream: &mut Stream, excluded: &[Id]) -> Id {
    let tier = potion_tier(unit(stream.next()) as f32);
    let pool: Vec<_> = DATA.potions[ctx.hero]
        .iter()
        .chain(&DATA.potions["shared"])
        .filter(|(id, rarity, level)| {
            *rarity == tier && *level <= ctx.potions && !excluded.contains(id)
        })
        .map(|e| e.0)
        .collect();
    stream.pick(&pool)
}

struct Resolve<'a> {
    ctx: Seat,
    streams: &'a mut Streams,
    bags: Option<Map<'static, Vec<Id>>>,
    held: Vec<Id>,
    removable: Vec<Id>,
    out: Outcome,
}

impl Resolve<'_> {
    fn record(&mut self, _id: Id, _tier: Id) {
        #[cfg(test)]
        self.out
            .items
            .push(serde_json::json!({"id":_id,"tier":_tier,"at":self.streams.delta()}));
    }
    fn capsule(&mut self, step: &mut Step, large: bool) {
        let starter = &DATA.deck[self.ctx.hero];
        for _ in 0..if large { 2 } else { 1 } {
            let tier = relic_tier(unit(self.streams.r.next()) as f32);
            let bags = self.bags.get_or_insert_with(|| bag(self.ctx));
            let id = bags.get_mut(tier).unwrap().remove(0);
            if !large {
                self.record(id, tier);
            }
            step.relics.push(id);
            self.held.push(id);
            if matches!(id, "WAR_PAINT" | "WHETSTONE") {
                self.streams.g.next();
            }
        }
        if large {
            for (prefix, egg) in [("STRIKE_", "MOLTEN_EGG"), ("DEFEND_", "TOXIC_EGG")] {
                let &id = starter.iter().find(|id| id.starts_with(prefix)).unwrap();
                step.changes
                    .push(format!("+{}", mark(id, self.held.contains(&egg))));
            }
        }
    }

    fn transform(&mut self, step: &mut Step, sources: &[Id]) {
        for &from in sources {
            let cards: Vec<_> = self
                .ctx
                .cards(self.ctx.hero)
                .map(|c| c.0)
                .filter(|&id| id != from)
                .collect();
            let target = self.streams.t.pick(&cards);
            step.transforms.push([from, target]);
            step.changes.push(format!("-{from}"));
        }
        for [_, to] in &step.transforms {
            step.changes.push(format!("+{to}"));
        }
    }

    fn boxes(&mut self, step: &mut Step) {
        // The second roll is invisible, but changes all later reward draws.
        let ctx = self.ctx;
        for pass in 0..2 {
            let r = &mut self.streams.r;
            let trio = if ctx.hero == "DEFECT" && claws(unit(r.next())) {
                ["CLAW"; 3]
            } else {
                let mut common: Vec<_> = ctx
                    .cards(ctx.hero)
                    .filter(|c| c.1 == "Common")
                    .map(|c| c.0)
                    .collect();
                let uncommon: Vec<_> = ctx
                    .cards(ctx.hero)
                    .filter(|c| c.1 == "Uncommon")
                    .map(|c| c.0)
                    .collect();
                [
                    common.remove(r.index(common.len())),
                    r.pick(&common),
                    r.pick(&uncommon),
                ]
            };
            if pass == 0 {
                step.changes.extend(trio.map(|id| format!("+{id}")));
            }
        }
    }

    fn choose(&mut self, step: &mut Step) {
        let ctx = self.ctx;
        let kind = if matches!(step.id, "LOST_COFFER" | "KALEIDOSCOPE") {
            "reward"
        } else {
            "cards"
        };
        let upgrade = kind == "reward" && self.held.contains(&"SILVER_CRUCIBLE");
        for _ in 0..if step.id == "KALEIDOSCOPE" { 2 } else { 1 } {
            let classes = match step.id {
                "KALEIDOSCOPE" => {
                    let mut others = ctx.other_classes();
                    others.sort_unstable();
                    self.streams.g.shuffle(&mut others);
                    others.truncate(3);
                    others
                }
                "LEAD_PAPERWEIGHT" => vec!["COLORLESS"; 2],
                _ => vec![ctx.hero; 3],
            };
            let mut cards = Vec::with_capacity(classes.len());
            for class in classes {
                let id = reward(ctx, &mut self.streams.r, step.id, class, &cards);
                cards.push(mark(id, upgrade));
            }
            if let Some(first) = cards.first() {
                step.changes.push(format!("+{first}"));
            }
            step.groups.push(Group { kind, cards });
        }
        if step.id == "LOST_COFFER" {
            step.potions.push(bottle(ctx, &mut self.streams.r, &[]));
        }
    }

    fn remove(&mut self) -> Id {
        self.removable.pop().unwrap_or(DATA.deck[self.ctx.hero][0])
    }

    fn apply(&mut self, id: Id, source: Option<Id>) {
        let mut step = Step {
            id,
            ..Step::default()
        };
        self.held.push(id);
        match id {
            "SMALL_CAPSULE" | "LARGE_CAPSULE" => self.capsule(&mut step, id == "LARGE_CAPSULE"),
            "NEW_LEAF" => {
                let from = source.unwrap_or_else(|| self.remove());
                self.transform(&mut step, &[from]);
            }
            "LEAFY_POULTICE" => {
                let deck = &DATA.deck[self.ctx.hero];
                let &defend = deck.iter().find(|s| s.starts_with("DEFEND_")).unwrap();
                self.transform(&mut step, &[deck[0], defend]);
            }
            "SCROLL_BOXES" => self.boxes(&mut step),
            "PHIAL_HOLSTER" => {
                for _ in 0..2 {
                    step.potions
                        .push(bottle(self.ctx, &mut self.streams.g, &step.potions));
                }
            }
            "HEFTY_TABLET" | "ARCANE_SCROLL" => {
                let mut pool: Vec<_> = self
                    .ctx
                    .cards(self.ctx.hero)
                    .filter(|c| c.1 == "Rare")
                    .map(|c| c.0)
                    .collect();
                let n = if id == "HEFTY_TABLET" { 3 } else { 1 };
                let cards: Vec<_> = (0..n)
                    .map(|_| pool.remove(self.streams.r.index(pool.len())).to_owned())
                    .collect();
                step.changes.push(format!("+{}", cards[0]));
                if n > 1 {
                    step.groups.push(Group {
                        kind: "cards",
                        cards,
                    });
                    step.changes.push("+INJURY".into());
                    self.removable.push("INJURY");
                }
            }
            "LEAD_PAPERWEIGHT" | "MASSIVE_SCROLL" | "LOST_COFFER" | "KALEIDOSCOPE" => {
                self.choose(&mut step)
            }
            "PRECISE_SCISSORS" | "PRECARIOUS_SHEARS" => {
                for _ in 0..if id == "PRECISE_SCISSORS" { 1 } else { 2 } {
                    step.changes.push(format!("-{}", self.remove()));
                }
            }
            "NEOWS_SACRIFICE" => {
                step.changes.push("+GUILTY".into());
                step.potions.push("AMBERGRIS");
                self.removable.push("GUILTY");
            }
            "CURSED_PEARL" => step.changes.push("+GREED".into()),
            "NEOWS_TORMENT" => step.changes.push("+NEOWS_FURY".into()),
            "DOWSING_ROD" => step.changes.push("+DOWSING".into()),
            "DISTINGUISHED_CAPE" => {
                let mut pool = DATA.curse.clone();
                for _ in 0..2 {
                    let curse = pool.remove(self.streams.g.index(pool.len()));
                    self.out.curses.push(curse);
                    step.changes.push(format!("+{curse}"));
                }
                step.changes.extend(vec!["+APPARITION".to_owned(); 3]);
            }
            _ => {}
        }
        self.out.steps.push(step);
    }
}

pub(super) fn resolve(ctx: Seat, streams: &mut Streams, root: Id, source: Option<Id>) -> Outcome {
    let out = Outcome {
        root,
        steps: Vec::new(),
        curses: Vec::new(),
        delta: Delta::default(),
        #[cfg(test)]
        heads: if matches!(root, "SMALL_CAPSULE" | "LARGE_CAPSULE" | "NEOWS_BONES") {
            bag(ctx)
        } else {
            Map::new()
        },
        #[cfg(test)]
        items: Vec::new(),
    };
    let mut run = Resolve {
        ctx,
        streams,
        bags: None,
        held: Vec::new(),
        removable: Vec::new(),
        out,
    };
    if root == "NEOWS_BONES" {
        let mut pool: Vec<_> = DATA
            .neow
            .iter()
            .copied()
            .filter(|&key| match key {
                "NEOWS_BONES" => false,
                "MASSIVE_SCROLL" => ctx.multi,
                "SILVER_CRUCIBLE" | "WINGED_BOOTS" => !ctx.multi,
                "KALEIDOSCOPE" => ctx.heroes == 6,
                _ => true,
            })
            .collect();
        run.streams.g.shuffle(&mut pool);
        for &id in &pool[..2] {
            run.record(id, "Ancient");
            run.apply(id, source);
        }
        run.out.curses.push(run.streams.g.pick(&DATA.curse));
    } else {
        run.apply(root, source);
    }
    run.out.delta = run.streams.delta();
    run.out
}
