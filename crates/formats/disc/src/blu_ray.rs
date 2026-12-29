use std::path::{Path, PathBuf};

use crate::bytes::Bytes;
use crate::kind::child;
use crate::{Part, Title};

/// Where the timestamps of a Blu-ray count, per second.
const TICKS: f64 = 45_000.0;

/// The longest playlist whose clips are all there, each played once: menus and loops repeat theirs.
pub(crate) fn blu_ray(bdmv: &Path) -> Option<Title> {
    let (lists, clips) = (child(bdmv, "PLAYLIST")?, child(bdmv, "STREAM")?);
    let mut names: Vec<PathBuf> = std::fs::read_dir(lists).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mpls"))).collect();
    names.sort();
    let length = |title: &Title| title.parts.iter().map(|part| part.seconds).sum::<f64>();
    let titles = names.iter().filter_map(|path| playlist(&Bytes::of(path)?, &clips));
    // The first of the longest: a disc may hold the film several times, one playlist for each language.
    titles.reduce(|best, title| if length(&title) > length(&best) + 1.0 { title } else { best })
}

fn playlist(list: &Bytes, clips: &Path) -> Option<Title> {
    if list.0.get(..4)? != b"MPLS" {
        return None;
    }
    let (items, marks) = (list.uint(8, 4)?, list.uint(12, 4)?);
    let mut title = Title::default();
    let mut starts = Vec::new();
    let mut at = items + 10;
    let mut played = 0.0;
    for n in 0..list.uint(items + 6, 2)? {
        let size = list.uint(at, 2)?;
        let clip = child(clips, &format!("{}.m2ts", list.text(at + 2, 5)?))?;
        let (from, to) = (list.uint(at + 14, 4)?, list.uint(at + 18, 4)?);
        let seconds = to.checked_sub(from)? as f64 / TICKS;
        if title.parts.iter().any(|part| part.files.contains(&clip)) {
            return None;
        }
        if n == 0 {
            // Past the angles, when the item has several.
            let angles = if list.uint(at + 11, 2)? & 0x10 != 0 { 2 + (list.uint(at + 34, 1)?.saturating_sub(1)) * 10 } else { 0 };
            (title.audio, title.subtitles) = languages(list, at + 34 + angles).unwrap_or_default();
        }
        starts.push((played, from));
        played += seconds;
        title.parts.push(Part { files: vec![clip], bytes: None, seconds });
        at += size + 2;
    }
    for n in 0..list.uint(marks + 4, 2).unwrap_or(0) {
        let mark = marks + 6 + n * 14;
        let Some(((1, item), time)) = list.uint(mark + 1, 1).zip(list.uint(mark + 2, 2)).zip(list.uint(mark + 4, 4)) else { continue };
        if let Some(&(before, from)) = starts.get(item) {
            title.chapters.push(before + time.saturating_sub(from) as f64 / TICKS);
        }
    }
    (!title.parts.is_empty()).then_some(title)
}

/// The languages of the sounds and of the subtitles in the table of streams at `at`.
fn languages(list: &Bytes, at: usize) -> Option<(Vec<String>, Vec<String>)> {
    let count = |n: usize| list.uint(at + 4 + n, 1);
    let (videos, sounds, titles) = (count(0)?, count(1)?, count(2)?);
    let (mut audio, mut subtitles) = (Vec::new(), Vec::new());
    let mut place = at + 16;
    for n in 0..videos + sounds + titles {
        let attributes = place + 1 + list.uint(place, 1)?;
        let size = list.uint(attributes, 1)?;
        if n >= videos + sounds {
            // A text subtitle has its character set first.
            let language = if list.uint(attributes + 1, 1)? == 0x92 { 3 } else { 2 };
            subtitles.push(list.text(attributes + language, 3)?);
        } else if n >= videos {
            audio.push(list.text(attributes + 3, 3)?);
        }
        place = attributes + 1 + size;
    }
    Some((audio, subtitles))
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{film, mpls, scratch, write_blu_ray};
    use crate::{size, title};

    #[test]
    fn the_film_of_a_blu_ray_is_its_longest_list_without_repeats() {
        let dir = scratch("blu-ray-film");
        let index = film(&dir.join("Film (2012)"));
        let found = title(&index).unwrap();
        let streams = dir.join("Film (2012)/BDMV/STREAM");
        let part = |clip: &str, seconds: f64| Part { files: vec![streams.join(clip)], bytes: None, seconds };
        assert_eq!(found.parts, [part("00001.m2ts", 100.0), part("00002.M2TS", 50.0)]);
        assert_eq!(found.chapters, [0.0, 50.0, 110.0]);
        assert_eq!((found.audio, found.subtitles), (vec!["fra".to_owned(), "eng".to_owned()], vec!["fra".to_owned()]));
        assert_eq!(size(&index), 8);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_blu_ray_is_read_from_its_playlists_without_its_index_file() {
        let dir = scratch("blu-ray-no-index");
        let index = film(&dir.join("Film (2012)"));
        assert!(!index.exists());
        assert!(title(&index).is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_blu_ray_without_playlists_is_no_film() {
        let dir = scratch("blu-ray-no-playlists");
        let bdmv = dir.join("Film (2012)/BDMV");
        std::fs::create_dir_all(bdmv.join("STREAM")).unwrap();
        assert_eq!(title(&bdmv.join("index.bdmv")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_broken_playlist_is_no_film() {
        for file in [b"".to_vec(), b"MPLS".to_vec(), vec![0xFF; 300]] {
            assert_eq!(playlist(&Bytes(file), Path::new("/nowhere")), None);
        }
    }

    #[test]
    fn a_file_without_the_playlist_signature_is_no_film() {
        let dir = scratch("blu-ray-signature");
        write_blu_ray(&dir.join("BDMV"), &["00001.m2ts"], &[]);
        let mut list = mpls(&[("00001", 0, 10)], &[]);
        list[..4].copy_from_slice(b"MPLX");
        assert_eq!(playlist(&Bytes(list), &dir.join("BDMV/STREAM")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_playlist_cut_before_its_clips_is_no_film() {
        let list = mpls(&[("00001", 0, 100)], &[]);
        for cut in [0, 3, 20, 46] {
            assert_eq!(playlist(&Bytes(list[..cut].to_vec()), Path::new("/nowhere")), None, "cut at {cut}");
        }
    }

    #[test]
    fn a_playlist_cut_inside_a_clip_is_no_film() {
        let dir = scratch("blu-ray-cut-clip");
        write_blu_ray(&dir.join("BDMV"), &["00001.m2ts"], &[]);
        let list = mpls(&[("00001", 0, 100)], &[]);
        for cut in [60, 70] {
            assert_eq!(playlist(&Bytes(list[..cut].to_vec()), &dir.join("BDMV/STREAM")), None, "cut at {cut}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_playlist_cut_in_its_marks_keeps_its_clips_without_chapters() {
        let dir = scratch("blu-ray-cut-marks");
        write_blu_ray(&dir.join("BDMV"), &["00001.m2ts"], &[]);
        let list = mpls(&[("00001", 0, 100)], &[(0, 50)]);
        let marks = Bytes(list.clone()).uint(12, 4).unwrap();
        let found = playlist(&Bytes(list[..marks + 2].to_vec()), &dir.join("BDMV/STREAM")).unwrap();
        assert_eq!(found.parts.len(), 1);
        assert!(found.chapters.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_playlist_that_repeats_a_clip_is_no_film() {
        let dir = scratch("blu-ray-repeat");
        write_blu_ray(&dir.join("BDMV"), &["00001.m2ts"], &[]);
        let list = mpls(&[("00001", 0, 10), ("00001", 10, 20)], &[]);
        assert_eq!(playlist(&Bytes(list), &dir.join("BDMV/STREAM")), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_playlist_whose_clip_is_missing_is_skipped() {
        let dir = scratch("blu-ray-missing-clip");
        let bdmv = dir.join("Film (2012)/BDMV");
        let lists = [("00001", mpls(&[("00008", 0, 900)], &[])), ("00002", mpls(&[("00001", 0, 100)], &[]))];
        write_blu_ray(&bdmv, &["00001.m2ts"], &lists);
        let found = title(&bdmv.join("index.bdmv")).unwrap();
        assert_eq!(found.parts, [Part { files: vec![bdmv.join("STREAM/00001.m2ts")], bytes: None, seconds: 100.0 }]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
