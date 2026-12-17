use super::{ActMap, Dice, Graph, Room, START, Stream, at, row};
use Room::*;

const PRIORITY: [Room; 4] = [RestSite, Shop, Elite, Unknown];

pub(super) fn standard(
    seed: u64,
    act: u8,
    multi: bool,
    asc: u8,
    prune: bool,
    layout: bool,
) -> ActMap {
    let stream = ["act_1_map", "act_2_map", "act_3_map"][act as usize - 1];
    let mut rng = Stream::new(Dice::stream(seed, stream));
    let mut graph = Graph::new(16 - act - u8::from(multi));
    let quota = quotas(&mut rng, act, asc);
    graph.branches(&mut rng);
    graph.populate(quota, &mut rng);
    if prune {
        for _ in 0..3 {
            graph.prune(&mut rng);
            if !graph.repair(quota, &mut rng) {
                break;
            }
        }
    }
    // Coordinates do not affect edges, room types, draw order or the
    // ordering of nodes within a row. Only skip them for existence tests.
    if layout {
        graph.center();
        graph.spread();
        graph.straighten();
    }
    ActMap {
        act,
        kind: "StandardActMap",
        points: graph.points(act == 3 && asc == 10),
        #[cfg(test)]
        terminal: Some((rng.draws, rng.dice.state())),
    }
}

pub(super) fn quotas(rng: &mut Stream, act: u8, asc: u8) -> [u8; 4] {
    let rest = match act {
        1 => rng.normal(7, 6, 7),
        2 => rng.normal(6, 6, 7),
        _ => 5 + rng.index(2) as u8,
    };
    let unknown = if act == 1 {
        rng.normal(12, 10, 14)
    } else {
        rng.normal(11, 9, 13)
    };
    [rest, 3, if asc == 0 { 5 } else { 8 }, unknown]
}

impl Graph {
    fn branches(&mut self, rng: &mut Stream) {
        self.place(START, Some(Ancient));
        self.place(self.end(), Some(Boss));
        let mut first = 0;
        for path in 0..7 {
            let mut x = rng.index(7) as u8;
            if path == 0 {
                first = x
            }
            while path == 1 && first == x {
                x = rng.index(7) as u8
            }
            self.place(at(1, x), None);
            for r in 1..self.m {
                let mut moves = [-1i8, 0, 1];
                rng.shuffle(&mut moves);
                for dx in moves {
                    let y = (x as i8 + dx).clamp(0, 6) as u8;
                    if y != x && self[at(r, y)].children.list().contains(&at(r + 1, x)) {
                        continue;
                    }
                    self.place(at(r + 1, y), None);
                    self.link(at(r, x), at(r + 1, y));
                    x = y;
                    break;
                }
            }
        }
        for x in 0..=6 {
            let (start, end) = (at(1, x), at(self.m, x));
            if self[start].exists {
                self.link(START, start)
            }
            if self[end].exists {
                self.link(end, self.end())
            }
        }
    }
    fn fixed(&self, r: u8) -> Option<Room> {
        if r == 1 {
            Some(Monster)
        } else if r == self.m - 6 {
            Some(Treasure)
        } else if r == self.m {
            Some(RestSite)
        } else {
            None
        }
    }
    fn replaceable(&self) -> impl Iterator<Item = u8> + '_ {
        (0..7)
            .flat_map(move |c| (2..self.m).map(move |r| at(r, c)))
            .filter(|&id| row(id) != self.m - 6 && self[id].exists)
    }
    fn allows(&self, id: u8, room: Room) -> bool {
        let r = row(id);
        if room == RestSite && !(5..=self.m - 3).contains(&r) || room == Elite && r < 6 {
            return false;
        }
        let p = &self[id];
        let same = |&other: &u8| self[other].room == Some(room);
        if room != Unknown && p.parents.list().iter().chain(p.children.list()).any(same) {
            return false;
        }
        !p.parents
            .list()
            .iter()
            .any(|&parent| self[parent].children.list().iter().any(same))
    }
    fn populate(&mut self, mut remaining: [u8; 4], rng: &mut Stream) {
        for id in 10..at(self.m + 1, 0) {
            if self[id].exists {
                self[id].room = self.fixed(row(id))
            }
        }
        let mut pool: Vec<_> = self.replaceable().collect();
        rng.shuffle(&mut pool);
        for id in pool {
            let mut kind = Monster;
            for (i, &room) in PRIORITY.iter().enumerate() {
                if remaining[i] != 0 && self.allows(id, room) {
                    remaining[i] -= 1;
                    kind = room;
                    break;
                }
            }
            self[id].room = Some(kind);
        }
        if remaining != [0; 4] {
            // Shortfall is observable in the parent state even before pruning.
            rng.draw();
            rng.draw();
        }
    }
    fn repair(&mut self, quota: [u8; 4], rng: &mut Stream) -> bool {
        let mut changed = false;
        let ids: Vec<_> = self.replaceable().collect();
        let mut candidates = Vec::with_capacity(ids.len());
        for i in [1, 2, 0, 3] {
            let room = PRIORITY[i];
            let have = ids.iter().filter(|&&p| self[p].room == Some(room)).count();
            let mut need = usize::from(quota[i]).saturating_sub(have);
            if need == 0 {
                continue;
            }
            candidates.clear();
            for from in [Monster, Unknown] {
                if room == from {
                    break;
                }
                let offset = candidates.len();
                candidates.extend(ids.iter().copied().filter(|&p| self[p].room == Some(from)));
                rng.shuffle(&mut candidates[offset..]);
            }
            for &id in &candidates {
                if self.allows(id, room) {
                    self[id].room = Some(room);
                    changed = true;
                    need -= 1;
                    if need == 0 {
                        break;
                    }
                }
            }
        }
        changed
    }
}
