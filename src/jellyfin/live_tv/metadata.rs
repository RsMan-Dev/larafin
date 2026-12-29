//! Jellyfin's `RecordingsMetadataManager`: the NFO files and the guide image written beside a recording when it starts.

use laravel::http::client;
use laravel::time::tz::TimeZone;

use crate::jellyfin::live_tv::options::Show;
use crate::models::{Image, Program, disk_file};
use larafin_xml::escape;

/// What the guide says of the recorded programme; a timer without one has only its name.
pub struct Facts<'a> {
    pub show: &'a Show<'a>,
    pub program: Option<&'a Program>,
}

impl Facts<'_> {
    /// The programme's genres with those of its flags, as `SaveRecordingMetadata` adds them.
    fn genres(&self) -> Vec<String> {
        let p = self.program;
        let mut genres: Vec<String> = p.map(|p| p.categories.0.clone()).unwrap_or_default();
        let flags = [(self.show.sports, &["Sports"][..]), (self.show.kids, &["Kids", "Children"][..]), (p.is_some_and(|p| p.is_news), &["News"][..])];
        for name in flags.iter().filter(|(on, _)| *on).flat_map(|(_, names)| names.iter()) {
            if !genres.iter().any(|g| g.eq_ignore_ascii_case(name)) {
                genres.push((*name).to_owned());
            }
        }
        genres
    }

    /// `SaveVideoNfoAsync`: `<episodedetails>` for a series, `<movie>` otherwise; `lock` adds `<lockdata>`.
    fn video_nfo(&self, lock: bool) -> String {
        let (show, p) = (self.show, self.program);
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n");
        let root = if show.series { "episodedetails" } else { "movie" };
        out.push_str(&format!("<{root}>\n"));
        if show.series {
            element(&mut out, "title", show.episode_title.filter(|t| !t.trim().is_empty()));
            // No guide we read gives an original air date: a first airing is dated today, a repeat not at all.
            let today = laravel::now().timestamp().to_zoned_datetime(TimeZone::system()).strftime("%Y-%m-%d").to_string();
            element(&mut out, "aired", (!p.is_some_and(|p| p.is_repeat)).then_some(today.as_str()));
            element(&mut out, "episode", show.episode.map(|n| n.to_string()).as_deref());
            element(&mut out, "season", show.season.map(|n| n.to_string()).as_deref());
        } else {
            element(&mut out, "title", Some(show.name).filter(|t| !t.trim().is_empty()));
        }
        let added = laravel::now().timestamp().to_zoned_datetime(TimeZone::UTC).strftime("%Y-%m-%d %H:%M:%S").to_string();
        element(&mut out, "dateadded", Some(&added));
        element(&mut out, "year", show.year.map(|y| y.to_string()).as_deref());
        let plot = strip_html(p.and_then(|p| p.overview.as_deref()).unwrap_or_default()).replace("&quot;", "'");
        element(&mut out, "plot", Some(&plot));
        for genre in self.genres() {
            element(&mut out, "genre", Some(&genre));
        }
        if lock {
            element(&mut out, "lockdata", Some("true"));
        }
        out.push_str(&format!("</{root}>\n"));
        out
    }

    /// `SaveSeriesNfoAsync`: the series' title and genres.
    fn series_nfo(&self) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n<tvshow>\n");
        element(&mut out, "title", Some(self.show.name).filter(|t| !t.trim().is_empty()));
        for genre in self.program.map(|p| p.categories.0.clone()).unwrap_or_default() {
            element(&mut out, "genre", Some(&genre));
        }
        out.push_str("</tvshow>\n");
        out
    }
}

fn element(out: &mut String, name: &str, value: Option<&str>) {
    if let Some(value) = value {
        out.push_str(&format!("  <{name}>{}</{name}>\n", escape(value)));
    }
}

fn strip_html(text: &str) -> String {
    let mut tag = false;
    text.chars().filter(|&c| {
        let keep = !tag && c != '<';
        tag = (tag || c == '<') && c != '>';
        keep
    }).collect()
}

/// Writes the NFO files of a recording at `path` (relative to the media disk) that do not exist yet; returns every
/// NFO of it on disk, for the scan to read. A series NFO goes in `series_root`.
pub async fn save_nfo(facts: &Facts<'_>, path: &str, series_root: Option<&str>) -> laravel::Result<Vec<String>> {
    let show = facts.show;
    let video = format!("{}.nfo", path.rsplit_once('.').map_or(path, |(stem, _)| stem));
    let mut files = vec![(video, facts.video_nfo(!show.series && (!show.movie || show.sports || facts.program.is_some_and(|p| p.is_news))))];
    if let Some(root) = series_root.filter(|_| show.series) {
        files.push((format!("{root}/tvshow.nfo"), facts.series_nfo()));
    }
    for (file, text) in &files {
        let on_disk = disk_file("media", file)?;
        if !tokio::fs::try_exists(&on_disk).await? {
            tokio::fs::write(on_disk, text).await?;
        }
    }
    Ok(files.into_iter().map(|(file, _)| file).collect())
}

/// `SaveRecordingImages`: the guide image of the programme copied beside the recording, `poster` for a film and
/// `{name}-thumb` for an episode; it is the item's Primary image. None when the guide has none or it cannot be read.
pub async fn save_image(facts: &Facts<'_>, path: &str) -> Option<Image> {
    let url = facts.program?.image_url.as_deref()?;
    let bytes = if url.starts_with("http://") || url.starts_with("https://") {
        let response = client::get(url).await.ok().filter(|r| r.successful())?;
        response.bytes().to_vec()
    } else {
        tokio::fs::read(disk_file(crate::jellyfin::api::images::guide_disk(url), url.trim_start_matches('/')).ok()?).await.ok()?
    };
    let format = image::guess_format(&bytes).ok()?;
    let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format).into_dimensions().ok()?;
    let (dir, file) = path.rsplit_once('/')?;
    let name = if facts.show.series { format!("{}-thumb", file.rsplit_once('.').map_or(file, |(stem, _)| stem)) } else { "poster".to_owned() };
    let saved = format!("{dir}/{name}.{}", format.extensions_str()[0]);
    tokio::fs::write(disk_file("media", &saved).ok()?, bytes).await.ok()?;
    let modified = laravel::now().timestamp().as_second();
    let mut image = Image { kind: "Primary".into(), disk: "media".into(), path: saved, blurhash: None, width: Some(width.into()), height: Some(height.into()), modified: Some(modified), tag: None, extracted: false };
    image.stamp();
    Some(image)
}

