//! The films and songs a device plays: the file as it is, the stream made for it, and the subtitles beside it.

use http::HeaderValue;
use laravel::config::Section;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_db::Item;
use larafin_settings::Transcoding;

use crate::request::{base, told, viewer};

fn id_of(id: &str) -> laravel::Result<Uuid> {
    larafin_ids::parse_id(id.split('.').next().unwrap_or_default()).or_abort(404)
}

/// `GET /dlna/file/{id}`: the file as it is, from any byte.
pub(crate) async fn file(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let user = viewer(&request).await?;
    let item = larafin_item_query::playable(&user, id_of(&id)?).await?;
    if item.disc().is_some() {
        return Err(laravel::abort(404));
    }
    let mut response = item.stream()?;
    response.headers_mut().insert("content-type", HeaderValue::from_static(crate::didl::mime(&item)));
    if let (Some(subtitle), true) = (crate::didl::subtitle(&item), request.headers().contains_key("getcaptioninfo.sec"))
        && let Ok(url) = HeaderValue::from_str(&crate::didl::subtitle_url(&base(&request), &item, subtitle)) {
            response.headers_mut().insert("captioninfo.sec", url);
        }
    Ok(told(response, request.headers(), crate::didl::DIRECT))
}

/// `GET /dlna/stream/{id}`: the film made again as every device plays it, H.264 and AAC in MPEG-TS, from any time.
pub(crate) async fn stream(Params(id): Params<String>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<Response> {
    let user = viewer(&request).await?;
    let item = larafin_item_query::playable(&user, id_of(&id)?).await?;
    let from = request.headers().get("timeseekrange.dlna.org").and_then(|h| h.to_str().ok()).and_then(seek);
    let length = crate::didl::seconds(&item).unwrap_or_default();
    if from.is_some_and(|from| from >= length) {
        return Err(laravel::abort(416));
    }
    let mut response = if request.method() == http::Method::HEAD {
        ().into_response()
    } else {
        let output = larafin_hls::Output { video_codec: Some("h264".to_owned()), audio_codec: Some("aac".to_owned()), max_audio_channels: Some(2), start_time_ticks: from.map(|from| (from * 1e7) as i64), ..Default::default() };
        larafin_hls::progressive(&transcoding, &item, &output, "ts").await?.into_response()
    };
    response.headers_mut().insert("content-type", HeaderValue::from_static(crate::didl::STREAM_MIME));
    if let Some(from) = from
        && let Ok(range) = HeaderValue::from_str(&format!("npt={from:.3}-{length:.3}/{length:.3}")) {
            response.headers_mut().insert("timeseekrange.dlna.org", range);
        }
    Ok(told(response, request.headers(), crate::didl::MADE))
}

/// The start of `npt=123.4-` or `npt=0:02:03.4-`, in seconds.
fn seek(range: &str) -> Option<f64> {
    let start = range.trim().strip_prefix("npt=")?.split('-').next()?;
    start.split(':').try_fold(0.0, |all, part| Some(all * 60.0 + part.trim().parse::<f64>().ok().filter(|n| *n >= 0.0)?))
}

/// `GET /dlna/subtitles/{id}/{index}.srt`: a text subtitle.
pub(crate) async fn subtitles(Params((id, index)): Params<(String, String)>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<Response> {
    let user = viewer(&request).await?;
    let item: Item = larafin_item_query::playable(&user, id_of(&id)?).await?;
    let index: i64 = index.split('.').next().and_then(|n| n.parse().ok()).or_abort(404)?;
    let streams = item.media_data().map(|m| m.streams.as_slice()).or_abort(404)?;
    let stream = streams.iter().find(|s| s.kind == "Subtitle" && s.index == Some(index) && larafin_hls::text(s)).or_abort(404)?;
    let (path, index) = match stream.path.as_deref().filter(|_| stream.is_external) {
        Some(external) => (larafin_db::disk_file(if stream.uploaded { "local" } else { "media" }, external)?, None),
        None => (item.local_path()?, Some(larafin_db::file_index(streams, index) as u32)),
    };
    let made = larafin_hls::subtitles(&transcoding.ffmpeg, &path, item.id, index, &index.into_iter().collect::<Vec<_>>(), "srt").await?;
    let mut response = made.into_response();
    response.headers_mut().insert("content-type", HeaderValue::from_static("text/srt; charset=utf-8"));
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::seek;

    #[test]
    fn a_time_asked_is_read_in_seconds() {
        assert_eq!(seek("npt=123.5-"), Some(123.5));
        assert_eq!(seek("npt=1:02:03.5-1:10:00"), Some(3723.5));
        assert_eq!((seek("bytes=0-"), seek("npt=now-"), seek("npt=-5-")), (None, None, None));
    }
}
