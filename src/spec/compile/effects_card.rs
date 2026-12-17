use super::*;
use crate::{
    catalog,
    effects::events,
    spec::drill::{Ancient, Part, Relation, Target},
};

fn pool_id(pool: &str, value: &str) -> Option<Id> {
    effects::lookup(pool, value)
}
fn neow_key(multi: bool, key: &str) -> Option<Id> {
    catalog::options(multi)
        .into_iter()
        .find(|v| effects::same_id(v, key))
}
fn id_value(v: &Value, name: &str, alternative: &str) -> Result<String> {
    ensure(
        v.get(name).is_some() != v.get(alternative).is_some(),
        "请选择一种目标写法。",
    )?;
    Ok(if v.get(name).is_some() {
        name
    } else {
        alternative
    }
    .into())
}
fn base_position(n: &Value) -> Result<()> {
    if let Some(p) = n.get("position") {
        fields(p, &["from", "to"])?;
        number(p, "from", 1, 1, 1)?;
        number(p, "to", 1, 1, 1)?;
    }
    Ok(())
}

impl Compiler<'_> {
    fn in_pool(&mut self, v: &Value, pool: &str) -> Result<Set> {
        self.values(v)?.resolve(|id| pool_id(pool, id))
    }
    pub(super) fn effect(&mut self, n: &Value, depth: usize, scored: bool) -> Result<Check> {
        let card = text(n, "card", "")?;
        let (kind, extra): (&str, &[&str]) = match card {
            "neow" => ("opening", &["children", "take", "slots"]),
            "ancient" => ("ancient", &["children", "excluded", "take", "slots"]),
            "eventOrder" => ("eventorder", &["a", "b", "rel", "k", "basis"]),
            "eventOutcome" => (
                "outcome",
                &["event", "branch", "slots", "sources", "colorless"],
            ),
            _ => return Err("未知下钻类型。".into()),
        };
        let mut names = vec![
            "card", "kind", "who", "mode", "weight", "act", "position", "evidence",
        ];
        names.extend_from_slice(extra);
        fields(n, &names)?;
        ensure(text(n, "kind", kind)? == kind, "下钻类型不一致。")?;
        let act = number(n, "act", if card == "ancient" { 2 } else { 1 }, 1, 3)?;
        let team = self.p();
        let mut grade = "exact";
        let condition = match card {
            "neow" => {
                ensure(act == 1, "涅奥仅在开局出现。")?;
                base_position(n)?;
                let slots = &n["slots"];
                let name = id_value(slots, "option", "value")?;
                fields(slots, &[&name])?;
                let v = self.values(&slots[&name])?;
                ensure(
                    v.items().count() == 1 && v.all.len() == 1,
                    "下钻时请先指定一件必选的开局遗物。",
                )?;
                let key = neow_key(team.multi(), &v.all[0]).ok_or("本队无法获得这件开局遗物。")?;
                let take = flag(n, "take")?;
                ensure(
                    !take
                        || self
                            .parties
                            .iter()
                            .any(|p| p.picks.iter().any(|v| v == key)),
                    "指定领取需要对应的领取方案。",
                )?;
                let mut parts = vec![];
                for child in array(n, "children")? {
                    self.part(child, key, depth + 1, &mut parts)?;
                }
                ensure(
                    parts
                        .iter()
                        .filter(|v| {
                            v.parent == "NEW_LEAF" && matches!(v.target, Target::Transform(_))
                        })
                        .count()
                        <= 1,
                    "新叶只能选择一张起始牌。多个可接受的目标请放在同一组「任一」。",
                )?;
                ensure(take || !parts.is_empty(), "开局条件未指定领取或下钻内容。")?;
                Check::Opening { key, take, parts }
            }
            "ancient" => {
                let cfg = self.ancient(n, act, depth)?;
                if cfg.cape.is_some()
                    || catalog::ANCIENTS[act - 1]
                        .iter()
                        .any(|id| cfg.identity.matches(&[id]) && !matches!(*id, "Darv" | "Vakuu"))
                {
                    grade = "gated";
                }
                Check::Ancient(Box::new(cfg))
            }
            "eventOrder" => {
                grade = "gated";
                let rel = text(n, "rel", "")?;
                let basis = if let Some(pos) = n.get("position") {
                    fields(pos, &["basis"])?;
                    ensure(n.get("basis").is_none(), "事件顺序只能有一个口径。")?;
                    text(pos, "basis", "effective")?
                } else {
                    text(n, "basis", "effective")?
                };
                ensure(
                    matches!(basis, "raw" | "effective"),
                    "请选择有效或原始顺位。",
                )?;
                let effective = basis == "effective";
                let a = text(n, "a", "")?;
                self.event(a, act, effective, 1)?;
                let rel = match rel {
                    "before" | "immediately" => {
                        let b = text(n, "b", "")?;
                        ensure(a != b && n.get("k").is_none(), "请选择两个不同事件。")?;
                        self.event(b, act, effective, 1)?;
                        let maps = &team.version.data().maps;
                        ensure(
                            maps.iter().any(|(k, v)| {
                                let at = match k.as_str() {
                                    "Hive" => 2,
                                    "Glory" => 3,
                                    _ => 1,
                                };
                                at == act
                                    && [a, b].iter().all(|id| v.events.iter().any(|x| x == id))
                            }),
                            "两个事件不会出现在同一张地图。",
                        )?;
                        if rel == "before" {
                            Relation::Before(b.into())
                        } else {
                            Relation::Immediately(b.into())
                        }
                    }
                    "effectiveK" => {
                        ensure(
                            effective && n.get("b").is_none(),
                            "指定有效顺位时只需一个事件。",
                        )?;
                        let k = number(n, "k", 0, 1, 100)?;
                        self.event(a, act, effective, k)?;
                        Relation::At(k)
                    }
                    _ => return Err("相对顺序仅支持 before、immediately 或 effectiveK。".into()),
                };
                Check::Order {
                    act,
                    effective,
                    a: a.to_owned(),
                    rel,
                }
            }
            _ => {
                base_position(n)?;
                ensure(act == 1, "已验证的事件结果仅支持第一幕。")?;
                let b = events::branch(text(n, "event", "")?, text(n, "branch", "")?)
                    .ok_or("未知事件分支。")?;
                self.event(b.event, 1, true, 1)?;
                let key = id_value(&n["slots"], b.slot, "value")?;
                fields(&n["slots"], &[&key])?;
                if b.stream == "stateful" {
                    ensure(scored, "依赖路线状态的事件结果只可作为加分项。")?;
                    grade = "stateful";
                } else {
                    grade = "gated";
                }
                let transform = b.stream == "E" && b.items.is_empty();
                ensure(
                    transform || (n.get("sources").is_none() && n.get("colorless").is_none()),
                    "只有变牌分支可以指定原牌和无色解锁。",
                )?;
                let mut sources = Vec::new();
                if n.get("sources").is_some() {
                    let raw = array(n, "sources")?;
                    ensure(raw.len() == b.count, "请按变牌顺序填写每张原牌。")?;
                    for src in raw {
                        let id = src.as_str().ok_or("需要原牌 ID。")?;
                        sources.push(match id {
                            "STRIKE_*" => "STRIKE_*",
                            "DEFEND_*" => "DEFEND_*",
                            _ => pool_id("eventSources", id).ok_or("原牌未知或不可变牌。")?,
                        });
                    }
                }
                let colorless = n
                    .get("colorless")
                    .map(|_| number(n, "colorless", 5, 0, 5).map(|x| x as u8))
                    .transpose()?;
                let values = self.values(&n["slots"][&key])?;
                let items = if b.items.is_empty() {
                    values.resolve(|id| {
                        pool_id(if transform { "eventTargets" } else { b.slot }, id)
                    })?
                } else {
                    values
                        .resolve(|id| b.items.iter().copied().find(|x| effects::same_id(x, id)))?
                };
                ensure(
                    items.all.len() <= b.count,
                    "必选物品数超过该事件分支的数量。",
                )?;
                Check::Outcome {
                    branch: b,
                    items,
                    sources,
                    colorless,
                }
            }
        };
        ensure(
            text(n, "evidence", grade)? == grade,
            "下钻条件的证据等级与规则不匹配。",
        )?;
        Ok(condition)
    }

    fn event(&self, id: &str, act: usize, effective: bool, k: usize) -> Result<()> {
        let kind = if effective {
            Kind::EventStatic
        } else {
            Kind::Event
        };
        Rule {
            act,
            from: k,
            to: k,
            ..expr::leaf(kind, id)
        }
        .check(self.p(), false, false, 0, &mut 0)
    }

    fn part(&mut self, n: &Value, root: Id, depth: usize, out: &mut Vec<Part>) -> Result<()> {
        self.count(depth)?;
        let card = text(n, "card", "")?;
        let mut keys = vec!["card", "parent", "source", "slots", "mode", "evidence"];
        match card {
            "neowBones" => keys.push("children"),
            "capsule" => keys.extend(["kind", "who", "act", "weight", "position"]),
            "cardGroup" => keys.push("group"),
            "transform" => keys.push("pairs"),
            "potionGain" | "cardGain" => {}
            _ => return Err("不支持该开局子项。".into()),
        }
        fields(n, &keys)?;
        ensure(
            text(n, "mode", "must")? == "must" && text(n, "evidence", "exact")? == "exact",
            "子项随父条件判断，不能单独加分。",
        )?;
        ensure(
            n.get("parent").is_none() || n.get("source").is_none(),
            "请勿重复指定来源。",
        )?;
        let source = text(n, "source", text(n, "parent", root)?)?;
        let parent = neow_key(
            self.p().multi(),
            source.strip_prefix("neow:").unwrap_or(source),
        )
        .ok_or("子项来源不属于该队伍。")?;
        ensure(
            parent == root || root == "neows_bones",
            "子项必须属于指定的开局选项。",
        )?;
        let parent = if parent == "neows_bones" {
            "NEOWS_BONES"
        } else {
            pool_id("direct", parent).ok_or("未知子项来源。")?
        };
        let slots = &n["slots"];
        match card {
            "neowBones" => {
                ensure(
                    root == "neows_bones" && parent == "NEOWS_BONES",
                    "请先指定涅奥骨骰。",
                )?;
                let start = out.len();
                if let Some(slots) = n.get("slots") {
                    fields(slots, &["direct", "attachedCurse", "finalCurses"])?;
                    for (name, target) in [
                        ("direct", Target::Direct),
                        ("attachedCurse", Target::Attached),
                        ("finalCurses", Target::Held),
                    ] {
                        if let Some(v) = slots.get(name) {
                            let set = self.in_pool(v, name)?;
                            if name == "direct" {
                                ensure(
                                    set.all
                                        .iter()
                                        .chain(&set.any)
                                        .all(|id| neow_key(self.p().multi(), id).is_some()),
                                    "队伍人数与骨骰子遗物冲突。",
                                )?;
                                ensure(
                                    set.all.len() <= 2
                                        && set.all.iter().collect::<BTreeSet<_>>().len()
                                            == set.all.len(),
                                    "骨骰只有两件不同的直接遗物。",
                                )?;
                            }
                            ensure(
                                name != "attachedCurse" || set.all.len() <= 1,
                                "骨骰末尾只能附带一个诅咒。",
                            )?;
                            out.push(Part {
                                parent,
                                target,
                                set,
                            });
                        }
                    }
                }
                for child in array(n, "children")? {
                    ensure(child["card"] != "neowBones", "骨骰不能再次抽到骨骰。")?;
                    self.part(child, root, depth + 1, out)?;
                }
                ensure(out.len() > start, "请填写骨骰子项。")?;
            }
            "capsule" => {
                ensure(
                    matches!(parent, "SMALL_CAPSULE" | "LARGE_CAPSULE"),
                    "请指定大小扭蛋作为来源。",
                )?;
                base_position(n)?;
                ensure(
                    text(n, "kind", "capsule")? == "capsule"
                        && Scope::parse(n.get("who"), self.p().players.len())? == Scope::Any,
                    "扭蛋内容须跟随开局席位。",
                )?;
                number(n, "act", 1, 1, 1)?;
                number(n, "weight", 1, 1, 1)?;
                let name = id_value(slots, "relics", "value")?;
                fields(slots, &[&name])?;
                let set = self.in_pool(&slots[&name], "relics")?;
                ensure(
                    set.all.len() <= if parent == "SMALL_CAPSULE" { 1 } else { 2 },
                    "目标数超过扭蛋内容数量。",
                )?;
                out.push(Part {
                    parent,
                    target: Target::Relics,
                    set,
                });
            }
            "cardGroup" => {
                ensure(
                    matches!(
                        parent,
                        "HEFTY_TABLET"
                            | "KALEIDOSCOPE"
                            | "MASSIVE_SCROLL"
                            | "LEAD_PAPERWEIGHT"
                            | "LOST_COFFER"
                    ),
                    "这件遗物没有选牌组。",
                )?;
                fields(slots, &["contains"])?;
                let set = self.in_pool(&slots["contains"], "cards")?;
                let count = if parent == "LEAD_PAPERWEIGHT" { 2 } else { 3 };
                ensure(set.all.len() <= count, "同一组的目标牌过多。")?;
                let index = match n.get("group") {
                    None => 0,
                    Some(v) if v == "any" => 0,
                    Some(v) if v == 1 || v == "1" => 1,
                    Some(v) if (v == 2 || v == "2") && parent == "KALEIDOSCOPE" => 2,
                    _ => return Err("当前选项不包含这个选牌组。".into()),
                };
                out.push(Part {
                    parent,
                    target: Target::Group(index),
                    set,
                });
            }
            "transform" => {
                ensure(
                    matches!(parent, "NEW_LEAF" | "LEAFY_POULTICE") && n.get("slots").is_none(),
                    "变牌条件应填写原牌与目标牌配对。",
                )?;
                let pairs = array(n, "pairs")?;
                ensure(
                    !pairs.is_empty() && pairs.len() <= 2,
                    "请填写 1–2 组原牌和目标牌。",
                )?;
                for pair in pairs {
                    fields(pair, &["src", "dst"])?;
                    let src = text(pair, "src", "")?;
                    let source = if matches!(src, "*" | "STRIKE_*" | "DEFEND_*") {
                        src
                    } else {
                        pool_id("source", src).ok_or("请指定起始牌。")?
                    };
                    let set = self.in_pool(&pair["dst"], "cards")?;
                    ensure(set.all.len() <= 1, "每张原牌仅产生一个变牌结果。")?;
                    out.push(Part {
                        parent,
                        target: Target::Transform(source.into()),
                        set,
                    });
                }
            }
            "potionGain" => {
                fields(slots, &["potions"])?;
                ensure(
                    matches!(parent, "PHIAL_HOLSTER" | "LOST_COFFER" | "NEOWS_SACRIFICE"),
                    "这件开局遗物不提供药水。",
                )?;
                let set = self.in_pool(&slots["potions"], "potions")?;
                ensure(
                    set.all.len() <= if parent == "PHIAL_HOLSTER" { 2 } else { 1 },
                    "该选项的药水数量不足。",
                )?;
                out.push(Part {
                    parent,
                    target: Target::Potions,
                    set,
                });
            }
            _ => {
                fields(slots, &["cards"])?;
                ensure(
                    matches!(parent, "ARCANE_SCROLL" | "SCROLL_BOXES"),
                    "请用选牌组或变牌查询其他来源。",
                )?;
                let set = self.in_pool(&slots["cards"], "cards")?;
                ensure(
                    set.all.len() <= if parent == "ARCANE_SCROLL" { 1 } else { 3 },
                    "该选项的加牌数量不足。",
                )?;
                out.push(Part {
                    parent,
                    target: Target::Added,
                    set,
                });
            }
        }
        Ok(())
    }
}

impl Compiler<'_> {
    fn ancient(&mut self, n: &Value, act: usize, depth: usize) -> Result<Ancient> {
        ensure(act == 2 || act == 3, "先古选项下钻仅支持第二、三幕。")?;
        let slots = &n["slots"];
        fields(slots, &["value", "identity", "offer", "detail"])?;
        ensure(
            slots.get("value").is_none() || slots.get("identity").is_none(),
            "请勿重复指定先古身份。",
        )?;
        let mut identity = Set::default();
        if let Some(ids) = slots.get("identity").or_else(|| slots.get("value")) {
            identity = self.values(ids)?.resolve(|id| {
                catalog::ANCIENTS[act - 1]
                    .iter()
                    .copied()
                    .find(|x| effects::same_id(id, x))
            })?;
        }
        let options: Vec<_> = catalog::ANCIENTS[act - 1]
            .iter()
            .filter(|k| identity.matches(&[k]))
            .filter_map(|name| {
                effects::ANCIENTS
                    .iter()
                    .copied()
                    .find(|id| effects::same_id(id, name))
            })
            .collect();
        ensure(!options.is_empty(), "指定先古不可能在该幕出现。")?;
        let find = |id: &str| {
            options
                .iter()
                .flat_map(|name| effects::offer_ids(name, act))
                .copied()
                .find(|x| effects::same_id(x, id))
        };
        let mut offer = Set::default();
        if let Some(v) = slots.get("offer") {
            offer = self.values(v)?.resolve(find)?;
        }
        let mut detail = Set::default();
        if let Some(v) = slots.get("detail") {
            detail = self.in_pool(v, "detail")?;
        }
        let mut from = 1;
        let mut to = 3;
        if let Some(p) = n.get("position") {
            fields(p, &["from", "to"])?;
            from = number(p, "from", 1, 1, 3)?;
            to = number(p, "to", 3, from, 3)?;
        }
        let take = if n.get("take").is_some() {
            Some(find(text(n, "take", "")?).ok_or("指定的先古没有这件选项。")?)
        } else {
            None
        };
        ensure(
            !offer.empty() || !detail.empty() || take.is_some(),
            "请至少指定一个先古选项或附属内容。",
        )?;
        ensure(
            offer.all.len() <= to - from + 1
                && options.iter().any(|id| {
                    let pool = effects::offer_ids(id, act);
                    offer.all.iter().all(|x| pool.contains(x))
                        && (offer.any.is_empty() || offer.any.iter().any(|x| pool.contains(x)))
                        && take.is_none_or(|x| pool.contains(&x) && !offer.none.contains(&x))
                }),
            "窗口不足或所选物品无法由同一位先古提供。",
        )?;
        let mut excluded = Vec::new();
        for item in array(n, "excluded")? {
            ensure(options.len() == 1, "指定资格时请先选定一位先古。")?;
            let v = effects::gates(options[0])
                .iter()
                .copied()
                .find(|id| item == id)
                .ok_or("不能排除此候选。")?;
            ensure(
                !excluded.contains(&v) && !offer.all.contains(&v) && take != Some(v),
                "候选资格重复或与必选项冲突。",
            )?;
            excluded.push(v);
        }
        ensure(
            !(excluded.contains(&"ARCHAIC_TOOTH") && excluded.contains(&"TOUCH_OF_OROBAS")),
            "第三栏全部失效尚无观测。",
        )?;
        let mut cape = None;
        let mut g = None;
        for child in array(n, "children")? {
            self.count(depth + 1)?;
            fields(child, &["card", "parent", "slots", "g", "mode", "evidence"])?;
            ensure(
                text(child, "card", "")? == "ancientEffect"
                    && text(child, "parent", "DISTINGUISHED_CAPE")? == "DISTINGUISHED_CAPE"
                    && take == Some("DISTINGUISHED_CAPE")
                    && cape.is_none()
                    && from <= 2
                    && to >= 2,
                "披风需要选择瓦库第二栏的 DISTINGUISHED_CAPE。",
            )?;
            ensure(
                text(child, "mode", "must")? == "must"
                    && text(child, "evidence", "gated")? == "gated",
                "披风结果需要非战斗生成流前提。",
            )?;
            fields(&child["slots"], &["curses"])?;
            let v = self.in_pool(&child["slots"]["curses"], "attachedCurse")?;
            ensure(
                v.all.len() <= 2 && v.all.iter().collect::<BTreeSet<_>>().len() == v.all.len(),
                "披风提供两个互异诅咒。",
            )?;
            cape = Some(v);
            if child.get("g").is_some() {
                g = Some(number(child, "g", 0, 0, effects::MAX_OFFSET)?);
            }
        }
        Ok(Ancient {
            act,
            identity,
            offer,
            detail,
            from,
            to,
            take,
            excluded,
            cape,
            g,
        })
    }
}
