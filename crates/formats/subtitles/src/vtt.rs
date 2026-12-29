//! WebVTT from ffmpeg's SubRip: ffmpeg's own WebVTT muxer drops the ASS position (`{\anN}`) that its SubRip keeps,
//! so a sign at the top of the picture would show at the bottom.

/// The cues of `srt` as WebVTT, `{\anN}` turned into cue settings, other ASS overrides and font tags removed.
pub fn from_srt(srt: &str) -> String {
    let srt = srt.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut out = String::from("WEBVTT\n");
    for block in srt.split("\n\n").map(str::trim).filter(|b| !b.is_empty()) {
        let lines: Vec<&str> = block.lines().collect();
        let Some(at) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let text = lines[at + 1..].join("\n");
        let mut cue = format!("\n{}", lines[at].replace(',', "."));
        if let Some(settings) = settings(&text) {
            cue.push(' ');
            cue.push_str(settings);
        }
        cue.push('\n');
        cue.push_str(&escape(&strip(&text)));
        out.push_str(&cue);
        out.push('\n');
    }
    out
}

/// As Jellyfin's `GetVttTimestampMap`: the MPEG-TS clock of the segment, announced in the WebVTT header.
pub fn vtt_time_map(vtt: Vec<u8>, mpegts: i64) -> Vec<u8> {
    let header = format!("WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:{mpegts},LOCAL:00:00:00.000");
    String::from_utf8_lossy(&vtt).replacen("WEBVTT", &header, 1).into_bytes()
}

/// The cue settings of the first `{\anN}` (numeric keypad layout), as Jellyfin places a top line.
fn settings(text: &str) -> Option<&'static str> {
    let n = text.split("{\\an").nth(1)?.chars().next()?.to_digit(10)?;
    Some(match n {
        7 => "line:20% align:start",
        8 => "line:20%",
        9 => "line:20% align:end",
        4 => "line:50% align:start",
        5 => "line:50%",
        6 => "line:50% align:end",
        1 => "align:start",
        3 => "align:end",
        _ => return None,
    })
}

/// The text without `{…}` overrides nor `<font …>` tags, which WebVTT does not know; `<i>`, `<b>`, `<u>` stay.
fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(['{', '<']) {
        out.push_str(&rest[..i]);
        let close = if rest[i..].starts_with('{') { '}' } else { '>' };
        let end = rest[i..].find(close).map(|e| i + e + 1);
        match end {
            Some(end) if close == '}' || rest[i..end].starts_with("<font") || rest[i..end].starts_with("</font") => {}
            Some(end) => out.push_str(&rest[i..end]),
            None => {
                out.push_str(&rest[i..]);
                return out;
            }
        }
        rest = &rest[end.unwrap()..];
    }
    out.push_str(rest);
    out
}

/// A bare `&` is not valid WebVTT text; entities already written stay.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        let after = &text[i + c.len_utf8()..];
        let entity = after.split_once(';').map(|(e, _)| e).filter(|e| {
            !e.is_empty() && e.len() <= 8 && e.trim_start_matches('#').chars().all(|c| c.is_ascii_alphanumeric())
        });
        if c == '&' && entity.is_none() {
            out.push_str("&amp;");
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{from_srt, vtt_time_map};

    #[test]
    fn an_empty_srt_is_a_webvtt_file_without_cues() {
        assert_eq!(from_srt(""), "WEBVTT\n");
    }

    #[test]
    fn a_cue_without_text_keeps_its_timing_alone() {
        assert_eq!(from_srt("1\n00:00:01,000 --> 00:00:02,000\n"), "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\n\n");
    }

    #[test]
    fn an_unclosed_brace_stays_in_the_text() {
        assert_eq!(from_srt("1\n00:00:01,000 --> 00:00:02,000\nA {x\n"), "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nA {x\n");
    }

    #[test]
    fn a_time_map_goes_under_the_header_of_the_track() {
        let map = vtt_time_map(b"WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n".to_vec(), 1_800_000);
        assert_eq!(String::from_utf8(map).unwrap(), "WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:1800000,LOCAL:00:00:00.000\n\n00:00:01.000 --> 00:00:02.000\nHi\n");
    }

    #[test]
    fn an_empty_track_gets_no_time_map() {
        assert!(vtt_time_map(Vec::new(), 900_000).is_empty());
    }

    #[test]
    fn a_track_without_a_webvtt_header_is_left_as_it_is() {
        assert_eq!(vtt_time_map(b"Hi\n".to_vec(), 900_000), b"Hi\n");
    }

    #[test]
    fn keeps_the_position_and_simple_styles() {
        let srt = "1\r\n00:00:01,000 --> 00:00:04,000\r\n<font face=\"Sans\" size=\"20\"><i>Bas</i> & fin</font>\r\n\r\n2\r\n00:00:08,000 --> 00:00:12,000\r\n<font color=\"#ffff00\"><b>{\\an8}Haut</b></font>\r\n";
        assert_eq!(
            from_srt(srt),
            "WEBVTT\n\n00:00:01.000 --> 00:00:04.000\n<i>Bas</i> &amp; fin\n\n00:00:08.000 --> 00:00:12.000 line:20%\n<b>Haut</b>\n"
        );
    }

    #[test]
    fn keeps_entities_and_skips_blocks_without_timing() {
        assert_eq!(
            from_srt("junk\n\n00:00:01,000 --> 00:00:02,000\nA &amp; B\nC\n"),
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nA &amp; B\nC\n"
        );
        assert_eq!(
            from_srt("1\n00:00:01,000 --> 00:00:02,000\nDeuxième & écran\n"),
            "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nDeuxième &amp; écran\n"
        );
    }
}
