//! Adds AniList's metadata to anime series and movies: overview, score, genres, tags, studios and artwork.

use std::collections::HashMap;

use larafin_sdk::{Extension, RemoteImage, Request, host};
use serde::Deserialize;
use serde_json::{Value, json};

const API: &str = "https://graphql.anilist.co";
const TTL: u32 = 600;
const HOUR: u32 = 3600;
/// AniList's documented limit, 90 requests a minute, currently degraded to 30 a minute: each call waits its turn under it rather than meet a 429.
const RATE: (u32, u32) = (30, 60);
/// How long a title search that found nothing is not asked again.
const MISS: u32 = 6 * HOUR;
const AGENT: &str = "larafin (https://github.com/RsMan-Dev/larafin)";
const FIELDS: &str = "id format seasonYear startDate { year } title { romaji english native } synonyms description coverImage { extraLarge } bannerImage averageScore genres tags { name rank isMediaSpoiler } studios { nodes { name isAnimationStudio } }";

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    genres: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { genres: "Anime,Animation".into() }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    id: Option<String>,
    name: String,
    #[serde(rename = "Type")]
    kind: String,
    production_year: Option<u32>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    provider_ids: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Answer {
    data: Option<Data>,
}

#[derive(Deserialize)]
struct Data {
    #[serde(rename = "Media")]
    media: Option<Media>,
    #[serde(rename = "Page")]
    page: Option<Page>,
}

#[derive(Deserialize)]
struct Page {
    media: Option<Vec<Media>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    id: u64,
    title: Title,
    format: Option<String>,
    season_year: Option<u32>,
    start_date: Option<Date>,
    description: Option<String>,
    cover_image: Option<Cover>,
    banner_image: Option<String>,
    average_score: Option<u32>,
    genres: Option<Vec<String>>,
    tags: Option<Vec<Tag>>,
    studios: Option<Studios>,
    synonyms: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct Date {
    year: Option<u32>,
}

#[derive(Deserialize)]
struct Title {
    romaji: Option<String>,
    english: Option<String>,
    native: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cover {
    extra_large: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tag {
    name: String,
    rank: Option<u32>,
    is_media_spoiler: bool,
}

#[derive(Deserialize)]
struct Studios {
    nodes: Option<Vec<Studio>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Studio {
    name: String,
    is_animation_studio: bool,
}

/// AniList's media of a series or movie that is anime (by genre, or known by its AniList id); none otherwise.
/// Kept in larafin's store for ten minutes per item, so the metadata and image hooks ask AniList once.
fn media_of(text: &str) -> Result<Option<Media>, String> {
    let item: Item = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if !matches!(item.kind.as_str(), "Series" | "Movie") {
        return Ok(None);
    }
    let settings = larafin_sdk::settings::<Settings>()?;
    let wanted: Vec<&str> = settings.genres.split(',').map(str::trim).filter(|genre| !genre.is_empty()).collect();
    let by_genre = item.genres.iter().any(|genre| wanted.iter().any(|w| w.eq_ignore_ascii_case(genre)));
    if !by_genre && !item.provider_ids.contains_key("AniList") {
        return Ok(None);
    }
    let key = item.id.as_ref().map(|id| format!("media:{id}"));
    let body = match key.as_deref().and_then(host::cache_get) {
        Some(body) => body.into_bytes(),
        None => {
            let Some(body) = query(&item)? else { return Ok(None) };
            if let Some(key) = &key {
                store(key, &body, TTL);
            }
            body
        }
    };
    let answer: Answer = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let media = match known_id(&item) {
        Some(_) => answer.data.and_then(|data| data.media),
        None => answer.data.and_then(|data| data.page).and_then(|page| choose(page.media.unwrap_or_default(), &item)),
    };
    if media.is_none() && known_id(&item).is_none() {
        host::cache_put(&miss_key(&item), "", MISS);
    }
    Ok(media)
}

/// The search result that is the item: of the formats fitting its kind, the first whose year is within one year of the item's,
/// then the first whose title is the item's name; none when no hit has either, as a fuzzy hit with neither is another work.
fn choose(found: Vec<Media>, item: &Item) -> Option<Media> {
    let fits = |media: &Media| match item.kind.as_str() {
        "Movie" => media.format.as_deref() == Some("MOVIE"),
        _ => matches!(media.format.as_deref(), Some("TV" | "TV_SHORT" | "ONA")),
    };
    let near = |media: &Media| {
        let year = media.start_date.as_ref().and_then(|date| date.year).or(media.season_year);
        matches!((item.production_year, year), (Some(theirs), Some(ours)) if theirs.abs_diff(ours) <= 1)
    };
    found.into_iter().filter(|media| fits(media) && (near(media) || same_title(media, &item.name))).min_by_key(|media| (!near(media), !same_title(media, &item.name)))
}

/// The id the item already has on AniList, which needs no title check.
fn known_id(item: &Item) -> Option<u64> {
    item.provider_ids.get("AniList").and_then(|id| id.parse::<u64>().ok())
}

/// The key of a title search that found nothing: the name and year AniList was asked for.
fn miss_key(item: &Item) -> String {
    format!("miss:{}:{:?}", item.name, item.production_year)
}

/// Whether one of the media's titles or synonyms is the item's name, once normalized.
fn same_title(media: &Media, name: &str) -> bool {
    let wanted = normal(name);
    let titles = [&media.title.romaji, &media.title.english, &media.title.native];
    titles.into_iter().flatten().chain(media.synonyms.iter().flatten()).any(|title| normal(title) == wanted)
}

/// Lowercase, without punctuation, with single spaces.
fn normal(text: &str) -> String {
    let kept: String = text.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).flat_map(char::to_lowercase).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The body of AniList's answer to the item's media query; none when AniList has no such media (404) or is paused after a 429.
fn query(item: &Item) -> Result<Option<Vec<u8>>, String> {
    if host::cache_get("backoff").is_some() {
        return Ok(None);
    }
    let known = known_id(item);
    if known.is_none() && host::cache_get(&miss_key(item)).is_some() {
        return Ok(None);
    }
    let (query, variables) = match known {
        Some(id) => (format!("query ($id: Int) {{ Media(id: $id) {{ {FIELDS} }} }}"), json!({ "id": id })),
        None => (
            format!("query ($search: String) {{ Page(perPage: 10) {{ media(search: $search, type: ANIME) {{ {FIELDS} }} }} }}"),
            json!({ "search": item.name }),
        ),
    };
    let body = json!({ "query": query, "variables": variables });
    if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
        return Err("AniList busy: no turn within 20 s".into());
    }
    let response = host::fetch(&Request::post_json(API, &body).with_header("User-Agent", AGENT))?;
    match response.status {
        404 => {
            if known.is_none() {
                host::cache_put(&miss_key(item), "", MISS);
            }
            Ok(None)
        }
        429 => {
            host::cache_put("backoff", "", HOUR);
            Err("AniList rate limit".into())
        }
        200..=299 => Ok(Some(response.body)),
        status => Err(format!("HTTP {status}")),
    }
}

/// Keeps `body` under `key` when it is text; another body is asked again next time.
fn store(key: &str, body: &[u8], seconds: u32) {
    if let Ok(text) = std::str::from_utf8(body) {
        host::cache_put(key, text, seconds);
    }
}

/// The text of an HTML description: line breaks kept, tags dropped, entities decoded.
fn plain_text(html: &str) -> String {
    let mut text = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else { break };
        text.push_str(&rest[..start]);
        if rest[start..].starts_with("<br") {
            text.push('\n');
        }
        rest = &rest[start + end + 1..];
    }
    text.push_str(rest);
    unescape(&text).trim().to_owned()
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        let decoded = rest[start + 1..].find(';').and_then(|end| entity(&rest[start + 1..start + 1 + end]).map(|c| (c, end)));
        out.push_str(&rest[..start]);
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[start + end + 2..];
            }
            None => {
                out.push('&');
                rest = &rest[start + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{a0}'),
        _ => name.strip_prefix('#')?.parse::<u32>().ok().and_then(char::from_u32),
    }
}

/// AniList's 0 to 100 score as a 0 to 10 rating.
fn rating(score: u32) -> f64 {
    score as f64 / 10.0
}

/// The item fields AniList provides; the ones it lacks are left out, so a refresh keeps them.
fn partial(media: &Media) -> Value {
    let tags: Vec<&str> = media.tags.iter().flatten().filter(|tag| !tag.is_media_spoiler && tag.rank.is_some_and(|rank| rank >= 60)).map(|tag| tag.name.as_str()).collect();
    let studios: Vec<Value> = media.studios.iter().filter_map(|studios| studios.nodes.as_ref()).flatten().filter(|studio| studio.is_animation_studio).map(|studio| json!({ "Name": studio.name })).collect();
    let mut fields = json!({
        "Overview": media.description.as_deref().map(plain_text),
        "OriginalTitle": media.title.native,
        "CommunityRating": media.average_score.map(rating),
        "Genres": media.genres,
        "Tags": tags,
        "Studios": studios,
        "ProviderIds": { "AniList": media.id.to_string() },
    });
    if let Some(map) = fields.as_object_mut() {
        map.retain(|_, value| !empty(value));
    }
    fields
}

/// Null, an empty text or an empty list: AniList has nothing there, so the local value stays.
fn empty(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some_and(str::is_empty) || value.as_array().is_some_and(Vec::is_empty)
}

fn image(kind: &str, url: String) -> RemoteImage {
    RemoteImage { kind: kind.into(), url, language: None, width: None, height: None }
}

pub struct Anilist;

impl Extension for Anilist {
    fn item_metadata(item: String) -> Result<Option<String>, String> {
        Ok(media_of(&item)?.map(|media| partial(&media).to_string()))
    }

    fn item_images(item: String) -> Result<Vec<RemoteImage>, String> {
        let Some(media) = media_of(&item)? else { return Ok(Vec::new()) };
        let cover = media.cover_image.and_then(|cover| cover.extra_large).map(|url| image("Primary", url));
        Ok(cover.into_iter().chain(media.banner_image.map(|url| image("Banner", url))).collect())
    }
}

larafin_sdk::export!(Anilist);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_text_with_line_breaks() {
        assert_eq!(plain_text("A<br><br>B <i>x</i>"), "A\n\nB x");
        assert_eq!(plain_text("a < b"), "a < b");
    }

    #[test]
    fn entities_are_decoded_once() {
        assert_eq!(plain_text("A&amp;B &lt;i&gt; &quot;&#39;&apos;&#65;&nbsp;&amp;lt; &x; &"), "A&B <i> \"''A\u{a0}&lt; &x; &");
    }

    #[test]
    fn a_search_result_needs_one_of_its_titles_to_be_the_items_name() {
        let media: Media = serde_json::from_str(r#"{"id":5,"title":{"romaji":"Shingeki no Kyojin","english":"Attack on Titan","native":"進撃"},"synonyms":["AoT"]}"#).unwrap();
        assert!(same_title(&media, "attack on TITAN!"));
        assert!(same_title(&media, "aot"));
        assert!(same_title(&media, "Shingeki   no Kyojin"));
        assert!(!same_title(&media, "Attack on Titan 2"));
        assert_eq!(normal(" A-b,  C "), "ab c");
    }

    fn item(json: &str) -> Item {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_film_is_the_movie_not_the_special_listed_first() {
        let found: Vec<Media> = serde_json::from_str(
            r#"[{"id":97962,"title":{"romaji":"Suntory Minami Alps no Tennen Mizu"},"format":"SPECIAL","seasonYear":2016,"startDate":{"year":2016}},
            {"id":21519,"title":{"romaji":"Kimi no Na wa.","english":"Your Name.","native":"君の名は。"},"format":"MOVIE","seasonYear":2016,"startDate":{"year":2016}}]"#,
        )
        .unwrap();
        let film = item(r#"{"Name":"Your Name.","Type":"Movie","ProductionYear":2016}"#);
        assert_eq!(choose(found, &film).map(|media| media.id), Some(21519));
    }

    #[test]
    fn a_series_ignores_a_movie_of_the_same_title() {
        let found: Vec<Media> = serde_json::from_str(
            r#"[{"id":1,"title":{"romaji":"X"},"format":"MOVIE","startDate":{"year":2016}},
            {"id":2,"title":{"romaji":"X"},"format":"TV","startDate":{"year":2016}}]"#,
        )
        .unwrap();
        let series = item(r#"{"Name":"X","Type":"Series","ProductionYear":2016}"#);
        assert_eq!(choose(found, &series).map(|media| media.id), Some(2));
    }

    #[test]
    fn no_result_of_the_right_format_is_none() {
        let found: Vec<Media> = serde_json::from_str(r#"[{"id":1,"title":{"romaji":"X"},"format":"TV","startDate":{"year":2016}}]"#).unwrap();
        let film = item(r#"{"Name":"X","Type":"Movie","ProductionYear":2016}"#);
        assert!(choose(found, &film).is_none());
    }

    #[test]
    fn score_is_out_of_ten() {
        assert_eq!(rating(85), 8.5);
    }

    #[test]
    fn partial_item_keeps_only_what_anilist_knows() {
        let media: Media = serde_json::from_str(
            r#"{"id":5,"title":{"native":"進撃"},"description":"A<br>B","averageScore":85,"genres":["Action"],
            "tags":[{"name":"Shounen","rank":70,"isMediaSpoiler":false},{"name":"Spoiler","rank":90,"isMediaSpoiler":true},
            {"name":"Low","rank":10,"isMediaSpoiler":false}],
            "studios":{"nodes":[{"name":"MAPPA","isAnimationStudio":true},{"name":"Other","isAnimationStudio":false}]},
            "coverImage":{"extraLarge":"x"},"bannerImage":null}"#,
        )
        .unwrap();
        let value = partial(&media);
        assert_eq!(value["Overview"], "A\nB");
        assert_eq!(value["OriginalTitle"], "進撃");
        assert_eq!(value["CommunityRating"], 8.5);
        assert_eq!(value["Tags"], json!(["Shounen"]));
        assert_eq!(value["Studios"], json!([{ "Name": "MAPPA" }]));
        assert_eq!(value["ProviderIds"]["AniList"], "5");
    }

    #[test]
    fn an_empty_field_keeps_the_local_one() {
        let media: Media = serde_json::from_str(r#"{"id":5,"title":{"native":"x"},"description":"","genres":[],"tags":[],"studios":{"nodes":[]}}"#).unwrap();
        let value = partial(&media);
        for field in ["Overview", "Genres", "Tags", "Studios"] {
            assert!(value.get(field).is_none(), "{field} is sent");
        }
    }
}
