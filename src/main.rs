mod compression;
mod service;
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Request, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use spirelens::{
    catalog::{self, Version},
    install,
    search::{Inspection, Plan, Request as Query, max_workers},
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
        "server_version":env!("CARGO_PKG_VERSION"),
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
    match query.inspect_for_simulation(app.is_some_and(|s| s.limits.simulate_eight)) {
        Ok(v) => Json(v).into_response(),
        Err(e) => bad(e),
    }
}

async fn search(
    State(app): State<service::App>,
    headers: HeaderMap,
    body: Result<Json<Query>, JsonRejection>,
) -> Response {
    let query = match body {
        Ok(Json(v)) => v,
        Err(e) => return bad(e.body_text()),
    };
    let gzip = app.is_some() && compression::accepts_gzip(&headers);
    let (tx, rx) = mpsc::channel(2);
    if let Some(service) = app {
        let Some(permit) = service.reserve() else {
            return error(
                StatusCode::TOO_MANY_REQUESTS,
                "同时筛选的房间已满，请稍后再试。",
            );
        };
        let scan = match service.prepare(query) {
            Ok(v) => v,
            Err(e) => return bad(e),
        };
        tokio::spawn(service.run(permit, scan, tx));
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
    }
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
    let buffered = app.is_some()
        && req.uri().path() != "/api/search"
        && req.method() != axum::http::Method::HEAD;
    let gzip = buffered && compression::accepts_gzip(req.headers());
    let mut res = next.run(req).await;
    if buffered && res.status().is_success() {
        res = compression::buffered(res, gzip).await;
    }
    res.headers_mut()
        .insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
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
            "inspect" | "search" => {
                let path = args.next().ok_or("请指定 JSON 文件")?;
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
                    plan.execute(
                        |progress| {
                            writeln!(output, "{}", serde_json::to_string(&progress).unwrap())
                                .is_ok()
                        },
                        || false,
                    );
                }
                return Ok(());
            }
            "--help" | "-h" => {
                println!(
                    "spirelens [--port 52784] [--no-browser]\nspirelens detect\nspirelens inspect <file.json>\nspirelens search <file.json>\nspirelens serve [--port 52784] [--origin https://seeds.example.com] [--bind PRIVATE_IPV4 --proxy-secret-file PATH] [--threads N] [--capacity N] [--max-budget N] [--max-results N] [--slice-cpu-ms N] [--slice-wall-ms N] [--default-version VERSION]\nOnly for local load tests: serve --simulate-eight"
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
