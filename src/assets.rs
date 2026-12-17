//! Keep a cold page load below the shared request burst without raising
//! admission limits. The same sources are also available individually.
use crate::{compression, service};
use axum::{
    Router, body::Bytes, extract::Request, http::header, response::IntoResponse, routing::get,
};

const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";

macro_rules! files {
    ($($name:literal),+ $(,)?) => {
        &[$((concat!("/", $name),include_str!(concat!("../web/", $name)))),+]
    };
}

const SCRIPTS: &[(&str, &str)] = files![
    "history.js",
    "effects.js",
    "path.js",
    "spec.js",
    "map.js",
    "drill.js",
    "editor.js",
    "search.js",
    "route.js",
    "app.js",
];
const STYLES: &[(&str, &str)] = files!["style.css", "editor.css", "map.css"];

type Routes = Router<service::App>;

pub fn routes(server: bool) -> Routes {
    let mut router = Router::new();
    let mut add = |path: &'static str, mime: &'static str, raw: Bytes| {
        // Keep both representations immutable. No disk cache, build tool,
        // dynamic script evaluation or per-request gzip work is required.
        let gz = server.then(|| compression::asset_gzip(&raw)).flatten();
        router = std::mem::take(&mut router).route(
            path,
            get(move |req: Request| {
                let encoded = gz
                    .as_ref()
                    .filter(|_| compression::accepts_gzip(req.headers()));
                let body = encoded.unwrap_or(&raw).clone();
                let gzip = encoded.is_some();
                async move {
                    let mut res = (
                        [
                            (header::CONTENT_TYPE, mime),
                            (header::VARY, "Accept-Encoding"),
                        ],
                        body,
                    )
                        .into_response();
                    if gzip {
                        res.headers_mut().insert(
                            header::CONTENT_ENCODING,
                            header::HeaderValue::from_static("gzip"),
                        );
                    }
                    res
                }
            }),
        );
    };
    add(
        "/",
        "text/html; charset=utf-8",
        Bytes::from_static(include_bytes!("../web/index.html")),
    );
    add(
        "/tower.svg",
        "image/svg+xml",
        Bytes::from_static(include_bytes!("../web/tower.svg")),
    );
    for (bundle, mime, separator, files) in [
        ("/ui.js", JS, "\n;\n", SCRIPTS),
        ("/ui.css", CSS, "\n", STYLES),
    ] {
        let mut sections = Vec::with_capacity(files.len());
        for &(path, source) in files {
            add(path, mime, Bytes::from_static(source.as_bytes()));
            sections.push(source);
        }
        add(bundle, mime, Bytes::from(sections.join(separator)));
    }
    router
}
