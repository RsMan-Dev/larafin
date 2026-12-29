//! The names of a disc's folders and files: which index makes a disc, and the folder that holds it.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Dvd,
    BluRay,
}
/// The disc `file` is the index of; None for any other file.
pub fn kind(file: &str) -> Option<Kind> {
    let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
    let folder = dir.rsplit('/').next().unwrap_or_default();
    match name {
        _ if name.eq_ignore_ascii_case("video_ts.ifo") => Some(Kind::Dvd),
        _ if name.eq_ignore_ascii_case("index.bdmv") && folder.eq_ignore_ascii_case("bdmv") => Some(Kind::BluRay),
        _ => None,
    }
}
/// Whether `file` is part of a disc: no film of its own.
pub fn holds(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file).to_ascii_lowercase();
    let vob = name.ends_with(".vob") && (name.starts_with("vts_") || name == "video_ts.vob");
    vob || file.split('/').rev().skip(1).any(|d| d.eq_ignore_ascii_case("video_ts") || d.eq_ignore_ascii_case("bdmv"))
}
/// The path a disc is named by: its folder's name as a file in it, "Film (2003)/Film (2003).disc". Any other file as it is.
pub fn shown(file: &str) -> String {
    if kind(file).is_none() {
        return file.to_owned();
    }
    let dir = file.rsplit_once('/').map_or("", |(dir, _)| dir);
    let film = match dir.rsplit_once('/') {
        Some((up, last)) if last.eq_ignore_ascii_case("video_ts") || last.eq_ignore_ascii_case("bdmv") => up,
        _ => dir,
    };
    format!("{film}/{}.disc", film.rsplit('/').next().unwrap_or(film))
}
/// The folder that holds the whole disc: `VIDEO_TS` or `BDMV`; None for a DVD whose files lie beside others.
pub fn folder(index: &Path) -> Option<&Path> {
    index.parent().filter(|dir| dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("video_ts") || n.eq_ignore_ascii_case("bdmv")))
}
/// The child of `dir` named `name`, whatever its case: a disc copied from Windows or Linux.
pub(crate) fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::scratch;

    #[test]
    fn a_disc_is_one_film_named_by_its_folder() {
        assert_eq!(kind("Heat (1995)/VIDEO_TS/VIDEO_TS.IFO"), Some(Kind::Dvd));
        assert_eq!(kind("Heat (1995)/BDMV/index.bdmv"), Some(Kind::BluRay));
        assert_eq!(kind("Heat (1995)/BDMV/BACKUP/index.bdmv"), None);
        assert_eq!(kind("Heat (1995)/VIDEO_TS/VTS_01_1.VOB"), None);
        assert!(holds("Heat (1995)/VIDEO_TS/VTS_01_1.VOB") && holds("Heat (1995)/BDMV/STREAM/00001.m2ts") && holds("Heat (1995)/vts_01_1.vob"));
        assert!(!holds("Heat (1995)/Heat (1995).vob") && !holds("Heat (1995)/Heat (1995).m2ts"));
        assert_eq!(shown("films/Heat (1995)/VIDEO_TS/VIDEO_TS.IFO"), "films/Heat (1995)/Heat (1995).disc");
        assert_eq!(shown("films/Heat (1995)/VIDEO_TS.IFO"), "films/Heat (1995)/Heat (1995).disc");
        assert_eq!(shown("films/Heat (1995).mkv"), "films/Heat (1995).mkv");
    }

    #[test]
    fn a_disc_is_found_whatever_the_case_of_its_names() {
        assert_eq!(kind("heat/video_ts/video_ts.ifo"), Some(Kind::Dvd));
        assert_eq!(kind("heat/bdmv/INDEX.BDMV"), Some(Kind::BluRay));
    }

    #[test]
    fn a_backup_copy_of_an_index_is_no_disc() {
        assert_eq!(kind("Heat (1995)/BDMV/BACKUP/index.bdmv"), None);
        assert!(holds("Heat (1995)/BDMV/BACKUP/index.bdmv"));
        assert_eq!(shown("Heat (1995)/BDMV/BACKUP/index.bdmv"), "Heat (1995)/BDMV/BACKUP/index.bdmv");
    }

    #[test]
    fn the_folder_of_an_index_is_the_folder_of_the_disc() {
        assert_eq!(folder(Path::new("Heat (1995)/VIDEO_TS/VIDEO_TS.IFO")), Some(Path::new("Heat (1995)/VIDEO_TS")));
        assert_eq!(folder(Path::new("Heat (1995)/BDMV/index.bdmv")), Some(Path::new("Heat (1995)/BDMV")));
        assert_eq!(folder(Path::new("Heat (1995)/VIDEO_TS.IFO")), None);
    }

    #[test]
    fn a_child_is_found_whatever_the_case_of_its_name() {
        let dir = scratch("kind-child");
        std::fs::create_dir(dir.join("stream")).unwrap();
        assert_eq!(child(&dir, "STREAM"), Some(dir.join("stream")));
        assert_eq!(child(&dir, "PLAYLIST"), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
