//! Optional shared service. No public socket or public origin is enabled by
//! default. A local reverse proxy terminates HTTPS for a configured host.
use crate::{
    cache::{self, Cache},
    flight::{Flights, Output},
};
use axum::http::{HeaderMap, Uri, header};
use serde::Serialize;
use spirelens::search::{Progress, Request as Query, Scan, max_workers};
use std::{
    convert::Infallible,
    net::Ipv4Addr,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};
use subtle::ConstantTimeEq;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};

pub const PROXY_HEADER: &str = "x-spirelens-proxy-secret";

#[derive(Debug, Serialize, Clone)]
pub struct Limits {
    pub threads: usize,
    pub capacity: usize,
    pub max_budget: usize,
    pub max_results: usize,
    pub slice_cpu_ms: usize,
    pub slice_wall_ms: usize,
    pub auto_ms: usize,
    pub gpu_available: bool,
    pub simulate_eight: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            threads: max_workers(),
            capacity: 96,
            max_budget: 50_000_000,
            max_results: 20,
            slice_cpu_ms: 5_000,
            slice_wall_ms: 20_000,
            auto_ms: spirelens::search::AUTO_MS,
            gpu_available: false,
            simulate_eight: false,
        }
    }
}

#[derive(Default)]
pub struct Options {
    pub limits: Limits,
    default_version: Option<spirelens::catalog::Version>,
    origin: Option<String>,
    bind: Option<Ipv4Addr>,
    secret_file: Option<PathBuf>,
    cache_mb: Option<usize>,
    cache_file: Option<PathBuf>,
}

impl Options {
    pub fn parse(
        &mut self,
        flag: &str,
        args: &mut impl Iterator<Item = String>,
    ) -> Result<(), String> {
        let mut next = || args.next().ok_or_else(|| format!("缺少 {flag} 的值"));
        let num = |v: String| v.parse::<usize>().map_err(|_| format!("{flag} 需要正整数"));
        match flag {
            "--default-version" => {
                self.default_version = Some(
                    serde_json::from_value(serde_json::Value::String(next()?))
                        .map_err(|_| "不支持此默认规则版本。")?,
                )
            }
            "--origin" => self.origin = Some(next()?),
            "--bind" => self.bind = Some(next()?.parse().map_err(|_| "请指定私网 IPv4 地址")?),
            "--proxy-secret-file" => self.secret_file = Some(next()?.into()),
            "--cache-file" => self.cache_file = Some(next()?.into()),
            "--cache-mb" => {
                self.cache_mb = Some(next()?.parse().map_err(|_| "--cache-mb 需要非负整数")?)
            }
            "--threads" => self.limits.threads = num(next()?)?,
            "--capacity" => self.limits.capacity = num(next()?)?,
            "--max-budget" => self.limits.max_budget = num(next()?)?,
            "--max-results" => self.limits.max_results = num(next()?)?,
            "--slice-cpu-ms" => self.limits.slice_cpu_ms = num(next()?)?,
            "--slice-wall-ms" => self.limits.slice_wall_ms = num(next()?)?,
            "--simulate-eight" => self.limits.simulate_eight = true,
            _ => return Err(format!("未知服务参数 {flag}")),
        }
        Ok(())
    }

    pub fn build(self) -> Result<Arc<Service>, String> {
        let limits = self.limits;
        if let (Some(secret), Some(cache)) = (&self.secret_file, &self.cache_file)
            && (secret == cache
                || matches!((secret.canonicalize(),cache.canonicalize()),(Ok(a),Ok(b)) if a==b))
        {
            return Err("缓存文件与回源密钥文件必须分开。".into());
        }
        let bind = self.bind.unwrap_or(Ipv4Addr::LOCALHOST);
        if !allowed_ip(bind) {
            return Err("只能绑定 127.0.0.1、IPv4 私网或 100.64.0.0/10 内的地址。".into());
        }
        if bind != Ipv4Addr::LOCALHOST && (self.origin.is_none() || self.secret_file.is_none()) {
            return Err("私网监听需同时提供 --origin 和 --proxy-secret-file。".into());
        }
        if self.secret_file.is_some() && self.origin.is_none() {
            return Err("使用回源密钥时需提供 --origin。".into());
        }
        let max = std::thread::available_parallelism().map_or(1, |n| n.get().min(32));
        if !(1..=10_000).contains(&limits.slice_cpu_ms)
            || !(1..=30_000).contains(&limits.slice_wall_ms)
        {
            return Err("每片 CPU 预算需为 1–10000 毫秒，实际用时上限为 1–30000 毫秒。".into());
        }
        if !(1..=max).contains(&limits.threads)
            || !(1..=128).contains(&limits.capacity)
            || !(1..=100_000_000).contains(&limits.max_budget)
            || !(1..=200).contains(&limits.max_results)
        {
            return Err(format!(
                "线程数需为 1–{max}，并发数为 1–128，扫描数为 1–100000000，结果数为 1–200。"
            ));
        }
        let host = match self.origin.as_deref() {
            Some(_) if limits.simulate_eight => {
                return Err("八席模拟仅供本机压测，不能与 --origin 同用。".into());
            }
            Some(origin) => Some(public_host(origin)?),
            None => None,
        };
        let proxy_secret = self.secret_file.as_deref().map(read_secret).transpose()?;
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(limits.threads)
            .thread_name(|n| format!("spire-search-{n}"))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(Service {
            bind,
            default_version: self
                .default_version
                .unwrap_or(spirelens::catalog::Version::Beta115),
            proxy_secret,
            host,
            origin: self.origin,
            slots: Arc::new(Semaphore::new(limits.capacity)),
            inspect_slots: Arc::new(Semaphore::new((limits.threads * 4).clamp(4, 16))),
            cache: Cache::open(self.cache_mb.unwrap_or(64), self.cache_file)?,
            jobs: AtomicUsize::new(0),
            flights: Flights::new(limits.capacity),
            limits,
            pool,
        }))
    }
}

fn allowed_ip(ip: Ipv4Addr) -> bool {
    ip == Ipv4Addr::LOCALHOST || ip.is_private() || matches!(ip.octets(), [100, 64..=127, _, _])
}

fn read_secret(path: &Path) -> Result<[u8; 64], String> {
    use std::io::Read;
    let mut bytes = Vec::with_capacity(67);
    let file = std::fs::File::open(path).map_err(|_| "无法读取回源密钥文件。")?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("回源密钥必须保存在普通文件中。".into());
    }
    file.take(67)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取回源密钥文件。")?;
    let key = bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(&bytes);
    if key.len() != 64
        || !key
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err("回源密钥需为 64 位小写十六进制文本。".into());
    }
    Ok(key.try_into().expect("checked key length"))
}

fn public_host(origin: &str) -> Result<String, String> {
    let error = "--origin 需要完整 HTTPS 站点地址，例如 https://seeds.example.com，不含路径、查询或末尾斜杠";
    let uri: Uri = origin.parse().map_err(|_| error)?;
    let host = uri.authority().ok_or(error)?.as_str();
    if origin != format!("https://{host}")
        || host.contains(['@', '*'])
        || uri.host().is_none_or(str::is_empty)
    {
        return Err(error.into());
    }
    Ok(host.into())
}

pub struct Service {
    pub limits: Limits,
    pub default_version: spirelens::catalog::Version,
    pub bind: Ipv4Addr,
    proxy_secret: Option<[u8; 64]>,
    origin: Option<String>,
    host: Option<String>,
    slots: Arc<Semaphore>,
    inspect_slots: Arc<Semaphore>,
    pool: rayon::ThreadPool,
    pub cache: Option<Cache>,
    jobs: AtomicUsize,
    flights: Flights,
}
pub type App = Option<Arc<Service>>;
pub type Sender = mpsc::Sender<Result<String, Infallible>>;

pub fn allowed(app: &App, headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    if headers.get_all(header::HOST).iter().count() != 1
        || headers.get_all(header::ORIGIN).iter().count() > 1
    {
        return false;
    }
    let origin = headers.get(header::ORIGIN);
    match app {
        Some(service) if service.host.is_some() => {
            service.host.as_deref() == Some(host)
                && origin.is_none_or(|o| o.to_str().ok() == service.origin.as_deref())
                && service.proxy_secret.as_ref().is_none_or(|secret| {
                    let mut values = headers.get_all(PROXY_HEADER).iter();
                    values.next().is_some_and(|v| {
                        bool::from(secret.as_slice().ct_eq(v.as_bytes())) && values.next().is_none()
                    })
                })
        }
        _ => {
            let Ok(addr) = host.parse::<axum::http::uri::Authority>() else {
                return false;
            };
            addr.host() == "127.0.0.1"
                && !host.contains('@')
                && origin.is_none_or(|o| o == format!("http://{host}").as_str())
        }
    }
}

impl Service {
    pub fn reserve(&self) -> Option<OwnedSemaphorePermit> {
        self.slots.clone().try_acquire_owned().ok()
    }
    pub fn reserve_inspection(&self) -> Option<OwnedSemaphorePermit> {
        self.inspect_slots.clone().try_acquire_owned().ok()
    }

    /// A branch search can be as expensive as a scan slice. Keep it off
    /// the I/O executor and retain its admission slot even on disconnect.
    pub async fn inspect_route(
        &self,
        query: spirelens::search::DetailedInspection,
        slot: Arc<OwnedSemaphorePermit>,
    ) -> Result<serde_json::Value, String> {
        let (send, receive) = oneshot::channel();
        let simulation = self.limits.simulate_eight;
        self.pool.spawn_fifo(move || {
            let _slot = slot;
            if !send.is_closed()
                && let Ok(value) = catch_unwind(AssertUnwindSafe(|| {
                    query.inspect_for_simulation(simulation)
                }))
            {
                let _ = send.send(value);
            }
        });
        receive
            .await
            .map_err(|_| "路线分析中断，请稍后重试。".to_owned())?
    }
    pub fn prepare(&self, mut q: Query) -> Result<Scan, String> {
        // A detailed explanation may include evidence for every seat of
        // every predicate. Bound fan-out by serving it only on /api/inspect.
        if q.spec.is_some() {
            q.compact = true;
        }
        if q.workers != 0 {
            return Err("服务统一分配 CPU，请将 workers 设为 0 或省略。".into());
        }
        if q.budget > self.limits.max_budget || q.limit > self.limits.max_results {
            return Err(format!(
                "每次最多扫描 {} 颗种子，返回 {} 条，之后可续搜。",
                self.limits.max_budget, self.limits.max_results
            ));
        }
        Scan::new(q, self.limits.simulate_eight)
            .map(|s| s.with_time_limits(self.limits.slice_cpu_ms, self.limits.slice_wall_ms))
    }

    pub fn start(
        self: Arc<Self>,
        permit: OwnedSemaphorePermit,
        scan: Scan,
        tx: Sender,
    ) -> Option<&'static str> {
        let key = self.cache.as_ref().map(|_| cache::search_key(&scan));
        let (output, slot, source) = if let Some(pool) = key.filter(|_| scan.can_reuse()) {
            let Some(out) = self
                .flights
                .subscribe(cache::flight_key(pool, &scan), tx, permit)
                .ok()?
            else {
                return Some("joined");
            };
            (out, None, "leader")
        } else {
            (Output::Direct(tx), Some(permit), "direct")
        };
        tokio::spawn(async move {
            let _slot = slot;
            self.run(scan, output, key).await;
        });
        Some(source)
    }

    /// At most one queued slice per independent scan. A slow HTTP reader waits in an
    /// async task and cannot block a CPU worker. The permit bounds both the
    /// number of queued scans and the size of outstanding result buffers.
    async fn run(self: Arc<Self>, mut scan: Scan, tx: Output, key: Option<cache::Key>) {
        struct Active<'a>(&'a AtomicUsize);
        impl Drop for Active<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::Relaxed);
            }
        }
        self.jobs.fetch_add(1, Ordering::Relaxed);
        let _active = Active(&self.jobs);
        if let (Some(cache), Some(key)) = (&self.cache, key)
            && scan.can_reuse()
        {
            let codes = cache.select(&key, scan.request().limit);
            if !codes.is_empty() {
                let (send, recv) = oneshot::channel();
                let stream = tx.clone();
                self.pool.spawn_fifo(move || {
                    if stream.closed() {
                        return;
                    }
                    if let Ok(value) = catch_unwind(AssertUnwindSafe(|| {
                        scan.reuse(&codes);
                        scan
                    })) {
                        let _ = send.send(value);
                    }
                });
                let Ok(updated) = recv.await else { return };
                scan = updated;
            }
        }
        let initial = scan.initial();
        let benchmark = initial.simulation;
        let mut first_queue_us = None;
        let mut total_queue_us = 0;
        if !tx.send(line(&initial)).await || initial.done {
            return;
        }
        while !tx.closed() {
            let (send, recv) = oneshot::channel();
            let active = self.jobs.load(Ordering::Relaxed);
            let parallel = active < self.limits.threads;
            let stream = tx.clone();
            let submitted = benchmark.then(Instant::now);
            self.pool.spawn_fifo(move || {
                let queued = submitted.map(|at| at.elapsed().as_micros());
                if stream.closed() {
                    return;
                }
                // A failed query closes only its own stream.
                let slice = catch_unwind(AssertUnwindSafe(|| {
                    let progress = scan.advance(parallel);
                    (scan, progress, queued)
                }));
                if let Ok(value) = slice {
                    let _ = send.send(value);
                }
            });
            let Ok((next, progress, queued)) = recv.await else {
                let _ = tx
                    .send("{\"error\":\"计算中断，请从上次断点继续。\"}\n".into())
                    .await;
                break;
            };
            scan = next;
            if let Some(micros) = queued {
                first_queue_us.get_or_insert(micros);
                total_queue_us += micros;
            }
            if let Some(p) = progress {
                if let (Some(cache), Some(key)) = (&self.cache, key) {
                    cache.remember(key, &p.results);
                }
                let message = if let Some(first_queue_us) = first_queue_us.filter(|_| p.done) {
                    // Only the final, explicitly simulated record includes timing.
                    // The first and cumulative waits exclude socket backpressure.
                    #[derive(Serialize)]
                    struct Timed<'a> {
                        #[serde(flatten)]
                        progress: &'a Progress,
                        first_queue_us: u128,
                        total_queue_us: u128,
                    }
                    serde_json::to_string(&Timed {
                        progress: &p,
                        first_queue_us,
                        total_queue_us,
                    })
                    .expect("serializable timing")
                        + "\n"
                } else {
                    line(&p)
                };
                if !tx.send(message).await || p.done {
                    break;
                }
            }
        }
    }
}

pub fn line(progress: &Progress) -> String {
    serde_json::to_string(progress).expect("serializable progress") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn disconnected_inspection_cannot_free_a_queued_slot_early() {
        use std::time::Duration;
        let mut options = Options::default();
        options.limits.threads = 1;
        options.cache_mb = Some(0);
        let service = options.build().unwrap();
        let held: Vec<_> = (0..3)
            .map(|_| service.reserve_inspection().unwrap())
            .collect();
        let slot = Arc::new(service.reserve_inspection().unwrap());
        let (entered, wait) = oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        service.pool.spawn_fifo(move || {
            let _ = entered.send(());
            let _ = blocked.recv_timeout(Duration::from_secs(5));
        });
        wait.await.unwrap();
        let query = serde_json::from_value(serde_json::json!({"seed":"MAP14",
            "party":{"version":"0.115.0","players":["Ironclad"]},"route":{"path":["3333"]}}))
        .unwrap();
        // Queue the request, then drop its future before the worker can start.
        tokio::select! {
            biased;
            _=service.inspect_route(query,slot)=>panic!("all CPU workers should be busy"),
            _=tokio::task::yield_now()=>{}
        }
        assert!(service.reserve_inspection().is_none());
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            while service.reserve_inspection().is_none() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        drop(held);
        assert_eq!(service.inspect_slots.available_permits(), 4);
    }
    #[test]
    fn inspections_and_searches_are_bounded_independently() {
        let mut options = Options::default();
        options.limits.threads = 1;
        options.limits.capacity = 1;
        let service = options.build().unwrap();
        let search = service.reserve().unwrap();
        let mut inspections: Vec<_> = (0..4)
            .map(|_| service.reserve_inspection().unwrap())
            .collect();
        assert!(service.reserve_inspection().is_none());
        assert!(service.reserve().is_none());
        inspections.pop();
        assert!(service.reserve_inspection().is_some());
        drop(search);
        assert!(service.reserve().is_some());
    }
    #[test]
    fn private_addresses_only() {
        for addr in [
            "127.0.0.1",
            "10.0.0.2",
            "172.16.0.2",
            "172.31.2.8",
            "192.168.2.3",
            "100.64.0.1",
            "100.127.255.254",
        ] {
            assert!(allowed_ip(addr.parse().unwrap()), "{addr}");
        }
        for addr in [
            "0.0.0.0",
            "127.0.0.2",
            "8.8.8.8",
            "172.15.4.1",
            "172.32.4.1",
            "100.63.255.255",
            "100.128.0.1",
            "169.254.12.2",
            "224.1.1.1",
            "255.255.255.255",
        ] {
            assert!(!allowed_ip(addr.parse().unwrap()), "{addr}");
        }
    }
    #[test]
    fn public_origin_has_no_userinfo_path_or_query() {
        for value in ["https://seed.example.org", "https://seed.example.org:8443"] {
            assert!(public_host(value).is_ok());
        }
        for value in [
            "http://test",
            "test",
            "https://user@host",
            "https://host/",
            "https://host/x",
            "https://host?x=y",
            "https://*.example.org",
        ] {
            assert!(public_host(value).is_err(), "{value}");
        }
    }
}
