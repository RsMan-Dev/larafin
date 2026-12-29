use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::User;
use larafin_openapi::UseApi;

/// `GET /videos/{id}/{source}/subtitles/{index}/subtitles.m3u8`: the whole WebVTT track as one segment.
pub async fn playlist(Authenticated(user): Authenticated<User>, Params((id, _, index)): Params<(String, String, u32)>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item = larafin_item_query::playable(&user, larafin_ids::parse_id(&id).or_abort(404)?).await?;
    let streams = item.media_data().map(|m| m.streams.as_slice()).or_abort(404)?;
    streams.iter().find(|s| s.kind == "Subtitle" && s.index == Some(i64::from(index))).or_abort(404)?;
    let runtime = item.runtime_seconds.unwrap_or(0).max(1);
    let query = request.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
    let out = format!("#EXTM3U\n#EXT-X-TARGETDURATION:{runtime}\n#EXT-X-VERSION:3\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXTINF:{runtime},\n0/stream.vtt{query}\n#EXT-X-ENDLIST\n");
    Ok(out.with_header("content-type", "application/x-mpegURL").into())
}
