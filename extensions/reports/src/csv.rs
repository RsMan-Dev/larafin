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

fn cell(text: &str) -> String {
    let guarded = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{text}") } else { text.to_owned() };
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
        assert_eq!(cell("-5"), "'-5");
        assert_eq!(cell("@SUM(A1)"), "'@SUM(A1)");
    }

    #[test]
    fn document_has_bom_header_and_crlf() {
        let body = String::from_utf8(document(&["Name", "Year"], &[vec!["Heat".into(), "1995".into()]])).unwrap();
        assert_eq!(body, "\u{feff}Name,Year\r\nHeat,1995\r\n");
    }
}
