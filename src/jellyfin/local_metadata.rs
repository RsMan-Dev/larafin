//! `SaveLocalMetadata`: the NFO file and the pictures of an item written beside its media on the `media` disk, named as
//! Jellyfin's NFO and compatible image savers name them.

use std::collections::HashSet;
use std::path::Path;

use laravel::storage;
use laravel::str::Uuid;
use serde_json::Value;

use crate::jellyfin::resources;
use crate::models::{Image, Item, Library, disk_file};
use larafin_xml::escape;

/// Extensions of the files beside a movie that are not another video: such a folder holds the movie alone.
const SIDECARS: [&str; 10] = ["nfo", "jpg", "jpeg", "png", "webp", "gif", "srt", "ass", "ssa", "vtt"];

/// Writes the NFO and the pictures of item `id` when its library has `SaveLocalMetadata`; a failure is logged, never raised.
pub async fn save(id: Uuid) {
    if let Err(e) = try_save(id).await {
        tracing::warn!(item = %id, error = ?e, "local metadata not saved");
    }
}

/// Removes the picture written beside item `id` for the uploaded `image`; a scanned image on the media disk stays.
pub async fn remove(id: Uuid, image: &Image) {
    let result: laravel::Result<()> = async {
        if image.disk == "media" {
            return Ok(());
        }
        let Some((item, _, series)) = enabled(id).await? else { return Ok(()) };
        let alone = item.kind == "Movie" && alone(&item);
        let Some(target) = picture(&item, series.as_deref(), image, alone) else { return Ok(()) };
        let disk = storage::disk("media")?;
        if disk.exists(&target).await? {
            disk.delete(&target).await?;
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        tracing::warn!(item = %id, error = ?e, "local picture not removed");
    }
}

/// The item, its library's options and its series folder, when the item is a kind kept beside its media and its
/// library saves local metadata.
async fn enabled(id: Uuid) -> laravel::Result<Option<(Item, Value, Option<String>)>> {
    let Some(item) = Item::query().with(Item::genres).with(Item::people).find(id).await? else { return Ok(None) };
    if !matches!(item.kind.as_str(), "Movie" | "Series" | "Season" | "Episode") {
        return Ok(None);
    }
    let library = match item.library_id {
        Some(library) => Library::find(library).await?,
        None => None,
    };
    let options = library.and_then(|l| l.options).unwrap_or_default();
    if options["SaveLocalMetadata"].as_bool() != Some(true) {
        return Ok(None);
    }
    // The folder of a series, which is the item's own for a series and its parent's for a season or an episode.
    let series = match (item.kind.as_str(), item.series_id) {
        ("Series", _) => item.path.clone(),
        ("Season" | "Episode", Some(series)) => Item::find(series).await?.and_then(|s| s.path),
        _ => None,
    };
    Ok(Some((item, options, series)))
}

async fn try_save(id: Uuid) -> laravel::Result<()> {
    let rules = crate::models::current_sort_rules().await?;
    let Some((item, options, series)) = enabled(id).await? else { return Ok(()) };
    let savers = &options["MetadataSavers"];
    if (savers.is_null() || savers.as_array().is_some_and(|list| list.iter().any(|s| s.as_str() == Some("Nfo"))))
        && let Some(path) = nfo_path(&item, series.as_deref()).await? {
            write(&path, document(&item, &rules).into_bytes()).await;
        }
    let alone = item.kind == "Movie" && alone(&item);
    let mut kinds = HashSet::new();
    for image in item.images.iter().flat_map(|i| i.iter()).filter(|i| kinds.insert(i.kind.clone())) {
        let Some(target) = picture(&item, series.as_deref(), image, alone) else { continue };
        match read_picture(image).await {
            Ok(bytes) => write(&target, bytes).await,
            Err(e) => tracing::warn!(file = %image.path, error = ?e, "local picture not read"),
        }
    }
    Ok(())
}

/// Puts `bytes` at `path` on the media disk unless the file already holds them; a failure is logged, never raised.
async fn write(path: &str, bytes: Vec<u8>) {
    let result: laravel::Result<()> = async {
        let disk = storage::disk("media")?;
        if disk.exists(path).await? && disk.get(path).await?[..] == bytes[..] {
            return Ok(());
        }
        disk.put(path, bytes).await
    }
    .await;
    if let Err(e) = result {
        tracing::warn!(file = path, error = ?e, "local metadata not written");
    }
}

async fn read_picture(image: &Image) -> laravel::Result<Vec<u8>> {
    Ok(storage::disk(&image.disk)?.get(&image.path).await?.to_vec())
}

/// Where the NFO of `item` goes: beside its file, `tvshow.nfo` in the series folder, `season.nfo` in the season's folder.
async fn nfo_path(item: &Item, series: Option<&str>) -> laravel::Result<Option<String>> {
    Ok(match item.kind.as_str() {
        "Series" => series.map(|dir| join(dir, "tvshow.nfo")),
        "Season" => {
            let episode = Item::query().filter(Item::parent_id.eq(item.id)).first().await?.and_then(|e| e.path);
            let dir = episode.as_deref().and_then(|p| Path::new(p).parent()).map(|d| d.to_string_lossy().into_owned()).or(series.map(str::to_owned));
            dir.map(|dir| join(&dir, "season.nfo"))
        }
        _ => item.path.as_deref().map(|p| Path::new(p).with_extension("nfo").to_string_lossy().into_owned()),
    })
}

/// Jellyfin's NFO of `item`: the root named after its kind, then the fields its NFO reader takes back.
fn document(item: &Item, rules: &crate::models::SortRules) -> String {
    let root = match item.kind.as_str() {
        "Movie" => "movie",
        "Series" => "tvshow",
        "Season" => "season",
        _ => "episodedetails",
    };
    let mut out = format!("<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n<{root}>\n");
    element(&mut out, "title", Some(&item.name));
    element(&mut out, "originaltitle", item.original_title.as_deref());
    // The stored sort name is a key; it is written only when a forced one replaced the key of the name.
    let key = rules.key_of(&item.kind, &item.name, item.parent_index_number, item.index_number);
    element(&mut out, "sorttitle", Some(item.sort_name.as_str()).filter(|s| *s != key));
    element(&mut out, "plot", item.overview.as_deref());
    element(&mut out, "tagline", item.tagline.as_deref());
    element(&mut out, "year", item.year.map(|y| y.to_string()).as_deref());
    element(&mut out, "premiered", item.premiere_date.as_ref().map(|d| d.to_string()).as_deref());
    element(&mut out, "rating", item.community_rating.map(|r| r.to_string()).as_deref());
    element(&mut out, "mpaa", item.official_rating.as_deref());
    if item.kind == "Episode" {
        element(&mut out, "season", item.parent_index_number.map(|n| n.to_string()).as_deref());
        element(&mut out, "episode", item.index_number.map(|n| n.to_string()).as_deref());
    }
    let mut genres: Vec<_> = item.genres.try_loaded().into_iter().flatten().collect();
    genres.sort_by_key(|g| g.join.position);
    for genre in genres {
        element(&mut out, "genre", Some(genre.name.as_str()));
    }
    for name in item.studios.iter().flat_map(|s| s.iter()) {
        element(&mut out, "studio", Some(name));
    }
    for tag in item.tags.iter().flat_map(|t| t.iter()) {
        element(&mut out, "tag", Some(tag));
    }
    for (key, kind) in [("Tmdb", "tmdb"), ("Imdb", "imdb"), ("Tvdb", "tvdb")] {
        if let Some(id) = item.provider_ids.as_ref().and_then(|p| p.get(key)) {
            out.push_str(&format!("  <uniqueid type=\"{kind}\">{}</uniqueid>\n", escape(id)));
        }
    }
    for person in resources::people(item, false) {
        out.push_str("  <actor>\n");
        element(&mut out, "name", Some(&person.name));
        element(&mut out, "role", person.role.as_deref());
        element(&mut out, "type", Some(&person.kind));
        out.push_str("  </actor>\n");
    }
    if item.lock_data {
        element(&mut out, "lockdata", Some("true"));
    }
    out.push_str(&format!("</{root}>\n"));
    out
}

fn element(out: &mut String, name: &str, value: Option<&str>) {
    if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
        out.push_str(&format!("  <{name}>{}</{name}>\n", escape(value)));
    }
}

/// Where `image` goes beside `item`: `poster.jpg` in a folder of its own, `{file}-poster.jpg` among other files,
/// `seasonXX-poster.jpg` in the series folder, `{file}-thumb.jpg` for an episode. None when the kind has no file there.
fn picture(item: &Item, series: Option<&str>, image: &Image, alone: bool) -> Option<String> {
    let ext = Path::new(&image.path).extension()?.to_str()?;
    let file = item.path.as_deref().map(Path::new);
    let parent = file.and_then(Path::parent).map_or_else(String::new, |d| d.to_string_lossy().into_owned());
    let stem = file.and_then(Path::file_stem).map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    let name = match image.kind.as_str() {
        "Primary" => "poster",
        "Backdrop" => "fanart",
        "Logo" => "logo",
        "Thumb" => "landscape",
        "Banner" => "banner",
        "Art" => "clearart",
        "Disc" => "disc",
        _ => return None,
    };
    let (dir, base) = match item.kind.as_str() {
        "Movie" if alone => (parent, name.to_owned()),
        "Movie" => (parent, format!("{stem}-{name}")),
        "Series" => (item.path.clone()?, name.to_owned()),
        "Season" => (series?.to_owned(), format!("{}-{name}", season_prefix(item.index_number?))),
        "Episode" if image.kind == "Primary" => (parent, format!("{stem}-thumb")),
        _ => return None,
    };
    Some(join(&dir, &format!("{base}.{ext}")))
}

/// `season01`, or `season-specials` for the specials (season 0).
fn season_prefix(number: i32) -> String {
    if number == 0 { "season-specials".to_owned() } else { format!("season{number:02}") }
}

/// Whether the movie's folder holds no other video, so its pictures can take the plain names.
fn alone(item: &Item) -> bool {
    let Some(dir) = item.path.as_deref().and_then(|p| Path::new(p).parent()).filter(|d| !d.as_os_str().is_empty()) else { return false };
    let Ok(dir) = disk_file("media", &dir.to_string_lossy()) else { return false };
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().map(|e| e.path()).filter(|p| p.is_file() && !p.extension().and_then(|x| x.to_str()).is_some_and(|x| SIDECARS.contains(&x))).count() <= 1
    })
}

fn join(dir: &str, file: &str) -> String {
    Path::new(dir).join(file).to_string_lossy().into_owned()
}
