//! InstantMix from a track, album, artist, playlist or genre, and the lyrics of a track.

use crate::jellyfin::api::users::UserChoice;
use crate::jellyfin::media;
use larafin_openapi::UseApi;
use std::path::Path;

use laravel::axum::body::Bytes;
use laravel::db;
use laravel::http::NoContent;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::str::Uuid;
use laravel::storage;
use serde::Serialize;

use larafin_settings::server_id;
use crate::jellyfin::api::listing::{self, Page};
use crate::jellyfin::item_attributes::{ItemResource, ItemView};
use crate::jellyfin::scoped::Scoped;
use crate::jellyfin::shape::Shape;
use crate::jellyfin::resources::parse_id;
use crate::models::{Genre, Item, Library, User};
use crate::policies::AdminPolicy;

fn two_hundred() -> u64 {
    200
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MixQuery {
    id: Option<String>,
    #[serde(default = "two_hundred")]
    limit: u64,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LyricQuery {
    file_name: Option<String>,
}

/// Jellyfin's `RemoteLyricInfoDto`, for the API's shape only.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteLyrics {
    id: String,
    provider_name: String,
    lyrics: Lyrics,
}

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

/// `GET /items/{id}/instant_mix`, `/songs/{id}/…`, `/albums/{id}/…`, `/artists/{id}/…`, `/playlists/{id}/…`.
pub async fn by_id(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let item = super::access::find_visible(parse_id(&id).or_abort(404)?, &user).await?.or_abort(404)?;
    of_item(&user, server_id(), item, query.limit, shape).await
}

/// `GET /playlists/{id}/instant_mix`: Jellyfin looks the id up as a `Playlist`, so any other item is a 404.
pub async fn by_playlist(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let item = super::access::find_visible(parse_id(&id).or_abort(404)?, &user).await?.or_abort(404)?;
    if item.kind != "Playlist" {
        return Err(laravel::abort(404));
    }
    of_item(&user, server_id(), item, query.limit, shape).await
}

/// `GET /artists/instant_mix?id=`.
pub async fn by_query(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let item = super::access::find_visible(parse_id(&query.id.or_abort(400)?).or_abort(400)?, &user).await?.or_abort(404)?;
    of_item(&user, server_id(), item, query.limit, shape).await
}

/// `GET /music_genres/{name}/instant_mix`.
pub async fn genre(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(name): Params<String>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    // An unknown name mixes nothing, as Jellyfin's empty genre.
    let genres = Genre::query().filter(Genre::name.eq(name)).pluck(Genre::id).await?;
    mix(&user, server_id(), None, genres, query.limit, shape).await
}

/// `GET /music_genres/instant_mix?id=`.
pub async fn genre_by_query(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<MixQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    let id = parse_id(&query.id.or_abort(400)?).or_abort(400)?;
    // Jellyfin looks the id up as any item: a genre mixes its tracks, anything else mixes as it does on its own route.
    if let Some(genre) = Genre::query().filter(Genre::id.eq(id)).first().await? {
        return mix(&user, server_id(), None, vec![genre.id], query.limit, shape).await;
    }
    let item = super::access::find_visible(id, &user).await?.or_abort(404)?;
    of_item(&user, server_id(), item, query.limit, shape).await
}

async fn of_item(user: &User, server_id: &str, item: Item, limit: u64, shape: Shape) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    // Jellyfin answers an empty mix for any other kind, such as a film, not a 404.
    if !["Audio", "MusicAlbum", "MusicArtist", "Playlist"].contains(&item.kind.as_str()) {
        let view = listing::view(&mut [], user, server_id, shape).await?;
        return Ok(Scoped(view, Page { items: Vec::<ItemResource>::new(), total_record_count: 0, start_index: 0, owner_id: None }));
    }
    let genres = genres_of(item.id).await?;
    let head = (item.kind == "Audio").then_some(item);
    mix(user, server_id, head, genres, limit, shape).await
}

/// The genres an item carries, as Jellyfin mixes by the item's own genre list.
async fn genres_of(id: Uuid) -> laravel::Result<Vec<Uuid>> {
    let items = Item::query().with(Item::genres).filter(Item::id.eq(id)).get().await?;
    let mut ids: Vec<Uuid> = items.iter().flat_map(|t| t.genres.try_loaded().into_iter().flatten().map(|g| g.id)).collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// Random tracks sharing one of `genres`; a track `head` comes first and counts towards `limit`.
async fn mix(user: &User, server_id: &str, head: Option<Item>, genres: Vec<Uuid>, limit: u64, shape: Shape) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    // Jellyfin draws up to 200 random tracks; the total counts them all, the page takes `limit` of them.
    let head_id = head.as_ref().map(|h| h.id);
    let found = Item::query().filter(Item::kind.eq("Audio") & Item::genres.exists_where(Genre::id.is_in(&genres)) & super::access::visible(user).await?).order_by(db::random()).limit(200).get().await?;
    let mut all: Vec<Item> = head.into_iter().chain(found.into_iter().filter(|i| Some(i.id) != head_id)).collect();
    let total_record_count = all.len() as u64;
    all.truncate(limit as usize);
    let mut items = all;
    let view = listing::view(&mut items, user, server_id, shape).await?;
    Ok(Scoped(view, Page { items: items.into_iter().map(ItemResource).collect(), total_record_count, start_index: 0, owner_id: None }))
}

/// `GET /audio/{id}/lyrics`: the uploaded text, else the `.lrc` or `.txt` beside the track, else an extension's, or 404.
pub async fn lyrics(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Lyrics>> {
    let item = super::extras::visible(&user, &id).await?;
    if item.kind != "Audio" {
        return Err(laravel::abort(404));
    }
    let text = match text_of(&item).await? {
        Some(text) => text,
        None => crate::extensions::calls::find_lyrics(&item).await.or_abort(404)?,
    };
    Ok(Json(parse_lrc(&text)))
}

/// `POST /audio/{id}/lyrics?fileName=x.lrc`: the body is the text, kept on the local disk.
pub async fn store(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<LyricQuery>, UseApi(body, _): UseApi<Bytes, media::Text>) -> laravel::Result<Json<Lyrics>> {
    let item = editable(&user, &id).await?;
    // As Jellyfin's UploadLyrics: a file name with an extension, and a body.
    let name = query.file_name.filter(|n| Path::new(n).extension().is_some()).or_abort(400)?;
    (!body.is_empty()).then_some(()).or_abort(400)?;
    let ext = if name.to_ascii_lowercase().ends_with(".txt") { "txt" } else { "lrc" };
    clear(&item).await?;
    save_lyrics(item, ext, &body).await?;
    Ok(Json(parse_lrc(&String::from_utf8_lossy(&body))))
}

/// Writes lyrics beside the track when its library saves them with media, else on the local disk, then lists the Lyric stream.
pub(crate) async fn save_lyrics(item: Item, ext: &str, body: &[u8]) -> laravel::Result<()> {
    if !beside_track(&item, ext, body).await? {
        storage::disk("local")?.put(&format!("lyrics/{}.{ext}", item.id.simple()), body.to_vec()).await?;
    }
    sync_stream(item).await
}

/// `DELETE /audio/{id}/lyrics`: removes the uploaded text only.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    let item = editable(&user, &id).await?;
    clear(&item).await?;
    remove_beside_track(&item).await?;
    sync_stream(item).await?;
    Ok(NoContent)
}

/// Remote lyric providers: none is configured, so no lookup finds or fetches anything.
pub async fn no_provider(Authenticated(user): Authenticated<User>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage_lyrics, ()).await?;
    Err(laravel::abort(404))
}

/// `GET /Audio/{id}/RemoteSearch/Lyrics`: Jellyfin ships no lyrics provider, so nothing to offer.
pub async fn remote_lyrics(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<RemoteLyrics>>> {
    user.authorize(AdminPolicy::manage_lyrics, ()).await?;
    Ok(Json(Vec::new()))
}

async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage_lyrics, ()).await?;
    Item::find(parse_id(id).or_abort(404)?).await?.filter(|i| i.kind == "Audio").or_abort(404)
}

/// With `SaveLyricsWithMedia` in the track's library, the text goes beside the track on `media`; false when it did not.
async fn beside_track(item: &Item, ext: &str, body: &[u8]) -> laravel::Result<bool> {
    let Some(track) = item.path.as_deref() else { return Ok(false) };
    if !saves_with_media(item).await? {
        return Ok(false);
    }
    let Ok(disk) = storage::disk("media") else { return Ok(false) };
    Ok(disk.put(&Path::new(track).with_extension(ext).to_string_lossy(), body.to_vec()).await.is_ok())
}

/// Removes the lyrics `beside_track` wrote, when the track's library saves them with media.
async fn remove_beside_track(item: &Item) -> laravel::Result<()> {
    let Some(track) = item.path.as_deref() else { return Ok(()) };
    if !saves_with_media(item).await? {
        return Ok(());
    }
    let disk = storage::disk("media")?;
    for ext in ["lrc", "txt"] {
        let path = Path::new(track).with_extension(ext).to_string_lossy().into_owned();
        if disk.exists(&path).await? {
            disk.delete(&path).await?;
        }
    }
    Ok(())
}

/// Whether the item's library has `SaveLyricsWithMedia` on.
async fn saves_with_media(item: &Item) -> laravel::Result<bool> {
    let Some(library) = item.library_id else { return Ok(false) };
    Ok(Library::find(library).await?.is_some_and(|l| l.options.as_ref().is_some_and(|o| o["SaveLyricsWithMedia"].as_bool() == Some(true))))
}

/// The uploaded lyrics (`lyrics/<id>.lrc|txt` on `local`), else the sidecar of the track on `media`.
pub(crate) async fn text_of(item: &Item) -> laravel::Result<Option<String>> {
    let mut candidates: Vec<(&str, String)> = ["lrc", "txt"].iter().map(|ext| ("local", format!("lyrics/{}.{ext}", item.id.simple()))).collect();
    if let Some(track) = &item.path {
        candidates.extend(["lrc", "txt"].iter().map(|ext| ("media", Path::new(track).with_extension(ext).to_string_lossy().into_owned())));
    }
    for (name, path) in candidates {
        let disk = storage::disk(name)?;
        if disk.exists(&path).await? {
            return Ok(Some(String::from_utf8_lossy(&disk.get(&path).await?).into_owned()));
        }
    }
    Ok(None)
}

/// Lists a Lyric stream on the track while some lyrics text exists for it, as `HasLyrics` reads.
async fn sync_stream(item: Item) -> laravel::Result<()> {
    let has = text_of(&item).await?.is_some();
    let Some(mut item) = Item::query().with(Item::media).filter(Item::id.eq(item.id)).first().await? else { return Ok(()) };
    let mut media = item.media_data().cloned().unwrap_or_default();
    if has == media.streams.iter().any(|s| s.kind == "Lyric") {
        return Ok(());
    }
    media.streams.retain(|s| s.kind != "Lyric");
    if has {
        media.streams.push(crate::scan::music::lyric_stream(media.streams.len()));
    }
    item.save_media(media).await
}

async fn clear(item: &Item) -> laravel::Result<()> {
    let disk = storage::disk("local")?;
    for ext in ["lrc", "txt"] {
        let path = format!("lyrics/{}.{ext}", item.id.simple());
        if disk.exists(&path).await? {
            disk.delete(&path).await?;
        }
    }
    Ok(())
}

/// Parses LRC like Jellyfin: `[mm:ss.xx]` gives `Start` in ticks, metadata tags are ignored, other lines are text.
pub fn parse_lrc(text: &str) -> Lyrics {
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
