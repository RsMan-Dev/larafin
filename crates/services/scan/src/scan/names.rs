//! How files are named: the title and year of a movie, the season and episode of a show file, the stacked parts and versions of one item, and which files are extras or videos.

use larafin_db::Item;

/// The group of a video file and its rank in the group: stacked parts (kind 1, by part number), versions in one
/// folder (kind 2, the plain name first), or the file alone (kind 0). In a show, versions are the files of one episode.
pub(crate) fn group_key(root: &str, file: &str, tv: bool) -> ((u8, String), i32) {
    let (dir, last) = file.rsplit_once('/').unwrap_or(("", file));
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    if let Some((base, part)) = part_of(stem) {
        return ((1, format!("{dir}/{base}").to_lowercase()), part);
    }
    if tv {
        let words = episode(stem).map_or(0, |(_, _, rest)| rest.split([' ', '-', '.', '_']).filter(|w| !w.is_empty()).count() as i32);
        return match episode_of(file) {
            Some((season, number)) => ((2, format!("{dir}/S{}E{number}", season.unwrap_or(-1))), words),
            None => ((0, file.to_owned()), 0),
        };
    }
    let folder = dir.rsplit('/').next().unwrap_or_default();
    if dir != root
        && let Some(label) = version_label(stem, folder) {
            // As Jellyfin's VideoListResolver: the plain name, then resolutions ("1080p") highest first, then the rest.
            let height = label.strip_suffix(['p', 'i', 'P', 'I']).and_then(|h| h.parse::<i32>().ok()).filter(|h| (1..10_000).contains(h));
            let rank = if label.is_empty() { 0 } else { height.map_or(20_000, |h| 10_000 - h) };
            return ((2, dir.to_owned()), rank);
        }
    ((0, file.to_owned()), 0)
}

/// The names of the versions of one episode, primary first. The words all of them share name the episode, else
/// "Episode {e}"; another version is named by its words after those, or by the episode name when it has none.
pub(crate) fn version_names(members: &[(i32, &str, &str)]) -> Vec<String> {
    let parsed: Vec<Option<(i32, i32, &str)>> = members.iter().map(|m| episode(stem_of(m.2))).collect();
    let number = episode_of(members[0].2).map_or(0, |(_, e)| e);
    let words: Vec<Vec<&str>> = parsed.iter().map(|p| p.map_or(Vec::new(), |(_, _, rest)| rest.split([' ', '-', '.', '_']).filter(|w| !w.is_empty()).collect())).collect();
    let mut shared = words[0].clone();
    for w in &words[1..] {
        let n = shared.iter().zip(w).take_while(|(a, b)| a == b).count();
        shared.truncate(n);
    }
    let episode = if shared.is_empty() { format!("Episode {number}") } else { shared.join(" ") };
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let rest = if i == 0 { String::new() } else { w[shared.len()..].join(" ") };
            if rest.is_empty() { episode.clone() } else { rest }
        })
        .collect()
}

/// The file name of a path without its folder and extension.
pub(crate) fn stem_of(file: &str) -> &str {
    let last = file.rsplit('/').next().unwrap_or(file);
    last.rsplit_once('.').map_or(last, |(stem, _)| stem)
}

/// A video path below its library root.
pub(crate) fn below<'a>(root: &str, file: &'a str) -> &'a str {
    file.strip_prefix(root).unwrap_or(file).trim_start_matches('/')
}

/// The files of a movie or episode item: its own file, then its stacked parts.
pub(crate) fn stored_files(item: &Item) -> Vec<&str> {
    item.path.as_deref().into_iter().chain(item.media_data().into_iter().flat_map(|m| m.additional_parts.iter().map(String::as_str))).collect()
}

/// The base name and part number of a stacked file, by Jellyfin's stacking rules: "Film cd1", "Film.Part.2" and
/// "Film (2020)[dvd b]" give ("Film", 1), ("Film", 2) and ("Film (2020)", 2).
pub(crate) fn part_of(stem: &str) -> Option<(&str, i32)> {
    larafin_naming::VIDEO_FILE_STACKING_RULES.iter().find_map(|rule| {
        let caps = rule.regex.captures(stem).ok()??;
        let (base, number) = (caps.name("filename")?, caps.name("number")?.as_str());
        let number = if rule.numerical { number.parse().ok()? } else { i32::from(number.to_ascii_lowercase().as_bytes()[0] - b'a') + 1 };
        (!base.as_str().is_empty()).then_some((&stem[..base.end()], number))
    })
}

/// The label of a file named after its folder: "" for the plain name, "1080p" for "Film - 1080p" or "Film-1080p".
pub(crate) fn version_label<'a>(stem: &'a str, folder: &str) -> Option<&'a str> {
    if !stem.get(..folder.len())?.eq_ignore_ascii_case(folder) {
        return None;
    }
    let rest = &stem[folder.len()..];
    if rest.is_empty() {
        return Some("");
    }
    let label = rest.strip_prefix(" - ").or_else(|| rest.strip_prefix('-'))?.trim();
    (!label.is_empty()).then_some(label)
}

/// Title and year of a movie name, as Jellyfin's `ParseName`: "Alien (1979)" and "Alien.1979.1080p" both give
/// ("Alien", Some(1979)).
pub fn title_and_year(name: &str) -> (String, Option<i32>) {
    let (title, year) = larafin_naming::video::clean_date_time(name);
    (larafin_naming::video::clean_string(&title).unwrap_or(title), year)
}

/// Season and episode numbers of a show file, by Jellyfin's episode expressions: "Show/Season 2/05 - Title.mkv"
/// gives (None, 5), the season then coming from the folder.
pub(crate) fn episode_of(file: &str) -> Option<(Option<i32>, i32)> {
    let found = larafin_naming::tv::resolve_episode(&format!("/{file}"), false, None, None, None, true)?;
    Some((found.season, found.episode?))
}

/// The last episode of a file naming a range (`S01E01-E02`), when it is past `index`.
pub(crate) fn ending_of(file: &str, index: Option<i32>) -> Option<i32> {
    let ending = larafin_naming::tv::resolve_episode(&format!("/{file}"), false, None, None, None, true)?.ending_episode?;
    (ending > index?).then_some(ending)
}

/// Season, episode and the text after a plain "S01E02" or "2x05" marker: the rest names the episode and its versions.
pub(crate) fn episode(stem: &str) -> Option<(i32, i32, &str)> {
    stem.char_indices().find_map(|(i, c)| {
        let (season, rest) = match c {
            's' | 'S' => digits(&stem[i + 1..])?,
            c if c.is_ascii_digit() && !stem[..i].ends_with(|p: char| p.is_ascii_digit()) => digits(&stem[i..])?,
            _ => return None,
        };
        let (episode, rest) = digits(rest.strip_prefix(['e', 'E', 'x', 'X'])?)?;
        Some((season, episode, rest))
    })
}

/// A leading run of digits, and the text after it.
pub(crate) fn digits(s: &str) -> Option<(i32, &str)> {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    Some((s[..end].parse().ok()?, &s[end..]))
}

/// A video file Jellyfin lists; a DVD or Blu-ray folder structure is one, by its index file.
pub(crate) fn is_video(file: &str) -> bool {
    larafin_disc::kind(file).is_some() || larafin_naming::video::is_video_file(file) && !larafin_disc::holds(file)
}

/// Trailers, samples and bonus clips, by Jellyfin's extra rules, or anywhere below an extras folder.
pub(crate) fn is_extra(root: &str, file: &str) -> bool {
    let mut folders = below(root, file).rsplit('/').skip(1);
    larafin_naming::video::extra_info(file, root).is_some() || folders.any(|d| larafin_naming::EXTRA_RULES.iter().any(|r| r.kind == larafin_naming::ExtraRuleKind::DirectoryName && r.token.eq_ignore_ascii_case(d)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extras_are_not_items() {
        assert!(is_extra("tv", "tv/Show/Season 1/Show S01E01-sample.mkv"));
        assert!(is_extra("movies", "movies/Alien (1979)/Trailers/teaser.mp4"));
        assert!(is_extra("movies", "movies/Alien (1979)/Extras/Making of/part.mkv"));
        assert!(is_extra("movies", "movies/Alien (1979)/Alien (1979).trailer.mkv"));
        assert!(!is_extra("tv", "tv/Show/Season 1/Show S01E01.mkv"));
        assert!(!is_extra("movies", "movies/Other (2020)/Other (2020).mkv"));
    }

    #[test]
    fn titles_and_years() {
        assert_eq!(title_and_year("Alien (1979)"), ("Alien".to_owned(), Some(1979)));
        assert_eq!(title_and_year("Alien.1979.1080p.BluRay"), ("Alien".to_owned(), Some(1979)));
        assert_eq!(title_and_year("The Thing (1982) [1080p]"), ("The Thing".to_owned(), Some(1982)));
        assert_eq!(title_and_year("Heat"), ("Heat".to_owned(), None));
        assert_eq!(title_and_year("1917 (2019)"), ("1917".to_owned(), Some(2019)));
    }

    #[test]
    fn episodes_and_seasons() {
        assert_eq!(episode_of("tv/Show/Show - S01E02 - Pilot.mkv"), Some((Some(1), 2)));
        assert_eq!(episode_of("tv/Show/show.s1e10.mkv"), Some((Some(1), 10)));
        assert_eq!(episode_of("tv/Show/Show 2x05.mkv"), Some((Some(2), 5)));
        assert_eq!(episode_of("tv/Show/Season 2/05 - Title.mkv"), Some((None, 5)));
        assert_eq!(episode_of("tv/Show/Season 1/Pilot.mkv"), None);
        let season = |folder: &str| larafin_naming::tv::parse_season_path(&format!("tv/Show/{folder}"), Some("tv/Show"), true, true).season;
        assert_eq!(season("Season 1"), Some(1));
        assert_eq!(season("Saison 02"), Some(2));
        assert_eq!(season("S03"), Some(3));
        assert_eq!(season("Specials"), Some(0));
        assert_eq!(season("Bonus"), None);
    }

    #[test]
    fn episode_names_without_nfo() {
        let files = [(0, "tv", "tv/Show/Season 1/Show - 03 [720p].mkv"), (1, "tv", "tv/Show/Season 1/Show - 03 [1080p].mkv")];
        assert_eq!(version_names(&files), ["Episode 3", "Episode 3"]);
    }

    #[test]
    fn stacked_parts_and_versions_are_grouped() {
        assert_eq!(part_of("Film cd1"), Some(("Film", 1)));
        assert_eq!(part_of("Film.Part.2"), Some(("Film", 2)));
        assert_eq!(part_of("Film-DVD3"), Some(("Film", 3)));
        assert_eq!(part_of("Film2"), None);
        assert_eq!(part_of("cd1"), None);
        assert_eq!(part_of("Film (2020)[dvd b]"), Some(("Film (2020)", 2)));
        assert_eq!(version_label("Film (2020) - 4K", "Film (2020)"), Some("4K"));
        assert_eq!(version_label("film (2020)-1080p", "Film (2020)"), Some("1080p"));
        assert_eq!(version_label("Film (2020)", "Film (2020)"), Some(""));
        assert_eq!(version_label("Film (2020) 4K", "Film (2020)"), None);
        assert_eq!(group_key("movies", "movies/Film (2020)/Film cd2.mkv", false).0, group_key("movies", "movies/Film (2020)/Film cd1.mkv", false).0);
        assert_eq!(group_key("movies", "movies/Film (2020)/Film (2020) - 4K.mkv", false).0, group_key("movies", "movies/Film (2020)/Film (2020).mkv", false).0);
        assert_ne!(group_key("movies", "movies/Film (2020)/Film (2020) - 4K.mkv", false).0, group_key("movies", "movies/Heat (1995)/Heat (1995) - 4K.mkv", false).0);
        let rank = |f: &str| group_key("movies", &format!("movies/Film (2020)/Film (2020){f}.mkv"), false).1;
        assert!(rank("") < rank(" - 1080p") && rank(" - 1080p") < rank(" - 720p") && rank(" - 720p") < rank(" - Director's Cut"));
    }

}
