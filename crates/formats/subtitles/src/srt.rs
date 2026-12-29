//! The cues of a SubRip text, as Jellyfin's track events.

use serde::Serialize;

/// A cue as Jellyfin's `TrackEvent`: its number from 1, its text and its times in ticks of 100 ns.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct TrackEvent {
    pub(crate) id: String,
    pub(crate) text: String,
    pub(crate) start_position_ticks: i64,
    pub(crate) end_position_ticks: i64,
}

/// The cues of an SRT as Jellyfin's `TrackEvent`s, numbered from 1; a cue with a bad time line is skipped.
pub fn track_events(srt: &str) -> Vec<TrackEvent> {
    let srt = srt.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut events = Vec::new();
    for block in srt.split("\n\n").map(str::trim).filter(|b| !b.is_empty()) {
        let lines: Vec<&str> = block.lines().collect();
        let Some(at) = lines.iter().position(|l| l.contains("-->")) else { continue };
        let Some((start, end)) = lines[at].split_once("-->") else { continue };
        let end = end.split_whitespace().next().unwrap_or_default();
        let (Some(start_position_ticks), Some(end_position_ticks)) = (ticks(start), ticks(end)) else { continue };
        events.push(TrackEvent { id: (events.len() + 1).to_string(), text: lines[at + 1..].join("\n"), start_position_ticks, end_position_ticks });
    }
    events
}

/// `00:00:02,000` as ticks of 100 ns: 20000000.
fn ticks(time: &str) -> Option<i64> {
    let (hms, ms) = time.trim().split_once([',', '.'])?;
    let [h, m, s]: [i64; 3] = hms.split(':').map(|p| p.parse().ok()).collect::<Option<Vec<_>>>()?.try_into().ok()?;
    Some(((h * 3600 + m * 60 + s) * 1000 + ms.parse::<i64>().ok()?) * 10_000)
}

#[cfg(test)]
mod tests {
    use super::track_events;

    #[test]
    fn srt_cues_become_numbered_track_events_in_ticks() {
        let events = track_events("\u{feff}1\r\n00:00:02,000 --> 00:00:06,000\r\nBonjour\r\nLa suite\r\n\r\n2\n00:01:00,500 --> 00:01:01,000 X1:0\nSalut\n");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].id, "1");
        assert_eq!((events[0].start_position_ticks, events[0].end_position_ticks), (20_000_000, 60_000_000));
        assert_eq!(events[0].text, "Bonjour\nLa suite");
        assert_eq!((events[1].id.as_str(), events[1].start_position_ticks), ("2", 605_000_000));
    }

    #[test]
    fn an_empty_text_gives_no_events() {
        assert!(track_events("").is_empty());
        assert!(track_events("\n\n\n").is_empty());
    }

    #[test]
    fn a_cue_without_text_has_an_empty_text() {
        let events = track_events("1\n00:00:01,000 --> 00:00:02,000\n\n2\n00:00:03,000 --> 00:00:04,000\nB\n");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].text, "");
    }

    #[test]
    fn a_cue_with_a_bad_time_field_is_skipped_and_the_numbers_go_on() {
        let events = track_events("1\n00:0x:01,000 --> 00:00:02,000\nA\n\n2\n00:00:03,000 --> 00:00:04,000\nB\n");
        assert_eq!(events.len(), 1);
        assert_eq!((events[0].id.as_str(), events[0].text.as_str()), ("1", "B"));
    }

    #[test]
    fn a_time_line_without_an_arrow_is_skipped() {
        assert!(track_events("1\n00:00:01,000 00:00:02,000\nA\n").is_empty());
    }

    #[test]
    fn the_last_cue_without_a_blank_line_after_it_is_read() {
        let events = track_events("1\n00:00:01,000 --> 00:00:02,000\nA");
        assert_eq!((events.len(), events[0].text.as_str()), (1, "A"));
    }

    #[test]
    fn a_time_with_a_dot_separator_is_read() {
        let events = track_events("1\n00:00:01.500 --> 00:00:02.000\nA\n");
        assert_eq!((events[0].start_position_ticks, events[0].end_position_ticks), (15_000_000, 20_000_000));
    }

    #[test]
    fn tags_stay_in_the_text_of_a_track_event() {
        let events = track_events("1\n00:00:01,000 --> 00:00:02,000\n<i>Bas</i>\n");
        assert_eq!(events[0].text, "<i>Bas</i>");
    }
}
