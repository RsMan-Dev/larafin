//! XMLTV guides: `<channel id>` names a guide channel, `<programme>` gives one programme with its start and stop times.

use laravel::time::Timestamp;
use laravel::time::civil::DateTime;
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
    let (clock, offset) = text.split_once(' ').unwrap_or((text, "+0000"));
    let part = |r: std::ops::Range<usize>| clock.get(r)?.parse::<i64>().ok();
    let local = DateTime::new(part(0..4)? as i16, part(4..6)? as i8, part(6..8)? as i8, part(8..10)? as i8, part(10..12)? as i8, part(12..14)? as i8, 0).ok()?;
    let zone = |r: std::ops::Range<usize>| offset.get(r)?.parse::<i64>().ok();
    let seconds = zone(1..3)? * 3600 + zone(3..5)? * 60;
    let seconds = if offset.starts_with('-') { -seconds } else { seconds };
    let utc = local.in_tz("UTC").ok()?.timestamp().as_second();
    Timestamp::from_second(utc - seconds).ok()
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
    }
}
