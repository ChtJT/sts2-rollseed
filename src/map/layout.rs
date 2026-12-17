use super::{Graph, col};

impl Graph {
    pub(super) fn center(&mut self) {
        let (left, right) = self
            .existing()
            .map(col)
            .fold((6, 0), |(l, r), x| (l.min(x), r.max(x)));
        let delta = i8::from(right <= 4) - i8::from(left >= 2);
        if delta != 0 {
            for id in 10..(self.m + 1) * 10 {
                if self[id].exists {
                    self[id].x = self[id].x.saturating_add_signed(delta)
                }
            }
        }
    }

    pub(super) fn spread(&mut self) {
        let mut line = Vec::with_capacity(7);
        for r in 1..=self.m {
            line.clear();
            line.extend(self.line(r));
            if line.len() < 2 {
                continue;
            }
            for _ in 0..2 {
                for (i, &id) in line.iter().enumerate() {
                    let point = &self[id];
                    let x = point.x;
                    let near = point
                        .parents
                        .list()
                        .iter()
                        .chain(point.children.list())
                        .map(|&p| self[p].x);
                    let (lo, hi) = near.fold((0, 6), |(lo, hi), v| {
                        (lo.max(v.saturating_sub(1)), hi.min(v + 1))
                    });
                    if lo > hi {
                        continue;
                    }
                    let target = if i == 0 {
                        lo.min(x)
                    } else if i + 1 == line.len() {
                        hi.max(x)
                    } else {
                        let sum = self[line[i - 1]].x + self[line[i + 1]].x;
                        if sum.abs_diff(2 * x) < 2 {
                            continue;
                        }
                        sum / 2
                    };
                    if target < x && lo < x {
                        self[id].x = target.max(lo)
                    }
                    if target > x && hi > x {
                        self[id].x = target.min(hi)
                    }
                }
            }
        }
    }

    pub(super) fn straighten(&mut self) {
        let mut line = Vec::with_capacity(7);
        for r in 1..=self.m {
            line.clear();
            line.extend(self.line(r));
            for &id in &line {
                let p = &self[id];
                if !p.single() {
                    continue;
                }
                let x = p.x;
                let a = self[p.parents.data[0]].x;
                let b = self[p.children.data[0]].x;
                let to = if x > a.max(b) {
                    x - 1
                } else if x < a.min(b) {
                    x + 1
                } else {
                    continue;
                };
                if !line.iter().any(|&other| self[other].x == to) {
                    self[id].x = to
                }
            }
        }
    }
}
