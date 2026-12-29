use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::bytes::Bytes;
use crate::kind::child;
use crate::{Part, Title};

/// A DVD's sector, which its packs are aligned on.
pub(crate) const SECTOR: u64 = 2048;

/// The longest program of the title set with the most to play. A set may hold several, as the episodes of a series.
pub(crate) fn dvd(dir: &Path) -> Option<Title> {
    let mut sets: BTreeMap<String, Vec<(PathBuf, u64)>> = BTreeMap::new();
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_uppercase();
        // `VTS_01_1.VOB`, `VTS_01_2.VOB`… Those ending in `_0` are menus.
        let Some((set, part)) = name.strip_prefix("VTS_").and_then(|n| n.strip_suffix(".VOB")).and_then(|n| n.split_once('_')) else { continue };
        if part != "0" {
            sets.entry(set.to_owned()).or_default().push((entry.path(), entry.metadata().ok()?.len()));
        }
    }
    let size = |files: &[(PathBuf, u64)]| files.iter().map(|f| f.1).sum::<u64>();
    // The first of the largest, as a film comes before its extras.
    let (set, mut files) = sets.into_iter().reduce(|best, set| if size(&set.1) > size(&best.1) { set } else { best })?;
    files.sort();
    let end = size(&files) / SECTOR;
    let video = Sectors(files);
    let info = child(dir, &format!("VTS_{set}_0.IFO")).and_then(|path| Bytes::of(&path));
    let program = info.as_ref().and_then(|info| program(info).map(|program| (info, program))).filter(|(_, p)| p.cells.iter().all(|c| c.first <= c.last && c.last < end));
    let Some((info, program)) = program else {
        // No index to read: all the files, as they come.
        let seconds = video.clock(0).zip(video.clock(end.checked_sub(1)?)).map_or(0.0, |(first, last)| (last - first).max(0.0));
        let parts = vec![Part { files: video.0.into_iter().map(|f| f.0).collect(), bytes: None, seconds }];
        return Some(Title { parts, ..Default::default() });
    };
    let mut runs: Vec<Cell> = Vec::new();
    for cell in &program.cells {
        // A cell that follows the last one in the files and in time goes on with it.
        let goes_on = |last: &Cell| last.last + 1 == cell.first && video.clock(last.last).zip(video.clock(cell.first)).is_some_and(|(a, b)| (0.0..1.0).contains(&(b - a)));
        match runs.last().copied().filter(goes_on) {
            Some(last) => *runs.last_mut()? = Cell { last: cell.last, seconds: last.seconds + cell.seconds, ..last },
            None => runs.push(*cell),
        }
    }
    let names: Vec<PathBuf> = video.0.into_iter().map(|f| f.0).collect();
    let part = |run: &Cell| Part { files: names.clone(), bytes: Some((run.first * SECTOR, (run.last + 1) * SECTOR)), seconds: run.seconds };
    let mut title = Title { parts: runs.iter().map(part).collect(), chapters: program.chapters, tracks: vec![0x1E0], ..Default::default() };
    for n in 0..info.uint(0x202, 2)?.min(8) {
        let (track, used) = (0x204 + n * 8, info.uint(program.at + 0x0C + n * 2, 2)?);
        // Where ffmpeg finds each format's streams: AC-3, MPEG, LPCM and DTS.
        let Some(first) = (match info.uint(track, 1)? >> 5 { 0 => Some(0x80), 2 | 3 => Some(0x1C0), 4 => Some(0xA0), 6 => Some(0x88), _ => None }) else { continue };
        if used & 0x8000 != 0 {
            title.tracks.push(first + (used >> 8 & 7));
            title.audio.push(info.text(track + 2, 2).unwrap_or_default());
        }
    }
    let format = info.uint(0x200, 2)?;
    // The subtitles made for the whole picture: a wide film has others for the screens that cut it.
    let place = if format >> 10 & 3 == 3 { 16 } else { 24 };
    for n in 0..info.uint(0x254, 2)?.min(32) {
        let used = info.uint(program.at + 0x1C + n * 4, 4)?;
        let stream = 0x20 + (used >> place & 31);
        if used >> 31 == 1 && !title.tracks.contains(&stream) {
            title.tracks.push(stream);
            title.subtitles.push(info.text(0x256 + n * 6 + 2, 2).unwrap_or_default());
        }
    }
    let colours: Option<Vec<String>> = (0..16).map(|n| info.uint(program.at + 0xA4 + n * 4, 4).map(colour)).collect();
    title.palette = format!("size: 720x{}\npalette: {}\n", if format >> 12 & 3 == 1 { 576 } else { 480 }, colours?.join(", "));
    Some(title)
}

/// Red, green and blue in hexadecimal of a DVD's colour: luma and the two chromas of standard television.
fn colour(entry: usize) -> String {
    let part = |shift: usize| (entry >> shift & 255) as f64;
    let (y, red, blue) = ((part(16) - 16.0) * 255.0 / 219.0, (part(8) - 128.0) * 255.0 / 224.0, (part(0) - 128.0) * 255.0 / 224.0);
    let rgb = [y + 1.402 * red, y - 0.714_136 * red - 0.344_136 * blue, y + 1.772 * blue];
    rgb.iter().map(|c| format!("{:02x}", c.round().clamp(0.0, 255.0) as u8)).collect()
}

/// A part of a program: its first and last sectors in the title set's files, and its length.
#[derive(Clone, Copy)]
struct Cell {
    first: u64,
    last: u64,
    seconds: f64,
}

struct Program {
    /// Where its description is in the index.
    at: usize,
    seconds: f64,
    chapters: Vec<f64>,
    cells: Vec<Cell>,
}

/// The longest program of a title set.
fn program(info: &Bytes) -> Option<Program> {
    let table = info.uint(0xCC, 4)? * SECTOR as usize;
    let programs = (0..info.uint(table, 2)?).filter_map(|n| {
        let at = table + info.uint(table + 8 + n * 8 + 4, 4)?;
        let (chapters, count) = (info.uint(at + 2, 1)?, info.uint(at + 3, 1)?);
        let (first_cells, playback) = (at + info.uint(at + 0xE6, 2)?, at + info.uint(at + 0xE8, 2)?);
        let (mut starts, mut cells, mut played) = (Vec::new(), Vec::new(), 0.0);
        for cell in (0..count).map(|n| playback + n * 24) {
            starts.push(played);
            // Of a scene shot from several angles, the first.
            if info.uint(cell, 1)? >> 6 > 1 {
                continue;
            }
            let seconds = time(info, cell + 4)?;
            cells.push(Cell { first: info.uint(cell + 8, 4)? as u64, last: info.uint(cell + 20, 4)? as u64, seconds });
            played += seconds;
        }
        let chapters = (0..chapters).filter_map(|p| starts.get(info.uint(first_cells + p, 1)?.checked_sub(1)?).copied()).collect();
        (!cells.is_empty()).then_some(Program { at, seconds: played, chapters, cells })
    });
    // The first of the longest.
    programs.reduce(|best, next| if next.seconds > best.seconds { next } else { best })
}

/// A DVD time: hours, minutes, seconds and frames in decimal digits, the frame rate in the top bits of the last.
fn time(info: &Bytes, at: usize) -> Option<f64> {
    let digits = |n: usize, mask: usize| info.uint(at + n, 1).map(|b| b & mask).map(|b| (b >> 4) * 10 + (b & 15));
    let rate = if info.uint(at + 3, 1)? >> 6 == 1 { 25.0 } else { 30_000.0 / 1001.0 };
    Some((digits(0, 0xFF)? * 3600 + digits(1, 0xFF)? * 60 + digits(2, 0xFF)?) as f64 + digits(3, 0x3F)? as f64 / rate)
}

/// The files of a title set with their sizes, read as one.
struct Sectors(Vec<(PathBuf, u64)>);

impl Sectors {
    /// The clock of the pack at `sector`, in seconds.
    fn clock(&self, sector: u64) -> Option<f64> {
        let mut at = sector * SECTOR;
        let (path, _) = self.0.iter().find(|(_, size)| at < *size || { at -= size; false })?;
        let mut file = File::open(path).ok()?;
        let mut b = [0; 14];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut b).ok()?;
        let n = |i: usize| u64::from(b[i]);
        let ticks = (n(4) >> 3 & 7) << 30 | (n(4) & 3) << 28 | n(5) << 20 | (n(6) >> 3) << 15 | (n(6) & 3) << 13 | n(7) << 5 | n(8) >> 3;
        (b[..4] == [0, 0, 1, 0xBA] && b[4] >> 6 == 1).then_some(ticks as f64 / 90_000.0)
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ifo, pack, scratch};
    use crate::{size, title};

#[test]
fn the_film_of_a_dvd_is_its_longest_program_by_the_sectors_of_its_cells() {
    let dir = std::env::temp_dir().join(format!("larafin-dvd-{}", std::process::id())).join("VIDEO_TS");
    std::fs::create_dir_all(&dir).unwrap();
    // The first program is another episode; the film's clock starts again at sector 6, and its second cell has two angles.
    let clocks = [0, 1, 10, 11, 11, 13, 0, 1, 2, 3];
    for (name, packs) in [("VTS_01_0.VOB", &clocks[..]), ("VTS_01_1.VOB", &clocks[..5]), ("vts_01_2.vob", &clocks[5..]), ("VTS_02_1.VOB", &clocks[..1])] {
        std::fs::write(dir.join(name), packs.iter().flat_map(|&s| pack(s)).collect::<Vec<_>>()).unwrap();
    }
    std::fs::write(dir.join("VTS_01_0.IFO"), ifo(&[&[(0, 0, 1, 5)], &[(0, 2, 3, 3), (1, 4, 5, 2), (3, 4, 5, 2), (0, 6, 9, 0x10)]])).unwrap();
    let index = dir.join("VIDEO_TS.IFO");
    let film = title(&index).unwrap();
    let files = vec![dir.join("VTS_01_1.VOB"), dir.join("vts_01_2.vob")];
    let part = |from: u64, to: u64, seconds: f64| Part { files: files.clone(), bytes: Some((from * SECTOR, to * SECTOR)), seconds };
    assert_eq!(film.parts, [part(2, 6, 300.0), part(6, 10, 600.0)]);
    assert_eq!(film.chapters, [0.0, 180.0, 300.0, 300.0]);
    assert_eq!((&film.audio, &film.subtitles), (&vec!["fr".to_owned(), "en".to_owned()], &vec!["fr".to_owned()]));
    assert_eq!(film.tracks, [0x1E0, 0x80, 0x89, 0x21]);
    assert!(film.palette.starts_with("size: 720x576\npalette: ffffff, 000000, "), "{}", film.palette);
    assert_eq!(size(&index), 8 * SECTOR as i64);

    // Without its index, all the files.
    std::fs::remove_file(dir.join("VTS_01_0.IFO")).unwrap();
    assert_eq!(title(&index).unwrap().parts, [Part { files, bytes: None, seconds: 3.0 }]);
    std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
}

    /// A `VIDEO_TS` of the film's title set and a menu, with the index `index` if any: the files of the film, in order.
    fn disc(name: &str, index: Option<&[u8]>) -> (PathBuf, Vec<PathBuf>) {
        let root = scratch(name);
        let dir = root.join("VIDEO_TS");
        std::fs::create_dir_all(&dir).unwrap();
        let clocks = [0, 1, 10, 11, 11, 13, 0, 1, 2, 3];
        for (file, packs) in [("VTS_01_0.VOB", &clocks[..]), ("VTS_01_1.VOB", &clocks[..5]), ("vts_01_2.vob", &clocks[5..]), ("VTS_02_1.VOB", &clocks[..1])] {
            std::fs::write(dir.join(file), packs.iter().flat_map(|&s| pack(s)).collect::<Vec<_>>()).unwrap();
        }
        if let Some(index) = index {
            std::fs::write(dir.join("VTS_01_0.IFO"), index).unwrap();
        }
        (dir.clone(), vec![dir.join("VTS_01_1.VOB"), dir.join("vts_01_2.vob")])
    }

    #[test]
    fn a_dvd_index_cut_before_its_table_plays_all_its_files() {
        let index = ifo(&[&[(0, 0, 1, 5)]]);
        let (dir, files) = disc("dvd-cut-table", Some(&index[..0xCE]));
        let found = title(&dir.join("VIDEO_TS.IFO")).unwrap();
        assert_eq!(found.parts, [Part { files, bytes: None, seconds: 3.0 }]);
        assert!(found.chapters.is_empty());
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_dvd_index_cut_in_its_program_table_plays_all_its_files() {
        let index = ifo(&[&[(0, 0, 1, 5)]]);
        let (dir, files) = disc("dvd-cut-programs", Some(&index[..SECTOR as usize + 0xC]));
        let found = title(&dir.join("VIDEO_TS.IFO")).unwrap();
        assert_eq!(found.parts, [Part { files, bytes: None, seconds: 3.0 }]);
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_dvd_index_cut_in_a_cell_plays_all_its_files() {
        let index = ifo(&[&[(0, 0, 1, 5)]]);
        let cut = SECTOR as usize + 0x100 + 0x200 + 10;
        let (dir, files) = disc("dvd-cut-cell", Some(&index[..cut]));
        let found = title(&dir.join("VIDEO_TS.IFO")).unwrap();
        assert_eq!(found.parts, [Part { files, bytes: None, seconds: 3.0 }]);
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_program_that_runs_past_the_files_is_no_film() {
        let index = ifo(&[&[(0, 0, 1000, 5)]]);
        let (dir, files) = disc("dvd-past-end", Some(&index));
        let found = title(&dir.join("VIDEO_TS.IFO")).unwrap();
        assert_eq!(found.parts, [Part { files, bytes: None, seconds: 3.0 }]);
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_dvd_with_only_its_menus_is_no_film() {
        let (dir, _) = disc("dvd-menus-only", None);
        std::fs::remove_file(dir.join("VTS_01_1.VOB")).unwrap();
        std::fs::remove_file(dir.join("vts_01_2.vob")).unwrap();
        std::fs::remove_file(dir.join("VTS_02_1.VOB")).unwrap();
        assert_eq!(title(&dir.join("VIDEO_TS.IFO")), None);
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_broken_program_is_no_film() {
        for file in [b"".to_vec(), vec![0xFF; 300]] {
            assert!(program(&Bytes(file)).is_none());
        }
    }

    #[test]
    fn a_dvd_time_at_25_frames_per_second_counts_frames_at_that_rate() {
        assert_eq!(time(&Bytes(vec![0x01, 0x59, 0x30, 0x52]), 0), Some(7170.0 + 12.0 / 25.0));
    }

    #[test]
    fn a_dvd_time_at_the_ntsc_rate_counts_frames_at_that_rate() {
        let seconds = time(&Bytes(vec![0x00, 0x00, 0x00, 0x29]), 0).unwrap();
        assert!((seconds - 29.0 * 1001.0 / 30_000.0).abs() < 1e-12);
    }

    #[test]
    fn a_dvd_time_cut_short_is_no_time() {
        assert_eq!(time(&Bytes(vec![0x00, 0x00, 0x00]), 0), None);
    }

    #[test]
    fn a_white_luma_is_white() {
        assert_eq!(colour(0xEB_80_80), "ffffff");
    }

    #[test]
    fn a_black_luma_is_black() {
        assert_eq!(colour(0x10_80_80), "000000");
    }

    #[test]
    fn a_pack_gives_its_clock_in_seconds() {
        let root = scratch("dvd-pack-clock");
        let file = root.join("VTS_01_1.VOB");
        std::fs::write(&file, pack(7)).unwrap();
        assert_eq!(Sectors(vec![(file, SECTOR)]).clock(0), Some(7.0));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_sector_without_a_pack_has_no_clock() {
        let root = scratch("dvd-no-pack");
        let file = root.join("VTS_01_1.VOB");
        std::fs::write(&file, vec![0; SECTOR as usize]).unwrap();
        assert_eq!(Sectors(vec![(file, SECTOR)]).clock(0), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_sector_past_the_files_has_no_clock() {
        let root = scratch("dvd-past-files");
        let file = root.join("VTS_01_1.VOB");
        std::fs::write(&file, pack(7)).unwrap();
        assert_eq!(Sectors(vec![(file, SECTOR)]).clock(1), None);
        std::fs::remove_dir_all(root).unwrap();
    }
}
