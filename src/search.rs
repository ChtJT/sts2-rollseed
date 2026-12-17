use crate::{
    catalog::Party,
    engine::Run,
    prefilter::Prefilter,
    query::Rule,
    rng::{ALPHABET, SeedBlock, normalize},
};
use rand::Rng;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, Instant};

pub const AUTO_MS: usize = 600_000;

struct Window {
    cpu: Duration,
    wall: Duration,
    used: Duration,
    estimated: u64,
}

// Measure the worker running each chunk, never the process as a whole. Other
// rooms, FIFO queue time and client I/O must not spend this room's CPU slice.
fn timed<T>(enabled: bool, work: impl FnOnce() -> T) -> (T, Duration) {
    if !enabled {
        return (work(), Duration::ZERO);
    }
    let start = Instant::now();
    let clock = cpu_time::ThreadTime::try_now().ok();
    let value = work();
    let cost = clock
        .and_then(|t| t.try_elapsed().ok())
        .unwrap_or_else(|| start.elapsed());
    (value, cost)
}

fn default_limit() -> usize {
    10
}
fn default_budget() -> usize {
    100_000
}
pub fn max_workers() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).clamp(1, 16))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryFields {
    party: Option<Party>,
    filter: Option<Rule>,
    spec: Option<Value>,
    #[serde(default)]
    start: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default = "default_budget")]
    budget: usize,
    #[serde(default)]
    workers: usize,
    #[serde(default)]
    compact: bool,
    #[serde(default)]
    fresh: bool,
}

#[derive(Deserialize, Debug)]
#[serde(try_from = "QueryFields")]
pub struct Request {
    pub party: Party,
    pub filter: Rule,
    pub spec: Option<Box<crate::spec::Program>>,
    pub start: String,
    pub limit: usize,
    pub budget: usize,
    pub workers: usize,
    pub compact: bool,
    pub fresh: bool,
}
impl TryFrom<QueryFields> for Request {
    type Error = String;
    fn try_from(fields: QueryFields) -> Result<Self, Self::Error> {
        let QueryFields {
            party,
            filter,
            spec,
            start,
            limit,
            budget,
            workers,
            compact,
            fresh,
        } = fields;
        let (party, filter, spec) = match (party, filter, spec) {
            (Some(p), Some(f), None) => (p, f, None),
            (None, None, Some(v)) => {
                let (p, r, program) = crate::spec::Program::compile(v)?;
                (p, r, Some(Box::new(program)))
            }
            _ => return Err("请输入 party 和 filter，或仅使用 spec 指定完整的队伍与条件。".into()),
        };
        Ok(Self {
            party,
            filter,
            spec,
            start,
            limit,
            budget,
            workers,
            compact,
            fresh,
        })
    }
}
impl Request {
    #[inline]
    fn matches(&self, r: &Run<'_>) -> bool {
        self.route_error().is_none()
            && self.filter.matches(r)
            && self.spec.as_ref().is_none_or(|s| s.matches(r))
    }
    fn route_error(&self) -> Option<&'static str> {
        self.spec.as_ref().and_then(|s| s.route_error())
    }
    fn has_route(&self) -> bool {
        self.spec.as_ref().is_some_and(|s| s.has_route())
    }
}

#[derive(Serialize, Debug)]
pub struct Progress {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub simulation: bool,
    pub version: crate::catalog::Version,
    pub start: String,
    pub next: String,
    pub scanned: usize,
    pub found: usize,
    /// Hits returned from the pool, outside the contiguous scan interval.
    /// Only present on the first frame when we actually reused a seed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached: Option<usize>,
    pub milliseconds: u128,
    pub results: Vec<Value>,
    /// Aggregate order for the current bounded request, never a claim of
    /// optimality outside its returned matches.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ranking: Option<Vec<String>>,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_seeds: Option<u64>,
    /// Top three card paths by estimated workload reduction, first frame only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bottlenecks: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tier_hint: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cpu_ms: Option<u128>,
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
    prefilter: Prefilter,
    groups: Vec<Rule>,
    base: Counter,
    start: String,
    timer: Instant,
    scanned: usize,
    found: usize,
    cached: usize,
    checkpoint: (usize, usize),
    last: u128,
    slice_size: usize,
    results: Vec<Value>,
    ranking: Vec<(std::cmp::Reverse<u64>, String)>,
    forecast: Option<u64>,
    bottlenecks: Vec<Value>,
    window: Option<Window>,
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
        let mut groups = Vec::new();
        if q.compact {
            q.filter.collect_groups(&mut groups);
        }
        q.filter.prioritize(q.party.version);
        let base = Counter::parse(&q.start)?;
        let (forecast, bottlenecks) = q.spec.as_ref().filter(|s| !s.has_route()).map_or_else(
            || (None, vec![]),
            |s| {
                let (value, hints) = s.forecast();
                (Some(value), hints)
            },
        );
        let slice_size = if q.spec.as_ref().is_some_and(|p| p.needs_evaluation()) {
            16
        } else {
            128
        };
        Ok(Self {
            prefilter: Prefilter::new(&q.filter, &q.party),
            request: q,
            groups,
            base,
            start: base.string(0),
            timer: Instant::now(),
            scanned: 0,
            found: 0,
            cached: 0,
            checkpoint: (0, 0),
            last: 0,
            slice_size,
            results: Vec::new(),
            ranking: Vec::new(),
            forecast,
            bottlenecks,
            window: None,
        })
    }

    pub fn with_time_limits(mut self, cpu_ms: usize, wall_ms: usize) -> Self {
        self.window = Some(Window {
            cpu: Duration::from_millis(cpu_ms as u64),
            wall: Duration::from_millis(wall_ms as u64),
            used: Duration::ZERO,
            estimated: self.forecast.unwrap_or_else(|| {
                crate::estimate::expected_seeds(&self.request.party, &self.request.filter)
            }),
        });
        self
    }

    pub fn request(&self) -> &Request {
        &self.request
    }
    pub fn groups(&self) -> &[Rule] {
        &self.groups
    }
    pub fn can_reuse(&self) -> bool {
        !self.request.fresh && self.request.start.trim().is_empty()
    }

    fn snapshot(q: &Request, groups: &[Rule], run: &Run<'_>) -> Value {
        let selected = q.spec.as_ref().map(|s| s.confirmed(run.code(), q.compact));
        let scene;
        let run = if let (Some(s), Some(m)) = (&q.spec, &selected) {
            scene = Run::new(run.code(), s.party(m.index));
            &scene
        } else {
            run
        };
        let mut result = if q.compact {
            let seats = groups
                .iter()
                .map(|g| g.matching_seats(run).collect())
                .collect();
            run.preview(seats)
        } else if q.spec.is_some() {
            run.detailed()
        } else {
            run.summary()
        };
        if let Some(m) = selected {
            if !q.compact
                && let Some(path) = m.route()
            {
                result["route"] = path
                    .inspect(run.code(), run.party)
                    .expect("validated connected path");
            }
            m.annotate(&mut result, q.compact);
        }
        result
    }

    /// Only service leaders can receive a pool. Recheck each result with
    /// the full query and render it using this caller's original group order.
    /// A hit inside the requested interval is left for the scanner to emit.
    pub fn reuse(&mut self, codes: &[[u8; 12]]) {
        if !self.can_reuse() || self.scanned != 0 || self.found != 0 {
            return;
        }
        let end = self.base.at(self.request.budget);
        let start = self.base.at(0);
        for code in codes {
            if self.found >= self.request.limit {
                break;
            }
            if (start < end && start <= *code && *code < end)
                || (start > end && (*code >= start || *code < end))
            {
                continue;
            }
            if !code.iter().all(|c| ALPHABET.contains(c)) {
                continue;
            }
            let code = std::str::from_utf8(code).unwrap();
            let run = Run::new(code, &self.request.party);
            if self.request.matches(&run) {
                self.results
                    .push(Self::snapshot(&self.request, &self.groups, &run));
                self.found += 1;
            }
        }
        self.cached = self.found;
    }

    fn report(&mut self, stop: Option<&'static str>) -> Progress {
        self.last = self.timer.elapsed().as_millis();
        // A route computation that hit its finite work limit has no truth
        // value. Never publish the unconfirmed suffix or advance past it.
        let error = self.request.route_error();
        let stop = if error.is_some() {
            (self.scanned, self.found) = self.checkpoint;
            self.cached = self.cached.min(self.found);
            self.results.clear();
            Some("route_limit")
        } else {
            self.checkpoint = (self.scanned, self.found);
            stop
        };
        let done = stop.is_some();
        let final_window = self.window.as_ref().filter(|_| done);
        let ranked = self.request.spec.as_ref().is_some_and(|p| p.ranked());
        if ranked {
            let key = |row: &Value| {
                (
                    std::cmp::Reverse(row["score"].as_u64().unwrap_or(0)),
                    row["seed"].as_str().unwrap().to_owned(),
                )
            };
            self.results.sort_by_cached_key(key);
            self.ranking.extend(self.results.iter().map(key));
        }
        let ranking = (ranked && done).then(|| {
            self.ranking.sort_unstable();
            std::mem::take(&mut self.ranking)
                .into_iter()
                .map(|(_, seed)| seed)
                .collect()
        });
        Progress {
            error,
            version: self.request.party.version,
            start: self.start.clone(),
            next: self.base.string(self.scanned),
            scanned: self.scanned,
            found: self.found,
            cached: (self.scanned == 0 && self.cached > 0).then_some(self.cached),
            milliseconds: self.last,
            results: std::mem::take(&mut self.results),
            ranking,
            done,
            stop_reason: if error.is_some() {
                stop
            } else {
                self.window.as_ref().and(stop)
            },
            estimated_seeds: self
                .window
                .as_ref()
                .filter(|_| !self.request.has_route() && (done || self.scanned == 0))
                .map(|w| w.estimated)
                .or_else(|| {
                    self.forecast
                        .filter(|_| done || !self.bottlenecks.is_empty())
                }),
            bottlenecks: std::mem::take(&mut self.bottlenecks),
            cpu_ms: final_window.map(|w| w.used.as_millis()),
            tier_hint: final_window.filter(|_| !self.request.has_route()).map(|w| {
                if self.found == self.cached
                    && self.scanned > 0
                    && self.last * u128::from(w.estimated) > self.scanned as u128 * AUTO_MS as u128
                {
                    "gpu_reserved"
                } else {
                    "cpu"
                }
            }),
            simulation: self.request.party.players.len() > crate::catalog::STANDARD_SEATS,
        }
    }

    pub fn initial(&mut self) -> Progress {
        self.timer = Instant::now();
        self.report((self.found == self.request.limit).then_some("limit"))
    }

    /// Preserve traversal order across both execution paths. The cursor
    /// always points at the first unreported seed, including on early exits.
    pub fn advance(&mut self, parallel: bool) -> Option<Progress> {
        if self.scanned > 0
            && self
                .window
                .as_ref()
                .is_some_and(|w| self.timer.elapsed() >= w.wall)
        {
            return Some(self.report(Some("wall_slice")));
        }
        let q = &self.request;
        let sparse = self.prefilter.sparse();
        let variable = q.spec.as_ref().is_some_and(|s| s.needs_evaluation());
        let chunk = if !sparse && parallel && self.scanned != 0 && !variable {
            2048
        } else {
            self.slice_size
        };
        let chunk = if q.has_route() { chunk.min(128) } else { chunk };
        let mut end = q.budget.min(self.scanned + chunk);
        let metered = self.window.is_some();
        let mut used = Duration::ZERO;
        let offset = self.scanned;
        let block = self
            .prefilter
            .enabled()
            .then(|| SeedBlock::new(self.base.at(offset)));
        if let Some(block) = block {
            // Start a new prefix at the carry boundary instead of disabling
            // the checks for the tail of a work unit.
            end = end.min(offset + block.remaining());
        }
        let permits = |i: usize| {
            block
                .as_ref()
                .and_then(|s| s.at(i - offset))
                .is_none_or(|h| self.prefilter.permits(h))
        };
        if sparse {
            let block = block.expect("sparse filter");
            let started = Instant::now();
            let length = end - offset;
            let stride = if parallel { 8192 } else { length };
            let jobs = length.div_ceil(stride);
            let remaining = q.limit - self.found;
            let worker = |i: usize| {
                timed(metered, || {
                    let mut hits = Vec::new();
                    let from = i * stride;
                    self.prefilter
                        .visit(block, from, stride.min(length - from), |pos| {
                            let bytes = self.base.at(offset + pos);
                            let run = Run::new(std::str::from_utf8(&bytes).unwrap(), &q.party);
                            if q.matches(&run) {
                                hits.push(pos);
                            }
                            hits.len() < remaining
                        });
                    hits
                })
            };
            let batches: Vec<_> = if jobs > 1 {
                (0..jobs).into_par_iter().map(worker).collect()
            } else {
                vec![worker(0)]
            };
            used += batches.iter().map(|b| b.1).sum::<Duration>();
            used += timed(metered, || {
                self.scanned = end;
                for pos in batches.into_iter().flat_map(|(hits, _)| hits) {
                    let code = self.base.string(offset + pos);
                    self.results
                        .push(Self::snapshot(q, &self.groups, &Run::new(&code, &q.party)));
                    self.found += 1;
                    if self.found == q.limit {
                        self.scanned = offset + pos + 1;
                        break;
                    }
                }
            })
            .1;
            // Cap overshoot for expensive conjunctions. Only widen slices
            // after measuring the complete predicate, never on a hit count.
            let target =
                (self.scanned - offset) as u128 * 1500 / started.elapsed().as_micros().max(1);
            let cap = if parallel { 131072 } else { 65536 };
            self.slice_size = target.clamp(if variable { 1 } else { 128 }, cap) as usize;
        } else if parallel {
            let started = Instant::now();
            let step = if variable {
                (end - offset).div_ceil(8).clamp(1, 128)
            } else {
                128
            };
            let mut hits = vec![false; end - self.scanned];
            used += hits
                .par_chunks_mut(step)
                .enumerate()
                .map(|(idx, chunk)| {
                    timed(metered, || {
                        for (j, hit) in chunk.iter_mut().enumerate() {
                            let i = offset + idx * step + j;
                            if !permits(i) {
                                continue;
                            }
                            let bytes = self.base.at(i);
                            let code = std::str::from_utf8(&bytes).unwrap();
                            *hit = q.matches(&Run::new(code, &q.party));
                        }
                    })
                    .1
                })
                .sum::<Duration>();
            used += timed(metered, || {
                for matched in hits {
                    let i = self.scanned;
                    self.scanned += 1;
                    if matched {
                        self.results.push(Self::snapshot(
                            q,
                            &self.groups,
                            &Run::new(&self.base.string(i), &q.party),
                        ));
                        self.found += 1;
                        if self.found == q.limit {
                            break;
                        }
                    }
                }
            })
            .1;
            if variable {
                let target = (end - offset) as u128 * 1500 / started.elapsed().as_micros().max(1);
                self.slice_size = target.clamp(1, 2048) as usize;
            }
        } else {
            let started = Instant::now();
            let from = self.scanned;
            used += timed(metered, || {
                while self.scanned < end && self.found < q.limit {
                    let i = self.scanned;
                    self.scanned += 1;
                    if !permits(i) {
                        continue;
                    }
                    let bytes = self.base.at(i);
                    let code = std::str::from_utf8(&bytes).unwrap();
                    let run = Run::new(code, &q.party);
                    if q.matches(&run) {
                        self.results.push(Self::snapshot(q, &self.groups, &run));
                        self.found += 1;
                    }
                }
            })
            .1;
            // Give competing rooms comparable CPU time, not an identical
            // number of seeds. Only time this slice, excluding queue and I/O.
            // An opening check is much cheaper than eight complete shops.
            let micros = started.elapsed().as_micros().max(1);
            let target = (self.scanned - from) as u128 * 1500 / micros;
            self.slice_size = target.clamp(if variable { 1 } else { 128 }, 8192) as usize;
        }
        let mut stop = None;
        if let Some(w) = &mut self.window {
            w.used += used;
            if w.used >= w.cpu {
                stop = Some("cpu_slice");
            } else if self.timer.elapsed() >= w.wall {
                stop = Some("wall_slice");
            }
        }
        if self.found == q.limit {
            stop = Some("limit");
        } else if self.scanned == q.budget {
            stop = Some("budget");
        }
        let interval = if q.compact && self.last >= 500 && self.results.is_empty() {
            500
        } else {
            120
        };
        if q.route_error().is_some()
            || stop.is_some()
            || self.timer.elapsed().as_millis() - self.last >= interval
            || self.results.len() >= 10
        {
            Some(self.report(stop))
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

    pub fn execute(self, emit: impl FnMut(Progress) -> bool, closed: impl Fn() -> bool) {
        self.drive(None, false, emit, closed)
            .expect("CPU search has no worker errors");
    }

    /// Only the local CLI can opt into an executable worker. It cannot
    /// change the query or supply hits, only candidate indices.
    pub fn execute_with_worker(
        self,
        path: &std::path::Path,
        verify: bool,
        emit: impl FnMut(Progress) -> bool,
    ) -> Result<(), String> {
        let worker = match crate::gpu::Worker::start(path, &self.scan.prefilter, verify) {
            Ok(w) => Some(w),
            Err(e) if verify => return Err(e),
            Err(e) => {
                eprintln!("GPU 预筛不可用，改用 CPU。{e}");
                None
            }
        };
        self.drive(worker, verify, emit, || false)
    }

    fn drive(
        mut self,
        mut worker: Option<crate::gpu::Worker>,
        strict: bool,
        mut emit: impl FnMut(Progress) -> bool,
        closed: impl Fn() -> bool,
    ) -> Result<(), String> {
        if !emit(self.scan.initial()) {
            return Ok(());
        }
        while !closed() {
            let frame = if let Some(device) = worker.as_mut() {
                match self.scan.advance_device(device) {
                    Ok(value) => value,
                    Err(e) if strict => {
                        return Err(format!(
                            "{e}。当前断点 {}",
                            self.scan.base.string(self.scan.scanned)
                        ));
                    }
                    Err(e) => {
                        eprintln!("GPU 预筛中断，从上次确认的断点改用 CPU。{e}");
                        worker = None;
                        continue;
                    }
                }
            } else {
                self.pool.install(|| self.scan.advance(true))
            };
            if let Some(progress) = frame {
                let done = progress.done;
                if !emit(progress) || done {
                    break;
                }
            }
        }
        Ok(())
    }
}
impl Scan {
    fn advance_device(
        &mut self,
        device: &mut crate::gpu::Worker,
    ) -> Result<Option<Progress>, String> {
        let from = self.scanned;
        let block = SeedBlock::new(self.base.at(from));
        let q = &self.request;
        let count = (q.budget - from)
            .min(block.remaining())
            .min(if q.has_route() {
                4096
            } else {
                crate::gpu::MAX_SEEDS
            });
        // A failure before this point never commits a partial or stale mask.
        let words = device.candidates(block, count)?;
        for (word, mut bits) in words.into_iter().enumerate() {
            while bits != 0 {
                let offset = word * 32 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let bytes = self.base.at(from + offset);
                let run = Run::new(std::str::from_utf8(&bytes).unwrap(), &q.party);
                if q.matches(&run) {
                    self.results.push(Self::snapshot(q, &self.groups, &run));
                    self.found += 1;
                    if self.found == q.limit {
                        self.scanned = from + offset + 1;
                        return Ok(Some(self.report(Some("limit"))));
                    }
                }
            }
        }
        if q.route_error().is_some() {
            return Ok(Some(self.report(Some("route_limit"))));
        }
        self.scanned += count;
        if self.scanned == q.budget {
            return Ok(Some(self.report(Some("budget"))));
        }
        Ok(
            (!self.results.is_empty() || self.timer.elapsed().as_millis() - self.last >= 120)
                .then(|| self.report(None)),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inspection {
    pub seed: String,
    pub party: Party,
}
impl Inspection {
    pub fn normalized_seed(&self, simulation: bool) -> Result<String, String> {
        self.party.check_for_simulation(simulation)?;
        normalize(&self.seed)
    }
    pub fn inspect(&self) -> Result<Value, String> {
        self.inspect_for_simulation(false)
    }
    pub fn inspect_for_simulation(&self, simulation: bool) -> Result<Value, String> {
        let code = self.normalized_seed(simulation)?;
        let run = Run::new(&code, &self.party);
        if !run.can_pick() {
            return Err("未提供指定的开局遗物。清除领取设置后可重新分析。".into());
        }
        Ok(run.summary())
    }
}

/// HTTP and CLI envelope. Legacy inspections keep their original response
/// and cache namespace. An explicit spec can name multiple pick scenarios.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InspectFields {
    seed: String,
    party: Option<Party>,
    spec: Option<Value>,
    #[serde(default)]
    details: bool,
    route: Option<crate::map::RouteRequest>,
}
#[derive(Deserialize)]
#[serde(try_from = "InspectFields")]
pub struct DetailedInspection {
    pub seed: String,
    pub party: Party,
    pub spec: Option<Box<crate::spec::Program>>,
    pub details: bool,
    pub route: Option<crate::map::RouteRequest>,
}
impl TryFrom<InspectFields> for DetailedInspection {
    type Error = String;
    fn try_from(fields: InspectFields) -> Result<Self, Self::Error> {
        let (party, spec) = match (fields.party, fields.spec) {
            (Some(p), None) => (p, None),
            (None, Some(raw)) => {
                let (p, _, program) = crate::spec::Program::compile(raw)?;
                (p, Some(Box::new(program)))
            }
            _ => return Err("分析时请提供 party 或 spec。".into()),
        };
        let details = fields.details || spec.is_some();
        Ok(Self {
            seed: fields.seed,
            party,
            spec,
            details,
            route: fields.route,
        })
    }
}
impl DetailedInspection {
    pub fn normalized_seed(&self, simulation: bool) -> Result<String, String> {
        self.party.check_for_simulation(simulation)?;
        normalize(&self.seed)
    }
    pub fn inspect(&self) -> Result<Value, String> {
        self.inspect_for_simulation(false)
    }
    pub fn inspect_for_simulation(&self, simulation: bool) -> Result<Value, String> {
        let code = self.normalized_seed(simulation)?;
        let choice = self.spec.as_ref().and_then(|p| p.best(&code, true));
        if let Some(e) = self.spec.as_ref().and_then(|s| s.route_error()) {
            return Err(e.into());
        }
        let p = match (&self.spec, &choice) {
            (Some(s), Some(m)) => s.party(m.index),
            _ => &self.party,
        };
        let run = Run::new(&code, p);
        if !run.can_pick() {
            return Err("未提供指定的开局遗物。清除领取设置后可重新分析。".into());
        }
        let mut result = if self.details {
            run.detailed()
        } else {
            run.summary()
        };
        let witness = choice.as_ref().and_then(|m| m.route());
        if let Some(route) = self.route.as_ref().or(witness.as_ref()) {
            result["route"] = route.inspect(&code, p)?;
        }
        if self.spec.is_some() {
            result["matched"] = Value::Bool(choice.is_some());
        }
        if let Some(m) = choice {
            m.annotate(&mut result, false);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn split_hash_matches_across_digit_carries() {
        for start in [
            "ZZZZZZZZZZZZ",
            "ABCDEF12ZZ50",
            "000000000000",
            "12345678HXZZ",
        ] {
            let base = Counter::parse(start).unwrap();
            for k in [0, 1, 128, 8192, 1_336_336, 90_000_000] {
                let hashes = SeedBlock::new(base.at(k));
                for offset in 0..8192 {
                    if let Some(h) = hashes.at(offset) {
                        assert_eq!(h, crate::rng::hash(&base.string(k + offset)));
                    } else {
                        assert_ne!(&base.at(k)[..8], &base.at(k + offset)[..8]);
                    }
                }
            }
        }
    }
    #[test]
    fn prefilter_matches_direct_scan_with_wrap_and_or() {
        for filter in [
            json!({"kind":"all","children":[{"kind":"eventstatic","value":"UnrestSite","to":5},{"kind":"opening","who":1,"value":"silken_tress"}]}),
            json!({"kind":"any","children":[{"kind":"event","value":"DollRoom"},{"kind":"opening","value":"golden_pearl","who":1}]}),
            json!({"kind":"any","children":[{"kind":"event","value":"DollRoom"},{"kind":"eventstatic","value":"UnrestSite","to":4}]}),
            json!({"kind":"not","children":[{"kind":"event","value":"DollRoom"}]}),
            json!({"kind":"players","children":[{"kind":"opening","value":"silken_tress"}]}),
            json!({"kind":"any","children":[
                {"kind":"all","children":[{"kind":"opening","value":"hefty_tablet","who":1},{"kind":"map","value":"Overgrowth"},{"kind":"opening","who":2,"value":"precise_scissors"}]},
                {"kind":"all","children":[{"kind":"opening","value":"leafy_poultice","who":3},{"kind":"eventstatic","value":"UnrestSite","to":8}]}
            ]}),
        ] {
            let input = json!({"party":{"version":"0.115.0","players":["Ironclad","Silent","Silent"]},
                "filter":filter,"limit":80,"budget":4000,"start":"ZZZZZZZZZZXF","compact":true});
            let q: Request = serde_json::from_value(input.clone()).unwrap();
            let base = Counter::parse(&q.start).unwrap();
            let expected: Vec<_> = (0..q.budget)
                .filter(|&i| q.filter.matches(&Run::new(&base.string(i), &q.party)))
                .take(q.limit)
                .collect();
            assert!(!expected.is_empty());
            for parallel in [false, true] {
                let mut scan =
                    Scan::new(serde_json::from_value(input.clone()).unwrap(), false).unwrap();
                let mut seeds = vec![];
                loop {
                    if let Some(frame) = scan.advance(parallel) {
                        seeds.extend(
                            frame
                                .results
                                .into_iter()
                                .map(|r| r["seed"].as_str().unwrap().to_owned()),
                        );
                        if frame.done {
                            let end = if expected.len() == q.limit {
                                expected.last().unwrap() + 1
                            } else {
                                q.budget
                            };
                            assert_eq!(frame.next, base.string(end));
                            break;
                        }
                    }
                }
                assert_eq!(
                    seeds,
                    expected.iter().map(|&i| base.string(i)).collect::<Vec<_>>()
                );
            }
        }
    }
    #[test]
    fn rare_four_seat_anchor_keeps_exact_cursor() {
        for parallel in [false, true] {
            let mut q: Request =
                serde_json::from_str(include_str!("../examples/rare.json")).unwrap();
            q.start = "000142NHK000".to_owned();
            q.budget = 1_000_000;
            let mut scan = Scan::new(q, false).unwrap().with_time_limits(5000, 20000);
            assert!(scan.prefilter.sparse());
            loop {
                let Some(frame) = scan.advance(parallel) else {
                    continue;
                };
                if frame.done {
                    assert_eq!(frame.stop_reason, Some("limit"));
                    assert_eq!(frame.results[0]["seed"], "000142NHL27R");
                    assert_eq!(frame.next, "000142NHL27S");
                    break;
                }
            }
        }
    }

    #[test]
    fn optimized_ranges_match_exhaustive_scan_at_carries() {
        // Make the target from a known run so the scan must hit. Includes
        // two different positions of one bag and different players' bags.
        for i in 0..96usize {
            let version = ["0.113.1", "0.115.0"][i % 2];
            let base = Counter::parse(
                [
                    "ZZZZZZZZZZXR",
                    "ZX91KL12ZZZ3",
                    "00L4XY00VZZZ",
                    "RX1H8N3A2Z40",
                ][i / 2 % 4],
            )
            .unwrap();
            let code = base.string(641 + i * 7);
            let party:Party=serde_json::from_value(json!({"version":version,"players":["Ironclad","Fool","Defect","Regent"],"ascension":i%11})).unwrap();
            let run = Run::new(&code, &party);
            let seat = i / 8 % 4;
            let first = run.merchant(seat).unwrap();
            let other = run.merchant((seat + 1) % 4).unwrap();
            let item = |who: usize, slot: usize, stock: &crate::merchant::Inventory| {
                json!({
                    "kind":"shoprelic","value":stock.relics[slot].id,"who":who+1,"from":slot+1,"to":slot+1
                })
            };
            let map = json!({"kind":"map","value":run.map()});
            let curse = json!({"kind":"opening","who":seat+1,"value":run.offer(seat)[2]});
            let rule = match i / 16 {
                0 => json!({"kind":"all","children":[map,curse]}),
                1 => json!({"kind":"all","children":[item(seat,0,&first),item(seat,1,&first)]}),
                2 => {
                    json!({"kind":"all","children":[item(seat,2,&first),item((seat+1)%4,0,&other),map]})
                }
                3 => {
                    json!({"kind":"all","children":[curse,item(seat,1,&first),item((seat+1)%4,2,&other)]})
                }
                4 => {
                    json!({"kind":"all","children":[curse,{"kind":"opening","who":(seat+1)%4+1,"value":run.offer((seat+1)%4)[2]}]})
                }
                _ => {
                    json!({"kind":"all","children":[curse,{"kind":"event","act":1,"value":run.events(1)[1],"to":4}]})
                }
            };
            let input = json!({"party":party,"filter":rule,"start":base.string(0),"limit":if i%3==0{3}else{50},"budget":1600,"compact":true});
            let q: Request = serde_json::from_value(input.clone()).unwrap();
            let expected: Vec<_> = (0..q.budget)
                .filter(|&j| q.filter.matches(&Run::new(&base.string(j), &q.party)))
                .take(q.limit)
                .collect();
            assert!(!expected.is_empty());
            let stop = if expected.len() == q.limit {
                expected.last().unwrap() + 1
            } else {
                q.budget
            };
            for parallel in [true, false] {
                let mut scan =
                    Scan::new(serde_json::from_value(input.clone()).unwrap(), false).unwrap();
                assert!(scan.prefilter.sparse());
                let mut actual = Vec::new();
                loop {
                    let Some(p) = scan.advance(parallel) else {
                        continue;
                    };
                    actual.extend(
                        p.results
                            .into_iter()
                            .map(|r| r["seed"].as_str().unwrap().to_owned()),
                    );
                    if p.done {
                        assert_eq!(p.next, base.string(stop));
                        break;
                    }
                }
                assert_eq!(
                    actual,
                    expected.iter().map(|&j| base.string(j)).collect::<Vec<_>>(),
                    "{input}"
                );
            }
        }
    }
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
