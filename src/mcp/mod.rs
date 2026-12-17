//! Local stdio transport. One client per process. There is deliberately no
//! HTTP listener, filesystem access, game detection or selectable executable.
mod catalogue;
mod guide;
mod tools;

use crate::search::Scan;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read, Write},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

const MAX_LINE: usize = 64 * 1024;
const MODERN: &str = "2026-07-28";
const VERSIONS: [&str; 5] = [
    MODERN,
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
const VERSION_FIELD: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_FIELD: &str = "io.modelcontextprotocol/clientCapabilities";
const INFO_FIELD: &str = "io.modelcontextprotocol/clientInfo";
const INSTRUCTIONS: &str = "本机离线查询，支持 1–4 人。先用 sts2_catalog 核对版本和 ID。搜种、分析、生成路线时使用相同版本、席位和领取设置。实际走法还取决于房间和队伍状态。";
static NAMES: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../data/zh.json")).expect("invalid translation table")
});

static ALIASES: LazyLock<BTreeMap<String, &'static str>> = LazyLock::new(|| {
    NAMES
        .iter()
        .map(|(k, v)| (k.replace('_', "").to_ascii_uppercase(), v.as_str()))
        .collect()
});

fn name(id: &str) -> &str {
    match id {
        "yes" => "掉落药水",
        "no" => "不掉药水",
        _ => {
            let base = id.split('.').next().unwrap_or(id);
            NAMES
                .get(base)
                .or_else(|| NAMES.get(id))
                .map(String::as_str)
                .or_else(|| {
                    ALIASES
                        .get(&base.replace('_', "").to_ascii_uppercase())
                        .copied()
                })
                .unwrap_or(base)
        }
    }
}

fn implementation() -> Value {
    json!({"name":"spirelens","version":env!("CARGO_PKG_VERSION")})
}
fn capabilities() -> Value {
    json!({"tools":{"listChanged":false}})
}
fn identifier(v: &Value) -> bool {
    v.is_string() || v.is_i64() || v.is_u64()
}
fn client_info(v: &Value) -> bool {
    v["name"].is_string() && v["version"].is_string()
}
fn write_message(message: Value) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(&message)?;
    bytes.push(b'\n');
    let mut out = io::stdout().lock();
    out.write_all(&bytes)?;
    out.flush()
}
fn error(id: &Value, code: i32, message: &str) -> io::Result<()> {
    write_message(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
}
fn invalid(id: &Value) -> io::Result<()> {
    error(id, -32602, "Invalid params")
}
fn respond(id: &Value, modern: bool, mut value: Value) -> io::Result<()> {
    if modern {
        value["resultType"] = json!("complete");
    }
    write_message(json!({"jsonrpc":"2.0","id":id,"result":value}))
}
fn tool_result(id: &Value, modern: bool, data: Result<Value, String>) -> io::Result<()> {
    let result = match data {
        Ok(v) => {
            let failed = v.get("error").is_some_and(Value::is_string);
            json!({"content":[{"type":"text","text":v.to_string()}],"structuredContent":v,"isError":failed})
        }
        Err(message) => json!({"content":[{"type":"text","text":message}],"isError":true}),
    };
    respond(id, modern, result)
}

#[derive(Default)]
struct State {
    cancelled: AtomicBool,
    finished: AtomicBool,
}
struct Active {
    id: Value,
    state: Arc<State>,
    thread: JoinHandle<io::Result<()>>,
}
impl Active {
    fn start(
        id: Value,
        modern: bool,
        mut scan: Box<Scan>,
        token: Option<Value>,
    ) -> io::Result<Self> {
        let state = Arc::new(State::default());
        let shared = state.clone();
        let request_id = id.clone();
        let thread = thread::Builder::new()
            .name("spirelens-mcp-search".into())
            .spawn(move || {
                let mut hits = Vec::new();
                let mut last = 0;
                let total = scan.request().budget;
                let mut hints = scan.initial().bottlenecks;
                while !shared.cancelled.load(Ordering::Acquire) {
                    let Some(mut update) = scan.advance(false) else {
                        continue;
                    };
                    hits.append(&mut update.results);
                    if shared.cancelled.load(Ordering::Acquire) {
                        break;
                    }
                    if update.done {
                        if update.ranking.is_some() {
                            hits.sort_by(|a, b| {
                                b["score"]
                                    .as_u64()
                                    .cmp(&a["score"].as_u64())
                                    .then_with(|| a["seed"].as_str().cmp(&b["seed"].as_str()))
                            });
                        }
                        update.bottlenecks = std::mem::take(&mut hints);
                        update.results = hits;
                        let payload = serde_json::to_value(&update)?;
                        // Allow a client that immediately sends the continuation
                        // after reading this response to reuse the single slot.
                        shared.finished.store(true, Ordering::Release);
                        if shared.cancelled.load(Ordering::Acquire) {
                            break;
                        }
                        return tool_result(&request_id, modern, Ok(payload));
                    }
                    if let Some(t) = &token
                        && update.scanned > last
                    {
                        last = update.scanned;
                        write_message(json!({"jsonrpc":"2.0","method":"notifications/progress",
                        "params":{"progressToken":t,"progress":last,"total":total}}))?;
                    }
                }
                Ok(())
            })?;
        Ok(Self { id, state, thread })
    }
    fn cancel(&self) {
        self.state.cancelled.store(true, Ordering::Release);
    }
    fn join(self) -> io::Result<()> {
        self.thread
            .join()
            .map_err(|_| io::Error::other("search thread failed"))?
    }
}

#[derive(Default, PartialEq)]
enum Legacy {
    #[default]
    New,
    Initializing,
    Ready,
}
#[derive(Default)]
struct Session {
    legacy: Legacy,
    active: Option<Active>,
}
impl Session {
    fn reap(&mut self) -> io::Result<()> {
        if self.active.as_ref().is_some_and(|a| {
            a.state.finished.load(Ordering::Acquire)
                || a.state.cancelled.load(Ordering::Acquire)
                || a.thread.is_finished()
        }) {
            self.active.take().unwrap().join()?;
        }
        Ok(())
    }

    fn dispatch(&mut self, message: Value) -> io::Result<()> {
        self.reap()?;
        let id = &message["id"];
        let method = message.get("method").and_then(Value::as_str);
        if message["jsonrpc"] != "2.0"
            || method.is_none()
            || message.get("id").is_some_and(|v| !identifier(v))
        {
            return error(&Value::Null, -32600, "Invalid Request");
        }
        let method = method.unwrap();
        let params = &message["params"];
        if message.get("id").is_none() {
            match method {
                "notifications/initialized" if self.legacy == Legacy::Initializing => {
                    self.legacy = Legacy::Ready
                }
                "notifications/cancelled" => {
                    if let Some(active) = &self.active
                        && params["requestId"] == active.id
                    {
                        active.cancel();
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        if self.active.as_ref().is_some_and(|a| a.id == *id) {
            return error(&Value::Null, -32600, "Duplicate request id");
        }
        if message.get("params").is_some_and(|p| !p.is_object())
            || params.get("_meta").is_some_and(|m| !m.is_object())
        {
            return invalid(id);
        }
        let meta = &params["_meta"];
        let modern = meta.get(VERSION_FIELD).is_some()
            || meta.get(CAPABILITIES_FIELD).is_some()
            || meta.get(INFO_FIELD).is_some()
            || method == "server/discover";
        if modern {
            let Some(version) = meta[VERSION_FIELD].as_str() else {
                return invalid(id);
            };
            if !meta[CAPABILITIES_FIELD].is_object()
                || meta.get(INFO_FIELD).is_some_and(|i| !client_info(i))
            {
                return invalid(id);
            }
            if version != MODERN {
                return write_message(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32022,
                    "message":"Unsupported protocol version","data":{"supported":[MODERN],"requested":version}}}));
            }
        } else if method == "initialize" {
            let Some(requested) = params["protocolVersion"].as_str() else {
                return invalid(id);
            };
            if self.legacy != Legacy::New
                || !params["capabilities"].is_object()
                || !client_info(&params["clientInfo"])
            {
                return invalid(id);
            }
            let version = if VERSIONS[1..].contains(&requested) {
                requested
            } else {
                VERSIONS[1]
            };
            self.legacy = Legacy::Initializing;
            return respond(
                id,
                false,
                json!({"protocolVersion":version,"capabilities":capabilities(),
                "serverInfo":implementation(),"instructions":INSTRUCTIONS}),
            );
        } else if self.legacy != Legacy::Ready && method != "ping" {
            return error(
                id,
                -32602,
                "Include MCP request metadata or finish legacy initialization",
            );
        }
        let token = meta.get("progressToken");
        if token.is_some_and(|t| !identifier(t)) {
            return invalid(id);
        }
        match method {
            "ping" => respond(id, modern, json!({})),
            "server/discover" => respond(
                id,
                true,
                json!({"supportedVersions":VERSIONS,
                "capabilities":capabilities(),"instructions":INSTRUCTIONS,
                "_meta":{"io.modelcontextprotocol/serverInfo":implementation()}}),
            ),
            "tools/list" => {
                if params.get("cursor").is_some_and(|c| c != "") {
                    return invalid(id);
                }
                let mut list = tools::list();
                if modern {
                    // The schema is identical for all callers of this binary.
                    // This metadata applies to tools/list only, never a seed result.
                    list["cacheScope"] = json!("public");
                    list["ttlMs"] = json!(300_000);
                }
                respond(id, modern, list)
            }
            "tools/call" => {
                let Some(name) = params["name"].as_str() else {
                    return invalid(id);
                };
                if !tools::NAMES.contains(&name) {
                    return error(id, -32602, "Unknown tool");
                }
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if !args.is_object() {
                    return invalid(id);
                }
                if name == "sts2_search" && self.active.is_some() {
                    return tool_result(
                        id,
                        modern,
                        Err("已有搜索在运行，请等待完成或取消后重试。".into()),
                    );
                }
                match tools::prepare(name, args) {
                    Err(e) => tool_result(id, modern, Err(e)),
                    Ok(tools::Job::Immediate(result)) => tool_result(id, modern, Ok(result)),
                    Ok(tools::Job::Search(scan)) => {
                        match Active::start(id.clone(), modern, scan, token.cloned()) {
                            Ok(active) => {
                                self.active = Some(active);
                                Ok(())
                            }
                            Err(_) => error(id, -32603, "Cannot start search"),
                        }
                    }
                }
            }
            _ => error(id, -32601, "Method not found"),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(active) = self.active.take() {
            active.cancel();
            let _ = active.join();
        }
    }
}

/// Read at most one bounded line at a time. Discard oversized frames without
/// retaining the remainder of the input or losing the next frame boundary.
pub fn serve() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut session = Session::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        let n = input
            .by_ref()
            .take((MAX_LINE + 1) as u64)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        if n > MAX_LINE {
            if line.last() != Some(&b'\n') {
                input.skip_until(b'\n')?;
            }
            error(&Value::Null, -32600, "Request exceeds 64 KiB")?;
            continue;
        }
        match serde_json::from_slice::<Value>(&line) {
            Ok(message) => session.dispatch(message)?,
            Err(_) => error(&Value::Null, -32700, "Parse error")?,
        }
    }
    Ok(())
}
