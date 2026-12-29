use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::kind::child;
use crate::title;

/// The options ffmpeg and ffprobe need before `file`: a disc's list names parts of files, which they refuse otherwise.
pub fn opening(file: &Path) -> &'static [&'static str] {
    let list = file.extension().is_some_and(|e| e == "ffconcat");
    if list { &["-safe", "0", "-protocol_whitelist", "file,concat,subfile,crypto,data"] } else { &[] }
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


#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{film, scratch};

    #[test]
    fn a_view_lists_the_parts_of_the_main_title_in_order() {
        let dir = scratch("view-parts");
        let index = film(&dir.join("Film (2012)"));
        let list = view(&index, &dir.join("discs")).unwrap();
        let streams = dir.join("Film (2012)/BDMV/STREAM");
        assert_eq!(
            std::fs::read_to_string(list).unwrap(),
            format!("ffconcat version 1.0\nfile '{0}/00001.m2ts'\nduration 100.000000\nfile '{0}/00002.M2TS'\nduration 50.000000\n", streams.display())
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_view_quotes_an_apostrophe_of_its_path() {
        let dir = scratch("view-apostrophe");
        let index = film(&dir.join("Film's (2012)"));
        let list = view(&index, &dir.join("discs")).unwrap();
        assert_eq!(
            std::fs::read_to_string(list).unwrap(),
            format!(
                "ffconcat version 1.0\nfile '{0}/Film'\\''s (2012)/BDMV/STREAM/00001.m2ts'\nduration 100.000000\nfile '{0}/Film'\\''s (2012)/BDMV/STREAM/00002.M2TS'\nduration 50.000000\n",
                dir.display()
            )
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_view_is_kept_while_its_disc_is_older_than_it() {
        let dir = scratch("view-kept");
        let index = film(&dir.join("Film (2012)"));
        let list = view(&index, &dir.join("discs")).unwrap();
        std::fs::write(&list, "kept").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(86_400);
        std::fs::File::options().write(true).open(&list).unwrap().set_modified(later).unwrap();
        assert_eq!(view(&index, &dir.join("discs")), Some(list.clone()));
        assert_eq!(std::fs::read_to_string(&list).unwrap(), "kept");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_view_is_made_again_when_its_disc_is_newer_than_it() {
        let dir = scratch("view-stale");
        let index = film(&dir.join("Film (2012)"));
        let list = view(&index, &dir.join("discs")).unwrap();
        std::fs::write(&list, "stale").unwrap();
        std::fs::File::options().write(true).open(&list).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
        assert_eq!(view(&index, &dir.join("discs")), Some(list.clone()));
        assert!(std::fs::read_to_string(&list).unwrap().starts_with("ffconcat version 1.0\n"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_that_is_no_disc_has_no_view() {
        assert_eq!(view(Path::new("films/Heat (1995).mkv"), Path::new("/nowhere")), None);
    }

    #[test]
    fn a_file_that_is_no_list_is_opened_with_no_options() {
        assert!(opening(Path::new("films/Heat (1995).mkv")).is_empty());
    }

    #[test]
    fn a_list_of_parts_is_opened_with_the_protocols_that_read_them() {
        assert_eq!(opening(Path::new("discs/disc.ffconcat")), &["-safe", "0", "-protocol_whitelist", "file,concat,subfile,crypto,data"]);
    }
}
