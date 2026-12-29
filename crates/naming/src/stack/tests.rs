use super::*;
use crate::extras::ExtraType;

// Ports of Jellyfin.Naming.Tests/Video/StackTests.cs and VideoListResolverTests.cs, rows in C# order.
// C# builds inputs with `VideoResolver.Resolve(i, is_dir, ...)` then `.OfType<VideoFileInfo>()`: `videos_of` does the same.

pub(super) fn videos_of(paths: &[&str], is_directory: bool) -> Vec<VideoFile> {
    paths
        .iter()
        .filter_map(|p| resolve(p, is_directory, true, ""))
        .collect()
}

pub(super) fn list(paths: &[&str]) -> Vec<Video> {
    resolve_videos(videos_of(paths, false), true, true, "", false)
}

fn assert_stack(stack: &FileStack, name: &str, count: usize) {
    assert_eq!(stack.name, name);
    assert_eq!(stack.files.len(), count);
}

mod detection;
mod extras;
mod resolution;
