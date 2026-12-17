//! One gzip member per search. Flush every NDJSON record so a proxy client
//! can consume the initial cursor and intermediate progress before completion.
use axum::{
    body::{Body, HttpBody, to_bytes},
    http::{HeaderMap, header},
    response::Response,
};
use flate2::{Compression, write::GzEncoder};
use std::{convert::Infallible, io::Write};
use tokio_stream::{StreamExt, wrappers::ReceiverStream};

pub fn accepts_gzip(headers: &HeaderMap) -> bool {
    let mut wildcard = false;
    for field in headers.get_all(header::ACCEPT_ENCODING) {
        let Ok(value) = field.to_str() else {
            continue;
        };
        for coding in value.split(',') {
            let mut parts = coding.trim().split(';');
            let name = parts.next().unwrap_or_default().trim();
            let accepted = parts.all(|param| {
                param.trim().split_once('=').is_some_and(|(key, value)| {
                    key.trim().eq_ignore_ascii_case("q")
                        && value.trim().parse::<f32>().is_ok_and(|v| v > 0. && v <= 1.)
                })
            });
            if name.eq_ignore_ascii_case("gzip") {
                return accepted;
            }
            if name == "*" {
                wildcard = accepted;
            }
        }
    }
    wildcard
}

/// Pre-compress the fixed public sources once when registering service routes.
pub fn asset_gzip(raw: &[u8]) -> Option<axum::body::Bytes> {
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(raw).ok()?;
    let bytes = gzip.finish().ok()?;
    (bytes.len() < raw.len()).then(|| bytes.into())
}

/// Only used for the bounded, non-streaming catalog and inspections.
/// Authentication errors and long-running NDJSON never pass through here.
pub async fn buffered(mut response: Response, enabled: bool) -> Response {
    response.headers_mut().insert(
        header::VARY,
        header::HeaderValue::from_static("Accept-Encoding"),
    );
    if !enabled || !matches!(response.body().size_hint().exact(), Some(512..=1_048_576)) {
        return response;
    }
    let (mut meta, body) = response.into_parts();
    let Ok(raw) = to_bytes(body, 1_048_576).await else {
        return Response::builder().status(500).body(Body::empty()).unwrap();
    };
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    if let Ok(bytes) = gzip.write_all(&raw).and_then(|_| gzip.finish())
        && bytes.len() < raw.len()
    {
        meta.headers.insert(
            header::CONTENT_ENCODING,
            header::HeaderValue::from_static("gzip"),
        );
        meta.headers
            .insert(header::CONTENT_LENGTH, bytes.len().into());
        return Response::from_parts(meta, Body::from(bytes));
    }
    Response::from_parts(meta, Body::from(raw))
}

pub fn encode(stream: ReceiverStream<Result<String, Infallible>>) -> Body {
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    let rows = stream.map(Some).chain(tokio_stream::once(None));
    Body::from_stream(rows.map(move |chunk| -> std::io::Result<Vec<u8>> {
        match chunk {
            Some(Ok(line)) => {
                gzip.write_all(line.as_bytes())?;
                gzip.flush()?;
            }
            Some(Err(impossible)) => match impossible {},
            None => gzip.try_finish()?,
        }
        Ok(std::mem::take(gzip.get_mut()))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn negotiation() {
        let mut h = HeaderMap::new();
        assert!(!accepts_gzip(&h));
        for (input, expected) in [
            ("gzip, br", true),
            ("br, GZip; q=0.7", true),
            ("br, *;q=1", true),
            ("*;q=1, gzip;q=0", false),
            ("br, gzip;q=0.000", false),
            ("identity", false),
            ("gzip;q=invalid", false),
        ] {
            h.insert(header::ACCEPT_ENCODING, input.parse().unwrap());
            assert_eq!(accepts_gzip(&h), expected, "{input}");
        }
    }
}
