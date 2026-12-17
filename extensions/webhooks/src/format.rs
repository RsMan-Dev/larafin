//! What an event says, and the requests that carry it to each service. Pure: the host is called in `lib.rs`.

use larafin_sdk::{Event, EventKind, Request, encode, serde_json::{self, Value, json}};
use serde::Deserialize;

use crate::Settings;

/// A library item, as the Jellyfin API lists it.
#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub series_name: Option<String>,
    pub parent_index_number: Option<u32>,
    pub index_number: Option<u32>,
    pub production_year: Option<u32>,
    pub overview: Option<String>,
}

/// One message: sent to every service, with what it covers.
pub struct Notice {
    pub title: String,
    pub body: String,
    pub link: Option<String>,
    pub image: Option<String>,
    pub items: Vec<String>,
}

const HIDDEN: [&str; 8] = ["Folder", "CollectionFolder", "Season", "Series", "MusicAlbum", "MusicArtist", "BoxSet", "Playlist"];

/// The public address without its trailing slash, when one is set.
pub fn base(public_url: &str) -> Option<&str> {
    Some(public_url.trim_end_matches('/')).filter(|url| !url.is_empty())
}

pub fn wanted(entry: &Entry) -> bool {
    !HIDDEN.contains(&entry.kind.as_str())
}

pub fn title(entry: &Entry) -> String {
    let name = entry.name.as_str();
    match (entry.kind.as_str(), &entry.series_name, entry.production_year) {
        ("Episode", Some(series), _) => {
            format!("{series} S{:02}E{:02} · {name}", entry.parent_index_number.unwrap_or(0), entry.index_number.unwrap_or(0))
        }
        (_, _, Some(year)) => format!("{name} ({year})"),
        _ => name.to_owned(),
    }
}

fn overview(entry: &Entry) -> String {
    entry.overview.as_deref().unwrap_or_default().chars().take(300).collect()
}

fn link(base: Option<&str>, id: &str) -> Option<String> {
    base.map(|base| format!("{base}/web/items/{id}"))
}

fn image(base: Option<&str>, id: &str) -> Option<String> {
    base.map(|base| format!("{base}/Items/{id}/Images/Primary?maxWidth=400"))
}

/// One message per item up to five; beyond that, one summary of the first ten titles.
pub fn library(entries: &[Entry], base: Option<&str>) -> Vec<Notice> {
    let entries: Vec<&Entry> = entries.iter().filter(|entry| wanted(entry)).collect();
    if entries.len() > 5 {
        let titles: Vec<String> = entries.iter().map(|entry| title(entry)).collect();
        let shown: Vec<&str> = titles.iter().take(10).map(String::as_str).collect();
        let mut body = shown.join("\n");
        if titles.len() > 10 {
            body.push_str(&format!("\nand {} more", titles.len() - 10));
        }
        let count = titles.len();
        return vec![Notice { title: format!("{count} new items"), body, link: None, image: None, items: titles }];
    }
    entries
        .iter()
        .map(|entry| {
            let name = title(entry);
            Notice { title: name.clone(), body: overview(entry), link: link(base, &entry.id), image: image(base, &entry.id), items: vec![name] }
        })
        .collect()
}

/// `<user> started|stopped <title>`, with the item's link and poster.
pub fn playback(verb: &str, user: &str, entry: &Entry, base: Option<&str>) -> Notice {
    let name = title(entry);
    Notice {
        title: format!("{user} {verb} {name}"),
        body: String::new(),
        link: link(base, &entry.id),
        image: image(base, &entry.id),
        items: vec![name],
    }
}

/// `<user> created` or `<user> signed in`.
pub fn account(verb: &str, user: &str) -> Notice {
    Notice { title: format!("{user} {verb}"), body: String::new(), link: None, image: None, items: Vec::new() }
}

pub fn kind_name(kind: &EventKind) -> &'static str {
    match kind {
        EventKind::PlaybackStart => "playback-start",
        EventKind::PlaybackProgress => "playback-progress",
        EventKind::PlaybackStop => "playback-stop",
        EventKind::ItemAdded => "item-added",
        EventKind::ItemUpdated => "item-updated",
        EventKind::ItemRemoved => "item-removed",
        EventKind::UserCreated => "user-created",
        EventKind::UserDeleted => "user-deleted",
        EventKind::UserSignedIn => "user-signed-in",
        EventKind::LibraryScanned => "library-scanned",
        EventKind::TaskCompleted => "task-completed",
        EventKind::UserDataSaved => "user-data-saved",
    }
}

/// The non-empty parts, one per line.
fn lines(parts: &[&str]) -> String {
    parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join("\n")
}

fn plain(notice: &Notice) -> String {
    lines(&[notice.title.as_str(), notice.body.as_str(), notice.link.as_deref().unwrap_or_default()])
}

fn discord(notice: &Notice) -> Value {
    let mut embed = json!({"title": notice.title});
    if !notice.body.is_empty() {
        embed["description"] = notice.body.clone().into();
    }
    if let Some(link) = &notice.link {
        embed["url"] = link.clone().into();
    }
    if let Some(image) = &notice.image {
        embed["thumbnail"] = json!({"url": image});
    }
    json!({"username": "Larafin", "embeds": [embed]})
}

/// A title that is not ASCII cannot travel in a header: it leads the body instead.
fn ntfy(url: &str, notice: &Notice) -> Request {
    let ascii = notice.title.is_ascii();
    let body = if ascii { notice.body.clone() } else { lines(&[notice.title.as_str(), notice.body.as_str()]) };
    let mut request = Request::get(url);
    request.method = "POST".into();
    request.body = body.into_bytes();
    if ascii {
        request = request.with_header("Title", &notice.title);
    }
    if let Some(link) = &notice.link {
        request = request.with_header("Click", link);
    }
    request.with_header("Tags", "tv")
}

/// One request per configured service; a service is off while its address or token is empty.
pub fn requests(settings: &Settings, event: &Event, notice: &Notice) -> Vec<(&'static str, Request)> {
    let mut out = Vec::new();
    if !settings.discord_url.is_empty() {
        out.push(("discord", Request::post_json(&settings.discord_url, &discord(notice))));
    }
    if !settings.slack_url.is_empty() {
        out.push(("slack", Request::post_json(&settings.slack_url, &json!({"text": plain(notice)}))));
    }
    if !settings.ntfy_url.is_empty() {
        out.push(("ntfy", ntfy(&settings.ntfy_url, notice)));
    }
    if !settings.gotify_url.is_empty() && !settings.gotify_token.is_empty() {
        let url = format!("{}/message?token={}", settings.gotify_url.trim_end_matches('/'), encode(&settings.gotify_token));
        let message = if notice.body.is_empty() { &notice.title } else { &notice.body };
        out.push(("gotify", Request::post_json(&url, &json!({"title": notice.title, "message": message, "priority": 5}))));
    }
    if !settings.telegram_token.is_empty() && !settings.telegram_chat.is_empty() {
        let url = format!("https://api.telegram.org/bot{}/sendMessage", settings.telegram_token);
        let body = json!({"chat_id": settings.telegram_chat, "text": plain(notice), "disable_web_page_preview": false});
        out.push(("telegram", Request::post_json(&url, &body)));
    }
    if !settings.generic_url.is_empty() {
        let data = serde_json::from_str::<Value>(&event.data).unwrap_or(Value::Null);
        let body = json!({
            "event": kind_name(&event.kind),
            "user": event.user,
            "item": event.item,
            "title": notice.title,
            "items": notice.items,
            "data": data,
        });
        out.push(("generic", Request::post_json(&settings.generic_url, &body)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: &str, name: &str) -> Entry {
        Entry { id: "abc".into(), name: name.into(), kind: kind.into(), ..Default::default() }
    }

    fn event(kind: EventKind) -> Event {
        Event { kind, user: None, item: None, data: "{}".into() }
    }

    fn settings(value: Value) -> Settings {
        serde_json::from_value(value).unwrap()
    }

    fn body(request: &Request) -> Value {
        serde_json::from_slice(&request.body).unwrap()
    }

    fn heat() -> Notice {
        Notice { title: "Heat (1995)".into(), body: "Crime".into(), link: Some("https://x/web/items/1".into()), image: None, items: vec![] }
    }

    #[test]
    fn episode_and_movie_titles() {
        let episode = Entry { series_name: Some("Show".into()), parent_index_number: Some(1), index_number: Some(2), ..entry("Episode", "Pilot") };
        assert_eq!(title(&episode), "Show S01E02 · Pilot");
        assert_eq!(title(&Entry { production_year: Some(1995), ..entry("Movie", "Heat") }), "Heat (1995)");
        assert_eq!(title(&entry("Movie", "Heat")), "Heat");
    }

    #[test]
    fn more_than_five_items_make_one_summary() {
        let entries: Vec<Entry> = (1..=12).map(|i| entry("Movie", &format!("M{i}"))).collect();
        let notices = library(&entries, None);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].title, "12 new items");
        let lines: Vec<&str> = notices[0].body.lines().collect();
        assert_eq!(lines.len(), 11);
        assert_eq!((lines[0], lines[9], lines[10]), ("M1", "M10", "and 2 more"));
        assert_eq!(notices[0].items.len(), 12);
    }

    #[test]
    fn five_items_get_a_message_each_with_links() {
        let entries: Vec<Entry> = (1..=5).map(|i| entry("Movie", &format!("M{i}"))).collect();
        let notices = library(&entries, Some("https://x"));
        assert_eq!(notices.len(), 5);
        assert_eq!(notices[0].link.as_deref(), Some("https://x/web/items/abc"));
        assert_eq!(notices[0].image.as_deref(), Some("https://x/Items/abc/Images/Primary?maxWidth=400"));
    }

    #[test]
    fn containers_are_not_announced() {
        let entries = [entry("Folder", "A"), entry("Series", "B"), entry("Season", "C"), entry("Movie", "D")];
        let titles: Vec<String> = library(&entries, None).into_iter().map(|n| n.title).collect();
        assert_eq!(titles, ["D"]);
    }

    #[test]
    fn discord_embed_shape() {
        let s = settings(json!({"discord_url": "https://d.example/hook"}));
        let out = requests(&s, &event(EventKind::LibraryScanned), &heat());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, "discord");
        assert_eq!(
            body(&out[0].1),
            json!({"username": "Larafin", "embeds": [{"title": "Heat (1995)", "description": "Crime", "url": "https://x/web/items/1"}]})
        );
    }

    #[test]
    fn telegram_text_and_url() {
        let s = settings(json!({"telegram_token": "T", "telegram_chat": "-1"}));
        let out = requests(&s, &event(EventKind::LibraryScanned), &heat());
        assert_eq!(out[0].1.path, "https://api.telegram.org/botT/sendMessage");
        assert_eq!(body(&out[0].1)["text"], "Heat (1995)\nCrime\nhttps://x/web/items/1");
    }

    #[test]
    fn ntfy_title_in_a_header_only_when_ascii() {
        let s = settings(json!({"ntfy_url": "https://n.example/topic"}));
        let ascii = &requests(&s, &event(EventKind::LibraryScanned), &heat())[0].1;
        assert!(ascii.headers.contains(&("Title".into(), "Heat (1995)".into())));
        assert!(ascii.headers.contains(&("Click".into(), "https://x/web/items/1".into())));
        assert_eq!(ascii.body, b"Crime");

        let accented = Notice { title: "Été".into(), ..heat() };
        let request = &requests(&s, &event(EventKind::LibraryScanned), &accented)[0].1;
        assert!(!request.headers.iter().any(|(name, _)| name == "Title"));
        assert_eq!(request.body, "Été\nCrime".as_bytes());
    }

    #[test]
    fn off_while_unset() {
        let s = settings(json!({"gotify_url": "https://g.example", "telegram_token": "T"}));
        assert!(requests(&s, &event(EventKind::LibraryScanned), &heat()).is_empty());
    }
}
