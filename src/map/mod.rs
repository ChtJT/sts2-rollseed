//! Measured v0.115.0 maps. Stable node IDs are internal to the generator.
//! Public coordinates are laid out only after all graph surgery is done.
use crate::rng::{Dice, unit};
use serde::{Deserialize, Serialize};

mod build;
mod layout;
mod prune;
mod route;
pub(crate) mod selector;
pub use route::{RouteRequest, Step};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Room {
    Unknown = 1,
    Shop,
    Treasure,
    RestSite,
    Monster,
    Elite,
    Boss,
    Ancient,
    Event,
}
impl Room {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Ancient => "先古",
            Self::Monster => "普通战",
            Self::Elite => "精英",
            Self::Treasure => "宝箱",
            Self::Shop => "商店",
            Self::Boss => "首领",
            Self::Unknown => "问号",
            Self::RestSite => "休息处",
            Self::Event => "事件",
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Point(pub u8, pub u8, pub Room, pub Vec<u8>);

#[derive(Debug, Serialize)]
pub struct ActMap {
    pub act: u8,
    pub kind: &'static str,
    pub points: Vec<Point>,
    #[cfg(test)]
    #[serde(skip)]
    terminal: Option<(usize, [u64; 4])>,
}

/// Build the measured three-map set for a standard v0.115.0 run.
/// The compass is a route assumption for act two only.
pub fn generate(
    seed: &str,
    party: &crate::catalog::Party,
    compass: bool,
) -> Result<[ActMap; 3], String> {
    party.check()?;
    if party.version != crate::catalog::Version::Beta115 {
        return Err("地图与问号房仅在 v0.115.0 有验证数据。".into());
    }
    let seed = crate::rng::hash(&crate::rng::normalize(seed)?);
    Ok(std::array::from_fn(|i| {
        ActMap::new(seed, i as u8 + 1, party.multi(), party.ascension, compass)
    }))
}

impl ActMap {
    pub(crate) fn new(seed: u64, act: u8, multi: bool, asc: u8, compass: bool) -> Self {
        Self::build(seed, act, multi, asc, compass, true)
    }
    fn build(seed: u64, act: u8, multi: bool, asc: u8, compass: bool, layout: bool) -> Self {
        if act == 2 && compass {
            use Room::*;
            let rooms = [
                Ancient, Monster, Unknown, Monster, RestSite, Monster, RestSite, Unknown, Treasure,
                Unknown, Treasure, Unknown, Shop, Elite, RestSite, Elite, RestSite, Boss,
            ];
            let mut points = Vec::with_capacity(rooms.len());
            for (i, room) in rooms.into_iter().enumerate() {
                if multi && i == 3 {
                    continue;
                }
                let to = if room == Boss { Vec::new() } else { vec![3] };
                points.push(Point(points.len() as u8, 3, room, to));
            }
            return Self {
                act,
                kind: "GoldenPathActMap",
                points,
                #[cfg(test)]
                terminal: None,
            };
        }
        build::standard(seed, act, multi, asc, true, layout)
    }
}

// One counter step for a shuffle, even for an empty or singleton list.
// Each shuffle uses a child generator and leaves the parent at the same cost.
struct Stream {
    dice: Dice,
    draws: usize,
}
impl Stream {
    fn new(dice: Dice) -> Self {
        Self {
            dice: dice.rounded(true),
            draws: 0,
        }
    }
    fn draw(&mut self) -> u64 {
        self.draws += 1;
        self.dice.draw()
    }
    fn shuffle<T>(&mut self, list: &mut [T]) {
        Dice::new(self.draw()).rounded(true).shuffle(list);
    }
    fn index(&mut self, n: usize) -> usize {
        self.draws += 1;
        self.dice.index(n)
    }
    fn normal(&mut self, mean: u8, lo: u8, hi: u8) -> u8 {
        loop {
            let v = gaussian(unit(self.draw()), unit(self.draw()), mean);
            if (lo..=hi).contains(&v) {
                return v;
            }
        }
    }
}

fn gaussian(a: f64, b: f64, mean: u8) -> u8 {
    let radius = (-2.0 * (1.0 - a).ln()).sqrt();
    let angle = std::f64::consts::TAU * (1.0 - b);
    (f64::from(mean) + radius * angle.sin()).round_ties_even() as u8
}

const START: u8 = 3;
const WIDTH: usize = 7;
const CAP: usize = 170;
const fn col(id: u8) -> u8 {
    id % 10
}
const fn row(id: u8) -> u8 {
    id / 10
}
const fn at(r: u8, c: u8) -> u8 {
    10 * r + c
}

#[derive(Default, Clone, Copy)]
struct Links {
    data: [u8; WIDTH],
    len: u8,
}
impl Links {
    fn list(&self) -> &[u8] {
        &self.data[..usize::from(self.len)]
    }
    fn add(&mut self, id: u8) {
        if !self.list().contains(&id) {
            self.data[self.len as usize] = id;
            self.len += 1;
        }
    }
    fn remove(&mut self, id: u8) {
        if let Some(i) = self.list().iter().position(|&v| v == id) {
            self.data.copy_within(i + 1..self.len as usize, i);
            self.len -= 1;
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Node {
    exists: bool,
    x: u8,
    room: Option<Room>,
    parents: Links,
    children: Links,
}
impl Node {
    fn single(&self) -> bool {
        self.parents.len == 1 && self.children.len == 1
    }
}
struct Graph {
    m: u8,
    nodes: [Node; CAP],
}
impl std::ops::Index<u8> for Graph {
    type Output = Node;
    fn index(&self, id: u8) -> &Self::Output {
        &self.nodes[id as usize]
    }
}
impl std::ops::IndexMut<u8> for Graph {
    fn index_mut(&mut self, id: u8) -> &mut Self::Output {
        &mut self.nodes[id as usize]
    }
}
impl Graph {
    fn new(m: u8) -> Self {
        Self {
            m,
            nodes: [Node::default(); CAP],
        }
    }
    fn end(&self) -> u8 {
        at(self.m + 1, 3)
    }
    fn place(&mut self, id: u8, room: Option<Room>) {
        self[id].exists = true;
        self[id].x = col(id);
        self[id].room = room;
    }
    fn link(&mut self, from: u8, to: u8) {
        self[from].children.add(to);
        self[to].parents.add(from);
    }
    fn existing(&self) -> impl Iterator<Item = u8> + '_ {
        (START..=self.end()).filter(|&i| self[i].exists)
    }
    fn line(&self, r: u8) -> impl Iterator<Item = u8> + '_ {
        (at(r, 0)..=at(r, 6)).filter(|&i| self[i].exists)
    }
    fn points(&self, second: bool) -> Vec<Point> {
        let mut out = Vec::with_capacity(70);
        for id in self.existing() {
            let p = &self[id];
            let mut columns: Vec<_> = p.children.list().iter().map(|&v| self[v].x).collect();
            columns.sort_unstable();
            out.push(Point(row(id), p.x, p.room.expect("assigned room"), columns));
        }
        out.sort_unstable_by_key(|p| (p.0, p.1));
        if second {
            out.last_mut().unwrap().3.push(3);
            out.push(Point(self.m + 2, 3, Room::Boss, vec![]));
        }
        out
    }
}
