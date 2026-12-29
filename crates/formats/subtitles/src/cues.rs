//! The cues cut to a start and an end, and written back as SRT or WebVTT.

use crate::ass::cut_ass;
use crate::srt::{TrackEvent, track_events};

/// As Jellyfin's FilterEvents: cues that ended before the start are dropped, the others move back by it
/// unless `copy` keeps the timestamps, and cues starting after a positive `end` are dropped.
pub fn cut_events(events: Vec<TrackEvent>, start: i64, end: i64, copy: bool) -> Vec<TrackEvent> {
    events.into_iter().filter_map(|e| {
        let (start_position_ticks, end_position_ticks) = cut_span((e.start_position_ticks, e.end_position_ticks), start, end, copy)?;
        Some(TrackEvent { start_position_ticks, end_position_ticks, ..e })
    }).collect()
}

/// The times of one cue cut as `cut_events` does; `None` when it is dropped.
pub(crate) fn cut_span((from, to): (i64, i64), start: i64, end: i64, copy: bool) -> Option<(i64, i64)> {
    if from < start && to < start || end > 0 && from > end {
        return None;
    }
    Some(if copy { (from, to) } else { ((from - start).max(0), (to - start).max(0)) })
}

/// The cues of an SRT, WebVTT or ASS track cut as `cut_events` does, written back in the same format.
pub fn cut_text(text: &[u8], format: &str, start: i64, end: i64, copy: bool) -> Vec<u8> {
    if matches!(format, "ass" | "ssa") {
        return cut_ass(text, start, end, copy);
    }
    let stamp = |ticks: i64, sep: char| format!("{:02}:{:02}:{:02}{sep}{:03}", ticks / 36_000_000_000, ticks / 600_000_000 % 60, ticks / 10_000_000 % 60, ticks / 10_000 % 1000);
    let sep = if format == "vtt" { '.' } else { ',' };
    let mut out = String::from(if format == "vtt" { "WEBVTT\n\n" } else { "" });
    for (n, e) in cut_events(track_events(&String::from_utf8_lossy(text)), start, end, copy).iter().enumerate() {
        if format == "srt" {
            out += &format!("{}\n", n + 1);
        }
        out += &format!("{} --> {}\n{}\n\n", stamp(e.start_position_ticks, sep), stamp(e.end_position_ticks, sep), e.text);
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::{cut_events, cut_text};
    use crate::srt::track_events;

    const SRT: &str = "1\n00:00:02,000 --> 00:00:06,000\nBonjour\n\n2\n00:01:00,500 --> 00:01:01,000\nSalut\n";

    #[test]
    fn cues_before_the_start_are_dropped_and_the_others_move_back() {
        let events = cut_events(track_events(SRT), 30_000_000, 0, false);
        assert_eq!(events.len(), 2);
        assert_eq!((events[0].start_position_ticks, events[0].end_position_ticks), (0, 30_000_000));
        assert_eq!(events[1].start_position_ticks, 575_000_000);
    }

    #[test]
    fn a_start_after_every_cue_drops_them_all() {
        assert!(cut_events(track_events(SRT), 615_000_000, 0, false).is_empty());
    }

    #[test]
    fn an_end_drops_later_cues_and_copied_timestamps_stay() {
        assert_eq!(cut_events(track_events(SRT), 0, 300_000_000, false).len(), 1);
        let events = cut_events(track_events(SRT), 300_000_000, 0, true);
        assert_eq!((events.len(), events[0].start_position_ticks), (1, 605_000_000));
    }

    #[test]
    fn no_events_stay_no_events() {
        assert!(cut_events(Vec::new(), 300_000_000, 0, false).is_empty());
    }

    #[test]
    fn a_cut_srt_or_vtt_track_is_written_back_in_its_format() {
        let srt = SRT.as_bytes();
        assert_eq!(String::from_utf8(cut_text(srt, "srt", 300_000_000, 0, false)).unwrap(), "1\n00:00:30,500 --> 00:00:31,000\nSalut\n\n");
        assert_eq!(String::from_utf8(cut_text(srt, "vtt", 300_000_000, 0, false)).unwrap(), "WEBVTT\n\n00:00:30.500 --> 00:00:31.000\nSalut\n\n");
    }

    #[test]
    fn an_empty_srt_track_is_written_as_nothing() {
        assert_eq!(cut_text(b"", "srt", 300_000_000, 0, false), b"");
    }

    #[test]
    fn an_empty_vtt_track_keeps_its_header() {
        assert_eq!(cut_text(b"", "vtt", 0, 0, false), b"WEBVTT\n\n");
    }

    #[test]
    fn an_ssa_track_is_cut_as_an_ass_track() {
        let ass = b"[Events]\nDialogue: 0,0:01:00.50,0:01:01.00,Default,,0,0,0,,Salut\n";
        assert_eq!(String::from_utf8(cut_text(ass, "ssa", 300_000_000, 0, false)).unwrap(), "[Events]\nDialogue: 0,0:00:30.50,0:00:31.00,Default,,0,0,0,,Salut\n");
    }
}
