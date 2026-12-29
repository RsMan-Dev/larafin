//! Adding the items a scan finds: the movies and episodes of a library, a recording being written, and the item of one file or stack.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::model::create;
use laravel::storage;
use laravel::str::Uuid;
use serde_json::Value;

use super::announce::announce;
use super::media::media_of;
use super::names::{below, episode_of, ending_of, group_key, part_of, stored_files, title_and_year, version_names};
use super::nfo::{apply_nfo, read_nfo_in};
use super::refresh::reprobe_if_stale;
use super::shows::season_of;
use super::walk::Counts;
use larafin_db::{Item, LazyJson, Library};
use larafin_sockets::Sockets;

pub(crate) type Member<'a> = (i32, &'a str, &'a str);

/// Adds the movies or episodes of a library. A group (stacked parts, or versions of one movie or episode) shares one
/// item: a file that joins a known group joins its item, and a stack whose parts changed is rewritten.
pub(crate) async fn add_items(library: &Library, ffprobe: &str, listed: &HashSet<&str>, videos: &[(&str, &str)], items: &mut Vec<Item>, counts: &mut Counts) -> laravel::Result<()> {
    let tv = library.kind == "tvshows";
    let owners: HashMap<String, usize> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| matches!(i.kind.as_str(), "Movie" | "Episode" | "MusicVideo" | "Video"))
        .flat_map(|(n, i)| stored_files(i).into_iter().map(move |f| (f.to_owned(), n)))
        .collect();
    let mut groups: BTreeMap<(u8, String), Vec<Member>> = BTreeMap::new();
    for &(root, file) in videos {
        let (key, rank) = group_key(root, &larafin_disc::shown(file), tv);
        groups.entry(key).or_default().push((rank, root, file));
    }
    for ((kind, _), mut members) in groups {
        members.sort();
        let root = members[0].1;
        let files: Vec<&str> = members.iter().map(|m| m.2).collect();
        let known = members.iter().find_map(|m| owners.get(m.2).copied());
        if kind == 1 {
            match known {
                Some(n) => reprobe_if_stale(ffprobe, &mut items[n], &files, counts).await?,
                None => {
                    let id = Box::pin(create_item(library, ffprobe, listed, items, root, &files, (None, None))).await?;
                    counts.added += 1;
                    counts.added_ids.push(id);
                }
            }
            continue;
        }
        for m in &members {
            if let Some(&n) = owners.get(m.2).filter(|&&n| stored_files(&items[n]) == [m.2]) {
                Box::pin(reprobe_if_stale(ffprobe, &mut items[n], &[m.2], counts)).await?;
            }
        }
        let mut primary = known.map(|n| items[n].primary_version_id.unwrap_or(items[n].id));
        let names = if tv && members.len() > 1 { version_names(&members).into_iter().map(Some).collect() } else { vec![None; members.len()] };
        for (i, m) in members.iter().enumerate().filter(|(_, m)| !owners.contains_key(m.2)) {
            let id = Box::pin(create_item(library, ffprobe, listed, items, m.1, &[m.2], (primary, names[i].clone()))).await?;
            primary = primary.or(Some(id));
            counts.added += 1;
            counts.added_ids.push(id);
        }
    }
    Ok(())
}

/// Adds a recording being written as an item of its recordings library: with `series_root` (the folder holding its
/// series folder) an episode under its series and season, else a movie named after its folder.
pub async fn add_recording(library: &Library, ffprobe: &str, file: &str, series_root: Option<&str>, nfos: &[String]) -> laravel::Result<Uuid> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let mut items = Item::query().with(Item::media).filter(Item::library_id.eq(library.id)).get().await?;
    let mut shaped = library.clone();
    shaped.kind = if series_root.is_some() { "tvshows" } else { "movies" }.to_owned();
    let listed = nfos.iter().map(String::as_str).collect();
    let id = Box::pin(create_item(&shaped, ffprobe, &listed, &mut items, series_root.unwrap_or(""), &[file], (None, None))).await?;
    if series_root.is_some() {
        larafin_db::episode_order::rebuild(Item::id.eq(id)).await?;
    }
    announce(&sockets, library.id, &Counts { added_ids: vec![id], ..Default::default() });
    Ok(id)
}

/// Creates the item of `files[0]` (with `files[1..]` as its stacked parts) and writes its NFO. A show gets its
/// series and season first, created when missing.
pub(crate) async fn create_item(library: &Library, ffprobe: &str, listed: &HashSet<&str>, items: &mut Vec<Item>, root: &str, files: &[&str], (version, name): (Option<Uuid>, Option<String>)) -> laravel::Result<Uuid> {
    let rules = larafin_db::current_sort_rules().await?;
    let own = files[0];
    let shown = larafin_disc::shown(own);
    // What the item is named by; its own path stays the disc's index.
    let file = shown.as_str();
    let (dir, last) = file.rsplit_once('/').unwrap_or(("", file));
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    let base = part_of(stem).map_or(stem, |(base, _)| base);
    let (media, runtime, size, title, info) = media_of(ffprobe, library, files).await?;
    if library.kind == "tvshows" {
        let parts: Vec<&str> = below(root, file).split('/').collect();
        let series_path = format!("{root}/{}", parts[0]);
        let series = match items.iter().find(|i| i.kind == "Series" && i.path.as_deref() == Some(series_path.as_str())).map(|i| i.id) {
            Some(id) => id,
            None => {
                let (name, year) = larafin_naming::tv::resolve_series(&series_path);
                let images = crate::artwork::merge(crate::artwork::folder_images(listed, &series_path, false), None).map(LazyJson::from);
                let series = create!(Item { library_id: library.id, kind: "Series", sort_name: rules.key(&name), name: name, year: year, path: series_path.clone(), images: images }).await?;
                let series = Box::pin(apply_nfo(series, read_nfo_in(listed, &[format!("{series_path}/tvshow.nfo")]))).await?;
                let id = series.id;
                items.push(series);
                id
            }
        };
        let numbers = episode_of(file);
        let folder = (parts.len() > 2).then(|| larafin_naming::tv::parse_season_path(dir, Some(&series_path), true, true).season).flatten();
        let number = numbers.and_then(|(season, _)| season).or(folder).unwrap_or(1);
        let images = crate::artwork::season_images(listed, &series_path, (parts.len() > 2).then_some(dir), number);
        let season = Box::pin(season_of(library, items, series, number, images)).await?;
        let name = name.or(title).unwrap_or_else(|| base.to_owned());
        let index = numbers.map(|(_, e)| e);
        let nfo_path = format!("{}.nfo", file.rsplit_once('.').map_or(file, |(stem, _)| stem));
        let created = modified_at(own).await;
        let mut episode = create!(Item { library_id: library.id, kind: "Episode", parent_id: season, series_id: series, parent_index_number: number, index_number: index, index_number_end: ending_of(file, index), sort_name: rules.key_of("Episode", &name, Some(number), index), name: name, path: own.to_owned(), size: size, runtime_seconds: runtime, primary_version_id: version, images: crate::artwork::merge(crate::artwork::file_images(listed, dir, stem), None).map(LazyJson::from), created_at: created }).await?;
        episode.save_media(media).await?;
        return Ok(apply_nfo(episode, read_nfo_in(listed, &[nfo_path])).await?.id);
    }
    let nfo = read_nfo_in(listed, &[format!("{dir}/movie.nfo"), format!("{dir}/{base}.nfo")]);
    // Jellyfin's MovieResolver names a movie in its own folder by the folder as it is, year included; the year still parses.
    let (name, year) = crate::music_videos::name(library, root, dir, base, listed).map(|name| (name, None)).unwrap_or_else(|| match dir.rsplit('/').next().filter(|_| dir != root) {
        Some(folder) => (folder.to_owned(), title_and_year(folder).1),
        None => title_and_year(base),
    });
    let name = title.unwrap_or(name);
    // A movie in its own folder takes the folder's pictures first; its file's ones fill the kinds left.
    let folder = if dir != root { crate::artwork::folder_images(listed, dir, true) } else { Vec::new() };
    let images = crate::artwork::merge(crate::artwork::complete(folder, crate::artwork::file_images(listed, dir, base)), None).map(LazyJson::from);
    let created = modified_at(own).await;
    let mut item = create!(Item { library_id: library.id, kind: crate::music_videos::kind(library, dir == root), sort_name: rules.key(&name), name: name, year: year, path: own.to_owned(), size: size, runtime_seconds: runtime, primary_version_id: version, images: images, created_at: created }).await?;
    item.save_media(media).await?;
    Ok(crate::music_videos::enrich(apply_nfo(item, nfo).await?, &info, library.options.as_ref().unwrap_or(&Value::Null), &format!("{dir}/{base}.nfo")).await?.id)
}

/// The modification time of a file on the `media` disk, which its item is created at; now when the disk cannot tell.
pub(crate) async fn modified_at(file: &str) -> laravel::time::Timestamp {
    let modified = match storage::disk("media") {
        Ok(disk) => disk.last_modified(file).await.ok().flatten(),
        Err(_) => None,
    };
    modified.and_then(|t| laravel::time::Timestamp::try_from(t).ok()).unwrap_or_else(|| laravel::now().timestamp())
}
