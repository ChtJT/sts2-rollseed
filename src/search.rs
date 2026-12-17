use crate::{
    catalog::Party,
    engine::Run,
    query::Rule,
    rng::{ALPHABET, normalize},
};
use rand::Rng;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Instant;

fn default_limit() -> usize {
    10
}
fn default_budget() -> usize {
    100_000
}
pub fn max_workers() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).clamp(1, 16))
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub party: Party,
    pub filter: Rule,
    #[serde(default)]
    pub start: String,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default = "default_budget")]
    pub budget: usize,
    #[serde(default)]
    pub workers: usize,
}

#[derive(Serialize, Debug)]
pub struct Progress {
    pub version: crate::catalog::Version,
    pub start: String,
    pub next: String,
    pub scanned: usize,
    pub found: usize,
    pub milliseconds: u128,
    pub results: Vec<Value>,
    pub done: bool,
}

#[derive(Clone, Copy)]
struct Counter([usize; 12]);
impl Counter {
    fn parse(input: &str) -> Result<Self, String> {
        if input.trim().is_empty() {
            let mut random = rand::rng();
            return Ok(Self(std::array::from_fn(|_| random.random_range(0..34))));
        }
        let code = normalize(input)?;
        if code.len() != 12 {
            return Err("批量搜索起点需 12 位，短种子请使用单种分析。".into());
        }
        Ok(Self(std::array::from_fn(|k| {
            ALPHABET
                .iter()
                .position(|&b| b == code.as_bytes()[k])
                .unwrap()
        })))
    }
    fn at(&self, mut offset: usize) -> [u8; 12] {
        let mut out = [0; 12];
        for pos in (0..12).rev() {
            offset += self.0[pos];
            out[pos] = ALPHABET[offset % 34];
            offset /= 34;
        }
        out
    }
    fn string(&self, n: usize) -> String {
        String::from_utf8(self.at(n).to_vec()).unwrap()
    }
}

pub struct Plan {
    request: Request,
    base: Counter,
    pool: rayon::ThreadPool,
}
impl Plan {
    pub fn new(mut q: Request) -> Result<Self, String> {
        if !(1..=200).contains(&q.limit)
            || !(1..=100_000_000).contains(&q.budget)
            || q.workers > max_workers()
        {
            return Err(
                "目标数量需为 1–200，扫描上限为 1–100,000,000，线程数不能超过本机上限。".into(),
            );
        }
        q.filter.validate(&q.party)?;
        q.filter.prioritize();
        let base = Counter::parse(&q.start)?;
        let workers = if q.workers == 0 {
            max_workers()
        } else {
            q.workers
        };
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            request: q,
            base,
            pool,
        })
    }

    /// Emit ordered batches. Each cursor is the first *unreported* seed, even
    /// when speculative parallel work identified more hits than requested.
    pub fn execute(&self, mut emit: impl FnMut(Progress) -> bool, closed: impl Fn() -> bool) {
        let q = &self.request;
        let timer = Instant::now();
        let mut scanned = 0;
        let mut found = 0;
        let mut last = 0;
        let start = self.base.string(0);
        if !emit(Progress {
            version: q.party.version,
            start: start.clone(),
            next: start.clone(),
            scanned,
            found,
            milliseconds: 0,
            results: vec![],
            done: false,
        }) {
            return;
        }
        let mut results = Vec::new();
        while scanned < q.budget && found < q.limit && !closed() {
            let end = q
                .budget
                .min(scanned + if scanned == 0 { 128 } else { 2048 });
            // Indexed collection preserves the traversal order independently of thread count.
            let hit: Vec<bool> = self.pool.install(|| {
                (scanned..end)
                    .into_par_iter()
                    .map(|index| {
                        let bytes = self.base.at(index);
                        let code = std::str::from_utf8(&bytes).unwrap();
                        q.filter.matches(&Run::new(code, &q.party))
                    })
                    .collect()
            });
            for matched in hit {
                let i = scanned;
                scanned += 1;
                if !matched {
                    continue;
                }
                results.push(Run::new(&self.base.string(i), &q.party).summary());
                found += 1;
                if found == q.limit {
                    break;
                }
            }
            let done = scanned == q.budget || found == q.limit;
            let milliseconds = timer.elapsed().as_millis();
            if done || milliseconds - last >= 120 || results.len() >= 10 {
                last = milliseconds;
                if !emit(Progress {
                    version: q.party.version,
                    start: start.clone(),
                    next: self.base.string(scanned),
                    scanned,
                    found,
                    milliseconds,
                    results: std::mem::take(&mut results),
                    done,
                }) {
                    return;
                }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inspection {
    pub seed: String,
    pub party: Party,
}
impl Inspection {
    pub fn inspect(&self) -> Result<Value, String> {
        self.party.check()?;
        let code = normalize(&self.seed)?;
        let run = Run::new(&code, &self.party);
        if !run.can_pick() {
            return Err("未提供指定的开局遗物。清除领取设置后可重新分析。".into());
        }
        Ok(run.summary())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn carries() {
        let base = Counter::parse("ZZZZZZZZZZZZ").unwrap();
        assert_eq!(base.string(1), "000000000000");
        assert_eq!(base.string(35), "000000000010");
        assert_eq!(
            Counter::parse("00000000000H").unwrap().string(1),
            "00000000000J"
        );
    }
}
