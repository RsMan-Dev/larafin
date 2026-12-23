//! Output lines (stdout) go through a thread of their own: a server that stops reading stdout must not block the
//! encoding. The queue is unbounded; a line is a few dozen bytes, one per segment or command.
use std::io::Write;
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;

static TX: OnceLock<Sender<String>> = OnceLock::new();

pub fn start() {
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        let mut out = std::io::stdout();
        for line in rx {
            // A closed pipe ends the writer; the encoding goes on.
            if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    });
    let _ = TX.set(tx);
}

pub fn line(s: String) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(s);
    }
}

#[macro_export]
macro_rules! say {
    ($($t:tt)*) => { $crate::say::line(format!($($t)*)) };
}
