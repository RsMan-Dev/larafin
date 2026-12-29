use super::tests::{list, videos_of};
use super::*;
use crate::extras::ExtraType;

// Port of Jellyfin.Naming.Tests/Video/MultiVersionTests.cs, rows in C# order. Movie-folder rows first, episode rows after.

fn main_path(video: &Video) -> &str {
    video.files[0].path.as_str()
}

fn alt_path(video: &Video, index: usize) -> &str {
    video.alternate_versions[index].files[0].path.as_str()
}

fn count_extra(result: &[Video], extra: bool) -> usize {
    result.iter().filter(|v| v.extra_type.is_some() == extra).count()
}

mod episodes;
mod folder_names;
mod movie_parts;
mod movie_versions;
