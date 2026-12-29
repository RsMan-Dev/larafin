//! M3U playlists of a tuner: each `#EXTINF` line names a channel and gives its guide id, logo and number; the next line is its stream.

#[derive(Clone, Debug, PartialEq)]
pub struct TunerChannel {
    pub tvg_id: Option<String>,
    pub name: String,
    pub number: Option<String>,
    pub logo: Option<String>,
    pub group: Option<String>,
    pub url: String,
}

pub fn parse_m3u(text: &str) -> Vec<TunerChannel> {
    // A byte order mark is the file's first character, whether or not the playlist has an `#EXTM3U` line before its channels.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut channels = Vec::new();
    let mut info = None;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            info = Some(rest);
        } else if !line.is_empty() && !line.starts_with('#') {
            let Some(rest) = info.take() else { continue };
            // Jellyfin skips entries that are not HTTP: a local path would let the stream read any file.
            let lower = line.to_ascii_lowercase();
            if !lower.starts_with("http://") && !lower.starts_with("https://") {
                continue;
            }
            let (attrs, title) = split_info(rest);
            let (prefix, name) = split_number(title);
            channels.push(TunerChannel {
                tvg_id: attr(attrs, "tvg-id").or_else(|| attr(attrs, "channel-id")),
                name: Some(name).filter(|n| !n.is_empty()).map(str::to_owned).or_else(|| attr(attrs, "tvg-name")).or_else(|| attr(attrs, "tvg-id")).unwrap_or_default(),
                number: number(attrs, prefix, line),
                logo: attr(attrs, "tvg-logo").or_else(|| attr(attrs, "logo")),
                group: attr(attrs, "group-title"),
                url: line.to_owned(),
            });
        }
    }
    channels
}

/// The attributes and the display name: the name follows the first comma outside quotes.
fn split_info(rest: &str) -> (&str, &str) {
    let mut quoted = false;
    for (i, c) in rest.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => return (&rest[..i], rest[i + 1..].trim()),
            _ => {}
        }
    }
    (rest, "")
}

/// SatIP names start with their number: `84. VOX` or `84.0 - VOX` is channel 84 named `VOX`.
fn split_number(title: &str) -> (Option<&str>, &str) {
    match title.split_once(' ') {
        Some((head, rest)) if valid_number(head.trim_matches('.')) => (Some(head.trim_matches('.')), rest.trim_matches([' ', '-'])),
        _ => (None, title),
    }
}

/// M3uParser.cs:170-255: `tvg-chno`, else a numeric `tvg-id` or `channel-id`, else the name's number, else the stream's file name.
fn number(attrs: &str, prefix: Option<&str>, url: &str) -> Option<String> {
    let numeric = |key| attr(attrs, key).filter(|n| valid_number(n));
    let from_ids = attr(attrs, "tvg-id").and_then(|_| numeric("tvg-id").or_else(|| numeric("channel-id")));
    let stem = url.rsplit('/').next().map(|f| f.rsplit_once('.').map_or(f, |(stem, _)| stem));
    numeric("tvg-chno").or(from_ids).or(prefix.map(str::to_owned)).or(stem.filter(|n| valid_number(n)).map(str::to_owned))
}

/// A number other than 0 and -1, which mean none.
fn valid_number(text: &str) -> bool {
    text != "0" && text != "-1" && text.parse::<f64>().is_ok_and(f64::is_finite)
}

/// The value of attribute `key` when it is set and not empty.
fn attr(attrs: &str, key: &str) -> Option<String> {
    let (_, after) = attrs.split_once(&format!(" {key}=\""))?;
    let (value, _) = after.split_once('"')?;
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_file_has_no_channels() {
        assert!(parse_m3u("").is_empty());
    }

    #[test]
    fn a_header_alone_has_no_channels() {
        assert!(parse_m3u("#EXTM3U\n").is_empty());
    }

    #[test]
    fn windows_line_endings_leave_no_carriage_return_in_the_stream() {
        let channels = parse_m3u("#EXTM3U\r\n#EXTINF:-1,News\r\nhttp://t/news\r\n");
        assert_eq!((channels[0].name.as_str(), channels[0].url.as_str()), ("News", "http://t/news"));
    }

    #[test]
    fn a_byte_order_mark_before_the_header_does_not_hide_the_channels() {
        let channels = parse_m3u("\u{feff}#EXTM3U\n#EXTINF:-1,News\nhttp://t/news\n");
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].name, "News");
    }

    #[test]
    fn a_byte_order_mark_before_the_first_info_line_keeps_its_channel() {
        let channels = parse_m3u("\u{feff}#EXTINF:-1,News\nhttp://t/news\n");
        assert_eq!((channels.len(), channels[0].name.as_str()), (1, "News"));
    }

    #[test]
    fn a_stream_without_its_info_line_is_skipped() {
        assert!(parse_m3u("http://t/orphan\n").is_empty());
    }

    #[test]
    fn a_line_without_attributes_has_no_guide_id_logo_or_group() {
        let channels = parse_m3u("#EXTINF:-1,Plain\nhttp://t/p\n");
        assert_eq!((channels[0].tvg_id.clone(), channels[0].logo.clone(), channels[0].group.clone(), channels[0].number.clone()), (None, None, None, None));
    }

    #[test]
    fn empty_attribute_values_count_as_missing() {
        let channels = parse_m3u("#EXTINF:-1 tvg-id=\"\" tvg-logo=\"\",News\nhttp://t/n\n");
        assert_eq!((channels[0].tvg_id.clone(), channels[0].logo.clone()), (None, None));
    }

    #[test]
    fn a_comma_inside_quotes_does_not_end_the_attributes() {
        let channels = parse_m3u("#EXTINF:-1 group-title=\"A, B\",Title\nhttp://t/x\n");
        assert_eq!((channels[0].group.as_deref(), channels[0].name.as_str()), (Some("A, B"), "Title"));
    }

    #[test]
    fn without_a_comma_the_name_falls_back_to_the_guide_id() {
        let channels = parse_m3u("#EXTINF:-1 tvg-id=\"x\"\nhttp://t/x\n");
        assert_eq!(channels[0].name, "x");
    }

    #[test]
    fn reads_guide_id_logo_and_number() {
        let text = "#EXTM3U\n#EXTINF:-1 tvg-id=\"news.1\" tvg-chno=\"7\" tvg-logo=\"http://img/n.png\" group-title=\"News\",News, One\nhttp://tuner/news\n#EXTINF:-1 tvg-name=\"Sports\",Sports\nhttp://tuner/sports\n";
        let channels = parse_m3u(text);
        assert_eq!(channels.len(), 2);
        assert_eq!(channels[0].tvg_id.as_deref(), Some("news.1"));
        assert_eq!(channels[0].number.as_deref(), Some("7"));
        assert_eq!(channels[0].logo.as_deref(), Some("http://img/n.png"));
        assert_eq!((channels[0].name.as_str(), channels[0].url.as_str()), ("News, One", "http://tuner/news"));
        assert_eq!((channels[1].tvg_id.clone(), channels[1].name.as_str()), (None, "Sports"));
    }

    #[test]
    fn skips_entries_that_are_not_http() {
        let text = "#EXTINF:-1,Local\n/etc/passwd\n#EXTINF:-1,File\nfile:///etc/passwd\n#EXTINF:-1,Web\nHTTPS://t/w\n";
        let names: Vec<String> = parse_m3u(text).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["Web"]);
    }

    #[test]
    fn falls_back_as_jellyfin_for_numbers_names_and_logos() {
        let text = "#EXTINF:0 channel-id=\"c9\" logo=\"http://img/v.png\",84. VOX\nhttp://t/a\n#EXTINF:-1 tvg-id=\"501\" tvg-name=\"Five\",\nhttp://t/b\n#EXTINF:-1,5 USA\nhttp://t/b\n#EXTINF:-1,Plain\nhttp://t/stream/12.ts\n";
        let c = parse_m3u(text);
        assert_eq!((c[0].name.as_str(), c[0].number.as_deref(), c[0].tvg_id.as_deref(), c[0].logo.as_deref()), ("VOX", Some("84"), Some("c9"), Some("http://img/v.png")));
        assert_eq!((c[1].name.as_str(), c[1].number.as_deref()), ("Five", Some("501")));
        assert_eq!((c[2].name.as_str(), c[2].number.as_deref()), ("USA", Some("5")));
        assert_eq!((c[3].name.as_str(), c[3].number.as_deref()), ("Plain", Some("12")));
    }
}
