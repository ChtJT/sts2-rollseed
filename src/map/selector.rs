//! A route condition always means "one connected walk exists". Preserve
//! exact odds and the previous actual room when merging equivalent prefixes.
use super::{ActMap, Room, RouteRequest, Step, route::Walk};
use crate::{catalog::Party, rng::hash};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_VISITS: usize = 100_000;
#[derive(Debug)]
pub(crate) enum Outcome {
    No,
    Found,
    Verified(RouteRequest),
}
pub(crate) const TOO_COMPLEX: &str =
    "单颗种子的路线分支过多，已保留上次确认的断点。请缩短楼层范围或指定部分路线。";

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Window {
    basis: Option<String>,
    from: Option<u8>,
    to: Option<u8>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Range {
    min: Option<u8>,
    max: Option<u8>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Resolution {
    resolve: Room,
    min: Option<u8>,
}
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Filter {
    act: Option<u8>,
    floor: Window,
    counts: BTreeMap<String, Range>,
    unknown: Option<Resolution>,
    order: Vec<Room>,
    golden: bool,
    juzu_from: Option<u8>,
    prefix: Vec<String>,
    first_shop_after: Option<u8>,
}

#[derive(Debug)]
struct Counter {
    kind: Room,
    min: u8,
    max: u8,
    from_unknown: bool,
}

#[derive(Debug)]
pub(crate) struct Criterion {
    start: u8,
    end: u8,
    last_act: u8,
    counters: Vec<Counter>,
    order: Vec<Room>,
    first_shop: Option<u8>,
    flags: RouteRequest,
    // Floors in completed acts before an entirely later window. There
    // can be no combat or room constraints in those earlier acts.
    prior: u8,
    draws: Option<(Room, u8, bool)>,
    exhausted: AtomicBool,
}

pub(super) fn lengths(p: &Party, golden: bool) -> [u8; 3] {
    // Ancient and Boss both count toward act and total floors.
    let m = u8::from(p.multi());
    [
        17 - m,
        if golden { 18 - m } else { 16 - m },
        15 - m + u8::from(p.ascension == 10),
    ]
}

fn parse_room(s: &str) -> Result<Room, String> {
    match s {
        "monster" => Ok(Room::Monster),
        "elite" => Ok(Room::Elite),
        "shop" => Ok(Room::Shop),
        "event" => Ok(Room::Event),
        "unknown" => Ok(Room::Unknown),
        "treasure" => Ok(Room::Treasure),
        "rest" => Ok(Room::RestSite),
        "boss" => Ok(Room::Boss),
        "ancient" => Ok(Room::Ancient),
        _ => Err(format!("未知路线房型「{s}」。")),
    }
}

impl Criterion {
    pub(crate) fn parse(raw: &Value, p: &Party) -> Result<Self, String> {
        let mut data = raw.clone();
        let obj = data.as_object_mut().ok_or("请提供路线设置。")?;
        for label in ["card", "mode", "weight"] {
            obj.remove(label);
        }
        let cfg: Filter = serde_json::from_value(data).map_err(|e| format!("路线格式无效。{e}"))?;
        let flags = RouteRequest {
            path: cfg.prefix,
            golden: cfg.golden,
            juzu_from: cfg.juzu_from,
        };
        flags.validate()?;
        let lens = lengths(p, cfg.golden);
        let all = lens.iter().sum::<u8>();
        if cfg.juzu_from.is_some_and(|tf| tf > all) {
            return Err(format!("这支队伍全程最多 {all} 层。"));
        }
        let (base, len) = match cfg.floor.basis.as_deref().unwrap_or(if cfg.act.is_some() {
            "act"
        } else {
            "total"
        }) {
            "act" => {
                let act = cfg.act.unwrap_or(1);
                if !(1..=3).contains(&act) {
                    return Err("请选择第 1–3 幕。".into());
                }
                let i = usize::from(act - 1);
                (lens[..i].iter().sum::<u8>(), lens[i])
            }
            "total" if cfg.act.is_none() => (0, all),
            _ => return Err("楼层口径请选择幕内或总层，总层条件请勿另填幕数。".into()),
        };
        let from = cfg.floor.from.unwrap_or(1);
        let to = cfg.floor.to.unwrap_or(len);
        if from == 0 || to < from || to > len {
            return Err(format!("楼层范围应在 1–{len} 之间。"));
        }
        let (start, end, size) = (base + from, base + to, to - from + 1);
        let last_act = if end <= lens[0] {
            1
        } else if end <= lens[0] + lens[1] {
            2
        } else {
            3
        };
        for (i, part) in flags.path.iter().enumerate() {
            if part.len() > usize::from(lens[i])
                || i + 1 < flags.path.len() && part.len() != usize::from(lens[i])
                || part.len() + lens[..i].iter().map(|&x| usize::from(x)).sum::<usize>()
                    > usize::from(end)
            {
                return Err("路线前缀应从开局连续走到查询终点或之前。".into());
            }
        }
        let mut counters = Vec::new();
        let mut minimum = 0;
        for (name, rng) in cfg.counts {
            let kind = parse_room(&name)?;
            let min = rng.min.unwrap_or(0);
            let max = rng.max.unwrap_or(size);
            if min > max || max > size || min == 0 && max == size {
                return Err(format!("请为「{name}」填写有效的数量条件，上限为 {size}。"));
            }
            if kind != Room::Unknown {
                minimum += usize::from(min)
            }
            counters.push(Counter {
                kind,
                min,
                max,
                from_unknown: false,
            });
        }
        if let Some(r) = cfg.unknown {
            let min = r.min.unwrap_or(1);
            if !matches!(
                r.resolve,
                Room::Monster | Room::Shop | Room::Treasure | Room::Event
            ) || !(1..=size).contains(&min)
                || counters
                    .iter()
                    .any(|c| (c.kind == r.resolve || c.kind == Room::Unknown) && c.max < min)
            {
                return Err("问号房落点类型或数量与楼层条件不符。".into());
            }
            counters.push(Counter {
                kind: r.resolve,
                min,
                max: size,
                from_unknown: true,
            });
        }
        if minimum > usize::from(size)
            || cfg.order.len() > usize::from(size)
            || counters.iter().any(|c| {
                !c.from_unknown
                    && cfg.order.iter().filter(|&&x| x == c.kind).count() > usize::from(c.max)
            })
        {
            return Err("房间数量或先后顺序超过可用楼层。".into());
        }
        if let Some(n) = cfg.first_shop_after
            && (n != p.shop_after.unwrap_or(1)
                || !(1..=3).contains(&n)
                || n + 2 < start
                || n + 2 > end)
        {
            return Err(
                "首店条件应与队伍设置一致，且在楼层范围内连续打完 1–3 场普通战后直接进店。".into(),
            );
        }
        if counters.is_empty()
            && cfg.order.is_empty()
            && cfg.first_shop_after.is_none()
            && flags.path.is_empty()
        {
            return Err("请指定房间数量、问号落点、先后顺序或路线前缀。".into());
        }
        let base = lens[..usize::from(last_act - 1)].iter().sum::<u8>();
        let contained = start > base && cfg.first_shop_after.is_none();
        let draws = counters
            .iter()
            .find(|c| {
                c.from_unknown
                    && c.min >= 2
                    && matches!(c.kind, Room::Monster | Room::Treasure)
                    && contained
                    && !(flags.golden && last_act == 2)
                    && flags.juzu_from.is_none_or(|f| f <= base + 1 || f > end)
            })
            .map(|c| {
                (
                    c.kind,
                    c.min,
                    flags.juzu_from.is_some_and(|f| f <= base + 1),
                )
            });
        Ok(Self {
            start,
            end,
            last_act,
            counters,
            order: cfg.order,
            first_shop: cfg.first_shop_after,
            flags,
            prior: if contained { base } else { 0 },
            draws,
            exhausted: AtomicBool::new(false),
        })
    }
    // Consider only invariants of *every* legal map. This is deliberately
    // permissive about branches and probabilities. Do not apply it inside
    // negation, alternatives or bonuses where a false leaf is meaningful.
    pub(crate) fn feasible(&self, p: &Party) -> Result<(), String> {
        use Room::*;
        let bit = |room: Room| 1u16 << (room as u8);
        let mut windows = Vec::new();
        let mut tf = 0;
        for (i, n) in lengths(p, self.flags.golden).into_iter().enumerate() {
            let m = 15 - i as u8 - u8::from(p.multi());
            let fixed = (self.flags.golden && i == 1)
                .then(|| ActMap::new(0, 2, p.multi(), p.ascension, true));
            for row in 0..n {
                tf += 1;
                if tf < self.start || tf > self.end {
                    continue;
                }
                let mut known = 0u16;
                let mut mystery = 0u16;
                if let Some(map) = &fixed {
                    let room = map.points[usize::from(row)].2;
                    if room == Unknown {
                        mystery = bit(Event)
                    } else {
                        known = bit(room)
                    }
                } else if row == 0 {
                    known = bit(Ancient)
                } else if row == 1 {
                    known = bit(Monster)
                } else if row == m - 6 {
                    known = bit(Treasure)
                } else if row == m {
                    known = bit(RestSite)
                } else if row > m {
                    known = bit(Boss)
                } else {
                    known = bit(Shop) | bit(Monster);
                    if row >= 6 {
                        known |= bit(Elite)
                    }
                    if (5..=m - 3).contains(&row) {
                        known |= bit(RestSite)
                    }
                    mystery = bit(Shop) | bit(Event) | bit(Treasure);
                    if self.flags.juzu_from.is_none_or(|f| f > tf) {
                        mystery |= bit(Monster)
                    }
                }
                if let Some(k) = self.first_shop
                    && tf > 1
                    && tf <= k + 2
                {
                    let required = bit(if tf == k + 2 { Shop } else { Monster });
                    known &= required;
                    mystery &= required;
                }
                for c in &self.counters {
                    if c.max == 0 {
                        if c.kind == Unknown {
                            mystery = 0
                        } else {
                            known &= !bit(c.kind);
                            mystery &= !bit(c.kind)
                        }
                    }
                }
                if known | mystery == 0 {
                    return Err(format!("总层 {tf} 的固定房型与路线条件冲突。"));
                }
                windows.push((known, mystery));
            }
        }
        let matches = |room, known, mystery| {
            if room == Unknown {
                mystery != 0
            } else {
                (known | mystery) & bit(room) != 0
            }
        };
        for c in &self.counters {
            let mut possible = 0;
            let mut mandatory = 0;
            for &(known, mystery) in &windows {
                let target = bit(c.kind);
                if matches(c.kind, if c.from_unknown { 0 } else { known }, mystery) {
                    possible += 1;
                }
                if if c.kind == Unknown {
                    known == 0
                } else {
                    (known | mystery) == target && (!c.from_unknown || known == 0)
                } {
                    mandatory += 1;
                }
            }
            if possible < c.min || mandatory > c.max {
                let name = c.kind.label();
                return Err(format!(
                    "所选楼层内「{name}」的数量必须在 {mandatory}–{possible} 之间，请调整房型或范围。"
                ));
            }
        }
        let mut rows = windows.into_iter();
        for &kind in &self.order {
            if !rows.any(|(a, b)| matches(kind, a, b)) {
                return Err("指定的房型顺序与固定楼层或遗物状态冲突。".into());
            }
        }
        Ok(())
    }
    pub(crate) fn exhausted(&self) -> bool {
        self.exhausted.load(Ordering::Relaxed)
    }
    #[cfg(test)]
    pub(crate) fn find(&self, code: &str, p: &Party) -> Result<Option<RouteRequest>, ()> {
        let proof = match self.evaluate(code, p, true)? {
            Outcome::No => None,
            Outcome::Verified(req) => Some(req),
            Outcome::Found => panic!("expected a route witness"),
        };
        assert_eq!(
            proof.is_some(),
            matches!(self.evaluate(code, p, false)?, Outcome::Found)
        );
        Ok(proof)
    }
    pub(crate) fn evaluate(&self, code: &str, p: &Party, proof: bool) -> Result<Outcome, ()> {
        self.find_with_limit(code, p, proof, MAX_VISITS)
    }
    pub(crate) fn find_with_limit(
        &self,
        code: &str,
        p: &Party,
        proof: bool,
        limit: usize,
    ) -> Result<Outcome, ()> {
        let seed = hash(code);
        // Act layouts have independent streams. A necessary condition in
        // the destination can fail before building the earlier maps.
        let build = |a: u8| {
            ActMap::build(
                seed,
                a,
                p.multi(),
                p.ascension,
                self.flags.golden,
                proof || self.flags.path.len() >= usize::from(a),
            )
        };
        let last = build(self.last_act);
        let mut offsets = u64::MAX;
        if let Some((kind, min, juzu)) = self.draws {
            let questions = last.max_questions(self.end - self.prior);
            offsets = super::route::possible_offsets(seed, self.prior, questions, kind, min, juzu);
            if offsets == 0 {
                return Ok(Outcome::No);
            }
        }
        let mut maps = Vec::with_capacity(usize::from(self.last_act));
        maps.extend((1..self.last_act).map(build));
        maps.push(last);
        let mut search = Finder {
            spec: self,
            maps: &maps,
            offsets,
            earlier: vec![[0u64; 7]; usize::from(self.prior)],
            visited: HashSet::new(),
            path: if proof {
                (0..maps.len()).map(|_| String::with_capacity(18)).collect()
            } else {
                vec![]
            },
            remaining: limit,
            over_limit: false,
        };
        let found = search.try_point(0, 0, 3, Walk::new(seed), Progress::default());
        if search.over_limit {
            self.exhausted.store(true, Ordering::Relaxed);
            Err(())
        } else if found && proof {
            Ok(Outcome::Verified(RouteRequest {
                path: search.path,
                ..self.flags.clone()
            }))
        } else if found {
            Ok(Outcome::Found)
        } else {
            Ok(Outcome::No)
        }
    }
    pub(crate) fn proof(&self, req: &RouteRequest) -> Value {
        json!({"kind":"path","request":req,"from":self.start,"to":self.end,"order":self.order,"first_shop_after":self.first_shop})
    }
    fn advance(&self, step: &Step, progress: &mut Progress) -> bool {
        if let Some(n) = self.first_shop {
            if step.tf > 1 && step.tf < n + 2 && step.room != Room::Monster {
                return false;
            }
            if step.tf == n + 2 && step.room != Room::Shop {
                return false;
            }
        }
        if step.tf < self.start {
            return true;
        }
        let kind = if step.point == Room::Ancient {
            Room::Ancient
        } else {
            step.room
        };
        let is_question = step.point == Room::Unknown;
        let matches = |wanted: Room| kind == wanted || wanted == Room::Unknown && is_question;
        let left = self.end - step.tf;
        if self
            .order
            .get(usize::from(progress.order))
            .is_some_and(|&want| matches(want))
        {
            progress.order += 1;
        }
        if usize::from(progress.order + left) < self.order.len() {
            return false;
        }
        let mut owed = 0;
        for (counter, value) in self.counters.iter().zip(&mut progress.seen) {
            if matches(counter.kind) && (!counter.from_unknown || is_question) {
                if *value == counter.max && counter.max < self.end - self.start + 1 {
                    return false;
                }
                if *value < counter.min || counter.max < self.end - self.start + 1 {
                    *value += 1
                }
            }
            let need = counter.min.saturating_sub(*value);
            if need > left {
                return false;
            }
            if counter.kind != Room::Unknown && !counter.from_unknown {
                owed += need;
            }
        }
        owed <= left
    }
}

#[derive(Clone, Default, Copy, Hash, PartialEq, Eq)]
struct Progress {
    seen: [u8; 10],
    order: u8,
}
#[derive(Hash, PartialEq, Eq)]
struct Mark {
    floor: u8,
    col: u8,
    previous: Room,
    rolls: u8,
    odds: [u32; 4],
    progress: Progress,
}

struct Finder<'a> {
    spec: &'a Criterion,
    maps: &'a [ActMap],
    earlier: Vec<[u64; 7]>,
    offsets: u64,
    visited: HashSet<Mark>,
    path: Vec<String>,
    remaining: usize,
    over_limit: bool,
}

impl ActMap {
    fn max_questions(&self, floors: u8) -> u8 {
        let mut suffix = [[0u8; 7]; 19];
        for &super::Point(row, col, kind, ref exits) in self.points.iter().rev() {
            if row >= floors {
                continue;
            }
            let i = usize::from(row);
            let after = exits
                .iter()
                .map(|&x| suffix[i + 1][usize::from(x)])
                .max()
                .unwrap_or(0);
            suffix[i][usize::from(col)] = after + u8::from(kind == Room::Unknown);
        }
        suffix[0][3]
    }
}

impl Finder<'_> {
    fn try_point(
        &mut self,
        i: usize,
        r: u8,
        x: u8,
        mut walk: Walk,
        mut progress: Progress,
    ) -> bool {
        if self.remaining == 0 {
            self.over_limit = true;
            return false;
        }
        self.remaining -= 1;
        let digit = b'0' + x;
        if self
            .spec
            .flags
            .path
            .get(i)
            .and_then(|part| part.as_bytes().get(usize::from(r)))
            .is_some_and(|&v| v != digit)
        {
            return false;
        }
        let map = &self.maps[i];
        let point = map.spot(r, x).unwrap();
        let step = walk.enter(map, point, &self.spec.flags);
        if step.tf <= self.spec.prior {
            // Every question consumes one draw even when the room is
            // blocked. The next Ancient resets odds and the previous room.
            let seen = &mut self.earlier[usize::from(step.tf - 1)][usize::from(x)];
            let cursor = 1u64 << step.ctr;
            if *seen & cursor != 0 || (step.tf == self.spec.prior && self.offsets & cursor == 0) {
                return false;
            }
            *seen |= cursor;
        } else {
            if !self.spec.advance(&step, &mut progress) {
                return false;
            }
            let mark = Mark {
                floor: step.tf,
                col: x,
                previous: step.room,
                rolls: step.ctr,
                odds: step.odds.map(f32::to_bits),
                progress,
            };
            if !self.visited.insert(mark) {
                return false;
            }
        }
        if let Some(path) = self.path.get_mut(i) {
            path.push(char::from(digit));
        }
        let ok = if step.tf == self.spec.end {
            true
        } else if point.3.is_empty() {
            self.try_point(i + 1, 0, 3, walk, progress)
        } else {
            point
                .3
                .iter()
                .any(|&c| self.try_point(i, r + 1, c, walk.clone(), progress))
        };
        if !ok && let Some(path) = self.path.get_mut(i) {
            path.pop();
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipped_acts_and_question_bounds_preserve_the_first_route() {
        let mut checks = 0;
        let mut hits = [0; 5];
        for i in 0..72 {
            let seed = format!("PATH{i:04}");
            let party: Party = serde_json::from_value(json!({
                "version":"0.115.0","players":vec!["Silent";1+i%4],"ascension":([0,1,10][(i/4)%3])
            }))
            .unwrap();
            let golden = i % 7 == 0;
            let lens = lengths(&party, golden);
            for act in 1..=3 {
                let before = lens[..act - 1].iter().sum::<u8>();
                for (case,mut query) in [
                    json!({"unknown":{"resolve":"Treasure","min":2}}),
                    json!({"unknown":{"resolve":"Monster","min":2}}),
                    json!({"unknown":{"resolve":"Shop"},"order":["Unknown","Elite"]}),
                    json!({"counts":{"elite":{"min":1},"shop":{"max":1}},"order":["RestSite","Boss"]}),
                    json!({"juzu_from":before+5,"unknown":{"resolve":"Treasure","min":2}}),
                ].into_iter().enumerate() {
                    if case==0&&i%2==0 { query["juzu_from"]=json!(1); }
                    if i%3==0 { query["floor"]=json!({"from":5,"to":lens[act-1]-1}); }
                    query["golden"]=json!(golden);
                    query["act"]=json!(act);
                    let mut filter=Criterion::parse(&query,&party).unwrap();
                    let got=filter.find(&seed,&party).unwrap();
                    if got.is_some() {
                        filter.feasible(&party).unwrap();
                        hits[case]+=1;
                    }
                    filter.prior=0;
                    filter.draws=None;
                    let full=filter.find(&seed,&party).unwrap();
                    assert_eq!(got,full,"{seed} {query}");
                    checks+=1;
                }
            }
        }
        eprintln!("Compared {checks} full searches with identical paths, hits {hits:?}");
        assert_eq!(checks, 1080);
        assert!(hits.iter().all(|&n| n > 0));
    }
}
