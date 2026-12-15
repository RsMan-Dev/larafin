//! The newsletter's subject, text and HTML. Pure: the host is called in `lib.rs`.

use crate::plan::{Digest, Line, Show};

/// The public address without its trailing slash, when one is set.
pub fn base(public_url: &str) -> Option<&str> {
    Some(public_url.trim_end_matches('/')).filter(|url| !url.is_empty())
}

pub fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

pub fn subject(prefix: &str, digest: &Digest) -> String {
    format!("{prefix}{} new in your library", digest.len())
}

/// One line of the mail: its title, and its link and poster when the public address is set.
struct Row {
    title: String,
    link: Option<String>,
    image: Option<String>,
}

struct Section {
    heading: &'static str,
    rows: Vec<Row>,
}

fn row(base: Option<&str>, id: &str, title: String) -> Row {
    Row {
        title,
        link: base.map(|base| format!("{base}/web/items/{id}")),
        image: base.map(|base| format!("{base}/Items/{id}/Images/Primary?maxWidth=200")),
    }
}

fn lines(base: Option<&str>, lines: &[Line]) -> Vec<Row> {
    lines.iter().map(|line| row(base, &line.id, line.title.clone())).collect()
}

fn summary(show: &Show) -> String {
    match show.episodes.len() {
        1 => format!("{} — 1 new episode", show.name),
        count => format!("{} — {count} new episodes", show.name),
    }
}

/// The sections that have something in them, in the order of the mail.
fn sections(digest: &Digest, base: Option<&str>) -> Vec<Section> {
    let shows = digest.series.iter().map(|show| row(base, &show.id, summary(show))).collect();
    vec![
        Section { heading: "Movies", rows: lines(base, &digest.movies) },
        Section { heading: "Series", rows: shows },
        Section { heading: "Albums", rows: lines(base, &digest.albums) },
    ]
    .into_iter()
    .filter(|section| !section.rows.is_empty())
    .collect()
}

pub fn text(digest: &Digest, base: Option<&str>) -> String {
    let mut out = String::from("New in your library\n");
    if digest.is_empty() {
        out.push_str("\nNothing new.\n");
    }
    for section in sections(digest, base) {
        out.push_str(&format!("\n{}\n", section.heading));
        for row in section.rows {
            out.push_str(&format!("- {}", row.title));
            if let Some(link) = row.link {
                out.push_str(&format!(" {link}"));
            }
            out.push('\n');
        }
    }
    out
}

pub fn html(digest: &Digest, base: Option<&str>) -> String {
    let mut out = String::from(
        "<!doctype html><html><body style=\"font-family:sans-serif;color:#222\"><h1 style=\"font-size:20px\">New in your library</h1>",
    );
    if digest.is_empty() {
        out.push_str("<p>Nothing new.</p>");
    }
    for section in sections(digest, base) {
        out.push_str(&format!("<h2 style=\"font-size:16px\">{}</h2><table style=\"border-collapse:collapse\">", section.heading));
        for row in section.rows {
            let image = row.image.map_or(String::new(), |src| {
                format!("<img src=\"{}\" alt=\"\" width=\"100\" style=\"display:block;border-radius:4px\">", esc(&src))
            });
            let title = match row.link {
                Some(href) => format!("<a href=\"{}\" style=\"color:#1a5fb4\">{}</a>", esc(&href), esc(&row.title)),
                None => esc(&row.title),
            };
            out.push_str(&format!("<tr><td style=\"padding:4px\">{image}</td><td style=\"padding:4px\">{title}</td></tr>"));
        }
        out.push_str("</table>");
    }
    out.push_str("</body></html>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest() -> Digest {
        Digest {
            movies: vec![Line { id: "m".into(), title: "<b>Film</b> (2026)".into() }],
            series: vec![Show { id: "s".into(), name: "Tom & Jerry".into(), episodes: vec!["S01E01 · A".into(), "S01E02 · B".into()] }],
            albums: Vec::new(),
        }
    }

    #[test]
    fn escapes_every_special_character() {
        assert_eq!(esc("<a href=\"x\">&'</a>"), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;&lt;/a&gt;");
    }

    #[test]
    fn text_groups_episodes_and_links_when_public() {
        let public = text(&digest(), Some("https://l.example"));
        assert!(public.contains("- <b>Film</b> (2026) https://l.example/web/items/m\n"));
        assert!(public.contains("- Tom & Jerry — 2 new episodes https://l.example/web/items/s\n"));
        assert!(!public.contains("Albums"));
        assert!(!text(&digest(), None).contains("http"));
    }

    #[test]
    fn html_escapes_names_and_has_posters() {
        let html = html(&digest(), Some("https://l.example"));
        assert!(html.contains("&lt;b&gt;Film&lt;/b&gt; (2026)"));
        assert!(html.contains("Tom &amp; Jerry — 2 new episodes"));
        assert!(html.contains("<img src=\"https://l.example/Items/m/Images/Primary?maxWidth=200\""));
        assert!(!html.contains("<b>Film"));
    }

    #[test]
    fn empty_digest_says_nothing_new() {
        assert!(html(&Digest::default(), None).contains("Nothing new."));
        assert_eq!(subject("[L] ", &digest()), "[L] 3 new in your library");
    }
}
