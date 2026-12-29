//! The local pictures of a movie, series, season or episode (`poster.jpg` in its folder, `Ep-thumb.jpg` beside its file).
//! Only the listed paths are looked at, never the disk: a picture is read at the scan, as Jellyfin's LocalImageProvider does.

use std::collections::HashSet;

use larafin_db::Image;

pub(crate) const EXTENSIONS: [&str; 5] = ["jpg", "jpeg", "png", "webp", "svg"];

/// The names of the folder pictures per kind; the first one listed wins, except for Backdrop which keeps all.
pub(crate) const FOLDER: [(&str, &[&str]); 7] = [
    ("Primary", &["poster", "folder", "cover", "default"]),
    ("Backdrop", &["fanart", "backdrop", "background", "art"]),
    ("Logo", &["logo", "clearlogo"]),
    ("Banner", &["banner"]),
    ("Thumb", &["landscape", "thumb"]),
    ("Art", &["clearart"]),
    ("Disc", &["disc", "discart", "cdart"]),
];

/// The suffixes of the pictures beside a video file, after its stem (none: the stem itself).
pub(crate) const FILE: [(&str, &str); 10] = [
    ("Primary", "-poster"),
    ("Primary", "-thumb"),
    ("Primary", ""),
    ("Backdrop", "-fanart"),
    ("Backdrop", "-backdrop"),
    ("Logo", "-logo"),
    ("Banner", "-banner"),
    ("Thumb", "-landscape"),
    ("Art", "-clearart"),
    ("Disc", "-disc"),
];

/// The suffixes of a season's pictures in its series folder, after `season01` (`season-specials` for season zero).
pub(crate) const SEASON: [(&str, &str); 4] = [("Primary", "-poster"), ("Backdrop", "-fanart"), ("Banner", "-banner"), ("Thumb", "-landscape")];

/// The pictures of an item owning its folder `dir` (no trailing `/`); a movie also takes `movie.jpg`.
pub(crate) fn folder_images(listed: &HashSet<&str>, dir: &str, movie: bool) -> Vec<Image> {
    let mut names: Vec<(&str, String)> = FOLDER.iter().flat_map(|&(kind, list)| list.iter().map(move |n| (kind, n.to_string()))).collect();
    if movie {
        names.push(("Primary", "movie".to_owned()));
    }
    names.extend(["fanart", "backdrop"].iter().flat_map(|p| (1..=9).map(move |n| ("Backdrop", format!("{p}{n}")))));
    pictures(listed, names.into_iter().map(|(kind, name)| (kind, format!("{dir}/{name}"))).collect())
}

/// The pictures of the video file `stem` of `dir`, beside it (`stem-poster.jpg`, or `stem.jpg` for the poster).
pub(crate) fn file_images(listed: &HashSet<&str>, dir: &str, stem: &str) -> Vec<Image> {
    pictures(listed, FILE.iter().map(|&(kind, suffix)| (kind, format!("{dir}/{stem}{suffix}"))).collect())
}

/// The pictures of season `number`: its folder's first, then the series folder's `season01-poster.jpg`… for the kinds missing.
pub(crate) fn season_images(listed: &HashSet<&str>, series_dir: &str, season_dir: Option<&str>, number: i32) -> Vec<Image> {
    let own = season_dir.map_or(Vec::new(), |dir| folder_images(listed, dir, false));
    let prefix = if number == 0 { "season-specials".to_owned() } else { format!("season{number:02}") };
    let series = pictures(listed, SEASON.iter().map(|&(kind, suffix)| (kind, format!("{series_dir}/{prefix}{suffix}"))).collect());
    complete(own, series)
}

/// `out` plus the pictures of `more` whose kind `out` does not hold yet.
pub(crate) fn complete(mut out: Vec<Image>, more: Vec<Image>) -> Vec<Image> {
    for image in more {
        if !out.iter().any(|i| i.kind == image.kind) {
            out.push(image);
        }
    }
    out
}

/// The pictures of a rescan: `found` replace those of the `media` disk, the others (uploads, downloads) are kept.
pub(crate) fn merge(found: Vec<Image>, kept: Option<&[Image]>) -> Option<Vec<Image>> {
    let kept = kept.unwrap_or(&[]);
    // A picture still there keeps what was measured of it (size, date), so an unchanged item is not rewritten.
    let mut out: Vec<Image> = found.into_iter().map(|f| kept.iter().find(|k| k.kind == f.kind && k.disk == f.disk && k.path == f.path).cloned().unwrap_or(f)).collect();
    out.extend(kept.iter().filter(|i| i.disk != "media").cloned());
    (!out.is_empty()).then_some(out)
}

/// The first listed picture of each `(kind, base)` (`base` plus an extension); one per kind, but Backdrop keeps all.
pub(crate) fn pictures(listed: &HashSet<&str>, bases: Vec<(&str, String)>) -> Vec<Image> {
    let mut out: Vec<Image> = Vec::new();
    for (kind, base) in bases {
        if kind != "Backdrop" && out.iter().any(|i| i.kind == kind) {
            continue;
        }
        if let Some(path) = EXTENSIONS.iter().map(|e| format!("{base}.{e}")).find(|p| listed.contains(p.as_str())) {
            let mut image = Image { kind: kind.to_owned(), disk: "media".to_owned(), path, ..Default::default() };
            image.stamp();
            out.push(image);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{complete, file_images, folder_images, merge, season_images};
    use larafin_db::Image;

    fn kinds(images: &[Image]) -> Vec<(&str, &str)> {
        images.iter().map(|i| (i.kind.as_str(), i.path.as_str())).collect()
    }

    #[test]
    fn movie_folder_then_file() {
        let listed = HashSet::from(["m/Film/poster.jpg", "m/Film/fanart.jpg", "m/Film/fanart1.jpg"]);
        let images = complete(folder_images(&listed, "m/Film", true), file_images(&listed, "m/Film", "Film"));
        assert_eq!(kinds(&images), [("Primary", "m/Film/poster.jpg"), ("Backdrop", "m/Film/fanart.jpg"), ("Backdrop", "m/Film/fanart1.jpg")]);
    }

    #[test]
    fn episode_thumb_beside_file() {
        let listed = HashSet::from(["s/Show/Season 1/Ep-thumb.jpg"]);
        assert_eq!(kinds(&file_images(&listed, "s/Show/Season 1", "Ep")), [("Primary", "s/Show/Season 1/Ep-thumb.jpg")]);
    }

    #[test]
    fn season_without_folder_takes_series_folder_picture() {
        let listed = HashSet::from(["s/Show/season01-poster.png"]);
        assert_eq!(kinds(&season_images(&listed, "s/Show", None, 1)), [("Primary", "s/Show/season01-poster.png")]);
    }

    #[test]
    fn rescan_keeps_pictures_of_other_disks() {
        let found = vec![Image { kind: "Primary".into(), disk: "media".into(), path: "m/Film/poster.jpg".into(), ..Default::default() }];
        let kept = [Image { kind: "Primary".into(), disk: "local".into(), path: "images/up.png".into(), ..Default::default() }];
        let merged = merge(found, Some(&kept[..])).unwrap();
        assert_eq!(kinds(&merged), [("Primary", "m/Film/poster.jpg"), ("Primary", "images/up.png")]);
        assert!(merge(Vec::new(), None).is_none());
    }
}
