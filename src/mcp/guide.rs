//! Report the witnesses of this exact query. Only a verified path witness
//! establishes a sequence of map coordinates.
use super::name;
use crate::{
    catalog::{EventRule, Party, Version},
    engine::Run,
    merchant::Section,
    query::{Kind, Rule},
    search::Inspection,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Guide {
    party: Option<Party>,
    spec: Option<Value>,
    seed: String,
    filter: Option<Rule>,
}

#[derive(Default)]
struct Evidence<'a> {
    hits: Vec<(&'a Rule, Option<usize>)>,
    exclusions: Vec<String>,
    alternatives: bool,
}

fn description(n: &Rule) -> String {
    use Kind::*;
    let inner = |sep: &str| {
        n.children
            .iter()
            .map(description)
            .collect::<Vec<_>>()
            .join(sep)
    };
    match n.kind {
        Not => format!("排除（{}）", inner("")),
        All => format!("同时满足（{}）", inner("、")),
        Any => format!("任一满足（{}）", inner("、")),
        Players => format!("至少 {} 人各自满足（{}）", n.min, inner("、")),
        _ => {
            let scope = if n.personal() {
                match n.who {
                    -1 => "全员".into(),
                    0 => "".into(),
                    i => format!("P{i} "),
                }
            } else {
                format!("第 {} 幕 ", n.act)
            };
            let label = match n.kind {
                ShopCard => "首店卡牌",
                ShopPotion => "首店药水",
                ShopRelic => "首店遗物",
                Shop => "商店第三栏",
                Opening => "开局",
                Capsule => "扭蛋",
                Relic => "遗物袋",
                Event => "原始事件",
                EventStatic => "有效事件",
                Enemy => "普通战",
                Elite => "精英",
                Boss => "首领",
                Map => "区域",
                Chest => "宝箱",
                Ancient => "先古",
                Gold => "金币",
                Card => "战斗卡牌",
                Potion => "战斗药水",
                _ => unreachable!(),
            };
            let mut s = format!("{scope}{label}「{}」", name(&n.value));
            if matches!(
                n.kind,
                ShopCard
                    | ShopPotion
                    | ShopRelic
                    | Shop
                    | Card
                    | Gold
                    | Potion
                    | Event
                    | EventStatic
                    | Enemy
                    | Elite
                    | Relic
            ) {
                s += &format!("（{}–{}）", n.from, n.to);
            }
            if n.on_sale {
                s += "打折";
            }
            if let Some(price) = n.max_price {
                s += &format!("不超过 {price} 金");
            }
            s
        }
    }
}

impl<'a> Evidence<'a> {
    fn visit(&mut self, n: &'a Rule, run: &Run<'_>, bound: Option<usize>) {
        use Kind::*;
        if !n.eval(run, bound) {
            return;
        }
        match n.kind {
            Not if n.children[0].kind == Not => self.visit(&n.children[0].children[0], run, bound),
            Not => {
                let seat = bound.map(|i| format!("P{} · ", i + 1)).unwrap_or_default();
                self.exclusions
                    .push(format!("{seat}{}", description(&n.children[0])));
            }
            All | Any => {
                self.alternatives |= n.kind == Any;
                for child in &n.children {
                    self.visit(child, run, bound);
                }
            }
            Players => {
                for i in n.matching_seats(run) {
                    for child in &n.children {
                        self.visit(child, run, Some(i));
                    }
                }
            }
            _ if n.personal() => {
                for i in 0..run.party.players.len() {
                    if bound.is_none_or(|b| b == i)
                        && (n.who <= 0 || n.who as usize == i + 1)
                        && n.eval(run, Some(i))
                    {
                        self.hits.push((n, Some(i)));
                    }
                }
            }
            _ => self.hits.push((n, None)),
        }
    }
}

// Section 0 is setup and opening. Sections 1–3 are acts. Section 4 is
// reserved for orderings that span acts. Equal keys keep insertion order.
#[derive(Default)]
struct Steps(Vec<(usize, usize, Value)>);
impl Steps {
    fn add(&mut self, section: usize, order: usize, mut step: Value) {
        step["section"] = json!(section);
        self.0.push((section, order, step));
    }
    fn note(&mut self, section: usize, order: usize, s: &str) {
        self.add(section, order, json!({"kind":"note","text":s}));
    }
    fn finish(mut self, run: &Run<'_>, mut text: String) -> (Vec<Value>, String) {
        self.0.sort_by_key(|&(section, order, _)| (section, order));
        let mut current = None;
        let mut steps = Vec::new();
        let mut seen = BTreeSet::new();
        for (section, _, s) in self.0 {
            if current != Some(section) {
                current = Some(section);
                let label = match section {
                    0 => "开局前核对".into(),
                    4 => "跨幕顺序".into(),
                    a => format!("第 {a} 幕 · {}", name(run.act(a).map)),
                };
                text += &format!("\n\n【{label}】");
            }
            let line = s["text"].as_str().expect("route step text");
            if !seen.insert((section, line.to_owned())) {
                continue;
            }
            text += "\n· ";
            text += line;
            steps.push(s);
        }
        (steps, text)
    }
}

fn event_note(rule: &EventRule) -> String {
    let mut parts = Vec::new();
    if !rule.acts.is_empty() {
        parts.push(format!(
            "仅第 {} 幕",
            rule.acts
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join("、")
        ));
    }
    if rule.solo {
        parts.push("仅单人".into());
    }
    if !rule.blocked_by.is_empty() {
        parts.push(format!("先古为{}时跳过", name(&rule.blocked_by)));
    }
    if !rule.note.is_empty() {
        parts.push(rule.note.clone());
    }
    parts.join(" · ")
}

fn events(run: &Run<'_>, act: usize, targets: &BTreeSet<&str>, steps: &mut Steps) {
    if targets.is_empty() {
        return;
    }
    let data = run.party.version.data();
    let known = !data.event_rules.is_empty();
    let multi = run.party.multi();
    let ancient = (act == 3).then(|| run.act(3).ancient);
    steps.note(
        act,
        300,
        "问号房也可能开出战斗或商店。候选位置不等于问号房次序，进房时不满足的事件会被跳过。",
    );
    if known && multi {
        steps.note(
            act,
            300,
            "标有全员或每人的条件须全员同时满足，任一队友不达标就会跳过。",
        );
    }
    if !known {
        steps.note(act, 300, "本版本仅提供原始事件队列，尚未核验进房门槛。");
    }
    let mut rank = 0;
    let mut prior: Vec<Value> = Vec::new();
    let mut early_gold = false;
    for (j, &id) in run.events(act).iter().enumerate() {
        let raw = j + 1;
        let eligible = data.event_allowed(id, act, multi, ancient);
        let rule = data.event_rules.get(id);
        if eligible {
            rank += 1;
        }
        let note = rule.map(|r| r.note.as_str()).unwrap_or_default();
        if act == 1
            && known
            && eligible
            && rank <= 5
            && note.contains("至少 1")
            && note.contains(" 金")
        {
            early_gold = true;
        }
        if targets.contains(id) {
            let mut line = format!("事件「{}」 · ", name(id));
            if known {
                if eligible {
                    line += &format!("有效第 {rank} 位 · ");
                } else {
                    line += "本局会跳过，仅命中原始队列 · ";
                }
            }
            line += &format!("原始第 {raw} 位");
            if let Some(rule) = rule {
                line += &format!(" · {}", event_note(rule));
            }
            let mut step = json!({"kind":"event","value":id,"raw":raw,"rank":(known && eligible).then_some(rank),
                "blocked":known.then_some(!eligible),"condition":rule,"text":line});
            if eligible && known && !prior.is_empty() {
                let list = prior
                    .iter()
                    .filter_map(|s| s["label"].as_str())
                    .collect::<Vec<_>>()
                    .join("、");
                step["text"] = json!(format!(
                    "{line}。前序有{list}，未满足时会跳过，目标可能提前出现。"
                ));
                step["prior"] = json!(prior);
            }
            if eligible && early_gold {
                steps.note(act,400,"标准开局默认 99 金。若没有额外收入，首战前直接进问号房会跳过需要至少 100 金的事件。");
            }
            steps.add(act, 301 + raw, step);
        }
        if known && eligible && !note.is_empty() {
            prior.push(json!({"raw":raw,"rank":rank,"value":id,"note":note,
                "label":format!("「{}」（{note}）",name(id))}));
        }
    }
}

/// Conservative one-item estimate. It is never used to filter a seed.
fn wallet(run: &Run<'_>, i: usize, after: usize) -> Option<(u16, u16)> {
    let start = match (run.party.version, run.party.pick(i)) {
        (Version::Beta115, "silken_tress") => 0,
        (Version::Beta115, "golden_pearl") => 249,
        (Version::Beta115, "cursed_pearl") => 432,
        (_, "silken_tress" | "golden_pearl" | "cursed_pearl" | "neows_bones") => return None,
        _ => 99,
    };
    let earned = run.fights(i)[..after]
        .iter()
        .map(|b| b.gold.map(u16::from))
        .sum::<Option<u16>>()?;
    Some((start, earned))
}

fn personal(run: &Run<'_>, n: &Rule, i: usize, steps: &mut Steps) {
    use Kind::*;
    let who = i + 1;
    let value = n.value.as_str();
    let label = name(value);
    let actor = format!("P{who}");
    let mut step = json!({"kind":n.kind,"value":value,"who":who});
    let (section, order, text) = match n.kind {
        Opening => {
            let picked = run.party.pick(i) == value;
            step["picked"] = json!(picked);
            (
                0,
                20 + i,
                format!(
                    "{actor} 开局{}「{label}」",
                    if picked { "领取" } else { "可选" }
                ),
            )
        }
        Capsule => {
            let picked = matches!(run.party.pick(i), "large_capsule" | "small_capsule");
            step["picked"] = json!(picked);
            (
                0,
                30 + i,
                format!(
                    "{actor} 扭蛋{}「{label}」。领取会改变奖励和遗物袋顺序。",
                    if picked { "开出" } else { "预览可开出" }
                ),
            )
        }
        Card | Gold | Potion => {
            let fights = run.fights(i);
            let pos = (n.from..=n.to)
                .find(|&j| n.battle_matches(&fights[j - 1]))
                .expect("verified reward");
            let b = &fights[pos - 1];
            let prize = match n.kind {
                Gold => format!("获得 {value} 金"),
                Card if !b.cards.contains(&value) => format!("转经轮额外一组可选「{label}」"),
                Card => format!("可选「{label}」"),
                _ if !b.potion => "不掉药水".into(),
                _ => b
                    .potion_id
                    .map(|p| format!("掉落「{}」", name(p)))
                    .unwrap_or_else(|| "掉落药水".into()),
            };
            step["position"] = json!(pos);
            (1, pos * 10, format!("{actor} 第 {pos} 场普通战 · {prize}"))
        }
        ShopCard | ShopRelic | ShopPotion => {
            let (section, category) = match n.kind {
                ShopCard => (Section::Cards, "卡牌"),
                ShopRelic => (Section::Relics, "遗物"),
                _ => (Section::Potions, "药水"),
            };
            let items = run.shelf(i, section);
            let pos = (n.from..=n.to)
                .find(|&j| n.item_matches(&items[j - 1]))
                .expect("verified merchant slot");
            let item = items[pos - 1];
            let after = run.party.shop_after.unwrap_or(1) as usize;
            let discount = if item.sale { "打折 " } else { "" };
            step["position"] = json!(pos);
            step["cost"] = json!(item.cost);
            step["sale"] = json!(item.sale);
            step["after"] = json!(after);
            let mut estimate = String::new();
            if let Some((start, earned)) = wallet(run, i, after) {
                let balance = start + earned;
                let shortfall = item.cost.saturating_sub(balance);
                step["estimated_gold"] = json!(balance);
                step["shortfall"] = json!(shortfall);
                estimate = format!("。开局 {start} 金 + 普通战 {earned} 金，预计有 {balance} 金。");
                if shortfall == 0 {
                    estimate += "单买这件够用。";
                } else {
                    estimate += &format!("单买还差 {shortfall} 金。");
                }
            }
            (
                1,
                10 * after + 6,
                format!(
                    "{actor} 首店{category}第 {pos} 栏 · 「{label}」 {discount}{} 金{estimate}",
                    item.cost
                ),
            )
        }
        Shop | Relic => {
            let bag = if n.kind == Shop {
                run.shop_order(i, n.to)
            } else {
                &run.bags(i)[n.tier.as_str()]
            };
            let pos = (n.from..=n.to)
                .find(|&j| bag[j - 1] == value)
                .expect("verified bag index");
            step["position"] = json!(pos);
            if n.kind == Shop {
                (
                    4,
                    pos,
                    format!("{actor} 第 {pos} 家商店 · 遗物第 3 栏「{label}」"),
                )
            } else {
                step["tier"] = json!(n.tier);
                let tier = match n.tier.as_str() {
                    "Common" => "普通",
                    "Uncommon" => "罕见",
                    _ => "稀有",
                };
                (
                    4,
                    100 + pos,
                    format!("{actor} 初始{tier}遗物袋第 {pos} 位 · 「{label}」"),
                )
            }
        }
        _ => unreachable!("personal rule"),
    };
    step["text"] = json!(text);
    steps.add(section, order, step);
}

impl Guide {
    pub(super) fn run(self) -> Result<Value, String> {
        use Kind::*;
        let (base, filter, program) = match (self.party, self.filter, self.spec) {
            (Some(p), f, None) => (p, f, None),
            (None, None, Some(raw)) => {
                let (p, _, s) = crate::spec::Program::compile(raw)?;
                (p, None, Some(s))
            }
            _ => return Err("路线需要 spec 或 party，不能混用两种格式。".into()),
        };
        let inspection = Inspection {
            party: base,
            seed: self.seed,
        };
        let code = inspection.normalized_seed(false)?;
        let choice = program.as_ref().and_then(|s| s.best(&code, true));
        if let Some(e) = program.as_ref().and_then(|s| s.route_error()) {
            return Err(e.into());
        }
        let party = match (&program, &choice) {
            (Some(s), Some(m)) => s.party(m.index),
            _ => &inspection.party,
        };
        if program.is_none()
            && let Some(filter) = &filter
        {
            filter.validate(party)?;
        }
        let run = Run::new(&code, party);
        if !run.can_pick() {
            return Err("本局未提供指定的开局选项。请清除领取设置后再分析。".into());
        }
        let matched = if program.is_some() {
            Some(choice.is_some())
        } else {
            filter.as_ref().map(|n| n.matches(&run))
        };
        let mut evidence = Evidence::default();
        // A v1 projection can omit witnesses, especially when the winning
        // pick scenario was not the first. Use the actual assignment.
        let mut classic = Vec::new();
        let mut additions = vec![];
        if let Some(m) = &choice {
            evidence.alternatives = m.explain["alternatives"] == true;
            for item in m.explain["classic"].as_array().into_iter().flatten() {
                let rule: Rule = serde_json::from_value(item["rule"].clone())
                    .map_err(|_| "无法复核命中的条件。")?;
                let path = item["path"].as_str().unwrap_or("");
                let excluded = item["excluded"] == true;
                if is_bonus(&m.explain, path) {
                    let action = if excluded { "排除" } else { "" };
                    additions.push(format!("可选加分 · {action}{}", description(&rule)));
                } else if excluded {
                    evidence.exclusions.push(description(&rule));
                } else {
                    classic.push(rule);
                }
            }
            for rule in &classic {
                evidence.visit(rule, &run, None);
            }
        } else if matched == Some(true)
            && let Some(filter) = &filter
        {
            evidence.visit(filter, &run, None);
        }
        let release = party.version.release();
        let version = serde_json::to_value(party.version).expect("game version");
        let seats = party
            .players
            .iter()
            .enumerate()
            .map(|(i, h)| {
                let unlocks = party
                    .card_unlocks
                    .get(i)
                    .map(|n| format!("（解锁 {n} 组）"))
                    .unwrap_or_default();
                format!("P{} {}{unlocks}", i + 1, name(h))
            })
            .collect::<Vec<_>>()
            .join(" / ");
        let header = format!(
            "{code} · v{} {} · 进阶 {}\n{seats}\n按普通战、进店次数和事件顺序分别核对。仅在命中连通路线时列出地图列号。具体事件仍需核对进房条件。",
            version.as_str().unwrap(),
            release.label,
            party.ascension
        );
        let mut steps = Steps::default();
        steps.note(
            0,
            0,
            "按上方席位顺序进房，其余内容按全解锁、全地图已发现计算。",
        );
        match matched {
            None => steps.note(0, 1, "未提供筛选条件，仅列本局概况。"),
            Some(false) => steps.note(0, 1, "这颗种子未满足整组条件，仅列本局概况。"),
            Some(true) => {}
        }
        if evidence.alternatives {
            steps.note(0, 2, "已列出备选组中命中的分支，同一备选组满足一项即可。");
        }
        for exclusion in evidence.exclusions {
            steps.note(0, 3, &format!("排除 · {exclusion}"));
        }
        for line in additions {
            steps.note(0, 5, &line);
        }
        for i in 0..party.players.len() {
            let pick = party.pick(i);
            let offer = run.offer(i);
            let choices = offer.map(name).join("、");
            let mut line = format!("P{} 涅奥选项 · {choices}", i + 1);
            if pick.is_empty() {
                line += "。未指定领取，按未消耗开局奖励次数计算。";
            } else {
                line += &format!("。按领取「{}」计算。", name(pick));
                if matches!(pick, "small_capsule" | "large_capsule") && !run.capsule(i).is_empty() {
                    line += &format!(
                        "开出{}，会消耗遗物袋。",
                        run.capsule(i)
                            .iter()
                            .map(|s| name(s))
                            .collect::<Vec<_>>()
                            .join("、")
                    );
                }
            }
            steps.add(
                0,
                10 + i,
                json!({"kind":"offer","who":i+1,"offer":offer,"pick":pick,"text":line}),
            );
        }
        steps.note(
            0,
            40,
            "可选只表示出现。换选项或实际领取扭蛋、卷轴等会影响奖励，请指定领取后重新核对。",
        );
        let mut event_targets: [BTreeSet<&str>; 3] = std::array::from_fn(|_| BTreeSet::new());
        if let Some(m) = &choice {
            steps.note(
                0,
                4,
                &format!("领取方案 {} · 本次加分 {}", m.index + 1, m.score),
            );
            include_draws(&m.explain, &mut steps, &mut event_targets);
            if let Some(req) = m.route() {
                let walk = req.steps(&code, party)?;
                let path = m.explain["witnesses"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|w| w["result"]["kind"] == "path")
                    .and_then(|w| w["path"].as_str())
                    .unwrap_or("");
                let bonus = is_bonus(&m.explain, path);
                for (i, columns) in req.path.iter().enumerate() {
                    let segment: Vec<_> = walk
                        .iter()
                        .filter(|s| usize::from(s.act) == i + 1)
                        .collect();
                    let label = if bonus {
                        "可选加分路线"
                    } else {
                        "命中路线"
                    };
                    let line = segment
                        .iter()
                        .map(|s| {
                            let kind = if s.point == crate::map::Room::Unknown {
                                format!("问号→{}", s.room.label())
                            } else {
                                s.point.label().into()
                            };
                            format!("F{} 列{} {kind}", s.af, s.col)
                        })
                        .collect::<Vec<_>>()
                        .join("，");
                    steps.add(
                        i + 1,
                        1,
                        json!({"kind":"path","columns":columns,"rooms":segment,"bonus":bonus,
                        "text":format!("{label} {columns} · {line}")}),
                    );
                }
            }
        }
        let mut first_shop = false;
        let mut fights = false;
        for (n, seat) in evidence.hits {
            if let Some(i) = seat {
                first_shop |= matches!(n.kind, ShopRelic | ShopCard | ShopPotion);
                fights |= matches!(n.kind, Card | Gold | Potion);
                if n.kind == Shop {
                    steps.note(
                        4,
                        0,
                        "按实际进店次数计数，问号房开的商店也算。留足金币，避免提前获取目标遗物。",
                    );
                }
                if n.kind == Relic {
                    steps.note(
                        4,
                        100,
                        "遗物袋按初始顺序列出。额外领取、扭蛋等会影响顺序，不能据此确定具体房间。",
                    );
                }
                personal(&run, n, i, &mut steps);
                continue;
            }
            let a = n.act;
            let act = run.act(a);
            let id = n.value.as_str();
            match n.kind {
                Event|EventStatic=>{event_targets[a-1].insert(id);}
                Enemy|Elite=>{
                    let (items,label)=if n.kind==Enemy {(&act.enemies,"普通战")}else{(&act.elites,"精英战")};
                    let pos=(n.from..=n.to).find(|&j|items.get(j-1)==Some(&id)).expect("verified encounter");
                    steps.add(a,if n.kind==Enemy{10*pos-1}else{200+pos},json!({"kind":n.kind,"position":pos,
                        "value":id,"text":format!("第 {pos} 场{label} · 「{}」",name(id))}));
                }
                Chest=>steps.add(a,500,json!({"kind":"chest","value":id,
                    "text":format!("标准宝箱候选含「{}」。避免提前领取目标或额外消耗遗物袋。多人投票和最终归属未模拟。",name(id))})),
                _=>{} // Maps, Ancients and bosses are included for every act.
            }
        }
        if first_shop || fights {
            steps.note(
                1,
                1,
                "按实际普通战场次计数，包含问号房开的普通战。期间避免插入精英战或额外奖励。",
            );
        }
        if first_shop {
            let after = party.shop_after.unwrap_or(1) as usize;
            let when = if after > 0 {
                format!("连续完成 {after} 场普通战后进入首店。")
            } else {
                "按 0 场普通战的库存计算，地图未必能直接进店。".into()
            };
            steps.note(1,10*after+5,&format!("{when}问号房开的商店也算。进店前留足金币，避免提前获得目标或消耗遗物袋。按单件估算，未指定领取时按 99 金起算。未计其他收支、遗物额外效果、额外折扣和补货。"));
        }
        for (index, targets) in event_targets.iter().enumerate() {
            let a = index + 1;
            let act = run.act(a);
            steps.add(
                a,
                0,
                json!({"kind":"ancient","value":act.ancient,"map":act.map,
                "text":format!("先古 · {}",name(act.ancient))}),
            );
            events(&run, a, targets, &mut steps);
            let bosses = act
                .bosses
                .iter()
                .map(|s| name(s))
                .collect::<Vec<_>>()
                .join(" → ");
            steps.add(
                a,
                600,
                json!({"kind":"boss","values":act.bosses,"text":format!("首领 · {bosses}")}),
            );
        }
        let (items, text) = steps.finish(&run, header);
        let mut result = json!({"seed":code,"version":version,"party":party,"matches":matched,"steps":items,"text":text});
        if let Some(m) = choice {
            m.annotate(&mut result, false);
        }
        Ok(result)
    }
}

fn is_bonus(explanation: &Value, path: &str) -> bool {
    explanation["bonusHits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|b| b == path || path.strip_prefix(b).is_some_and(|s| s.starts_with('.')))
}

fn include_draws<'a>(
    explanation: &'a Value,
    steps: &mut Steps,
    targets: &mut [BTreeSet<&'a str>; 3],
) {
    let label = |v: &Value| name(v.as_str().unwrap_or("")).to_string();
    let labels = |v: &Value| {
        v.as_array()
            .into_iter()
            .flatten()
            .map(label)
            .collect::<Vec<_>>()
            .join("、")
    };
    for entry in explanation["witnesses"].as_array().into_iter().flatten() {
        let x = &entry["result"];
        let path = entry["path"].as_str().unwrap_or("");
        let bonus = is_bonus(explanation, path);
        let act = x["act"].as_u64().unwrap_or(0) as usize;
        let mut parts = Vec::new();
        if bonus {
            parts.push("可选加分".into());
        }
        if let Some(i) = entry["seat"].as_u64() {
            parts.push(format!("P{i}"));
        }
        match x["kind"].as_str().unwrap_or("") {
            "path" => {
                let req = &x["request"];
                parts.push(format!(
                    "从先古开始按列 0–6 行走，总层 {}–{}，各幕路径 {}",
                    x["from"],
                    x["to"],
                    req["path"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" / ")
                ));
                if req["golden"] == true {
                    parts.push("第二幕按黄金罗盘计算".into())
                }
                if let Some(n) = req["juzu_from"].as_u64() {
                    parts.push(format!("从总层 {n} 开始持有佛珠手链"))
                }
                if let Some(n) = x["first_shop_after"].as_u64() {
                    parts.push(format!("连续完成 {n} 场普通战后直接进入首店"))
                }
                parts.push("问号房落到事件不保证具体事件".into());
            }
            "opening" => {
                let opening = &x["opening"];
                parts.push(format!("预览 {}", label(&opening["root"])));
                for step in opening["steps"].as_array().into_iter().flatten() {
                    let mut line = vec![label(&step["id"])];
                    for k in ["relics", "potions"] {
                        if let Some(items) = step.get(k) {
                            line.push(labels(items));
                        }
                    }
                    for group in step["groups"].as_array().into_iter().flatten() {
                        line.push(format!("可选 {}", labels(&group["cards"])));
                    }
                    for pair in step["transforms"].as_array().into_iter().flatten() {
                        line.push(format!("{} → {}", label(&pair[0]), label(&pair[1])));
                    }
                    if let Some(changes) = step["changes"].as_array() {
                        line.extend(
                            changes
                                .iter()
                                .filter_map(Value::as_str)
                                .map(|s| format!("{}{}", &s[..1], name(&s[1..]))),
                        );
                    }
                    parts.push(line.join(" / "));
                }
                if !labels(&opening["curses"]).is_empty() {
                    parts.push(format!(
                        "末尾附带 {}，结算后留下 {}",
                        labels(&opening["curses"]),
                        labels(&x["final_curses"])
                    ));
                }
            }
            "ancient" => {
                parts.push(format!(
                    "{} · {}",
                    label(&x["offer"]["ancient"]),
                    labels(&x["offer"]["options"])
                ));
                if !x["cape"].is_null() {
                    parts.push(format!("披风双诅咒 {}", labels(&x["cape"]["curses"])));
                }
            }
            "outcome" | "eventorder" => {
                for point in [x, &x["a"], &x["b"]] {
                    if let Some(id) = point["event"].as_str() {
                        if !bonus {
                            targets[act - 1].insert(id);
                        }
                        parts.push(format!("{}（原始第 {} 位）", name(id), point["raw"]));
                    }
                }
                if let Some(b) = x["branch"].as_str() {
                    for pair in x["transforms"].as_array().into_iter().flatten() {
                        parts.push(format!("{} → {}", label(&pair[0]), label(&pair[1])));
                    }
                    parts.push(format!("选择 {b} · {}", labels(&x["items"])));
                }
            }
            _ => continue,
        }
        for gate in explanation["gated"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|g| g["path"] == path && g["seat"] == entry["seat"])
        {
            parts.extend(
                gate["requires"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned),
            );
        }
        steps.add(
            act,
            if act == 0 { 30 } else { 2 },
            json!({"kind":"effect","path":path,"bonus":bonus,"text":parts.join(" · ")}),
        );
    }
}
