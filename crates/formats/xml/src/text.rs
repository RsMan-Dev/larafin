pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let reference = rest[at + 1..].split_once(';').and_then(|(name, after)| Some((entity(name)?, after)));
        match reference {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('&');
                rest = &rest[at + 1..];
            }
        }
    }
    out + rest
}

/// The character of `&name;`: a predefined entity, `#233` or `#xE9`.
fn entity(name: &str) -> Option<char> {
    match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "amp" => Some('&'),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{escape, unescape};

    #[test]
    fn escape_replaces_markup_characters() {
        assert_eq!(escape("<a href=\"x\">&</a>"), "&lt;a href=&quot;x&quot;&gt;&amp;&lt;/a&gt;");
    }

    #[test]
    fn escape_leaves_plain_text_unchanged() {
        assert_eq!(escape("plain text 1"), "plain text 1");
    }

    #[test]
    fn unescape_reads_predefined_entities() {
        assert_eq!(unescape("&lt;&gt;&quot;&apos;&amp;"), "<>\"'&");
    }

    #[test]
    fn unescape_reads_decimal_references() {
        assert_eq!(unescape("&#233;&#65;"), "éA");
    }

    #[test]
    fn unescape_reads_hexadecimal_references() {
        assert_eq!(unescape("&#xE9;&#X41;"), "éA");
    }

    #[test]
    fn unescape_keeps_unknown_entities() {
        assert_eq!(unescape("&nbsp; &bogus;"), "&nbsp; &bogus;");
    }

    #[test]
    fn unescape_keeps_a_lone_ampersand() {
        assert_eq!(unescape("fish & chips"), "fish & chips");
    }

    #[test]
    fn unescape_keeps_a_reference_outside_unicode() {
        assert_eq!(unescape("&#x110000;"), "&#x110000;");
    }

    #[test]
    fn unescape_of_empty_text_is_empty() {
        assert_eq!(unescape(""), "");
    }

    #[test]
    fn escaped_text_unescapes_to_the_original() {
        let text = "a & b < c > d \"e\" 'f' &amp;";
        assert_eq!(unescape(&escape(text)), text);
    }
}
