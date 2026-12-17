//! A question mark consumes exactly one team draw. Room odds reset on a
//! new act, while the team cursor and total floor continue through it.
use super::{ActMap, Dice, Point, Room};
use crate::{
    catalog::Party,
    rng::{hash, normalize, unit},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const ROLL: [Room; 4] = [Room::Monster, Room::Elite, Room::Treasure, Room::Shop];
const INITIAL: [f32; 4] = [0.10, -1.0, 0.02, 0.03];
const MAX_FLOOR: u8 = 51;

#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct RouteRequest {
    /// One column digit per row, including the first Ancient. Only the
    /// last act may be incomplete. An empty list requests map data only.
    pub path: Vec<String>,
    pub golden: bool,
    /// First total floor entered with the bracelet, held by any player.
    pub juzu_from: Option<u8>,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Step {
    pub act: u8,
    pub row: u8,
    pub col: u8,
    pub af: u8,
    pub tf: u8,
    pub point: Room,
    pub room: Room,
    pub u: Option<f32>,
    pub ban: Option<&'static [Room]>,
    pub ctr: u8,
    pub odds: [f32; 4],
}

#[derive(Clone)]
pub(super) struct Walk {
    pub(super) dice: Dice,
    odds: [f32; 4],
    pub(super) ctr: u8,
    pub(super) tf: u8,
    previous: Room,
}
impl ActMap {
    pub(super) fn spot(&self, row: u8, col: u8) -> Option<&Point> {
        self.points
            .binary_search_by_key(&(row, col), |p| (p.0, p.1))
            .ok()
            .map(|i| &self.points[i])
    }
    fn all_shops(&self, p: &Point) -> bool {
        !p.3.is_empty()
            && p.3
                .iter()
                .all(|&x| self.spot(p.0 + 1, x).is_some_and(|q| q.2 == Room::Shop))
    }
}

pub(super) fn roll(
    u: f32,
    odds: &mut [f32; 4],
    blocked: &[Room],
    juzu: bool,
    golden: bool,
) -> Room {
    let mut upper = 0.0_f32;
    let mut result = Room::Event;
    for (i, &kind) in ROLL.iter().enumerate() {
        if golden || juzu && i < 2 || blocked.contains(&kind) {
            continue;
        }
        if odds[i] > 0.0 && result == Room::Event {
            upper += odds[i];
            if u <= upper {
                result = kind
            }
        }
        odds[i] = if result == kind {
            INITIAL[i]
        } else {
            odds[i] + INITIAL[i]
        };
    }
    result
}

// In a single act with constant bracelet state, the first three buckets
// cannot depend on a blocked shop (the last bucket). For each possible
// count of earlier draws, give the player every question on a longest
// path. A failure even with that allowance safely rules out this offset.
pub(super) fn possible_offsets(
    seed: u64,
    earlier: u8,
    questions: u8,
    kind: Room,
    min: u8,
    juzu: bool,
) -> u64 {
    debug_assert!(matches!(kind, Room::Treasure | Room::Monster));
    if questions < min {
        return 0;
    }
    let mut start = Dice::stream(seed, "unknown_map_point");
    let mut viable = 0;
    for offset in 0..=earlier {
        let mut dice = start.clone();
        let mut odds = INITIAL;
        let mut hits = 0;
        for _ in 0..questions {
            let chosen = roll(unit(dice.draw()) as f32, &mut odds, &[], juzu, false);
            if chosen == kind {
                hits += 1;
                if hits >= min {
                    viable |= 1u64 << offset;
                    break;
                }
            }
        }
        start.draw();
    }
    viable
}

impl Walk {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            dice: Dice::stream(seed, "unknown_map_point"),
            odds: INITIAL,
            ctr: 0,
            tf: 0,
            previous: Room::Event,
        }
    }
    pub(super) fn enter(&mut self, map: &ActMap, p: &Point, flags: &RouteRequest) -> Step {
        self.tf += 1;
        if p.0 == 0 {
            self.odds = INITIAL
        }
        let mut u = None;
        let mut ban = None;
        let room = match p.2 {
            Room::Ancient => Room::Event,
            Room::Unknown => {
                let blocked: &'static [Room] = if self.previous == Room::Shop || map.all_shops(p) {
                    &[Room::Shop]
                } else {
                    &[]
                };
                let value = unit(self.dice.draw()) as f32;
                self.ctr += 1;
                u = Some(value);
                ban = Some(blocked);
                roll(
                    value,
                    &mut self.odds,
                    blocked,
                    flags.juzu_from.is_some_and(|f| f <= self.tf),
                    flags.golden && map.act == 2,
                )
            }
            other => other,
        };
        self.previous = room;
        Step {
            act: map.act,
            row: p.0,
            col: p.1,
            af: p.0 + 1,
            tf: self.tf,
            point: p.2,
            room,
            u,
            ban,
            ctr: self.ctr,
            odds: self.odds,
        }
    }
}
impl RouteRequest {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self
            .juzu_from
            .is_some_and(|tf| !(1..=MAX_FLOOR).contains(&tf))
        {
            return Err("佛珠手链生效总层需在 1–51 之间。".into());
        }
        if self.path.len() > 3
            || self.path.iter().any(|s| {
                !s.starts_with('3')
                    || s.len() > 18
                    || !s.bytes().all(|x| (b'0'..=b'6').contains(&x))
            })
        {
            return Err("路线最多三幕，每幕请从先古列 3 开始，逐格填写列号 0–6。".into());
        }
        Ok(())
    }

    pub(super) fn replay(
        &self,
        seed: u64,
        maps: &[ActMap; 3],
    ) -> Result<(Walk, Vec<Step>), String> {
        self.validate()?;
        let mut walk = Walk::new(seed);
        let mut steps = Vec::with_capacity(MAX_FLOOR as usize);
        for (i, path) in self.path.iter().enumerate() {
            let map = &maps[i];
            let mut exits: &[u8] = &[3];
            for (r, c) in path.bytes().enumerate() {
                let x = c - b'0';
                let Some(point) = map.spot(r as u8, x).filter(|_| exits.contains(&x)) else {
                    return Err(format!(
                        "第 {} 幕第 {} 层无法从上一格到达列 {x}。",
                        i + 1,
                        r + 1
                    ));
                };
                steps.push(walk.enter(map, point, self));
                exits = &point.3;
            }
            if i + 1 < self.path.len() && !exits.is_empty() {
                return Err(format!("第 {} 幕尚未走到最后一个首领。", i + 1));
            }
        }
        Ok((walk, steps))
    }
    fn simulate(
        &self,
        code: &str,
        party: &Party,
    ) -> Result<([ActMap; 3], Walk, Vec<Step>), String> {
        self.validate()?;
        let floors = super::selector::lengths(party, self.golden)
            .into_iter()
            .sum::<u8>();
        if self.juzu_from.is_some_and(|f| f > floors) {
            return Err(format!("这支队伍全程最多 {floors} 层。"));
        }
        let seed = hash(&normalize(code)?);
        let maps = super::generate(code, party, self.golden)?;
        let (walk, steps) = self.replay(seed, &maps)?;
        Ok((maps, walk, steps))
    }
    pub(crate) fn steps(&self, code: &str, party: &Party) -> Result<Vec<Step>, String> {
        Ok(self.simulate(code, party)?.2)
    }
    pub fn inspect(&self, code: &str, party: &Party) -> Result<Value, String> {
        let (maps, walk, steps) = self.simulate(code, party)?;
        let mut next = Vec::new();
        if let Some(s) = steps.last() {
            let map = &maps[usize::from(s.act) - 1];
            let point = map.spot(s.row, s.col).unwrap();
            for &x in &point.3 {
                if let Some(child) = map.spot(s.row + 1, x) {
                    next.push(walk.clone().enter(map, child, self));
                }
            }
        }
        if next.is_empty() && self.path.len() < maps.len() {
            let map = &maps[self.path.len()];
            next.push(walk.clone().enter(map, &map.points[0], self));
        }
        // The browser replays alternative connected prefixes locally without
        // a round trip per node. The sequence never depends on player data.
        let mut dice = Dice::stream(hash(&normalize(code)?), "unknown_map_point");
        let rolls: Vec<_> = (0..MAX_FLOOR).map(|_| unit(dice.draw()) as f32).collect();
        Ok(json!({"request":self,"maps":maps,"steps":steps,"next":next,"rolls":rolls}))
    }
}
