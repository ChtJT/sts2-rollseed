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
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub simulation: bool,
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

/// Owned state for a single request. The HTTP service submits one short slice
/// at a time so even a large queue cannot multiply the CPU thread count.
pub struct Scan {
    request: Request,
    base: Counter,
    start: String,
    timer: Instant,
    scanned: usize,
    found: usize,
    last: u128,
    slice_size: usize,
    results: Vec<Value>,
}

impl Scan {
    pub fn new(mut q: Request, simulation: bool) -> Result<Self, String> {
        if !(1..=200).contains(&q.limit)
            || !(1..=100_000_000).contains(&q.budget)
            || q.workers > max_workers()
        {
            return Err(
                "目标数量需为 1–200，扫描上限为 1–100,000,000，线程数不能超过本机上限。".into(),
            );
        }
        q.filter.validate_for_simulation(&q.party, simulation)?;
        q.filter.prioritize();
        let base = Counter::parse(&q.start)?;
        Ok(Self {
            request: q,
            base,
            start: base.string(0),
            timer: Instant::now(),
            scanned: 0,
            found: 0,
            last: 0,
            slice_size: 128,
            results: Vec::new(),
        })
    }

    fn report(&mut self, done: bool) -> Progress {
        self.last = self.timer.elapsed().as_millis();
        Progress {
            version: self.request.party.version,
            start: self.start.clone(),
            next: self.base.string(self.scanned),
            scanned: self.scanned,
            found: self.found,
            milliseconds: self.last,
            results: std::mem::take(&mut self.results),
            done,
            simulation: self.request.party.players.len() > crate::catalog::STANDARD_SEATS,
        }
    }

    pub fn initial(&mut self) -> Progress {
        self.timer = Instant::now();
        self.report(false)
    }

    /// Preserve traversal order across both execution paths. The cursor
    /// always points at the first unreported seed, including on early exits.
    pub fn advance(&mut self, parallel: bool) -> Option<Progress> {
        let q = &self.request;
        let chunk = if parallel && self.scanned != 0 {
            2048
        } else {
            self.slice_size
        };
        let end = q.budget.min(self.scanned + chunk);
        if parallel {
            let hits: Vec<bool> = (self.scanned..end)
                .into_par_iter()
                .map(|i| {
                    let bytes = self.base.at(i);
                    let code = std::str::from_utf8(&bytes).unwrap();
                    q.filter.matches(&Run::new(code, &q.party))
                })
                .collect();
            for matched in hits {
                let i = self.scanned;
                self.scanned += 1;
                if matched {
                    self.results
                        .push(Run::new(&self.base.string(i), &q.party).summary());
                    self.found += 1;
                    if self.found == q.limit {
                        break;
                    }
                }
            }
        } else {
            let started = Instant::now();
            let from = self.scanned;
            while self.scanned < end && self.found < q.limit {
                let bytes = self.base.at(self.scanned);
                let code = std::str::from_utf8(&bytes).unwrap();
                let run = Run::new(code, &q.party);
                self.scanned += 1;
                if q.filter.matches(&run) {
                    self.results.push(run.summary());
                    self.found += 1;
                }
            }
            // Give competing rooms comparable CPU time, not an identical
            // number of seeds. Only time this slice, excluding queue and I/O.
            // An opening check is much cheaper than eight complete shops.
            let micros = started.elapsed().as_micros().max(1);
            let target = (self.scanned - from) as u128 * 1500 / micros;
            self.slice_size = target.clamp(128, 8192) as usize;
        }
        let done = self.scanned == q.budget || self.found == q.limit;
        if done || self.timer.elapsed().as_millis() - self.last >= 120 || self.results.len() >= 10 {
            Some(self.report(done))
        } else {
            None
        }
    }
}

pub struct Plan {
    scan: Scan,
    pool: rayon::ThreadPool,
}
impl Plan {
    pub fn new(q: Request) -> Result<Self, String> {
        let workers = if q.workers == 0 {
            max_workers()
        } else {
            q.workers
        };
        let scan = Scan::new(q, false)?;
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self { scan, pool })
    }

    pub fn execute(mut self, mut emit: impl FnMut(Progress) -> bool, closed: impl Fn() -> bool) {
        if !emit(self.scan.initial()) {
            return;
        }
        while !closed() {
            if let Some(progress) = self.pool.install(|| self.scan.advance(true)) {
                let done = progress.done;
                if !emit(progress) || done {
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
        self.inspect_for_simulation(false)
    }
    pub fn inspect_for_simulation(&self, simulation: bool) -> Result<Value, String> {
        self.party.check_for_simulation(simulation)?;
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
