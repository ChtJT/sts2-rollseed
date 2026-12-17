use super::{Graph, START, Stream, col, row};
use std::collections::BTreeMap;

type Chain = Vec<u8>;
type Group = Vec<Chain>;
type ByJoin = BTreeMap<(u8, u8, u64), Group>;

// A pair of equal-type arms can produce a candidate only until its
// first common vertex. Use the lowest (column, decimal row, room string)
// as a lower bound. Reconstruct the actual greedy list separately.
type Candidate = (u8, u8, u64, u8);

struct PairSearch {
    best: Option<Candidate>,
    // At most 21 unordered column pairs on each row.
    prefixes: [u64; 17 * 21],
}

impl PairSearch {
    fn visit(&mut self, graph: &Graph, a: u8, b: u8, prefix: u64) {
        if a == b {
            let key = (col(a), row_order(a), prefix, a);
            self.best = Some(self.best.map_or(key, |prev| prev.min(key)));
            return;
        }
        if graph[a].room != graph[b].room {
            return;
        }
        let (x, y) = (col(a.min(b)), col(a.max(b)));
        let pair = usize::from(row(a)) * 21 + usize::from(y * (y - 1) / 2 + x);
        if self.prefixes[pair] <= prefix {
            return;
        }
        self.prefixes[pair] = prefix;
        let next = (prefix << 4) | graph[a].room.unwrap() as u64;
        for &left in graph[a].children.list() {
            for &right in graph[b].children.list() {
                self.visit(graph, left, right, next);
            }
        }
    }
}

// Decimal string order over rows 0..=16, without allocating strings.
fn row_order(id: u8) -> u8 {
    match row(id) {
        r @ 0..=1 => r,
        r @ 10.. => r - 8,
        r => r + 7,
    }
}

impl Graph {
    fn paths(&self, path: &mut Chain, signature: u64, by_join: &mut ByJoin) {
        let last = *path.last().unwrap();
        let node = &self[last];
        if path.len() >= 3 && node.parents.len > 1 {
            let group = by_join
                .entry((col(last), row_order(last), signature))
                .or_default();
            let middle = 1..path.len() - 1;
            if !group.iter().any(|p| {
                p[middle.clone()]
                    .iter()
                    .zip(&path[middle.clone()])
                    .any(|(x, y)| x == y)
            }) {
                group.push(path.clone());
            }
        }
        // All paths between the same split and join have the same length.
        // Four bits per interior point preserve lexicographic room order.
        let next = if path.len() == 1 {
            0
        } else {
            (signature << 4) | node.room.unwrap() as u64
        };
        for &to in node.children.list() {
            path.push(to);
            self.paths(path, next, by_join);
            path.pop();
        }
    }
    fn representatives(&self, path: &mut Chain, join: u8, signature: u64, out: &mut Group) {
        let id = *path.last().unwrap();
        let left = row(join) - row(id);
        let count = out.len();
        for &next in self[id].children.list() {
            if left == 1 {
                if next == join {
                    path.push(join);
                    out.push(path.clone());
                    path.pop();
                }
                continue;
            }
            let kind = (signature >> (4 * (left - 2))) & 15;
            if self[next].room.unwrap() as u64 != kind || out.iter().any(|p| p[path.len()] == next)
            {
                continue;
            }
            path.push(next);
            self.representatives(path, join, signature, out);
            path.pop();
            if path.len() > 1 && out.len() > count {
                break;
            }
        }
    }
    pub(super) fn groups(&self, first_only: bool) -> Vec<Group> {
        let mut splits: Vec<_> = self
            .existing()
            .filter(|&id| self[id].children.len > 1)
            .collect();
        splits
            .sort_unstable_by_key(|&id| (if id == START { 1 } else { 2 * col(id) }, row_order(id)));
        let mut path = Vec::with_capacity(17);
        let mut all = Vec::new();
        for s in splits {
            if first_only {
                let arms = self[s].children.list();
                let mut search = PairSearch {
                    best: None,
                    prefixes: [u64::MAX; 17 * 21],
                };
                for (i, &a) in arms.iter().enumerate() {
                    for &b in &arms[i + 1..] {
                        search.visit(self, a, b, 0);
                    }
                }
                let Some((_, _, signature, join)) = search.best else {
                    continue;
                };
                path.push(s);
                let mut selected = Group::new();
                self.representatives(&mut path, join, signature, &mut selected);
                path.clear();
                if selected.len() > 1 {
                    return vec![selected];
                }
                // An earlier greedy representative may intersect both
                // arms. Only then fall back to enumerating this split.
            }
            let mut by_join = ByJoin::new();
            path.push(s);
            self.paths(&mut path, 0, &mut by_join);
            path.clear();
            for group in by_join.into_values() {
                if group.len() > 1 {
                    all.push(group);
                    if first_only {
                        return all;
                    }
                }
            }
        }
        all
    }

    fn unlink(&mut self, left: u8, right: u8) {
        self[left].children.remove(right);
        self[right].parents.remove(left);
    }
    // Cut a segment between two boundaries. Endpoints survive. A join
    // which becomes a corridor may permit a further cut via another parent.
    fn cut(&mut self, path: &[u8], l: usize, mut r: usize) {
        let mut from = path[l];
        let mut first = l + 1;
        loop {
            for &id in &path[first..=r] {
                self.unlink(from, id);
                from = id;
            }
            for &id in &path[first..r] {
                debug_assert!(self[id].parents.len == 0 && self[id].children.len == 0);
                self[id].exists = false;
            }
            let join = &self[path[r]];
            if r + 1 == path.len() || !join.single() {
                break;
            }
            from = join.parents.data[0];
            if self[from].children.len < 2 {
                break;
            }
            first = r;
            r += 1;
            while r + 1 < path.len() && self[path[r]].single() {
                r += 1
            }
            if self[path[r]].parents.len < 2 {
                break;
            }
        }
    }
    fn trim(&mut self, path: &[u8], edges_only: bool) -> bool {
        let mut cuts = Vec::new();
        let mut l = 0;
        for r in 1..path.len() {
            let p = &self[path[r]];
            let interior = r + 1 < path.len();
            if interior && p.single() {
                continue;
            }
            if !edges_only && interior && p.parents.len == 1 && p.children.len > 1 {
                cuts.clear();
            }
            if self[path[l]].children.len > 1 && p.parents.len > 1 && (r == l + 1) == edges_only {
                cuts.push((l, r));
            }
            l = r;
        }
        for &(l, r) in &cuts {
            if edges_only {
                self.unlink(path[l], path[r])
            } else {
                self.cut(path, l, r)
            }
        }
        !cuts.is_empty()
    }
    pub(super) fn prune(&mut self, rng: &mut Stream) {
        while let Some(mut group) = self.groups(true).pop() {
            rng.shuffle(&mut group);
            let mut count = group.len();
            for edges_only in [false, true] {
                for path in &group {
                    if count == 1 {
                        break;
                    }
                    if self.trim(path, edges_only) {
                        count -= 1
                    }
                }
                if count < group.len() {
                    break;
                }
            }
            // A malformed graph must never cause an endless search.
            if count == group.len() {
                break;
            }
        }
    }
}
