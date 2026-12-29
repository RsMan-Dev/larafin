//! Commands on stdin, one JSON line each. The reader runs on its own thread and hands them over a channel.
use serde::Deserialize;
use std::io::BufRead;
use std::sync::mpsc::{channel, Receiver};

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Command {
    pub video: Option<VideoChange>,
    pub audio: Option<AudioChange>,
    /// Segment the change applies from; a later one if that segment has started already.
    pub from: i64,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct VideoChange {
    pub maxrate: Option<i64>,
    pub bufsize: Option<i64>,
    pub crf: Option<f64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    /// Another video chain, such as one that draws a subtitle; with the size it is made at.
    pub filter: Option<String>,
    /// Encoded, or as it is in the file.
    pub copy: Option<bool>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct AudioChange {
    pub copy: Option<bool>,
    /// Bits per second: encode at this bitrate.
    pub bitrate: Option<i64>,
}

pub fn spawn(reader: impl BufRead + Send + 'static) -> Receiver<Result<Command, String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let msg = serde_json::from_str::<Command>(&line).map_err(|e| format!("bad command: {e}"));
            if tx.send(msg).is_err() {
                break;
            }
        }
    });
    rx
}
