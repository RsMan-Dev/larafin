//! Files carried inside a video (fonts for ASS subtitles), and the fallback fonts an admin drops in `fonts/`.

use laravel::cache;
use laravel::config::Section;
use larafin_openapi::UseApi;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::process::Process;
use laravel::storage;
use laravel::stream::TryStreamExt;

use crate::config::transcoding::Transcoding;
use crate::jellyfin::{media, resources};
use crate::models::User;

/// `GET /videos/{id}/{source}/attachments/{index}`: pulled out by ffmpeg once, then cached.
pub async fn show(Authenticated(user): Authenticated<User>, Params((id, source, index)): Params<(String, String, u32)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Bytes>> {
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    // The media source is the item or one of its versions, which carry the attachments of their own file.
    let item = match resources::parse_id(&source) {
        Some(version) if version != item.id => {
            let found = crate::jellyfin::access::playable(&user, version).await?;
            (found.primary_version_id == Some(item.id)).then_some(found).or_abort(404)?
        }
        _ => item,
    };
    let streams = item.media_data().map(|m| m.streams.as_slice()).or_abort(404)?;
    let stream = streams.iter().find(|s| s.index == Some(i64::from(index)) && s.file_name.is_some()).or_abort(404)?;
    let cache = storage::disk("local")?;
    let key = format!("attachments/{}-{index}", item.id.simple());
    if !cache.exists(&key).await? {
        // One ffmpeg run per attachment: concurrent requests wait for it, then find it cached.
        cache::lock(&key, 2.minutes())?.block(2.minutes()).get(|| async {
            if cache.exists(&key).await? {
                return Ok(());
            }
            let out = std::env::temp_dir().join(format!("larafin-attachment-{}", laravel::str::uuid().simple()));
            let _gone = crate::hls::Gone(out.clone());
            let dump = format!("-dump_attachment:{index}");
            let file = item.local_path()?;
            let head = [transcoding.ffmpeg.as_str(), "-nostdin", "-v", "error", "-y", &dump];
            let args: Vec<&std::ffi::OsStr> = head.iter().map(|a| a.as_ref())
                .chain([out.as_os_str(), "-i".as_ref(), file.as_os_str()])
                .chain(["-t", "0", "-f", "null", "-"].iter().map(|a| a.as_ref()))
                .collect();
            // ffmpeg writes the attachment before it opens any output, so its exit code says nothing here: the file does.
            let _ = Process::new(args).timeout(2.minutes()).run().await;
            cache.put(&key, tokio::fs::read(&out).await.ok().or_abort(404)?).await
        }).await?;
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
    let disk = storage::disk("local")?;
    // As Jellyfin's GetFallbackFont: the name matches a file of the folder ignoring case, an empty file is no font.
    let files: Vec<String> = disk.files("fonts").try_collect().await.unwrap_or_default();
    let path = files.into_iter().find(|p| p.rsplit('/').next().is_some_and(|f| f.eq_ignore_ascii_case(&name)));
    let bytes = match path {
        Some(path) if disk.size(&path).await.is_ok_and(|s| s > 0) => disk.get(&path).await.ok(),
        _ => None,
    };
    let mime = match name.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    Ok(match bytes {
        Some(bytes) => bytes.with_header("content-type", mime),
        None => StatusCode::OK.into_response(),
    }.into())
}
