//! A direct (static) video file that its play session can end mid-body.
//!
//! The framework's `FileResponse` (`laravel-rust-http` 0.3.0, `storage/web.rs`) streams a file it cannot cut short, so
//! this module serves the same response: its headers, its single byte range, and its `HEAD` answer. The one difference
//! is the body. Once `Links::ended(session)` holds, the body ends with an error, so the client sees a truncated
//! response. ExoPlayer then reconnects with a `Range` request, gets the `410` from `video_stream`, and asks PlaybackInfo
//! again.

use std::io::{self, SeekFrom};
use std::path::Path;
use std::time::{Duration, Instant};

use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use laravel::axum::body::Body;
use laravel::container::Inject;
use laravel::http::Response;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use larafin_link::Links;

/// The most bytes read and sent at once: one buffer per stream.
pub(crate) const CHUNK: usize = 64 * 1024;

/// How often a stream asks whether its play session ended.
pub(crate) const CHECK_EVERY: Duration = Duration::from_millis(500);

/// What a `Range` header asks for, of a file `len` bytes long.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RangeAnswer {
    /// The whole file, as a `200`.
    Whole,
    /// The bytes from the first to the last, both inclusive, as a `206`.
    Part(u64, u64),
    /// No byte of the file is asked for: a `416`.
    Unsatisfiable,
}

/// The `Range` header the framework honours: only on a `GET` without `If-Range`. Anything else serves the whole file.
pub fn requested_range<'a>(method: &Method, headers: &'a HeaderMap) -> Option<&'a str> {
    if *method != Method::GET || headers.contains_key(header::IF_RANGE) {
        return None;
    }
    headers.get(header::RANGE)?.to_str().ok()
}

/// Reads a `Range` header the way `laravel-rust-http` 0.3.0 does (`storage/web.rs`, `byte_range`): a single `bytes=` range.
/// A header that isn't `bytes=` or asks for several ranges serves the whole file. A range whose numbers don't parse, or
/// that starts past the end, is unsatisfiable.
pub(crate) fn parse_range(header: &str, len: u64) -> RangeAnswer {
    let Some(value) = header.strip_prefix("bytes=") else {
        return RangeAnswer::Whole;
    };
    if value.contains(',') {
        return RangeAnswer::Whole;
    }
    let Some((start, end)) = value.split_once('-') else {
        return RangeAnswer::Whole;
    };
    if len == 0 {
        return RangeAnswer::Unsatisfiable;
    }
    if start.is_empty() {
        // A suffix: the last `S` bytes.
        let Ok(suffix) = end.parse::<u64>() else {
            return RangeAnswer::Unsatisfiable;
        };
        if suffix == 0 {
            return RangeAnswer::Unsatisfiable;
        }
        let suffix = suffix.min(len);
        return RangeAnswer::Part(len - suffix, len - 1);
    }
    let Ok(first) = start.parse::<u64>() else {
        return RangeAnswer::Unsatisfiable;
    };
    let last = if end.is_empty() {
        len - 1
    } else {
        match end.parse::<u64>() {
            Ok(last) => last.min(len - 1),
            Err(_) => return RangeAnswer::Unsatisfiable,
        }
    };
    if first >= len || first > last {
        return RangeAnswer::Unsatisfiable;
    }
    RangeAnswer::Part(first, last)
}

/// Serves the file at `path` (absolute) as the framework's file response would, but ends its body early once the play
/// session `session` has ended. `range` is the request's `Range` header, as `requested_range` reads it.
pub async fn serve(path: &Path, content_type: &str, range: Option<&str>, session: String, links: Inject<Links>) -> laravel::Result<Response> {
    let mut file = tokio::fs::File::open(path).await.map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => laravel::abort(404),
        _ => error.into(),
    })?;
    let len = file.metadata().await?.len();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();

    let mut response = Response::new(Body::empty());
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::try_from(content_type)?);
    response.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox; default-src 'none'"));
    response.headers_mut().insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    response.headers_mut().insert(header::CONTENT_DISPOSITION, disposition(name));

    let (start, length) = match range.map_or(RangeAnswer::Whole, |value| parse_range(value, len)) {
        RangeAnswer::Unsatisfiable => {
            *response.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            response.headers_mut().insert(header::CONTENT_RANGE, HeaderValue::try_from(format!("bytes */{len}"))?);
            return Ok(response);
        }
        RangeAnswer::Part(first, last) => {
            *response.status_mut() = StatusCode::PARTIAL_CONTENT;
            response.headers_mut().insert(header::CONTENT_RANGE, HeaderValue::try_from(format!("bytes {first}-{last}/{len}"))?);
            (first, last - first + 1)
        }
        RangeAnswer::Whole => (0, len),
    };
    response.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(length));

    file.seek(SeekFrom::Start(start)).await?;
    let mut left = length;
    let mut checked: Option<Instant> = None;
    let mut buf = vec![0u8; CHUNK];
    let chunks = laravel::stream::stream! {
        // The file closes when the stream drops, so a client that leaves releases it.
        while left > 0 {
            if checked.is_none_or(|at| at.elapsed() >= CHECK_EVERY) {
                checked = Some(Instant::now());
                if links.ended(&session) {
                    tracing::info!(session = %session, "direct stream cut: play session ended");
                    yield Err(io::Error::new(io::ErrorKind::ConnectionAborted, "play session ended"));
                    break;
                }
            }
            let want = left.min(CHUNK as u64) as usize;
            match file.read(&mut buf[..want]).await {
                Ok(n) if n > 0 => {
                    left -= n as u64;
                    yield Ok(buf[..n].to_vec());
                }
                Ok(_) => {
                    yield Err(io::Error::new(io::ErrorKind::UnexpectedEof, "stored file ended before its declared length"));
                    break;
                }
                Err(error) => {
                    yield Err(error);
                    break;
                }
            }
        }
    };
    *response.body_mut() = Body::from_stream(chunks);
    Ok(response)
}

/// `Content-Disposition: inline; filename="…"` for the file's name. The framework transliterates non-ASCII names and
/// adds `filename*`; this keeps the ASCII form, with `_` for any other character. The result is always valid ASCII.
pub(crate) fn disposition(name: &str) -> HeaderValue {
    let safe: String = name
        .chars()
        .filter(|&c| c != '%')
        .map(|c| if !c.is_ascii() || c.is_ascii_control() || matches!(c, '"' | '\\' | '/') { '_' } else { c })
        .collect();
    HeaderValue::try_from(format!("inline; filename=\"{safe}\"")).unwrap_or_else(|_| HeaderValue::from_static("inline"))
}

#[cfg(test)]
mod tests {
    use super::{RangeAnswer::*, parse_range};

    #[test]
    fn a_single_bytes_range_is_read_as_the_framework_reads_it() {
        assert_eq!(parse_range("bytes=0-", 1000), Part(0, 999));
        assert_eq!(parse_range("bytes=100-199", 1000), Part(100, 199));
        assert_eq!(parse_range("bytes=-50", 1000), Part(950, 999));
        assert_eq!(parse_range("bytes=-5000", 1000), Part(0, 999));
        assert_eq!(parse_range("bytes=990-2000", 1000), Part(990, 999));
        assert_eq!(parse_range("bytes=1000-", 1000), Unsatisfiable);
        assert_eq!(parse_range("bytes=5-3", 1000), Unsatisfiable);
        assert_eq!(parse_range("bytes=-0", 1000), Unsatisfiable);
        assert_eq!(parse_range("bytes=0-", 0), Unsatisfiable);
    }

    #[test]
    fn several_ranges_or_a_header_that_is_not_bytes_serve_the_whole_file() {
        assert_eq!(parse_range("bytes=0-1,5-6", 1000), Whole);
        assert_eq!(parse_range("garbage", 1000), Whole);
        assert_eq!(parse_range("items=0-5", 1000), Whole);
    }

    #[test]
    fn numbers_that_do_not_parse_are_unsatisfiable_as_in_the_framework() {
        assert_eq!(parse_range("bytes=a-b", 1000), Unsatisfiable);
        assert_eq!(parse_range("bytes=-x", 1000), Unsatisfiable);
    }
}
