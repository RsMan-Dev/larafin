//! DVD and Blu-ray folder structures, each one film as Jellyfin plays them: the main title, without the menus and the
//! trailers. Named by the disc's own index file (`VIDEO_TS/VIDEO_TS.IFO`, `BDMV/index.bdmv`), a disc is opened as a list of its
//! main title's parts (`view`), which ffmpeg and the encoder read as one, with the options of `opening`.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::models::{Chapter, Media};

/// Where the timestamps of a Blu-ray count, per second.
const TICKS: f64 = 45_000.0;
/// A DVD's sector, which its packs are aligned on.
const SECTOR: u64 = 2048;

/// The main title of a disc.
#[derive(Debug, Default, PartialEq)]
pub struct Title {
    pub parts: Vec<Part>,
    /// Where its chapters start, in seconds.
    pub chapters: Vec<f64>,
    pub audio: Vec<String>,
    pub subtitles: Vec<String>,
    /// The tracks as ffmpeg numbers them in a DVD, whose parts each show them in another order; none for a Blu-ray.
    tracks: Vec<usize>,
    /// The size and the colours of a DVD's subtitles, as ffmpeg reads them.
    palette: String,
}

/// A piece of the main title whose clock runs without a break.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// The files to read end to end: a DVD cuts its own every gigabyte, in the middle of a picture.
    pub files: Vec<PathBuf>,
    /// The bytes to read of them; all when None.
    pub bytes: Option<(u64, u64)>,
    pub seconds: f64,
}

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

/// The main title of the disc whose index file is `index`.
pub fn title(index: &Path) -> Option<Title> {
    match kind(&index.to_string_lossy())? {
        Kind::Dvd => dvd(index.parent()?),
        Kind::BluRay => blu_ray(index.parent()?),
    }
}

/// The bytes of the main title of the disc whose index file is `index`.
pub fn size(index: &Path) -> i64 {
    let bytes = |file: &PathBuf| std::fs::metadata(file).map_or(0, |m| m.len());
    let parts = title(index).map(|title| title.parts).unwrap_or_default();
    parts.iter().map(|part| part.bytes.map_or_else(|| part.files.iter().map(bytes).sum(), |(from, to)| to - from) as i64).sum()
}

/// The options ffmpeg and ffprobe need before `file`: a disc's list names parts of files, which they refuse otherwise.
pub fn opening(file: &Path) -> &'static [&'static str] {
    let list = file.extension().is_some_and(|e| e == "ffconcat");
    if list { &["-safe", "0", "-protocol_whitelist", "file,concat,subfile,crypto,data"] } else { &[] }
}

/// The child of `dir` named `name`, whatever its case: a disc copied from Windows or Linux.
fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

/// Big-endian numbers read by position: None past the end.
struct Bytes(Vec<u8>);

impl Bytes {
    fn of(path: &Path) -> Option<Bytes> {
        // The indexes of a disc are small: a larger file is none.
        let small = std::fs::metadata(path).ok()?.len() < 16 << 20;
        small.then(|| std::fs::read(path).ok().map(Bytes)).flatten()
    }

    fn uint(&self, at: usize, len: usize) -> Option<usize> {
        Some(self.0.get(at..at.checked_add(len)?)?.iter().fold(0, |n, &b| n << 8 | usize::from(b)))
    }

    fn text(&self, at: usize, len: usize) -> Option<String> {
        let text = std::str::from_utf8(self.0.get(at..at.checked_add(len)?)?).ok()?;
        Some(text.trim_matches(|c: char| !c.is_ascii_alphanumeric()).to_owned())
    }
}

/// The longest playlist whose clips are all there, each played once: menus and loops repeat theirs.
fn blu_ray(bdmv: &Path) -> Option<Title> {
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

/// The longest program of the title set with the most to play. A set may hold several, as the episodes of a series.
fn dvd(dir: &Path) -> Option<Title> {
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

/// The disc of `index` as one file: a list of its main title's parts, kept in `root` and made again when the disc changed.
pub fn view(index: &Path, root: &Path) -> Option<PathBuf> {
    let name = hex::encode(&Sha256::digest(index.as_os_str().as_encoded_bytes())[..8]);
    let dir = root.join(name);
    let list = dir.join("disc.ffconcat");
    let modified = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let folder = index.parent()?;
    let streams = child(folder, "STREAM").unwrap_or_else(|| folder.to_owned());
    if modified(&list).is_some_and(|made| modified(&streams).is_some_and(|disc| made >= disc)) {
        return Some(list);
    }
    let title = title(index)?;
    std::fs::create_dir_all(&dir).ok()?;
    let mut text = "ffconcat version 1.0\n".to_owned();
    for track in &title.tracks {
        text += &format!("stream\nexact_stream_id {track:#x}\n");
        if (0x20..0x40).contains(track) {
            // Nothing tells what they are until the first one shows, which may be far.
            text += &format!("stream_codec dvd_subtitle\nstream_extradata {}\n", hex::encode(&title.palette));
        }
    }
    let quoted = |url: String| url.replace('\'', "'\\''");
    for part in &title.parts {
        let files: Vec<String> = part.files.iter().map(|file| file.to_str().map(str::to_owned)).collect::<Option<_>>()?;
        let url = match part.bytes {
            None if files.len() == 1 => files.join(""),
            None => format!("concat:{}", files.join("|")),
            Some((from, to)) => format!("subfile,,start,{from},end,{to},,:concat:{}", files.join("|")),
        };
        text += &format!("file '{}'\n", quoted(url));
        if part.seconds > 0.0 {
            text += &format!("duration {:.6}\n", part.seconds);
        }
    }
    let new = dir.join("disc.new");
    std::fs::write(&new, text).ok()?;
    std::fs::rename(&new, &list).ok()?;
    Some(list)
}

/// The code ffprobe would give: a DVD has the two-letter one.
fn three_letters(code: &str) -> &str {
    let known = crate::jellyfin::media_stream::LANGUAGES.iter().map(|(codes, ..)| codes);
    known.clone().find(|codes| codes.split(' ').any(|c| c.eq_ignore_ascii_case(code))).and_then(|codes| codes.split(' ').next()).unwrap_or(code)
}

/// What the disc tells of itself and its files do not: its chapters, and the languages of its tracks, in their order.
pub fn complete(media: &mut Media, title: &Title, kind: Kind) {
    let name = if kind == Kind::Dvd { "mpeg" } else { "ts" };
    (media.format, media.container) = (Some(name.to_owned()), Some(name.to_owned()));
    if media.chapters.is_empty() {
        media.chapters = title.chapters.iter().enumerate().map(|(n, &start_seconds)| Chapter { start_seconds, name: Some(format!("Chapter {}", n + 1)), ..Default::default() }).collect();
    }
    for (kind, languages) in [("Audio", &title.audio), ("Subtitle", &title.subtitles)] {
        let tracks = media.streams.iter_mut().filter(|s| s.kind == kind && !s.is_external);
        for (track, language) in tracks.zip(languages).filter(|(t, l)| t.language.is_none() && l.len() > 1) {
            track.language = Some(three_letters(language).to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A playlist of `clips` (name, in and out in seconds) with the marks (clip, seconds), its sounds French and English.
    fn mpls(clips: &[(&str, u32, u32)], marks: &[(u16, u32)]) -> Vec<u8> {
        let mut streams = vec![0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        for attributes in [&[0x1b, 0x61, 0, 0, 0][..], b"\x81\x31fra", b"\x81\x31eng", b"\x90fra\0"] {
            streams.extend([9, 1, 0x10, 0x11, 0, 0, 0, 0, 0, 0, attributes.len() as u8]);
            streams.extend(attributes);
        }
        let mut list = vec![0, 0, 0, clips.len() as u8, 0, 0];
        for (name, from, to) in clips {
            let mut item = [name.as_bytes(), b"M2TS", &[0, 1, 0]].concat();
            item.extend([from * 45_000, to * 45_000].iter().flat_map(|t| t.to_be_bytes()));
            item.extend([0; 12]);
            item.extend((streams.len() as u16).to_be_bytes());
            item.extend(&streams);
            list.extend((item.len() as u16).to_be_bytes());
            list.extend(item);
        }
        let mut file = [&b"MPLS0200"[..], &40u32.to_be_bytes(), &(44 + list.len() as u32).to_be_bytes(), &[0; 24]].concat();
        file.extend((list.len() as u32).to_be_bytes());
        file.extend(list);
        file.extend((2 + 14 * marks.len() as u32).to_be_bytes());
        file.extend((marks.len() as u16).to_be_bytes());
        for (clip, at) in marks {
            file.extend([0, 1]);
            file.extend(clip.to_be_bytes());
            file.extend((at * 45_000).to_be_bytes());
            file.extend([0xFF, 0xFF, 0, 0, 0, 0]);
        }
        file
    }

    #[test]
    fn the_film_of_a_blu_ray_is_its_longest_list_without_repeats() {
        let dir = std::env::temp_dir().join(format!("larafin-disc-{}", std::process::id()));
        let bdmv = dir.join("Film (2012)/BDMV");
        std::fs::create_dir_all(bdmv.join("PLAYLIST")).unwrap();
        std::fs::create_dir_all(bdmv.join("STREAM")).unwrap();
        for clip in ["00001.m2ts", "00002.M2TS", "00009.m2ts"] {
            std::fs::write(bdmv.join("STREAM").join(clip), "clip").unwrap();
        }
        let lists = [
            ("00000", mpls(&[("00009", 0, 500); 9], &[])),
            ("00001", mpls(&[("00001", 600, 700), ("00002", 10, 60)], &[(0, 600), (0, 650), (1, 20)])),
            ("00002", mpls(&[("00001", 600, 700)], &[])),
            ("00003", mpls(&[("00008", 0, 900)], &[])),
        ];
        for (name, list) in lists {
            std::fs::write(bdmv.join("PLAYLIST").join(format!("{name}.mpls")), list).unwrap();
        }
        let index = bdmv.join("index.bdmv");
        let film = title(&index).unwrap();
        let part = |clip: &str, seconds: f64| Part { files: vec![bdmv.join("STREAM").join(clip)], bytes: None, seconds };
        assert_eq!(film.parts, [part("00001.m2ts", 100.0), part("00002.M2TS", 50.0)]);
        assert_eq!(film.chapters, [0.0, 50.0, 110.0]);
        assert_eq!((film.audio, film.subtitles), (vec!["fra".to_owned(), "eng".to_owned()], vec!["fra".to_owned()]));
        assert_eq!(size(&index), 8);

        let view = view(&index, &dir.join("discs")).unwrap();
        let text = std::fs::read_to_string(view).unwrap();
        let streams = bdmv.join("STREAM");
        assert_eq!(text, format!("ffconcat version 1.0\nfile '{0}/00001.m2ts'\nduration 100.000000\nfile '{0}/00002.M2TS'\nduration 50.000000\n", streams.display()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A pack of a DVD at `seconds` on its clock.
    fn pack(seconds: u64) -> Vec<u8> {
        let t = seconds * 90_000;
        let mut pack = vec![0, 0, 1, 0xBA];
        pack.extend([0x44 | (t >> 27 & 0x38) as u8 | (t >> 28 & 3) as u8, (t >> 20) as u8, (t >> 12 & 0xF8) as u8 | 4 | (t >> 13 & 3) as u8, (t >> 5) as u8, (t << 3) as u8 | 4]);
        pack.resize(SECTOR as usize, 0);
        pack
    }

    /// A title set's index: programs of cells (angle, first sector, last sector, minutes), each cell a chapter.
    fn ifo(programs: &[&[(u8, u32, u32, u8)]]) -> Vec<u8> {
        let mut file = vec![0; 2 * SECTOR as usize];
        let put = |file: &mut Vec<u8>, at: usize, bytes: &[u8]| {
            file.resize(file.len().max(at + bytes.len()), 0);
            file[at..at + bytes.len()].copy_from_slice(bytes);
        };
        put(&mut file, 0xCC, &1u32.to_be_bytes());
        // PAL, wide; French AC-3 and English DTS; French subtitles.
        put(&mut file, 0x200, &[0x5C, 0, 0, 2]);
        put(&mut file, 0x204, b"\x04\xC0fr\0\0\0\0\xC4\xC0en");
        put(&mut file, 0x254, b"\0\x01\x01\0fr");
        let table = SECTOR as usize;
        put(&mut file, table, &(programs.len() as u16).to_be_bytes());
        for (n, cells) in programs.iter().enumerate() {
            let at = 0x100 + n * 0x400;
            put(&mut file, table + 8 + n * 8 + 4, &(at as u32).to_be_bytes());
            let at = table + at;
            put(&mut file, at + 2, &[cells.len() as u8, cells.len() as u8]);
            put(&mut file, at + 0x0C, &[0x80, 0, 0x81]);
            put(&mut file, at + 0x1C, &[0x80, 1, 0, 0]);
            put(&mut file, at + 0xA4, &[0, 235, 128, 128, 0, 16, 128, 128]);
            put(&mut file, at + 0xE6, &[0x01, 0, 0x02, 0]);
            for (c, (angle, first, last, minutes)) in cells.iter().enumerate() {
                put(&mut file, at + 0x100 + c, &[c as u8 + 1]);
                put(&mut file, at + 0x200 + c * 24, &[angle << 6, 0, 0, 0, 0, *minutes, 0, 0x40]);
                put(&mut file, at + 0x200 + c * 24 + 8, &first.to_be_bytes());
                put(&mut file, at + 0x200 + c * 24 + 20, &last.to_be_bytes());
            }
        }
        file
    }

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
    fn a_broken_index_is_no_film() {
        for file in [&b""[..], b"MPLS", &[0xFF; 300]] {
            assert_eq!(playlist(&Bytes(file.to_vec()), Path::new("/nowhere")), None);
            assert!(program(&Bytes(file.to_vec())).is_none());
        }
        assert_eq!(time(&Bytes(vec![0x01, 0x59, 0x30, 0x52]), 0), Some(7170.0 + 12.0 / 25.0));
    }
}
