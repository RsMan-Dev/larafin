//! The subtitles of a video: a text track converted by ffmpeg and cut to the start asked, as Jellyfin's routes answer.

use laravel::config::Section;
use laravel::prelude::*;
use serde::Serialize;

use larafin_media_answers::media;
use larafin_db::User;
use larafin_json::Json;
use larafin_openapi::UseApi;
use larafin_settings::Transcoding;
use larafin_subtitles::{TrackEvent, cut_events, cut_text, track_events, vtt_time_map};

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct TrackEvents {
    track_events: Vec<TrackEvent>,
}

/// The query of a subtitle stream, as Jellyfin's `GetSubtitle` reads it.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleCut {
    end_position_ticks: Option<i64>,
    #[serde(default)]
    copy_timestamps: bool,
    #[serde(default)]
    add_vtt_time_map: bool,
    vtt_timestamp_map_mpegts: Option<i64>,
}

/// `GET /videos/{id}/{source}/subtitles/{index}/stream.{format}`: a text track converted by ffmpeg.
pub async fn subtitles(Authenticated(user): Authenticated<User>, Params((id, _, index, file)): Params<(String, String, u32, String)>, Query(cut): Query<SubtitleCut>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Text>> {
    track(user, id, index, file, 0, cut, transcoding).await
}

/// The same route with the start position in ticks: the cues are cut to it as Jellyfin's `FilterEvents` does.
pub async fn subtitles_from(Authenticated(user): Authenticated<User>, Params((id, _, index, start, file)): Params<(String, String, u32, i64, String)>, Query(cut): Query<SubtitleCut>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Text>> {
    track(user, id, index, file, start, cut, transcoding).await
}

async fn track(user: User, id: String, index: u32, file: String, start: i64, cut: SubtitleCut, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Text>> {
    let item = larafin_item_query::playable(&user, larafin_ids::parse_id(&id).or_abort(404)?).await?;
    let format = file.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    let mime = match format.as_str() {
        "vtt" => "text/vtt",
        "srt" => "application/x-subrip",
        "ass" | "ssa" => "text/x-ssa",
        "js" => "application/json",
        "sup" => "application/octet-stream",
        _ => "text/plain",
    };
    // The JSON events are made from the SRT of the track.
    let js = format == "js";
    let format = if js { "srt" } else { format.as_str() };
    let streams = item.media_data().map(|m| m.streams.as_slice()).or_abort(404)?;
    let stream = streams.iter().find(|s| s.kind == "Subtitle" && s.index == Some(i64::from(index))).or_abort(404)?;
    let (path, index) = match stream.path.as_deref().filter(|_| stream.is_external) {
        Some(external) if stream.uploaded => (larafin_db::disk_file("local", external)?, None),
        Some(external) => (larafin_db::media_file(external)?, None),
        None => (item.local_path()?, Some(larafin_db::file_index(streams, i64::from(index)) as u32)),
    };
    // A PGS track cannot be muxed beside text tracks: the sup batch holds only the requested track.
    let texts: Vec<u32> = streams.iter()
        .filter(|s| format != "sup" && s.kind == "Subtitle" && !s.is_external && larafin_db::TEXT_SUBTITLE_CODECS.contains(&s.codec.as_deref().unwrap_or_default()))
        .filter_map(|s| s.index).map(|i| larafin_db::file_index(streams, i) as u32).collect();
    if let (Some(index), "sup") = (index, format) {
        // Streamed: a PGS track is often tens of megabytes, over what the disk reads into memory.
        let key = larafin_hls::track(&transcoding.ffmpeg, &path, item.id, index, &texts, format).await?;
        return Ok(laravel::storage::disk("local")?.response(&key)?.content_type(mime).into_response().into());
    }
    let mut bytes = larafin_hls::subtitles(&transcoding.ffmpeg, &path, item.id, index, &texts, format).await?;
    let end = cut.end_position_ticks.unwrap_or(0);
    // shortcut: the other formats (PGS, ...) keep the whole track, until they are parsed as text.
    if !js && matches!(format, "srt" | "vtt" | "ass" | "ssa") && (start > 0 || end > 0) {
        bytes = cut_text(&bytes, format, start, end, cut.copy_timestamps);
    }
    if format == "vtt" && cut.add_vtt_time_map {
        bytes = vtt_time_map(bytes, cut.vtt_timestamp_map_mpegts.unwrap_or(900_000));
    }
    if js {
        let events = cut_events(track_events(&String::from_utf8_lossy(&bytes)), start, end, cut.copy_timestamps);
        return Ok(Json(TrackEvents { track_events: events }).into_response().with_header("content-type", mime).into());
    }
    Ok(bytes.with_header("content-type", mime).into())
}
