//! Files carried inside a video (fonts for ASS subtitles), and the fallback fonts an admin drops in `fonts/`.

use laravel::config::Section;
use laravel::openapi::aide::UseApi;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage;

use crate::config::transcoding::Transcoding;
use crate::jellyfin::{media, resources};
use crate::models::Item;

/// `GET /videos/{id}/{source}/attachments/{index}`: pulled out by ffmpeg once, then cached.
pub async fn show(Params((id, _, index)): Params<(String, String, u32)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Bytes>> {
    let item = Item::query().with(Item::media).filter(Item::id.eq(resources::parse_id(&id).or_abort(404)?)).first().await?.or_abort(404)?;
    let streams = item.media_data().map(|m| m.streams.as_slice()).or_abort(404)?;
    let stream = streams.iter().find(|s| s.index == Some(i64::from(index)) && s.file_name.is_some()).or_abort(404)?;
    let cache = storage::disk("local")?;
    let key = format!("attachments/{}-{index}", item.id.simple());
    if !cache.exists(&key).await? {
        let out = std::env::temp_dir().join(format!("larafin-attachment-{}", laravel::str::uuid().simple()));
        let dump = format!("-dump_attachment:{index}");
        let file = item.local_path()?;
        let head = [transcoding.ffmpeg.as_str(), "-nostdin", "-v", "error", "-y", &dump];
        let args: Vec<&std::ffi::OsStr> = head.iter().map(|a| a.as_ref())
            .chain([out.as_os_str(), "-i".as_ref(), file.as_os_str()])
            .chain(["-t", "0", "-f", "null", "-"].iter().map(|a| a.as_ref()))
            .collect();
        // ffmpeg writes the attachment before it opens any output, so its exit code says nothing here: the file does.
        let _ = Process::new(args).timeout(2.minutes()).run().await;
        let bytes = std::fs::read(&out).ok().or_abort(404)?;
        let _ = std::fs::remove_file(&out);
        cache.put(&key, bytes).await?;
    }
    let mime = stream.mime_type.clone().unwrap_or_else(|| "application/octet-stream".to_owned());
    Ok(cache.get(&key).await?.with_header("content-type", mime).into())
}

/// `GET /fallback_font/fonts`
pub async fn fonts() -> laravel::Result<Json<Vec<super::maintenance::LogFile>>> {
    let root = crate::models::disk_file("local", "")?;
    Ok(Json(super::maintenance::entries(&storage::disk("local")?, "fonts", &root).await))
}

/// `GET /fallback_font/fonts/{name}`: an unknown font is 200 with no body, as Jellyfin answers (a 204 breaks SubtitlesOctopus).
pub async fn font(Params(name): Params<String>) -> laravel::Result<UseApi<Response, media::Font>> {
    let name = Some(name).filter(|n| !n.contains('/') && !n.starts_with('.'));
    let bytes = match name {
        Some(name) => storage::disk("local")?.get(&format!("fonts/{name}")).await.ok(),
        None => None,
    };
    Ok(match bytes {
        Some(bytes) => bytes.with_header("content-type", "application/octet-stream"),
        None => StatusCode::OK.into_response(),
    }.into())
}
