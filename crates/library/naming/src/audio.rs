//! Audio naming: detects multi-disc album paths ("Disc 1", "cd2", "vol 3").

use std::path::Path;

pub const ALBUM_STACKING_PREFIXES: &[&str] = &["cd", "digital media", "disc", "disk", "vol", "volume", "part", "act"];

pub const ARTIST_SUBFOLDERS: &[&str] = &[
    "albums",
    "broadcasts",
    "bootlegs",
    "compilations",
    "dj-mixes",
    "eps",
    "live",
    "mixtapes",
    "others",
    "remixes",
    "singles",
    "soundtracks",
    "spokenwords",
    "streets",
];

/// True when the file name is a stacking prefix followed by a number, after separators are normalized.
pub fn is_multi_part(path: &str) -> bool {
    let Some(file_name) = Path::new(path).file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    // Runs of separators become one space, as the C# clean regex does.
    let normalized = file_name
        .split(|c: char| matches!(c, '-' | '.' | '(' | ')') || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    ALBUM_STACKING_PREFIXES.iter().any(|prefix| {
        normalized
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
            && normalized
                .get(prefix.len()..)
                .is_some_and(|rest| rest.trim().split(' ').next().is_some_and(|n| n.parse::<i32>().is_ok()))
    })
}

#[cfg(test)]
mod tests;
