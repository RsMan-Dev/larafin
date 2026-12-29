//! Stacks of multi-part files and folders ("Movie part1"), and the video lists built on them.

use std::cmp::Reverse;
use std::path::Path;
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};

use super::tv::parse_episode_path;
use super::video::{VideoFile, clean_string, is_stub_file, is_video_file, resolve};
use crate::extras::ExtraType;
use crate::stacking::VIDEO_FILE_STACKING_RULES;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileStack {
    pub name: String,
    pub files: Vec<String>,
    pub is_directory: bool,
}

impl FileStack {
    pub fn contains_file(&self, file: &str, is_directory: bool) -> bool {
        !file.is_empty() && self.is_directory == is_directory && self.files.iter().any(|f| f.eq_ignore_ascii_case(file))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Video {
    pub name: String,
    pub year: Option<i32>,
    pub files: Vec<VideoFile>,
    pub alternate_versions: Vec<Video>,
    pub extra_type: Option<ExtraType>,
}

struct StackMeta {
    is_directory: bool,
    is_numerical: bool,
    part_type: String,
    parts: Vec<(String, String)>,
}

static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+").expect("digit run"));
static RESOLUTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)[0-9]{2}[0-9]+[ip]").expect("resolution"));

pub fn resolve_files(files: &[&str]) -> Vec<FileStack> {
    resolve_stacks(&files.iter().map(|f| (*f, false)).collect::<Vec<_>>())
}

pub fn resolve_directories(dirs: &[&str]) -> Vec<FileStack> {
    resolve_stacks(&dirs.iter().map(|d| (*d, true)).collect::<Vec<_>>())
}

/// Stacks of (path, is_directory) entries, in order of their first part; a stack has at least two parts.
pub fn resolve_stacks(entries: &[(&str, bool)]) -> Vec<FileStack> {
    let mut entries: Vec<&(&str, bool)> = entries
        .iter()
        .filter(|(p, dir)| *dir || is_video_file(p) || is_stub_file(p))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    let mut stacks: Vec<(String, StackMeta)> = Vec::new();
    for &&(path, is_directory) in &entries {
        let Some(name) = Path::new(path).file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        for rule in VIDEO_FILE_STACKING_RULES.iter() {
            let Ok(Some(caps)) = rule.regex.captures(name) else {
                continue;
            };
            let (stack_name, part_type, part_number) = (
                caps["filename"].to_owned(),
                caps["parttype"].to_owned(),
                caps["number"].to_owned(),
            );
            let idx = match stacks.iter().position(|(n, _)| *n == stack_name) {
                Some(i) => i,
                None => {
                    let meta = StackMeta {
                        is_directory,
                        is_numerical: rule.numerical,
                        part_type: part_type.clone(),
                        parts: Vec::new(),
                    };
                    stacks.push((stack_name, meta));
                    stacks.len() - 1
                }
            };
            let meta = &mut stacks[idx].1;
            if !meta.parts.is_empty() {
                if meta.is_directory != is_directory
                    || !meta.part_type.eq_ignore_ascii_case(&part_type)
                    || meta.parts.iter().any(|(n, _)| n.eq_ignore_ascii_case(&part_number))
                {
                    continue;
                }
                if rule.numerical != meta.is_numerical {
                    break;
                }
            }
            meta.parts.push((part_number, path.to_owned()));
            break;
        }
    }
    stacks
        .into_iter()
        .filter(|(_, m)| m.parts.len() >= 2)
        .map(|(name, m)| FileStack {
            name,
            files: m.parts.into_iter().map(|(_, p)| p).collect(),
            is_directory: m.is_directory,
        })
        .collect()
}

/// Video list of a library folder: stacks, then standalone files, grouped into versions when `multi_version`.
pub fn resolve_videos(
    files: Vec<VideoFile>,
    multi_version: bool,
    parse_name: bool,
    library_root: &str,
    tv: bool,
) -> Vec<Video> {
    // Extras stay out of stacking, otherwise they could stop a stack from resolving.
    let entries: Vec<(&str, bool)> = files
        .iter()
        .filter(|f| f.extra_type.is_none())
        .map(|f| (f.path.as_str(), f.is_directory))
        .collect();
    let stacks = resolve_stacks(&entries);
    let mut list: Vec<Video> = stacks
        .iter()
        .map(|s| {
            let stacked: Vec<VideoFile> = s
                .files
                .iter()
                .filter_map(|p| resolve(p, s.is_directory, parse_name, library_root))
                .collect();
            Video {
                name: s.name.clone(),
                year: stacked.first().and_then(|f| f.year),
                files: stacked,
                ..Default::default()
            }
        })
        .collect();
    let (standalone, remaining): (Vec<&VideoFile>, Vec<&VideoFile>) = files
        .iter()
        .filter(|f| !stacks.iter().any(|s| s.contains_file(&f.path, f.is_directory)))
        .partition(|f| f.extra_type.is_none());
    list.extend(standalone.into_iter().map(video_of));
    if multi_version {
        list = if tv {
            group_episode_versions(list)
        } else {
            group_movie_versions(list)
        };
    }
    list.extend(remaining.into_iter().map(video_of));
    list
}

fn video_of(file: &VideoFile) -> Video {
    Video {
        name: file.name.clone(),
        year: file.year,
        files: vec![file.clone()],
        alternate_versions: Vec::new(),
        extra_type: file.extra_type,
    }
}

fn group_movie_versions(videos: Vec<Video>) -> Vec<Video> {
    let Some(first) = videos.first() else { return videos };
    let folder = Path::new(&first.files[0].path)
        .parent()
        .and_then(|d| d.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_owned();
    if folder.chars().count() <= 1 || !videos.iter().all(|v| v.year == videos[0].year) {
        return videos;
    }
    let mut primary = None;
    for (i, video) in videos.iter().enumerate() {
        if video.extra_type.is_some() {
            continue;
        }
        let stem = video.files[0].file_name_without_extension();
        if !is_eligible_for_multi_version(&folder, stem) {
            return videos;
        }
        if folder == stem {
            primary = Some(i);
        }
    }
    vec![organize_alternate_versions(videos, primary, Some(&folder))]
}

/// True when the file name is the folder name followed by nothing, a separator, or a bracketed tag.
fn is_eligible_for_multi_version(folder: &str, test: &str) -> bool {
    if !test
        .get(..folder.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(folder))
    {
        return false;
    }
    let rest = test.get(folder.len()..).unwrap_or("").trim();
    let cleaned = clean_string(rest);
    let rest = cleaned.as_deref().map_or(rest, str::trim);
    rest.is_empty() || rest.starts_with(['-', '_', '.']) || rest.strip_prefix('[').is_some_and(|r| r.contains(']'))
}

/// Versions are ordered by resolution (highest first), then by name; the primary is the stacked one unless given.
fn organize_alternate_versions(videos: Vec<Video>, primary: Option<usize>, name: Option<&str>) -> Video {
    let mut ordered: Vec<(usize, Video)> = videos.into_iter().enumerate().collect();
    if ordered.len() > 1 {
        ordered = order_versions(ordered);
    }
    let pos = match primary {
        Some(p) => ordered.iter().position(|(i, _)| *i == p),
        None => ordered.iter().position(|(_, v)| v.files.len() > 1),
    };
    let (_, mut primary) = ordered.remove(pos.unwrap_or(0));
    primary.alternate_versions = ordered.into_iter().map(|(_, v)| v).collect();
    if let Some(name) = name {
        primary.name = name.to_owned();
    }
    primary
}

fn order_versions(videos: Vec<(usize, Video)>) -> Vec<(usize, Video)> {
    let stem = |v: &Video| natural_key(v.files[0].file_name_without_extension());
    let resolution = |v: &Video| {
        RESOLUTION
            .find(v.files[0].file_name_without_extension())
            .ok()
            .flatten()
            .map(|m| natural_key(m.as_str()))
    };
    let (mut with, mut without): (Vec<_>, Vec<_>) = videos.into_iter().partition(|(_, v)| resolution(v).is_some());
    with.sort_by_key(|(_, v)| (Reverse(resolution(v)), stem(v)));
    without.sort_by_key(|(_, v)| stem(v));
    with.extend(without);
    with
}

/// Digit runs are zero-padded so that the plain text order compares them by value, as .NET NumericOrdering does.
fn natural_key(s: &str) -> String {
    DIGITS
        .replace_all(s, |c: &Captures| format!("{:0>20}", &c[0]))
        .into_owned()
}

/// Episodes with the same season and number (or the same date) are versions of one episode.
fn group_episode_versions(videos: Vec<Video>) -> Vec<Video> {
    if videos.len() < 2 {
        return videos;
    }
    let mut result = Vec::new();
    let mut groups: Vec<(String, Vec<Video>)> = Vec::new();
    for video in videos {
        let Some(key) = episode_version_key(&video.files[0].path) else {
            result.push(video);
            continue;
        };
        match groups.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&key)) {
            Some((_, group)) => group.push(video),
            None => groups.push((key, vec![video])),
        }
    }
    for (_, mut group) in groups {
        if group.len() == 1 {
            result.append(&mut group);
        } else {
            result.push(organize_alternate_versions(group, None, None));
        }
    }
    result
}

fn episode_version_key(path: &str) -> Option<String> {
    // Optimistic expressions are guesses, and merging is destructive: they are not consulted here.
    let episode = parse_episode_path(path, false, None, Some(false), None, false);
    if !episode.success {
        return None;
    }
    if episode.by_date {
        return match (episode.year, episode.month, episode.day) {
            (Some(y), Some(m), Some(d)) => Some(format!("D{y}{m:02}{d:02}")),
            _ => None,
        };
    }
    match (episode.season, episode.episode) {
        (Some(s), Some(e)) => Some(format!("S{s}E{e}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tests_versions;
