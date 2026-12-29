use std::path::Path;

use super::*;

// Ports of Jellyfin.Naming.Tests/TV/*.cs (TvParserHelpersTest is out of scope). Rows keep the C# order.

fn episode(path: &str) -> Option<Episode> {
    resolve_episode(path, false, None, None, None, true)
}

fn parsed(path: &str) -> EpisodePath {
    parse_episode_path(path, false, None, None, None, true)
}

mod episode_numbers;
mod episode_paths;
mod season_paths;
mod series_paths;
