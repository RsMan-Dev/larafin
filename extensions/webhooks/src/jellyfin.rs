//! The body of the Jellyfin Webhook plugin's Generic destination with "Send All Properties", so that the tools
//! reading that plugin read larafin as Jellyfin. Pure: the API and the clock are read in `lib.rs`.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::EventKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `/System/Info/Public`; `url` is larafin's public address, set by the caller.
#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct ServerInfo {
    pub id: String,
    pub server_name: String,
    pub version: String,
    #[serde(skip)]
    pub url: String,
}

/// `/Users/{id}`.
#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct User {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct UserData {
    pub played: bool,
    pub play_count: i32,
    pub is_favorite: bool,
    pub likes: Option<bool>,
    pub rating: Option<f64>,
    pub playback_position_ticks: i64,
    pub last_played_date: Option<String>,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
}

/// An entry of `MediaStreams`.
#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct MediaStream {
    #[serde(rename = "Type")]
    pub kind: String,
    pub display_title: Option<String>,
    pub language: Option<String>,
    pub codec: Option<String>,
    pub profile: Option<String>,
    pub level: Option<i32>,
    pub height: Option<i32>,
    pub width: Option<i32>,
    pub aspect_ratio: Option<String>,
    pub is_interlaced: bool,
    pub real_frame_rate: Option<f64>,
    pub video_range: Option<String>,
    pub color_space: Option<String>,
    pub color_transfer: Option<String>,
    pub color_primaries: Option<String>,
    pub pixel_format: Option<String>,
    pub ref_frames: Option<i32>,
    pub channels: Option<i32>,
    pub bit_rate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_external: bool,
}

/// A library item, as `/Items/{id}` or `/Users/{id}/Items/{id}` gives it.
#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct ItemDto {
    pub id: String,
    pub name: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub overview: Option<String>,
    pub taglines: Option<Vec<String>>,
    pub genres: Option<Vec<String>>,
    pub provider_ids: Option<BTreeMap<String, String>>,
    pub run_time_ticks: Option<i64>,
    pub production_year: Option<i32>,
    pub premiere_date: Option<String>,
    pub air_time: Option<String>,
    pub album: Option<String>,
    pub artists: Option<Vec<String>>,
    pub aspect_ratio: Option<String>,
    pub series_name: Option<String>,
    pub series_id: Option<String>,
    pub season_id: Option<String>,
    pub index_number: Option<i32>,
    pub index_number_end: Option<i32>,
    pub parent_index_number: Option<i32>,
    pub user_data: Option<UserData>,
    pub media_streams: Option<Vec<MediaStream>>,
}

/// An entry of `/Sessions`.
#[derive(Clone, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct SessionInfo {
    pub id: String,
    pub user_id: String,
    pub device_id: String,
    pub device_name: String,
    pub client: String,
    pub last_activity_date: String,
    pub last_playback_check_in: String,
    pub remote_end_point: String,
    pub now_playing_item: Option<Reference>,
    pub play_state: Option<PlayState>,
}

#[derive(Clone, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Reference {
    pub id: String,
}

#[derive(Clone, Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct PlayState {
    pub is_paused: bool,
    pub play_method: Option<String>,
    pub media_source_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Payload {
    server_id: String,
    server_name: String,
    server_version: String,
    server_url: String,
    notification_type: &'static str,
    timestamp: String,
    utc_timestamp: String,
    name: String,
    overview: String,
    tagline: String,
    item_id: String,
    item_type: String,
    run_time_ticks: i64,
    run_time: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    premiere_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    genres: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aspect_ratio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    series_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    series_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    season_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    season_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    season_number00: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    season_number000: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_number: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_number00: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_number000: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_number_end: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_number_end00: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_number_end000: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    playback_position_ticks: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    playback_position: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    played_to_completion: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    likes: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rating: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    play_count: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    favorite: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    played: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    audio_stream_index: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle_stream_index: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_played_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    save_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notification_username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    air_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    series_premiere_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_paused: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_automated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    media_source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    play_method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    device_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    client: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    client_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_activity_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_playback_check_in: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote_end_point: Option<String>,
    #[serde(flatten)]
    providers: BTreeMap<String, String>,
    #[serde(flatten)]
    media: BTreeMap<String, Value>,
}

/// The plugin's `NotificationType` names; the other kinds are never sent by this destination.
fn notification(kind: &EventKind) -> &'static str {
    match kind {
        EventKind::PlaybackStart => "PlaybackStart",
        EventKind::PlaybackProgress => "PlaybackProgress",
        EventKind::PlaybackStop => "PlaybackStop",
        EventKind::UserDataSaved => "UserDataSaved",
        EventKind::ItemAdded => "ItemAdded",
        _ => "Generic",
    }
}

/// Guids as .NET writes them with the "N" format: 32 lowercase hex digits.
fn guid(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

/// The plugin escapes quotes before serialising, so they arrive with a backslash in front.
fn escaped(text: &str) -> String {
    text.replace('"', "\\\"")
}

/// `hh:mm:ss` from ticks; the hour wraps every day, as .NET's `hh\:mm\:ss` does.
fn clock(ticks: i64) -> String {
    let seconds = ticks / 10_000_000;
    format!("{:02}:{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60, seconds % 60)
}

/// `yyyy-MM-dd` from a library date, which carries the time too.
fn day(date: &str) -> String {
    date.chars().take(10).collect()
}

/// `+hh:mm` or `-hh:mm`; zero is `+00:00`, as .NET writes a local DateTime with no offset.
fn zone(offset: i32) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let minutes = offset.unsigned_abs() / 60;
    format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

/// `yyyy-MM-ddTHH:mm:ss.fffffff` of `now` shifted by `offset` seconds, from the Unix epoch (civil date from days, after Hinnant).
fn civil(now: SystemTime, offset: i32) -> String {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs() as i64 + i64::from(offset);
    let days = secs.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let rest = secs.rem_euclid(86_400);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:07}", rest / 3600, rest / 60 % 60, rest % 60, since.subsec_nanos() / 100)
}

fn set<T: Into<Value>>(out: &mut BTreeMap<String, Value>, prefix: &str, key: &str, value: Option<T>) {
    if let Some(value) = value {
        out.insert(format!("{prefix}{key}"), value.into());
    }
}

/// `Audio_n_`, `Video_n_` and `Subtitle_n_` keys, numbered per kind in the order the item lists the streams.
fn media_keys(streams: &[MediaStream]) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for stream in streams {
        let kind = match stream.kind.as_str() {
            kind @ ("Audio" | "Video" | "Subtitle") => kind,
            _ => continue,
        };
        let count = counts.entry(kind).or_insert(0);
        let prefix = format!("{kind}_{count}_");
        *count += 1;
        set(&mut out, &prefix, "Title", stream.display_title.clone());
        set(&mut out, &prefix, "Type", Some(kind));
        set(&mut out, &prefix, "Language", stream.language.clone());
        set(&mut out, &prefix, "Codec", stream.codec.clone());
        match kind {
            "Audio" => {
                set(&mut out, &prefix, "Channels", Some(stream.channels.unwrap_or(0)));
                set(&mut out, &prefix, "Bitrate", Some(stream.bit_rate.unwrap_or(0)));
                set(&mut out, &prefix, "SampleRate", Some(stream.sample_rate.unwrap_or(0)));
                set(&mut out, &prefix, "Default", Some(stream.is_default));
            }
            "Video" => {
                set(&mut out, &prefix, "Profile", stream.profile.clone());
                set(&mut out, &prefix, "Level", Some(stream.level.unwrap_or(0)));
                set(&mut out, &prefix, "Height", Some(stream.height.unwrap_or(0)));
                set(&mut out, &prefix, "Width", Some(stream.width.unwrap_or(0)));
                set(&mut out, &prefix, "AspectRatio", stream.aspect_ratio.clone());
                set(&mut out, &prefix, "Interlaced", Some(stream.is_interlaced));
                set(&mut out, &prefix, "FrameRate", Some(stream.real_frame_rate.unwrap_or(0.0)));
                set(&mut out, &prefix, "VideoRange", stream.video_range.clone());
                set(&mut out, &prefix, "ColorSpace", stream.color_space.clone());
                set(&mut out, &prefix, "ColorTransfer", stream.color_transfer.clone());
                set(&mut out, &prefix, "ColorPrimaries", stream.color_primaries.clone());
                set(&mut out, &prefix, "PixelFormat", stream.pixel_format.clone());
                set(&mut out, &prefix, "RefFrames", Some(stream.ref_frames.unwrap_or(0)));
            }
            _ => {
                set(&mut out, &prefix, "Default", Some(stream.is_default));
                set(&mut out, &prefix, "Forced", Some(stream.is_forced));
                set(&mut out, &prefix, "External", Some(stream.is_external));
            }
        }
    }
    out
}

/// The user's session playing the item, else the user's most recently active one.
pub fn session_of<'a>(sessions: &'a [SessionInfo], user: &str, item: &str) -> Option<&'a SessionInfo> {
    let mine: Vec<&SessionInfo> = sessions.iter().filter(|s| guid(&s.user_id) == guid(user)).collect();
    mine.iter()
        .copied()
        .find(|s| s.now_playing_item.as_ref().is_some_and(|p| guid(&p.id) == guid(item)))
        .or_else(|| mine.iter().copied().max_by(|a, b| a.last_activity_date.cmp(&b.last_activity_date)))
}

/// Playback kinds carry the position (ticks, 0 when unknown) and the user; `ItemAdded` carries neither.
/// What `body` reads besides the event kind and the item.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub user: Option<&'a User>,
    pub series: Option<&'a ItemDto>,
    pub session: Option<&'a SessionInfo>,
    pub position: Option<i64>,
    pub reason: Option<&'a str>,
    pub server: &'a ServerInfo,
    pub now: SystemTime,
    pub offset: i32,
}

pub fn body(kind: &EventKind, item: &ItemDto, ctx: Context<'_>) -> Payload {
    let Context { user, series, session, position, reason, server, now, offset } = ctx;
    let saved = matches!(kind, EventKind::UserDataSaved).then(|| item.user_data.clone().unwrap_or_default());
    let ticks = match kind {
        EventKind::ItemAdded => None,
        EventKind::UserDataSaved => saved.as_ref().map(|data| data.playback_position_ticks),
        _ => Some(position.unwrap_or(0)),
    };
    let play = session.and_then(|s| s.play_state.as_ref());
    let audio = item.kind == "Audio";
    let (season, episode, episode_end) = match item.kind.as_str() {
        "Season" => (item.index_number, None, None),
        "Episode" => (item.parent_index_number, item.index_number, item.index_number_end),
        _ => (None, None, None),
    };
    let run_time_ticks = item.run_time_ticks.unwrap_or(0);
    Payload {
        server_id: guid(&server.id),
        server_name: escaped(&server.server_name),
        server_version: server.version.clone(),
        server_url: server.url.clone(),
        notification_type: notification(kind),
        timestamp: format!("{}{}", civil(now, offset), zone(offset)),
        utc_timestamp: format!("{}Z", civil(now, 0)),
        name: escaped(&item.name),
        overview: escaped(item.overview.as_deref().unwrap_or_default()),
        tagline: escaped(item.taglines.as_ref().and_then(|tags| tags.first()).map(String::as_str).unwrap_or_default()),
        item_id: guid(&item.id),
        item_type: escaped(&item.kind),
        run_time_ticks,
        run_time: clock(run_time_ticks),
        year: series.unwrap_or(item).production_year,
        premiere_date: item.premiere_date.as_deref().map(day),
        series_premiere_date: series.and_then(|s| s.premiere_date.as_deref()).map(day),
        air_time: series.and_then(|s| s.air_time.clone()),
        genres: item.genres.as_ref().filter(|genres| !genres.is_empty()).map(|genres| genres.join(", ")),
        aspect_ratio: item.aspect_ratio.clone(),
        series_name: item.series_name.as_deref().map(escaped),
        series_id: item.series_id.as_deref().map(guid),
        season_id: item.season_id.as_deref().map(guid),
        season_number: season,
        season_number00: season.map(|n| format!("{n:02}")),
        season_number000: season.map(|n| format!("{n:03}")),
        episode_number: episode,
        episode_number00: episode.map(|n| format!("{n:02}")),
        episode_number000: episode.map(|n| format!("{n:03}")),
        episode_number_end: episode_end,
        episode_number_end00: episode_end.map(|n| format!("{n:02}")),
        episode_number_end000: episode_end.map(|n| format!("{n:03}")),
        playback_position_ticks: ticks,
        playback_position: ticks.map(clock),
        played_to_completion: matches!(kind, EventKind::PlaybackStop).then(|| item.user_data.as_ref().is_some_and(|data| data.played)),
        likes: saved.as_ref().map(|data| data.likes.unwrap_or(false)),
        rating: saved.as_ref().map(|data| data.rating.unwrap_or(0.0)),
        play_count: saved.as_ref().map(|data| data.play_count),
        favorite: saved.as_ref().map(|data| data.is_favorite),
        played: saved.as_ref().map(|data| data.played),
        audio_stream_index: saved.as_ref().map(|data| data.audio_stream_index.unwrap_or(-1)),
        subtitle_stream_index: saved.as_ref().map(|data| data.subtitle_stream_index.unwrap_or(-1)),
        last_played_date: saved.as_ref().and_then(|data| data.last_played_date.clone()),
        save_reason: saved.as_ref().and(reason).map(str::to_owned),
        user_id: user.map(|user| guid(&user.id)),
        notification_username: user.map(|user| user.name.clone()),
        album: item.album.clone().filter(|name| audio && !name.is_empty()),
        artist: item.artists.as_ref().filter(|_| matches!(item.kind.as_str(), "Audio" | "MusicAlbum")).and_then(|artists| artists.first().cloned()),
        is_paused: play.map(|p| p.is_paused),
        is_automated: matches!(kind, EventKind::PlaybackStart | EventKind::PlaybackProgress | EventKind::PlaybackStop).then_some(false),
        media_source_id: play.and_then(|p| p.media_source_id.clone()),
        play_method: play.and_then(|p| p.play_method.clone()),
        id: session.map(|s| s.id.clone()).filter(|id| !id.is_empty()),
        device_id: session.map(|s| s.device_id.clone()).filter(|id| !id.is_empty()),
        device_name: session.map(|s| escaped(&s.device_name)),
        client: session.map(|s| escaped(&s.client)),
        client_name: session.map(|s| s.client.clone()),
        last_activity_date: session.map(|s| s.last_activity_date.clone()),
        last_playback_check_in: session.map(|s| s.last_playback_check_in.clone()),
        remote_end_point: session.map(|s| s.remote_end_point.clone()).filter(|end| !end.is_empty()),
        providers: item.provider_ids.iter().flatten().map(|(name, id)| (format!("Provider_{}", name.to_lowercase()), id.clone())).collect(),
        media: media_keys(item.media_streams.as_deref().unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::time::Duration;

    fn server() -> ServerInfo {
        ServerInfo { id: "6e0c8ab2f1b04d5c9a3e7d1f2b4c5a60".into(), server_name: "Larafin".into(), version: "10.11.3".into(), url: "http://larafin".into() }
    }

    fn user() -> User {
        User { id: "0f1e2d3c4b5a69788796a5b4c3d2e1f0".into(), name: "alice".into() }
    }

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(951_868_800 + 3661)
    }

    fn item(value: Value) -> ItemDto {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn timestamp_is_local_with_the_host_offset() {
        let movie = item(json!({"Id": "b4c5d6e7f8091a2b3c4d5e6f70819203", "Name": "Inception", "Type": "Movie"}));
        let at = |offset| {
            let context = Context { user: None, series: None, session: None, position: None, reason: None, server: &server(), now: now(), offset };
            serde_json::to_value(body(&EventKind::ItemAdded, &movie, context)).unwrap()
        };
        let east = at(3600);
        assert_eq!(east["UtcTimestamp"], "2000-03-01T01:01:01.0000000Z");
        assert_eq!(east["Timestamp"], "2000-03-01T02:01:01.0000000+01:00");
        let west = at(-18000);
        assert_eq!(west["Timestamp"], "2000-02-29T20:01:01.0000000-05:00");
        assert_eq!(at(0)["Timestamp"], "2000-03-01T01:01:01.0000000+00:00");
    }

    #[test]
    fn user_data_saved_carries_the_user_data_and_no_session() {
        let movie = item(json!({
            "Id": "b4c5d6e7-f809-1a2b-3c4d-5e6f70819203", "Name": "Inception", "Type": "Movie", "ProductionYear": 2010,
            "UserData": {"Played": true, "PlayCount": 3, "IsFavorite": true, "PlaybackPositionTicks": 0, "LastPlayedDate": "2000-03-01T01:00:00.0000000Z",
                         "Likes": true, "Rating": 8.5, "AudioStreamIndex": 1}
        }));
        let context = Context { user: Some(&user()), series: None, session: None, position: None, reason: Some("TogglePlayed"), server: &server(), now: now(), offset: 0 };
        let value = serde_json::to_value(body(&EventKind::UserDataSaved, &movie, context)).unwrap();
        assert_eq!(value["NotificationType"], "UserDataSaved");
        assert_eq!(value["SaveReason"], "TogglePlayed");
        assert_eq!(value["Played"], true);
        assert_eq!(value["PlayCount"], 3);
        assert_eq!(value["Favorite"], true);
        assert_eq!(value["Likes"], true);
        assert_eq!(value["Rating"], 8.5);
        assert_eq!(value["PlaybackPositionTicks"], 0);
        assert_eq!(value["PlaybackPosition"], "00:00:00");
        assert_eq!(value["AudioStreamIndex"], 1);
        assert_eq!(value["SubtitleStreamIndex"], -1);
        assert_eq!(value["LastPlayedDate"], "2000-03-01T01:00:00.0000000Z");
        assert_eq!(value["UserId"], "0f1e2d3c4b5a69788796a5b4c3d2e1f0");
        assert_eq!(value["NotificationUsername"], "alice");
        assert!(value.get("DeviceName").is_none() && value.get("IsAutomated").is_none() && value.get("PlayedToCompletion").is_none());
    }

    #[test]
    fn episode_progress_keys_and_types() {
        let episode = item(json!({
            "Id": "a3f1c2d4e5b6478990abcdef01234567", "Name": "Pilot", "Type": "Episode", "Overview": "Un professeur de chimie...",
            "Taglines": [], "RunTimeTicks": 29400000000i64, "PremiereDate": "2008-01-20T00:00:00.0000000Z", "AspectRatio": "16:9",
            "SeriesName": "Breaking Bad", "SeriesId": "11112222333344445555666677778888", "SeasonId": "99990000aaaabbbbccccddddeeeeffff",
            "ParentIndexNumber": 1, "IndexNumber": 1, "IndexNumberEnd": 2, "ProviderIds": {"Tmdb": "62085", "Imdb": "tt0959621", "Tvdb": "349232"},
            "UserData": {"Played": false}
        }));
        let value = serde_json::to_value(body(&EventKind::PlaybackProgress, &episode, Context { user: Some(&user()), series: None, session: None, position: Some(12000000000), server: &server(), now: now(), offset: 0, reason: None })).unwrap();

        let mut keys: Vec<&str> = value.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort();
        let mut expected = [
            "Name", "Overview", "Tagline", "ServerId", "ServerName", "ServerVersion", "ServerUrl", "NotificationType", "Timestamp", "UtcTimestamp",
            "ItemId", "ItemType", "RunTimeTicks", "RunTime", "PremiereDate", "AspectRatio", "SeriesName", "SeriesId", "SeasonId", "SeasonNumber",
            "SeasonNumber00", "SeasonNumber000", "EpisodeNumber", "EpisodeNumber00", "EpisodeNumber000", "EpisodeNumberEnd", "EpisodeNumberEnd00",
            "EpisodeNumberEnd000", "Provider_tmdb", "Provider_imdb", "Provider_tvdb", "PlaybackPositionTicks", "PlaybackPosition", "IsAutomated", "UserId",
            "NotificationUsername",
        ];
        expected.sort();
        assert_eq!(keys, expected);
        assert!(keys.iter().all(|key| !key.starts_with("SeriesProvider_")));

        assert_eq!(value["NotificationType"], "PlaybackProgress");
        assert_eq!(value["UtcTimestamp"], "2000-03-01T01:01:01.0000000Z");
        assert_eq!(value["ItemType"], "Episode");
        assert_eq!(value["SeriesName"], "Breaking Bad");
        assert_eq!(value["SeasonNumber"], 1);
        assert_eq!(value["EpisodeNumber"], 1);
        assert_eq!(value["EpisodeNumber00"], "01");
        assert_eq!(value["EpisodeNumberEnd"], 2);
        assert_eq!(value["EpisodeNumberEnd00"], "02");
        assert_eq!(value["AspectRatio"], "16:9");
        assert_eq!(value["Provider_tmdb"], "62085");
        assert_eq!(value["ServerId"], "6e0c8ab2f1b04d5c9a3e7d1f2b4c5a60");
        assert_eq!(value["PlaybackPositionTicks"], 12000000000i64);
        assert_eq!(value["PlaybackPosition"], "00:20:00");
        assert_eq!(value["RunTimeTicks"], 29400000000i64);
        assert_eq!(value["RunTime"], "00:49:00");
        assert_eq!(value["UserId"], "0f1e2d3c4b5a69788796a5b4c3d2e1f0");
        assert_eq!(value["NotificationUsername"], "alice");
    }

    #[test]
    fn movie_stop_completed() {
        let movie = item(json!({
            "Id": "b4c5d6e7-f809-1a2b-3c4d-5e6f70819203", "Name": "Inception", "Type": "Movie", "Taglines": ["Your mind is the scene of the crime."],
            "RunTimeTicks": 88800000000i64, "ProductionYear": 2010, "PremiereDate": "2010-07-16T00:00:00.0000000Z",
            "Genres": ["Action", "Science Fiction"], "ProviderIds": {"Tmdb": "27205", "Imdb": "tt1375666"}, "UserData": {"Played": true}
        }));
        let value = serde_json::to_value(body(&EventKind::PlaybackStop, &movie, Context { user: Some(&user()), series: None, session: None, position: Some(87000000000), server: &server(), now: now(), offset: 0, reason: None })).unwrap();
        assert_eq!(value["NotificationType"], "PlaybackStop");
        assert_eq!(value["ItemId"], "b4c5d6e7f8091a2b3c4d5e6f70819203");
        assert_eq!(value["PlayedToCompletion"], true);
        assert_eq!(value["PlaybackPosition"], "02:25:00");
        assert_eq!(value["RunTime"], "02:28:00");
        assert_eq!(value["Year"], 2010);
        assert_eq!(value["Genres"], "Action, Science Fiction");
        assert_eq!(value["Provider_imdb"], "tt1375666");
        assert!(value.get("SeriesName").is_none());
    }

    #[test]
    fn media_streams_are_numbered_per_kind() {
        let movie = item(json!({
            "Id": "b4c5d6e7f8091a2b3c4d5e6f70819203", "Name": "Heat", "Type": "Movie", "MediaStreams": [
                {"Type": "Video", "DisplayTitle": "1080p H264 SDR", "Codec": "h264", "Profile": "High", "Level": 41, "Height": 1080, "Width": 1920,
                 "AspectRatio": "16:9", "IsInterlaced": false, "RealFrameRate": 23.976025, "VideoRange": "SDR", "ColorSpace": "bt709",
                 "ColorTransfer": "bt709", "ColorPrimaries": "bt709", "PixelFormat": "yuv420p", "RefFrames": 1},
                {"Type": "Audio", "DisplayTitle": "English - AAC - Stereo", "Language": "eng", "Codec": "aac", "Channels": 2, "BitRate": 192000,
                 "SampleRate": 48000, "IsDefault": true},
                {"Type": "Subtitle", "DisplayTitle": "French", "Language": "fre", "Codec": "srt", "IsForced": false, "IsExternal": true}
            ]
        }));
        let value = serde_json::to_value(body(&EventKind::PlaybackStart, &movie, Context { user: Some(&user()), series: None, session: None, position: Some(0), server: &server(), now: now(), offset: 0, reason: None })).unwrap();
        assert_eq!(value["Video_0_Title"], "1080p H264 SDR");
        assert_eq!(value["Video_0_Type"], "Video");
        assert_eq!(value["Video_0_Level"], 41);
        assert_eq!(value["Video_0_FrameRate"], 23.976025);
        assert_eq!(value["Video_0_Interlaced"], false);
        assert_eq!(value["Audio_0_Title"], "English - AAC - Stereo");
        assert_eq!(value["Audio_0_Type"], "Audio");
        assert_eq!(value["Audio_0_Channels"], 2);
        assert_eq!(value["Audio_0_Bitrate"], 192000);
        assert_eq!(value["Audio_0_Default"], true);
        assert_eq!(value["Subtitle_0_External"], true);
        assert!(value.get("Audio_1_Title").is_none());
    }

    #[test]
    fn quotes_are_escaped_and_item_added_has_no_user() {
        let movie = item(json!({"Id": "b4c5d6e7f8091a2b3c4d5e6f70819203", "Name": "The \"Thing\"", "Type": "Movie"}));
        let value = serde_json::to_value(body(&EventKind::ItemAdded, &movie, Context { user: None, series: None, session: None, position: None, server: &server(), now: now(), offset: 0, reason: None })).unwrap();
        assert_eq!(value["NotificationType"], "ItemAdded");
        assert_eq!(value["Name"], "The \\\"Thing\\\"");
        assert!(value.get("UserId").is_none() && value.get("PlaybackPositionTicks").is_none() && value.get("PlayedToCompletion").is_none());
    }

    fn sessions() -> Vec<SessionInfo> {
        serde_json::from_value(json!([
            {"Id": "sess-1", "UserId": "0f1e2d3c4b5a69788796a5b4c3d2e1f0", "DeviceId": "dev-1", "DeviceName": "Phone", "Client": "Jellyfin Android",
             "LastActivityDate": "2000-03-01T01:00:00.0000000Z", "LastPlaybackCheckIn": "2000-03-01T01:00:00.0000000Z", "RemoteEndPoint": "192.168.1.7",
             "PlayState": {"IsPaused": false, "PlayMethod": "Transcode", "MediaSourceId": "ms-1"}},
            {"Id": "sess-2", "UserId": "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0", "DeviceId": "dev-2", "DeviceName": "Living room", "Client": "Jellyfin Web",
             "LastActivityDate": "2000-03-01T00:30:00.0000000Z", "LastPlaybackCheckIn": "2000-03-01T00:30:00.0000000Z", "RemoteEndPoint": "192.168.1.5",
             "NowPlayingItem": {"Id": "a3f1c2d4-e5b6-4789-90ab-cdef01234567"},
             "PlayState": {"IsPaused": true, "PlayMethod": "DirectPlay", "MediaSourceId": "a3f1c2d4e5b6478990abcdef01234567"}},
            {"Id": "sess-3", "UserId": "1b2c3d4e5f60718293a4b5c6d7e8f901", "DeviceId": "dev-3", "DeviceName": "Tablet", "Client": "Jellyfin Web",
             "LastActivityDate": "2000-03-01T02:00:00.0000000Z", "LastPlaybackCheckIn": "2000-03-01T02:00:00.0000000Z", "RemoteEndPoint": "192.168.1.9",
             "NowPlayingItem": {"Id": "a3f1c2d4e5b6478990abcdef01234567"}, "PlayState": {"IsPaused": false, "PlayMethod": "DirectPlay"}}
        ]))
        .unwrap()
    }

    #[test]
    fn session_playing_the_item_fills_the_session_keys() {
        let episode = item(json!({"Id": "a3f1c2d4e5b6478990abcdef01234567", "Name": "Pilot", "Type": "Episode"}));
        let sessions = sessions();
        let session = session_of(&sessions, "0f1e2d3c4b5a69788796a5b4c3d2e1f0", "a3f1c2d4e5b6478990abcdef01234567");
        let value = serde_json::to_value(body(&EventKind::PlaybackProgress, &episode, Context { user: Some(&user()), series: None, session, position: Some(12000000000), server: &server(), now: now(), offset: 0, reason: None })).unwrap();
        assert_eq!(value["Id"], "sess-2");
        assert_eq!(value["DeviceName"], "Living room");
        assert_eq!(value["DeviceId"], "dev-2");
        assert_eq!(value["Client"], "Jellyfin Web");
        assert_eq!(value["ClientName"], "Jellyfin Web");
        assert_eq!(value["PlayMethod"], "DirectPlay");
        assert_eq!(value["IsPaused"], true);
        assert_eq!(value["IsAutomated"], false);
        assert_eq!(value["MediaSourceId"], "a3f1c2d4e5b6478990abcdef01234567");
        assert_eq!(value["LastActivityDate"], "2000-03-01T00:30:00.0000000Z");
        assert_eq!(value["RemoteEndPoint"], "192.168.1.5");
    }

    #[test]
    fn stop_without_now_playing_takes_the_users_latest_session() {
        let movie = item(json!({"Id": "b4c5d6e7f8091a2b3c4d5e6f70819203", "Name": "Inception", "Type": "Movie"}));
        let sessions = sessions();
        let session = session_of(&sessions, "0f1e2d3c4b5a69788796a5b4c3d2e1f0", "b4c5d6e7f8091a2b3c4d5e6f70819203");
        let value = serde_json::to_value(body(&EventKind::PlaybackStop, &movie, Context { user: Some(&user()), series: None, session, position: Some(0), server: &server(), now: now(), offset: 0, reason: None })).unwrap();
        assert_eq!(value["Id"], "sess-1");
        assert_eq!(value["DeviceName"], "Phone");
        assert_eq!(value["PlayMethod"], "Transcode");
        assert_eq!(value["IsPaused"], false);
    }

    #[test]
    fn episode_takes_the_series_premiere_and_air_time() {
        let episode = item(json!({"Id": "a3f1c2d4e5b6478990abcdef01234567", "Name": "Pilot", "Type": "Episode", "SeriesId": "11112222333344445555666677778888", "ParentIndexNumber": 1, "IndexNumber": 1}));
        let series = item(json!({"Id": "11112222333344445555666677778888", "Name": "Breaking Bad", "Type": "Series", "PremiereDate": "2008-01-20T00:00:00.0000000Z", "AirTime": "21:00", "ProductionYear": 2008}));
        let value = serde_json::to_value(body(&EventKind::ItemAdded, &episode, Context { user: None, series: Some(&series), session: None, position: None, server: &server(), now: now(), offset: 0, reason: None })).unwrap();
        assert_eq!(value["SeriesPremiereDate"], "2008-01-20");
        assert_eq!(value["AirTime"], "21:00");
        assert_eq!(value["Year"], 2008);
    }

    #[test]
    fn season_takes_the_series_year() {
        let season = item(json!({"Id": "d1e2f3a4b5c6478990abcdef01234567", "Name": "Season 1", "Type": "Season", "SeriesId": "11112222333344445555666677778888", "ProductionYear": 1999}));
        let series = item(json!({"Id": "11112222333344445555666677778888", "Name": "Breaking Bad", "Type": "Series", "ProductionYear": 2008}));
        let value = serde_json::to_value(body(&EventKind::ItemAdded, &season, Context { user: None, series: Some(&series), session: None, position: None, server: &server(), now: now(), offset: 0, reason: None })).unwrap();
        assert_eq!(value["Year"], 2008);
    }

    #[test]
    fn audio_carries_album_and_artist() {
        let track = item(json!({"Id": "c1d2e3f4a5b6478990abcdef01234567", "Name": "Track", "Type": "Audio", "Album": "Demo Tape", "Artists": ["The Testers"], "AlbumArtist": "The Testers"}));
        let value = serde_json::to_value(body(&EventKind::PlaybackStart, &track, Context { user: Some(&user()), series: None, session: None, position: Some(0), server: &server(), now: now(), offset: 0, reason: None })).unwrap();
        assert_eq!(value["Album"], "Demo Tape");
        assert_eq!(value["Artist"], "The Testers");
    }
}
