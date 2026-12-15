//! CSV as spreadsheets read it: RFC 4180 quoting, a BOM for Excel, and no cell a formula could start with.

pub fn document(header: &[&str], rows: &[Vec<String>]) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    let head: Vec<String> = header.iter().map(|h| h.to_string()).collect();
    for line in std::iter::once(&head).chain(rows) {
        out.push_str(&line.iter().map(|c| cell(c)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    out.into_bytes()
}

/// A negative number such as `-12` or `-12.5`: a value, not a formula, so it is left as it is.
fn negative_number(text: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some(rest) = text.strip_prefix('-') else { return false };
    let (int, frac) = rest.split_once('.').unwrap_or((rest, "0"));
    digits(int) && digits(frac)
}

fn cell(text: &str) -> String {
    let risky = text.starts_with(['=', '+', '-', '@', '\t', '\r']) && !negative_number(text);
    let guarded = if risky { format!("'{text}") } else { text.to_owned() };
    if guarded.contains([',', '"', '\n', '\r']) { format!("\"{}\"", guarded.replace('"', "\"\"")) } else { guarded }
}

#[cfg(test)]
mod tests {
    use super::{cell, document};

    #[test]
    fn quotes_what_needs_it() {
        assert_eq!(cell("a,b"), "\"a,b\"");
        assert_eq!(cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(cell("two\nlines"), "\"two\nlines\"");
        assert_eq!(cell("plain"), "plain");
    }

    #[test]
    fn neutralises_formulas() {
        assert_eq!(cell("=1+1"), "'=1+1");
        assert_eq!(cell("+cmd"), "'+cmd");
        assert_eq!(cell("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(cell("-cmd"), "'-cmd");
        assert_eq!(cell("-1.2.3"), "'-1.2.3");
    }

    #[test]
    fn negative_numbers_are_left_alone() {
        assert_eq!(cell("-12.5"), "-12.5");
        assert_eq!(cell("-5"), "-5");
        assert_eq!(cell("-"), "'-");
    }

    #[test]
    fn document_has_bom_header_and_crlf() {
        let body = String::from_utf8(document(&["Name", "Year"], &[vec!["Heat".into(), "1995".into()]])).unwrap();
        assert_eq!(body, "\u{feff}Name,Year\r\nHeat,1995\r\n");
    }
}
