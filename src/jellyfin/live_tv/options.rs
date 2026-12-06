//! The dashboard's Live TV options (`livetv.json`): where recordings are written, and the libraries that show them.

use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;
use serde::Deserialize;

use crate::config::server::Server;
use crate::jellyfin::api::{dashboard, libraries};
use crate::models::Library;

/// The recordings folder on the media disk when none is set; Jellyfin's is `livetv/recordings` in its data folder.
const DEFAULT_PATH: &str = "recordings";

#[derive(Deserialize, Default, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct Options {
    pub recording_path: Option<String>,
    pub movie_recording_path: Option<String>,
    pub series_recording_path: Option<String>,
    pub enable_recording_subfolders: bool,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    pub media_locations_created: Vec<String>,
    /// Jellyfin's `SaveRecordingNFO` and `SaveRecordingImages`, both on when unset.
    #[serde(rename = "SaveRecordingNFO")]
    pub save_recording_nfo: Option<bool>,
    pub save_recording_images: Option<bool>,
}

/// What a recording is of, for its folder and file name.
pub struct Show<'a> {
    pub name: &'a str,
    pub episode_title: Option<&'a str>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub year: Option<i32>,
    pub series: bool,
    pub movie: bool,
    pub kids: bool,
    pub sports: bool,
    pub start: Timestamp,
}

impl Options {
    pub async fn load() -> laravel::Result<Self> {
        Ok(serde_json::from_value(stored().await?).unwrap_or_default())
    }

    /// The recordings folder, relative to the media disk.
    pub fn base(&self) -> String {
        on_disk(self.recording_path.as_deref()).unwrap_or_else(|| DEFAULT_PATH.to_owned())
    }

    pub fn movies(&self) -> Option<String> {
        on_disk(self.movie_recording_path.as_deref())
    }

    pub fn series(&self) -> Option<String> {
        on_disk(self.series_recording_path.as_deref())
    }

    /// Jellyfin's `RecordingsManager.GetRecordingPath`: the file of a recording, relative to the media disk.
    pub fn recording_path(&self, show: &Show) -> String {
        let base = self.base();
        let sub = self.enable_recording_subfolders;
        // A custom folder takes no subfolder unless it is the recordings folder itself.
        let custom = |path: Option<String>, folder: &str| match path {
            Some(path) if path != base => path,
            _ if sub => format!("{base}/{folder}"),
            _ => base.clone(),
        };
        let name = valid(show.name);
        let folder = if show.series {
            let dir = format!("{}/{}", custom(self.series(), "Series"), name.trim_end_matches('.').trim());
            match show.season {
                Some(n) => format!("{dir}/Season {n}"),
                None => dir,
            }
        } else if show.movie || show.kids {
            let root = if show.movie { custom(self.movies(), "Movies") } else if sub { format!("{base}/Kids") } else { base.clone() };
            let year = show.year.map_or(String::new(), |y| format!(" ({y})"));
            format!("{root}/{}", format!("{name}{year}").trim_end_matches('.').trim())
        } else {
            let root = if sub { format!("{base}/{}", if show.sports { "Sports" } else { "Other" }) } else { base.clone() };
            format!("{root}/{name}")
        };
        format!("{folder}/{}.ts", valid(&recording_name(show)))
    }

    /// Jellyfin's `GetRecordingFolders`: (name, kind, folder) of each recordings library whose folder exists.
    fn folders(&self) -> Vec<(&'static str, &'static str, String)> {
        let base = self.base();
        let mut out = vec![("Recordings", "", base.clone())];
        out.extend(self.movies().filter(|p| *p != base).map(|p| ("Recorded Movies", "movies", p)));
        out.extend(self.series().filter(|p| *p != base).map(|p| ("Recorded Shows", "tvshows", p)));
        out.retain(|(_, _, p)| crate::models::disk_file("media", p).is_ok_and(|f| f.is_dir()));
        out
    }

    /// The libraries of the recordings folders, made when missing; folders no longer set leave the library they were added to.
    pub async fn ensure_libraries(&self) -> laravel::Result<Vec<Library>> {
        let folders = self.folders();
        let wanted: Vec<String> = folders.iter().map(|(_, _, p)| libraries::shown(p)).collect();
        let mut all = Library::query().get().await?;
        for gone in self.media_locations_created.iter().filter(|p| !wanted.contains(p)) {
            let Ok(gone) = libraries::relative(gone) else { continue };
            for library in all.iter_mut().filter(|l| l.paths.contains(&gone)) {
                let paths: Vec<String> = library.paths.iter().filter(|p| **p != gone).cloned().collect();
                update!(library { paths: db::Json(paths) }).await?;
            }
        }
        let mut out = Vec::new();
        for (name, kind, path) in folders {
            if let Some(found) = all.iter().find(|l| l.paths.contains(&path)) {
                out.push(found.clone());
                continue;
            }
            let library = match all.iter_mut().find(|l| l.name == name) {
                Some(library) => {
                    let paths = library.paths.iter().cloned().chain([path]).collect();
                    update!(library { paths: db::Json(paths) }).await?;
                    library.clone()
                }
                None => create!(Library { name: name.to_owned(), kind: kind.to_owned(), paths: db::Json(vec![path]), options: None }).await?,
            };
            out.push(library);
        }
        if wanted != self.media_locations_created {
            let mut stored = stored().await?;
            stored["MediaLocationsCreated"] = serde_json::to_value(&wanted)?;
            dashboard::save("livetv", &stored).await?;
        }
        Ok(out)
    }
}

// Value: the section as the dashboard stored it, to write back with one key changed.
async fn stored() -> laravel::Result<serde_json::Value> {
    let config = laravel::config();
    dashboard::section("livetv", &config.section::<Server>()).await
}

/// A dashboard folder (`/media/...`) on the media disk; the media root itself is refused.
fn on_disk(path: Option<&str>) -> Option<String> {
    path.and_then(|p| libraries::relative(p.trim()).ok()).filter(|p| !p.is_empty())
}

/// Jellyfin's `GetValidFilename`: the characters a file name cannot hold become spaces.
fn valid(name: &str) -> String {
    name.chars().map(|c| if c.is_control() || "\"<>|:*?\\/".contains(c) { ' ' } else { c }).collect::<String>().trim().to_owned()
}

/// Jellyfin's `RecordingHelper.GetRecordingName`; the original air date it may add comes only from Schedules Direct.
fn recording_name(show: &Show) -> String {
    let date = show.start.to_zoned_datetime(TimeZone::system()).strftime("%Y_%m_%d_%H_%M_%S").to_string();
    if show.series {
        let (mut name, hyphen) = match (show.season, show.episode) {
            (Some(s), Some(e)) => (format!("{} S{s:02}E{e:02}", show.name), false),
            _ => (format!("{} {date}", show.name), true),
        };
        if let Some(title) = show.episode_title.filter(|t| !t.trim().is_empty()) {
            let longer = format!("{name}{} {title}", if hyphen { " -" } else { "" });
            if longer.len() < 250 {
                name = longer;
            }
        }
        name
    } else if let (true, Some(year)) = (show.movie, show.year) {
        format!("{} ({year})", show.name)
    } else {
        format!("{} {date}", show.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(series: bool, movie: bool) -> Show<'static> {
        Show { name: "News: Night", episode_title: Some("Pilot"), season: Some(1), episode: Some(2), year: Some(2020), series, movie, kids: false, sports: false, start: Timestamp::UNIX_EPOCH }
    }

    #[test]
    fn paths_follow_jellyfin() {
        let mut options = Options::default();
        assert_eq!(options.recording_path(&show(true, false)), "recordings/News  Night/Season 1/News  Night S01E02 Pilot.ts");
        assert_eq!(options.recording_path(&show(false, true)), "recordings/News  Night (2020)/News  Night (2020).ts");
        options.enable_recording_subfolders = true;
        assert_eq!(options.recording_path(&show(false, true)), "recordings/Movies/News  Night (2020)/News  Night (2020).ts");
        options.series_recording_path = Some("/media/shows".to_owned());
        assert!(options.recording_path(&show(true, false)).starts_with("shows/News  Night/Season 1/"));
        let other = options.recording_path(&show(false, false));
        assert!(other.starts_with("recordings/Other/News  Night/News  Night 19") && other.ends_with(".ts"), "{other}");
        let mut no_episode = show(true, false);
        no_episode.episode = None;
        assert!(options.recording_path(&no_episode).ends_with(" - Pilot.ts"));
    }
}
