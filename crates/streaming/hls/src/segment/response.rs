use laravel::container::Inject;
use laravel::http::Response;
use larafin_link::Links;

use crate::hls::Output;

/// The response of segment `n` of `output` with its `bytes`, streamed in chunks. One info line is logged when the body
/// ends: `completed` when the client took all of it, else it was dropped (an aborted body). `requested`: the request's start.
// The counts are read by `Delivery`'s drop, which the generator's lints cannot see.
#[allow(unused_assignments)]
pub fn response(links: Inject<Links>, bytes: Vec<u8>, mime: &'static str, n: i64, output: &Output, requested: std::time::Instant) -> Response {
    const CHUNK: usize = 64 * 1024;
    let mut log = Delivery {
        segment: n,
        play_session: output.play_session_id.clone(),
        device: output.device_id.clone(),
        bytes: bytes.len(),
        sent: 0,
        requested,
        first_byte: None,
        completed: false,
    };
    // The delivery (its first chunk polled to the end of the body) is reported to the device's ABR; the fMP4 header (n -1)
    // and a body dropped before its end are not: a client that left is no measurement of the link.
    let device = output.device_id.clone().filter(|_| n >= 0);
    let chunks = laravel::stream::stream! {
        // Reported as the body starts: the server may not poll a body past its last chunk, and the ABR's sample is taken
        // at the device's next request (`Links::asked`), from this instant.
        if let Some(device) = &device {
            links.delivered(device, n, std::time::Instant::now(), bytes.len());
        }
        let mut cut = false;
        for chunk in bytes.chunks(CHUNK) {
            // Its stream is to start again: what is left of a heavy segment would keep the link from the lighter one.
            cut = log.play_session.as_deref().is_some_and(|session| links.ended(session));
            if cut {
                yield Err(std::io::Error::new(std::io::ErrorKind::ConnectionAborted, "play session ended"));
                break;
            }
            log.first_byte.get_or_insert_with(|| requested.elapsed());
            yield Ok(chunk.to_vec());
            log.sent += chunk.len();
            if let Some(device) = &device {
                links.sending(device, n, log.sent, bytes.len());
            }
        }
        log.completed = !cut;
    };
    let mut response = Response::new(laravel::axum::body::Body::from_stream(chunks));
    response.headers_mut().insert(http::header::CONTENT_TYPE, http::HeaderValue::from_static(mime));
    response
}

/// What a segment's body delivered, logged when the body ends (`response`).
struct Delivery {
    segment: i64,
    play_session: Option<String>,
    device: Option<String>,
    bytes: usize,
    sent: usize,
    requested: std::time::Instant,
    first_byte: Option<std::time::Duration>,
    completed: bool,
}

impl Drop for Delivery {
    fn drop(&mut self) {
        tracing::info!(
            segment = self.segment,
            play_session = ?self.play_session,
            device = ?self.device,
            bytes = self.bytes,
            sent = self.sent,
            first_byte_ms = ?self.first_byte.map(|d| d.as_millis() as u64),
            body_ms = self.requested.elapsed().as_millis() as u64,
            completed = self.completed,
            "segment delivered"
        );
    }
}
