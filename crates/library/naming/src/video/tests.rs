use std::path::Path;

use super::*;
use crate::cleaning::{CLEAN_DATE_TIMES, CLEAN_STRINGS};
use crate::extras::ExtraType;

// Ports of Jellyfin.Naming.Tests/Video/*.cs and Common/NamingOptionsTest.cs. Rows keep the C# order.

fn file(path: &str, container: Option<&str>, name: &str) -> VideoFile {
    VideoFile {
        path: path.to_owned(),
        container: container.map(str::to_owned),
        name: name.to_owned(),
        ..Default::default()
    }
}

fn extra(path: &str, library_root: &str) -> Option<ExtraType> {
    extra_info(path, library_root).map(|(t, _)| t)
}

mod cleaning;
mod extras;
mod files;
mod flags;
mod resolve;
