//! Discs made in a temporary folder for the tests, as the players read them.

use std::path::{Path, PathBuf};

use crate::dvd::SECTOR;

/// An empty folder for the test `name`, under the temporary folder of the system.
pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("larafin-disc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A Blu-ray folder `BDMV` with the clips of its `STREAM` and the playlists of its `PLAYLIST`; no index file.
pub(crate) fn write_blu_ray(bdmv: &Path, clips: &[&str], lists: &[(&str, Vec<u8>)]) {
    std::fs::create_dir_all(bdmv.join("PLAYLIST")).unwrap();
    std::fs::create_dir_all(bdmv.join("STREAM")).unwrap();
    for clip in clips {
        std::fs::write(bdmv.join("STREAM").join(clip), "clip").unwrap();
    }
    for (name, list) in lists {
        std::fs::write(bdmv.join("PLAYLIST").join(format!("{name}.mpls")), list).unwrap();
    }
}

/// A Blu-ray of the film in `dir`, a folder named as the film: its main title is the longest playlist without repeats,
/// two clips of 100 and 50 seconds, with its chapters and languages. Returns its index file, which is not written.
pub(crate) fn film(dir: &Path) -> PathBuf {
    let bdmv = dir.join("BDMV");
    let lists = [
        ("00000", mpls(&[("00009", 0, 500); 9], &[])),
        ("00001", mpls(&[("00001", 600, 700), ("00002", 10, 60)], &[(0, 600), (0, 650), (1, 20)])),
        ("00002", mpls(&[("00001", 600, 700)], &[])),
        ("00003", mpls(&[("00008", 0, 900)], &[])),
    ];
    write_blu_ray(&bdmv, &["00001.m2ts", "00002.M2TS", "00009.m2ts"], &lists);
    bdmv.join("index.bdmv")
}

/// A playlist of `clips` (name, in and out in seconds) with the marks (clip, seconds), its sounds French and English.
pub(crate) fn mpls(clips: &[(&str, u32, u32)], marks: &[(u16, u32)]) -> Vec<u8> {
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

/// A pack of a DVD at `seconds` on its clock.
pub(crate) fn pack(seconds: u64) -> Vec<u8> {
    let t = seconds * 90_000;
    let mut pack = vec![0, 0, 1, 0xBA];
    pack.extend([0x44 | (t >> 27 & 0x38) as u8 | (t >> 28 & 3) as u8, (t >> 20) as u8, (t >> 12 & 0xF8) as u8 | 4 | (t >> 13 & 3) as u8, (t >> 5) as u8, (t << 3) as u8 | 4]);
    pack.resize(SECTOR as usize, 0);
    pack
}

/// A title set's index: programs of cells (angle, first sector, last sector, minutes), each cell a chapter.
pub(crate) fn ifo(programs: &[&[(u8, u32, u32, u8)]]) -> Vec<u8> {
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
