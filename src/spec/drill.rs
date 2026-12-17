use super::{
    Id, Kind, Rule, Run,
    expr::{self, Truth},
};
use crate::effects::{self, Outcome, events::Branch};
use serde_json::{Value, json};

#[derive(Debug, Default)]
pub(super) struct Set {
    pub all: Vec<Id>,
    pub any: Vec<Id>,
    pub none: Vec<Id>,
}

impl Set {
    // Repeated targets were validated as a multiset. Each occurrence
    // requires a separate slot, even when the identifiers are identical.
    pub fn matches(&self, items: &[&str]) -> bool {
        self.all.iter().enumerate().all(|(i, id)| {
            let before = self.all[..i].iter().filter(|x| *x == id).count();
            items.iter().filter(|x| *x == id).nth(before).is_some()
        }) && (self.any.is_empty() || self.any.iter().any(|id| items.contains(id)))
            && !self.none.iter().any(|id| items.contains(id))
    }
    pub fn empty(&self) -> bool {
        self.all.is_empty() && self.any.is_empty() && self.none.is_empty()
    }
}

#[derive(Debug)]
pub(super) enum Target {
    Direct,
    Attached,
    Held,
    Relics,
    Group(usize),
    Transform(String),
    Potions,
    Added,
}
#[derive(Debug)]
pub(super) struct Part {
    pub parent: Id,
    pub target: Target,
    pub set: Set,
}
impl Part {
    fn matches(&self, out: &Outcome) -> bool {
        match self.target {
            Target::Direct => {
                return self
                    .set
                    .matches(&out.steps.iter().map(|s| s.id).collect::<Vec<_>>());
            }
            Target::Attached => return self.set.matches(&out.curses),
            Target::Held => return self.set.matches(&out.final_curses()),
            _ => {}
        }
        out.steps
            .iter()
            .filter(|s| s.id == self.parent)
            .any(|step| match &self.target {
                Target::Relics => self.set.matches(&step.relics),
                Target::Potions => self.set.matches(&step.potions),
                Target::Group(index) => step.groups.iter().enumerate().any(|(i, g)| {
                    (*index == 0 || i + 1 == *index)
                        && self.set.matches(
                            &g.cards
                                .iter()
                                .map(|id| id.trim_end_matches('+'))
                                .collect::<Vec<_>>(),
                        )
                }),
                Target::Added => self.set.matches(
                    &step
                        .changes
                        .iter()
                        .filter_map(|x| x.strip_prefix('+'))
                        .map(|x| x.trim_end_matches('+'))
                        .collect::<Vec<_>>(),
                ),
                Target::Transform(src) => step.transforms.iter().any(|[a, b]| {
                    (src == "*"
                        || src == a
                        || src
                            .strip_suffix('*')
                            .is_some_and(|prefix| a.starts_with(prefix)))
                        && self.set.matches(&[b])
                }),
                _ => false,
            })
    }
}

#[derive(Debug)]
pub(super) struct Ancient {
    pub act: usize,
    pub identity: Set,
    pub offer: Set,
    pub detail: Set,
    pub take: Option<Id>,
    pub from: usize,
    pub to: usize,
    pub excluded: Vec<Id>,
    pub cape: Option<Set>,
    pub g: Option<usize>,
}
impl Ancient {
    fn eval(&self, r: &Run<'_>, i: usize) -> Truth {
        let Some(ctx) = r.seat(i) else {
            return Truth::Unknown;
        };
        let name = r.act(self.act).ancient;
        if !self.identity.matches(&[name]) {
            return Truth::No;
        }
        let Some(a) = ctx.ancient(name, self.act, &self.excluded) else {
            return Truth::Unknown;
        };
        let window = self.from - 1..self.to;
        let options = &a.options[window.clone()];
        if !self.offer.matches(options)
            || !self.detail.matches(&a.details[window])
            || self.take.is_some_and(|t| !options.contains(&t))
        {
            return Truth::No;
        }
        if let Some(c) = &self.cape {
            if !options.contains(&"DISTINGUISHED_CAPE") {
                return Truth::No;
            }
            let g = self.g.unwrap_or_else(|| initial_g(r, i));
            let Some(out) = ctx.cape(g) else {
                return Truth::Unknown;
            };
            if !c.matches(&out.curses) {
                return Truth::No;
            }
        }
        Truth::Yes
    }
}

fn initial_g(r: &Run<'_>, i: usize) -> usize {
    let pick = r.party.pick(i);
    if pick.is_empty() {
        return 0;
    }
    r.outcome(i, pick).map_or(0, |v| v.delta.g)
}

#[derive(Debug)]
pub(super) enum Relation {
    Before(String),
    Immediately(String),
    At(usize),
}

#[derive(Debug)]
pub(super) enum Check {
    Opening {
        key: Id,
        take: bool,
        parts: Vec<Part>,
    },
    Ancient(Box<Ancient>),
    Order {
        act: usize,
        effective: bool,
        a: String,
        rel: Relation,
    },
    Outcome {
        branch: &'static Branch,
        items: Set,
        sources: Vec<Id>,
        colorless: Option<u8>,
    },
}
fn new_leaf_source(parts: &[Part]) -> Option<&str> {
    parts.iter().find_map(|p| match &p.target {
        Target::Transform(src) if p.parent == "NEW_LEAF" && src != "*" => Some(src.as_str()),
        _ => None,
    })
}
impl Check {
    pub fn eval(&self, r: &Run<'_>, seat: Option<usize>) -> Truth {
        match self {
            Self::Order {
                act,
                effective,
                a,
                rel,
            } => {
                let position = |name: &str| r.event_position(*act, name, *effective);
                let Some(x) = position(a) else {
                    return Truth::No;
                };
                match rel {
                    Relation::Before(b) => position(b).is_some_and(|y| x < y),
                    Relation::Immediately(b) => position(b) == Some(x + 1),
                    Relation::At(i) => x == *i,
                }
                .into()
            }
            Self::Opening { key, take, parts } => {
                let Some(i) = seat else { return Truth::Unknown };
                if *take && r.party.pick(i) != *key {
                    return Truth::No;
                }
                if !r.offer(i).contains(key) {
                    return Truth::No;
                }
                if parts.is_empty() {
                    return Truth::Yes;
                }
                let Some(ctx) = r.seat(i) else {
                    return Truth::Unknown;
                };
                let Some(out) = ctx.opening_from(key, new_leaf_source(parts)) else {
                    return Truth::No;
                };
                parts.iter().all(|v| v.matches(&out)).into()
            }
            Self::Ancient(spec) => seat.map_or(Truth::Unknown, |i| spec.eval(r, i)),
            Self::Outcome {
                branch,
                items,
                sources,
                colorless,
            } => {
                if r.event_position(1, branch.event, true).is_none() {
                    return Truth::No;
                }
                let Some(actual) = seat
                    .and_then(|i| r.seat(i))
                    .and_then(|ctx| ctx.event_draw(branch, sources, *colorless, 0))
                else {
                    return Truth::Unknown;
                };
                items.matches(&actual.items).into()
            }
        }
    }
    pub fn anchor(&self) -> Option<Rule> {
        // Personal effect cards are wrapped in a seats expression. Only
        // personal conditions may be projected inside that binding.
        match self {
            Self::Opening { key, .. } => Some(expr::leaf(Kind::Opening, key)),
            Self::Order {
                act,
                a,
                effective,
                rel,
            } => {
                if let Relation::At(i) = rel {
                    let kind = if *effective {
                        Kind::EventStatic
                    } else {
                        Kind::Event
                    };
                    Some(Rule {
                        act: *act,
                        from: *i,
                        to: *i,
                        ..expr::leaf(kind, a)
                    })
                } else {
                    None
                }
            }
            _ => None,
        }
    }
    /// Keep exact conditional draws out of compact frames. A detail view can
    /// reproduce the match even when its assumptions differ from the preview.
    pub fn witness(&self, r: &Run<'_>, seat: Option<usize>) -> Option<Value> {
        Some(match self {
            Self::Opening { key, parts, take } => {
                let out = r.seat(seat?)?.opening_from(key, new_leaf_source(parts))?;
                json!({"kind":"opening","take":take,"opening":out,"final_curses":out.final_curses()})
            }
            Self::Ancient(a) => {
                let i = seat?;
                let ctx = r.seat(i)?;
                let name = r.act(a.act).ancient;
                let offer = ctx.ancient(name, a.act, &a.excluded)?;
                let g = a
                    .cape
                    .as_ref()
                    .map(|_| a.g.unwrap_or_else(|| initial_g(r, i)));
                json!({"kind":"ancient","act":a.act,"offer":offer,"take":a.take,
                    "excluded":a.excluded,"g":g,"cape":g.and_then(|offset|ctx.cape(offset))})
            }
            Self::Order {
                act,
                a,
                rel,
                effective,
            } => {
                let point = |id: &str| {
                    json!({"event":id,"raw":r.event_position(*act,id,false),
                    "effective":r.event_position(*act,id,true)})
                };
                let (relation, b) = match rel {
                    Relation::Before(v) => ("before", Some(point(v))),
                    Relation::Immediately(v) => ("immediately", Some(point(v))),
                    Relation::At(_) => ("effectiveK", None),
                };
                json!({"kind":"eventorder","act":act,"basis":if *effective {"effective"} else {"raw"},
                    "rel":relation,"a":point(a),"b":b})
            }
            Self::Outcome {
                branch,
                sources,
                colorless,
                ..
            } => {
                let draw = r.seat(seat?)?.event_draw(branch, sources, *colorless, 0)?;
                json!({"kind":"outcome","act":1,"event":branch.event,"branch":branch.branch,
                "raw":r.event_position(1,branch.event,false),"effective":r.event_position(1,branch.event,true),
                "items":draw.items, "transforms":draw.transforms, "shared":draw.shared, "colorless":colorless})
            }
        })
    }
    pub fn requires(&self, r: &Run<'_>, seat: Option<usize>) -> Vec<String> {
        match self {
            Self::Outcome { branch, .. } => {
                let mut hints = event_requirements(r, branch.event);
                hints.push(format!("进入 {}，选择 {}", branch.event, branch.branch));
                if branch.event == "MorphicGrove" {
                    hints.push("共享抽签，按指定顺序变两张牌，会失去当前全部金币。".into());
                }
                if branch.stream == "E" && branch.items.is_empty() {
                    hints.push(
                        "需在进房时持有所列原牌，且可以选中。原牌、顺序和牌池解锁会改变结果。"
                            .into(),
                    );
                }
                if branch.event == "TrashHeap" {
                    hints.push(
                        if branch.branch == "GRAB" {
                            "同时获得 100 金。"
                        } else {
                            "失去 8 点生命。"
                        }
                        .into(),
                    );
                }
                hints
            }
            Self::Order {
                effective, a, rel, ..
            } => {
                if !*effective {
                    return vec!["按原始事件队列计数，包含静态禁项。".into()];
                }
                let mut v = event_requirements(r, a);
                if let Relation::Before(b) | Relation::Immediately(b) = rel {
                    v.extend(event_requirements(r, b));
                }
                v
            }
            Self::Opening { key, parts, .. } => {
                let mut hints = vec![];
                if *key == "neows_bones" {
                    hints.push("按展示顺序领取两件子遗物。选牌与移除默认按首个可选项结算。".into());
                }
                if let Some(src) = new_leaf_source(parts) {
                    hints.push(format!("新叶变牌时选择 {src}。"));
                } else if *key == "new_leaf" {
                    hints.push("新叶默认选择第一张打击。".into());
                }
                hints
            }
            Self::Ancient(a) => {
                let mut hints = Vec::new();
                let name = r.act(a.act).ancient;
                if let Some(key) = effects::ANCIENTS.iter().find(|s| effects::same_id(name, s)) {
                    let row = match *key {
                        "PAEL" => 2,
                        "OROBAS" => 3,
                        "TEZCATARA" => 1,
                        _ => 0,
                    };
                    for &gate in effects::gates(key) {
                        if row != 0 && !(a.from..=a.to).contains(&row) {
                            continue;
                        }
                        if a.excluded.contains(&gate) {
                            hints.push(format!("按 {gate} 不符合资格计算。"));
                            continue;
                        }
                        hints.push(
                            match gate {
                                "PAELS_CLAW" => "保留至少 3 张防御。",
                                "PAELS_TOOTH" => "保留至少 5 张牌。",
                                "TRI_BOOMERANG" => "保留至少 3 张可选攻击牌。",
                                "BEAUTIFUL_BRACELET" => "保留至少 4 张可选牌。",
                                "TOUCH_OF_OROBAS" => "保留初始遗物。",
                                "ARCHAIC_TOOTH" => "保留角色专属起始牌。",
                                _ => "保留至少 1 张打击。",
                            }
                            .into(),
                        );
                    }
                }
                if a.cape.is_some() {
                    let g = a.g.unwrap_or_else(|| initial_g(r, seat.unwrap_or(0)));
                    hints.push(format!("领取披风时非战斗生成流 G 需恰好已推进 {g} 步。"));
                }
                hints
            }
        }
    }
}

pub(super) fn event_requirements(r: &Run<'_>, name: &str) -> Vec<String> {
    let mut out = vec![format!(
        "{name} 为候选顺位，问号房可能出现其他房型或跳过前项。"
    )];
    if let Some(v) = r.party.version.data().event_rules.get(name)
        && !v.note.is_empty()
    {
        out.push(v.note.clone());
    }
    out
}
