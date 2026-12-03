//! Files carried inside a video (fonts for ASS subtitles), and the fallback fonts an admin drops in `fonts/`.

use laravel::config::Section;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage;
use serde_json::{Value, json};

use crate::config::transcoding::Transcoding;
use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources;
use crate::models::Item;

/// `GET /videos/{id}/{source}/attachments/{index}`: pulled out by ffmpeg once, then cached.
pub async fn show(Params((id, _, index)): Params<(String, String, u32)>, transcoding: Section<Transcoding>) -> laravel::Result<Response> {
    let item = Item::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let streams = item.media.as_ref().and_then(|m| m["streams"].as_array()).or_abort(404)?;
    let stream = streams.iter().find(|s| s["index"] == index && s["file_name"].is_string()).or_abort(404)?;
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
    let mime = stream["mime_type"].as_str().unwrap_or("application/octet-stream").to_owned();
    Ok(cache.get(&key).await?.with_header("content-type", mime))
}

/// `GET /fallback_font/fonts`
pub async fn fonts() -> laravel::Result<Json<Pascal<Vec<Value>>>> {
    let dir = crate::models::disk_file("local", "fonts")?;
    let list = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|entry| {
        let meta = entry.metadata().ok().filter(|m| m.is_file())?;
        let date = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| laravel::time::Timestamp::try_from(t).ok()).map(|t| t.to_string());
        Some(json!({ "name": entry.file_name().to_string_lossy(), "size": meta.len(), "date_created": date(meta.created()), "date_modified": date(meta.modified()) }))
    });
    Ok(Json(Pascal(list.collect())))
}

/// `GET /fallback_font/fonts/{name}`
pub async fn font(Params(name): Params<String>) -> laravel::Result<Response> {
    let name = Some(name).filter(|n| !n.contains('/') && !n.starts_with('.')).or_abort(404)?;
    let bytes = storage::disk("local")?.get(&format!("fonts/{name}")).await.ok().or_abort(404)?;
    Ok(bytes.with_header("content-type", "application/octet-stream"))
}
