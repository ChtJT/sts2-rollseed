mod cache;
mod compression;
mod flight;
mod service;
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, FromRequest, Request, State, rejection::JsonRejection},
    http::{StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use spirelens::{
    catalog::{self, Version},
    install,
    search::{DetailedInspection as Inspection, Plan, Request as Query, max_workers},
};
use std::{io::Write, process::Command};
use tokio::sync::{Semaphore, mpsc};
use tokio_stream::wrappers::ReceiverStream;

static SEARCH: Semaphore = Semaphore::const_new(1);
fn error(status: StatusCode, message: impl ToString) -> Response {
    (status, Json(json!({"error":message.to_string()}))).into_response()
}
fn bad(message: impl ToString) -> Response {
    error(StatusCode::BAD_REQUEST, message)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Select {
    version: Option<Version>,
}

async fn catalog_json(
    State(app): State<service::App>,
    query: Result<axum::extract::Query<Select>, axum::extract::rejection::QueryRejection>,
) -> Response {
    let Ok(axum::extract::Query(query)) = query else {
        return bad("未提供该版本的规则，请选择可用版本。");
    };
    let detected = if app.is_none() {
        install::detect()
    } else {
        None
    };
    let version = query
        .version
        .or_else(|| detected.as_ref().and_then(|d| d.matched))
        .or_else(|| app.as_ref().map(|a| a.default_version))
        .unwrap_or_default();
    let release = version.release();
    let names: Value =
        serde_json::from_str(include_str!("../data/zh.json")).expect("invalid translations");
    Json(json!({"version":version,"branch":release.branch,"build":release.build,
        "versions":catalog::RELEASES,"detected":detected,"workers":max_workers(),"data":version.data(),
        "service":app.as_ref().map(|a| &a.limits),"compact_search":true,
        "seed_cache":app.as_ref().is_some_and(|a|a.cache.is_some()),
        "server_version":env!("CARGO_PKG_VERSION"),"spec_schema":2,
        "effects":(version==Version::Beta115).then(spirelens::effects::catalog),
        "detailed_rewards":version.detailed_rewards(),
        "names":names,"solo":catalog::options(false),"multi":catalog::options(true),"ancients":catalog::ANCIENTS})).into_response()
}
async fn inspect(
    State(app): State<service::App>,
    body: Result<Json<Inspection>, JsonRejection>,
) -> Response {
    let query = match body {
        Ok(Json(v)) => v,
        Err(e) => return bad(e.body_text()),
    };
    let simulation = app.as_ref().is_some_and(|s| s.limits.simulate_eight);
    if let Some(cache) = app.as_ref().and_then(|a| a.cache.as_ref()) {
        let code = match query.normalized_seed(simulation) {
            Ok(code) => code,
            Err(e) => return bad(e),
        };
        let key = cache::inspect_key(&query, &code);
        let (source, bytes) = if let Some(bytes) = cache.inspect(&key) {
            ("hit", bytes)
        } else {
            let value = match query.inspect_for_simulation(simulation) {
                Ok(v) => v,
                Err(e) => return bad(e),
            };
            let bytes =
                axum::body::Bytes::from(serde_json::to_vec(&value).unwrap().into_boxed_slice());
            cache.keep_inspection(key, bytes.clone());
            ("miss", bytes)
        };
        return (
            [
                ("content-type", "application/json"),
                ("x-spirelens-inspect", source),
            ],
            bytes,
        )
            .into_response();
    }
    match query.inspect_for_simulation(simulation) {
        Ok(v) => Json(v).into_response(),
        Err(e) => bad(e),
    }
}

async fn search(State(app): State<service::App>, req: Request) -> Response {
    // Reserve capacity before reading or decoding a body. Cached replies,
    // followers, new scans and continuations all use the same admission gate.
    let gzip = app.is_some() && compression::accepts_gzip(req.headers());
    let admission = if let Some(service) = app {
        let Some(permit) = service.reserve() else {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "同时筛选的房间已满，请稍后再试。",
            );
        };
        Some((service, permit))
    } else {
        None
    };
    let query = match Json::<Query>::from_request(req, &()).await {
        Ok(Json(v)) => v,
        Err(e) => return bad(e.body_text()),
    };
    let (tx, rx) = mpsc::channel(2);
    let source = if let Some((service, permit)) = admission {
        let scan = match service.prepare(query) {
            Ok(v) => v,
            Err(e) => return bad(e),
        };
        let Some(mode) = service.start(permit, scan, tx) else {
            return error(StatusCode::TOO_MANY_REQUESTS, "计算队列已满，请稍后再试。");
        };
        mode
    } else {
        let Ok(permit) = SEARCH.try_acquire() else {
            return error(StatusCode::CONFLICT, "已有任务，请稍后再试。");
        };
        let plan = match Plan::new(query) {
            Ok(v) => v,
            Err(e) => return bad(e),
        };
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            plan.execute(
                |batch| tx.blocking_send(Ok(service::line(&batch))).is_ok(),
                || tx.is_closed(),
            );
        });
        "desktop"
    };
    let stream = ReceiverStream::new(rx);
    let body = if gzip {
        compression::encode(stream)
    } else {
        Body::from_stream(stream)
    };
    let mut response = (
        [(header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8")],
        body,
    )
        .into_response();
    response.headers_mut().insert(
        header::VARY,
        header::HeaderValue::from_static("Accept-Encoding"),
    );
    response
        .headers_mut()
        .insert("x-accel-buffering", header::HeaderValue::from_static("no"));
    response.headers_mut().insert(
        "x-spirelens-search",
        header::HeaderValue::from_static(source),
    );
    if gzip {
        response.headers_mut().insert(
            header::CONTENT_ENCODING,
            header::HeaderValue::from_static("gzip"),
        );
    }
    response
}

async fn check_site(State(app): State<service::App>, mut req: Request, next: Next) -> Response {
    let has_header = req.headers().get("x-spirelens").is_some_and(|v| v == "1");
    if !service::allowed(&app, req.headers())
        || (req.method() == axum::http::Method::POST && !has_header)
    {
        return error(StatusCode::FORBIDDEN, "请求站点或请求头不符合服务配置。");
    }
    req.headers_mut().remove(service::PROXY_HEADER);
    // An inspection has its own bounded capacity even for cache hits. Hold
    // it through JSON parsing and compression, independently of long scans.
    let _inspection = if let Some(service) = &app
        && req.uri().path() == "/api/inspect"
    {
        let Some(slot) = service.reserve_inspection() else {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "单种分析请求过多，请稍后重试。",
            );
        };
        Some(slot)
    } else {
        None
    };
    let buffered = app.is_some()
        && req.uri().path() != "/api/search"
        && req.method() != axum::http::Method::HEAD;
    let gzip = buffered && compression::accepts_gzip(req.headers());
    // The streaming body is produced after the handler returns. This only
    // bounds admission, request reads and non-streaming handlers.
    let mut res = if app.is_some() {
        match tokio::time::timeout(std::time::Duration::from_secs(15), next.run(req)).await {
            Ok(v) => v,
            Err(_) => return error(StatusCode::REQUEST_TIMEOUT, "请求超时，请重试。"),
        }
    } else {
        next.run(req).await
    };
    if buffered && res.status().is_success() {
        res = compression::buffered(res, gzip).await;
    }
    res.headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    res.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    res.headers_mut().insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("no-referrer"),
    );
    res.headers_mut().insert(header::CONTENT_SECURITY_POLICY,
        "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'; object-src 'none'; base-uri 'none'".parse().unwrap());
    res
}
fn asset(mime: &'static str, content: &'static str) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, mime)], content)
}
fn routes(app: service::App) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async {
                asset(
                    "text/html; charset=utf-8",
                    include_str!("../web/index.html"),
                )
            }),
        )
        .route(
            "/style.css",
            get(|| async { asset("text/css; charset=utf-8", include_str!("../web/style.css")) }),
        )
        .route(
            "/editor.css",
            get(|| async { asset("text/css; charset=utf-8", include_str!("../web/editor.css")) }),
        )
        .route(
            "/effects.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/effects.js"),
                )
            }),
        )
        .route(
            "/drill.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/drill.js"),
                )
            }),
        )
        .route(
            "/spec.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/spec.js"),
                )
            }),
        )
        .route(
            "/editor.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/editor.js"),
                )
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/tower.svg",
            get(|| async { asset("image/svg+xml", include_str!("../web/tower.svg")) }),
        )
        .route(
            "/history.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/history.js"),
                )
            }),
        )
        .route(
            "/search.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/search.js"),
                )
            }),
        )
        .route(
            "/route.js",
            get(|| async {
                asset(
                    "text/javascript; charset=utf-8",
                    include_str!("../web/route.js"),
                )
            }),
        )
        .route("/api/catalog", get(catalog_json))
        .route("/api/search", post(search))
        .route("/api/inspect", post(inspect))
        .layer(DefaultBodyLimit::max(65536))
        .layer(middleware::from_fn_with_state(app.clone(), check_site))
        .with_state(app)
}

fn browse(url: &str) {
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = Command::new("xdg-open");
    if command.arg(url).spawn().is_err() {
        eprintln!("请在浏览器中手动打开上述网址。")
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        if args.len() != 1 {
            return Err("mcp 只通过标准输入输出运行，不接受额外参数。".into());
        }
        return Ok(spirelens::mcp::serve()?);
    }
    let mut port = 52784u16;
    let mut open = true;
    let mut options = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "serve" if options.is_none() => {
                options = Some(service::Options::default());
                open = false;
            }
            "--no-browser" => open = false,
            "--port" => port = args.next().ok_or("请指定端口")?.parse()?,
            "detect" => {
                println!(
                    "{}",
                    json!({"detected":install::detect(),"versions":catalog::RELEASES})
                );
                return Ok(());
            }
            "inspect" | "search" if options.is_none() => {
                let mut worker = None;
                let mut verify = false;
                let mut file_path = None;
                while let Some(option) = args.next() {
                    match option.as_str() {
                        "--gpu-worker" if flag == "search" && worker.is_none() => {
                            worker = Some(std::path::PathBuf::from(
                                args.next().ok_or("请指定 GPU 计算程序路径")?,
                            ))
                        }
                        "--verify-gpu" if flag == "search" && !verify => verify = true,
                        path if (path == "-" || !path.starts_with('-')) && file_path.is_none() => {
                            file_path = Some(option)
                        }
                        _ => return Err(format!("未知或重复的 {flag} 参数 {option}").into()),
                    }
                }
                if verify && worker.is_none() {
                    return Err("--verify-gpu 需要配合 --gpu-worker 使用".into());
                }
                let path = file_path.ok_or("请指定 JSON 文件")?;
                let file = if path == "-" {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    std::io::stdin().take(65537).read_to_end(&mut bytes)?;
                    if bytes.len() > 65536 {
                        return Err("输入不能超过 64 KiB".into());
                    }
                    bytes
                } else {
                    std::fs::read(path)?
                };
                if flag == "inspect" {
                    let input: Inspection = serde_json::from_slice(&file)?;
                    println!("{}", input.inspect()?);
                } else {
                    let plan = Plan::new(serde_json::from_slice(&file)?)?;
                    let stdout = std::io::stdout();
                    let mut output = stdout.lock();
                    let emit = |progress| {
                        writeln!(output, "{}", serde_json::to_string(&progress).unwrap()).is_ok()
                    };
                    if let Some(worker) = worker {
                        plan.execute_with_worker(&worker, verify, emit)?;
                    } else {
                        plan.execute(emit, || false);
                    }
                }
                return Ok(());
            }
            "--help" | "-h" => {
                println!(
                    "spirelens [--port 52784] [--no-browser]\nspirelens detect\nspirelens mcp\nspirelens inspect <file.json>\nspirelens search <file.json> [--gpu-worker PATH [--verify-gpu]]\nspirelens serve [--port 52784] [--origin https://seeds.example.com] [--bind PRIVATE_IPV4 --proxy-secret-file PATH] [--threads N] [--capacity N] [--max-budget N] [--max-results N] [--slice-cpu-ms N] [--slice-wall-ms N] [--default-version VERSION] [--cache-mb 0-128] [--cache-file PATH]\nOnly for local load tests: serve --simulate-eight"
                );
                return Ok(());
            }
            _ => match options.as_mut() {
                Some(s) => s.parse(&flag, &mut args)?,
                None => return Err(format!("未知参数 {flag}").into()),
            },
        }
    }
    let app = options.map(service::Options::build).transpose()?;
    let ip = app
        .as_ref()
        .map_or(std::net::Ipv4Addr::LOCALHOST, |s| s.bind);
    let listener = tokio::net::TcpListener::bind((ip, port)).await?;
    let url = format!("http://{}", listener.local_addr()?);
    println!("塔镜 · SpireLens  {url}  |  Ctrl+C 退出");
    if open {
        browse(&url)
    }
    axum::serve(listener, routes(app)).await?;
    Ok(())
}
