use serde::Serialize;


#[derive(Default, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Lyrics {
    pub metadata: LyricMetadata,
    pub lyrics: Vec<LyricLine>,
}

#[derive(Default, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LyricMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LyricLine {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cues: Option<Vec<()>>,
}

/// Parses LRC like Jellyfin: `[mm:ss.xx]` gives `Start` in ticks, metadata tags are ignored, other lines are text.
pub(crate) fn parse_lrc(text: &str) -> Lyrics {
    let mut parsed = Lyrics::default();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let Some((tag, value)) = line.strip_prefix('[').and_then(|r| r.split_once(']')) else {
            parsed.lyrics.push(LyricLine { text: line.to_owned(), start: None, cues: None });
            continue;
        };
        if tag.split_once(':').is_some_and(|(key, _)| METADATA_TAGS.contains(&key)) {
            continue;
        }
        let start = stamp(tag);
        parsed.lyrics.push(LyricLine { text: if start.is_some() { value } else { line }.to_owned(), start, cues: start.map(|_| Vec::new()) });
    }
    // A synced text ends on its last stamped line: the empty piece after a final newline is not a line.
    if parsed.lyrics.iter().any(|l| l.start.is_some()) && parsed.lyrics.last().is_some_and(|l| l.start.is_none() && l.text.is_empty()) {
        parsed.lyrics.pop();
    }
    parsed
}

/// LRC header tags, which Jellyfin does not read nor show as text.
const METADATA_TAGS: [&str; 9] = ["ar", "ti", "al", "by", "offset", "length", "au", "re", "ve"];

/// `mm:ss.xx` as ticks, 10 000 000 per second.
fn stamp(tag: &str) -> Option<i64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let total = minutes.parse::<f64>().ok()? * 60.0 + seconds.parse::<f64>().ok()?;
    Some((total * 1e7).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::parse_lrc;

    #[test]
    fn stamps_become_ticks_and_metadata_tags_are_ignored() {
        let lyrics = parse_lrc("[ar:Daft Punk]\n[00:12.50]Hello\nplain");
        assert_eq!(serde_json::to_string(&lyrics.metadata).unwrap(), "{}");
        assert_eq!(lyrics.lyrics[0].start, Some(125_000_000));
        assert_eq!(lyrics.lyrics[0].cues, Some(Vec::new()));
        assert_eq!(lyrics.lyrics[1].start, None);
        assert_eq!(lyrics.lyrics[1].cues, None);
        assert_eq!(lyrics.lyrics[1].text, "plain");
    }

    #[test]
    fn header_tags_are_no_text_and_synced_text_has_no_trailing_line() {
        let lyrics = parse_lrc("[ar:X]\n[offset:500]\n[00:01.00]a\n");
        assert_eq!(serde_json::to_string(&lyrics.metadata).unwrap(), "{}");
        assert_eq!(lyrics.lyrics.len(), 1);
        assert_eq!(lyrics.lyrics[0].text, "a");
        assert_eq!(lyrics.lyrics[0].start, Some(10_000_000));
        assert_eq!(lyrics.lyrics[0].cues, Some(Vec::new()));
    }

    #[test]
    fn unsynced_text_keeps_the_empty_line_after_a_final_newline() {
        let lyrics = parse_lrc("a\r\nb\n");
        let texts: Vec<&str> = lyrics.lyrics.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["a", "b", ""]);
        assert!(lyrics.lyrics.iter().all(|l| l.start.is_none() && l.cues.is_none()));
    }
}
