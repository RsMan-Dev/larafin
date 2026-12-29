//! Live TV timers, series timers and recordings: what the admin books, and what the recorder wrote.

use std::collections::HashMap;

use laravel::str::Uuid;
use serde::Serialize;

use crate::item_attributes::ticks_text;
use crate::live_tv::logo_tag;
use larafin_db::{Channel, Program, Recording, Timer};

/// What Jellyfin's `AddInfoToRecordingDto` adds to an item whose file a recording is still writing.
#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Live {
    #[serde(skip_serializing_if = "Option::is_none")]
    series_timer_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timer_id: Option<String>,
    start_date: String,
    end_date: String,
    status: String,
    is_repeat: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_title: Option<String>,
    is_movie: bool,
    is_series: bool,
    is_sports: bool,
    is_live: bool,
    is_news: bool,
    is_kids: bool,
    is_premiere: bool,
    /// Jellyfin divides the elapsed ticks by the end's in integers: always 0.
    completion_percentage: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_primary_image_tag: Option<String>,
}

/// The items among `items` whose file a recording is still writing, as `ItemView::live` keeps them.
pub(crate) async fn active(files: &[(Uuid, String)]) -> laravel::Result<HashMap<Uuid, Live>> {
    let mut live = HashMap::new();
    for recording in Recording::query().filter(Recording::status.eq("InProgress")).get().await? {
        if let Some((id, _)) = files.iter().find(|(_, path)| *path == recording.path) {
            live.insert(*id, shown(&recording).await?);
        }
    }
    Ok(live)
}

/// The recording's timer, programme and channel, as Jellyfin reads them from its active recording's timer.
pub(crate) async fn shown(recording: &Recording) -> laravel::Result<Live> {
    let timer = match recording.timer_id {
        Some(id) => Timer::find(id).await?,
        None => None,
    };
    let program = match timer.as_ref().and_then(|t| t.program_id) {
        Some(id) => Program::find(id).await?,
        None => None,
    };
    let channel = match recording.channel_id {
        Some(id) => Channel::find(id).await?,
        None => None,
    };
    let p = program.as_ref();
    let flag = |f: fn(&Program) -> bool| p.is_some_and(f);
    Ok(Live {
        series_timer_id: recording.series_timer_id.map(|id| id.simple().to_string()),
        timer_id: recording.timer_id.map(|id| id.simple().to_string()),
        start_date: ticks_text(timer.as_ref().map_or(&recording.start_date, |t| &t.start_date)),
        end_date: ticks_text(timer.as_ref().map_or(&recording.end_date, |t| &t.end_date)),
        status: recording.status.clone(),
        is_repeat: flag(|p| p.is_repeat),
        episode_title: recording.episode_title.clone(),
        is_movie: flag(|p| p.is_movie),
        is_series: p.map_or(recording.series_timer_id.is_some(), |p| p.is_series),
        is_sports: flag(|p| p.is_sports),
        is_live: flag(|p| p.is_live),
        is_news: flag(|p| p.is_news),
        is_kids: flag(|p| p.is_kids),
        is_premiere: flag(|p| p.is_premiere),
        completion_percentage: 0,
        channel_primary_image_tag: channel.as_ref().and_then(|c| c.logo.as_deref()).map(logo_tag),
        channel_name: channel.map(|c| c.name),
    })
}
