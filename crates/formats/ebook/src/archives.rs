//! The archives and files the tests build: an archive in memory, a file in the temp folder that is removed with its guard.

use std::io::{Cursor, Write};
use std::ops::Deref;
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// A ZIP archive of deflated entries, written by the `zip` crate.
pub(crate) fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// A file of the temp folder, removed when the guard is dropped.
pub(crate) struct Scratch(PathBuf);

impl Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Writes `bytes` to a file named `name` in the temp folder; each test gives its file a name of its own.
pub(crate) fn write(name: &str, bytes: &[u8]) -> Scratch {
    let path = std::env::temp_dir().join(format!("larafin-ebook-{name}"));
    std::fs::write(&path, bytes).unwrap();
    Scratch(path)
}
