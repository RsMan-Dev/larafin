use laravel::event::listener;
use laravel::model::{Created, Deleted, Updated, create, model, update};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Item, SeriesProgress};

#[model(table = "user_item")]
pub struct UserItem {
    pub id: i64,
    pub user_id: Uuid,
    pub item_id: Uuid,
    #[default]
    pub played: bool,
    #[default]
    pub play_count: i32,
    #[default]
    pub position_ms: i64,
    #[default]
    pub is_favorite: bool,
    pub last_played_at: Option<Timestamp>,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    pub likes: Option<bool>,
    pub rating: Option<f64>,
    pub data_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// One playback report: the position, when known, and the chosen tracks.
#[derive(Default)]
pub struct Playback {
    pub position_ms: Option<i64>,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    pub event: Event,
    pub resume: Resume,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Event {
    Start,
    #[default]
    Progress,
    Stop,
}

/// The server's resume thresholds (`MinResumePct`, `MaxResumePct`, `MinResumeDurationSeconds`, `MinAudiobookResume`, `MaxAudiobookResume`).
#[derive(Clone, Copy)]
pub struct Resume {
    pub min_pct: i64,
    pub max_pct: i64,
    pub min_duration_seconds: i64,
    pub min_audiobook_minutes: i64,
    pub max_audiobook_minutes: i64,
}

impl Default for Resume {
    fn default() -> Self {
        Self { min_pct: 5, max_pct: 90, min_duration_seconds: 300, min_audiobook_minutes: 5, max_audiobook_minutes: 5 }
    }
}

/// Jellyfin's `UserDataManager.UpdatePlayState`: the position kept, and whether the item was played to completion.
fn play_state(kind: &str, position: i64, runtime: i64, resume: &Resume) -> (i64, bool) {
    match kind {
        // A book has no runtime: its position is a page or a fraction, never a completion.
        "Book" => (position, false),
        _ if runtime <= 0 => (0, true),
        _ if position <= 0 => (position, false),
        "AudioBook" if position < resume.min_audiobook_minutes * 60_000 => (0, false),
        "AudioBook" if runtime - position < resume.max_audiobook_minutes * 60_000 || position >= runtime => (0, true),
        "AudioBook" => (position, false),
        _ if position * 100 < resume.min_pct * runtime => (0, false),
        _ if position * 100 > resume.max_pct * runtime || position >= runtime - 1000 => (0, true),
        _ if runtime < resume.min_duration_seconds * 1000 => (0, true),
        _ => (position, false),
    }
}

impl UserItem {
    /// The flags the search document reads: played, favorite, and resumable.
    fn flags(played: bool, favorite: bool, position_ms: i64) -> (bool, bool, bool) {
        (played, favorite, position_ms > 0)
    }

    /// Stores a report on the user's row for the item, creating it on first report, as Jellyfin's `SessionManager`:
    /// a start counts a play, a position goes through the resume thresholds, a stop without one counts as played.
    pub async fn record(user_id: Uuid, item: &crate::models::Item, report: Playback) -> laravel::Result<UserItem> {
        // two reports at once (start and progress) race to create the row: first_or_create takes the winner's
        let mut row = UserItem::first_or_create(UserItem::user_id.eq(user_id) & UserItem::item_id.eq(item.id), create!(UserItem { user_id: user_id, item_id: item.id, .. })).await?;
        let kind = item.kind.as_str();
        let extra = matches!(item.extra_type.as_deref(), Some("Trailer" | "Sample" | "ThemeVideo"));
        let resumable = !extra && matches!(kind, "Movie" | "Episode" | "Video" | "MusicVideo" | "Trailer" | "AudioBook" | "Book");
        let has_played_status = !matches!(kind, "Photo" | "TvChannel" | "Program");
        let (mut position_ms, mut played, mut play_count) = (row.position_ms, row.played, row.play_count);
        // SessionManager: a start, or a report that completes the item or leaves a position, moves the item's last play date.
        let mut moves_last_played = false;
        match (report.event, report.position_ms) {
            (Event::Start, _) => {
                play_count += 1;
                moves_last_played = !row.played || !resumable;
                played |= has_played_status && !resumable;
            }
            (_, Some(position)) => {
                let (kept, completed) = play_state(kind, position, item.runtime_seconds.unwrap_or(0) as i64 * 1000, &report.resume);
                (position_ms, played) = (kept, played || completed);
                moves_last_played = completed;
            }
            (Event::Stop, None) => {
                (play_count, played, position_ms) = (play_count + 1, true, 0);
                moves_last_played = true;
            }
            (Event::Progress, None) => {}
        }
        if !has_played_status {
            played = false;
        }
        if !resumable {
            position_ms = 0;
        }
        if report.position_ms.is_some() {
            moves_last_played |= position_ms > 0;
        }
        let (mut audio, mut subtitle) = (row.audio_stream_index, row.subtitle_stream_index);
        if report.event == Event::Progress {
            // SessionManager.UpdatePlaybackSettings: only progress reports touch the tracks; a kind the user does not remember is cleared,
            // and reporting one that is not remembered clears both (ResetPlaybackStreamSelections).
            let config = crate::models::User::find(user_id).await?.and_then(|u| u.configuration).map(|c| c.value().clone()).unwrap_or_default();
            audio = if config.remember_audio_selections { report.audio_stream_index.or(audio) } else { None };
            subtitle = if config.remember_subtitle_selections { report.subtitle_stream_index.or(subtitle) } else { None };
            if (!config.remember_audio_selections && report.audio_stream_index.is_some()) || (!config.remember_subtitle_selections && report.subtitle_stream_index.is_some()) {
                (audio, subtitle) = (None, None);
            }
        }
        update!(row { position_ms: position_ms, played: played, play_count: play_count, audio_stream_index: audio, subtitle_stream_index: subtitle }).await?;
        if moves_last_played {
            update!(row { last_played_at: laravel::now() }).await?;
        }
        if let ("Episode", Some(series)) = (item.kind.as_str(), item.series_id) {
            SeriesProgress::sync(user_id, series).await?;
        }
        Ok(row)
    }
}

/// The item's search document lists its played, favorite and resumable users: a row that changes one of them reindexes it.
#[listener]
pub async fn reindex_updated_user_item(event: laravel::event::Event<Updated<UserItem>>) -> laravel::Result<()> {
    let row = &event.model;
    let before = UserItem::flags(*event.changes.old(UserItem::played), *event.changes.old(UserItem::is_favorite), *event.changes.old(UserItem::position_ms));
    if before != UserItem::flags(row.played, row.is_favorite, row.position_ms) {
        Item::reindex_after_commit(vec![row.item_id]).await?;
    }
    Ok(())
}

#[listener]
pub async fn reindex_created_user_item(event: laravel::event::Event<Created<UserItem>>) -> laravel::Result<()> {
    let row = &event.model;
    if UserItem::flags(row.played, row.is_favorite, row.position_ms) != (false, false, false) {
        Item::reindex_after_commit(vec![row.item_id]).await?;
    }
    Ok(())
}

#[listener]
pub async fn reindex_deleted_user_item(event: laravel::event::Event<Deleted<UserItem>>) -> laravel::Result<()> {
    let row = &event.model;
    if UserItem::flags(row.played, row.is_favorite, row.position_ms) != (false, false, false) {
        Item::reindex_after_commit(vec![row.item_id]).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Resume, play_state};

    #[test]
    fn book_keeps_its_position_without_runtime() {
        assert_eq!(play_state("Book", 417, 0, &Resume::default()), (417, false));
    }
}
