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
    let mut channels = Vec::new();
    let mut info = None;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            info = Some(rest);
        } else if !line.is_empty() && !line.starts_with('#') {
            let Some(rest) = info.take() else { continue };
            let (attrs, name) = split_info(rest);
            channels.push(TunerChannel { tvg_id: attr(attrs, "tvg-id"), name: name.to_owned(), number: attr(attrs, "tvg-chno"), logo: attr(attrs, "tvg-logo"), group: attr(attrs, "group-title"), url: line.to_owned() });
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
}
