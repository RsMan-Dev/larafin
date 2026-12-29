//! Parses a video file name: clean title and year, 3D format, stub type and extra kind.

use std::path::Path;

use crate::cleaning::{CLEAN_DATE_TIMES, CLEAN_STRINGS};
use crate::extensions::{STUB_FILE_EXTENSIONS, VIDEO_FILE_EXTENSIONS, has_extension, is_audio_file};
use crate::extras::{EXTRA_RULES, ExtraRule, ExtraRuleKind, ExtraType};
use crate::flags::{FORMAT_3D_RULES, STUB_TYPES, VIDEO_FLAG_DELIMITERS};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoFile {
    pub path: String,
    pub container: Option<String>,
    pub name: String,
    pub year: Option<i32>,
    pub extra_type: Option<ExtraType>,
    pub extra_rule: Option<&'static ExtraRule>,
    pub format_3d: Option<String>,
    pub is_3d: bool,
    pub is_stub: bool,
    pub stub_type: Option<String>,
    pub is_directory: bool,
}

impl VideoFile {
    pub fn file_name_without_extension(&self) -> &str {
        let path = Path::new(&self.path);
        let name = if self.is_directory {
            path.file_name()
        } else {
            path.file_stem()
        };
        name.and_then(|n| n.to_str()).unwrap_or("")
    }
}

/// Cleaned name of a file name, None when no clean rule applied.
pub fn clean_string(name: &str) -> Option<String> {
    let mut current = name.to_owned();
    let mut cleaned = false;
    for re in CLEAN_STRINGS.iter() {
        let next = match re.captures(&current) {
            Ok(Some(caps)) => caps.name("cleaned").map(|m| m.as_str().trim().to_owned()),
            _ => None,
        };
        if let Some(next) = next {
            current = next;
            cleaned = true;
        }
    }
    cleaned.then_some(current)
}

/// Name without the date and the year, and the year (first rule that matches).
pub fn clean_date_time(name: &str) -> (String, Option<i32>) {
    for re in CLEAN_DATE_TIMES.iter() {
        if let Ok(Some(caps)) = re.captures(name)
            && let (Some(title), Some(year)) = (caps.get(1), caps.get(2))
            && let Ok(year) = year.as_str().parse()
        {
            return (title.as_str().trim_end().to_owned(), Some(year));
        }
    }
    (name.to_owned(), None)
}

/// The 3D format token of the path, None when the path is not 3D.
pub fn format_3d(path: &str) -> Option<String> {
    // Spaces delimit tokens too, as in the C# parser.
    let is_delimiter = |c: char| VIDEO_FLAG_DELIMITERS.contains(&c) || c == ' ';
    FORMAT_3D_RULES.iter().find_map(|&(preceding, token)| {
        let mut found_prefix = preceding.is_none();
        for slice in path.split(is_delimiter) {
            if !found_prefix {
                found_prefix = preceding.is_some_and(|p| slice.eq_ignore_ascii_case(p));
            } else if slice.eq_ignore_ascii_case(token) {
                return Some(token.to_owned());
            }
        }
        None
    })
}

/// Only stub files (`.disc`) have a type; None for other files and for unknown tokens.
pub fn stub_type(path: &str) -> Option<String> {
    if !is_stub_file(path) {
        return None;
    }
    let token = Path::new(path)
        .file_stem()
        .and_then(|s| Path::new(s).extension())
        .and_then(|e| e.to_str())?;
    STUB_TYPES
        .iter()
        .find(|(_, t)| t.eq_ignore_ascii_case(token))
        .map(|(stub, _)| stub.to_string())
}

/// The extra kind of the path, with the first rule that matches.
pub fn extra_info(path: &str, library_root: &str) -> Option<(ExtraType, &'static ExtraRule)> {
    let (is_audio, is_video) = (is_audio_file(path), is_video_file(path));
    let file = Path::new(path);
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    // Trailing digits are dropped so that "trailer2" or "sample1" match too.
    let trimmed = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let dir = file.parent().and_then(|d| d.to_str()).unwrap_or("");
    let dir_name = file
        .parent()
        .and_then(|d| d.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    EXTRA_RULES
        .iter()
        .find(|rule| {
            if (rule.audio && !is_audio) || (!rule.audio && !is_video) {
                return false;
            }
            match rule.kind {
                ExtraRuleKind::Filename => trimmed.eq_ignore_ascii_case(rule.token),
                ExtraRuleKind::Suffix => ends_with_ignore_case(trimmed, rule.token),
                ExtraRuleKind::DirectoryName => {
                    dir_name.eq_ignore_ascii_case(rule.token) && !dir.eq_ignore_ascii_case(library_root)
                }
            }
        })
        .map(|rule| (rule.extra_type, rule))
}

pub fn is_video_file(path: &str) -> bool {
    has_extension(path, VIDEO_FILE_EXTENSIONS)
}

pub fn is_stub_file(path: &str) -> bool {
    has_extension(path, STUB_FILE_EXTENSIONS)
}

/// Resolves a video file or a stub, None when the path is neither (or empty).
pub fn resolve(path: &str, is_directory: bool, parse_name: bool, library_root: &str) -> Option<VideoFile> {
    if path.is_empty() {
        return None;
    }
    let mut is_stub = false;
    let mut container = None;
    if !is_directory {
        let ext = Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("");
        if !is_video_file(path) {
            if !is_stub_file(path) {
                return None;
            }
            is_stub = true;
        }
        container = Some(ext.to_owned());
    }
    let format = format_3d(path);
    let extra = extra_info(path, library_root);
    let stem = Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let (name, year) = if parse_name {
        let (name, year) = clean_date_time(stem);
        (clean_string(&name).unwrap_or(name), year)
    } else {
        (stem.to_owned(), None)
    };
    Some(VideoFile {
        path: path.to_owned(),
        container,
        name,
        year,
        extra_type: extra.map(|(t, _)| t),
        extra_rule: extra.map(|(_, rule)| rule),
        is_3d: format.is_some(),
        format_3d: format,
        is_stub,
        stub_type: if is_stub { stub_type(path) } else { None },
        is_directory,
    })
}

fn ends_with_ignore_case(s: &str, suffix: &str) -> bool {
    s.len()
        .checked_sub(suffix.len())
        .and_then(|i| s.get(i..))
        .is_some_and(|tail| tail.eq_ignore_ascii_case(suffix))
}

#[cfg(test)]
mod tests;
