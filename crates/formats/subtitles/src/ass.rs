//! The `Dialogue:` lines of an ASS track, cut in place.

use crate::cues::cut_span;

/// The `Dialogue:` lines of an ASS track cut as `cut_events` does; the header and the styles stay.
/// shortcut: a Dialogue line with a bad time is kept as it is, until the subtitle reader parses ASS.
pub(crate) fn cut_ass(text: &[u8], start: i64, end: i64, copy: bool) -> Vec<u8> {
    let mut out = String::new();
    for line in String::from_utf8_lossy(text).lines() {
        let Some(dialogue) = line.strip_prefix("Dialogue:") else {
            out += line;
            out.push('\n');
            continue;
        };
        let mut parts: Vec<String> = dialogue.splitn(10, ',').map(str::to_owned).collect();
        let times = parts.get(1).zip(parts.get(2)).and_then(|(s, e)| Some((ass_ticks(s)?, ass_ticks(e)?)));
        let Some(times) = times else {
            out += line;
            out.push('\n');
            continue;
        };
        let Some((s, e)) = cut_span(times, start, end, copy) else { continue };
        parts[1] = ass_stamp(s);
        parts[2] = ass_stamp(e);
        out += &format!("Dialogue:{}\n", parts.join(","));
    }
    out.into_bytes()
}

/// An ASS time `h:mm:ss.cc` in ticks.
fn ass_ticks(time: &str) -> Option<i64> {
    let (hms, cs) = time.trim().split_once('.')?;
    let &[h, m, s] = hms.split(':').map(str::parse::<i64>).collect::<Result<Vec<_>, _>>().ok()?.as_slice() else { return None };
    Some(((h * 3600 + m * 60 + s) * 100 + cs.parse::<i64>().ok()?) * 100_000)
}

fn ass_stamp(ticks: i64) -> String {
    let c = ticks / 100_000;
    format!("{}:{:02}:{:02}.{:02}", c / 360_000, c / 6_000 % 60, c / 100 % 60, c % 100)
}

#[cfg(test)]
mod tests {
    use super::cut_ass;

    #[test]
    fn a_cut_ass_track_keeps_its_header_and_moves_its_dialogues() {
        let ass = b"[Script Info]\nTitle: x\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:02.00,0:00:06.00,Default,,0,0,0,,Bonjour, toi\nDialogue: 0,0:01:00.50,0:01:01.00,Default,,0,0,0,,Salut\n";
        let cut = String::from_utf8(cut_ass(ass, 300_000_000, 0, false)).unwrap();
        assert_eq!(cut, "[Script Info]\nTitle: x\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:30.50,0:00:31.00,Default,,0,0,0,,Salut\n");
    }

    #[test]
    fn a_dialogue_with_a_bad_time_is_kept_as_it_is() {
        let ass = b"Dialogue: 0,0:0x:02.00,0:00:06.00,Default,,0,0,0,,Bonjour\n";
        assert_eq!(cut_ass(ass, 300_000_000, 0, false), ass);
    }

    #[test]
    fn a_dialogue_ending_before_the_start_is_dropped() {
        let ass = b"Dialogue: 0,0:00:02.00,0:00:06.00,Default,,0,0,0,,Bonjour\n";
        assert!(cut_ass(ass, 300_000_000, 0, false).is_empty());
    }

    #[test]
    fn an_empty_ass_track_is_written_as_nothing() {
        assert!(cut_ass(b"", 300_000_000, 0, false).is_empty());
    }
}
