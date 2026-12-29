//! Scans the book libraries: each book file becomes a Book, each audio file an AudioBook, with the metadata its file holds.

use std::collections::{HashMap, HashSet};

use laravel::model::{create, update};
use laravel::storage;
use laravel::str::Uuid;

use larafin_ebook::Book;

use super::{Counts, Probe, attach_people, media_from_probe, music, probe};
use crate::jellyfin::api::edit::sync_genres;
use crate::jellyfin::api::images::store_bytes;
use crate::models::{Item, Library, LazyJson, media_file};

/// The book extensions of Jellyfin's `BookResolver`.
const EXTENSIONS: [&str; 9] = ["azw", "azw3", "cb7", "cbr", "cbt", "cbz", "epub", "mobi", "pdf"];

/// Adds the books and audiobooks of a book library that have no item yet, then removes those whose files are gone.
pub async fn scan_books(library: &Library, ffprobe: &str, found: &[(&str, String)], items: &[Item]) -> laravel::Result<Counts> {
    let mut counts = Counts::default();
    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let known: HashSet<String> = items.iter().filter(|i| matches!(i.kind.as_str(), "Book" | "AudioBook")).filter_map(|i| i.path.clone()).collect();
    let mut audio_per_folder: HashMap<&str, usize> = HashMap::new();
    for (_, file) in found.iter().filter(|(_, f)| music::is_audio(f)) {
        *audio_per_folder.entry(folder_of(file)).or_default() += 1;
    }
    for (root, file) in found.iter().filter(|(_, f)| (is_book(f) || music::is_audio(f)) && !known.contains(f.as_str())) {
        let item = if music::is_audio(file) {
            let alone = audio_per_folder.get(folder_of(file)) == Some(&1);
            add_audiobook(library, ffprobe, root, file, alone).await?
        } else {
            add_book(library, &listed, file).await?
        };
        counts.added += 1;
        counts.added_ids.push(item.id);
    }

    // An unmounted share lists nothing: only roots that listed a file may lose books.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let gone: Vec<Uuid> = items
        .iter()
        .filter(|i| matches!(i.kind.as_str(), "Book" | "AudioBook") && i.path.as_deref().is_some_and(|p| !listed.contains(p) && live.iter().any(|root| p.starts_with(&format!("{root}/")))))
        .map(|i| i.id)
        .collect();
    if !gone.is_empty() {
        counts.removed = super::destroy(items.iter().filter(|i| gone.contains(&i.id)).collect()).await?;
        counts.removed_ids = gone;
    }
    Ok(counts)
}

/// A book file as a Book, with the metadata of its sidecar or its own package, and its cover when the file has one.
async fn add_book(library: &Library, listed: &HashSet<&str>, file: &str) -> laravel::Result<Item> {
    let rules = crate::models::current_sort_rules().await?;
    let size = storage::disk("media")?.size(file).await? as i64;
    let created = super::modified_at(file).await;
    let sidecar = sidecar_of(file, listed).map(|p| media_file(&p)).transpose()?;
    let path = media_file(file)?;
    // Reading a zip is blocking; a book that cannot be read keeps its file name and no metadata.
    let meta = tokio::task::spawn_blocking(move || larafin_ebook::book_meta(&path, sidecar.as_deref())).await.unwrap_or_default();
    let name = super::stem_of(file).to_owned();
    let item = create!(Item { library_id: library.id, kind: "Book", name: name.clone(), sort_name: rules.key(&name), path: file.to_owned(), size: size, created_at: created }).await?;
    let mut book = apply(item, &meta).await?;
    sync_genres(&book, &meta.genres).await?;
    attach_people(&book, &people(&meta)).await?;
    // An unreadable picture leaves the book without a cover, not the scan without the book.
    let cover = match cover_of(file).await {
        Some(bytes) => store_bytes(bytes, "Primary", &book.id.simple().to_string()).await.ok(),
        None => None,
    };
    if let Some(image) = cover {
        update!(book { images: Some(LazyJson::from(vec![image])) }).await?;
    }
    Ok(book)
}

/// An audio file of a book library as an AudioBook, its runtime and chapters from the probe.
async fn add_audiobook(library: &Library, ffprobe: &str, root: &str, file: &str, alone: bool) -> laravel::Result<Item> {
    let rules = crate::models::current_sort_rules().await?;
    let size = storage::disk("media")?.size(file).await? as i64;
    let created = super::modified_at(file).await;
    let ext = file.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
    let info = probe(ffprobe, &media_file(file)?, false).await.unwrap_or_default();
    let (media, runtime) = media_from_probe(&info, &ext);
    let meta = audio_meta(&info);
    let name = audio_name(root, file, alone).to_owned();
    let item = create!(Item { library_id: library.id, kind: "AudioBook", name: name.clone(), sort_name: rules.key(&name), path: file.to_owned(), size: size, created_at: created, runtime_seconds: runtime }).await?;
    let mut item = apply(item, &meta).await?;
    item.save_media(media).await?;
    sync_genres(&item, &meta.genres).await?;
    attach_people(&item, &people(&meta)).await?;
    Ok(item)
}

/// Writes the fields the metadata fills; the name and sort name the metadata lacks keep the file's.
async fn apply(mut item: Item, meta: &Book) -> laravel::Result<Item> {
    let rules = crate::models::current_sort_rules().await?;
    let name = meta.name.clone().unwrap_or_else(|| item.name.clone());
    let sort_name = meta.sort_name.clone().unwrap_or_else(|| rules.key(&name));
    let studios = (!meta.studios.is_empty()).then(|| LazyJson::from(meta.studios.clone()));
    let provider_ids = (!meta.provider_ids.is_empty()).then(|| LazyJson::from(meta.provider_ids.clone()));
    update!(item { name: name, sort_name: sort_name, year: meta.year, premiere_date: meta.premiere, overview: meta.overview.clone(), original_language: meta.original_language.clone(), original_title: meta.original_title.clone(), index_number: meta.index_number, community_rating: meta.community_rating, studios: studios, provider_ids: provider_ids }).await?;
    Ok(item)
}

fn people(meta: &Book) -> Vec<(String, &'static str, Option<String>)> {
    meta.people.iter().map(|(name, kind)| (name.clone(), *kind, None)).collect()
}

/// The metadata of an audiobook's tags, as Jellyfin's `AudioFileProber` reads them: authors from the album artist (else
/// the artist), the narrator (else the composer), the illustrator, and the other performers as actors.
fn audio_meta(info: &Probe) -> Book {
    let tag = |key: &str| info.format.tag(key);
    let names = |key: &str| tag(key).map(|v| music::split_names(&v, &[";".into(), "/".into()], &[])).unwrap_or_default();
    let performers = names("artist");
    let album_artists = names("album_artist");
    let authors = if album_artists.is_empty() { performers.clone() } else { album_artists };
    let narrators = if names("narrator").is_empty() { names("composer") } else { names("narrator") };
    let mut people: Vec<(String, &'static str)> = authors.iter().map(|a| (a.clone(), "Author")).collect();
    people.extend(narrators.into_iter().map(|n| (n, "Narrator")));
    people.extend(names("illustrator").into_iter().map(|n| (n, "Illustrator")));
    people.extend(performers.iter().filter(|p| !authors.contains(p)).map(|p| (p.clone(), "Actor")));
    let (year, premiere) = tag("date").map(|d| larafin_ebook::date_of(&d)).unwrap_or_default();

    Book {
        name: tag("title"),
        overview: tag("description").or_else(|| tag("comment")),
        year,
        premiere,
        studios: tag("publisher").into_iter().collect(),
        genres: names("genre"),
        people,
        ..Book::default()
    }
}

/// The cover of a book file, read off the async threads; None when the file has none.
async fn cover_of(file: &str) -> Option<Vec<u8>> {
    let path = media_file(file).ok()?;
    tokio::task::spawn_blocking(move || larafin_ebook::cover(&path)).await.ok().flatten()
}

/// The sidecar package document of a book the library lists, in Jellyfin's order: `<name>.opf`, `content.opf`, `metadata.opf`.
fn sidecar_of(file: &str, listed: &HashSet<&str>) -> Option<String> {
    let folder = folder_of(file);
    [format!("{}.opf", super::stem_of(file)), "content.opf".to_owned(), "metadata.opf".to_owned()]
        .into_iter()
        .map(|name| if folder.is_empty() { name } else { format!("{folder}/{name}") })
        .find(|path| listed.contains(path.as_str()))
}

/// The name of an audiobook: its folder when the folder holds only that one audio file, else the file's name.
fn audio_name<'a>(root: &str, file: &'a str, alone: bool) -> &'a str {
    let folder = folder_of(file);
    if alone && !folder.is_empty() && folder != root {
        folder.rsplit('/').next().unwrap_or(folder)
    } else {
        super::stem_of(file)
    }
}

/// The folder of a path on the media disk; empty for a file at the top of the disk.
fn folder_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn is_book(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, ext)| EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audiobook_takes_its_folder_name_when_alone_in_it() {
        assert_eq!(audio_name("lib", "lib/Dune/dune.m4a", true), "Dune");
        assert_eq!(audio_name("lib", "lib/Dune/part1.m4a", false), "part1");
        assert_eq!(audio_name("lib", "lib/loose.m4a", true), "loose");
    }
}
