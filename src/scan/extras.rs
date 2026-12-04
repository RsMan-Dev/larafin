//! Extras (trailers, featurettes, deleted scenes…) as Jellyfin's `ExtraRuleResolver` finds them: items owned by a
//! movie, episode or series, listed by `/Items/{id}/SpecialFeatures` and `/LocalTrailers` and kept out of listings.

use std::collections::{HashMap, HashSet};

use laravel::model::create;
use laravel::str::Uuid;

use super::{VIDEO_EXTENSIONS, media_of, stem_of, title_and_year};
use crate::models::{Item, Library, Stored};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rule {
    Folder,
    Name,
    Suffix,
}

/// `NamingOptions.VideoExtraRules`, in Jellyfin's order: the folder an extra sits in.
const FOLDERS: [(&str, &str); 14] = [
    ("trailers", "Trailer"),
    ("backdrops", "ThemeVideo"),
    ("behind the scenes", "BehindTheScenes"),
    ("deleted scenes", "DeletedScene"),
    ("interviews", "Interview"),
    ("scenes", "Scene"),
    ("samples", "Sample"),
    ("sample", "Sample"),
    ("shorts", "Short"),
    ("featurettes", "Featurette"),
    ("extras", "Unknown"),
    ("extra", "Unknown"),
    ("other", "Unknown"),
    ("clips", "Clip"),
];
const NAMES: [(&str, &str); 2] = [("trailer", "Trailer"), ("sample", "Sample")];
const SUFFIXES: [(&str, &str); 18] = [
    ("-trailer", "Trailer"),
    (".trailer", "Trailer"),
    ("_trailer", "Trailer"),
    ("- trailer", "Trailer"),
    ("-sample", "Sample"),
    (".sample", "Sample"),
    ("_sample", "Sample"),
    ("- sample", "Sample"),
    ("-scene", "Scene"),
    ("-clip", "Clip"),
    ("-interview", "Interview"),
    ("-behindthescenes", "BehindTheScenes"),
    ("-deleted", "DeletedScene"),
    ("-deletedscene", "DeletedScene"),
    ("-featurette", "Featurette"),
    ("-short", "Short"),
    ("-extra", "Unknown"),
    ("-other", "Unknown"),
];

/// The extra types counted as special features (`BaseItem.DisplayExtraTypes`).
pub const DISPLAYED: [&str; 9] = ["Unknown", "BehindTheScenes", "Clip", "DeletedScene", "Interview", "Sample", "Scene", "Featurette", "Short"];

/// The extra type of a video file below `root` and the rule that matched, as `ExtraRuleResolver.GetExtraInfo`.
pub fn extra_rule(root: &str, file: &str) -> Option<(&'static str, Rule)> {
    let (dir, last) = file.rsplit_once('/')?;
    let (stem, ext) = last.rsplit_once('.')?;
    if !VIDEO_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)) {
        return None;
    }
    // Digits are trimmed so "-trailer2" and "sample1" match.
    let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit()).to_lowercase();
    let folder = dir.rsplit('/').next().unwrap_or(dir).to_lowercase();
    let in_folder = FOLDERS.iter().find(|(name, _)| *name == folder && dir != root).map(|(_, t)| (*t, Rule::Folder));
    in_folder
        .or_else(|| NAMES.iter().find(|(name, _)| *name == stem).map(|(_, t)| (*t, Rule::Name)))
        .or_else(|| SUFFIXES.iter().find(|(s, _)| stem.ends_with(s)).map(|(_, t)| (*t, Rule::Suffix)))
}

/// The name Jellyfin gives an extra named after its type (`NameExtra*` strings).
fn type_name(extra_type: &str) -> &'static str {
    match extra_type {
        "Trailer" => "Trailer",
        "BehindTheScenes" => "Behind The Scenes",
        "DeletedScene" => "Deleted Scene",
        "Interview" => "Interview",
        "Scene" => "Scene",
        "Sample" => "Sample",
        "ThemeVideo" => "Theme Video",
        "Featurette" => "Featurette",
        "Short" => "Short",
        "Clip" => "Clip",
        _ => "Extra",
    }
}

/// The owner of an extra, as `TryGetExtraTypeForOwner`: the video its name starts with, else the movie or series
/// of its folder (one level up for an extras folder).
fn owner<'a>(owners: &'a [Item], root: &str, file: &str, rule: Rule) -> Option<&'a Item> {
    let dir = file.rsplit_once('/')?.0;
    let dir = if rule == Rule::Folder { dir.rsplit_once('/')?.0 } else { dir };
    let stem = stem_of(file).to_lowercase();
    let in_dir = |i: &&Item| i.path.as_deref().and_then(|p| p.rsplit_once('/')).is_some_and(|(d, _)| d == dir);
    let videos = || owners.iter().filter(|i| matches!(i.kind.as_str(), "Movie" | "Episode")).filter(in_dir);
    videos()
        .find(|i| i.path.as_deref().is_some_and(|p| stem.starts_with(&stem_of(p).trim_end_matches([' ', '-', '.', '_']).to_lowercase())))
        .or_else(|| videos().find(|i| i.kind == "Movie" && dir != root))
        .or_else(|| owners.iter().find(|i| i.kind == "Series" && i.path.as_deref() == Some(dir)))
}

/// Adds the extras of a movie or show library, moves those whose owner changed, and removes those whose file or
/// owner is gone. Run after the movies and episodes are added.
pub async fn scan_extras(library: &Library, ffprobe: &str, found: &[(&str, String)]) -> laravel::Result<()> {
    let owners = Item::query().filter(Item::library_id.eq(library.id) & Item::kind.is_in(["Movie", "Episode", "Series"]) & Item::primary_version_id.is_null()).get().await?;
    let known: HashMap<String, Item> = Item::query().filter(Item::library_id.eq(library.id) & Item::owner_id.is_not_null()).get().await?.into_iter().filter_map(|i| Some((i.path.clone()?, i))).collect();
    let mut files: Vec<(&str, &str)> = found.iter().map(|(r, f)| (*r, f.as_str())).collect();
    files.sort_by_key(|(_, f)| *f);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut counters: HashMap<(Uuid, &str), usize> = HashMap::new();
    for (root, file) in files {
        let Some((extra_type, rule)) = extra_rule(root, file) else { continue };
        let Some(owner) = owner(&owners, root, file, rule) else { continue };
        seen.insert(file);
        // Named after its owner, an extra takes its type's name, numbered from the second.
        let base = stem_of(file);
        let trimmed = base.trim_end_matches(|c: char| c.is_ascii_digit());
        let cut = |s: &str| trimmed.len().checked_sub(s.len()).filter(|&n| trimmed.is_char_boundary(n) && trimmed[n..].eq_ignore_ascii_case(s));
        let cleaned = SUFFIXES.iter().find_map(|(s, _)| cut(s)).map_or(trimmed, |n| &trimmed[..n]);
        let owner_name = title_and_year(owner.path.as_deref().map_or("", stem_of)).0;
        let named_after_owner = rule == Rule::Name || (rule == Rule::Suffix && title_and_year(cleaned).0.eq_ignore_ascii_case(&owner_name));
        let name = if named_after_owner {
            let seen = counters.entry((owner.id, extra_type)).or_default();
            *seen += 1;
            if *seen == 1 { type_name(extra_type).to_owned() } else { format!("{} {seen}", type_name(extra_type)) }
        } else {
            base.to_owned()
        };
        match known.get(file) {
            Some(extra) if extra.owner_id != Some(owner.id) => Item::query().filter(Item::id.eq(extra.id)).update().owner_id(Some(owner.id)).await.map(drop)?,
            Some(_) => {}
            None => {
                // shortcut: a known extra keeps the name it was given; renumbering waits for a rescan from scratch.
                let (media, runtime, size) = media_of(ffprobe, &[file]).await?;
                let kind = if extra_type == "Trailer" { "Trailer" } else { "Video" };
                create!(Item { library_id: library.id, owner_id: owner.id, extra_type: extra_type.to_owned(), kind: kind, sort_name: name.to_lowercase(), name: name, path: file.to_owned(), size: size, media: Stored::from(media), runtime_seconds: runtime }).await?;
            }
        }
    }
    // An unmounted share lists nothing: only roots that listed a file may lose extras.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let gone: Vec<Uuid> = known.values().filter(|e| !seen.contains(e.path.as_deref().unwrap_or_default()) && e.path.as_deref().is_some_and(|p| live.iter().any(|r| p.starts_with(&format!("{r}/"))))).map(|e| e.id).collect();
    if !gone.is_empty() {
        Item::destroy(gone).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_rules_follow_jellyfin() {
        assert_eq!(extra_rule("movies", "movies/Alien (1979)/Trailers/teaser.mp4"), Some(("Trailer", Rule::Folder)));
        assert_eq!(extra_rule("movies", "movies/Alien (1979)/Behind The Scenes/making of.mkv"), Some(("BehindTheScenes", Rule::Folder)));
        assert_eq!(extra_rule("movies", "movies/Alien (1979)/Alien-trailer2.mkv"), Some(("Trailer", Rule::Suffix)));
        assert_eq!(extra_rule("movies", "movies/Alien (1979)/Alien.sample.mkv"), Some(("Sample", Rule::Suffix)));
        assert_eq!(extra_rule("movies", "movies/Alien (1979)/trailer.mkv"), Some(("Trailer", Rule::Name)));
        assert_eq!(extra_rule("movies", "movies/Alien (1979)/Alien-deletedscene.mkv"), Some(("DeletedScene", Rule::Suffix)));
        // A library root named like an extras folder holds movies, and other files are not extras.
        assert_eq!(extra_rule("trailers", "trailers/Alien.mkv"), None);
        assert_eq!(extra_rule("movies", "movies/Alien (1979)/Alien.mkv"), None);
        assert_eq!(extra_rule("movies", "movies/Alien (1979)/Alien-trailer.nfo"), None);
    }
}
