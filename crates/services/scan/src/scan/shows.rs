//! The seasons of a series: the season a number names, created when missing, and the season folders that hold no episode.

use std::collections::{BTreeSet, HashSet};

use laravel::model::create;
use laravel::str::Uuid;

use super::names::below;
use larafin_db::{Image, Item, LazyJson, Library};

/// The season `number` of a series, created when missing.
pub(crate) async fn season_of(library: &Library, items: &mut Vec<Item>, series: Uuid, number: i32, images: Vec<Image>) -> laravel::Result<Uuid> {
    let rules = larafin_db::current_sort_rules().await?;
    if let Some(season) = items.iter().find(|i| i.kind == "Season" && i.parent_id == Some(series) && i.index_number == Some(number)) {
        return Ok(season.id);
    }
    // Jellyfin's SeasonResolver: the server's "Season {0}", and the library's season zero name (default "Specials").
    let zero = library.options.as_ref().and_then(|o| o["SeasonZeroDisplayName"].as_str()).filter(|n| !n.trim().is_empty());
    let name = if number == 0 { zero.unwrap_or("Specials").to_owned() } else { larafin_server_text::server("NameSeasonNumber", &[&number.to_string()]).await? };
    let season = create!(Item { library_id: library.id, kind: "Season", parent_id: series, series_id: series, sort_name: rules.key_of("Season", &name, None, Some(number)), name: name, index_number: number, images: crate::artwork::merge(images, None).map(LazyJson::from) }).await?;
    let id = season.id;
    items.push(season);
    Ok(id)
}

/// The season folders of known series that hold no episode (only extras, say): Jellyfin's SeasonResolver makes a
/// season of a season folder whatever it holds, while an extras folder is no season (CoreResolutionIgnoreRule).
pub(crate) async fn folder_seasons(library: &Library, found: &[(&str, String)], videos: &[(&str, &str)], items: &mut Vec<Item>) -> laravel::Result<HashSet<Uuid>> {
    let folder = |root: &str, file: &str| {
        let parts: Vec<&str> = below(root, file).split('/').collect();
        (parts.len() > 2).then(|| (format!("{root}/{}", parts[0]), parts[1].to_owned()))
    };
    let with_episodes: HashSet<(String, String)> = videos.iter().filter_map(|(r, f)| folder(r, f)).collect();
    let mut folders: BTreeSet<(String, i32)> = BTreeSet::new();
    for (series_path, name) in found.iter().filter_map(|(r, f)| folder(r, f)) {
        let extras = larafin_naming::EXTRA_RULES.iter().any(|r| r.kind == larafin_naming::ExtraRuleKind::DirectoryName && r.token.eq_ignore_ascii_case(&name));
        if extras || with_episodes.contains(&(series_path.clone(), name.clone())) {
            continue;
        }
        if let Some(number) = larafin_naming::tv::parse_season_path(&format!("{series_path}/{name}"), Some(&series_path), true, true).season {
            folders.insert((series_path, number));
        }
    }
    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let mut kept = HashSet::new();
    for (series_path, number) in folders {
        // shortcut: a series is made from its episodes, so a series holding only extras has no season either.
        if let Some(series) = items.iter().find(|i| i.kind == "Series" && i.path.as_deref() == Some(series_path.as_str())).map(|i| i.id) {
            let images = crate::artwork::season_images(&listed, &series_path, None, number);
            kept.insert(season_of(library, items, series, number, images).await?);
        }
    }
    // An unmounted share lists nothing: the seasons of its series stay.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let dead = |series: Option<Uuid>| !items.iter().any(|i| Some(i.id) == series && i.path.as_deref().is_some_and(|p| live.iter().any(|r| p.starts_with(&format!("{r}/")))));
    kept.extend(items.iter().filter(|i| i.kind == "Season" && dead(i.parent_id)).map(|i| i.id));
    Ok(kept)
}
