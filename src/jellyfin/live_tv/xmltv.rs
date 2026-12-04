//! XMLTV guides: `<channel id>` names a guide channel, `<programme>` gives one programme with its start and stop times.

use laravel::time::Timestamp;
use laravel::time::fmt::strtime;
use serde::{Deserialize, Serialize};

use crate::xml::{Node, tree};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuideChannel {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuideProgram {
    pub channel: String,
    pub start: Timestamp,
    pub stop: Timestamp,
    pub title: String,
    pub sub_title: Option<String>,
    pub desc: Option<String>,
    pub categories: Vec<String>,
}

impl GuideProgram {
    /// Whether one of its categories is one of `names`, whatever the case.
    pub fn has(&self, names: &[&str]) -> bool {
        self.categories.iter().any(|c| names.iter().any(|n| c.eq_ignore_ascii_case(n)))
    }
}

/// The guide channels and the programmes of an XMLTV document; a malformed element is skipped.
pub fn parse_xmltv(text: &str) -> (Vec<GuideChannel>, Vec<GuideProgram>) {
    let (mut channels, mut programs) = (Vec::new(), Vec::new());
    let Some(root) = tree(text) else { return (channels, programs) };
    for node in &root.kids {
        match node.name.as_str() {
            "channel" => channels.extend(guide_channel(node)),
            "programme" => programs.extend(guide_program(node)),
            _ => {}
        }
    }
    (channels, programs)
}

fn guide_channel(node: &Node) -> Option<GuideChannel> {
    let id = node.attr("id")?.to_owned();
    let name = child(node, "display-name").unwrap_or_else(|| id.clone());
    Some(GuideChannel { id, name })
}

fn guide_program(node: &Node) -> Option<GuideProgram> {
    Some(GuideProgram {
        channel: node.attr("channel")?.to_owned(),
        start: xmltv_time(node.attr("start")?)?,
        stop: xmltv_time(node.attr("stop")?)?,
        title: child(node, "title")?,
        sub_title: child(node, "sub-title"),
        desc: child(node, "desc"),
        categories: node.kids.iter().filter(|k| k.name == "category").map(|k| k.text.clone()).collect(),
    })
}

fn child(node: &Node, name: &str) -> Option<String> {
    node.kids.iter().find(|k| k.name == name).map(|k| k.text.clone()).filter(|t| !t.is_empty())
}

/// `20261203180000 +0100`: the local time and its UTC offset, read as UTC when the offset is missing.
fn xmltv_time(text: &str) -> Option<Timestamp> {
    match strtime::parse("%Y%m%d%H%M%S %z", text) {
        Ok(time) => time.to_timestamp().ok(),
        Err(_) => strtime::parse("%Y%m%d%H%M%S", text).ok()?.to_datetime().ok()?.in_tz("UTC").ok().map(|z| z.timestamp()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_channels_and_programmes_in_utc() {
        let xml = r#"<?xml version="1.0"?>
<tv>
  <channel id="news.1"><display-name>News One</display-name></channel>
  <programme start="20261203180000 +0100" stop="20261203190000 +0100" channel="news.1">
    <title>Evening</title><sub-title>Weather &amp; more</sub-title><desc>Daily.</desc><category>News</category>
  </programme>
  <programme start="20261203200000 +0000" stop="20261203220000 +0000" channel="news.1">
    <title>Alien</title><category>Movie</category>
  </programme>
</tv>"#;
        let (channels, programs) = parse_xmltv(xml);
        assert_eq!(channels, vec![GuideChannel { id: "news.1".into(), name: "News One".into() }]);
        assert_eq!(programs.len(), 2);
        assert_eq!(programs[0].start.to_string(), "2026-12-03T17:00:00Z");
        assert_eq!(programs[0].stop.to_string(), "2026-12-03T18:00:00Z");
        assert_eq!(programs[0].sub_title.as_deref(), Some("Weather & more"));
        assert!(programs[1].has(&["movie"]) && !programs[0].has(&["movie"]));
        assert_eq!(xmltv_time("20261203180000 -0230").unwrap().to_string(), "2026-12-03T20:30:00Z");
        assert_eq!(xmltv_time("20261203180000").unwrap().to_string(), "2026-12-03T18:00:00Z");
        assert!(xmltv_time("2026").is_none());
    }
}
