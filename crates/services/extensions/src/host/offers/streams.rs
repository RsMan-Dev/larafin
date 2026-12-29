//! The streamed answer of a route: its head goes out once, then its body is written in chunks.

use std::time::Instant;

use crate::host::state::{Pace, State};

impl State {
    pub(crate) async fn stream_open(&mut self, status: u16, headers: Vec<(String, String)>) -> Result<(), String> {
        // A `login` answer is read once the call ends, for the account it chose: it is never streamed.
        if self.caller.sign_in.is_some() {
            return Err("a sign-in answer is not streamed".into());
        }
        let port = self.caller.stream.clone().ok_or("no route is answering")?;
        let head = port.head.lock().unwrap().take().ok_or("the answer is streamed already")?;
        // Once streamed, the call has no budget but the gaps between its writes.
        self.deadline = None;
        *port.pace.lock().unwrap() = Pace::Idle(Instant::now());
        head.send((status, headers)).map_err(|_| "the request is gone".to_owned())
    }

    pub(crate) async fn body_write(&mut self, chunk: Vec<u8>) -> Result<(), String> {
        let port = self.caller.stream.clone().ok_or("no route is answering")?;
        if port.head.lock().unwrap().is_some() {
            return Err("open the stream first".into());
        }
        // A write waiting for a slow client is not idle: the gap is counted from when the chunk went out.
        *port.pace.lock().unwrap() = Pace::Sending;
        let sent = port.body.send(Ok(chunk)).await;
        *port.pace.lock().unwrap() = Pace::Idle(Instant::now());
        sent.map_err(|_| "the client has gone".into())
    }
}
