//! The route calls: a request to an extension's own API, answered whole or streamed while the call still runs.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{failed, supervise};
use crate::bindings::larafin::extension::types::{Request, Response};
use crate::extensions::Extension;
use crate::host::{Caller, Pace, Port, language};

pub(crate) const ROUTE_BUDGET: Duration = Duration::from_secs(30);

/// A streamed route: the longest gap between two of its writes, and the longest stream in all.
pub(crate) const ROUTE_IDLE: Duration = Duration::from_secs(30);

/// Chunks a streamed answer holds before its route waits for the client.
pub(crate) const STREAM_CHUNKS: usize = 4;

/// What a route answers: the whole response, or a streamed body whose head went out before the call ended.
pub enum Answer {
    Whole(Response),
    Streamed { status: u16, headers: Vec<(String, String)>, chunks: tokio::sync::mpsc::Receiver<Result<Vec<u8>, String>> },
}

/// `routes`: a request to `/extensions/<id>/api/...`; a trap or an overrun answers 500.
pub async fn handle(extension: Arc<Extension>, caller: Caller, request: Request) -> Answer {
    handle_within(extension, caller, request, ROUTE_BUDGET, ROUTE_IDLE).await
}

pub async fn handle_within(extension: Arc<Extension>, mut caller: Caller, request: Request, budget: Duration, idle: Duration) -> Answer {
    let refused = |status: u16, text: &str| Response { status, headers: vec![("content-type".into(), "text/plain".into())], body: text.as_bytes().to_vec() };
    let hook = if caller.sign_in.is_some() { "login" } else { "routes" };
    if !extension.has(hook) {
        return Answer::Whole(refused(404, "no routes"));
    }
    if extension.server.is_none() {
        return Answer::Whole(refused(404, "no server"));
    }
    caller.locale = request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case("accept-language")).and_then(|(_, v)| larafin_item_resources::accepted(v)).map(language);
    let (head, opened) = tokio::sync::oneshot::channel();
    let (body, chunks) = tokio::sync::mpsc::channel(STREAM_CHUNKS);
    let port = Arc::new(Port { head: Mutex::new(Some(head)), body: body.clone(), pace: Mutex::new(Pace::Head) });
    caller.stream = Some(port.clone());
    // Its own task: a streamed body outlives the point where the head goes out.
    let mut task = laravel::task::spawn(async move {
        let Some(server) = &extension.server else { return refused(404, "no server") };
        let answer = async {
            let mut hooks = server.instance(caller, Some(budget)).await?;
            hooks.call_handle(&request).await
        };
        match supervise(&port, budget, idle, answer).await {
            Ok(response) => response,
            Err(error) => {
                failed(&extension, hook, format!("{error:#}"));
                // A streamed body ends with the error, so the client sees it cut; a whole answer never reads it.
                let _ = body.send(Err(format!("the extension failed: {error:#}"))).await;
                refused(500, "the extension failed")
            }
        }
    });
    tokio::select! {
        biased;
        Ok((status, headers)) = opened => Answer::Streamed { status, headers, chunks },
        response = &mut task => Answer::Whole(response.unwrap_or_else(|_| refused(500, "the extension failed"))),
    }
}
