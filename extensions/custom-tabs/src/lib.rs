//! Tabs of the web client's navigation: a link, or a Markdown page the server renders to safe HTML.

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Extension, Request, Response, host};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const KEY: &str = "tabs";
/// Holds the number each write of the tabs makes it count up to; the cached menus and pages carry it in their keys.
const VERSION: &str = "version";
const MAX_MARKDOWN: usize = 64 * 1024;
const TTL: u32 = 3600;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Tab {
    id: String,
    title: String,
    kind: String,
    url: String,
    markdown: String,
    users: Vec<String>,
    order: i64,
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A link the page may open: http or https with a host, and no spaces or control characters.
fn web_url(url: &str) -> bool {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty()) && url.chars().all(|c| !c.is_whitespace() && !c.is_control())
}

/// The inline construct at the start of `text`, as HTML and the length of its source; None when it is plain text.
fn span(text: &str) -> Option<(String, usize)> {
    if let Some(inner) = text.strip_prefix('`') {
        let end = inner.find('`')?;
        return Some((format!("<code>{}</code>", escape(&inner[..end])), end + 2));
    }
    if let Some(inner) = text.strip_prefix("**") {
        let end = inner.find("**")?;
        return Some((format!("<strong>{}</strong>", inline(&inner[..end])), end + 4));
    }
    if let Some(inner) = text.strip_prefix('*') {
        let end = inner.find('*')?;
        return Some((format!("<em>{}</em>", inline(&inner[..end])), end + 2));
    }
    let (label, rest) = text.strip_prefix('[')?.split_once(']')?;
    let href = rest.strip_prefix('(')?.split_once(')')?.0;
    if !web_url(href) {
        return None;
    }
    let html = format!(r#"<a href="{}" rel="noopener noreferrer" target="_blank">{}</a>"#, escape(href), escape(label));
    Some((html, label.len() + href.len() + 4))
}

fn inline(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let (html, used) = span(rest).unwrap_or_else(|| (escape(&c.to_string()), c.len_utf8()));
        out += &html;
        rest = &rest[used..];
    }
    out
}

fn close(open: Option<&str>) -> String {
    match open {
        Some("p") => "</p>".into(),
        Some("ul") => "</ul>".into(),
        _ => String::new(),
    }
}

/// Headings `#` to `###`, paragraphs (consecutive lines joined), bullet lists; everything else is escaped text.
fn markdown(source: &str) -> String {
    let mut html = String::new();
    let mut open = None;
    for line in source.lines().map(str::trim).chain(std::iter::once("")) {
        let hashes = line.len() - line.trim_start_matches('#').len();
        let heading = (1..=3).contains(&hashes).then(|| line[hashes..].strip_prefix(' ')).flatten();
        let item = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
        if let Some(text) = item {
            if open != Some("ul") {
                html += &close(open);
                html += "<ul>";
                open = Some("ul");
            }
            html += &format!("<li>{}</li>", inline(text));
        } else if let Some(text) = heading {
            html += &close(open);
            open = None;
            html += &format!("<h{hashes}>{}</h{hashes}>", inline(text));
        } else if line.is_empty() {
            html += &close(open);
            open = None;
        } else {
            if open != Some("p") {
                html += &close(open);
                html += "<p>";
                open = Some("p");
            } else {
                html += " ";
            }
            html += &inline(line);
        }
    }
    html
}

fn norm(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

/// Everyone sees a tab without users; the others only those listed, whatever the dashes of their ids.
fn visible(tab: &Tab, user: &str) -> bool {
    tab.users.is_empty() || tab.users.iter().any(|u| norm(u) == norm(user))
}

fn sorted(mut tabs: Vec<Tab>) -> Vec<Tab> {
    tabs.sort_by_key(|t| t.order);
    tabs
}

fn public(tab: &Tab) -> Value {
    json!({ "id": tab.id, "title": tab.title, "kind": tab.kind, "url": tab.url })
}

/// Checks a tab from the administrator and fills what its kind needs: an id when none is given.
fn check(tab: &mut Tab) -> Result<(), String> {
    tab.title = tab.title.trim().to_owned();
    if tab.title.is_empty() {
        return Err("the title is empty".into());
    }
    if tab.id.is_empty() {
        tab.id = format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    }
    if tab.id.len() > 64 || !tab.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err("the id is letters, digits, - and _".into());
    }
    match tab.kind.as_str() {
        "link" if web_url(&tab.url) => tab.markdown.clear(),
        "link" => return Err("the url must start with https:// or http://".into()),
        "page" if tab.markdown.len() <= MAX_MARKDOWN => tab.url.clear(),
        "page" => return Err("the markdown is at most 64 KiB".into()),
        _ => return Err("the kind is link or page".into()),
    }
    Ok(())
}

fn load() -> Result<Vec<Tab>, String> {
    host::get(KEY).map_or(Ok(Vec::new()), |b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
}

fn stored_version() -> u64 {
    host::get(VERSION).and_then(|b| String::from_utf8(b).ok()?.parse().ok()).unwrap_or(0)
}

/// Writes the tabs, then moves the version on, which empties the cached menus and pages.
fn store(tabs: Vec<Tab>) -> Result<Response, Response> {
    let bytes = serde_json::to_vec(&tabs).map_err(|e| fail(500, e.to_string()))?;
    host::set(KEY, &bytes);
    host::set(VERSION, (stored_version() + 1).to_string().as_bytes());
    Ok(Response::json(&sorted(tabs)))
}

/// The JSON kept under `key` for an hour; `make` runs only when nothing is kept.
fn kept(key: &str, make: impl FnOnce() -> Result<Value, Response>) -> Result<Response, Response> {
    let text = match host::cache_get(key) {
        Some(text) => text,
        None => {
            let text = make()?.to_string();
            host::cache_put(key, &text, TTL);
            text
        }
    };
    Ok(Response::new(200, "application/json", text.into_bytes()))
}

fn fail(status: u16, error: String) -> Response {
    Response::text(status, &error)
}

fn is_admin(user: &str) -> Result<bool, String> {
    let found: Value = host::api(&Request::get(&format!("/Users/{user}")))?.parse()?;
    Ok(found["Policy"]["IsAdministrator"].as_bool() == Some(true))
}

fn answer(request: &Request, user: &str) -> Result<Response, Response> {
    let (method, path) = (request.method.as_str(), request.path.as_str());
    if path.starts_with("/admin/") {
        match is_admin(user) {
            Ok(true) => {}
            Ok(false) => return Err(Response::text(403, "administrators only")),
            Err(e) => return Err(fail(500, e)),
        }
    }
    // Read before the tabs: a write in between leaves an entry under an old version, which nobody asks for again.
    let version = stored_version();
    let load_tabs = || load().map_err(|e| fail(500, e));
    match (method, path) {
        ("GET", "/tabs") => kept(&format!("menu:{version}:{user}"), || Ok(json!(sorted(load_tabs()?).iter().filter(|t| visible(t, user)).map(public).collect::<Vec<_>>()))),
        ("GET", p) if p.starts_with("/tabs/") => {
            let id = &p["/tabs/".len()..];
            kept(&format!("page:{version}:{user}:{id}"), || {
                let tabs = load_tabs()?;
                let tab = tabs.iter().find(|t| t.id == id && visible(t, user)).ok_or_else(|| Response::text(404, "no such tab"))?;
                let html = if tab.kind == "page" { markdown(&tab.markdown) } else { String::new() };
                Ok(json!({ "title": tab.title, "html": html }))
            })
        }
        ("GET", "/admin/tabs") => Ok(Response::json(&sorted(load_tabs()?))),
        ("POST", "/admin/tabs") => {
            let mut tabs = load_tabs()?;
            let mut tab: Tab = request.json().map_err(|e| fail(400, e))?;
            check(&mut tab).map_err(|e| fail(400, e))?;
            match tabs.iter_mut().find(|t| t.id == tab.id) {
                Some(old) => *old = tab,
                None => tabs.push(tab),
            }
            store(tabs)
        }
        ("DELETE", p) if p.starts_with("/admin/tabs/") => {
            let mut tabs = load_tabs()?;
            let before = tabs.len();
            tabs.retain(|t| t.id != p["/admin/tabs/".len()..]);
            if tabs.len() == before {
                return Err(Response::text(404, "no such tab"));
            }
            store(tabs)
        }
        ("POST", "/admin/order") => {
            let mut tabs = load_tabs()?;
            let ids: Vec<String> = request.json().map_err(|e| fail(400, e))?;
            for tab in &mut tabs {
                if let Some(at) = ids.iter().position(|id| *id == tab.id) {
                    tab.order = at as i64;
                }
            }
            store(tabs)
        }
        _ => Err(Response::text(404, "not found")),
    }
}

struct CustomTabs;

impl Extension for CustomTabs {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        answer(&request, &user).unwrap_or_else(|reply| reply)
    }
}

larafin_sdk::export!(CustomTabs);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_builds_headings_paragraphs_lists_and_inline_marks() {
        let source = "# One\n## Two\n### Three\n\nA **bold** and *soft* `code` line\ncontinued\n\n- first\n* [site](https://example.org/a?b=1&c=2)\n\n#### four";
        assert_eq!(
            markdown(source),
            "<h1>One</h1><h2>Two</h2><h3>Three</h3><p>A <strong>bold</strong> and <em>soft</em> <code>code</code> line continued</p><ul><li>first</li><li><a href=\"https://example.org/a?b=1&amp;c=2\" rel=\"noopener noreferrer\" target=\"_blank\">site</a></li></ul><p>#### four</p>"
        );
    }

    #[test]
    fn raw_html_and_unsafe_links_stay_text() {
        assert_eq!(markdown("<script>alert(1)</script>"), "<p>&lt;script&gt;alert(1)&lt;/script&gt;</p>");
        assert_eq!(markdown("[x](javascript:alert(1))"), "<p>[x](javascript:alert(1))</p>");
        assert_eq!(markdown("**open"), "<p>**open</p>");
    }

    #[test]
    fn only_http_links_are_accepted() {
        assert!(web_url("https://example.org/x") && web_url("http://a"));
        assert!(!web_url("javascript:alert(1)") && !web_url("https://") && !web_url("https://a b"));
    }

    #[test]
    fn tabs_are_filtered_by_user_and_sorted_by_order() {
        let tab = |id: &str, users: &[&str], order| Tab { id: id.into(), users: users.iter().map(|u| u.to_string()).collect(), order, ..Default::default() };
        let user = "0f1e2d3c-0000-0000-0000-000000000001";
        let tabs = vec![tab("b", &[], 2), tab("a", &["0f1e2d3c000000000000000000000001"], 1), tab("c", &["0f1e2d3c-0000-0000-0000-000000000002"], 0)];
        let ordered = sorted(tabs);
        let seen: Vec<&str> = ordered.iter().filter(|t| visible(t, user)).map(|t| t.id.as_str()).collect();
        assert_eq!(seen, ["a", "b"]);
    }

    #[test]
    fn a_tab_is_checked_before_it_is_stored() {
        let mut link = Tab { title: " Docs ".into(), kind: "link".into(), url: "https://docs.example".into(), markdown: "x".into(), ..Default::default() };
        check(&mut link).unwrap();
        assert!(link.markdown.is_empty() && link.title == "Docs" && !link.id.is_empty());
        let mut script = Tab { title: "x".into(), kind: "link".into(), url: "javascript:alert(1)".into(), ..Default::default() };
        assert!(check(&mut script).is_err());
        let mut long = Tab { title: "p".into(), kind: "page".into(), markdown: "a".repeat(MAX_MARKDOWN + 1), ..Default::default() };
        assert!(check(&mut long).is_err());
    }
}
