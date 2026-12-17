//! Service-only caches. Store seeds, never search bodies or client identities.
//! A pool entry is re-evaluated against the effective query before it is used.
use axum::body::Bytes;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spirelens::{
    catalog::{Party, RELEASES},
    query::{Kind, Rule},
    rng::ALPHABET,
    search::Scan,
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, mpsc},
    time::Duration,
};

pub type Key = [u8; 32];
pub type Code = [u8; 12];
type Pool = VecDeque<Code>;
type Pools = Arc<Mutex<Lru<Pool>>>;
pub const POOL_SIZE: usize = 32;
// Includes two tree nodes, the pool header and reserved space for 32 codes.
const ENTRY: usize = 1024;
const MIB: usize = 1 << 20;
const SCHEMA: u8 = 1;
static ENGINE: LazyLock<Key> = LazyLock::new(|| {
    let mut hash = Sha256::new();
    hash.update(env!("CARGO_PKG_VERSION"));
    hash.update([SCHEMA]);
    hash.update(include_bytes!("../data/effects115.json"));
    // Increment with spec semantics between releases. Hash the published
    // data itself, never compile the Rust sources into a shipped binary.
    hash.update(b"spec-2-effects-2-path-1");
    serde_json::to_writer(&mut hash, &spirelens::effects::catalog()).unwrap();
    for release in RELEASES {
        serde_json::to_writer(&mut hash, &release).unwrap();
        serde_json::to_writer(&mut hash, release.version.data()).unwrap();
    }
    hash.finalize().into()
});

fn digest<T: Serialize>(input: T) -> Key {
    let mut hash = Sha256::new();
    serde_json::to_writer(&mut hash, &input).expect("serializable cache input");
    hash.finalize().into()
}

fn team(p: &Party) -> Key {
    let seats: Vec<_> = p
        .players
        .iter()
        .enumerate()
        .map(|(i, hero)| (hero, p.pick(i), p.card_unlocks.get(i).copied().unwrap_or(3)))
        .collect();
    digest((
        *ENGINE,
        p.version,
        seats,
        p.ascension,
        p.shop_after.unwrap_or(1),
    ))
}

fn condition(r: &Rule) -> Key {
    use Kind::*;
    if matches!(r.kind, All | Any | Players | Not) {
        let mut children: Vec<Key> = r.children.iter().map(condition).collect();
        children.sort_unstable();
        children.dedup();
        return digest((r.kind, if r.kind == Players { r.min } else { 1 }, children));
    }
    let act = if matches!(
        r.kind,
        Ancient | Boss | Chest | Event | EventStatic | Enemy | Elite
    ) {
        r.act
    } else {
        1
    };
    let tier = if r.kind == Relic { r.tier.as_str() } else { "" };
    digest((
        r.kind,
        &r.value,
        act,
        r.who,
        r.from,
        r.to,
        tier,
        r.max_price,
        r.on_sale,
    ))
}

pub fn search_key(scan: &Scan) -> Key {
    let r = scan.request();
    digest((
        team(&r.party),
        condition(&r.filter),
        r.spec.as_ref().map(|s| s.raw()),
    ))
}
pub fn inspect_key(q: &spirelens::search::DetailedInspection, seed: &str) -> Key {
    digest((
        team(&q.party),
        seed,
        q.details,
        &q.route,
        q.spec.as_ref().map(|s| s.raw()),
    ))
}

// Response format, group traversal order and stopping thresholds affect the
// stream but not pool membership. Distinct cursors never join this map.
pub fn flight_key(pool: Key, scan: &Scan) -> Key {
    let q = scan.request();
    digest((pool, q.limit, q.budget, q.compact, scan.groups()))
}

struct Entry<T> {
    value: T,
    charge: usize,
    when: u64,
}
struct Lru<T> {
    items: BTreeMap<Key, Entry<T>>,
    order: BTreeSet<(u64, Key)>,
    tick: u64,
    used: usize,
    max: usize,
    count: usize,
}
impl<T> Lru<T> {
    fn new(max: usize, count: usize) -> Self {
        Self {
            items: BTreeMap::new(),
            order: BTreeSet::new(),
            tick: 0,
            used: 0,
            max,
            count,
        }
    }
    fn get(&mut self, key: &Key) -> Option<&mut T> {
        let entry = self.items.get_mut(key)?;
        self.order.remove(&(entry.when, *key));
        self.tick += 1;
        entry.when = self.tick;
        self.order.insert((entry.when, *key));
        Some(&mut entry.value)
    }
    fn insert(&mut self, key: Key, value: T, charge: usize) {
        if charge > self.max || self.count == 0 {
            return;
        }
        if let Some(old) = self.items.remove(&key) {
            self.used -= old.charge;
            self.order.remove(&(old.when, key));
        }
        while self.used + charge > self.max || self.items.len() >= self.count {
            let (_, old) = self.order.pop_first().expect("LRU accounting");
            self.used -= self.items.remove(&old).unwrap().charge;
        }
        self.used += charge;
        self.tick += 1;
        self.order.insert((self.tick, key));
        self.items.insert(
            key,
            Entry {
                value,
                charge,
                when: self.tick,
            },
        );
    }
}

pub struct Cache {
    seeds: Pools,
    details: Mutex<Lru<Bytes>>,
    dirty: Option<mpsc::SyncSender<()>>,
}
impl Cache {
    pub fn open(mb: usize, file: Option<PathBuf>) -> Result<Option<Self>, String> {
        if mb > 128 {
            return Err("--cache-mb 允许 0–128 MiB，0 关闭缓存。".into());
        }
        if mb == 0 {
            return Ok(None);
        }
        let size = mb * MIB;
        // Leave headroom for bookkeeping and a bounded disk snapshot.
        let pools = || Lru::new(size / 3, size / 3 / ENTRY);
        let mut initial = pools();
        if let Some(path) = &file {
            if path.file_name().is_none() {
                return Err("请指定有效的种子缓存文件路径。".into());
            }
            if let Err(e) = restore(path, &mut initial, size) {
                if e.kind() != io::ErrorKind::NotFound {
                    eprintln!("种子缓存不可用或版本不一致，本次从空缓存启动。");
                }
                initial = pools();
            }
        }
        let seeds = Arc::new(Mutex::new(initial));
        let dirty = if let Some(path) = file {
            let state = seeds.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("seed-cache".into())
                .spawn(move || {
                    let mut failed = false;
                    while rx.recv().is_ok() {
                        let error = persist(&path, &state, size).is_err();
                        if error && !failed {
                            eprintln!("无法写入种子缓存，继续使用内存。");
                        }
                        failed = error;
                        // Coalesce writes. A stream of distinct queries cannot
                        // cause a large snapshot to be written on every hit.
                        let entries = state.lock().unwrap().items.len();
                        let interval = if failed {
                            60
                        } else {
                            (1 + entries as u64 / 256).min(60)
                        };
                        std::thread::sleep(Duration::from_secs(interval));
                    }
                })
                .map_err(|e| e.to_string())?;
            Some(tx)
        } else {
            None
        };
        Ok(Some(Self {
            seeds,
            details: Mutex::new(Lru::new((size / 2).min(32 * MIB), 5000)),
            dirty,
        }))
    }
    pub fn select(&self, key: &Key, limit: usize) -> Vec<Code> {
        let mut pools = self.seeds.lock().unwrap();
        let Some(pool) = pools.get(key) else {
            return Vec::new();
        };
        let hits = pool.iter().take(limit).copied().collect();
        let rotate = if limit >= pool.len() { 1 } else { limit };
        pool.rotate_left(rotate);
        hits
    }
    pub fn remember(&self, key: Key, rows: &[serde_json::Value]) {
        if rows.is_empty() {
            return;
        }
        let mut pools = self.seeds.lock().unwrap();
        let mut changed = false;
        for row in rows {
            let Some(code) = row["seed"].as_str().and_then(as_code) else {
                continue;
            };
            if !pools.items.contains_key(&key) {
                pools.insert(key, Pool::with_capacity(POOL_SIZE), ENTRY);
            }
            let pool = pools.get(&key).unwrap();
            if !pool.contains(&code) {
                if pool.len() == POOL_SIZE {
                    pool.pop_front();
                }
                pool.push_back(code);
                changed = true;
            }
        }
        drop(pools);
        if changed && let Some(tx) = &self.dirty {
            let _ = tx.try_send(());
        }
    }
    pub fn inspect(&self, key: &Key) -> Option<Bytes> {
        self.details
            .lock()
            .unwrap()
            .get(key)
            .map(|bytes| bytes.clone())
    }
    pub fn keep_inspection(&self, key: Key, bytes: Bytes) {
        let charge = bytes.len() + 512;
        self.details.lock().unwrap().insert(key, bytes, charge);
    }
}

fn as_code(code: &str) -> Option<Code> {
    if !code.bytes().all(|ch| ALPHABET.contains(&ch)) {
        return None;
    }
    code.as_bytes().try_into().ok()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    schema: u8,
    engine: Key,
    entries: usize,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    key: Key,
    seeds: Vec<String>,
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn restore(path: &Path, pools: &mut Lru<Pool>, cap: usize) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > cap as u64 {
        return Err(invalid());
    }
    let mut input = BufReader::new(File::open(path)?.take(cap as u64 + 1));
    let mut buf = String::new();
    let mut hash = Sha256::new();
    let mut read_line = |s: &mut String| -> io::Result<()> {
        s.clear();
        (&mut input).take(ENTRY as u64).read_line(s)?;
        if !s.ends_with('\n') {
            return Err(invalid());
        }
        hash.update(s.as_bytes());
        Ok(())
    };
    read_line(&mut buf)?;
    let header: Header = serde_json::from_str(&buf)?;
    if header.schema != SCHEMA || header.engine != *ENGINE || header.entries > pools.count {
        return Err(invalid());
    }
    for _ in 0..header.entries {
        read_line(&mut buf)?;
        let record: Record = serde_json::from_str(&buf)?;
        if record.seeds.is_empty()
            || record.seeds.len() > POOL_SIZE
            || pools.items.contains_key(&record.key)
        {
            return Err(invalid());
        }
        let mut pool = Pool::with_capacity(POOL_SIZE);
        for s in record.seeds {
            let code = as_code(&s).ok_or_else(invalid)?;
            if pool.contains(&code) {
                return Err(invalid());
            }
            pool.push_back(code);
        }
        pools.insert(record.key, pool, ENTRY);
    }
    buf.clear();
    (&mut input).take(256).read_line(&mut buf)?;
    let checksum: Key = serde_json::from_str(&buf)?;
    if !buf.ends_with('\n')
        || checksum != Key::from(hash.finalize())
        || !input.fill_buf()?.is_empty()
    {
        return Err(invalid());
    }
    Ok(())
}

fn persist(path: &Path, state: &Pools, cap: usize) -> io::Result<()> {
    if path.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
        return Err(invalid());
    }
    let snapshot: Vec<_> = {
        let pools = state.lock().unwrap();
        pools
            .order
            .iter()
            .map(|(_, key)| (*key, pools.items[key].value.clone()))
            .collect()
    };
    let tmp = path.with_file_name(format!(".spirelens-{:016x}.tmp", rand::random::<u64>()));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let f = options.open(&tmp)?;
    let save = (|| -> io::Result<()> {
        let mut out = BufWriter::new(f);
        let mut hash = Sha256::new();
        let mut left = cap;
        let mut write_line = |line: String| -> io::Result<()> {
            left = left.checked_sub(line.len() + 1).ok_or_else(invalid)?;
            hash.update(line.as_bytes());
            hash.update(b"\n");
            writeln!(out, "{line}")
        };
        write_line(serde_json::to_string(&Header {
            schema: SCHEMA,
            engine: *ENGINE,
            entries: snapshot.len(),
        })?)?;
        for (key, pool) in snapshot {
            let seeds = pool
                .into_iter()
                .map(|v| String::from_utf8(v.to_vec()).unwrap())
                .collect();
            write_line(serde_json::to_string(&Record { key, seeds })?)?;
        }
        let footer = serde_json::to_string(&Key::from(hash.finalize()))?;
        if footer.len() + 1 > left {
            return Err(invalid());
        }
        writeln!(out, "{footer}")?;
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        fs::rename(&tmp, path)?;
        #[cfg(unix)]
        File::open(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?
        .sync_all()?;
        Ok(())
    })();
    if save.is_err() {
        let _ = fs::remove_file(tmp);
    }
    save
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bounded_lru_evicts_by_touch_bytes_and_count() {
        let mut lru = Lru::new(20, 2);
        lru.insert([1; 32], "one", 6);
        lru.insert([2; 32], "two", 6);
        assert_eq!(lru.get(&[1; 32]).unwrap(), &"one");
        lru.insert([3; 32], "three", 6);
        assert!(lru.get(&[2; 32]).is_none());
        lru.insert([1; 32], "new", 15);
        assert_eq!(lru.used, 15);
        assert_eq!(lru.order.len(), 1);
        assert!(lru.get(&[3; 32]).is_none());
        lru.insert([4; 32], "too large", 21);
        assert_eq!(lru.used, 15);
        assert!(lru.get(&[4; 32]).is_none());
    }
    #[test]
    fn churn_does_not_grow_the_pools_or_snapshot() {
        let store = Cache::open(1, None).unwrap().unwrap();
        let rows: Vec<_> = (0..100)
            .map(|i| json!({"seed":format!("{i:012}")}))
            .collect();
        let f = std::env::temp_dir().join(format!(
            "spirelens-check-{:016x}.jsonl",
            rand::random::<u64>()
        ));
        for i in 0..2_000 {
            store.remember(digest(i), &rows);
            store.keep_inspection(digest(i), Bytes::from(vec![0; 8192]));
        }
        let seeds = store.seeds.lock().unwrap();
        assert_eq!(seeds.items.len(), MIB / 3 / ENTRY);
        assert_eq!(seeds.items.len(), seeds.order.len());
        assert!(seeds.used <= seeds.max);
        drop(seeds);
        assert!(store.select(&digest(0), 10).is_empty());
        let last = store.select(&digest(1999), 100);
        assert_eq!(last.len(), POOL_SIZE);
        assert_eq!(last[0], *b"000000000068");
        assert!(store.inspect(&digest(0)).is_none());
        assert!(store.inspect(&digest(1999)).is_some());
        persist(&f, &store.seeds, MIB).unwrap();
        assert!(f.metadata().unwrap().len() <= MIB as u64);
        // A failed small-cap write must preserve the prior good snapshot.
        assert!(persist(&f, &store.seeds, 100).is_err());
        let mut restored = Lru::new(MIB / 3, MIB / 3 / ENTRY);
        restore(&f, &mut restored, MIB).unwrap();
        assert_eq!(restored.items.len(), MIB / 3 / ENTRY);
        fs::remove_file(&f).unwrap();
    }
    #[test]
    fn pool_identity_includes_semantics_not_transport() {
        let key = |v| search_key(&Scan::new(serde_json::from_value(v).unwrap(), false).unwrap());
        let mut base = json!({"party":{"version":"0.115.0","players":["Ironclad","Silent"]},
            "filter":{"kind":"all","children":[{"kind":"map","value":"Overgrowth"},
            {"kind":"event","value":"UnrestSite","to":5}]}});
        let k = key(base.clone());
        base["limit"] = json!(1);
        base["budget"] = json!(1);
        base["compact"] = json!(true);
        base["fresh"] = json!(true);
        base["start"] = json!("ZZZZZZZZZZZZ");
        base["party"]["picks"] = json!(["", ""]);
        base["party"]["card_unlocks"] = json!([3, 3]);
        base["party"]["shop_after"] = json!(1);
        base["filter"]["children"].as_array_mut().unwrap().reverse();
        assert_eq!(key(base.clone()), k);
        for (path, change) in [
            ("/party/version", json!("0.113.1")),
            ("/party/players", json!(["Silent", "Ironclad"])),
            ("/party/picks", json!(["golden_pearl", ""])),
            ("/party/card_unlocks", json!([2, 3])),
            ("/party/shop_after", json!(0)),
            ("/filter/children/0/kind", json!("eventstatic")),
            ("/filter/children/0/to", json!(6)),
            ("/filter/kind", json!("any")),
        ] {
            let mut other = base.clone();
            *other.pointer_mut(path).unwrap() = change;
            assert_ne!(key(other), k);
        }
    }
}
