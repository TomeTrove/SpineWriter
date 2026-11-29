//! HTTP byte-range handling for media (audio) responses.
//!
//! `<audio>` elements request ranges so they can seek and learn the duration.
//! Responses are capped at `CHUNK` bytes; the browser asks for the rest.

use tauri::http::{Response, StatusCode};

/// Largest body sent in one response.
pub const CHUNK: u64 = 2 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
    /// The whole entry, which is small enough to send at once.
    Full,
    /// Inclusive byte range `start..=end`.
    Partial { start: u64, end: u64 },
    /// The requested range starts past the end of the entry.
    Unsatisfiable,
}

/// Decides what to send for a `Range` header (if any) against an entry of `total` bytes.
pub fn plan(header: Option<&str>, total: u64) -> Plan {
    let first_chunk = || {
        if total <= CHUNK {
            Plan::Full
        } else {
            Plan::Partial {
                start: 0,
                end: CHUNK - 1,
            }
        }
    };

    let Some(spec) = header.and_then(|h| h.trim().strip_prefix("bytes=")) else {
        return first_chunk();
    };
    // Only the first range of a multi-range request is served.
    let first = spec.split(',').next().unwrap_or("").trim();
    let Some((from, to)) = first.split_once('-') else {
        return first_chunk();
    };

    let (start, end) = if from.is_empty() {
        // Suffix range: the last `n` bytes.
        let Ok(n) = to.parse::<u64>() else {
            return first_chunk();
        };
        if total == 0 || n == 0 {
            return Plan::Unsatisfiable;
        }
        (total.saturating_sub(n), total - 1)
    } else {
        let Ok(start) = from.parse::<u64>() else {
            return first_chunk();
        };
        if start >= total {
            return Plan::Unsatisfiable;
        }
        let end = if to.is_empty() {
            total - 1
        } else {
            match to.parse::<u64>() {
                Ok(end) => end.min(total - 1),
                Err(_) => return first_chunk(),
            }
        };
        (start, end.max(start))
    };

    let end = end.min(start + CHUNK - 1);
    Plan::Partial { start, end }
}

/// Builds the response for a plan. `read(start, len)` returns the bytes of the entry.
pub fn respond<F>(plan: Plan, total: u64, mime: &str, read: F) -> Result<Response<Vec<u8>>, String>
where
    F: FnOnce(u64, u64) -> Result<Vec<u8>, String>,
{
    let builder = Response::builder()
        .header("Content-Type", mime)
        .header("Accept-Ranges", "bytes")
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Origin", "*");

    let (status, range_header, body) = match plan {
        Plan::Full => {
            let body = read(0, total)?;
            (StatusCode::OK, None, body)
        }
        Plan::Partial { start, end } => {
            let len = end - start + 1;
            let body = read(start, len)?;
            let header = format!("bytes {start}-{end}/{total}");
            (StatusCode::PARTIAL_CONTENT, Some(header), body)
        }
        Plan::Unsatisfiable => {
            let header = format!("bytes */{total}");
            (StatusCode::RANGE_NOT_SATISFIABLE, Some(header), Vec::new())
        }
    };

    let mut builder = builder
        .status(status)
        .header("Content-Length", body.len().to_string());
    if let Some(header) = range_header {
        builder = builder.header("Content-Range", header);
    }
    builder.body(body).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_header_serves_small_entries_whole() {
        assert_eq!(plan(None, 100), Plan::Full);
        assert_eq!(
            plan(None, CHUNK * 3),
            Plan::Partial {
                start: 0,
                end: CHUNK - 1
            }
        );
    }

    #[test]
    fn explicit_ranges() {
        assert_eq!(
            plan(Some("bytes=0-99"), 1000),
            Plan::Partial { start: 0, end: 99 }
        );
        assert_eq!(
            plan(Some("bytes=100-"), 1000),
            Plan::Partial {
                start: 100,
                end: 999
            }
        );
        assert_eq!(
            plan(Some("bytes=-500"), 1000),
            Plan::Partial {
                start: 500,
                end: 999
            }
        );
        // An end past the entry is clamped to the last byte.
        assert_eq!(
            plan(Some("bytes=900-5000"), 1000),
            Plan::Partial {
                start: 900,
                end: 999
            }
        );
    }

    #[test]
    fn ranges_are_capped_to_one_chunk() {
        let total = CHUNK * 10;
        assert_eq!(
            plan(Some("bytes=0-"), total),
            Plan::Partial {
                start: 0,
                end: CHUNK - 1
            }
        );
    }

    #[test]
    fn start_past_end_is_unsatisfiable() {
        assert_eq!(plan(Some("bytes=1000-"), 1000), Plan::Unsatisfiable);
        assert_eq!(plan(Some("bytes=-0"), 1000), Plan::Unsatisfiable);
    }

    #[test]
    fn garbage_headers_fall_back_to_the_first_chunk() {
        assert_eq!(plan(Some("items=0-9"), 100), Plan::Full);
        assert_eq!(plan(Some("bytes=abc-def"), 100), Plan::Full);
        assert_eq!(plan(Some("bytes=0-x"), 100), Plan::Full);
    }

    #[test]
    fn multi_range_serves_the_first_range() {
        assert_eq!(
            plan(Some("bytes=0-9, 20-29"), 100),
            Plan::Partial { start: 0, end: 9 }
        );
    }

    #[test]
    fn respond_sets_partial_content_headers() {
        let resp = respond(Plan::Partial { start: 10, end: 14 }, 100, "audio/mpeg", |start, len| {
            assert_eq!((start, len), (10, 5));
            Ok(vec![1, 2, 3, 4, 5])
        })
        .unwrap();
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(resp.headers()["Content-Range"], "bytes 10-14/100");
        assert_eq!(resp.headers()["Content-Length"], "5");
        assert_eq!(resp.headers()["Accept-Ranges"], "bytes");
        assert_eq!(resp.body(), &vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn respond_unsatisfiable_has_no_body() {
        let resp = respond(Plan::Unsatisfiable, 100, "audio/mpeg", |_, _| {
            panic!("no read for unsatisfiable ranges")
        })
        .unwrap();
        assert_eq!(resp.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(resp.headers()["Content-Range"], "bytes */100");
        assert!(resp.body().is_empty());
    }
}
