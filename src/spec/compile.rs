use super::{
    Bonus, Expr, Form, Id, Kind, Party, Result, Rule, Version,
    drill::{Check, Set},
    expr,
};
use crate::effects;
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

mod effects_card;

fn ensure(test: bool, reason: &str) -> Result<()> {
    if test { Ok(()) } else { Err(reason.into()) }
}
fn fields(obj: &Value, names: &[&str]) -> Result<()> {
    let data = obj.as_object().ok_or("条件应为对象。")?;
    for key in data.keys() {
        if !names.contains(&key.as_str()) {
            return Err(format!("不支持字段「{key}」。"));
        }
    }
    Ok(())
}
fn text<'a>(obj: &'a Value, key: &str, default: &'a str) -> Result<&'a str> {
    obj.get(key).map_or(Ok(default), |v| {
        v.as_str().ok_or_else(|| format!("{key} 应为文本。"))
    })
}
fn number(obj: &Value, key: &str, default: usize, from: usize, to: usize) -> Result<usize> {
    let n = if let Some(v) = obj.get(key) {
        v.as_u64()
            .and_then(|n| n.try_into().ok())
            .ok_or_else(|| format!("{key} 应为正整数或零。"))?
    } else {
        default
    };
    if (from..=to).contains(&n) {
        Ok(n)
    } else {
        Err(format!("{key} 需为 {from}–{to}。"))
    }
}
fn array<'a>(obj: &'a Value, key: &str) -> Result<&'a [Value]> {
    obj.get(key).map_or(Ok(&[][..]), |v| {
        v.as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| format!("{key} 应为数组。"))
    })
}
fn flag(v: &Value, key: &str) -> Result<bool> {
    v.get(key).map_or(Ok(false), |v| {
        v.as_bool().ok_or_else(|| format!("{key} 应为布尔值。"))
    })
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Values {
    all: Vec<String>,
    any: Vec<String>,
    none: Vec<String>,
    multiset: bool,
}
impl Values {
    fn items(&self) -> impl Iterator<Item = &str> {
        self.all
            .iter()
            .chain(&self.any)
            .chain(&self.none)
            .map(String::as_str)
    }
    fn resolve(&self, lookup: impl Fn(&str) -> Option<Id>) -> Result<Set> {
        let ids = |items: &Vec<String>| {
            items
                .iter()
                .map(|id| lookup(id).ok_or_else(|| format!("这个条件不支持「{id}」。")))
                .collect::<Result<Vec<_>>>()
        };
        let out = Set {
            all: ids(&self.all)?,
            any: ids(&self.any)?,
            none: ids(&self.none)?,
        };
        let mut seen = BTreeSet::new();
        for &id in &out.all {
            ensure(
                seen.insert(id) || self.multiset,
                "重复目标只允许出现在多重集中。",
            )?;
        }
        for &id in out.any.iter().chain(&out.none) {
            ensure(seen.insert(id), "同一项不能在不同结果组中重复出现。")?;
        }
        Ok(out)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Any,
    AtLeast(usize),
    Named(u8),
    Cover(bool),
}
impl Scope {
    fn parse(v: Option<&Value>, size: usize) -> Result<Self> {
        let Some(w) = v else { return Ok(Self::Any) };
        let mode = text(w, "mode", "")?;
        match mode {
            "seat" => {
                fields(w, &["mode", "list"])?;
                let mut mask = 0u8;
                for n in array(w, "list")? {
                    let i = n.as_u64().unwrap_or(0);
                    ensure((1..=size as u64).contains(&i), "指定的席位不存在。")?;
                    ensure(mask & (1 << (i - 1)) == 0, "指定的席位重复。")?;
                    mask |= 1 << (i - 1);
                }
                ensure(mask != 0, "请指定至少一个席位。")?;
                Ok(Self::Named(mask))
            }
            "atLeast" | "same" => {
                fields(w, &["mode", "k"])?;
                Ok(Self::AtLeast(number(
                    w,
                    "k",
                    usize::from(mode == "same"),
                    1,
                    if mode == "same" { 1 } else { size },
                )?))
            }
            "cover" => {
                fields(w, &["mode", "distinct"])?;
                Ok(Self::Cover(flag(w, "distinct")?))
            }
            "all" | "any" => {
                fields(w, &["mode"])?;
                Ok(if mode == "all" {
                    Self::AtLeast(size)
                } else {
                    Self::Any
                })
            }
            _ => Err("未知席位模式。".into()),
        }
    }
    fn wrap(self, path: &str, parts: Vec<Expr>, size: usize) -> Result<Expr> {
        let form = if let Self::Cover(distinct) = self {
            ensure(
                !distinct || parts.len() <= size,
                "需要不同玩家的目标数不能超过队伍人数。",
            )?;
            Form::Cover { distinct, parts }
        } else {
            let (mask, k) = match self {
                Self::AtLeast(k) => (0, k),
                Self::Named(m) => (m, m.count_ones() as usize),
                _ => (0, 1),
            };
            Form::Seats { mask, k, parts }
        };
        Ok(Expr::new(path, form))
    }
}

pub(super) struct Compiler<'a> {
    parties: &'a [Party],
    pub bonus: Vec<Bonus>,
    pub route: Option<std::sync::Arc<crate::map::selector::Criterion>>,
    nodes: usize,
    targets: usize,
}

impl<'a> Compiler<'a> {
    pub fn new(parties: &'a [Party]) -> Self {
        Self {
            parties,
            bonus: vec![],
            route: None,
            nodes: 0,
            targets: 0,
        }
    }
    fn p(&self) -> &'a Party {
        &self.parties[0]
    }
    fn count(&mut self, depth: usize) -> Result<()> {
        self.nodes += 1;
        ensure(
            self.nodes <= 100 && depth <= 10,
            "最多 100 个条件节点，嵌套不超过 10 层。",
        )
    }
    fn values(&mut self, v: &Value) -> Result<Values> {
        let opts: Values =
            serde_json::from_value(v.clone()).map_err(|e| format!("目标列表格式错误。{e}"))?;
        let count = opts.items().count();
        self.targets += count;
        ensure(
            count > 0 && self.targets <= 100,
            "每个条件至少填一项目标，合计最多 100 项。",
        )?;
        let mut known = BTreeSet::new();
        for id in opts.items() {
            ensure(
                !id.is_empty()
                    && id.len() <= 96
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.'),
                "目标 ID 无效。",
            )?;
            let unique = known.insert(id);
            ensure(
                unique
                    || opts.multiset
                        && opts.all.iter().filter(|x| x.as_str() == id).count() > 1
                        && !opts.any.iter().chain(&opts.none).any(|x| x == id),
                "重复目标仅支持必须项的多重集。",
            )?;
        }
        Ok(opts)
    }

    pub fn root(&mut self, node: Value) -> Result<Option<Expr>> {
        self.node(&node, "1", 0, false, true, false)
    }

    fn node(
        &mut self,
        n: &Value,
        path: &str,
        depth: usize,
        bound: bool,
        can_score: bool,
        in_bonus: bool,
    ) -> Result<Option<Expr>> {
        self.count(depth)?;
        let mode = text(n, "mode", "must")?;
        let bonus = mode == "bonus";
        ensure(
            mode == "must" || bonus && can_score,
            "加分条件只能放在顶层或全部满足组中。",
        )?;
        let weight = number(n, "weight", 1, 1, 5)? as u16;
        let size = self.p().players.len();
        let expr = if n.get("op").is_some() {
            fields(n, &["op", "children", "mode", "weight", "seats"])?;
            let op = text(n, "op", "")?;
            let kids = array(n, "children")?;
            ensure(
                !kids.is_empty() && (op != "not" || kids.len() == 1),
                "请检查组合条件数量。",
            )?;
            ensure(
                op == "seats" || n.get("seats").is_none(),
                "仅席位组可以指定 seats。",
            )?;
            ensure(op != "seats" || !bound, "人数分组不能嵌套。")?;
            let mut parts = Vec::new();
            for (i, item) in kids.iter().enumerate() {
                if let Some(e) = self.node(
                    item,
                    &format!("{path}.{}", i + 1),
                    depth + 1,
                    bound || op == "seats",
                    can_score && !bonus && op == "all",
                    bonus || in_bonus,
                )? {
                    parts.push(e);
                }
            }
            if parts.is_empty() && op == "all" {
                return Ok(None);
            }
            match op {
                "all" => Expr::new(path, Form::All(parts)),
                "any" => Expr::new(path, Form::Any(parts)),
                "not" => Expr::new(
                    path,
                    Form::Not(Box::new(parts.pop().ok_or("排除条件不能为空。")?)),
                ),
                "seats" => Scope::parse(n.get("seats"), size)?.wrap(path, parts, size)?,
                _ => return Err("未知条件组合。".into()),
            }
        } else if n["card"] == "path" {
            ensure(
                !bound && self.p().version == Version::Beta115,
                "路线是 v0.115.0 的全队条件。",
            )?;
            ensure(
                self.route.is_none(),
                "请将所有房间目标放在同一路线卡中，避免不同岔路分别满足。",
            )?;
            let rule = std::sync::Arc::new(crate::map::selector::Criterion::parse(n, self.p())?);
            if can_score && !bonus && !in_bonus {
                rule.feasible(self.p())?;
            }
            self.route = Some(rule.clone());
            Expr::new(path, Form::Route(rule))
        } else {
            let scope = Scope::parse(n.get("who"), size)?;
            ensure(!bound || scope == Scope::Any, "人数组内不能另行指定席位。")?;
            let card = text(n, "card", "")?;
            let advanced = match card {
                "neow" => n.get("children").is_some() || n.get("take").is_some(),
                "ancient" => {
                    n.get("take").is_some()
                        || n.get("children").is_some()
                        || n.get("excluded").is_some()
                        || n["slots"].get("offer").is_some()
                        || n["slots"].get("detail").is_some()
                }
                "eventOutcome" | "eventOrder" => true,
                _ => false,
            };
            if advanced && self.p().version == Version::Beta115 {
                let effect = self.effect(n, depth, in_bonus || bonus)?;
                let shared = matches!(effect, Check::Order { .. });
                ensure(
                    !shared || (!bound && scope == Scope::Any),
                    "事件相对顺序属于全队。",
                )?;
                let child = Expr::new(path, Form::Advanced(Box::new(effect)));
                if bound || shared {
                    child
                } else {
                    ensure(
                        !matches!(scope, Scope::Cover(_)),
                        "下钻条件必须由同一席位达成。",
                    )?;
                    scope.wrap(path, vec![child], size)?
                }
            } else {
                self.classic(n, path, scope, bound, depth)?
            }
        };
        if bonus {
            self.bonus.push(Bonus { expr, weight });
            Ok(None)
        } else {
            Ok(Some(expr))
        }
    }

    fn classic(
        &mut self,
        n: &Value,
        path: &str,
        scope: Scope,
        bound: bool,
        depth: usize,
    ) -> Result<Expr> {
        fields(
            n,
            &[
                "card", "kind", "who", "mode", "weight", "act", "tier", "slots", "position",
                "evidence", "children",
            ],
        )?;
        let card = text(n, "card", "")?;
        let default_kind = match card {
            "neow" => "opening",
            "relicBag" => "relic",
            "event" if n["position"]["basis"] != "raw" => "eventstatic",
            c => c,
        };
        let kind: Kind =
            serde_json::from_value(Value::String(text(n, "kind", default_kind)?.to_string()))
                .map_err(|_| "该条件需要新版引擎或 v0.115.0。")?;
        use Kind::*;
        let expected = match kind {
            Opening => "neow",
            Capsule => "capsule",
            Card | Potion | Gold => "combat",
            ShopCard | ShopRelic | ShopPotion | Shop => "shop",
            Relic => "relicBag",
            Event | EventStatic => "event",
            Ancient => "ancient",
            Boss => "boss",
            Chest => "chest",
            Map => "map",
            Elite => "elite",
            Enemy => "enemy",
            _ => return Err("请使用 op 表达组合。".into()),
        };
        ensure(card == expected, "条件卡和类型不匹配。")?;
        let evidence = if kind == EventStatic {
            "gated"
        } else {
            "exact"
        };
        ensure(
            text(n, "evidence", evidence)? == evidence,
            "条件证据等级不匹配。",
        )?;
        let act = number(n, "act", 1, 1, 3)?;
        ensure(
            act == 1
                || matches!(
                    kind,
                    Event | EventStatic | Ancient | Chest | Boss | Elite | Enemy
                ),
            "这个条件仅用于开局或第一幕。",
        )?;
        let mut base = expr::leaf(kind, "");
        base.act = act;
        let personal = base.personal();
        ensure(
            personal || !bound && scope == Scope::Any,
            "全队条件不能绑定单个席位。",
        )?;
        if let Some(pos) = n.get("position") {
            fields(pos, &["from", "to", "basis"])?;
            base.from = number(pos, "from", 1, 1, 10000)?;
            base.to = number(pos, "to", base.from, base.from, 10000)?;
            let basis = match kind {
                Event => "raw",
                EventStatic => "effective",
                _ => "",
            };
            ensure(
                text(pos, "basis", basis)? == basis,
                "位置口径与条件类型不匹配。",
            )?;
        }
        if let Some(tier) = n.get("tier") {
            ensure(kind == Relic, "只有遗物袋使用 tier。")?;
            base.tier = tier.as_str().ok_or("遗物档位无效。")?.to_owned();
        }
        let name = match kind {
            Opening => "option",
            Ancient => "identity",
            Capsule => "relics",
            _ => "value",
        };
        let key = if n["slots"].get("value").is_some() {
            "value"
        } else {
            name
        };
        fields(&n["slots"], &[key, "price"])?;
        if let Some(price) = n["slots"].get("price") {
            fields(price, &["max", "sale"])?;
            ensure(
                matches!(kind, ShopCard | ShopPotion | ShopRelic),
                "价格仅支持首店商品。",
            )?;
            if price.get("max").is_some() {
                base.max_price = Some(number(price, "max", 1, 1, 999)? as u16);
            }
            base.on_sale = flag(price, "sale")?;
        }
        let values = self.values(&n["slots"][key])?;
        ensure(!values.multiset, "普通目标请勿使用多重集。")?;
        let plain = |v: &str| {
            Expr::new(
                path,
                Form::Classic(Rule {
                    value: v.to_owned(),
                    ..base.clone()
                }),
            )
        };
        let mut parts = values.all.iter().map(|v| plain(v)).collect::<Vec<_>>();
        if !values.any.is_empty() {
            parts.push(Expr::new(
                path,
                Form::Any(values.any.iter().map(|v| plain(v)).collect()),
            ));
        }
        let mut exclude = Vec::new();
        for id in &values.none {
            exclude.push(Expr::new(path, Form::Not(Box::new(plain(id)))));
        }
        let check = |value: &str| {
            Rule {
                value: value.to_owned(),
                ..base.clone()
            }
            .check(self.p(), false, false, 0, &mut 0)
        };
        for value in values.items() {
            check(value)?;
        }
        if let Some(kids) = n.get("children") {
            let items = kids.as_array().ok_or("下钻项应为数组。")?;
            ensure(
                kind == Opening
                    && values.all.len() == 1
                    && matches!(values.all[0].as_str(), "small_capsule" | "large_capsule")
                    && items.len() == 1
                    && items[0]["card"] == "capsule"
                    && self.p().version.detailed_rewards()
                    && !matches!(scope, Scope::Cover(_)),
                "该版本只支持扭蛋遗物下钻。",
            )?;
            parts.push(
                self.node(&items[0], path, depth + 1, true, false, false)?
                    .ok_or("缺少扭蛋内容。")?,
            );
        }
        if matches!(scope, Scope::Cover(_)) {
            if !parts.is_empty() {
                exclude.push(scope.wrap(path, parts, self.p().players.len())?);
            }
            return Ok(Expr::new(path, Form::All(exclude)));
        }
        parts.extend(exclude);
        if personal && !bound {
            return scope.wrap(path, parts, self.p().players.len());
        }
        if parts.len() == 1 {
            Ok(parts.remove(0))
        } else {
            Ok(Expr::new(path, Form::All(parts)))
        }
    }
}
